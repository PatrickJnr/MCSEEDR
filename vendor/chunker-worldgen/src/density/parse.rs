//! JSON -> [`DensityFunction`](super::DensityFunction) (`DensityFunction.CODEC` / `DensityFunctions.DIRECT_CODEC`).

use std::sync::Arc;

use anyhow::{Context, Result, bail};
use chunker_data::{Identifier, McVersion};
use serde_json::Value;

use super::spline::Spline;
use super::{
    Axis, BinaryKind, BlendedNoiseParams, Coordinate, DensityFunction as D, Df, DistanceMetric, NoiseHolder,
    RoundKind, SimpleKind, TilingMode, UnaryKind, UpscaleAxis, UpscaleMode,
};
use crate::codec::{self, f32_field, f64_field, field, i32_field, str_field};
use crate::registry::WorldgenRegistries;
use crate::terrain::material::VerticalAnchor;

const MAX_REASONABLE: f32 = 1_000_000.0;

fn noise_value(v: &Value) -> Result<f32> {
    let f = codec::as_f32(v)?;
    if !(-MAX_REASONABLE..=MAX_REASONABLE).contains(&f) {
        bail!("value {f} outside of [-1000000; 1000000]");
    }
    Ok(f)
}

fn noise_value_field(obj: &Value, name: &str) -> Result<f32> {
    noise_value(field(obj, name)?).with_context(|| format!("field `{name}`"))
}

fn islands_with_center() -> Value {
    serde_json::json!({
        "type": "minecraft:cache",
        "input": {
            "type": "minecraft:max",
            "left": {
                "type": "minecraft:slice",
                "axis": "y",
                "coordinate": 0,
                "input": {
                    "type": "minecraft:mul",
                    "left": {
                        "type": "minecraft:sub",
                        "left": {
                            "type": "minecraft:clamp",
                            "input": {
                                "type": "minecraft:sub",
                                "left": 100.0,
                                "right": {
                                    "type": "minecraft:distance_to_point",
                                    "metric": "euclidean",
                                    "point": [0, 0, 0]
                                }
                            },
                            "min": -100.0,
                            "max": 80.0
                        },
                        "right": 8.0
                    },
                    "right": 0.0078125
                }
            },
            "right": { "type": "minecraft:end_outer_islands" }
        }
    })
}

fn upscale_axis(obj: &Value, name: &str) -> Result<UpscaleAxis> {
    let axis = field(obj, name)?;
    let mode = str_field(axis, "mode")?;
    let cell_size = i32_field(axis, "cell_size")?;
    if !(1..=64).contains(&cell_size) {
        bail!("cell_size {cell_size} of `{name}` is outside of [1; 64]");
    }
    Ok(UpscaleAxis {
        mode: UpscaleMode::parse(mode).with_context(|| format!("unknown upscale mode {mode}"))?,
        cell_size,
    })
}

impl WorldgenRegistries {
    /// Parses a density function value (registry id string, number, or typed object).
    pub fn parse_density_function(&self, json: &Value) -> Result<Df> {
        match json {
            Value::String(id) => {
                let id = Identifier::parse(id).with_context(|| format!("bad density function id {id}"))?;
                self.density_function(&id)
            }
            Value::Number(_) => Ok(Arc::new(D::Constant(noise_value(json)?))),
            Value::Object(_) => self.parse_direct(json),
            other => bail!("invalid density function {other}"),
        }
    }

    fn df_field(&self, obj: &Value, name: &str) -> Result<Df> {
        self.parse_density_function(field(obj, name)?)
            .with_context(|| format!("in `{name}`"))
    }

    fn df_field_alias(&self, obj: &Value, names: &[&str]) -> Result<Df> {
        for name in names {
            if let Some(v) = obj.get(*name) {
                return self
                    .parse_density_function(v)
                    .with_context(|| format!("in `{name}`"));
            }
        }
        bail!("missing field `{}`", names[0])
    }

    fn unary_input(&self, obj: &Value) -> Result<Df> {
        self.df_field_alias(obj, &["input", "argument"])
    }

    fn binary_args(&self, obj: &Value) -> Result<(Df, Df)> {
        let left = if obj.get("left").is_some() {
            self.df_field(obj, "left")?
        } else {
            self.df_field_alias(obj, &["argument1", "left"])?
        };
        let right = if obj.get("right").is_some() {
            self.df_field(obj, "right")?
        } else {
            self.df_field_alias(obj, &["argument2", "right"])?
        };
        Ok((left, right))
    }

