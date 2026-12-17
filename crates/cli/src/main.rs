use anyhow::{Result, anyhow, bail};
use clap::{Args, Parser, Subcommand};
use mcseedr_core::{
    BiomeId, Dimension, Edition, Seed, StructureKind, VersionEntry, default_cache_dir, find,
    for_edition, matrix_markdown,
};
use mcseedr_cubiomes::{
    BiomeGrid, CubiomesGenerator, GenFlags, GridPos, biome_color, biome_name, is_slime_chunk,
    structure_config, structure_pos,
};
use mcseedr_java::{ChunkData, Java263Data, top_visible_y};
use mcseedr_renderer::{OrbitCamera, RenderOptions, mesh_chunk_cropped, render_meshes, write_png};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::time::Instant;

#[derive(Parser, Debug)]
#[command(
    name = "mcseedr",
    version,
    about = "MCSEEDR seed explorer and real terrain generator"
)]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Args, Debug, Clone, Default)]
struct DataArgs {
    #[arg(long)]
    cache_dir: Option<PathBuf>,
    #[arg(long)]
    server_jar: Option<PathBuf>,
    #[arg(long)]
    allow_download: bool,
}

#[derive(Subcommand, Debug)]
enum Command {
    Versions {
        #[arg(long)]
        edition: Option<String>,
        #[arg(long)]
        matrix: bool,
        #[arg(long)]
        json: bool,
    },
    Seed {
        #[arg(long, default_value = "java")]
        edition: String,
        input: String,
    },
    Biome {
        #[arg(long)]
        version: String,
        #[arg(long, allow_hyphen_values = true)]
        seed: String,
        #[arg(long, default_value = "overworld")]
        dimension: String,
        #[arg(long, default_value_t = 63)]
        y: i32,
        #[arg(long, default_value_t = 1)]
        scale: i32,
        #[arg(long)]
        large_biomes: bool,
        #[arg(long)]
        json: bool,
        #[arg(allow_hyphen_values = true)]
        x: i32,
        #[arg(allow_hyphen_values = true)]
        z: i32,
    },
    Biomes {
        #[arg(long)]
        version: String,
        #[arg(long, allow_hyphen_values = true)]
        seed: String,
        #[arg(long, default_value = "overworld")]
        dimension: String,
        #[arg(long, default_value_t = 0)]
        #[arg(allow_hyphen_values = true)]
        x: i32,
        #[arg(long, default_value_t = 0)]
        #[arg(allow_hyphen_values = true)]
        z: i32,
        #[arg(long, default_value_t = 63)]
        y: i32,
        #[arg(long, default_value_t = 4)]
        scale: i32,
        #[arg(long, default_value_t = 128)]
        width: usize,
        #[arg(long, default_value_t = 128)]
        height: usize,
        #[arg(long, default_value_t = 4)]
        cell_size: u32,
        #[arg(long)]
        large_biomes: bool,
        #[arg(long)]
        png: Option<PathBuf>,
        #[arg(long)]
        json: bool,
    },
    Structures {
        #[arg(long)]
        version: String,
        #[arg(long, allow_hyphen_values = true)]
        seed: String,
        #[arg(long, default_value = "village")]
        kind: String,
        #[arg(long, default_value_t = 0.0, allow_hyphen_values = true)]
        center_x: f64,
        #[arg(long, default_value_t = 0.0, allow_hyphen_values = true)]
        center_z: f64,
        #[arg(long, default_value_t = 2000.0)]
        radius: f64,
        #[arg(long)]
        attempts_only: bool,
        #[arg(long, default_value_t = 50)]
        limit: usize,
        #[arg(long)]
        json: bool,
    },
    Spawn {
        #[arg(long)]
        version: String,
        #[arg(long, allow_hyphen_values = true)]
        seed: String,
        #[arg(long)]
        json: bool,
    },
    Slime {
        #[arg(long, allow_hyphen_values = true)]
        seed: String,
        #[arg(long, default_value_t = 0, allow_hyphen_values = true)]
        center_chunk_x: i32,
        #[arg(long, default_value_t = 0, allow_hyphen_values = true)]
        center_chunk_z: i32,
        #[arg(long, default_value_t = 16)]
        radius: i32,
        #[arg(long, default_value_t = 50)]
        limit: usize,
        #[arg(long)]
        json: bool,
    },
    Terrain {
        #[arg(long)]
        version: String,
        #[arg(long, allow_hyphen_values = true)]
        seed: String,
        #[arg(long, default_value = "overworld")]
        dimension: String,
        #[arg(long, default_value_t = 0, allow_hyphen_values = true)]
        chunk_x: i64,
        #[arg(long, default_value_t = 0, allow_hyphen_values = true)]
        chunk_z: i64,
        #[command(flatten)]
        data: DataArgs,
        #[arg(long)]
        json: bool,
    },
    Render {
        #[arg(long)]
        version: String,
        #[arg(long, allow_hyphen_values = true)]
        seed: String,
        #[arg(long, default_value = "overworld")]
        dimension: String,
        #[arg(long, default_value_t = 0, allow_hyphen_values = true)]
        chunk_x: i64,
        #[arg(long, default_value_t = 0, allow_hyphen_values = true)]
        chunk_z: i64,
        #[arg(long, default_value_t = 3)]
        chunk_radius: i64,
        #[arg(long, default_value_t = 35.0)]
        yaw: f64,
        #[arg(long, default_value_t = 26.0)]
        pitch: f64,
        #[arg(long, default_value_t = 115.0)]
        distance: f64,
        #[arg(long, default_value_t = 60.0)]
        fov: f64,
        #[arg(long, default_value_t = 1280)]
        width: u32,
        #[arg(long, default_value_t = 720)]
        height: u32,
        #[arg(long, default_value_t = 90.0)]
        fog_start: f64,
        #[arg(long, default_value_t = 360.0)]
        fog_end: f64,
        #[arg(long, allow_hyphen_values = true)]
        cut_y: Option<i32>,
        #[arg(long)]
        out: PathBuf,
        #[command(flatten)]
        data: DataArgs,
        #[arg(long)]
        json: bool,
    },
    ServerJar {
        #[command(flatten)]
        data: DataArgs,
    },
}

