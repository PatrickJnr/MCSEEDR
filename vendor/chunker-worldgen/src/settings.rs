//! `NoiseGeneratorSettings` (`worldgen/noise_settings/*.json`).

use std::sync::Arc;

use anyhow::{Context, Result, bail};
use chunker_data::blocks::BlockState;
use chunker_data::{Identifier, McVersion};
use serde_json::{Value, json};

use crate::codec::{self, field, i32_field};
use crate::density::Df;
use crate::registry::WorldgenRegistries;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct NoiseSettings {
    pub min_y: i32,
    pub height: i32,
}

#[derive(Clone)]
pub struct NoiseRouter {
    pub temperature: Df,
    pub vegetation: Df,
    pub continents: Df,
    pub erosion: Df,
    pub depth: Df,
    pub ridges: Df,
    pub chunk_surface_level: Df,
    pub final_density: Df,
}

/// `Aquifer.Config`.
#[derive(Clone)]
pub struct AquiferConfig {
    pub barrier: Df,
    pub fluid_level_floodedness: Df,
    pub fluid_level_spread: Df,
    pub lava: Df,
    pub exclusion: Df,
    pub surface_level: Df,
}

pub struct NoiseGeneratorSettings {
    pub id: Identifier,
    pub noise: NoiseSettings,
    /// The block of the bare terrain; air since 26.4, where the material rule places every block.
    pub default_block: BlockState,
    pub default_fluid: BlockState,
    pub router: NoiseRouter,
    /// Material rule as raw JSON (or registry id string); compiled by the material system.
    pub material_rule: Value,
    pub spawn_target: Value,
    pub sea_level: i32,
    pub disable_mob_generation: bool,
    pub aquifers: Option<AquiferConfig>,
    pub legacy_random_source: bool,
}

fn slide_side(noise: &Value, name: &str) -> Option<(f64, i32, i32)> {
    let side = noise.get(name)?;
    let whole = |value: &Value, name: &str| Some(value.get(name)?.as_i64()? as i32);
    let (size, offset) = (whole(side, "size")?, whole(side, "offset")?);
    let cell = whole(noise, "size_vertical")? * 4;
    let target = side.get("target")?.as_f64()?;
    (size > 0).then_some((target, offset * cell, (offset + size) * cell))
}

fn slide_toward(density: Value, target: f64, from: (i32, f64), to: (i32, f64)) -> Value {
    serde_json::json!({
        "type": "minecraft:add",
        "argument1": target,
        "argument2": {
            "type": "minecraft:mul",
            "argument1": {
                "type": "minecraft:y_clamped_gradient",
                "from_y": from.0,
                "from_value": from.1,
                "to_y": to.0,
                "to_value": to.1
            },
            "argument2": {
                "type": "minecraft:add",
                "argument1": -target,
                "argument2": density
            }
        }
    })
}

fn own_base_noise(name: &str, noise: &Value) -> Option<Value> {
    let number = |value: &Value, name: &str| value.get(name)?.as_f64();
    let sampling = noise.get("sampling")?;
    let width = number(noise, "size_horizontal")? * 4.0;
    let height = number(noise, "size_vertical")? * 4.0;
    let base = serde_json::json!({
        "type": "minecraft:old_blended_noise",
        "xz_scale": number(sampling, "xz_scale")? / width,
        "y_scale": number(sampling, "y_scale")? / height,
        "xz_factor": number(sampling, "xz_factor")?,
        "y_factor": number(sampling, "y_factor")?,
        "smear_scale_multiplier": height
    });
    let flat = number(noise.get("terrain_shaper")?, "factor") == Some(0.0);
    match name {
        "minecraft:overworld/sloped_cheese" if flat => Some(base),
        "minecraft:end/sloped_cheese" => Some(serde_json::json!({
            "type": "minecraft:add",
            "argument1": { "type": "minecraft:end_islands" },
            "argument2": base
        })),
        _ => None,
    }
}

