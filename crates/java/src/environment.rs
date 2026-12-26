use chunker_data::McVersion;
use chunker_worldgen::biome::data::BiomeData;
use mcseedr_core::Dimension;
use serde_json::Value;
use std::collections::HashMap;
use std::f32::consts::{PI, TAU};
use std::io::{Cursor, Read, Seek};
use std::path::Path;

#[derive(Clone, Debug)]
enum TrackValue {
    Number(f32),
    Color([f32; 4]),
}

#[derive(Clone, Debug)]
struct Keyframe {
    ticks: i32,
    value: TrackValue,
}

#[derive(Clone, Debug)]
enum Ease {
    Linear,
    Constant,
    Bezier([f32; 4]),
}

#[derive(Clone, Debug)]
struct Track {
    keyframes: Vec<Keyframe>,
    ease: Ease,
}

#[derive(Clone, Debug)]
struct SkyTimeline {
    period: i32,
    tracks: HashMap<String, Track>,
}

#[derive(Clone, Debug)]
pub struct SkyState {
    pub sky_color: [f32; 3],
    pub fog_color: [f32; 3],
    pub cloud_color: [f32; 3],
    pub cloud_alpha: f32,
    pub sunrise_color: [f32; 4],
    pub sun_angle: f32,
    pub moon_angle: f32,
    pub star_angle: f32,
    pub star_brightness: f32,
    pub sky_light: [f32; 3],
    pub ambient_light: [f32; 3],
    pub block_light_tint: [f32; 3],
}

impl SkyState {
    pub fn mixed(&self, other: &Self, share: f32) -> Self {
        let level = |a: f32, b: f32| a + (b - a) * share;
        Self {
            sky_color: toward(self.sky_color, other.sky_color, share),
            fog_color: toward(self.fog_color, other.fog_color, share),
            cloud_color: toward(self.cloud_color, other.cloud_color, share),
            cloud_alpha: level(self.cloud_alpha, other.cloud_alpha),
            sunrise_color: std::array::from_fn(|index| {
                level(self.sunrise_color[index], other.sunrise_color[index])
            }),
            star_brightness: level(self.star_brightness, other.star_brightness),
            sky_light: toward(self.sky_light, other.sky_light, share),
            ambient_light: toward(self.ambient_light, other.ambient_light, share),
            block_light_tint: toward(self.block_light_tint, other.block_light_tint, share),
            ..*self
        }
    }
}

#[derive(Clone, Copy, Debug)]
struct DimensionLook {
    sky: [f32; 3],
    fog: [f32; 3],
    ambient: [f32; 3],
    light: [f32; 3],
    light_factor: f32,
    fog_range: Option<(f32, f32)>,
}

const RAIN_LIGHT: [f32; 3] = rgb(0x7a7aff);
const RAIN_LIGHT_FACTOR: f32 = 0.24;
const RAIN_LIGHT_SHARE: f32 = 0.3125;
const BRIGHTEST_SKY: f32 = 15.0;
const RAIN_SKY: f32 = 4.0;
const RAIN_FOG: [f32; 3] = [0.5, 0.5, 0.6];
const OLD_END_FOG_GAIN: f32 = 0.15;

const fn rgb(color: u32) -> [f32; 3] {
    [
        (color >> 16 & 0xff) as f32 / 255.0,
        (color >> 8 & 0xff) as f32 / 255.0,
        (color & 0xff) as f32 / 255.0,
    ]
}

fn multiply(a: [f32; 3], b: [f32; 4]) -> [f32; 3] {
    std::array::from_fn(|index| a[index] * b[index])
}

fn toward(a: [f32; 3], b: [f32; 3], share: f32) -> [f32; 3] {
    std::array::from_fn(|index| a[index] + (b[index] - a[index]) * share)
}

fn toward_gray([r, g, b]: [f32; 3], brightness: f32, share: f32) -> [f32; 3] {
    let gray = (0.3 * r + 0.59 * g + 0.11 * b) * brightness;
    toward([r, g, b], [gray; 3], share)
}

fn parse_argb(text: &str) -> Option<[f32; 4]> {
    let value = text.trim().trim_start_matches('#');
    let (a, rgb) = if value.len() == 8 {
        (
            u32::from_str_radix(&value[0..2], 16).ok()?,
            u32::from_str_radix(&value[2..8], 16).ok()?,
        )
    } else if value.len() == 6 {
        (255, u32::from_str_radix(value, 16).ok()?)
    } else {
        return None;
    };
    Some([
        ((rgb >> 16) & 0xff) as f32 / 255.0,
        ((rgb >> 8) & 0xff) as f32 / 255.0,
        (rgb & 0xff) as f32 / 255.0,
        a as f32 / 255.0,
    ])
}

fn bezier_ease(u: f32, p: [f32; 4]) -> f32 {
    let x1 = p[0];
    let y1 = p[1];
    let x2 = p[2];
    let y2 = p[3];
    let mut lo = 0.0f32;
    let mut hi = 1.0f32;
    for _ in 0..24 {
        let mid = (lo + hi) * 0.5;
        let inv = 1.0 - mid;
        let x = 3.0 * inv * inv * mid * x1 + 3.0 * inv * mid * mid * x2 + mid * mid * mid;
        if x < u {
            lo = mid;
        } else {
            hi = mid;
        }
    }
    let t = (lo + hi) * 0.5;
    let inv = 1.0 - t;
    3.0 * inv * inv * t * y1 + 3.0 * inv * t * t * y2 + t * t * t
}

fn lerp_value(a: &TrackValue, b: &TrackValue, t: f32) -> TrackValue {
    match (a, b) {
        (TrackValue::Number(x), TrackValue::Number(y)) => TrackValue::Number(x + (y - x) * t),
        (TrackValue::Color(x), TrackValue::Color(y)) => {
            let mut out = [0.0f32; 4];
            for i in 0..4 {
                out[i] = x[i] + (y[i] - x[i]) * t;
            }
            TrackValue::Color(out)
        }
        _ => a.clone(),
    }
}

