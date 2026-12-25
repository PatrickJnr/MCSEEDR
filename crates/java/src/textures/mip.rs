use std::collections::VecDeque;
use std::sync::LazyLock;

use mcseedr_core::DetailTexture;

#[derive(Clone, Debug, PartialEq)]
pub(super) struct Image {
    pub(super) width: usize,
    pub(super) height: usize,
    pub(super) rgba: Vec<u8>,
}

impl From<Image> for DetailTexture {
    fn from(image: Image) -> Self {
        Self {
            width: image.width as u32,
            height: image.height as u32,
            rgba: image.rgba,
        }
    }
}

impl Image {
    pub(super) fn pixel(&self, x: usize, y: usize) -> [u8; 4] {
        let base = (y * self.width + x) * 4;
        [
            self.rgba[base],
            self.rgba[base + 1],
            self.rgba[base + 2],
            self.rgba[base + 3],
        ]
    }

    fn set(&mut self, x: usize, y: usize, pixel: [u8; 4]) {
        let base = (y * self.width + x) * 4;
        self.rgba[base..base + 4].copy_from_slice(&pixel);
    }

    pub(super) fn crop(&self, x: usize, y: usize, width: usize, height: usize) -> Self {
        let mut rgba = Vec::with_capacity(width * height * 4);
        for row in y..y + height {
            let start = (row * self.width + x) * 4;
            rgba.extend_from_slice(&self.rgba[start..start + width * 4]);
        }
        Self {
            width,
            height,
            rgba,
        }
    }