fn expand_old_router(value: &Value, noise: &Value, settings: &NoiseSettings) -> Value {
    match value {
        Value::String(name) => own_base_noise(name, noise).unwrap_or_else(|| value.clone()),
        Value::Object(map) => {
            let mut parts: serde_json::Map<String, Value> = map
                .iter()
                .map(|(key, part)| (key.clone(), expand_old_router(part, noise, settings)))
                .collect();
            let kind = map.get("type").and_then(Value::as_str).unwrap_or("");
            match kind.trim_start_matches("minecraft:") {
                "slide" => {}
                "interpolated" => {
                    // Up to 26.2 the noise settings hold the cell size; the End has cells of 8x4.
                    for (cell, size) in [
                        ("cell_size_xz", "size_horizontal"),
                        ("cell_size_y", "size_vertical"),
                    ] {
                        if let Some(size) = noise.get(size).and_then(Value::as_i64) {
                            parts.entry(cell).or_insert_with(|| Value::from(size * 4));
                        }
                    }
                    return Value::Object(parts);
                }
                _ => return Value::Object(parts),
            }
            let mut density = parts
                .remove("argument")
                .or_else(|| parts.remove("input"))
                .unwrap_or(Value::Null);
            let floor = settings.min_y;
            let roof = floor + settings.height;
            if let Some((target, near, far)) = slide_side(noise, "top_slide") {
                density = slide_toward(density, target, (roof - far, 1.0), (roof - near, 0.0));
            }
            if let Some((target, near, far)) = slide_side(noise, "bottom_slide") {
                density = slide_toward(density, target, (floor + near, 0.0), (floor + far, 1.0));
            }
            density
        }
        Value::Array(items) => Value::Array(
            items
                .iter()
                .map(|part| expand_old_router(part, noise, settings))
                .collect(),
        ),
        other => other.clone(),
    }
}

/// `OreVeinifier` of the versions before 26.3, written as the material rules that took its place.
fn old_ore_veins(router: &Value) -> [Value; 2] {
    let binary = |kind: &str, a: Value, b: Value| json!({ "type": kind, "argument1": a, "argument2": b });
    let add = |a, b| binary("minecraft:add", a, b);
    let mul = |a, b| binary("minecraft:mul", a, b);
    let clamp = |input: Value, min: f64, max: f64| {
        json!({ "type": "minecraft:clamp", "input": input, "min": min, "max": max })
    };
    let within = |input: Value, from: i32, to: i32, then: Value| {
        json!({
            "type": "minecraft:range_choice",
            "input": input,
            "min_inclusive": from,
            "max_exclusive": to,
            "when_in_range": then,
            "when_out_of_range": 0.0
        })
    };
    let block = |name: &str| json!({ "Name": format!("minecraft:{name}") });
    let y = json!("minecraft:y");
    [
        ("copper_ore", "raw_copper_block", "granite", 0, 50, 1),
        ("deepslate_iron_ore", "raw_iron_block", "tuff", -60, -8, -1),
    ]
    .map(|(ore, raw_ore, filler, bottom, top, sign)| {
        let strength = mul(json!(sign), router["vein_toggle"].clone());
        let below_top = add(json!(top), mul(json!(-1), y.clone()));
        let above_bottom = add(y.clone(), json!(-bottom));
        let edge = clamp(binary("minecraft:min", below_top, above_bottom), 0.0, 20.0);
        let surplus = add(add(strength.clone(), json!(-0.6)), mul(json!(0.01), edge));
        let on_ridge = within(router["vein_ridged"].clone(), -1000, 0, json!(0.7));
        json!({
            "type": "minecraft:ore_vein",
            "ore_block": block(ore),
            "raw_ore_block": block(raw_ore),
            "filler_block": block(filler),
            "raw_ore_chance": 0.02,
            "density": within(y.clone(), bottom, top + 1, within(surplus, 0, 1000, on_ridge)),
            "richness": add(clamp(strength, 0.4, 0.6), json!(-0.3)),
            "filler_gap": add(json!(-0.3), mul(json!(-1), router["vein_gap"].clone()))
        })
    })
}

fn value_has_beardifier(value: &Value) -> bool {
    match value {
        Value::String(s) => s == "minecraft:beardifier" || s == "beardifier",
        Value::Array(items) => items.iter().any(value_has_beardifier),
        Value::Object(map) => {
            matches!(
                map.get("type").and_then(Value::as_str),
                Some("minecraft:beardifier" | "beardifier")
            ) || map.values().any(value_has_beardifier)
        }
        _ => false,
    }
}

impl WorldgenRegistries {
    /// Parses a block state in either `"ns:name[props]"` or `{"Name":..., "Properties":...}` form.
    pub fn parse_block_state(&self, json: &Value) -> Result<BlockState> {
        match json {
            Value::String(_) | Value::Object(_) => self.blocks.parse_state_json(json),
            other => bail!("invalid block state {other}"),
        }
    }