fn java_version(id: &str) -> Result<&'static VersionEntry> {
    find(Edition::Java, id)
        .ok_or_else(|| anyhow!("unknown Java version {id}; run 'mcseedr versions'"))
}

fn cubiomes_version(id: &str) -> Result<&'static VersionEntry> {
    let version = java_version(id)?;
    if version.backend != "cubiomes" {
        bail!(
            "Java {} has no Cubiomes backend in this build (backend: {}); run 'mcseedr versions'",
            version.id,
            version.backend
        );
    }
    Ok(version)
}

fn parse_java_seed(input: &str) -> Result<Seed> {
    Seed::parse(Edition::Java, input).map_err(Into::into)
}

fn parse_dimension(value: &str) -> Result<Dimension> {
    Dimension::parse(value).ok_or_else(|| anyhow!("unknown dimension {value}"))
}

fn parse_edition(value: Option<&str>) -> Result<Option<Edition>> {
    match value {
        Some(text) => Edition::parse(text)
            .map(Some)
            .ok_or_else(|| anyhow!("unknown edition {text}")),
        None => Ok(None),
    }
}

fn flags(large_biomes: bool) -> GenFlags {
    if large_biomes {
        GenFlags::LARGE_BIOMES
    } else {
        GenFlags::NONE
    }
}

fn version_json(version: &VersionEntry) -> serde_json::Value {
    let capabilities: serde_json::Map<String, serde_json::Value> =
        mcseedr_core::version::ALL_ASPECTS
            .iter()
            .map(|aspect| {
                (
                    aspect.id().to_owned(),
                    serde_json::json!({
                        "id": version.capability(*aspect).label().to_ascii_lowercase(),
                        "label": version.capability(*aspect).label(),
                    }),
                )
            })
            .collect();
    serde_json::json!({
        "id": version.id,
        "edition": version.edition.id(),
        "label": version.label,
        "backend": version.backend,
        "backend_key": version.backend_key,
        "notes": version.notes,
        "supported": version.is_supported(),
        "capabilities": capabilities,
    })
}

fn cmd_versions(edition_filter: Option<&str>, matrix: bool, json: bool) -> Result<()> {
    let editions: Vec<Edition> = match parse_edition(edition_filter)? {
        Some(edition) => vec![edition],
        None => Edition::ALL.to_vec(),
    };
    if json {
        let entries: Vec<serde_json::Value> = editions
            .iter()
            .flat_map(|edition| for_edition(*edition))
            .map(version_json)
            .collect();
        println!("{}", serde_json::to_string_pretty(&entries)?);
        return Ok(());
    }
    if matrix {
        for edition in editions {
            println!("### {}", edition.label());
            println!();
            print!("{}", matrix_markdown(edition));
            println!();
        }
        return Ok(());
    }
    for edition in editions {
        println!("{}", edition.label());
        for version in for_edition(edition) {
            let supported: Vec<String> = mcseedr_core::version::ALL_ASPECTS
                .iter()
                .filter(|aspect| version.capability(**aspect).is_supported())
                .map(|aspect| {
                    format!(
                        "{}:{}",
                        aspect.id(),
                        version.capability(*aspect).label().to_ascii_lowercase()
                    )
                })
                .collect();
            println!(
                "  {:<9} {:<18} {:<34} {}",
                version.id,
                version.backend,
                if supported.is_empty() {
                    "unsupported".to_owned()
                } else {
                    supported.join(", ")
                },
                version.label
            );
        }
        println!();
    }
    Ok(())
}

fn cmd_seed(edition: &str, input: &str) -> Result<()> {
    let edition = Edition::parse(edition).ok_or_else(|| anyhow!("unknown edition {edition}"))?;
    let seed = Seed::parse(edition, input)?;
    println!("edition: {edition}");
    println!("input: {input}");
    println!("source: {:?}", seed.source());
    println!("signed: {}", seed.signed());
    println!("unsigned: {}", seed.unsigned());
    println!("bits: 0x{:016x}", seed.bits());
    if seed.is_text() {
        println!("note: text seeds use Java String.hashCode and are sign-extended to 64 bits");
    }
    Ok(())
}