impl SkyTimeline {
    fn classic() -> Self {
        let mut tracks: HashMap<String, Track> = HashMap::new();
        for ticks in (0..24000).step_by(50).chain([23999]) {
            let day = ticks as f32 / 24000.0 - 0.25;
            let part = day.rem_euclid(1.0);
            let turn = (part * 2.0 + 0.5 - (part * PI).cos() / 2.0) / 3.0;
            let degrees = (turn - part + day) * 360.0;
            let height = (turn * TAU).cos();
            let bright = (height * 2.0 + 0.5).clamp(0.0, 1.0);
            let light = (height * 2.0 + 0.2).clamp(0.0, 1.0) * 0.8 + 0.2;
            let stars = (0.75 - height * 2.0).clamp(0.0, 1.0);
            let glow = (height * 1.25 + 0.5).clamp(0.0, 1.0);
            let glow_alpha = if height.abs() <= 0.4 {
                (1.0 - (1.0 - (glow * PI).sin()) * 0.99).powi(2)
            } else {
                0.0
            };
            let gray = |low: f32, blue: f32| {
                let channel = low + (1.0 - low) * bright;
                TrackValue::Color([channel, channel, blue + (1.0 - blue) * bright, 1.0])
            };
            let cool = light * 0.65 + 0.35;
            for (name, value) in [
                ("sky_color", gray(0.0, 0.0)),
                ("fog_color", gray(0.06, 0.09)),
                ("cloud_color", gray(0.1, 0.15)),
                (
                    "sunrise_sunset_color",
                    TrackValue::Color([glow * 0.3 + 0.7, glow * glow * 0.7 + 0.2, 0.2, glow_alpha]),
                ),
                ("sky_light_color", TrackValue::Color([cool, cool, 1.0, 1.0])),
                ("sky_light_factor", TrackValue::Number(light * 0.95 + 0.05)),
                (
                    "sky_light_level",
                    TrackValue::Number((height.clamp(-0.25, 0.25) * 22.0 + 9.5) / 15.0),
                ),
                ("star_brightness", TrackValue::Number(stars * stars * 0.5)),
                ("sun_angle", TrackValue::Number(degrees)),
                ("star_angle", TrackValue::Number(degrees)),
                ("moon_angle", TrackValue::Number(degrees + 180.0)),
            ] {
                let track = tracks.entry(name.to_string()).or_insert(Track {
                    keyframes: Vec::new(),
                    ease: Ease::Linear,
                });
                track.keyframes.push(Keyframe { ticks, value });
            }
        }
        Self {
            period: 24000,
            tracks,
        }
    }

    fn parse(text: &str) -> Option<Self> {
        let value = serde_json::from_str::<Value>(text).ok()?;
        let period = value
            .get("period_ticks")
            .and_then(Value::as_i64)
            .unwrap_or(24000);
        if !(1..=i64::from(i32::MAX)).contains(&period) {
            return None;
        }
        let period = period as i32;
        let tracks_value = value.get("tracks")?.as_object()?;
        let mut tracks = HashMap::new();
        for (raw_name, raw_track) in tracks_value {
            let name = raw_name
                .strip_prefix("minecraft:visual/")
                .or_else(|| raw_name.strip_prefix("minecraft:gameplay/"))
                .unwrap_or(raw_name)
                .to_string();
            let Some(object) = raw_track.as_object() else {
                continue;
            };
            let ease = match object.get("ease") {
                Some(Value::String(kind)) if kind == "constant" => Ease::Constant,
                Some(Value::Object(map)) => map
                    .get("cubic_bezier")
                    .and_then(Value::as_array)
                    .and_then(|items| {
                        let values: Vec<f32> = items
                            .iter()
                            .filter_map(Value::as_f64)
                            .map(|v| v as f32)
                            .filter(|v| v.is_finite())
                            .collect();
                        (values.len() == 4 && items.len() == 4)
                            .then(|| Ease::Bezier([values[0], values[1], values[2], values[3]]))
                    })
                    .unwrap_or(Ease::Linear),
                _ => Ease::Linear,
            };
            let mut keyframes = Vec::new();
            if let Some(items) = object.get("keyframes").and_then(Value::as_array) {
                for item in items {
                    let ticks = item
                        .get("ticks")
                        .and_then(Value::as_i64)
                        .unwrap_or(0)
                        .clamp(i64::from(i32::MIN), i64::from(i32::MAX))
                        as i32;
                    let value = match item.get("value") {
                        Some(Value::Number(number)) => number
                            .as_f64()
                            .map(|v| v as f32)
                            .filter(|v| v.is_finite())
                            .map(TrackValue::Number),
                        Some(Value::String(text)) => parse_argb(text).map(TrackValue::Color),
                        _ => None,
                    };
                    if let Some(value) = value {
                        keyframes.push(Keyframe { ticks, value });
                    }
                }
            }
            keyframes.sort_by_key(|frame| frame.ticks);
            if !keyframes.is_empty() {
                tracks.insert(name, Track { keyframes, ease });
            }
        }
        Some(Self { period, tracks })
    }

    fn sample(&self, name: &str, ticks: i32) -> Option<TrackValue> {
        let track = self.tracks.get(name)?;
        let frames = &track.keyframes;
        if frames.is_empty() {
            return None;
        }
        if frames.len() == 1 {
            return Some(frames[0].value.clone());
        }
        let period = self.period;
        let t = ticks.rem_euclid(period);
        let mut segments: Vec<(i32, i32, &TrackValue, &TrackValue)> = Vec::new();
        let first = &frames[0];
        let last = &frames[frames.len() - 1];
        segments.push((last.ticks - period, first.ticks, &last.value, &first.value));
        for pair in frames.windows(2) {
            segments.push((pair[0].ticks, pair[1].ticks, &pair[0].value, &pair[1].value));
        }
        segments.push((last.ticks, first.ticks + period, &last.value, &first.value));
        let mut chosen = segments[segments.len() - 1];
        for segment in &segments {
            if t < segment.1 {
                chosen = *segment;
                break;
            }
        }
        let (from_ticks, to_ticks, from_value, to_value) = chosen;
        if t <= from_ticks {
            return Some(from_value.clone());
        }
        if t >= to_ticks {
            return Some(to_value.clone());
        }
        let span = (to_ticks - from_ticks).max(1) as f32;
        let u = (t - from_ticks) as f32 / span;
        let eased = match track.ease {
            Ease::Linear => u,
            Ease::Constant => 0.0,
            Ease::Bezier(points) => bezier_ease(u, points),
        };
        Some(lerp_value(from_value, to_value, eased))
    }