    pub fn noise_settings(&self, id: &Identifier) -> Result<Arc<NoiseGeneratorSettings>> {
        let json = self.packs.require_json("worldgen/noise_settings", id)?;
        self.parse_noise_settings(id.clone(), &json)
            .with_context(|| format!("noise settings {id}"))
            .map(Arc::new)
    }

    pub fn parse_noise_settings(&self, id: Identifier, json: &Value) -> Result<NoiseGeneratorSettings> {
        let noise_json = field(json, "noise")?;
        let noise = NoiseSettings {
            min_y: i32_field(noise_json, "min_y")?,
            height: i32_field(noise_json, "height")?,
        };
        if noise.height % 16 != 0 || noise.min_y % 16 != 0 {
            bail!("noise min_y/height must be multiples of 16");
        }
        let mut r = expand_old_router(field(json, "noise_router")?, noise_json, &noise);
        // Up to 1.18.2 `TheEndBiomeSource` samples the islands itself and the router's erosion is 0.
        if self.version() < McVersion::V1_19 && id == Identifier::vanilla("end") {
            r["erosion"] = serde_json::json!({ "type": "minecraft:end_islands" });
        }
        let r = &r;
        let df = |name: &str| -> Result<Df> {
            self.parse_density_function(field(r, name)?)
                .with_context(|| format!("noise_router.{name}"))
        };
        let surface_level = |r: &Value| -> Result<Df> {
            for key in ["chunk_surface_level", "preliminary_surface_level"] {
                if let Some(value) = r.get(key) {
                    return self
                        .parse_density_function(value)
                        .with_context(|| format!("noise_router.{key}"));
                }
            }
            if let Some(value) = r.get("initial_density_without_jaggedness") {
                let density = self
                    .parse_density_function(value)
                    .with_context(|| "noise_router.initial_density_without_jaggedness")?;
                let shifted = Arc::new(crate::density::DensityFunction::Binary(
                    crate::density::BinaryKind::Add,
                    density,
                    Arc::new(crate::density::DensityFunction::Constant(-0.390625)),
                ));
                return Ok(Arc::new(crate::density::DensityFunction::FindTopSurface {
                    density: shifted,
                    upper_bound: Arc::new(crate::density::DensityFunction::Constant(
                        (noise.min_y + noise.height) as f32,
                    )),
                    lower_bound: noise.min_y,
                    cell_height: 8,
                }));
            }
            bail!("noise_router has no surface level density function")
        };
        let final_density_raw = field(r, "final_density")?;
        let final_density = df("final_density")?;
        let mut has_beardifier = value_has_beardifier(final_density_raw);
        if !has_beardifier
            && let Some(id) = final_density_raw.as_str()
            && let Some(id) = Identifier::parse(id)
            && let Ok(json) = self
                .packs
                .require_json("worldgen/density_function", &id)
        {
            has_beardifier = value_has_beardifier(&json);
        }
        let final_density = if has_beardifier {
            final_density
        } else {
            Arc::new(crate::density::DensityFunction::Binary(
                crate::density::BinaryKind::Add,
                final_density,
                Arc::new(crate::density::DensityFunction::Simple(
                    crate::density::SimpleKind::Beardifier,
                )),
            ))
        };
        let chunk_surface_level = if r.get("chunk_surface_level").is_some() {
            surface_level(r)?
        } else {
            // `SurfaceRules.Context.getMinSurfaceLevel` blended the corners of the chunk itself.
            Arc::new(crate::density::DensityFunction::Interpolated {
                input: surface_level(r)?,
                cell_size_xz: 16,
                cell_size_y: 1,
            })
        };
        let router = NoiseRouter {
            temperature: df("temperature")?,
            vegetation: df("vegetation")?,
            continents: df("continents")?,
            erosion: df("erosion")?,
            depth: df("depth")?,
            ridges: df("ridges")?,
            chunk_surface_level,
            final_density,
        };
        let aquifers = match json.get("aquifers") {
            Some(a) => {
                let df = |name: &str| -> Result<Df> {
                    self.parse_density_function(field(a, name)?)
                        .with_context(|| format!("aquifers.{name}"))
                };
                Some(AquiferConfig {
                    barrier: df("barrier")?,
                    fluid_level_floodedness: df("fluid_level_floodedness")?,
                    fluid_level_spread: df("fluid_level_spread")?,
                    lava: df("lava")?,
                    exclusion: df("exclusion")?,
                    surface_level: df("surface_level")?,
                })
            }
            None if json
                .get("aquifers_enabled")
                .and_then(Value::as_bool)
                .unwrap_or(false) =>
            {
                let df = |name: &str| -> Result<Df> {
                    self.parse_density_function(field(r, name)?)
                        .with_context(|| format!("noise_router.{name}"))
                };
                let df_bin = |kind: crate::density::BinaryKind, left: Df, right: Df| {
                    Arc::new(crate::density::DensityFunction::Binary(kind, left, right))
                };
                let const_df = |value: f32| {
                    Arc::new(crate::density::DensityFunction::Constant(value))
                };
                let erosion = df("erosion")?;
                let depth = df("depth")?;
                let exclusion = if self.version() < McVersion::V1_19 {
                    // There was no deep dark to keep dry.
                    const_df(0.0)
                } else {
                    df_bin(
                        crate::density::BinaryKind::Min,
                        df_bin(
                            crate::density::BinaryKind::Sub,
                            const_df(-0.225),
                            erosion,
                        ),
                        df_bin(
                            crate::density::BinaryKind::Max,
                            df_bin(
                                crate::density::BinaryKind::Sub,
                                depth,
                                const_df(0.9),
                            ),
                            const_df(0.0),
                        ),
                    )
                };
                Some(AquiferConfig {
                    barrier: df("barrier")?,
                    fluid_level_floodedness: df("fluid_level_floodedness")?,
                    fluid_level_spread: df("fluid_level_spread")?,
                    lava: df("lava")?,
                    exclusion,
                    surface_level: surface_level(r)?,
                })
            }
            None => None,
        };
        Ok(NoiseGeneratorSettings {
            id,
            noise,
            default_block: if self.version() < McVersion::V26_4 {
                self.parse_block_state(field(json, "default_block")?)?
            } else {
                BlockState::AIR
            },
            default_fluid: self.parse_block_state(field(json, "default_fluid")?)?,
            router,
            material_rule: match json.get("material_rule") {
                Some(rule) => rule.clone(),
                None => {
                    let surface = field(json, "surface_rule")?.clone();
                    if json.get("ore_veins_enabled").and_then(Value::as_bool) == Some(true) {
                        let [copper, iron] = old_ore_veins(r);
                        json!({ "type": "minecraft:sequence", "sequence": [copper, iron, surface] })
                    } else {
                        surface
                    }
                }
            },
            spawn_target: json
                .get("spawn_target")
                .cloned()
                .unwrap_or_else(|| Value::Array(Vec::new())),
            sea_level: i32_field(json, "sea_level")?,
            disable_mob_generation: codec::as_bool(field(json, "disable_mob_generation")?)?,
            aquifers,
            legacy_random_source: codec::as_bool(field(json, "legacy_random_source")?)?,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::{NoiseSettings, expand_old_router, value_has_beardifier};
    use serde_json::json;

    #[test]
    fn old_noise_settings_give_the_interpolation_cells() {
        let settings = NoiseSettings { min_y: 0, height: 128 };
        let router = json!({
            "type": "minecraft:squeeze",
            "argument": { "type": "minecraft:interpolated", "argument": 1.0 }
        });
        let end = json!({ "size_horizontal": 2, "size_vertical": 1 });
        let cells = &expand_old_router(&router, &end, &settings)["argument"];
        assert_eq!((&cells["cell_size_xz"], &cells["cell_size_y"]), (&json!(8), &json!(4)));
        let own = json!({ "type": "minecraft:interpolated", "cell_size_xz": 16, "cell_size_y": 1 });
        assert_eq!(expand_old_router(&own, &end, &settings), own);
        assert_eq!(expand_old_router(&router, &json!({}), &settings), router);
    }

    #[test]
    fn detects_beardifier_marker() {
        assert!(!value_has_beardifier(&json!({
            "type": "minecraft:min",
            "left": 1.0,
            "right": "minecraft:overworld/sloped_cheese"
        })));
        assert!(value_has_beardifier(&json!({
            "type": "minecraft:add",
            "left": 1.0,
            "right": "minecraft:beardifier"
        })));
        assert!(value_has_beardifier(&json!({
            "outer": {"type": "minecraft:add", "right": {"type": "minecraft:beardifier"}}
        })));
    }
}
