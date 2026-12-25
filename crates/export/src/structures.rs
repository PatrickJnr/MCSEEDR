use crate::{default_jars_dir, stored_jar_ready};
use chunker_data::McVersion;
use mcseedr_core::{
    Aspect, Dimension, Edition, Seed, StructureKind, VersionEntry, default_cache_dir, find,
    jar_version_ids,
};
use mcseedr_cubiomes::{
    CubiomesGenerator, GenFlags, is_structure_supported, structure_config, structure_pos,
};
use mcseedr_java::Java263Data;
use std::path::PathBuf;

#[derive(Clone, Debug)]
pub struct BatchStructureRow {
    pub kind: String,
    pub dimension: Dimension,
    pub x: i64,
    pub z: i64,
    pub distance: f64,
    pub status: &'static str,
}

fn server_jar_candidates(version_id: &str) -> Vec<PathBuf> {
    let ids = jar_version_ids(version_id);
    let mut paths = Vec::new();
    for id in &ids {
        paths.push(
            default_cache_dir()
                .join(id)
                .join(format!("server-{id}.jar")),
        );
    }
    for id in &ids {
        paths.push(default_jars_dir().join(id).join(format!("server-{id}.jar")));
    }
    paths
}

pub fn structure_rows_for_saved_seed(
    version_id: &str,
    seed_text: &str,
    dimension: Dimension,
    center: [f64; 2],
    radius: f64,
    limit_per_kind: usize,
) -> Result<Vec<BatchStructureRow>, String> {
    let version = find(Edition::Java, version_id)
        .ok_or_else(|| format!("unknown Java version {version_id}"))?;
    if !version.capability(Aspect::Structures).is_supported() {
        return Err(format!(
            "Structures are {} for Java {} in this build.",
            version.capability(Aspect::Structures).label(),
            version.id
        ));
    }
    let seed = Seed::parse(Edition::Java, seed_text)
        .map_err(|err| format!("invalid seed {seed_text}: {err}"))?;
    let [center_x, center_z] = center;
    if version.backend == "chunker-worldgen" {
        let cache = default_cache_dir();
        let jar = server_jar_candidates(version.id)
            .into_iter()
            .find(|path| stored_jar_ready(path, version.id))
            .ok_or_else(|| {
                format!(
                    "No usable official {} server jar in {} or {}.",
                    version.id,
                    cache.display(),
                    default_jars_dir().display()
                )
            })?;
        let mc_version = McVersion::parse(version.id)
            .ok_or_else(|| format!("unsupported chunker version {}", version.id))?;
        let data = Java263Data::open_version(&cache, mc_version, Some(&jar), false, None)
            .map_err(|err| format!("{err:#}"))?;
        let generator = data
            .generator(seed, dimension)
            .map_err(|err| format!("{err:#}"))?;
        let mut rows = Vec::new();
        let inventory = data
            .structure_inventory()
            .map_err(|err| format!("{err:#}"))?;
        for detail in inventory {
            if detail.dimension != dimension {
                continue;
            }
            let kind = detail.kind;
            let Ok(sites) =
                generator.find_structures(kind, center_x, center_z, radius, 0.0, limit_per_kind)
            else {
                continue;
            };
            for site in sites {
                rows.push(BatchStructureRow {
                    kind: kind.id().to_string(),
                    dimension,
                    x: site.x,
                    z: site.z,
                    distance: site.distance,
                    status: "jar structure start",
                });
            }
        }
        rows.sort_by(|left, right| {
            left.distance
                .partial_cmp(&right.distance)
                .unwrap_or(std::cmp::Ordering::Equal)
        });
        return Ok(rows);
    }
    let version: &'static VersionEntry = version;
    let mut rows = Vec::new();
    for kind in StructureKind::ALL {
        if !is_structure_supported(version, kind) {
            continue;
        }
        if kind == StructureKind::Stronghold {
            let mut generator =
                CubiomesGenerator::new(version, Dimension::Overworld, seed, GenFlags::NONE)
                    .map_err(|err| err.to_string())?;
            let mut search = generator
                .start_strongholds()
                .map_err(|err| err.to_string())?;
            let mut found = 0;
            while found < limit_per_kind {
                let Some(position) = search.next(&generator).map_err(|err| err.to_string())? else {
                    break;
                };
                let distance = ((position.x as f64 - center_x).powi(2)
                    + (position.z as f64 - center_z).powi(2))
                .sqrt();
                if radius > 0.0 && distance > radius {
                    continue;
                }
                rows.push(BatchStructureRow {
                    kind: kind.id().to_string(),
                    dimension: Dimension::Overworld,
                    x: position.x,
                    z: position.z,
                    distance,
                    status: "ring-viable",
                });
                found += 1;
            }
            continue;
        }
        let Some(config) = structure_config(version, kind).map_err(|err| err.to_string())? else {
            continue;
        };
        if config.dimension != dimension {
            continue;
        }
        let region_size = i64::from(config.region_size.max(1));
        let center_chunk_x = (center_x / 16.0).floor() as i64;
        let center_chunk_z = (center_z / 16.0).floor() as i64;
        let radius_chunks = (radius / 16.0).ceil().max(0.0) as i64;
        let range_error = || {
            format!(
                "Search area for {} is outside the supported range. Reduce the radius.",
                kind.label()
            )
        };
        let min_rx = center_chunk_x
            .checked_sub(radius_chunks)
            .ok_or_else(range_error)?
            .div_euclid(region_size);
        let max_rx = center_chunk_x
            .checked_add(radius_chunks)
            .ok_or_else(range_error)?
            .div_euclid(region_size);
        let min_rz = center_chunk_z
            .checked_sub(radius_chunks)
            .ok_or_else(range_error)?
            .div_euclid(region_size);
        let max_rz = center_chunk_z
            .checked_add(radius_chunks)
            .ok_or_else(range_error)?
            .div_euclid(region_size);
        let count = max_rx
            .checked_sub(min_rx)
            .and_then(|value| value.checked_add(1))
            .and_then(|width| {
                max_rz
                    .checked_sub(min_rz)
                    .and_then(|value| value.checked_add(1))
                    .and_then(|height| width.checked_mul(height))
            })
            .ok_or_else(range_error)?;
        if count > 12_000 {
            return Err(format!(
                "Search area covers {count} regions for {}. Reduce the radius.",
                kind.label()
            ));
        }
        let mut generator = CubiomesGenerator::new(version, config.dimension, seed, GenFlags::NONE)
            .map_err(|err| err.to_string())?;
        let mut found = Vec::new();
        for rz in min_rz..=max_rz {
            for rx in min_rx..=max_rx {
                let Ok(rx32) = i32::try_from(rx) else {
                    continue;
                };
                let Ok(rz32) = i32::try_from(rz) else {
                    continue;
                };
                let Some(position) = structure_pos(version, kind, seed, rx32, rz32)
                    .map_err(|err| err.to_string())?
                else {
                    continue;
                };
                let distance = ((position.x as f64 - center_x).powi(2)
                    + (position.z as f64 - center_z).powi(2))
                .sqrt();
                if radius > 0.0 && distance > radius {
                    continue;
                }
                let Ok(x32) = i32::try_from(position.x) else {
                    continue;
                };
                let Ok(z32) = i32::try_from(position.z) else {
                    continue;
                };
                let viable = if kind == StructureKind::Mineshaft {
                    true
                } else {
                    generator
                        .structure_viable(kind, x32, z32)
                        .map_err(|err| err.to_string())?
                };
                if viable {
                    found.push(BatchStructureRow {
                        kind: kind.id().to_string(),
                        dimension: config.dimension,
                        x: position.x,
                        z: position.z,
                        distance,
                        status: "biome-viable",
                    });
                }
            }
        }
        found.sort_by(|left, right| {
            left.distance
                .partial_cmp(&right.distance)
                .unwrap_or(std::cmp::Ordering::Equal)
        });
        found.truncate(limit_per_kind);
        rows.extend(found);
    }
    rows.sort_by(|left, right| {
        left.distance
            .partial_cmp(&right.distance)
            .unwrap_or(std::cmp::Ordering::Equal)
    });
    Ok(rows)
}