#[allow(clippy::too_many_arguments)]
fn cmd_biome(
    version_id: &str,
    seed_text: &str,
    dimension_text: &str,
    y: i32,
    scale: i32,
    large_biomes: bool,
    json: bool,
    x: i32,
    z: i32,
) -> Result<()> {
    let version = cubiomes_version(version_id)?;
    let seed = parse_java_seed(seed_text)?;
    let dimension = parse_dimension(dimension_text)?;
    let generator = CubiomesGenerator::new(version, dimension, seed, flags(large_biomes))?;
    let biome = generator.biome_at(scale, x, y, z)?;
    let name = biome_name(version, biome);
    let color = biome_color(biome);
    if json {
        println!(
            "{}",
            serde_json::to_string_pretty(&serde_json::json!({
                "version": version.id,
                "seed": seed.signed(),
                "dimension": dimension.id(),
                "x": x,
                "y": y,
                "z": z,
                "scale": scale,
                "biome_id": biome.raw(),
                "biome": name,
                "color": color,
                "level": "Compatible",
            }))?
        );
    } else {
        println!(
            "{name} (id {}, rgb {}, {}, {}, level: Compatible)",
            biome.raw(),
            color[0],
            color[1],
            color[2]
        );
        println!(
            "Java {}, seed {}, {}, ({x}, {y}, {z}), scale 1:{scale}",
            version.id,
            seed.signed(),
            dimension.label()
        );
    }
    Ok(())
}

fn biome_counts(version: &VersionEntry, grid: &BiomeGrid) -> Vec<(String, i32, usize, [u8; 3])> {
    let mut counts: BTreeMap<i32, usize> = BTreeMap::new();
    for id in &grid.ids {
        *counts.entry(*id).or_default() += 1;
    }
    let mut rows: Vec<(String, i32, usize, [u8; 3])> = counts
        .into_iter()
        .map(|(id, count)| {
            let biome = BiomeId(id);
            (biome_name(version, biome), id, count, biome_color(biome))
        })
        .collect();
    rows.sort_by(|a, b| b.2.cmp(&a.2).then(a.1.cmp(&b.1)));
    rows
}

fn write_biome_png(
    version: &VersionEntry,
    grid: &BiomeGrid,
    cell_size: u32,
    path: &Path,
) -> Result<(u32, u32)> {
    let cell = cell_size.clamp(1, 32);
    let width = u32::try_from(grid.size[0])
        .ok()
        .and_then(|v| v.checked_mul(cell))
        .ok_or_else(|| anyhow!("image width overflows"))?;
    let height = u32::try_from(grid.size[2])
        .ok()
        .and_then(|v| v.checked_mul(cell))
        .ok_or_else(|| anyhow!("image height overflows"))?;
    if width > 16_384 || height > 16_384 || width as u64 * height as u64 > 100_000_000 {
        bail!("biome image is too large: {width}x{height}");
    }
    let mut rgb = vec![0u8; width as usize * height as usize * 3];
    for iz in 0..grid.size[2] {
        for ix in 0..grid.size[0] {
            let biome = BiomeId(grid.get(ix, 0, iz).unwrap_or(-1));
            let color = biome_color(biome);
            for dy in 0..cell {
                for dx in 0..cell {
                    let px = ix * cell as usize + dx as usize;
                    let py = iz * cell as usize + dy as usize;
                    let offset = (py * width as usize + px) * 3;
                    rgb[offset] = color[0];
                    rgb[offset + 1] = color[1];
                    rgb[offset + 2] = color[2];
                }
            }
        }
    }
    write_png(path, width, height, &rgb)?;
    let _ = version;
    Ok((width, height))
}

#[allow(clippy::too_many_arguments)]
fn cmd_biomes(
    version_id: &str,
    seed_text: &str,
    dimension_text: &str,
    x: i32,
    z: i32,
    y: i32,
    scale: i32,
    width: usize,
    height: usize,
    cell_size: u32,
    large_biomes: bool,
    png: Option<&Path>,
    json: bool,
) -> Result<()> {
    let version = cubiomes_version(version_id)?;
    let seed = parse_java_seed(seed_text)?;
    let dimension = parse_dimension(dimension_text)?;
    let generator = CubiomesGenerator::new(version, dimension, seed, flags(large_biomes))?;
    let grid = generator.biomes(scale, GridPos { x, y, z }, [width, 1, height])?;
    let counts = biome_counts(version, &grid);
    let image = match png {
        Some(path) => Some(write_biome_png(version, &grid, cell_size, path)?),
        None => None,
    };
    if json {
        let rows: Vec<serde_json::Value> = counts
            .iter()
            .map(|(name, id, count, color)| {
                serde_json::json!({"biome": name, "id": id, "cells": count, "color": color})
            })
            .collect();
        println!(
            "{}",
            serde_json::to_string_pretty(&serde_json::json!({
                "version": version.id,
                "seed": seed.signed(),
                "dimension": dimension.id(),
                "scale": scale,
                "origin": {"x": x, "y": y, "z": z},
                "cells": {"width": width, "height": height},
                "image": image.map(|(w, h)| serde_json::json!({"width": w, "height": h, "path": png.map(|p| p.display().to_string())})),
                "biomes": rows,
                "level": "Compatible",
                "note": "Biome cells at the selected scale. This is not block terrain.",
            }))?
        );
    } else {
        println!(
            "Java {} | seed {} | {} | scale 1:{scale} | {}x{} cells",
            version.id,
            seed.signed(),
            dimension.label(),
            width,
            height
        );
        for (name, id, count, _) in &counts {
            let percent = *count as f64 * 100.0 / grid.len() as f64;
            println!("  {name:<32} id {id:>3}  {count:>8} cells  {percent:5.1}%");
        }
        if let (Some(path), Some((w, h))) = (png, image) {
            println!("wrote {w}x{h} PNG to {}", path.display());
        }
        println!("level: Compatible (Cubiomes biome model, not block terrain)");
    }
    Ok(())
}

