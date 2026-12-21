use super::*;

pub(super) fn environment_texture_path(name: &str) -> Option<&'static str> {
    match name {
        "env_sun" => Some("environment/celestial/sun"),
        "env_end_sky" => Some("environment/end_sky"),
        "env_end_flash" => Some("environment/celestial/end_flash"),
        "env_rain" => Some("environment/rain"),
        "env_snow" => Some("environment/snow"),
        "env_clouds" => Some("environment/clouds"),
        "env_moon_new_moon" => Some("environment/celestial/moon/new_moon"),
        "env_moon_waxing_crescent" => Some("environment/celestial/moon/waxing_crescent"),
        "env_moon_first_quarter" => Some("environment/celestial/moon/first_quarter"),
        "env_moon_waxing_gibbous" => Some("environment/celestial/moon/waxing_gibbous"),
        "env_moon_full_moon" => Some("environment/celestial/moon/full_moon"),
        "env_moon_waning_gibbous" => Some("environment/celestial/moon/waning_gibbous"),
        "env_moon_third_quarter" => Some("environment/celestial/moon/third_quarter"),
        "env_moon_waning_crescent" => Some("environment/celestial/moon/waning_crescent"),
        "env_end_portal" => Some("entity/end_portal/end_portal"),
        "env_end_gateway_beam" => Some("entity/end_portal/end_gateway_beam"),
        "env_beacon_beam" => Some("entity/beacon/beacon_beam"),
        "env_conduit_wind" => Some("entity/conduit/wind"),
        "env_campfire_fire" => Some("block/campfire_fire"),
        "env_smoke" => Some("particle/big_smoke_0"),
        _ => None,
    }
}

pub(super) fn texture_keeps_alpha(name: &str) -> bool {
    matches!(
        name,
        "slime" | "slime_block" | "honey" | "honey_block" | "nether_portal"
    )
}

#[test]
pub(super) fn opaque_ice_texture_alpha_is_forced_opaque() {
    assert!(!texture_keeps_alpha("ice"));
    assert!(!texture_keeps_alpha("frosted_ice"));
    assert!(texture_keeps_alpha("slime"));
    assert!(texture_keeps_alpha("nether_portal"));
    assert!(!texture_keeps_alpha("sand"));
    let mut ice = [200u8, 220, 255, 190].repeat(16);
    normalize_texture_alpha(&mut ice, false, texture_keeps_alpha("ice"));
    assert!(ice.as_chunks::<4>().0.iter().all(|pixel| pixel[3] == 255));
    let mut sand = [219u8, 207, 163, 255].repeat(16);
    normalize_texture_alpha(&mut sand, false, false);
    assert!(sand.as_chunks::<4>().0.iter().all(|pixel| pixel[3] == 255));
}

pub(super) fn normalize_texture_alpha(pixels: &mut [u8], fluid: bool, keep_alpha: bool) {
    if keep_alpha {
        return;
    }
    let has_cutout = pixels.as_chunks::<4>().0.iter().any(|pixel| pixel[3] < 16);
    if fluid || !has_cutout {
        for pixel in pixels.as_chunks_mut::<4>().0 {
            pixel[3] = 255;
        }
    }
}

pub(super) fn sample_colormap(
    map: Option<&[[u8; 3]]>,
    temperature: f32,
    downfall: f32,
) -> Option<[u8; 3]> {
    let map = map?;
    let temperature = temperature.clamp(0.0, 1.0);
    let humidity = (downfall.clamp(0.0, 1.0) * temperature).clamp(0.0, 1.0);
    let x = ((1.0 - temperature) * 255.0) as usize;
    let y = ((1.0 - humidity) * 255.0) as usize;
    let index = (y << 8) | x;
    map.get(index).copied()
}

