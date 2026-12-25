use super::frame::{AtlasPatch, FrameGlobals};
use mcseedr_core::{
    ATLAS_CELL, ATLAS_MIP_LEVELS, ATLAS_SIZE, ATLAS_TILE_COLS, AtlasImage, DetailTexture,
    atlas_source_texel,
};
use rayon::prelude::*;
use std::f32::consts::TAU;
use std::sync::Arc;
use wgpu::util::DeviceExt;

const RIPPLE_SIZE: usize = 256;
const RIPPLE_WAVES: usize = 72;
const CLOUD_LEVELS: usize = 4;
const COPY_ALIGNMENT: usize = 512;

pub(super) struct Textures {
    atlas: wgpu::Texture,
    atlas_id: Option<u64>,
    patch: Option<Arc<AtlasPatch>>,
    shown: Vec<(usize, u32)>,
    details: [wgpu::TextureView; 4],
    ripples: wgpu::TextureView,
    samplers: [wgpu::Sampler; 3],
}

fn half(value: f32) -> u16 {
    let bits = value.to_bits();
    let sign = (bits >> 16) as u16 & 0x8000;
    let exponent = (bits >> 23 & 0xff) as i32 - 112;
    if exponent <= 0 {
        return sign;
    }
    sign | (exponent.min(30) as u16) << 10 | (bits >> 13) as u16 & 0x3ff
}

fn shrink<const N: usize>(from: &[[f32; N]], size: [usize; 2]) -> Vec<[f32; N]> {
    let [width, height] = size.map(|side| (side / 2).max(1));
    (0..width * height)
        .map(|index| {
            let (x, y) = (index % width * 2, index / width * 2);
            let at = |dx: usize, dy: usize| {
                from[(y + dy).min(size[1] - 1) * size[0] + (x + dx).min(size[0] - 1)]
            };
            let corners = [at(0, 0), at(1, 0), at(0, 1), at(1, 1)];
            std::array::from_fn(|i| corners.iter().map(|c| c[i]).sum::<f32>() * 0.25)
        })
        .collect()
}

fn ripple_levels() -> Vec<Vec<[f32; 3]>> {
    let mut state = 0x2545_f491_u32;
    let mut random = || {
        state ^= state << 13;
        state ^= state >> 17;
        state ^= state << 5;
        state as f32 / u32::MAX as f32
    };
    let waves: Vec<([i32; 2], usize, f32)> = (0..RIPPLE_WAVES)
        .map(|index| {
            let part = (index as f32 + random()) / RIPPLE_WAVES as f32;
            let count = 2.0 * 13.0_f32.powf(part);
            let angle = (random() - 0.5) * 2.6 + 0.6;
            let kx = (count * angle.cos()).round() as i32;
            let ky = (count * angle.sin()).round() as i32;
            let phase = (random() * RIPPLE_SIZE as f32) as usize;
            ([kx, ky], phase, count.powf(-0.8))
        })
        .collect();
    let turn: Vec<f32> = (0..RIPPLE_SIZE)
        .map(|step| (step as f32 * TAU / RIPPLE_SIZE as f32).cos())
        .collect();
    let slope_at = |x: usize, y: usize| {
        let mut slope = [0.0f32; 2];
        for ([kx, ky], phase, power) in &waves {
            let step = kx * x as i32 + ky * y as i32 + *phase as i32;
            let value = turn[step.rem_euclid(RIPPLE_SIZE as i32) as usize] * power;
            let length = ((kx * kx + ky * ky) as f32).sqrt().max(1.0);
            slope[0] += value * *kx as f32 / length;
            slope[1] += value * *ky as f32 / length;
        }
        slope
    };
    let mut slopes: Vec<[f32; 2]> = (0..RIPPLE_SIZE * RIPPLE_SIZE)
        .into_par_iter()
        .map(|index| slope_at(index % RIPPLE_SIZE, index / RIPPLE_SIZE))
        .collect();
    let power: f32 = slopes.iter().map(|[x, y]| x * x + y * y).sum();
    let gain = RIPPLE_SLOPE / (power / slopes.len() as f32).sqrt();
    for slope in &mut slopes {
        *slope = slope.map(|value| value * gain);
    }
    let first = slopes.iter().map(|[x, y]| [*x, *y, x * x + y * y]);
    let mut levels = vec![first.collect::<Vec<_>>()];
    let mut side = RIPPLE_SIZE;
    while side > 1 {
        levels.push(shrink(&levels[levels.len() - 1], [side; 2]));
        side /= 2;
    }
    levels
}

