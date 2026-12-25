//! Biome definitions (`worldgen/biome/*.json`) and the climate helpers used during generation.

use std::sync::OnceLock;

use anyhow::{Context, Result, bail};
use chunker_data::McVersion;
use serde_json::Value;

use crate::codec::{self, field};
use crate::noise::SimplexNoise;
use crate::random::{AnyRandom, LegacyRandom, WorldgenRandom};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TemperatureModifier {
    None,
    Frozen,
}

#[derive(Clone, Debug)]
pub struct BiomeClimate {
    pub has_precipitation: bool,
    pub temperature: f32,
    pub temperature_modifier: TemperatureModifier,
    pub downfall: f32,
}

/// Parsed biome. Generation settings (carvers/features) are added by later stages.
#[derive(Clone, Debug)]
pub struct BiomeData {
    pub climate: BiomeClimate,
    pub json: Value,
    version: McVersion,
}

impl BiomeData {
    pub fn parse(json: Value, version: McVersion) -> Result<Self> {
        let modifier = match json.get("temperature_modifier").and_then(Value::as_str) {
            None | Some("none") => TemperatureModifier::None,
            Some("frozen") => TemperatureModifier::Frozen,
            Some(m) => bail!("unknown temperature modifier {m}"),
        };
        let has_precipitation = match json.get("has_precipitation") {
            Some(value) => codec::as_bool(value).context("has_precipitation")?,
            None => field(&json, "precipitation")?.as_str().context("precipitation")? != "none",
        };
        let climate = BiomeClimate {
            has_precipitation,
            temperature: codec::f32_field(&json, "temperature")?,
            temperature_modifier: modifier,
            downfall: codec::f32_field(&json, "downfall")?,
        };
        Ok(Self { climate, json, version })
    }

    /// `TemperatureModifier.modifyTemperature`.
    fn modify_temperature(&self, x: i32, z: i32, base: f32) -> f32 {
        match self.climate.temperature_modifier {
            TemperatureModifier::None => base,
            TemperatureModifier::Frozen => {
                let n = noises(self.version);
                let large = n.frozen_times_7(x as f64 * 0.05, z as f64 * 0.05);
                let edge = n.biome_info(x as f64 * 0.2, z as f64 * 0.2);
                if large + edge < 0.3 {
                    let small = n.biome_info(x as f64 * 0.09, z as f64 * 0.09);
                    if small < 0.8 {
                        return 0.2;
                    }
                }
                base
            }
        }
    }

    /// `Biome.getHeightAdjustedTemperature` (the vanilla cache does not change results).
    pub fn temperature(&self, x: i32, y: i32, z: i32, sea_level: i32) -> f32 {
        let adjusted = self.modify_temperature(x, z, self.climate.temperature);
        let snow_level = sea_level + 17;
        if y > snow_level {
            let v = noises(self.version)
                .temperature
                .get2((x as f32 / 8.0) as f64, (z as f32 / 8.0) as f64)
                * 8.0;
            adjusted - (v + y as f32 - snow_level as f32) * 0.05 / 40.0
        } else {
            adjusted
        }
    }

    pub fn warm_enough_to_rain(&self, x: i32, y: i32, z: i32, sea_level: i32) -> bool {
        self.temperature(x, y, z, sea_level) >= 0.15
    }

    pub fn cold_enough_to_snow(&self, x: i32, y: i32, z: i32, sea_level: i32) -> bool {
        !self.warm_enough_to_rain(x, y, z, sea_level)
    }

    pub fn should_melt_frozen_ocean_iceberg_slightly(&self, x: i32, y: i32, z: i32, sea_level: i32) -> bool {
        self.temperature(x, y, z, sea_level) > 0.1
    }
}

/// `Biome.TEMPERATURE_NOISE`, `FROZEN_TEMPERATURE_NOISE`, `BIOME_INFO_NOISE`.
pub struct BiomeNoises {
    pub temperature: SimplexNoise,
    frozen: [SimplexNoise; 3],
    biome_info: SimplexNoise,
    /// `PerlinSimplexNoise` returned doubles up to 26.2, `SimplexNoise` returns floats.
    doubles: bool,
}

impl BiomeNoises {
    pub fn biome_info(&self, x: f64, z: f64) -> f64 {
        let value = self.biome_info.value2(x, z);
        if self.doubles { value } else { value as f32 as f64 }
    }

    /// The three simplex layers of the frozen ocean, times 7.
    fn frozen_times_7(&self, x: f64, z: f64) -> f64 {
        const FREQUENCIES: [f64; 3] = [1.0, 0.5, 0.25];
        let layers = self.frozen.iter().zip(FREQUENCIES);
        if self.doubles {
            let mut amplitude = 1.0 / 7.0;
            let mut v = 0.0f64;
            for (n, freq) in layers {
                v += n.value2(x * freq, z * freq) * amplitude;
                amplitude *= 2.0;
            }
            v * 7.0
        } else {
            let mut v = 0.0f32;
            for ((n, freq), amp) in layers.zip([0.14285715f32, 0.2857143, 0.5714286]) {
                v += amp * n.get2(x * freq, z * freq);
            }
            (v * 7.0) as f64
        }
    }
}

pub fn noises(version: McVersion) -> &'static BiomeNoises {
    static DOUBLES: OnceLock<BiomeNoises> = OnceLock::new();
    static FLOATS: OnceLock<BiomeNoises> = OnceLock::new();
    let doubles = version < McVersion::V26_3;
    let cell = if doubles { &DOUBLES } else { &FLOATS };
    cell.get_or_init(|| {
        let simplex = |random: &mut WorldgenRandom| SimplexNoise::new_discard_offset(random, true);
        let wg = |seed: i64| WorldgenRandom::new(AnyRandom::Legacy(LegacyRandom::new(seed)));
        let mut frozen = wg(3456);
        BiomeNoises {
            temperature: simplex(&mut wg(1234)),
            frozen: std::array::from_fn(|_| simplex(&mut frozen)),
            biome_info: simplex(&mut wg(2345)),
            doubles,
        }
    })
}