pub(super) fn decode_png_raw(bytes: &[u8]) -> Option<(usize, usize, Vec<u8>)> {
    let mut decoder = png::Decoder::new(Cursor::new(bytes));
    decoder.set_transformations(
        png::Transformations::EXPAND | png::Transformations::ALPHA | png::Transformations::STRIP_16,
    );
    let mut reader = decoder.read_info().ok()?;
    let mut buffer = vec![0u8; reader.output_buffer_size()];
    let info = reader.next_frame(&mut buffer).ok()?;
    buffer.truncate(info.buffer_size());
    let width = info.width as usize;
    let height = info.height as usize;
    if width == 0 || height == 0 {
        return None;
    }
    let mut out = vec![0u8; width * height * 4];
    for index in 0..width * height {
        let pixel = match info.color_type {
            png::ColorType::Rgba => {
                let base = index * 4;
                if base + 3 < buffer.len() {
                    [
                        buffer[base],
                        buffer[base + 1],
                        buffer[base + 2],
                        buffer[base + 3],
                    ]
                } else {
                    [0, 0, 0, 0]
                }
            }
            png::ColorType::Rgb => {
                let base = index * 3;
                if base + 2 < buffer.len() {
                    [buffer[base], buffer[base + 1], buffer[base + 2], 255]
                } else {
                    [0, 0, 0, 255]
                }
            }
            png::ColorType::Grayscale => {
                let value = *buffer.get(index).unwrap_or(&0);
                [value, value, value, 255]
            }
            png::ColorType::GrayscaleAlpha => {
                let base = index * 2;
                if base + 1 < buffer.len() {
                    let value = buffer[base];
                    [value, value, value, buffer[base + 1]]
                } else {
                    [0, 0, 0, 0]
                }
            }
            png::ColorType::Indexed => [0, 0, 0, 0],
        };
        let dst = index * 4;
        out[dst..dst + 4].copy_from_slice(&pixel);
    }
    Some((width, height, out))
}

pub(super) const PNG_MAX_SIDE: u32 = 8192;
pub(super) const PNG_MAX_BUFFER: usize = 64 * 1024 * 1024;

pub(super) fn png_buffer_size(reader: &png::Reader<Cursor<&[u8]>>) -> Option<usize> {
    let info = reader.info();
    if info.width == 0
        || info.height == 0
        || info.width > PNG_MAX_SIDE
        || info.height > PNG_MAX_SIDE
    {
        return None;
    }
    let size = reader.output_buffer_size();
    if size > PNG_MAX_BUFFER {
        return None;
    }
    Some(size)
}

pub(super) fn decode_png(bytes: &[u8], target: usize) -> Option<Vec<u8>> {
    let mut decoder = png::Decoder::new(Cursor::new(bytes));
    decoder.set_transformations(
        png::Transformations::EXPAND | png::Transformations::ALPHA | png::Transformations::STRIP_16,
    );
    let mut reader = decoder.read_info().ok()?;
    let mut buffer = vec![0u8; png_buffer_size(&reader)?];
    let info = reader.next_frame(&mut buffer).ok()?;
    buffer.truncate(info.buffer_size());
    let width = info.width as usize;
    let height = info.height as usize;
    if width == 0 || height == 0 {
        return None;
    }
    let rgba_at = |x: usize, y: usize| -> [u8; 4] {
        let index = y * width + x;
        match info.color_type {
            png::ColorType::Rgba => {
                let base = index * 4;
                if base + 3 < buffer.len() {
                    [
                        buffer[base],
                        buffer[base + 1],
                        buffer[base + 2],
                        buffer[base + 3],
                    ]
                } else {
                    [0, 0, 0, 0]
                }
            }
            png::ColorType::Rgb => {
                let base = index * 3;
                if base + 2 < buffer.len() {
                    [buffer[base], buffer[base + 1], buffer[base + 2], 255]
                } else {
                    [0, 0, 0, 255]
                }
            }
            png::ColorType::Grayscale => {
                let value = *buffer.get(index).unwrap_or(&0);
                [value, value, value, 255]
            }
            png::ColorType::GrayscaleAlpha => {
                let base = index * 2;
                if base + 1 < buffer.len() {
                    let value = buffer[base];
                    [value, value, value, buffer[base + 1]]
                } else {
                    [0, 0, 0, 0]
                }
            }
            png::ColorType::Indexed => [0, 0, 0, 0],
        }
    };
    let crop_w = width.min(target);
    let crop_h = height.min(target);
    let mut out = vec![0u8; target * target * 4];
    for y in 0..target {
        for x in 0..target {
            let sx = (x * crop_w / target).min(width - 1);
            let sy = (y * crop_h / target).min(height - 1);
            let pixel = rgba_at(sx, sy);
            let dst = (y * target + x) * 4;
            out[dst..dst + 4].copy_from_slice(&pixel);
        }
    }
    Some(out)
}