    fn number(&self, name: &str, ticks: i32) -> Option<f32> {
        match self.sample(name, ticks)? {
            TrackValue::Number(value) => Some(value),
            TrackValue::Color(_) => None,
        }
    }

    fn color(&self, name: &str, ticks: i32) -> Option<[f32; 4]> {
        match self.sample(name, ticks)? {
            TrackValue::Color(value) => Some(value),
            TrackValue::Number(_) => None,
        }
    }
}

#[derive(Clone, Debug)]
pub struct EnvironmentColors {
    biome_sky: HashMap<String, [f32; 3]>,
    biome_fog: HashMap<String, [f32; 3]>,
    biome_water_fog: HashMap<String, [f32; 3]>,
    biome_water_fog_end: HashMap<String, f32>,
    biome_ambient_particles: HashMap<String, (String, f32)>,
    biome_climate: HashMap<String, BiomeData>,
    looks: [DimensionLook; 3],
    cloud_height: f32,
    cloud_color: [f32; 3],
    cloud_alpha: f32,
    block_light_tint: [f32; 3],
    timeline: Option<SkyTimeline>,
    pub end_flashes: bool,
    pub source: String,
}

fn dimension_index(dimension: Dimension) -> usize {
    match dimension {
        Dimension::Overworld => 0,
        Dimension::Nether => 1,
        Dimension::End => 2,
    }
}

fn read_text_bounded<R: Read>(mut reader: R, limit: u64) -> Option<String> {
    let mut text = String::new();
    reader
        .by_ref()
        .take(limit.saturating_add(1))
        .read_to_string(&mut text)
        .ok()?;
    ((text.len() as u64) <= limit).then_some(text)
}

fn parse_hex_color(text: &str) -> Option<[f32; 3]> {
    let value = text.trim().trim_start_matches('#');
    let rgb = if value.len() == 8 {
        u32::from_str_radix(value, 16).ok()?
    } else if value.len() == 6 {
        0xff000000 | u32::from_str_radix(value, 16).ok()?
    } else {
        return None;
    };
    Some([
        ((rgb >> 16) & 0xff) as f32 / 255.0,
        ((rgb >> 8) & 0xff) as f32 / 255.0,
        (rgb & 0xff) as f32 / 255.0,
    ])
}

fn parse_color_value(value: &Value) -> Option<[f32; 3]> {
    if let Some(text) = value.as_str() {
        return parse_hex_color(text);
    }
    if let Some(rgb) = value.as_u64() {
        let rgb = u32::try_from(rgb).ok()?;
        return Some([
            ((rgb >> 16) & 0xff) as f32 / 255.0,
            ((rgb >> 8) & 0xff) as f32 / 255.0,
            (rgb & 0xff) as f32 / 255.0,
        ]);
    }
    None
}

fn parse_alpha_value(value: &Value) -> Option<f32> {
    if let Some(text) = value.as_str() {
        return parse_argb(text).map(|color| color[3]);
    }
    if let Some(rgb) = value.as_u64() {
        let argb = u32::try_from(rgb).ok()?;
        return Some(((argb >> 24) & 0xff) as f32 / 255.0);
    }
    None
}

fn find_visual_alpha(value: &Value, key: &str) -> Option<f32> {
    match value {
        Value::Object(map) => {
            if let Some(alpha) = map.get(key).and_then(parse_alpha_value) {
                return Some(alpha);
            }
            map.values().find_map(|child| find_visual_alpha(child, key))
        }
        Value::Array(items) => items.iter().find_map(|child| find_visual_alpha(child, key)),
        _ => None,
    }
}

fn find_visual_color(value: &Value, key: &str) -> Option<[f32; 3]> {
    match value {
        Value::Object(map) => {
            if let Some(color) = map.get(key).and_then(parse_color_value) {
                return Some(color);
            }
            map.values().find_map(|child| find_visual_color(child, key))
        }
        Value::Array(items) => items.iter().find_map(|child| find_visual_color(child, key)),
        _ => None,
    }
}

fn parse_ambient_particles(value: &Value, key: &str) -> Option<(String, f32)> {
    let mut current = value;
    if let Value::Object(map) = value
        && let Some(entry) = map.get(key)
    {
        current = entry;
    }
    let objects: Vec<&Value> = match current {
        Value::Array(items) => items.iter().collect(),
        Value::Object(map) => match map.get("argument") {
            Some(Value::Array(items)) => items.iter().collect(),
            Some(argument) => vec![argument],
            None => vec![current],
        },
        _ => return None,
    };
    for entry in objects {
        let Some(particle) = entry.get("particle").or_else(|| entry.get("options")) else {
            continue;
        };
        let Some(kind) = particle
            .get("type")
            .and_then(Value::as_str)
            .or_else(|| particle.as_str())
        else {
            continue;
        };
        let probability = entry
            .get("probability")
            .and_then(Value::as_f64)
            .unwrap_or(0.0) as f32;
        if probability.is_finite() && probability > 0.0 {
            return Some((kind.to_string(), probability));
        }
    }
    None
}

fn find_ambient_particles(value: &Value, key: &str) -> Option<(String, f32)> {
    match value {
        Value::Object(map) => {
            if let Some(found) = map
                .get(key)
                .and_then(|entry| parse_ambient_particles(entry, key))
            {
                return Some(found);
            }
            map.values()
                .find_map(|child| find_ambient_particles(child, key))
        }
        Value::Array(items) => items
            .iter()
            .find_map(|child| find_ambient_particles(child, key)),
        _ => None,
    }
}