const RIPPLE_SLOPE: f32 = 0.10;

fn cloud_levels(clouds: Option<&DetailTexture>) -> ([u32; 2], Vec<Vec<u8>>) {
    let Some(clouds) = clouds else {
        return ([1, 1], vec![vec![0]]);
    };
    let size = [clouds.width, clouds.height];
    let filled = clouds.rgba.as_chunks::<4>().0.iter();
    let mut level: Vec<[f32; 1]> = filled
        .map(|pixel| [f32::from(u8::from(pixel[3] >= 10)) * 255.0])
        .collect();
    let mut levels = Vec::new();
    let mut side = size.map(|side| side as usize);
    for _ in 0..CLOUD_LEVELS.min(size[0].min(size[1]).max(1).ilog2() as usize + 1) {
        levels.push(level.iter().map(|value| value[0].round() as u8).collect());
        level = shrink(&level, side);
        side = side.map(|side| (side / 2).max(1));
    }
    (size, levels)
}

fn padded_sprite(size: [u32; 2], level: u32, pixels: &[u8]) -> ([u32; 2], Vec<u8>) {
    let inner = size.map(|side| (side >> level).max(1) as usize);
    let outer = size.map(|side| side.div_ceil(16) * (ATLAS_CELL >> level));
    let mut data = Vec::with_capacity((outer[0] * outer[1] * 4) as usize);
    for y in 0..outer[1] as usize {
        let row = atlas_source_texel(level, y, inner[1]) * inner[0];
        for x in 0..outer[0] as usize {
            let at = (row + atlas_source_texel(level, x, inner[0])) * 4;
            data.extend_from_slice(&pixels[at..at + 4]);
        }
    }
    (outer, data)
}

fn texture_from(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    label: &str,
    format: wgpu::TextureFormat,
    [width, height]: [u32; 2],
    levels: &[impl AsRef<[u8]>],
) -> wgpu::Texture {
    let data: Vec<u8> = levels
        .iter()
        .flat_map(|level| level.as_ref())
        .copied()
        .collect();
    device.create_texture_with_data(
        queue,
        &wgpu::TextureDescriptor {
            label: Some(label),
            size: wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
            mip_level_count: levels.len() as u32,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        },
        wgpu::util::TextureDataOrder::LayerMajor,
        &data,
    )
}

fn whole(texture: &wgpu::Texture) -> wgpu::TextureView {
    texture.create_view(&wgpu::TextureViewDescriptor::default())
}

fn detail_views(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    atlas: Option<&AtlasImage>,
) -> [wgpu::TextureView; 4] {
    let color = wgpu::TextureFormat::Rgba8Unorm;
    let plain = |label: &str, image: Option<&DetailTexture>| match image {
        Some(image) => {
            let size = [image.width, image.height];
            whole(&texture_from(
                device,
                queue,
                label,
                color,
                size,
                &[&image.rgba],
            ))
        }
        None => whole(&texture_from(
            device,
            queue,
            label,
            color,
            [1; 2],
            &[[0; 4]],
        )),
    };
    let (size, levels) = cloud_levels(atlas.and_then(|atlas| atlas.clouds.as_ref()));
    let mask = wgpu::TextureFormat::R8Unorm;
    [
        plain("environment", atlas.and_then(|a| a.environment.as_ref())),
        plain("end sky", atlas.and_then(|a| a.end_sky.as_ref())),
        plain("end portal", atlas.and_then(|a| a.end_portal.as_ref())),
        whole(&texture_from(device, queue, "clouds", mask, size, &levels)),
    ]
}