pub fn structure_rows_json(rows: &[BatchStructureRow]) -> String {
    let entries: Vec<serde_json::Value> = rows
        .iter()
        .map(|row| {
            serde_json::json!({
                "kind": row.kind,
                "x": row.x,
                "z": row.z,
                "distance": row.distance,
                "status": row.status,
                "dimension": row.dimension.label(),
            })
        })
        .collect();
    serde_json::to_string_pretty(&entries).unwrap_or_else(|_| "[]".to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn structure_rows_for_seed_are_sorted_and_serializable() {
        let rows = structure_rows_for_saved_seed(
            "1.21.4",
            "dasboot",
            Dimension::Overworld,
            [0.0, 0.0],
            512.0,
            5,
        )
        .unwrap();
        assert!(!rows.is_empty());
        assert!(
            rows.windows(2)
                .all(|pair| pair[0].distance <= pair[1].distance)
        );
        let json: serde_json::Value = serde_json::from_str(&structure_rows_json(&rows)).unwrap();
        assert_eq!(json.as_array().unwrap().len(), rows.len());
    }

    #[test]
    fn structure_rows_reject_extreme_search_area() {
        let err = structure_rows_for_saved_seed(
            "1.17",
            "dasboot",
            Dimension::Overworld,
            [f64::MAX, 0.0],
            f64::MAX,
            5,
        )
        .unwrap_err();
        assert!(err.contains("outside the supported range"));
    }

    #[test]
    fn structure_rows_reject_unknown_version() {
        let err = structure_rows_for_saved_seed(
            "9.9.9",
            "dasboot",
            Dimension::Overworld,
            [0.0, 0.0],
            512.0,
            5,
        )
        .unwrap_err();
        assert!(err.contains("unknown Java version"));
    }
}