fn find_visual_number(value: &Value, key: &str) -> Option<f32> {
    match value {
        Value::Object(map) => {
            if let Some(number) = map.get(key).and_then(Value::as_f64) {
                let number = number as f32;
                if number.is_finite() {
                    return Some(number);
                }
            }
            map.values()
                .find_map(|child| find_visual_number(child, key))
        }
        Value::Array(items) => items
            .iter()
            .find_map(|child| find_visual_number(child, key)),
        _ => None,
    }
}

fn apply_visual_modifier(value: &Value, base: f32) -> Option<f32> {
    if let Some(number) = value.as_f64() {
        let number = number as f32;
        return number.is_finite().then_some(number);
    }
    let map = value.as_object()?;
    let argument = map.get("argument")?.as_f64()? as f32;
    if !argument.is_finite() {
        return None;
    }
    match map.get("modifier").and_then(Value::as_str) {
        Some("multiply") => Some(base * argument),
        Some("add") => Some(base + argument),
        Some("override") | Some("set") => Some(argument),
        _ => Some(base * argument),
    }
}

fn find_visual_attribute_number(value: &Value, key: &str, base: f32) -> Option<f32> {
    match value {
        Value::Object(map) => {
            if let Some(entry) = map.get(key) {
                return apply_visual_modifier(entry, base);
            }
            map.values()
                .find_map(|child| find_visual_attribute_number(child, key, base))
        }
        Value::Array(items) => items
            .iter()
            .find_map(|child| find_visual_attribute_number(child, key, base)),
        _ => None,
    }
}

impl Default for EnvironmentColors {
    fn default() -> Self {
        Self {
            biome_sky: HashMap::new(),
            biome_fog: HashMap::new(),
            biome_water_fog: HashMap::new(),
            biome_water_fog_end: HashMap::new(),
            biome_ambient_particles: HashMap::new(),
            biome_climate: HashMap::new(),
            looks: [
                DimensionLook {
                    sky: rgb(0x78a7ff),
                    fog: rgb(0xc0d8ff),
                    ambient: rgb(0x0a0a0a),
                    light: [1.0; 3],
                    light_factor: 1.0,
                    fog_range: None,
                },
                DimensionLook {
                    sky: rgb(0x330808),
                    fog: rgb(0x330808),
                    ambient: rgb(0x302821),
                    light: rgb(0x7a7aff),
                    light_factor: 0.0,
                    fog_range: None,
                },
                DimensionLook {
                    sky: [0.0; 3],
                    fog: rgb(0x181318),
                    ambient: rgb(0x3f473f),
                    light: rgb(0xac60cd),
                    light_factor: 0.0,
                    fog_range: None,
                },
            ],
            cloud_height: 192.33,
            cloud_color: [1.0; 3],
            cloud_alpha: 0.8,
            block_light_tint: rgb(0xffd88c),
            timeline: None,
            end_flashes: true,
            source: "built-in 26.3 defaults".to_string(),
        }
    }
}

impl EnvironmentColors {
    fn load_archive<R: Read + Seek>(
        archive: &mut zip::ZipArchive<R>,
        out: &mut Self,
        version: McVersion,
    ) -> usize {
        let names: Vec<String> = archive.file_names().flatten().map(String::from).collect();
        let mut loaded = 0usize;
        for name in names {
            if name.starts_with("data/minecraft/worldgen/biome/") && name.ends_with(".json") {
                let Ok(mut file) = archive.by_name(&name) else {
                    continue;
                };
                let Some(text) = read_text_bounded(&mut file, 16 * 1024 * 1024) else {
                    continue;
                };
                let Ok(value) = serde_json::from_str::<Value>(&text) else {
                    continue;
                };
                let Some(id) = name
                    .rsplit('/')
                    .next()
                    .and_then(|file| file.strip_suffix(".json"))
                else {
                    continue;
                };
                if let Some(sky) = find_visual_color(&value, "minecraft:visual/sky_color")
                    .or_else(|| find_visual_color(&value, "sky_color"))
                {
                    out.biome_sky.insert(id.to_string(), sky);
                }
                let old_fog = || {
                    let gain = if id.split('_').any(|word| word == "end") {
                        OLD_END_FOG_GAIN
                    } else {
                        1.0
                    };
                    find_visual_color(&value, "fog_color").map(|fog| fog.map(|part| part * gain))
                };
                if let Some(fog) =
                    find_visual_color(&value, "minecraft:visual/fog_color").or_else(old_fog)
                {
                    out.biome_fog.insert(id.to_string(), fog);
                }
                if let Some(fog) = find_visual_color(&value, "minecraft:visual/water_fog_color")
                    .or_else(|| find_visual_color(&value, "water_fog_color"))
                {
                    out.biome_water_fog.insert(id.to_string(), fog);
                }
                if let Some(particles) =
                    find_ambient_particles(&value, "minecraft:visual/ambient_particles")
                        .or_else(|| find_ambient_particles(&value, "ambient_particles"))
                        .or_else(|| find_ambient_particles(value.get("effects")?, "particle"))
                {
                    out.biome_ambient_particles
                        .insert(id.to_string(), particles);
                }
                if let Some(end) = find_visual_attribute_number(
                    &value,
                    "minecraft:visual/water_fog_end_distance",
                    96.0,
                )
                .or_else(|| find_visual_number(&value, "water_fog_end_distance"))
                {
                    out.biome_water_fog_end.insert(id.to_string(), end);
                }
                if let Ok(data) = BiomeData::parse(value, version) {
                    out.biome_climate.insert(id.to_string(), data);
                }
                loaded += 1;
                continue;
            }
            let dimension = match name.as_str() {
                "data/minecraft/dimension_type/overworld.json" => Dimension::Overworld,
                "data/minecraft/dimension_type/the_nether.json" => Dimension::Nether,
                "data/minecraft/dimension_type/the_end.json" => Dimension::End,
                _ => continue,
            };
            let Ok(mut file) = archive.by_name(&name) else {
                continue;
            };
            let Some(text) = read_text_bounded(&mut file, 16 * 1024 * 1024) else {
                continue;
            };
            let Ok(value) = serde_json::from_str::<Value>(&text) else {
                continue;
            };
            let color = |plain: &str, visual: &str| {
                find_visual_color(&value, visual).or_else(|| find_visual_color(&value, plain))
            };
            if dimension == Dimension::Overworld {
                if let Some(height) = find_visual_number(&value, "minecraft:visual/cloud_height")
                    .or_else(|| find_visual_number(&value, "cloud_height"))
                    .filter(|height| height.is_finite() && *height > 0.0)
                {
                    out.cloud_height = height;
                }
                if let Some(cloud) = color("cloud_color", "minecraft:visual/cloud_color") {
                    out.cloud_color = cloud;
                }
                if let Some(alpha) = find_visual_alpha(&value, "minecraft:visual/cloud_color")
                    .or_else(|| find_visual_alpha(&value, "cloud_color"))
                {
                    out.cloud_alpha = alpha;
                }
            }
            if let Some(tint) = color("block_light_tint", "minecraft:visual/block_light_tint") {
                out.block_light_tint = tint;
            }
            let look = &mut out.looks[dimension_index(dimension)];
            for (slot, name) in [
                (&mut look.sky, "sky_color"),
                (&mut look.fog, "fog_color"),
                (&mut look.ambient, "ambient_light_color"),
                (&mut look.light, "sky_light_color"),
            ] {
                if let Some(found) = color(name, &format!("minecraft:visual/{name}")) {
                    *slot = found;
                }
            }
            if let Some(factor) = find_visual_number(&value, "minecraft:visual/sky_light_factor") {
                look.light_factor = factor;
            }
            let start = find_visual_number(&value, "minecraft:visual/fog_start_distance")
                .or_else(|| find_visual_number(&value, "fog_start_distance"));
            let end = find_visual_number(&value, "minecraft:visual/fog_end_distance")
                .or_else(|| find_visual_number(&value, "fog_end_distance"));
            if let (Some(start), Some(end)) = (start, end)
                && start.is_finite()
                && end.is_finite()
                && start >= 0.0
                && end > start
            {
                look.fog_range = Some((start, end));
            }
        }
        loaded
    }