    pub(super) fn resampled(&self, width: usize, height: usize) -> Self {
        let mut out = Self {
            width,
            height,
            rgba: vec![0; width * height * 4],
        };
        for y in 0..height {
            for x in 0..width {
                let sx = (x * 2 + 1) * self.width / (width * 2);
                let sy = (y * 2 + 1) * self.height / (height * 2);
                out.set(x, y, self.pixel(sx, sy));
            }
        }
        out
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum MipStrategy {
    Auto,
    Mean,
    Cutout,
    StrictCutout,
    DarkCutout,
}

impl MipStrategy {
    pub(super) fn from_name(name: &str) -> Self {
        match name {
            "mean" => Self::Mean,
            "cutout" => Self::Cutout,
            "strict_cutout" => Self::StrictCutout,
            "dark_cutout" => Self::DarkCutout,
            _ => Self::Auto,
        }
    }
}

static TO_LINEAR: LazyLock<[f32; 256]> = LazyLock::new(|| {
    std::array::from_fn(|index| {
        let value = index as f32 / 255.0;
        let linear = if value >= 0.04045 {
            ((value + 0.055) / 1.055).powf(2.4)
        } else {
            value / 12.92
        };
        (linear * 1023.0).round() / 1023.0
    })
});

static TO_SRGB: LazyLock<[u8; 1024]> = LazyLock::new(|| {
    std::array::from_fn(|index| {
        let value = index as f32 / 1023.0;
        let srgb = if value >= 0.0031308 {
            1.055 * value.powf(1.0 / 2.4) - 0.055
        } else {
            value * 12.92
        };
        (srgb * 255.0).round() as u8
    })
});

fn to_srgb(linear: f32) -> u8 {
    TO_SRGB[(linear * 1023.0) as usize]
}

fn mean(texels: [[u8; 4]; 4]) -> [u8; 4] {
    let mut out = [0; 4];
    for (channel, value) in out.iter_mut().enumerate().take(3) {
        *value = to_srgb(
            texels
                .iter()
                .map(|texel| TO_LINEAR[texel[channel] as usize])
                .sum::<f32>()
                / 4.0,
        );
    }
    out[3] = (texels.iter().map(|texel| u32::from(texel[3])).sum::<u32>() / 4) as u8;
    out
}

fn darkened(texels: [[u8; 4]; 4]) -> [u8; 4] {
    let mut sums = [0.0f32; 4];
    for texel in texels.iter().filter(|texel| texel[3] != 0) {
        for (sum, value) in sums.iter_mut().zip(texel) {
            *sum += TO_LINEAR[*value as usize];
        }
    }
    sums.map(|sum| to_srgb(sum / 4.0))
}

fn coverage(image: &Image, cutoff: f32, scale: f32) -> f32 {
    let alpha = |x, y| (f32::from(image.pixel(x, y)[3]) / 255.0 * scale).clamp(0.0, 1.0);
    let mut total = 0.0;
    for y in 0..image.height - 1 {
        for x in 0..image.width - 1 {
            let corners = [
                alpha(x, y),
                alpha(x + 1, y),
                alpha(x, y + 1),
                alpha(x + 1, y + 1),
            ];
            let mut inside = 0;
            for sub_y in 0..4 {
                let fy = (sub_y as f32 + 0.5) / 4.0;
                for sub_x in 0..4 {
                    let fx = (sub_x as f32 + 0.5) / 4.0;
                    let top = corners[0] * (1.0 - fx) + corners[1] * fx;
                    let bottom = corners[2] * (1.0 - fx) + corners[3] * fx;
                    inside += usize::from(top * (1.0 - fy) + bottom * fy > cutoff);
                }
            }
            total += inside as f32 / 16.0;
        }
    }
    total / ((image.width - 1) * (image.height - 1)) as f32
}

fn keep_coverage(image: &mut Image, desired: f32, cutoff: f32, bias: f32) {
    let (mut low, mut high, mut scale, mut best) = (0.0f32, 4.0f32, 1.0f32, 1.0f32);
    let mut best_error = f32::MAX;
    if image.width > 1 && image.height > 1 {
        for _ in 0..5 {
            let current = coverage(image, cutoff, scale);
            let error = (current - desired).abs();
            if error < best_error {
                best_error = error;
                best = scale;
            }
            if current < desired {
                low = scale;
            } else if current > desired {
                high = scale;
            } else {
                break;
            }
            scale = (low + high) / 2.0;
        }
    }
    for pixel in image.rgba.as_chunks_mut::<4>().0 {
        let alpha = f32::from(pixel[3]) / 255.0 * best + bias + 0.025;
        pixel[3] = (alpha.clamp(0.0, 1.0) * 255.0) as u8;
    }
}

fn solidify(image: &mut Image) {
    let mut seen = vec![false; image.width * image.height];
    let mut queue = VecDeque::new();
    for x in 0..image.width {
        for y in 0..image.height {
            if image.pixel(x, y)[3] != 0 {
                seen[y * image.width + x] = true;
                queue.push_back((x, y));
            }
        }
    }
    while let Some((x, y)) = queue.pop_front() {
        let [r, g, b, _] = image.pixel(x, y);
        for (dx, dy) in [(1, 0), (-1, 0), (0, 1), (0, -1)] {
            let (Some(nx), Some(ny)) = (x.checked_add_signed(dx), y.checked_add_signed(dy)) else {
                continue;
            };
            if nx < image.width && ny < image.height && !seen[ny * image.width + nx] {
                seen[ny * image.width + nx] = true;
                image.set(nx, ny, [r, g, b, 0]);
                queue.push_back((nx, ny));
            }
        }
    }
}

fn fill_dark(image: &mut Image) {
    let texels = image.rgba.as_chunks_mut::<4>().0;
    let darkest = texels
        .iter()
        .filter(|texel| texel[3] != 0)
        .copied()
        .min_by_key(|[r, g, b, _]| u32::from(*r) + u32::from(*g) + u32::from(*b));
    let Some([r, g, b, _]) = darkest else {
        return;
    };
    let dim = |channel: u8| (u32::from(channel) * 3 / 4) as u8;
    for texel in texels.iter_mut().filter(|texel| texel[3] == 0) {
        *texel = [dim(r), dim(g), dim(b), 0];
    }
}

pub(super) fn mip_chain(
    mut base: Image,
    strategy: MipStrategy,
    bias: f32,
    levels: usize,
) -> Vec<Image> {
    let strategy = match strategy {
        MipStrategy::Auto if base.rgba.iter().skip(3).step_by(4).any(|alpha| *alpha == 0) => {
            MipStrategy::Cutout
        }
        MipStrategy::Auto => MipStrategy::Mean,
        other => other,
    };
    let cutoff = if strategy == MipStrategy::StrictCutout {
        0.3
    } else {
        0.5
    };
    match strategy {
        MipStrategy::Cutout | MipStrategy::StrictCutout => solidify(&mut base),
        MipStrategy::DarkCutout => fill_dark(&mut base),
        _ => {}
    }
    let desired = (strategy != MipStrategy::Mean && base.width > 1 && base.height > 1)
        .then(|| coverage(&base, cutoff, 1.0));
    let mut chain = vec![base];
    for _ in 1..levels {
        let previous = &chain[chain.len() - 1];
        let mut next = Image {
            width: (previous.width / 2).max(1),
            height: (previous.height / 2).max(1),
            rgba: Vec::new(),
        };
        next.rgba.reserve(next.width * next.height * 4);
        for y in 0..next.height {
            for x in 0..next.width {
                let at = |dx: usize, dy: usize| {
                    previous.pixel(
                        (x * 2 + dx).min(previous.width - 1),
                        (y * 2 + dy).min(previous.height - 1),
                    )
                };
                let texels = [at(0, 0), at(1, 0), at(0, 1), at(1, 1)];
                next.rgba
                    .extend_from_slice(&if strategy == MipStrategy::DarkCutout {
                        darkened(texels)
                    } else {
                        mean(texels)
                    });
            }
        }
        if let Some(desired) = desired {
            keep_coverage(&mut next, desired, cutoff, bias);
        }
        chain.push(next);
    }
    chain
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cutout_levels_keep_their_coverage_and_fill_hidden_colours() {
        let mut leaves = Image {
            width: 16,
            height: 16,
            rgba: vec![0; 16 * 16 * 4],
        };
        for y in 0..16 {
            for x in 0..16 {
                if (x / 4 + y / 4) % 2 == 0 {
                    leaves.set(x, y, [40, 160, 60, 255]);
                }
            }
        }
        let wanted = coverage(&leaves, 0.5, 1.0);
        let chain = mip_chain(leaves, MipStrategy::Auto, 0.0, 5);
        assert_eq!(chain[4].rgba.len(), 4);
        assert!(chain[0].rgba.as_chunks::<4>().0.iter().all(|p| p[1] == 160));
        for level in &chain[1..3] {
            assert!((coverage(level, 0.5, 1.0) - wanted).abs() < 0.2);
        }
        let stone = Image {
            width: 16,
            height: 16,
            rgba: [128, 128, 128, 255].repeat(256),
        };
        let chain = mip_chain(stone, MipStrategy::Auto, 0.0, 5);
        assert!(chain[4].rgba[0].abs_diff(128) <= 1 && chain[4].rgba[3] == 255);
    }
}