impl Textures {
    pub(super) fn new(device: &wgpu::Device, queue: &wgpu::Queue) -> Self {
        let levels: Vec<Vec<u8>> = ripple_levels()
            .iter()
            .map(|level| {
                let texels = level.iter().flat_map(|[x, y, z]| [*x, *y, *z, 0.0]);
                texels.flat_map(|v| half(v).to_le_bytes()).collect()
            })
            .collect();
        let sampler = |label, address, anisotropy_clamp| {
            device.create_sampler(&wgpu::SamplerDescriptor {
                label: Some(label),
                address_mode_u: address,
                address_mode_v: address,
                address_mode_w: address,
                mag_filter: wgpu::FilterMode::Linear,
                min_filter: wgpu::FilterMode::Linear,
                mipmap_filter: wgpu::MipmapFilterMode::Linear,
                anisotropy_clamp,
                ..wgpu::SamplerDescriptor::default()
            })
        };
        let (clamp, repeat) = (wgpu::AddressMode::ClampToEdge, wgpu::AddressMode::Repeat);
        Self {
            atlas: texture_from(
                device,
                queue,
                "atlas",
                wgpu::TextureFormat::Rgba8Unorm,
                [1; 2],
                &[[255; 4]],
            ),
            atlas_id: None,
            patch: None,
            shown: Vec::new(),
            details: detail_views(device, queue, None),
            ripples: whole(&texture_from(
                device,
                queue,
                "ripples",
                wgpu::TextureFormat::Rgba16Float,
                [RIPPLE_SIZE as u32; 2],
                &levels,
            )),
            samplers: [
                sampler("sprites", clamp, 8),
                sampler("repeat", repeat, 4),
                sampler("clamp", clamp, 1),
            ],
        }
    }

    fn lay(&mut self, queue: &wgpu::Queue, patch: &Arc<AtlasPatch>) {
        let known = self
            .patch
            .as_ref()
            .is_some_and(|old| Arc::ptr_eq(old, patch));
        let [width, height] = patch.size;
        let room = self.atlas.size();
        let fits = patch.at[0] + width <= room.width && patch.at[1] + height <= room.height;
        if known || !fits || patch.rgba.len() != (width * height * 4) as usize {
            return;
        }
        self.patch = Some(patch.clone());
        queue.write_texture(
            wgpu::TexelCopyTextureInfo {
                texture: &self.atlas,
                mip_level: 0,
                origin: wgpu::Origin3d {
                    x: patch.at[0],
                    y: patch.at[1],
                    z: 0,
                },
                aspect: wgpu::TextureAspect::All,
            },
            &patch.rgba,
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(width * 4),
                rows_per_image: None,
            },
            wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
        );
    }

    pub(super) fn sync(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        encoder: &mut wgpu::CommandEncoder,
        atlas: Option<&AtlasImage>,
        view: &FrameGlobals,
    ) -> bool {
        let (time_ms, animate) = ((view.time.max(0.0) * 20.0) as u64 * 50, view.animate);
        let Some(atlas) = atlas else {
            return false;
        };
        let replaced = self.atlas_id != Some(atlas.id);
        if replaced {
            let size = [atlas.width, atlas.height];
            let format = wgpu::TextureFormat::Rgba8Unorm;
            self.atlas = texture_from(device, queue, "atlas", format, size, &atlas.mip_levels);
            self.details = detail_views(device, queue, Some(atlas));
            self.shown = vec![(0, 0); atlas.animations.len()];
            self.atlas_id = Some(atlas.id);
            self.patch = None;
        }
        if let Some(patch) = &view.patch {
            self.lay(queue, patch);
        }
        if self.atlas.size().width != ATLAS_SIZE {
            return replaced;
        }
        let mut data = Vec::new();
        let mut copies = Vec::new();
        for (animation, shown) in atlas.animations.iter().zip(&mut self.shown) {
            let wanted = animation.sample(time_ms, animate);
            if wanted == *shown {
                continue;
            }
            *shown = wanted;
            let pixels = animation.blended(wanted.0, wanted.1);
            let mut rest = pixels.as_ref();
            for level in 0..ATLAS_MIP_LEVELS {
                let ([width, height], sprite) = padded_sprite(animation.size, level, rest);
                let taken = animation.size.map(|side| (side >> level).max(1));
                rest = &rest[(taken[0] * taken[1] * 4) as usize..];
                let cell = ATLAS_CELL >> level;
                let tile = u32::from(animation.tile);
                let row = (width * 4).next_multiple_of(wgpu::COPY_BYTES_PER_ROW_ALIGNMENT);
                data.resize(data.len().next_multiple_of(COPY_ALIGNMENT), 0);
                copies.push((
                    wgpu::TexelCopyBufferLayout {
                        offset: data.len() as u64,
                        bytes_per_row: Some(row),
                        rows_per_image: None,
                    },
                    wgpu::TexelCopyTextureInfo {
                        texture: &self.atlas,
                        mip_level: level,
                        origin: wgpu::Origin3d {
                            x: tile % ATLAS_TILE_COLS * cell,
                            y: tile / ATLAS_TILE_COLS * cell,
                            z: 0,
                        },
                        aspect: wgpu::TextureAspect::All,
                    },
                    wgpu::Extent3d {
                        width,
                        height,
                        depth_or_array_layers: 1,
                    },
                ));
                for texels in sprite.chunks_exact(width as usize * 4) {
                    data.extend_from_slice(texels);
                    data.resize(data.len().next_multiple_of(row as usize), 0);
                }
            }
        }
        if !copies.is_empty() {
            let buffer = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("animated sprites"),
                contents: &data,
                usage: wgpu::BufferUsages::COPY_SRC,
            });
            for (layout, target, size) in copies {
                let source = wgpu::TexelCopyBufferInfo {
                    buffer: &buffer,
                    layout,
                };
                encoder.copy_buffer_to_texture(source, target, size);
            }
        }
        replaced
    }

    pub(super) fn bind(
        &self,
        device: &wgpu::Device,
        layout: &wgpu::BindGroupLayout,
        globals: &wgpu::Buffer,
    ) -> wgpu::BindGroup {
        let atlas = whole(&self.atlas);
        let views = [&atlas].into_iter().chain(&self.details);
        let mut resources = vec![globals.as_entire_binding()];
        resources.extend(
            views
                .chain([&self.ripples])
                .map(wgpu::BindingResource::TextureView),
        );
        resources.extend(self.samplers.iter().map(wgpu::BindingResource::Sampler));
        bind_all(device, "frame", layout, resources)
    }
}