    fn embedded_inner_jar<R: Read + Seek>(archive: &mut zip::ZipArchive<R>) -> Option<Vec<u8>> {
        let names: Vec<String> = archive.file_names().flatten().map(String::from).collect();
        let inner = names
            .into_iter()
            .find(|name| name.starts_with("META-INF/versions/") && name.ends_with(".jar"))?;
        let mut bytes = Vec::new();
        let limit = 64 * 1024 * 1024u64;
        archive
            .by_name(&inner)
            .ok()?
            .take(limit.saturating_add(1))
            .read_to_end(&mut bytes)
            .ok()?;
        ((bytes.len() as u64) <= limit).then_some(bytes)
    }

    pub fn open(version: McVersion, server_jar: Option<&Path>, client_jar: Option<&Path>) -> Self {
        let mut colors = server_jar
            .and_then(|jar| Self::load_server_jar(jar, version))
            .unwrap_or_default();
        colors.load_generated_worldgen(version);
        colors.end_flashes = version >= McVersion::V1_21_9;
        if !client_jar.is_some_and(|jar| colors.load_timeline_from_client_jar(jar)) {
            colors.timeline = Some(SkyTimeline::classic());
        }
        colors
    }

    fn load_server_jar(path: &Path, version: McVersion) -> Option<Self> {
        let file = std::fs::File::open(path).ok()?;
        let mut archive = zip::ZipArchive::new(file).ok()?;
        let mut out = Self::default();
        let mut loaded = Self::load_archive(&mut archive, &mut out, version);
        if loaded == 0
            && let Some(bytes) = Self::embedded_inner_jar(&mut archive)
            && let Ok(mut inner) = zip::ZipArchive::new(Cursor::new(bytes))
        {
            loaded = Self::load_archive(&mut inner, &mut out, version);
        }
        out.source = format!("{} ({} biomes, dimension types)", path.display(), loaded);
        (loaded > 0).then_some(out)
    }

    fn load_generated_worldgen(&mut self, version: McVersion) -> bool {
        let Some(bytes) = chunker_data::vanilla::generated_worldgen_bytes(version) else {
            return false;
        };
        let Ok(mut archive) = zip::ZipArchive::new(Cursor::new(bytes)) else {
            return false;
        };
        let loaded = Self::load_archive(&mut archive, self, version);
        if loaded > 0 {
            self.source = format!("{} + generated {} worldgen tables", self.source, version);
            true
        } else {
            false
        }
    }

    fn load_timeline_from_client_jar(&mut self, path: &Path) -> bool {
        let Ok(file) = std::fs::File::open(path) else {
            return false;
        };
        let Ok(mut archive) = zip::ZipArchive::new(file) else {
            return false;
        };
        let Ok(mut entry) = archive.by_name("data/minecraft/timeline/day.json") else {
            return false;
        };
        let Some(text) = read_text_bounded(&mut entry, 16 * 1024 * 1024) else {
            return false;
        };
        let Some(timeline) = SkyTimeline::parse(&text) else {
            return false;
        };
        self.timeline = Some(timeline);
        self.source = format!("{} + day.json timeline", self.source);
        true
    }