fn is_region_grid_kind(kind: StructureKind) -> bool {
    !matches!(
        kind,
        StructureKind::Stronghold
            | StructureKind::Mineshaft
            | StructureKind::DesertWell
            | StructureKind::Geode
            | StructureKind::EndGateway
            | StructureKind::EndIsland
    )
}

#[allow(clippy::too_many_arguments)]
fn cmd_structures(
    version_id: &str,
    seed_text: &str,
    kind_text: &str,
    center_x: f64,
    center_z: f64,
    radius: f64,
    attempts_only: bool,
    limit: usize,
    json: bool,
) -> Result<()> {
    let version = cubiomes_version(version_id)?;
    let seed = parse_java_seed(seed_text)?;
    let kind = StructureKind::parse(kind_text)
        .ok_or_else(|| anyhow!("unknown structure kind {kind_text}"))?;
    let radius = radius.max(0.0);
    if kind == StructureKind::Stronghold {
        let mut generator =
            CubiomesGenerator::new(version, Dimension::Overworld, seed, GenFlags::NONE)?;
        let mut search = generator.start_strongholds()?;
        let estimate = search.first_estimate();
        let mut rows = Vec::new();
        while rows.len() < limit {
            let Some(position) = search.next(&generator)? else {
                break;
            };
            let distance = ((position.x as f64 - center_x).powi(2)
                + (position.z as f64 - center_z).powi(2))
            .sqrt();
            if radius > 0.0 && distance > radius {
                continue;
            }
            rows.push(serde_json::json!({
                "kind": kind.id(),
                "x": position.x,
                "z": position.z,
                "distance": (distance * 10.0).round() / 10.0,
                "status": "ring-viable",
                "index": rows.len() + 1,
            }));
        }
        if json {
            println!(
                "{}",
                serde_json::to_string_pretty(&serde_json::json!({
                    "version": version.id,
                    "seed": seed.signed(),
                    "kind": kind.id(),
                    "first_estimate": {"x": estimate.x, "z": estimate.z},
                    "results": rows,
                    "note": "Stronghold positions come from the ring algorithm with biome checks. Not block-confirmed.",
                }))?
            );
        } else {
            println!("Java {} | seed {} | Strongholds", version.id, seed.signed());
            println!("first estimate: ({}, {})", estimate.x, estimate.z);
            for (index, row) in rows.iter().enumerate() {
                println!(
                    "  #{:<3} ({:>8}, {:>8})  {:>8.1} blocks  status: ring-viable",
                    index + 1,
                    row["x"].as_i64().unwrap_or_default(),
                    row["z"].as_i64().unwrap_or_default(),
                    row["distance"].as_f64().unwrap_or_default()
                );
            }
            println!("note: strongholds are not block-confirmed by this command");
        }
        return Ok(());
    }
    if !is_region_grid_kind(kind) {
        bail!(
            "{} is not available in the region-grid finder yet",
            kind.label()
        );
    }
    let config = structure_config(version, kind)?.ok_or_else(|| {
        anyhow!(
            "Java {} has no placement grid for {}",
            version.id,
            kind.label()
        )
    })?;
    let region_size = i64::from(config.region_size.max(1));
    let center_chunk_x = (center_x / 16.0).floor() as i64;
    let center_chunk_z = (center_z / 16.0).floor() as i64;
    let radius_chunks = (radius / 16.0).ceil() as i64;
    let min_rx = (center_chunk_x - radius_chunks).div_euclid(region_size);
    let max_rx = (center_chunk_x + radius_chunks).div_euclid(region_size);
    let min_rz = (center_chunk_z - radius_chunks).div_euclid(region_size);
    let max_rz = (center_chunk_z + radius_chunks).div_euclid(region_size);
    let count_x = max_rx - min_rx + 1;
    let count_z = max_rz - min_rz + 1;
    if count_x * count_z > 250_000 {
        bail!(
            "search area covers {} regions; reduce --radius",
            count_x * count_z
        );
    }
    let mut generator = if attempts_only {
        None
    } else {
        Some(CubiomesGenerator::new(
            version,
            config.dimension,
            seed,
            GenFlags::NONE,
        )?)
    };
    let mut found: Vec<(i64, i64, f64, i32, i32, &'static str)> = Vec::new();
    for rz in min_rz..=max_rz {
        for rx in min_rx..=max_rx {
            let rx32 = i32::try_from(rx).map_err(|_| anyhow!("region x is outside i32 range"))?;
            let rz32 = i32::try_from(rz).map_err(|_| anyhow!("region z is outside i32 range"))?;
            let Some(position) = structure_pos(version, kind, seed, rx32, rz32)? else {
                continue;
            };
            let distance = ((position.x as f64 - center_x).powi(2)
                + (position.z as f64 - center_z).powi(2))
            .sqrt();
            if radius > 0.0 && distance > radius {
                continue;
            }
            let viable = if let Some(generator) = generator.as_mut() {
                let x = i32::try_from(position.x)
                    .map_err(|_| anyhow!("structure x is outside i32 range"))?;
                let z = i32::try_from(position.z)
                    .map_err(|_| anyhow!("structure z is outside i32 range"))?;
                generator.structure_viable(kind, x, z)?
            } else {
                false
            };
            if attempts_only || viable {
                found.push((
                    position.x,
                    position.z,
                    distance,
                    rx32,
                    rz32,
                    if attempts_only {
                        "attempt"
                    } else {
                        "biome-viable"
                    },
                ));
            }
        }
    }
    found.sort_by(|a, b| {
        a.2.partial_cmp(&b.2)
            .unwrap_or(std::cmp::Ordering::Equal)
            .then(a.0.cmp(&b.0))
            .then(a.1.cmp(&b.1))
    });
    found.truncate(limit);
    let modern_approx = version.id != "b1.7"
        && version.id != "b1.8"
        && !matches!(
            version.id,
            "1.0"
                | "1.1"
                | "1.2"
                | "1.3"
                | "1.4"
                | "1.5"
                | "1.6"
                | "1.7"
                | "1.8"
                | "1.9"
                | "1.10"
                | "1.11"
                | "1.12"
                | "1.13"
                | "1.14"
                | "1.15"
                | "1.16.1"
                | "1.16"
                | "1.17"
        );
    if json {
        let rows: Vec<serde_json::Value> = found
            .iter()
            .map(|(x, z, distance, rx, rz, status)| {
                serde_json::json!({
                    "kind": kind.id(),
                    "x": x,
                    "z": z,
                    "distance": (distance * 10.0).round() / 10.0,
                    "region": {"x": rx, "z": rz},
                    "status": status,
                })
            })
            .collect();
        println!(
            "{}",
            serde_json::to_string_pretty(&serde_json::json!({
                "version": version.id,
                "seed": seed.signed(),
                "kind": kind.id(),
                "dimension": config.dimension.id(),
                "center": {"x": center_x, "z": center_z},
                "radius": radius,
                "viability_level": if attempts_only { "attempt" } else if modern_approx { "Approximate" } else { "Compatible" },
                "results": rows,
                "note": "biome-viable is a Cubiomes biome check, not block confirmation. Some height-dependent structures can still fail.",
            }))?
        );
    } else {
        println!(
            "Java {} | seed {} | {} | {} | center ({center_x}, {center_z}), radius {radius}, regions {}x{}",
            version.id,
            seed.signed(),
            kind.label(),
            config.dimension.label(),
            count_x,
            count_z
        );
        for (index, (x, z, distance, rx, rz, status)) in found.iter().enumerate() {
            println!(
                "  #{:<3} ({x:>8}, {z:>8})  {distance:>8.1} blocks  {status:<12}  region ({rx}, {rz})",
                index + 1
            );
        }
        println!(
            "viability level: {}",
            if attempts_only {
                "attempt only"
            } else if modern_approx {
                "Approximate (biome check; height checks may fail in 1.18+)"
            } else {
                "Compatible (biome check)"
            }
        );
    }
    Ok(())
}

fn cmd_spawn(version_id: &str, seed_text: &str, json: bool) -> Result<()> {
    let version = cubiomes_version(version_id)?;
    let seed = parse_java_seed(seed_text)?;
    let mut generator =
        CubiomesGenerator::new(version, Dimension::Overworld, seed, GenFlags::NONE)?;
    let estimate = generator.estimate_spawn()?;
    let spawn = generator.spawn()?;
    if json {
        println!(
            "{}",
            serde_json::to_string_pretty(&serde_json::json!({
                "version": version.id,
                "seed": seed.signed(),
                "estimate": {"x": estimate.x, "z": estimate.z},
                "spawn": {"x": spawn.x, "z": spawn.z},
                "level": "Approximate",
                "note": "Cubiomes estimates spawn from biomes and a grass/podzol statistic, not from generated blocks.",
            }))?
        );
    } else {
        println!("Java {} | seed {}", version.id, seed.signed());
        println!("spawn estimate: ({}, {})", spawn.x, spawn.z);
        println!("coarse estimate: ({}, {})", estimate.x, estimate.z);
        println!("level: Approximate (biome statistic, not block-confirmed)");
    }
    Ok(())
}

fn cmd_slime(
    seed_text: &str,
    center_chunk_x: i32,
    center_chunk_z: i32,
    radius: i32,
    limit: usize,
    json: bool,
) -> Result<()> {
    let seed = parse_java_seed(seed_text)?;
    let radius = radius.clamp(0, 512);
    if (radius as i64 * 2 + 1).pow(2) > 1_000_000 {
        bail!("slime search area is too large");
    }
    let mut found = Vec::new();
    let mut counts = 0usize;
    for dz in -radius..=radius {
        for dx in -radius..=radius {
            let Some(cx) = center_chunk_x.checked_add(dx) else {
                continue;
            };
            let Some(cz) = center_chunk_z.checked_add(dz) else {
                continue;
            };
            if is_slime_chunk(seed, cx, cz) {
                counts += 1;
                found.push((dx * dx + dz * dz, cx, cz));
            }
        }
    }
    found.sort_by_key(|(distance, cx, cz)| (*distance, *cx, *cz));
    if json {
        let rows: Vec<serde_json::Value> = found
            .iter()
            .take(limit)
            .map(|(_, cx, cz)| serde_json::json!({"chunk_x": cx, "chunk_z": cz, "block_x": cx * 16, "block_z": cz * 16}))
            .collect();
        println!(
            "{}",
            serde_json::to_string_pretty(&serde_json::json!({
                "seed": seed.signed(),
                "center_chunk": {"x": center_chunk_x, "z": center_chunk_z},
                "radius_chunks": radius,
                "count": counts,
                "results": rows,
                "dedicated_slime_chunks": false,
                "level": "Compatible",
            }))?
        );
    } else {
        println!(
            "seed {} | chunks x {}..{} z {}..{} | {} slime chunks",
            seed.signed(),
            center_chunk_x - radius,
            center_chunk_x + radius,
            center_chunk_z - radius,
            center_chunk_z + radius,
            counts
        );
        for (_, cx, cz) in found.iter().take(limit) {
            println!("  chunk ({cx}, {cz})  blocks ({}, {})", cx * 16, cz * 16);
        }
        println!("level: Compatible (slime chunks inside slime chunks are not included yet)");
    }
    Ok(())
}

fn load_data(data: &DataArgs) -> Result<std::sync::Arc<Java263Data>> {
    let cache = data.cache_dir.clone().unwrap_or_else(default_cache_dir);
    Java263Data::open(&cache, data.server_jar.as_deref(), data.allow_download)
}

fn require_26_3(version_id: &str) -> Result<()> {
    let version = java_version(version_id)?;
    if version.id != "26.3" || version.backend != "chunker-worldgen" {
        bail!(
            "terrain generation is only enabled for Java 26.3 in this build; Java {} uses backend {}",
            version.id,
            version.backend
        );
    }
    Ok(())
}

fn chunk_json(chunk: &ChunkData) -> serde_json::Value {
    let range = chunk.surface_height_range();
    let center_y = chunk.surface_y(8, 8);
    let center_block = chunk.surface_block_at(8, 8).map(|entry| entry.name.clone());
    let center_biome = chunk
        .biome_at(8, center_y.unwrap_or(chunk.min_y), 8)
        .map(|entry| entry.name.clone());
    let mut biomes: Vec<serde_json::Value> = chunk
        .surface_biome_counts()
        .into_iter()
        .map(|(name, count)| serde_json::json!({"biome": name, "columns": count}))
        .collect();
    biomes.sort_by(|a, b| b["columns"].as_u64().cmp(&a["columns"].as_u64()));
    let mut blocks: Vec<serde_json::Value> = chunk
        .surface_block_counts()
        .into_iter()
        .map(|(name, count)| serde_json::json!({"block": name, "columns": count}))
        .collect();
    blocks.sort_by(|a, b| b["columns"].as_u64().cmp(&a["columns"].as_u64()));
    serde_json::json!({
        "chunk_x": chunk.position.x,
        "chunk_z": chunk.position.z,
        "dimension": chunk.dimension.id(),
        "min_y": chunk.min_y,
        "height": chunk.height,
        "block_states": chunk.blocks.len(),
        "palette_entries": chunk.block_palette.len(),
        "non_air_blocks": chunk.non_air_count(),
        "surface_height_range": range.map(|(low, high)| serde_json::json!({"min": low, "max": high})),
        "center_column": {"x": chunk.position.block_x() + 8, "z": chunk.position.block_z() + 8, "surface_y": center_y, "surface_block": center_block, "biome": center_biome},
        "surface_biomes": biomes,
        "surface_blocks": blocks,
    })
}

fn cmd_terrain(
    version_id: &str,
    seed_text: &str,
    dimension_text: &str,
    chunk_x: i64,
    chunk_z: i64,
    data: &DataArgs,
    json: bool,
) -> Result<()> {
    require_26_3(version_id)?;
    let seed = parse_java_seed(seed_text)?;
    let dimension = parse_dimension(dimension_text)?;
    let started = Instant::now();
    let world = load_data(data)?;
    let generator = world.generator(seed, dimension)?;
    let chunk = generator.generate(chunk_x, chunk_z)?;
    let elapsed = started.elapsed().as_secs_f64();
    if json {
        println!(
            "{}",
            serde_json::to_string_pretty(&serde_json::json!({
                "version": "26.3",
                "backend": "chunker-worldgen 0.2.1",
                "seed": seed.signed(),
                "server_jar": world.jar_origin(),
                "accuracy": "Terrain stage only. Structures, features, beardifier, lighting and spawn are not applied.",
                "elapsed_seconds": elapsed,
                "chunk": chunk_json(&chunk),
            }))?
        );
        return Ok(());
    }
    let summary = chunk_json(&chunk);
    println!(
        "Java 26.3 terrain-stage chunk ({chunk_x}, {chunk_z}) in {}",
        dimension.label()
    );
    println!(
        "seed: {} | backend: chunker-worldgen 0.2.1 | {elapsed:.2}s",
        seed.signed()
    );
    println!("server data: {}", world.jar_origin());
    println!(
        "blocks filled: {} states, {} palette entries, {} non-air",
        summary["block_states"], summary["palette_entries"], summary["non_air_blocks"]
    );
    if let Some(range) = summary["surface_height_range"].as_object() {
        println!("surface height range: {}..{}", range["min"], range["max"]);
    }
    let center = &summary["center_column"];
    println!(
        "center column ({}, {}): y={}, block {}, biome {}",
        center["x"], center["z"], center["surface_y"], center["surface_block"], center["biome"]
    );
    println!("surface blocks:");
    for row in summary["surface_blocks"].as_array().into_iter().flatten() {
        println!(
            "  {:<34} {} columns",
            row["block"].as_str().unwrap_or("?"),
            row["columns"]
        );
    }
    println!("surface biomes:");
    for row in summary["surface_biomes"].as_array().into_iter().flatten() {
        println!(
            "  {:<34} {} columns",
            row["biome"].as_str().unwrap_or("?"),
            row["columns"]
        );
    }
    println!(
        "accuracy: terrain stage only; structures, features, beardifier, lighting and world spawn are not applied"
    );
    Ok(())
}

#[allow(clippy::too_many_arguments)]
fn cmd_render(
    version_id: &str,
    seed_text: &str,
    dimension_text: &str,
    chunk_x: i64,
    chunk_z: i64,
    chunk_radius: i64,
    yaw: f64,
    pitch: f64,
    distance: f64,
    fov: f64,
    width: u32,
    height: u32,
    fog_start: f64,
    fog_end: f64,
    cut_y: Option<i32>,
    out: &Path,
    data: &DataArgs,
    json: bool,
) -> Result<()> {
    require_26_3(version_id)?;
    if !(0..=12).contains(&chunk_radius) {
        bail!("--chunk-radius must be between 0 and 12");
    }
    if width == 0
        || height == 0
        || width > 8192
        || height > 8192
        || width as u64 * height as u64 > 40_000_000
    {
        bail!(
            "image size must be between 1 and 8192 pixels per side and at most 40 million pixels"
        );
    }
    let seed = parse_java_seed(seed_text)?;
    let dimension = parse_dimension(dimension_text)?;
    let started = Instant::now();
    let world = load_data(data)?;
    let generator = world.generator(seed, dimension)?;
    let side = chunk_radius * 2 + 1;
    let mut chunks = Vec::with_capacity((side * side) as usize);
    for cz in chunk_z - chunk_radius..=chunk_z + chunk_radius {
        for cx in chunk_x - chunk_radius..=chunk_x + chunk_radius {
            chunks.push(generator.generate(cx, cz)?);
        }
    }
    let generation_seconds = started.elapsed().as_secs_f64();
    let center = chunks
        .iter()
        .find(|chunk| chunk.position.x == chunk_x && chunk.position.z == chunk_z)
        .ok_or_else(|| anyhow!("center chunk was not generated"))?;
    let effective_cut = cut_y.or_else(|| (dimension == Dimension::Nether).then_some(100));
    let visible_y = top_visible_y(center, effective_cut);
    let target = [
        chunk_x as f64 * 16.0 + 8.5,
        visible_y as f64 + 4.0,
        chunk_z as f64 * 16.0 + 8.5,
    ];
    let mut orbit = OrbitCamera::new(target, yaw, pitch, distance);
    orbit.fov_y_deg = fov.clamp(15.0, 110.0);
    let meshes: Vec<_> = chunks
        .iter()
        .map(|chunk| mesh_chunk_cropped(chunk, effective_cut))
        .collect();
    let vertices: usize = meshes.iter().map(|mesh| mesh.mesh.vertex_count()).sum();
    let triangles: usize = meshes.iter().map(|mesh| mesh.mesh.triangle_count()).sum();
    let options = RenderOptions {
        background: [135, 180, 235],
        fog_start,
        fog_end,
        near: 0.05,
    };
    let meshing_started = Instant::now();
    let image = render_meshes(
        &meshes,
        &orbit.camera(),
        width as usize,
        height as usize,
        &options,
    );
    let render_seconds = meshing_started.elapsed().as_secs_f64();
    write_png(out, width, height, &image.rgb)?;
    let total_seconds = started.elapsed().as_secs_f64();
    let camera = orbit.camera();
    if json {
        println!(
            "{}",
            serde_json::to_string_pretty(&serde_json::json!({
                "version": "26.3",
                "seed": seed.signed(),
                "dimension": dimension.id(),
                "backend": "chunker-worldgen 0.2.1",
                "chunks": chunks.len(),
                "chunk_radius": chunk_radius,
                "cut_y": effective_cut,
                "triangles": triangles,
                "render_triangles": {"opaque": image.opaque_triangles, "translucent": image.translucent_triangles},
                "image": {"width": width, "height": height, "path": out.display().to_string()},
                "camera": {"eye": [camera.eye[0], camera.eye[1], camera.eye[2]], "target": camera.target, "fov_y_deg": camera.fov_y_deg},
                "seconds": {"generation": generation_seconds, "render": render_seconds, "total": total_seconds},
                "accuracy": "Terrain stage only, debug block colors, no Minecraft assets, no structures/features/lighting.",
            }))?
        );
    } else {
        println!(
            "Java 26.3 terrain render | seed {} | {}",
            seed.signed(),
            dimension.label()
        );
        println!(
            "generated {} chunks in {generation_seconds:.2}s",
            chunks.len()
        );
        if let Some(limit) = effective_cut {
            println!("cut: blocks above y={limit} are hidden");
        }
        println!(
            "mesh: {} vertices, {} triangles; rendered {} opaque + {} translucent triangles in {render_seconds:.2}s",
            vertices, triangles, image.opaque_triangles, image.translucent_triangles
        );
        println!(
            "camera: eye ({:.1}, {:.1}, {:.1}) -> target ({:.1}, {:.1}, {:.1}), fov {:.0} deg",
            camera.eye[0],
            camera.eye[1],
            camera.eye[2],
            camera.target[0],
            camera.target[1],
            camera.target[2],
            camera.fov_y_deg
        );
        println!(
            "wrote {}x{} PNG to {} ({total_seconds:.2}s total)",
            width,
            height,
            out.display()
        );
        println!(
            "note: debug block colors from the selected version registry, not Minecraft textures; terrain stage only"
        );
    }
    Ok(())
}

fn cmd_server_jar(data: &DataArgs) -> Result<()> {
    let world = load_data(data)?;
    println!("Minecraft 26.3 server data: {}", world.jar_origin());
    Ok(())
}

fn run(cli: Cli) -> Result<()> {
    match cli.command {
        Command::Versions {
            edition,
            matrix,
            json,
        } => cmd_versions(edition.as_deref(), matrix, json),
        Command::Seed { edition, input } => cmd_seed(&edition, &input),
        Command::Biome {
            version,
            seed,
            dimension,
            y,
            scale,
            large_biomes,
            json,
            x,
            z,
        } => cmd_biome(
            &version,
            &seed,
            &dimension,
            y,
            scale,
            large_biomes,
            json,
            x,
            z,
        ),
        Command::Biomes {
            version,
            seed,
            dimension,
            x,
            z,
            y,
            scale,
            width,
            height,
            cell_size,
            large_biomes,
            png,
            json,
        } => cmd_biomes(
            &version,
            &seed,
            &dimension,
            x,
            z,
            y,
            scale,
            width,
            height,
            cell_size,
            large_biomes,
            png.as_deref(),
            json,
        ),
        Command::Structures {
            version,
            seed,
            kind,
            center_x,
            center_z,
            radius,
            attempts_only,
            limit,
            json,
        } => cmd_structures(
            &version,
            &seed,
            &kind,
            center_x,
            center_z,
            radius,
            attempts_only,
            limit,
            json,
        ),
        Command::Spawn {
            version,
            seed,
            json,
        } => cmd_spawn(&version, &seed, json),
        Command::Slime {
            seed,
            center_chunk_x,
            center_chunk_z,
            radius,
            limit,
            json,
        } => cmd_slime(&seed, center_chunk_x, center_chunk_z, radius, limit, json),
        Command::Terrain {
            version,
            seed,
            dimension,
            chunk_x,
            chunk_z,
            data,
            json,
        } => cmd_terrain(&version, &seed, &dimension, chunk_x, chunk_z, &data, json),
        Command::Render {
            version,
            seed,
            dimension,
            chunk_x,
            chunk_z,
            chunk_radius,
            yaw,
            pitch,
            distance,
            fov,
            width,
            height,
            fog_start,
            fog_end,
            cut_y,
            out,
            data,
            json,
        } => cmd_render(
            &version,
            &seed,
            &dimension,
            chunk_x,
            chunk_z,
            chunk_radius,
            yaw,
            pitch,
            distance,
            fov,
            width,
            height,
            fog_start,
            fog_end,
            cut_y,
            &out,
            &data,
            json,
        ),
        Command::ServerJar { data } => cmd_server_jar(&data),
    }
}

fn main() {
    let cli = Cli::parse();
    if let Err(error) = run(cli) {
        eprintln!("error: {error:#}");
        std::process::exit(1);
    }
}
