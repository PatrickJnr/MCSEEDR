use super::*;

pub(super) const MOON_PHASES: [&str; 8] = [
    "full_moon",
    "waning_gibbous",
    "third_quarter",
    "waning_crescent",
    "new_moon",
    "waxing_crescent",
    "first_quarter",
    "waxing_gibbous",
];

pub(super) fn drawn_without_blending(name: &str) -> bool {
    matches!(
        name,
        "respawn_anchor_top" | "crimson_roots_pot" | "frogspawn"
    )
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
    let mut buffer = vec![0u8; png_buffer_size(&reader)?];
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
    reader
        .output_buffer_size()
        .filter(|size| *size <= PNG_MAX_BUFFER)
}

pub(super) fn decode_png_fit(bytes: &[u8], target: usize) -> Option<(Vec<u8>, u32, u32)> {
    let (width, height, pixels) = decode_png_raw(bytes)?;
    let mut out = Vec::with_capacity(target * target * 4);
    for y in 0..target {
        let sy = y * height / target;
        for x in 0..target {
            let src = (sy * width + x * width / target) * 4;
            out.extend_from_slice(&pixels[src..src + 4]);
        }
    }
    Some((out, width as u32, height as u32))
}