    pub fn sky_state(
        &self,
        dimension: Dimension,
        biome: &str,
        time_of_day: f32,
        rain: f32,
    ) -> SkyState {
        let time = if time_of_day.is_finite() {
            time_of_day.rem_euclid(1.0)
        } else {
            0.0
        };
        let ticks = (time * 24000.0).round() as i32;
        let look = &self.looks[dimension_index(dimension)];
        let mut state = SkyState {
            sky_color: self.sky_color(dimension, biome),
            fog_color: self.fog_color(dimension, biome),
            cloud_color: self.cloud_color,
            cloud_alpha: self.cloud_alpha,
            sunrise_color: [0.0; 4],
            sun_angle: (270.0 + time * 360.0) % 360.0,
            moon_angle: (270.0 + time * 360.0 + 180.0) % 360.0,
            star_angle: (270.0 + time * 360.0) % 360.0,
            star_brightness: 0.0,
            sky_light: look.light.map(|channel| channel * look.light_factor),
            ambient_light: look.ambient,
            block_light_tint: self.block_light_tint,
        };
        if dimension != Dimension::Overworld {
            return state;
        }
        let light = self.follow_timeline(&mut state, ticks);
        let rain = rain.clamp(0.0, 1.0);
        let (light_color, light_factor) = light;
        let light_color = toward(light_color, RAIN_LIGHT, RAIN_LIGHT_SHARE * rain);
        let light_factor =
            light_factor + (RAIN_LIGHT_FACTOR - light_factor) * RAIN_LIGHT_SHARE * rain;
        state.sky_light = light_color.map(|channel| channel * light_factor);
        state.sky_color = toward_gray(state.sky_color, 0.6, 0.75 * rain);
        state.cloud_color = toward_gray(state.cloud_color, 0.24, 0.5 * rain);
        state.star_brightness *= 1.0 - rain;
        let dim = toward([1.0; 3], RAIN_FOG, rain);
        for index in 0..3 {
            state.fog_color[index] *= dim[index];
            state.sunrise_color[index] *= dim[index];
        }
        state
    }

    pub fn sky_darkness(&self, time_of_day: f32, rain: f32) -> i32 {
        let ticks = (time_of_day.rem_euclid(1.0) * 24000.0).round() as i32;
        let timeline = self.timeline.as_ref();
        let share = timeline.and_then(|timeline| timeline.number("sky_light_level", ticks));
        let level = share.unwrap_or(1.0) * BRIGHTEST_SKY;
        let level = level + (RAIN_SKY - level) * RAIN_LIGHT_SHARE * rain.clamp(0.0, 1.0);
        (BRIGHTEST_SKY - level) as i32
    }

    fn follow_timeline(&self, state: &mut SkyState, ticks: i32) -> ([f32; 3], f32) {
        let look = &self.looks[dimension_index(Dimension::Overworld)];
        let (mut light_color, mut light_factor) = (look.light, look.light_factor);
        let Some(timeline) = &self.timeline else {
            return (light_color, light_factor);
        };
        if let Some(color) = timeline.color("sky_color", ticks) {
            state.sky_color = multiply(state.sky_color, color);
        }
        if let Some(color) = timeline.color("fog_color", ticks) {
            state.fog_color = multiply(state.fog_color, color);
        }
        if let Some(color) = timeline.color("cloud_color", ticks) {
            state.cloud_color = multiply(state.cloud_color, color);
            state.cloud_alpha = (state.cloud_alpha * color[3]).clamp(0.0, 1.0);
        }
        if let Some(color) = timeline.color("sunrise_sunset_color", ticks) {
            state.sunrise_color = color;
        }
        if let Some(value) = timeline.number("sun_angle", ticks) {
            state.sun_angle = value;
        }
        if let Some(value) = timeline.number("moon_angle", ticks) {
            state.moon_angle = value;
        }
        if let Some(value) = timeline.number("star_angle", ticks) {
            state.star_angle = value;
        }
        if let Some(value) = timeline.number("star_brightness", ticks) {
            state.star_brightness = value;
        }
        if let Some(color) = timeline.color("sky_light_color", ticks) {
            light_color = multiply(light_color, color);
        }
        if let Some(value) = timeline.number("sky_light_factor", ticks) {
            light_factor *= value;
        }
        (light_color, light_factor)
    }

    fn biome_key(biome: &str) -> &str {
        let trimmed = biome.strip_prefix("minecraft:").unwrap_or(biome);
        trimmed.rsplit('/').next().unwrap_or(trimmed)
    }

    pub fn sky_color(&self, dimension: Dimension, biome: &str) -> [f32; 3] {
        match dimension {
            Dimension::Overworld => {
                let own = self.biome_sky.get(Self::biome_key(biome)).copied();
                own.unwrap_or(self.looks[0].sky)
            }
            Dimension::Nether => self.fog_color(dimension, biome),
            Dimension::End => self.looks[2].sky,
        }
    }

    pub fn fog_color(&self, dimension: Dimension, biome: &str) -> [f32; 3] {
        let own = self.biome_fog.get(Self::biome_key(biome)).copied();
        own.unwrap_or(self.looks[dimension_index(dimension)].fog)
    }

    pub fn fog_range(&self, dimension: Dimension) -> Option<(f32, f32)> {
        self.looks[dimension_index(dimension)].fog_range
    }

    pub fn water_fog_color(&self, dimension: Dimension, biome: &str) -> [f32; 3] {
        let key = Self::biome_key(biome);
        match dimension {
            Dimension::Overworld => self.biome_water_fog.get(key).copied().unwrap_or([
                5.0 / 255.0,
                5.0 / 255.0,
                51.0 / 255.0,
            ]),
            _ => [5.0 / 255.0, 5.0 / 255.0, 51.0 / 255.0],
        }
    }

    pub fn water_fog_range(&self, dimension: Dimension, biome: &str) -> (f32, f32) {
        let key = Self::biome_key(biome);
        let end = match dimension {
            Dimension::Overworld => self.biome_water_fog_end.get(key).copied().unwrap_or(96.0),
            _ => 96.0,
        };
        (-8.0, end)
    }

    pub fn ambient_particle(&self, biome: &str) -> Option<(&str, f32)> {
        let key = Self::biome_key(biome);
        self.biome_ambient_particles
            .get(key)
            .map(|(kind, probability)| (kind.as_str(), *probability))
    }

    pub fn biome_precipitates(&self, biome: &str) -> bool {
        self.biome_climate
            .get(Self::biome_key(biome))
            .is_some_and(|data| data.climate.has_precipitation)
    }

    pub fn cloud_height(&self) -> f32 {
        self.cloud_height
    }