    fn df_field_or_zero(&self, obj: &Value, name: &str) -> Result<Df> {
        match obj.get(name) {
            Some(v) => self
                .parse_density_function(v)
                .with_context(|| format!("in `{name}`")),
            None => Ok(D::zero()),
        }
    }

    fn noise_holder(&self, json: &Value) -> Result<NoiseHolder> {
        match json {
            Value::String(id) => {
                let id = Identifier::parse(id).with_context(|| format!("bad noise id {id}"))?;
                Ok(NoiseHolder {
                    noise: self.noise(&id)?,
                    id,
                })
            }
            // Vanilla `RandomState.createNoiseSampler` requires a registry key (`unwrapKey().orElseThrow()`).
            _ => bail!("inline noise definitions are not supported by vanilla density functions"),
        }
    }

    fn parse_direct(&self, obj: &Value) -> Result<Df> {
        let ty = codec::type_name(obj)?;
        let node = match ty.as_str() {
            "constant" => D::Constant(noise_value_field(obj, "value")?),
            "blend_alpha" => D::Simple(SimpleKind::BlendAlpha),
            "blend_offset" => D::Simple(SimpleKind::BlendOffset),
            "beardifier" => D::Simple(SimpleKind::Beardifier),
            "noise" => D::Noise {
                noise: self.noise_holder(field(obj, "noise")?)?,
                xz_scale: f64_field(obj, "xz_scale")?,
                y_scale: f64_field(obj, "y_scale")?,
                shift_x: self.df_field_or_zero(obj, "shift_x")?,
                shift_y: self.df_field_or_zero(obj, "shift_y")?,
                shift_z: self.df_field_or_zero(obj, "shift_z")?,
            },
            "end_outer_islands" => D::EndIslands,
            "end_islands" => return self.parse_density_function(&islands_with_center()),
            "distance_to_point" => {
                let p = field(obj, "point")?
                    .as_array()
                    .context("point must be [x, y, z]")?;
                if p.len() != 3 {
                    bail!("point must have 3 elements");
                }
                let metric = match obj
                    .get("metric")
                    .map(codec::as_str)
                    .transpose()?
                    .unwrap_or("euclidean")
                {
                    "euclidean" => DistanceMetric::Euclidean,
                    "euclidean_squared" => DistanceMetric::EuclideanSquared,
                    "manhattan" => DistanceMetric::Manhattan,
                    "chebyshev" => DistanceMetric::Chebyshev,
                    m => bail!("unknown distance metric {m}"),
                };
                D::DistanceToPoint {
                    point: [
                        codec::as_i32(&p[0])?,
                        codec::as_i32(&p[1])?,
                        codec::as_i32(&p[2])?,
                    ],
                    metric,
                }
            }
            "gradient" => {
                let axis = Axis::parse(str_field(obj, "axis")?).context("bad axis")?;
                let tiling = match obj.get("tiling").map(codec::as_str).transpose()? {
                    None | Some("clamp_to_edge") => TilingMode::ClampToEdge,
                    Some("repeat") => TilingMode::Repeat,
                    Some("mirrored_repeat") => TilingMode::MirroredRepeat,
                    Some(t) => bail!("unknown tiling {t}"),
                };
                let from_coordinate = self.gradient_coordinate(obj, "from_coordinate", axis)?;
                let to_coordinate = self.gradient_coordinate(obj, "to_coordinate", axis)?;
                if from_coordinate == to_coordinate {
                    bail!("from_coordinate cannot be equal to to_coordinate");
                }
                D::Gradient {
                    axis,
                    tiling,
                    from_coordinate,
                    to_coordinate,
                    from_value: noise_value_field(obj, "from_value")?,
                    to_value: noise_value_field(obj, "to_value")?,
                }
            }
            "shift_a" => D::ShiftA(self.noise_holder(
                obj.get("noise").or_else(|| obj.get("argument")).context("noise")?,
            )?),
            "shift_b" => D::ShiftB(self.noise_holder(
                obj.get("noise").or_else(|| obj.get("argument")).context("noise")?,
            )?),
            "shift" => D::Shift(self.noise_holder(
                obj.get("noise").or_else(|| obj.get("argument")).context("noise")?,
            )?),
            "shifted_noise" => D::Noise {
                noise: self.noise_holder(field(obj, "noise")?)?,
                xz_scale: f64_field(obj, "xz_scale")?,
                y_scale: f64_field(obj, "y_scale")?,
                shift_x: self.df_field_or_zero(obj, "shift_x")?,
                shift_y: self.df_field_or_zero(obj, "shift_y")?,
                shift_z: self.df_field_or_zero(obj, "shift_z")?,
            },
            "y_clamped_gradient" => D::Gradient {
                axis: Axis::Y,
                tiling: TilingMode::ClampToEdge,
                from_coordinate: Coordinate::Absolute(i32_field(obj, "from_y")?),
                to_coordinate: Coordinate::Absolute(i32_field(obj, "to_y")?),
                from_value: noise_value_field(obj, "from_value")?,
                to_value: noise_value_field(obj, "to_value")?,
            },
            "weird_scaled_sampler" => {
                let mapper = match str_field(obj, "rarity_value_mapper")? {
                    "type_1" => super::WeirdMapper::Type1,
                    "type_2" => super::WeirdMapper::Type2,
                    other => bail!("unknown rarity_value_mapper {other}"),
                };
                D::WeirdScaledSampler {
                    input: self.unary_input(obj)?,
                    noise: self.noise_holder(field(obj, "noise")?)?,
                    mapper,
                }
            }
            "pow" => D::Pow {
                base: self.df_field_alias(obj, &["base", "argument1"])?,
                exponent: self.df_field_alias(obj, &["exponent", "argument2"])?,
            },
            "spline" => D::Spline(Arc::new(self.parse_spline(field(obj, "spline")?)?)),
            "lerp" => D::Lerp {
                alpha: self.df_field_alias(obj, &["alpha", "argument1"])?,
                first: self.df_field_alias(obj, &["first", "argument2"])?,
                second: self.df_field_alias(obj, &["second", "argument3"])?,
            },
            "clamp" => {
                let min = noise_value_field(obj, "min")?;
                let max = noise_value_field(obj, "max")?;
                if max < min {
                    bail!("min ({min}) must be less than or equal to max ({max})");
                }
                D::Clamp {
                    input: self.df_field(obj, "input")?,
                    min,
                    max,
                }
            }
            "range_choice" => D::RangeChoice {
                input: self.df_field(obj, "input")?,
                min_inclusive: noise_value_field(obj, "min_inclusive")?,
                max_exclusive: noise_value_field(obj, "max_exclusive")?,
                when_in_range: self.df_field(obj, "when_in_range")?,
                when_out_of_range: self.df_field(obj, "when_out_of_range")?,
            },
            "interval_select" => {
                let thresholds: Vec<f32> = field(obj, "thresholds")?
                    .as_array()
                    .context("thresholds")?
                    .iter()
                    .map(noise_value)
                    .collect::<Result<_>>()?;
                let functions: Vec<Df> = field(obj, "functions")?
                    .as_array()
                    .context("functions")?
                    .iter()
                    .map(|f| self.parse_density_function(f))
                    .collect::<Result<_>>()?;
                if functions.len() < 2 {
                    bail!("interval_select needs at least 2 functions");
                }
                if thresholds.len() != functions.len() - 1 {
                    bail!(
                        "Expected {} thresholds for {} functions, but got {}",
                        functions.len() - 1,
                        functions.len(),
                        thresholds.len()
                    );
                }
                if thresholds.windows(2).any(|w| w[0] > w[1]) {
                    bail!("Threshold values must be ordered from smallest to largest");
                }
                D::IntervalSelect {
                    input: self.df_field(obj, "input")?,
                    thresholds,
                    functions,
                }
            }
            "cache" | "cache_2d" | "cache_once" | "flat_cache" => {
                D::Cache(self.unary_input(obj)?)
            }
            "blend_density" => D::BlendDensity(self.unary_input(obj)?),
            "upscale" if self.version() >= McVersion::V26_4 => D::Upscale {
                input: self.df_field(obj, "input")?,
                x: upscale_axis(obj, "x")?,
                y: upscale_axis(obj, "y")?,
                z: upscale_axis(obj, "z")?,
            },
            "domain_warp" if self.version() >= McVersion::V26_4 => {
                let offsets = [
                    self.df_field_or_zero(obj, "offset_x")?,
                    self.df_field_or_zero(obj, "offset_y")?,
                    self.df_field_or_zero(obj, "offset_z")?,
                ];
                if offsets.iter().all(|o| o.is_zero_constant()) {
                    bail!("At least one of offset_x, offset_y, or offset_z must be specified");
                }
                D::DomainWarp {
                    input: self.df_field(obj, "input")?,
                    offsets,
                }
            }
            "interpolated" if self.version() < McVersion::V26_4 => {
                let cell_size_xz = match obj.get("cell_size_xz") {
                    Some(_) => i32_field(obj, "cell_size_xz")?,
                    None => 4,
                };
                let cell_size_y = match obj.get("cell_size_y") {
                    Some(_) => i32_field(obj, "cell_size_y")?,
                    None => 8,
                };
                if cell_size_xz <= 0 || cell_size_y <= 0 {
                    bail!("interpolated cell sizes must be positive");
                }
                D::Interpolated {
                    input: self.unary_input(obj)?,
                    cell_size_xz,
                    cell_size_y,
                }
            }
            "slice" => D::Slice {
                axis: Axis::parse(str_field(obj, "axis")?).context("bad axis")?,
                coordinate: i32_field(obj, "coordinate")?,
                input: self.df_field(obj, "input")?,
            },
            "find_top_surface" => {
                let cell_height = i32_field(obj, "cell_height")?;
                if cell_height <= 0 {
                    bail!("cell_height must be positive");
                }
                D::FindTopSurface {
                    density: self.df_field(obj, "density")?,
                    upper_bound: self.df_field(obj, "upper_bound")?,
                    lower_bound: i32_field(obj, "lower_bound")?,
                    cell_height,
                }
            }
            "old_blended_noise" => {
                let scale = |name: &str, default: f64| -> Result<f64> {
                    let v = match obj.get(name) {
                        Some(_) => f64_field(obj, name)?,
                        None => default,
                    };
                    if !(0.001..=1000.0).contains(&v) {
                        bail!("{name} out of range");
                    }
                    Ok(v)
                };
                let smear = match obj.get("smear_scale_multiplier") {
                    Some(_) => f64_field(obj, "smear_scale_multiplier")?,
                    None => 8.0,
                };
                if !(1.0..=8.0).contains(&smear) {
                    bail!("smear_scale_multiplier out of range");
                }
                D::OldBlendedNoise(BlendedNoiseParams {
                    xz_scale: scale("xz_scale", 0.25)?,
                    y_scale: scale("y_scale", 0.125)?,
                    xz_factor: scale("xz_factor", 80.0)?,
                    y_factor: scale("y_factor", 160.0)?,
                    smear_scale_multiplier: smear,
                })
            }
            other => {
                if let Some(kind) = UnaryKind::from_id(other) {
                    D::Unary(kind, self.unary_input(obj)?)
                } else if let Some(kind) = BinaryKind::from_id(other) {
                    let (left, right) = self.binary_args(obj)?;
                    D::Binary(kind, left, right)
                } else if let Some(kind) = RoundKind::from_id(other) {
                    let multiple = match obj.get("multiple") {
                        Some(v) => self.parse_density_function(v)?,
                        None => Arc::new(D::Constant(1.0)),
                    };
                    D::Round {
                        kind,
                        input: self.unary_input(obj)?,
                        multiple,
                    }
                } else {
                    bail!("unknown density function type {other}");
                }
            }
        };
        Ok(Arc::new(node))
    }