pub(super) fn decode_png_fit(bytes: &[u8], target: usize) -> Option<(Vec<u8>, u32, u32)> {
    let mut decoder = png::Decoder::new(Cursor::new(bytes));
    decoder.set_transformations(
        png::Transformations::EXPAND | png::Transformations::ALPHA | png::Transformations::STRIP_16,
    );
    let mut reader = decoder.read_info().ok()?;
    let mut buffer = vec![0u8; png_buffer_size(&reader)?];
    let info = reader.next_frame(&mut buffer).ok()?;
    buffer.truncate(info.buffer_size());
    let width = info.width as usize;
    let height = info.height as usize;
    if width == 0 || height == 0 {
        return None;
    }
    let rgba_at = |x: usize, y: usize| -> [u8; 4] {
        let index = y * width + x;
        match info.color_type {
            png::ColorType::Rgba => {
                let base = index * 4;
                if base + 3 < buffer.len() {
                    [
                        buffer[base],
                        buffer[base + 1],
                        buffer[base + 2],
                        buffer[base + 3],
                    ]
                } else {
                    [0, 0, 0, 0]
                }
            }
            png::ColorType::Rgb => {
                let base = index * 3;
                if base + 2 < buffer.len() {
                    [buffer[base], buffer[base + 1], buffer[base + 2], 255]
                } else {
                    [0, 0, 0, 255]
                }
            }
            png::ColorType::Grayscale => {
                let value = *buffer.get(index).unwrap_or(&0);
                [value, value, value, 255]
            }
            png::ColorType::GrayscaleAlpha => {
                let base = index * 2;
                if base + 1 < buffer.len() {
                    let value = buffer[base];
                    [value, value, value, buffer[base + 1]]
                } else {
                    [0, 0, 0, 0]
                }
            }
            png::ColorType::Indexed => [0, 0, 0, 0],
        }
    };
    let mut out = vec![0u8; target * target * 4];
    for y in 0..target {
        let sy = (y * height / target).min(height - 1);
        for x in 0..target {
            let sx = (x * width / target).min(width - 1);
            let pixel = rgba_at(sx, sy);
            let dst = (y * target + x) * 4;
            out[dst..dst + 4].copy_from_slice(&pixel);
        }
    }
    Some((out, width as u32, height as u32))
}

pub(super) fn build_mip_levels(base: &[u8], size: u32) -> Vec<Vec<u8>> {
    let mut levels = Vec::new();
    let mut current = base.to_vec();
    let mut current_size = size as usize;
    levels.push(current.clone());
    while current_size > 1 {
        let next_size = (current_size / 2).max(1);
        let mut next = vec![0u8; next_size * next_size * 4];
        for y in 0..next_size {
            for x in 0..next_size {
                let mut sum = [0u32; 4];
                let mut count = 0u32;
                for dy in 0..2 {
                    for dx in 0..2 {
                        let sx = (x * 2 + dx).min(current_size - 1);
                        let sy = (y * 2 + dy).min(current_size - 1);
                        let src = (sy * current_size + sx) * 4;
                        for channel in 0..4 {
                            sum[channel] += current[src + channel] as u32;
                        }
                        count += 1;
                    }
                }
                let dst = (y * next_size + x) * 4;
                for channel in 0..4 {
                    next[dst + channel] = (sum[channel] / count) as u8;
                }
            }
        }
        current = next;
        current_size = next_size;
        levels.push(current.clone());
    }
    levels
}