    pub fn biome_snows(&self, biome: &str, x: i32, y: i32, z: i32) -> bool {
        self.biome_climate
            .get(Self::biome_key(biome))
            .is_some_and(|data| {
                data.climate.has_precipitation && data.cold_enough_to_snow(x, y, z, 63)
            })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn close(actual: [f32; 3], rgb: [u8; 3]) -> bool {
        actual
            .iter()
            .zip(rgb)
            .all(|(a, b)| (a - b as f32 / 255.0).abs() < 0.002)
    }

    #[test]
    fn colors_parse_from_strings_and_numbers() {
        let hex = parse_color_value(&json!("#78a7ff")).unwrap();
        let number = parse_color_value(&json!(0x78a7ffu32)).unwrap();
        assert!(close(hex, [120, 167, 255]));
        assert!(close(number, [120, 167, 255]));
        let argb = parse_color_value(&json!("#ccffffff")).unwrap();
        assert!(close(argb, [255, 255, 255]));
    }

    #[test]
    fn cloud_layer_uses_jar_defaults() {
        let colors = EnvironmentColors::default();
        assert!((colors.cloud_height() - 192.33).abs() < 0.01);
        let state = colors.sky_state(Dimension::Overworld, "minecraft:plains", 0.62, 0.0);
        assert!((state.cloud_alpha - 0.8).abs() < 0.01);
    }

    #[test]
    fn timeline_rejects_bad_period_and_sorts_keyframes() {
        assert!(SkyTimeline::parse(r#"{"period_ticks":0,"tracks":{}}"#).is_none());
        assert!(SkyTimeline::parse(r#"{"period_ticks":-24000,"tracks":{}}"#).is_none());
        let timeline = SkyTimeline::parse(
            r#"{"period_ticks":100,"tracks":{"sun_angle":{"ease":"linear","keyframes":[{"ticks":80,"value":200.0},{"ticks":20,"value":40.0}]}}}"#,
        )
        .unwrap();
        assert_eq!(timeline.number("sun_angle", 20), Some(40.0));
        assert_eq!(timeline.number("sun_angle", 80), Some(200.0));
        assert_eq!(timeline.number("sun_angle", 50), Some(120.0));
    }

    #[test]
    fn the_classic_day_matches_the_official_timeline() {
        let jar = mcseedr_core::cache::default_jars_dir().join("26.3/client-26.3.jar");
        let mut official = EnvironmentColors::default();
        if !official.load_timeline_from_client_jar(&jar) {
            return;
        }
        let classic = EnvironmentColors {
            timeline: Some(SkyTimeline::classic()),
            ..Default::default()
        };
        for hour in 0..48 {
            let state = |from: &EnvironmentColors| {
                let sky = from.sky_state(Dimension::Overworld, "plains", hour as f32 / 48.0, 0.0);
                let turn = |degrees: f32| degrees.to_radians().sin_cos();
                let mut all = vec![
                    sky.star_brightness,
                    turn(sky.sun_angle).0,
                    turn(sky.sun_angle).1,
                ];
                all.extend([turn(sky.moon_angle).0, turn(sky.star_angle).1]);
                all.extend(sky.sky_color);
                all.extend(sky.fog_color);
                all.extend(sky.cloud_color);
                all.extend(sky.sky_light);
                all.push(sky.sunrise_color[3]);
                all
            };
            for (index, (old, new)) in state(&classic).iter().zip(state(&official)).enumerate() {
                assert!((old - new).abs() < 0.06, "{hour} {index}: {old} {new}");
            }
            let dark = |from: &EnvironmentColors| from.sky_darkness(hour as f32 / 48.0, 0.0);
            assert!((dark(&classic) - dark(&official)).abs() <= 1, "{hour}");
        }
        for (time, rain, dark) in [(0.25, 0.0, 0), (0.25, 1.0, 3), (0.75, 0.0, 11)] {
            assert_eq!(classic.sky_darkness(time, rain), dark);
        }
    }

    #[test]
    fn sky_light_combines_the_dimension_and_the_time_of_day() {
        let timeline = SkyTimeline::parse(
            r##"{"period_ticks":24000,"tracks":{"minecraft:visual/sky_light_factor":{"modifier":"multiply","keyframes":[{"ticks":0,"value":0.24},{"ticks":24000,"value":0.24}]},"minecraft:visual/sky_light_color":{"modifier":"multiply","keyframes":[{"ticks":0,"value":"#7a7aff"},{"ticks":24000,"value":"#7a7aff"}]}}}"##,
        )
        .unwrap();
        assert_eq!(timeline.number("sky_light_factor", 12000), Some(0.24));
        let colors = EnvironmentColors {
            timeline: Some(timeline),
            ..Default::default()
        };
        let state = colors.sky_state(Dimension::Overworld, "plains", 0.75, 0.0);
        assert!((state.sky_light[0] - 122.0 / 255.0 * 0.24).abs() < 0.001);
        assert!((state.sky_light[2] - 0.24).abs() < 0.001);
        assert!(close(state.ambient_light, [10; 3]));
        let nether = colors.sky_state(Dimension::Nether, "nether_wastes", 0.75, 1.0);
        assert_eq!(nether.sky_light, [0.0; 3]);
        assert!(close(nether.ambient_light, [48, 40, 33]));
    }

    #[test]
    fn rain_turns_the_day_gray() {
        let colors = EnvironmentColors::default();
        let state = |rain| colors.sky_state(Dimension::Overworld, "plains", 0.25, rain);
        let (dry, half, wet) = (state(0.0), state(0.5), state(1.0));
        let [r, g, b] = dry.sky_color;
        let gray = (0.3 * r + 0.59 * g + 0.11 * b) * 0.6;
        assert!((wet.sky_color[0] - (r * 0.25 + gray * 0.75)).abs() < 1e-5);
        assert!((wet.fog_color[2] - dry.fog_color[2] * 0.6).abs() < 1e-5);
        assert!((wet.sky_light[2] - (1.0 - 0.76 * 0.3125)).abs() < 1e-5);
        for channel in 0..3 {
            let middle = (dry.sky_color[channel] + wet.sky_color[channel]) * 0.5;
            assert!((half.sky_color[channel] - middle).abs() < 1e-5);
        }
    }

    #[test]
    fn generated_118_tables_supply_biomes_dimensions_and_climate() {
        let mut colors = EnvironmentColors::default();
        assert!(colors.load_generated_worldgen(McVersion::V1_18_2));
        assert!(colors.source.contains("generated"));
        assert!(close(
            colors.sky_color(Dimension::Overworld, "minecraft:plains"),
            [120, 167, 255]
        ));
        assert!(close(
            colors.fog_color(Dimension::Overworld, "minecraft:plains"),
            [192, 216, 255]
        ));
        assert!(close(
            colors.fog_color(Dimension::Nether, "minecraft:nether_wastes"),
            [51, 8, 8]
        ));
        assert!(colors.biome_precipitates("minecraft:plains"));
        assert!(colors.biome_precipitates("minecraft:swamp"));
        assert!(!colors.biome_precipitates("minecraft:the_end"));
        assert!(colors.biome_snows("minecraft:snowy_plains", 0, 63, 0));
        assert!(!colors.biome_snows("minecraft:swamp", 0, 63, 0));
        assert!(colors.fog_range(Dimension::Nether).is_none());
        let forest = colors.ambient_particle("minecraft:warped_forest");
        assert_eq!(forest, Some(("minecraft:warped_spore", 0.01428)));
        assert!(colors.ambient_particle("minecraft:plains").is_none());
    }

    #[test]
    fn cached_server_jars_match_jar_biome_data() {
        let cache = mcseedr_core::default_cache_dir();
        let jar_263 = cache.join("26.3").join("server-26.3.jar");
        if jar_263.is_file() {
            let colors = EnvironmentColors::load_server_jar(&jar_263, McVersion::V26_3).unwrap();
            assert!(close(
                colors.sky_color(Dimension::Overworld, "minecraft:plains"),
                [120, 167, 255]
            ));
            assert!(close(
                colors.fog_color(Dimension::Nether, "minecraft:warped_forest"),
                [26, 5, 26]
            ));
            assert!(close(
                colors.fog_color(Dimension::End, "minecraft:the_end"),
                [24, 19, 24]
            ));
            let end = colors.sky_state(Dimension::End, "minecraft:the_end", 0.0, 0.0);
            assert!(close(end.ambient_light, [63, 71, 63]));
            assert!(close(end.block_light_tint, [255, 216, 140]));
            let (start, end) = colors.fog_range(Dimension::Nether).unwrap();
            assert!((start - 10.0).abs() < 0.01 && (end - 96.0).abs() < 0.01);
            assert!(colors.biome_precipitates("minecraft:plains"));
            assert!(!colors.biome_precipitates("minecraft:warped_forest"));
            assert!(colors.biome_snows("minecraft:snowy_plains", 0, 63, 0));
            assert!(!colors.biome_snows("minecraft:swamp", 0, 63, 0));
            assert!(colors.sky_color(Dimension::Nether, "minecraft:nether_wastes")[0] > 0.19);
            assert!(close(
                colors.water_fog_color(Dimension::Overworld, "minecraft:warm_ocean"),
                [4, 31, 51]
            ));
            assert!(close(
                colors.water_fog_color(Dimension::Overworld, "minecraft:plains"),
                [5, 5, 51]
            ));
            let (warm_start, warm_end) =
                colors.water_fog_range(Dimension::Overworld, "minecraft:warm_ocean");
            assert!((warm_start + 8.0).abs() < 0.01 && (warm_end - 96.0).abs() < 0.01);
            let (swamp_start, swamp_end) =
                colors.water_fog_range(Dimension::Overworld, "minecraft:swamp");
            assert!((swamp_start + 8.0).abs() < 0.01 && (swamp_end - 81.6).abs() < 0.05);
            let (kind, probability) = colors
                .ambient_particle("minecraft:basalt_deltas")
                .expect("basalt deltas ambient particles");
            assert_eq!(kind, "minecraft:white_ash");
            assert!((probability - 0.118093334).abs() < 1e-6);
            let (kind, probability) = colors
                .ambient_particle("minecraft:crimson_forest")
                .expect("crimson forest ambient particles");
            assert_eq!(kind, "minecraft:crimson_spore");
            assert!((probability - 0.025).abs() < 1e-6);
            let (kind, probability) = colors
                .ambient_particle("minecraft:soul_sand_valley")
                .expect("soul sand valley ambient particles");
            assert_eq!(kind, "minecraft:ash");
            assert!((probability - 0.00625).abs() < 1e-6);
            let (kind, probability) = colors
                .ambient_particle("minecraft:warped_forest")
                .expect("warped forest ambient particles");
            assert_eq!(kind, "minecraft:warped_spore");
            assert!((probability - 0.01428).abs() < 1e-6);
            assert!(colors.ambient_particle("minecraft:plains").is_none());
        }
        let jar_1201 = cache.join("1.20.1").join("server-1.20.1.jar");
        if jar_1201.is_file() {
            let colors = EnvironmentColors::load_server_jar(&jar_1201, McVersion::V1_20_1).unwrap();
            assert!(close(
                colors.sky_color(Dimension::Overworld, "minecraft:plains"),
                [120, 167, 255]
            ));
            assert!(close(
                colors.fog_color(Dimension::Nether, "minecraft:nether_wastes"),
                [51, 8, 8]
            ));
            assert!(close(
                colors.fog_color(Dimension::End, "minecraft:the_end"),
                [24, 19, 24]
            ));
            assert!(colors.biome_precipitates("minecraft:swamp"));
            assert!(!colors.biome_precipitates("minecraft:crimson_forest"));
            let deltas = colors.ambient_particle("minecraft:basalt_deltas");
            assert_eq!(deltas, Some(("minecraft:white_ash", 0.118_093_334)));
        }
        let jar_261 = cache.join("26.1").join("server-26.1.jar");
        if jar_261.is_file() {
            let colors = EnvironmentColors::load_server_jar(&jar_261, McVersion::V26_1).unwrap();
            assert!(close(
                colors.sky_color(Dimension::Overworld, "minecraft:plains"),
                [120, 167, 255]
            ));
            assert!(colors.biome_precipitates("minecraft:plains"));
        }
    }
}