    fn gradient_coordinate(&self, obj: &Value, name: &str, axis: Axis) -> Result<Coordinate> {
        let v = field(obj, name)?;
        if v.is_object() && self.version() >= McVersion::V26_4 {
            if axis != Axis::Y {
                bail!("Cannot use vertical anchor for {axis:?} axis");
            }
            return Ok(Coordinate::Anchor(
                VerticalAnchor::parse(v).with_context(|| format!("in `{name}`"))?,
            ));
        }
        Ok(Coordinate::Absolute(i32_field(obj, name)?))
    }

    fn parse_spline(&self, json: &Value) -> Result<Spline> {
        match json {
            Value::Number(_) => Ok(Spline::Constant(codec::as_f32(json)?)),
            Value::Object(_) => {
                let coordinate = self.df_field(json, "coordinate")?;
                let points = field(json, "points")?.as_array().context("points")?;
                if points.is_empty() {
                    bail!("spline needs at least one point");
                }
                let mut locations = Vec::with_capacity(points.len());
                let mut values = Vec::with_capacity(points.len());
                let mut derivatives = Vec::with_capacity(points.len());
                for p in points {
                    locations.push(f32_field(p, "location")?);
                    values.push(self.parse_spline(field(p, "value")?)?);
                    derivatives.push(f32_field(p, "derivative")?);
                }
                Ok(Spline::Multipoint {
                    coordinate,
                    locations,
                    values,
                    derivatives,
                })
            }
            other => bail!("invalid spline {other}"),
        }
    }
}