pub(super) fn bind_all<'a>(
    device: &wgpu::Device,
    label: &str,
    layout: &wgpu::BindGroupLayout,
    resources: impl IntoIterator<Item = wgpu::BindingResource<'a>>,
) -> wgpu::BindGroup {
    let entries: Vec<_> = resources
        .into_iter()
        .zip(0..)
        .map(|(resource, binding)| wgpu::BindGroupEntry { binding, resource })
        .collect();
    device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some(label),
        layout,
        entries: &entries,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn half_floats_keep_small_values() {
        let widen = |bits: u16| {
            let value = (1.0 + f32::from(bits & 0x3ff) / 1024.0)
                * 2.0_f32.powi(i32::from(bits >> 10 & 31) - 15);
            if bits & 0x8000 != 0 { -value } else { value }
        };
        for value in [0.001, -0.07, 0.5, -1.0, 3.75] {
            assert!((widen(half(value)) - value).abs() <= value.abs() / 1000.0);
        }
        assert_eq!(half(0.0), 0);
    }

    #[test]
    fn ripples_are_calm_on_average_and_keep_their_energy() {
        let levels = ripple_levels();
        assert_eq!(levels.len(), 9);
        let mean = |level: &[[f32; 3]], i: usize| {
            level.iter().map(|texel| texel[i]).sum::<f32>() / level.len() as f32
        };
        let energy = RIPPLE_SLOPE * RIPPLE_SLOPE;
        for level in &levels {
            assert!(mean(level, 0).abs() < 1e-3 && mean(level, 1).abs() < 1e-3);
            assert!((mean(level, 2) - energy).abs() < energy * 0.01);
        }
    }

    #[test]
    fn sprites_are_padded_with_their_edges() {
        let pixels: Vec<u8> = (0..256u32).flat_map(|i| [i as u8, 0, 0, 255]).collect();
        let ([width, height], data) = padded_sprite([16, 16], 0, &pixels);
        assert_eq!([width, height], [32, 32]);
        let at = |x: usize, y: usize| data[(y * 32 + x) * 4];
        assert_eq!([at(0, 0), at(8, 8), at(9, 8), at(31, 31)], [0, 0, 1, 255]);
        let (size, _) = padded_sprite([32, 32], 1, &pixels);
        assert_eq!(size, [32, 32]);
    }
}
