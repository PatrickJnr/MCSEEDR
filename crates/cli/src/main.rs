use anyhow::{Context, Result, anyhow, bail};
use chunker_data::McVersion;
use clap::{Args, CommandFactory, Parser, Subcommand};
use mcseedr_core::{
    Aspect, BiomeId, DEFAULT_JAVA_VERSION, Dimension, Edition, Seed, StructureKind, VersionEntry,
    VoxelSource, default_cache_dir, find, for_edition, is_bedrock_slime_chunk, is_slime_chunk,
    jar_version_ids, matrix_markdown, snapshot_release,
};
use mcseedr_cubiomes::{
    CubiomesGenerator, GenFlags, GridPos, SeedSearchEvent, SeedSearchRequest, biome_color,
    biome_color_by_name, biome_name, is_structure_supported, mc_id_for_version, mc_id_from_name,
    shaded_relief_color, start_seed_search, structure_config, structure_pos, supported_structures,
};
use mcseedr_export::{
    ExportConfig, ExportSummary, default_jars_dir, download_version_jars, export, jar_file_ready,
    list_snapshots, server_jar_candidates, server_jar_ready, stored_jar_ready,
};
use mcseedr_java::{
    BlockTextures, ChunkData, ChunkDiskCache, DEFAULT_CHUNK_CACHE_BYTES, EnvironmentColors,
    FluidKind, Java263Data, Motion, Picture, jar_pictures, top_visible_y,
};
use mcseedr_renderer::{
    Fog, GpuMeshOptions, Lightmap, OrbitCamera, RenderOptions, mesh_gpu_chunk, render_gpu_meshes,
    render_mob, write_png,
};
use rayon::prelude::*;
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Instant;

const SHEET_COLOR: [u8; 3] = [34, 37, 43];
const LABEL_COLOR: [u8; 3] = [205, 210, 218];
const LABEL_HEIGHT: usize = 20;
const ABOVE_GROUND: i32 = 256;

#[derive(Parser, Debug)]
#[command(
    name = "mcseedr",
    version,
    about = "Explore Minecraft seeds without starting the game",
    after_help = "Without a command MCSEEDR draws a map from above:\n  mcseedr --ver 26.3 --seed dasboot --chunksize 16 --out map.png"
)]
struct Cli {
    #[arg(long, allow_hyphen_values = true, help = "Number or text")]
    seed: Option<String>,
    #[arg(long, help = "Game version, or all")]
    ver: Option<String>,
    #[arg(long, help = "overworld, nether or end")]
    dimension: Option<String>,
    #[arg(long, help = "Chunks along each side of the map")]
    chunksize: Option<u32>,
    #[arg(
        long,
        allow_hyphen_values = true,
        help = "Centre of the map in blocks, for example 0,0"
    )]
    pos: Option<String>,
    #[arg(
        long,
        allow_hyphen_values = true,
        help = "PNG file, or a folder with --ver all"
    )]
    out: Option<PathBuf>,
    #[arg(long, help = "Pixels per block")]
    scale: Option<u32>,
    #[arg(long, help = "Folder with the downloaded game files")]
    jars_dir: Option<PathBuf>,
    #[arg(long, help = "Cache folder")]
    cache_dir: Option<PathBuf>,
    #[arg(long, help = "Server file to use")]
    server_jar: Option<PathBuf>,
    #[arg(long, help = "Client file to use")]
    client_jar: Option<PathBuf>,
    #[arg(long, help = "Number of worker threads")]
    threads: Option<usize>,
    #[arg(long, help = "Never download game files")]
    no_download: bool,
    #[arg(
        long,
        allow_hyphen_values = true,
        help = "Time in seconds for moving textures"
    )]
    time: Option<f32>,
    #[arg(long, help = "Let mobs and textures move with the time")]
    animate: bool,
    #[command(subcommand)]
    command: Option<Command>,
}

#[derive(Args, Debug, Clone, Default)]
struct DataArgs {
    #[arg(long, help = "Cache folder")]
    cache_dir: Option<PathBuf>,
    #[arg(long, help = "Server file to use")]
    server_jar: Option<PathBuf>,
    #[arg(long, help = "Download missing game files from Mojang")]
    allow_download: bool,
}

#[derive(Args, Debug, Clone)]
struct EntityArgs {
    #[arg(long, help = "Game version, for example 26.3")]
    version: String,
    #[arg(long, help = "Folder with the downloaded game files")]
    jars_dir: Option<PathBuf>,
    #[arg(long, help = "Client file to use")]
    client_jar: Option<PathBuf>,
    #[arg(long, help = "PNG file to write")]
    out: Option<PathBuf>,
    #[arg(long, default_value_t = 128, help = "Size of one picture in pixels")]
    cell: usize,
    #[arg(
        long,
        help = "Mob to draw, for example \"fox[variant=snow]\", can be repeated"
    )]
    look: Vec<String>,
    #[arg(long, help = "Also draw every variant")]
    variants: bool,
    #[arg(long, help = "Print JSON")]
    json: bool,
}

#[derive(Args, Debug, Clone)]
struct RenderArgs {
    #[arg(long, help = "Game version, for example 26.3")]
    version: String,
    #[arg(long, allow_hyphen_values = true, help = "Number or text")]
    seed: String,
    #[arg(long, default_value = "overworld", help = "overworld, nether or end")]
    dimension: String,
    #[arg(
        long,
        default_value_t = 0,
        allow_hyphen_values = true,
        help = "Chunk position"
    )]
    chunk_x: i64,
    #[arg(
        long,
        default_value_t = 0,
        allow_hyphen_values = true,
        help = "Chunk position"
    )]
    chunk_z: i64,
    #[arg(long, default_value_t = 3, help = "Chunks around the centre")]
    chunk_radius: i64,
    #[arg(
        long,
        default_value_t = 35.0,
        allow_hyphen_values = true,
        help = "Direction of the camera in degrees"
    )]
    yaw: f64,
    #[arg(
        long,
        default_value_t = 26.0,
        allow_hyphen_values = true,
        help = "Tilt of the camera in degrees"
    )]
    pitch: f64,
    #[arg(
        long,
        default_value_t = 115.0,
        help = "Distance of the camera in blocks"
    )]
    distance: f64,
    #[arg(long, default_value_t = 60.0, help = "Field of view in degrees")]
    fov: f64,
    #[arg(long, default_value_t = 1280, help = "Width in pixels")]
    width: u32,
    #[arg(long, default_value_t = 720, help = "Height in pixels")]
    height: u32,
    #[arg(long, default_value_t = 90.0, help = "Distance where fog starts")]
    fog_start: f64,
    #[arg(
        long,
        default_value_t = 360.0,
        help = "Distance where fog hides everything"
    )]
    fog_end: f64,
    #[arg(
        long,
        default_value_t = 6000.0,
        help = "Time of day in game ticks, 6000 is noon"
    )]
    daytime: f64,
    #[arg(
        long,
        default_value_t = 0.0,
        help = "Time in seconds for moving mobs and textures"
    )]
    time: f64,
    #[arg(long, help = "Let mobs and textures move with the time")]
    animate: bool,
    #[arg(
        long,
        allow_hyphen_values = true,
        help = "Leave out everything above this height"
    )]
    cut_y: Option<i32>,
    #[arg(long, help = "PNG file to write")]
    out: PathBuf,
    #[command(flatten)]
    data: DataArgs,
    #[arg(long, help = "Print JSON")]
    json: bool,
}

#[derive(Subcommand, Debug, Clone)]
enum Command {
    #[command(about = "List the supported versions")]
    Versions {
        #[arg(long, help = "java or bedrock")]
        edition: Option<String>,
        #[arg(long, help = "Print the table of the documentation")]
        matrix: bool,
        #[arg(long, help = "Print JSON")]
        json: bool,
    },
    #[command(about = "List the snapshots at Mojang, or show what one of them changes")]
    Snapshots {
        #[arg(help = "Snapshot to look at, for example 26.4-snapshot-10")]
        id: Option<String>,
        #[command(flatten)]
        data: DataArgs,
        #[arg(long, help = "Print JSON")]
        json: bool,
    },
    #[command(about = "Show the number behind a text seed")]
    Seed {
        #[arg(long, default_value = "java", help = "java or bedrock")]
        edition: String,
        #[arg(help = "Seed as typed into the game")]
        input: String,
    },
    #[command(about = "Name the biome at a position")]
    Biome {
        #[arg(long, default_value = "java", help = "java or bedrock")]
        edition: String,
        #[arg(long, help = "Game version, for example 26.3")]
        version: String,
        #[arg(long, allow_hyphen_values = true, help = "Number or text")]
        seed: String,
        #[arg(long, default_value = "overworld", help = "overworld, nether or end")]
        dimension: String,
        #[arg(long, default_value_t = 63, help = "Height in blocks")]
        y: i32,
        #[arg(long, default_value_t = 1, help = "1 for blocks, 4 for biome cells")]
        scale: i32,
        #[arg(long, help = "World type Large Biomes, for versions without 3D worlds")]
        large_biomes: bool,
        #[command(flatten)]
        data: DataArgs,
        #[arg(long, help = "Print JSON")]
        json: bool,
        #[arg(allow_hyphen_values = true, help = "Position in blocks")]
        x: i32,
        #[arg(allow_hyphen_values = true, help = "Position in blocks")]
        z: i32,
    },
    #[command(about = "Draw or print a biome map")]
    Biomes {
        #[arg(long, default_value = "java", help = "java or bedrock")]
        edition: String,
        #[arg(long, help = "Game version, for example 26.3")]
        version: String,
        #[arg(long, allow_hyphen_values = true, help = "Number or text")]
        seed: String,
        #[arg(long, default_value = "overworld", help = "overworld, nether or end")]
        dimension: String,
        #[arg(long, default_value_t = 0, help = "Left edge in blocks")]
        #[arg(allow_hyphen_values = true)]
        x: i32,
        #[arg(long, default_value_t = 0, help = "Top edge in blocks")]
        #[arg(allow_hyphen_values = true)]
        z: i32,
        #[arg(
            long,
            allow_hyphen_values = true,
            help = "Height in blocks, the surface when left out"
        )]
        y: Option<i32>,
        #[arg(
            long,
            default_value_t = 4,
            help = "Blocks per cell: 1, 4, 16, 64 or 256"
        )]
        scale: i32,
        #[arg(long, default_value_t = 128, help = "Cells from left to right")]
        width: usize,
        #[arg(long, default_value_t = 128, help = "Cells from top to bottom")]
        height: usize,
        #[arg(long, default_value_t = 4, help = "Pixels per cell")]
        cell_size: u32,
        #[arg(long, help = "World type Large Biomes, for versions without 3D worlds")]
        large_biomes: bool,
        #[arg(long, help = "Shade hills, for versions without 3D worlds")]
        relief: bool,
        #[command(flatten)]
        data: DataArgs,
        #[arg(long, help = "PNG file to write")]
        png: Option<PathBuf>,
        #[arg(long, help = "Print JSON")]
        json: bool,
    },
    #[command(about = "Find structures around a position")]
    Structures {
        #[arg(long, help = "Game version, for example 26.3")]
        version: String,
        #[arg(long, allow_hyphen_values = true, help = "Number or text")]
        seed: String,
        #[arg(long, default_value = "village", help = "Structure to look for")]
        kind: String,
        #[arg(
            long,
            default_value_t = 0.0,
            allow_hyphen_values = true,
            help = "Centre of the search in blocks"
        )]
        center_x: f64,
        #[arg(
            long,
            default_value_t = 0.0,
            allow_hyphen_values = true,
            help = "Centre of the search in blocks"
        )]
        center_z: f64,
        #[arg(long, default_value_t = 2000.0, help = "Search radius in blocks")]
        radius: f64,
        #[arg(long, help = "List every place the game tries, also those that fail")]
        attempts_only: bool,
        #[arg(long, help = "List the kinds of this version")]
        list: bool,
        #[arg(long, default_value_t = 50, help = "Most results to list")]
        limit: usize,
        #[arg(long, help = "Generate the nearest one and count its blocks")]
        verify: bool,
        #[arg(long, help = "Print JSON")]
        json: bool,
    },
    #[command(about = "Look for seeds with a structure near a position")]
    Search {
        #[arg(long, help = "Game version, for example 26.3")]
        version: String,
        #[arg(long, allow_hyphen_values = true, help = "First seed to try")]
        start: String,
        #[arg(long, default_value_t = 1000, help = "Number of seeds to try")]
        count: u64,
        #[arg(long, default_value = "village", help = "Structure to look for")]
        kind: String,
        #[arg(
            long,
            default_value_t = 0.0,
            allow_hyphen_values = true,
            help = "Centre of the search in blocks"
        )]
        center_x: f64,
        #[arg(
            long,
            default_value_t = 0.0,
            allow_hyphen_values = true,
            help = "Centre of the search in blocks"
        )]
        center_z: f64,
        #[arg(long, default_value_t = 1024.0, help = "Search radius in blocks")]
        radius: f64,
        #[arg(long, default_value_t = 0.0, help = "Skip structures closer than this")]
        min_distance: f64,
        #[arg(long, default_value_t = 1, help = "Most results to list")]
        limit: usize,
        #[arg(long, help = "Number of worker threads")]
        threads: Option<usize>,
        #[arg(
            long,
            help = "Print matches as they are found instead of in seed order"
        )]
        unordered: bool,
        #[arg(long, help = "Print JSON")]
        json: bool,
    },
    #[command(about = "Find the world spawn")]
    Spawn {
        #[arg(long, help = "Game version, for example 26.3")]
        version: String,
        #[arg(long, allow_hyphen_values = true, help = "Number or text")]
        seed: String,
        #[command(flatten)]
        data: DataArgs,
        #[arg(long, help = "Print JSON")]
        json: bool,
    },
    #[command(about = "List slime chunks")]
    Slime {
        #[arg(long, default_value = "java", help = "java or bedrock")]
        edition: String,
        #[arg(long, allow_hyphen_values = true, help = "Number or text")]
        seed: String,
        #[arg(
            long,
            default_value_t = 0,
            allow_hyphen_values = true,
            help = "Centre in chunks"
        )]
        center_chunk_x: i32,
        #[arg(
            long,
            default_value_t = 0,
            allow_hyphen_values = true,
            help = "Centre in chunks"
        )]
        center_chunk_z: i32,
        #[arg(long, default_value_t = 16, help = "Search radius in chunks")]
        radius: i32,
        #[arg(long, default_value_t = 50, help = "Most results to list")]
        limit: usize,
        #[arg(long, help = "Print JSON")]
        json: bool,
    },
    #[command(about = "Generate one chunk and describe it")]
    Terrain {
        #[arg(long, help = "Game version, for example 26.3")]
        version: String,
        #[arg(long, allow_hyphen_values = true, help = "Number or text")]
        seed: String,
        #[arg(long, default_value = "overworld", help = "overworld, nether or end")]
        dimension: String,
        #[arg(
            long,
            default_value_t = 0,
            allow_hyphen_values = true,
            help = "Chunk position"
        )]
        chunk_x: i64,
        #[arg(
            long,
            default_value_t = 0,
            allow_hyphen_values = true,
            help = "Chunk position"
        )]
        chunk_z: i64,
        #[command(flatten)]
        data: DataArgs,
        #[arg(long, help = "Print JSON")]
        json: bool,
        #[arg(long, help = "Add every block to the JSON")]
        blocks: bool,
    },
    #[command(about = "Draw a 3D picture without a graphics card")]
    Render(RenderArgs),
    #[command(about = "Download the official server file of a version")]
    ServerJar {
        #[arg(long, default_value = DEFAULT_JAVA_VERSION, help = "Game version, for example 26.3")]
        version: String,
        #[command(flatten)]
        data: DataArgs,
    },
    #[command(about = "Check the block models and textures of a version")]
    Textures {
        #[arg(long, help = "Game version, for example 26.3")]
        version: String,
        #[arg(long, help = "Folder with the downloaded game files")]
        jars_dir: Option<PathBuf>,
        #[arg(long, help = "Client file to use")]
        client_jar: Option<PathBuf>,
        #[arg(long, help = "PNG file for the texture atlas")]
        out: Option<PathBuf>,
        #[arg(long, help = "Print JSON")]
        json: bool,
    },
    #[command(about = "Draw the mobs of a version")]
    Entities(EntityArgs),
    #[command(about = "Export a map for every saved seed")]
    SavedExport {
        #[arg(long, help = "File with saved seeds, otherwise that of the app")]
        file: Option<PathBuf>,
        #[arg(long, help = "Folder for the maps")]
        out: PathBuf,
        #[arg(long, default_value_t = 4, help = "Chunks along each side of the map")]
        chunksize: u32,
        #[arg(long, help = "Print JSON")]
        json: bool,
    },
    #[command(about = "Show or clear the stored files")]
    Cache {
        #[arg(long, default_value = "stats", help = "stats, trim or clear")]
        action: String,
        #[arg(long, help = "Category to clear, safe or all")]
        category: Option<String>,
        #[arg(long, help = "Cache folder")]
        cache_dir: Option<PathBuf>,
        #[arg(long, help = "Size limit for trim")]
        max_bytes: Option<u64>,
        #[arg(long, help = "Print JSON")]
        json: bool,
    },
}

fn java_version(id: &str) -> Result<&'static VersionEntry> {
    find(Edition::Java, id)
        .ok_or_else(|| anyhow!("unknown Java version {id}; run 'mcseedr versions'"))
}

fn edition_short(edition: Edition) -> &'static str {
    match edition {
        Edition::Java => "Java",
        Edition::Bedrock => "Bedrock",
    }
}

fn parse_edition_name(value: &str) -> Result<Edition> {
    Edition::parse(value).ok_or_else(|| anyhow!("unknown edition {value}"))
}

fn cubiomes_version_for(edition: Edition, id: &str) -> Result<&'static VersionEntry> {
    let version = find(edition, id).ok_or_else(|| {
        anyhow!(
            "unknown {} version {id}; run 'mcseedr versions'",
            edition.label()
        )
    })?;
    if version.backend != "cubiomes" && version.backend != "cubiomes-biomes" {
        bail!(
            "{} {} has no Cubiomes biome backend in this build (backend: {}); run 'mcseedr versions'",
            edition_short(edition),
            version.id,
            version.backend
        );
    }
    if !version.capability(Aspect::Biomes).is_supported() {
        bail!(
            "{} {} has no supported biome backend in this build",
            edition_short(edition),
            version.id
        );
    }
    Ok(version)
}

fn cubiomes_version(id: &str) -> Result<&'static VersionEntry> {
    cubiomes_version_for(Edition::Java, id)
}

fn parse_seed(edition: Edition, input: &str) -> Result<Seed> {
    Seed::parse(edition, input).map_err(Into::into)
}

fn parse_java_seed(input: &str) -> Result<Seed> {
    parse_seed(Edition::Java, input)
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

fn biome_cell(scale: i32, [x, y, z]: [i32; 3]) -> GridPos {
    let scale = scale.max(1);
    GridPos {
        x: x.div_euclid(scale),
        y: y.div_euclid(scale.min(4)),
        z: z.div_euclid(scale),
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

fn cmd_snapshots(id: Option<&str>, data: &DataArgs, json: bool) -> Result<()> {
    let Some(id) = id else {
        let snapshots = list_snapshots()?;
        if json {
            println!("{}", serde_json::to_string_pretty(&snapshots)?);
        } else {
            println!("{}", snapshots.join("\n"));
        }
        return Ok(());
    };
    if snapshot_release(id).is_none() {
        bail!("{id} is not a snapshot since 26.1, try a name such as 26.4-snapshot-10");
    }
    let report = load_data(data, id)?.snapshot_report();
    let report = report.with_context(|| format!("the server jar of {id} is a release"))?;
    if json {
        let broken = report.broken.iter();
        let broken = broken.map(|(dimension, error)| (dimension.id(), error.as_str()));
        let report = serde_json::json!({
            "id": report.id,
            "rules": report.rules,
            "changed_generator_classes": report.changed,
            "new_blocks": report.new_blocks.iter().cloned().collect::<BTreeMap<_, _>>(),
            "left_out": report.left_out.iter().cloned().collect::<BTreeMap<_, _>>(),
            "broken": broken.collect::<BTreeMap<_, _>>(),
        });
        println!("{}", serde_json::to_string_pretty(&report)?);
        return Ok(());
    }
    println!("{} is read with the rules of {}", report.id, report.rules);
    println!("dimensions that cannot be built: {}", report.broken.len());
    for (dimension, error) in &report.broken {
        println!("  {}: {error}", dimension.id());
    }
    println!("generator classes that differ: {}", report.changed.len());
    for name in &report.changed {
        println!("  {name}");
    }
    println!(
        "new blocks, with the shape of a similar one: {}",
        report.new_blocks.len()
    );
    for (new, like) in &report.new_blocks {
        println!("  {new}: {like}");
    }
    println!("left out: {}", report.left_out.len());
    for (what, reason) in &report.left_out {
        println!("  {what}: {reason}");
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
        match edition {
            Edition::Java => {
                println!(
                    "note: text seeds use Java String.hashCode and are sign-extended to 64 bits"
                )
            }
            Edition::Bedrock => println!(
                "note: Bedrock 1.18+ text seeds use the same Java String.hashCode and 64-bit seed as Java Edition"
            ),
        }
    }
    Ok(())
}

#[allow(clippy::too_many_arguments)]
fn check_dimension_capability(version: &VersionEntry, dimension: Dimension) -> Result<()> {
    let cap = match dimension {
        Dimension::Overworld => Aspect::Overworld,
        Dimension::Nether => Aspect::Nether,
        Dimension::End => Aspect::End,
    };
    if !version.capability(cap).is_supported() {
        bail!(
            "{} is {} for {} {} in this build",
            dimension.label(),
            version.capability(cap).label(),
            edition_short(version.edition),
            version.id
        );
    }
    Ok(())
}

struct BiomeArea {
    dimension: Dimension,
    corner: [i32; 2],
    y: Option<i32>,
    scale: i32,
    size: [usize; 2],
    large_biomes: bool,
    relief: bool,
}

struct BiomeKind {
    id: Option<i32>,
    name: String,
    color: [u8; 3],
    cells: usize,
}

struct BiomeMap {
    kinds: Vec<BiomeKind>,
    cells: Vec<usize>,
    heights: Option<Vec<f32>>,
}

fn biome_version(edition: Edition, id: &str) -> Result<&'static VersionEntry> {
    match find(edition, id) {
        Some(version) if version.backend == "chunker-worldgen" => Ok(version),
        _ => cubiomes_version_for(edition, id),
    }
}

fn biome_map(
    version: &'static VersionEntry,
    seed: Seed,
    area: &BiomeArea,
    data: &DataArgs,
) -> Result<BiomeMap> {
    check_dimension_capability(version, area.dimension)?;
    if !matches!(area.scale, 1 | 4 | 16 | 64 | 256) {
        bail!("--scale must be 1, 4, 16, 64 or 256");
    }
    if version.backend == "chunker-worldgen" {
        jar_biome_map(version, seed, area, data)
    } else {
        cubiomes_biome_map(version, seed, area)
    }
}

fn jar_biome_map(
    version: &'static VersionEntry,
    seed: Seed,
    area: &BiomeArea,
    data: &DataArgs,
) -> Result<BiomeMap> {
    if area.large_biomes || area.relief {
        bail!(
            "--large-biomes and --relief are only for versions without 3D worlds, not for Java {}",
            version.id
        );
    }
    let middle = |edge: i32| edge.div_euclid(area.scale) * area.scale + area.scale / 2;
    let ([x, z], [width, height]) = (area.corner.map(middle), area.size);
    let count = width.checked_mul(height).filter(|count| *count > 0);
    let count = count
        .filter(|count| *count <= 16_000_000)
        .ok_or_else(|| anyhow!("a map needs 1 to 16,000,000 cells"))?;
    let step = |from: i32, cells: usize| from.saturating_add((cells as i32) * area.scale);
    let places: Vec<[i32; 2]> = (0..count)
        .map(|cell| [step(x, cell % width), step(z, cell / width)])
        .collect();
    let generator = load_data(data, version.id)?.generator(seed, area.dimension)?;
    let found: Vec<u16> = places
        .par_chunks((count / 64).max(4096))
        .flat_map_iter(|part| generator.biomes_at(part, area.y, area.scale == 1))
        .collect();
    let kind = |id: i32| {
        let name = generator.biome(id as u16).name;
        BiomeKind {
            id: None,
            color: biome_color_by_name(&name).unwrap_or([128; 3]),
            name: name.trim_start_matches("minecraft:").to_string(),
            cells: 0,
        }
    };
    Ok(sort_biomes(found.into_iter().map(i32::from), kind))
}

fn cubiomes_biome_map(
    version: &'static VersionEntry,
    seed: Seed,
    area: &BiomeArea,
) -> Result<BiomeMap> {
    if area.relief && version.edition == Edition::Bedrock {
        bail!("Approximate relief is not offered for Bedrock because block terrain is Unsupported");
    }
    if area.relief && area.scale != 4 {
        bail!("--relief requires --scale 4 (1:4 Cubiomes relief cells)");
    }
    let surface = if mc_id_for_version(version) < mc_id_from_name("1.18") {
        63
    } else {
        ABOVE_GROUND
    };
    let ([x, z], [width, height]) = (area.corner, area.size);
    let origin = biome_cell(area.scale, [x, area.y.unwrap_or(surface), z]);
    let generator =
        CubiomesGenerator::new(version, area.dimension, seed, flags(area.large_biomes))?;
    let grid = generator.biomes(area.scale, origin, [width, 1, height])?;
    let heights = match area.relief {
        true => Some(generator.approx_heights(origin.x, origin.z, width, height)?),
        false => None,
    };
    let kind = |id: i32| BiomeKind {
        id: Some(id),
        name: biome_name(version, BiomeId(id)),
        color: biome_color(BiomeId(id)),
        cells: 0,
    };
    Ok(BiomeMap {
        heights,
        ..sort_biomes(grid.ids.into_iter(), kind)
    })
}

fn sort_biomes(ids: impl Iterator<Item = i32>, kind: impl Fn(i32) -> BiomeKind) -> BiomeMap {
    let mut known: HashMap<i32, usize> = HashMap::new();
    let mut kinds: Vec<BiomeKind> = Vec::new();
    let cells = ids
        .map(|id| {
            let index = *known.entry(id).or_insert_with(|| {
                kinds.push(kind(id));
                kinds.len() - 1
            });
            kinds[index].cells += 1;
            index
        })
        .collect();
    BiomeMap {
        kinds,
        cells,
        heights: None,
    }
}

fn biome_note(version: &VersionEntry, relief: bool) -> String {
    match version.backend {
        "chunker-worldgen" => format!("From the official {} server file.", version.id),
        "cubiomes-biomes" => "Bedrock Overworld biome parity with Java since 1.18.30 via the Cubiomes biome model. Overworld biomes and the fixed Bedrock slime-chunk pattern are supported; terrain, features, caves and structures are not supported.".to_string(),
        _ if relief => "Cubiomes biome model with approximate surface heights. This is not block terrain and omits caves, features and structures.".to_string(),
        _ => "Cubiomes biome model. This is not block terrain.".to_string(),
    }
}

#[allow(clippy::too_many_arguments)]
fn cmd_biome(
    edition_text: &str,
    version_id: &str,
    seed_text: &str,
    dimension_text: &str,
    y: i32,
    scale: i32,
    large_biomes: bool,
    data: &DataArgs,
    json: bool,
    x: i32,
    z: i32,
) -> Result<()> {
    let edition = parse_edition_name(edition_text)?;
    let version = biome_version(edition, version_id)?;
    let seed = parse_seed(edition, seed_text)?;
    let area = BiomeArea {
        dimension: parse_dimension(dimension_text)?,
        corner: [x, z],
        y: Some(y),
        scale,
        size: [1, 1],
        large_biomes,
        relief: false,
    };
    let map = biome_map(version, seed, &area, data)?;
    let biome = &map.kinds[0];
    let level = version.capability(Aspect::Biomes).label();
    let note = biome_note(version, false);
    if json {
        println!(
            "{}",
            serde_json::to_string_pretty(&serde_json::json!({
                "edition": edition.id(),
                "version": version.id,
                "seed": seed.signed(),
                "dimension": area.dimension.id(),
                "x": x,
                "y": y,
                "z": z,
                "scale": scale,
                "biome_id": biome.id,
                "biome": biome.name,
                "color": biome.color,
                "level": level,
                "note": note,
            }))?
        );
    } else {
        let id = biome.id.map_or(String::new(), |id| format!("id {id}, "));
        let [red, green, blue] = biome.color;
        println!(
            "{} ({id}rgb {red}, {green}, {blue}, level: {level})",
            biome.name
        );
        println!(
            "{} {}, seed {}, {}, ({x}, {y}, {z}), scale 1:{scale}",
            edition_short(edition),
            version.id,
            seed.signed(),
            area.dimension.label()
        );
        println!("note: {note}");
    }
    Ok(())
}

fn write_biome_png(
    map: &BiomeMap,
    [columns, rows]: [usize; 2],
    cell_size: u32,
    path: &Path,
) -> Result<(u32, u32)> {
    let cell = cell_size.clamp(1, 32);
    let width = u32::try_from(columns)
        .ok()
        .and_then(|v| v.checked_mul(cell))
        .ok_or_else(|| anyhow!("image width overflows"))?;
    let height = u32::try_from(rows)
        .ok()
        .and_then(|v| v.checked_mul(cell))
        .ok_or_else(|| anyhow!("image height overflows"))?;
    if width > 16_384 || height > 16_384 || width as u64 * height as u64 > 100_000_000 {
        bail!("biome image is too large: {width}x{height}");
    }
    let mut rgb = vec![0u8; width as usize * height as usize * 3];
    for iz in 0..rows {
        for ix in 0..columns {
            let mut color = map.kinds[map.cells[iz * columns + ix]].color;
            if let Some(heights) = &map.heights {
                color = shaded_relief_color(color, heights, columns, rows, ix, iz);
            }
            for dy in 0..cell {
                for dx in 0..cell {
                    let px = ix * cell as usize + dx as usize;
                    let py = iz * cell as usize + dy as usize;
                    let offset = (py * width as usize + px) * 3;
                    rgb[offset..offset + 3].copy_from_slice(&color);
                }
            }
        }
    }
    write_png(path, width, height, &rgb)?;
    Ok((width, height))
}

#[allow(clippy::too_many_arguments)]
fn cmd_biomes(
    edition_text: &str,
    version_id: &str,
    seed_text: &str,
    dimension_text: &str,
    x: i32,
    z: i32,
    y: Option<i32>,
    scale: i32,
    width: usize,
    height: usize,
    cell_size: u32,
    large_biomes: bool,
    relief: bool,
    data: &DataArgs,
    png: Option<&Path>,
    json: bool,
) -> Result<()> {
    let edition = parse_edition_name(edition_text)?;
    let version = biome_version(edition, version_id)?;
    let seed = parse_seed(edition, seed_text)?;
    let area = BiomeArea {
        dimension: parse_dimension(dimension_text)?,
        corner: [x, z],
        y,
        scale,
        size: [width, height],
        large_biomes,
        relief,
    };
    let map = biome_map(version, seed, &area, data)?;
    let image = png
        .map(|path| write_biome_png(&map, area.size, cell_size, path))
        .transpose()?;
    let mut kinds: Vec<&BiomeKind> = map.kinds.iter().collect();
    kinds.sort_by(|a, b| b.cells.cmp(&a.cells).then(a.name.cmp(&b.name)));
    let level = version.capability(Aspect::Biomes).label();
    let note = biome_note(version, relief);
    if json {
        let rows: Vec<serde_json::Value> = kinds
            .iter()
            .map(|kind| {
                serde_json::json!({
                    "biome": kind.name,
                    "id": kind.id,
                    "cells": kind.cells,
                    "color": kind.color,
                })
            })
            .collect();
        println!(
            "{}",
            serde_json::to_string_pretty(&serde_json::json!({
                "edition": edition.id(),
                "version": version.id,
                "seed": seed.signed(),
                "dimension": area.dimension.id(),
                "scale": scale,
                "origin": {"x": x, "y": y, "z": z},
                "cells": {"width": width, "height": height},
                "image": image.map(|(w, h)| serde_json::json!({"width": w, "height": h, "path": png.map(|p| p.display().to_string())})),
                "biomes": rows,
                "relief": relief,
                "level": level,
                "note": note,
            }))?
        );
    } else {
        println!(
            "{} {} | seed {} | {} | scale 1:{scale} | {width}x{height} cells",
            edition_short(edition),
            version.id,
            seed.signed(),
            area.dimension.label()
        );
        for kind in kinds {
            let percent = kind.cells as f64 * 100.0 / map.cells.len() as f64;
            let id = kind.id.map_or(String::new(), |id| format!("id {id:>3}  "));
            println!(
                "  {:<32} {id}{:>8} cells  {percent:5.1}%",
                kind.name, kind.cells
            );
        }
        if let (Some(path), Some((w, h))) = (png, image) {
            println!("wrote {w}x{h} PNG to {}", path.display());
        }
        println!("level: {level}");
        println!("note: {note}");
    }
    Ok(())
}

fn is_region_grid_kind(kind: StructureKind) -> bool {
    kind != StructureKind::Stronghold && !kind.is_non_structure() && !kind.is_world_spawn()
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
    list: bool,
    limit: usize,
    verify: bool,
    json: bool,
) -> Result<()> {
    if !center_x.is_finite() || !center_z.is_finite() || !radius.is_finite() {
        bail!("center and radius must be finite numbers");
    }
    if center_x.abs() > 30_000_000.0 || center_z.abs() > 30_000_000.0 || radius > 30_000_000.0 {
        bail!(
            "center and radius must stay within the Minecraft world border (+/- 30,000,000 blocks)"
        );
    }
    let entry = java_version(version_id)?;
    if entry.backend == "chunker-worldgen" {
        if list {
            let data = open_chunker_data(entry)?;
            let inventory = data.structure_inventory()?;
            let mut rows: Vec<serde_json::Value> = inventory
                .iter()
                .map(|detail| {
                    serde_json::json!({
                        "id": detail.kind.id(),
                        "label": detail.kind.label(),
                        "dimension": detail.dimension.id(),
                        "finder": format!("official {} jar structure registry, placement and starts", entry.id),
                        "source": detail.source,
                        "structures": detail.structures.iter().map(|structure| serde_json::json!({
                            "id": structure.id,
                            "biomes": structure.biomes,
                            "step": structure.step,
                            "terrain_adaptation": structure.terrain_adaptation,
                            "height_rule": structure.height_rule,
                        })).collect::<Vec<_>>(),
                        "sets": detail.sets.iter().map(|set| serde_json::json!({
                            "id": set.id,
                            "placement": set.placement,
                            "spacing": set.spacing,
                            "separation": set.separation,
                            "salt": set.salt,
                            "frequency": set.frequency,
                            "frequency_reduction": set.frequency_reduction,
                            "spread": set.spread,
                            "exclusion": set.exclusion,
                            "ring_distance": set.ring_distance,
                            "ring_spread": set.ring_spread,
                            "ring_count": set.ring_count,
                            "entries": set.entries.iter().map(|entry| serde_json::json!({
                                "id": entry.id,
                                "weight": entry.weight,
                            })).collect::<Vec<_>>(),
                        })).collect::<Vec<_>>(),
                    })
                })
                .collect();
            rows.push(serde_json::json!({
                "id": StructureKind::WorldSpawn.id(),
                "label": StructureKind::WorldSpawn.label(),
                "dimension": "overworld",
                "finder": format!("official {} jar spawn search and surface rules", entry.id),
                "note": "World spawn point; not a structure",
            }));
            let not_structures: Vec<serde_json::Value> = StructureKind::ALL
                .iter()
                .filter(|kind| kind.is_non_structure())
                .map(|kind| {
                    serde_json::json!({
                        "id": kind.id(),
                        "label": kind.label(),
                        "note": kind.non_structure_note(),
                    })
                })
                .collect();
            if json {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&serde_json::json!({
                        "version": entry.id,
                        "backend": entry.backend,
                        "structures": rows,
                        "not_structures": not_structures,
                        "note": format!("Java {} lists only structure families present in the loaded official server jar data plus the exact world spawn point. Not-structure features and carvers are listed separately and never return a fake position.", entry.id),
                    }))?
                );
            } else {
                println!(
                    "Java {} | {} | {} jar structure finder entries (official structure registry, placement and starts):",
                    entry.id, entry.backend, entry.id
                );
                for detail in &inventory {
                    println!(
                        "  {:<22} {:<10} {}",
                        detail.kind.id(),
                        detail.dimension.label(),
                        detail.kind.label()
                    );
                }
                println!(
                    "  {:<22} {:<10} World Spawn (spawn point, not a structure)",
                    StructureKind::WorldSpawn.id(),
                    "Overworld"
                );
                println!("not structures in Java (not searchable, no fake positions):");
                for kind in StructureKind::ALL
                    .iter()
                    .filter(|kind| kind.is_non_structure())
                {
                    println!(
                        "  {:<22} {}",
                        kind.id(),
                        kind.non_structure_note().unwrap_or("not a structure")
                    );
                }
            }
            return Ok(());
        }
        let seed = parse_java_seed(seed_text)?;
        let kind = StructureKind::parse(kind_text)
            .ok_or_else(|| anyhow!("unknown structure kind {kind_text}"))?;
        if let Some(note) = kind.non_structure_note() {
            bail!("{note}");
        }
        let data = open_chunker_data(entry)?;
        let inventory = data.structure_inventory()?;
        if !kind.is_world_spawn() && !inventory.iter().any(|detail| detail.kind == kind) {
            let available: Vec<&str> = inventory
                .iter()
                .map(|detail| detail.kind.id())
                .chain(std::iter::once(StructureKind::WorldSpawn.id()))
                .collect();
            bail!(
                "{} is not present in the loaded official {} server jar structure data; available: {}",
                kind.label(),
                entry.id,
                available.join(", ")
            );
        }
        let dimension = kind.default_dimension();
        let generator = data.generator(seed, dimension)?;
        let sites = if attempts_only {
            generator.find_structure_attempts(kind, center_x, center_z, radius.max(0.0), limit)?
        } else {
            generator.find_structures(kind, center_x, center_z, radius.max(0.0), 0.0, limit)?
        };
        let verification = if verify && !attempts_only {
            sites
                .first()
                .map(|site| generator.verify_structure_location(kind, site))
                .transpose()?
        } else {
            None
        };
        let status = if kind.is_world_spawn() {
            "jar world spawn"
        } else if attempts_only {
            "jar placement attempt"
        } else {
            "jar structure start"
        };
        if json {
            let rows: Vec<serde_json::Value> = sites
                .iter()
                .map(|site| {
                    serde_json::json!({
                        "kind": kind.id(),
                        "dimension": dimension.id(),
                        "x": site.x,
                        "y": site.y,
                        "z": site.z,
                        "distance": (site.distance * 10.0).round() / 10.0,
                        "status": status,
                        "structure_id": site.id,
                    })
                })
                .collect();
            let verified = verification.as_ref().map(|evidence| {
                serde_json::json!({
                    "chunks_scanned": evidence.chunks_scanned,
                    "matched_blocks": evidence.matched_blocks.iter().map(|(name, count)| serde_json::json!({"block": name, "count": count})).collect::<Vec<_>>(),
                    "block_entities": evidence.block_entities,
                    "confirmed": !evidence.matched_blocks.is_empty(),
                })
            });
            println!(
                "{}",
                serde_json::to_string_pretty(&serde_json::json!({
                    "version": entry.id,
                    "seed": seed.signed(),
                    "kind": kind.id(),
                    "dimension": dimension.id(),
                    "results": rows,
                    "verification": verified,
                    "note": if kind.is_world_spawn() {
                        format!("Position comes from the official {} jar world spawn search and surface rules. World spawn is not a structure.", entry.id)
                    } else if attempts_only {
                        format!("Positions are raw placement attempts from the official {} server jar registry, not confirmed structure starts.", entry.id)
                    } else {
                        format!("Positions come from the official {} server jar structure registry, placement and structure starts.", entry.id)
                    },
                }))?
            );
        } else {
            println!(
                "Java {} | seed {} | {} | {}",
                entry.id,
                seed.signed(),
                kind.label(),
                dimension.label()
            );
            for (index, site) in sites.iter().enumerate() {
                println!(
                    "  #{:<3} ({:>8}, {:>8})  {:>8.1} blocks  status: {}",
                    index + 1,
                    site.x,
                    site.z,
                    site.distance,
                    status
                );
            }
            if let Some(evidence) = &verification {
                println!(
                    "verification: {} chunks scanned, matched blocks {:?}, block entities {}",
                    evidence.chunks_scanned, evidence.matched_blocks, evidence.block_entities
                );
            }
            println!(
                "note: {}",
                if kind.is_world_spawn() {
                    "world spawn is an exact spawn point, not a structure"
                } else {
                    "positions come from the official jar structure starts"
                }
            );
        }
        return Ok(());
    }
    let version = cubiomes_version(version_id)?;
    if list {
        let supported = supported_structures(version);
        let not_structures: Vec<serde_json::Value> = StructureKind::ALL
            .iter()
            .filter(|kind| kind.is_non_structure())
            .map(|kind| {
                serde_json::json!({
                    "id": kind.id(),
                    "label": kind.label(),
                    "note": kind.non_structure_note(),
                })
            })
            .collect();
        if json {
            let mut rows: Vec<serde_json::Value> = supported
                .iter()
                .map(|kind| {
                    serde_json::json!({
                        "id": kind.id(),
                        "label": kind.label(),
                        "dimension": structure_config(version, *kind).ok().flatten().map(|config| config.dimension.id()).or_else(|| kind.is_world_spawn().then_some("overworld")),
                    })
                })
                .collect();
            rows.push(serde_json::json!({
                "id": StructureKind::WorldSpawn.id(),
                "label": StructureKind::WorldSpawn.label(),
                "dimension": "overworld",
                "note": "Cubiomes spawn estimate; approximate, not block-confirmed; not a structure",
            }));
            println!(
                "{}",
                serde_json::to_string_pretty(&serde_json::json!({
                    "version": version.id,
                    "backend": version.backend,
                    "structures": rows,
                    "not_structures": not_structures,
                }))?
            );
        } else {
            println!(
                "Java {} | {} | {}-appropriate structure finder entries:",
                version.id, version.backend, version.id
            );
            for kind in supported {
                let dimension = structure_config(version, kind)
                    .ok()
                    .flatten()
                    .map(|config| config.dimension.label())
                    .unwrap_or("Overworld");
                println!("  {:<22} {:<10} {}", kind.id(), dimension, kind.label());
            }
            println!(
                "  {:<22} {:<10} World Spawn (Cubiomes spawn estimate, approximate, not a structure)",
                StructureKind::WorldSpawn.id(),
                "Overworld"
            );
            println!("not structures in Java (not searchable, no fake positions):");
            for kind in StructureKind::ALL
                .iter()
                .filter(|kind| kind.is_non_structure())
            {
                println!(
                    "  {:<22} {}",
                    kind.id(),
                    kind.non_structure_note().unwrap_or("not a structure")
                );
            }
        }
        return Ok(());
    }
    let seed = parse_java_seed(seed_text)?;
    let kind = StructureKind::parse(kind_text)
        .ok_or_else(|| anyhow!("unknown structure kind {kind_text}"))?;
    if let Some(note) = kind.non_structure_note() {
        bail!("{note}");
    }
    if kind.is_world_spawn() {
        let mut generator =
            CubiomesGenerator::new(version, Dimension::Overworld, seed, GenFlags::NONE)?;
        let spawn = generator.spawn()?;
        let estimate = generator.estimate_spawn()?;
        let distance =
            ((spawn.x as f64 - center_x).powi(2) + (spawn.z as f64 - center_z).powi(2)).sqrt();
        let rows = if (radius == 0.0 || distance <= radius) && limit > 0 {
            vec![serde_json::json!({
                "kind": kind.id(),
                "x": spawn.x,
                "z": spawn.z,
                "distance": (distance * 10.0).round() / 10.0,
                "status": "cubiomes spawn estimate (approximate)",
            })]
        } else {
            Vec::new()
        };
        if json {
            println!(
                "{}",
                serde_json::to_string_pretty(&serde_json::json!({
                    "version": version.id,
                    "seed": seed.signed(),
                    "kind": kind.id(),
                    "dimension": "overworld",
                    "results": rows,
                    "first_estimate": {"x": estimate.x, "z": estimate.z},
                    "note": "World spawn from Cubiomes biome/grass statistics is approximate, not block-confirmed, and is not a structure.",
                }))?
            );
        } else {
            println!(
                "Java {} | seed {} | World Spawn | Overworld",
                version.id,
                seed.signed()
            );
            for (index, row) in rows.iter().enumerate() {
                println!(
                    "  #{:<3} ({:>8}, {:>8})  {:>8.1} blocks  status: cubiomes spawn estimate (approximate)",
                    index + 1,
                    row["x"].as_i64().unwrap_or_default(),
                    row["z"].as_i64().unwrap_or_default(),
                    row["distance"].as_f64().unwrap_or_default()
                );
            }
            println!(
                "note: Cubiomes estimates spawn from biomes and grass/podzol statistics, not generated blocks"
            );
        }
        return Ok(());
    }
    if !is_structure_supported(version, kind) {
        let available: Vec<&str> = supported_structures(version)
            .into_iter()
            .map(|entry| entry.label())
            .collect();
        bail!(
            "{} is not available for Java {} in the Cubiomes finder; available: {}, World Spawn",
            kind.label(),
            version.id,
            available.join(", ")
        );
    }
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
                "dimension": "overworld",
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
                    "dimension": "overworld",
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
    let region_count = count_x
        .checked_mul(count_z)
        .ok_or_else(|| anyhow!("search area is too large"))?;
    if region_count > 2_500_000 {
        bail!("search area covers {region_count} regions; reduce --radius");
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
            let viable = if kind == StructureKind::Mineshaft {
                true
            } else if let Some(generator) = generator.as_mut() {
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
    let modern_approx = version.capability(Aspect::StructureViability)
        == mcseedr_core::CapabilityLevel::Approximate;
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

#[allow(clippy::too_many_arguments)]
fn cmd_search(
    version_id: &str,
    start_text: &str,
    count: u64,
    kind_text: &str,
    center_x: f64,
    center_z: f64,
    radius: f64,
    min_distance: f64,
    limit: usize,
    threads: Option<usize>,
    unordered: bool,
    json: bool,
) -> Result<()> {
    let version = cubiomes_version(version_id)?;
    let start = parse_java_seed(start_text)?;
    let kind = StructureKind::parse(kind_text)
        .ok_or_else(|| anyhow!("unknown structure kind {kind_text}"))?;
    let threads = match threads {
        Some(0) => bail!("--threads must be at least 1"),
        Some(value) => value,
        None => std::thread::available_parallelism()
            .map(|value| value.get())
            .unwrap_or(1),
    };
    let request = SeedSearchRequest {
        version,
        kind,
        first_seed: start.signed(),
        count,
        center: [center_x, center_z],
        radius,
        min_distance,
        limit_per_seed: limit,
        ordered: !unordered,
        threads,
    };
    let handle = start_seed_search(request).map_err(|message| anyhow!(message))?;
    let mut rows = Vec::new();
    let mut summary = None;
    let mut error = None;
    let mut progress_printed = false;
    loop {
        match handle.receiver().recv() {
            Ok(SeedSearchEvent::Progress { completed, total }) => {
                if !json {
                    eprint!("\rsearched {completed}/{total} seeds");
                    progress_printed = true;
                }
            }
            Ok(SeedSearchEvent::Match(row)) => rows.push(row),
            Ok(SeedSearchEvent::Failed(message)) => error = Some(message),
            Ok(SeedSearchEvent::Finished(done)) => {
                summary = Some(done);
                break;
            }
            Err(_) => break,
        }
    }
    if progress_printed {
        eprintln!();
    }
    handle.finish();
    if let Some(message) = error {
        bail!("search failed: {message}");
    }
    let summary = summary.ok_or_else(|| anyhow!("search worker stopped before finishing"))?;
    let per_second = if summary.elapsed_ms > 0.0 {
        summary.searched as f64 * 1000.0 / summary.elapsed_ms
    } else {
        0.0
    };
    if json {
        let results: Vec<serde_json::Value> = rows
            .iter()
            .map(|row| {
                serde_json::json!({
                    "seed": row.seed,
                    "kind": row.kind.id(),
                    "dimension": row.dimension.id(),
                    "x": row.x,
                    "z": row.z,
                    "distance": (row.distance * 10.0).round() / 10.0,
                    "status": row.status,
                })
            })
            .collect();
        println!(
            "{}",
            serde_json::to_string_pretty(&serde_json::json!({
                "version": version.id,
                "kind": kind.id(),
                "dimension": kind.default_dimension().id(),
                "center": {"x": center_x, "z": center_z},
                "radius": radius,
                "min_distance": min_distance,
                "seeds": {"first": start.signed(), "count": count},
                "threads": threads,
                "ordered": !unordered,
                "searched": summary.searched,
                "cancelled": summary.cancelled,
                "matches": summary.matches,
                "elapsed_ms": (summary.elapsed_ms * 10.0).round() / 10.0,
                "seeds_per_second": (per_second * 10.0).round() / 10.0,
                "results": results,
                "note": "Structure positions come from the Cubiomes structure finder and biome viability checks, not block confirmation.",
            }))?
        );
    } else {
        println!(
            "Java {} | seeds {} to {} ({} seeds) | {} | center ({center_x}, {center_z}), radius {radius}",
            version.id,
            start.signed(),
            start.signed().wrapping_add(count.saturating_sub(1) as i64),
            count,
            kind.label()
        );
        for row in &rows {
            println!(
                "  seed {:>12}  ({:>8}, {:>8})  {:>8.1} blocks  {}",
                row.seed, row.x, row.z, row.distance, row.status
            );
        }
        println!(
            "searched {} seeds in {:.0} ms ({:.0} seeds/s) | {} matches | {} threads{}",
            summary.searched,
            summary.elapsed_ms,
            per_second,
            summary.matches,
            threads,
            if summary.cancelled {
                " | cancelled"
            } else {
                ""
            }
        );
    }
    Ok(())
}

fn cmd_spawn(version_id: &str, seed_text: &str, data: &DataArgs, json: bool) -> Result<()> {
    let entry = java_version(version_id)?;
    let seed = parse_java_seed(seed_text)?;
    if entry.backend == "chunker-worldgen" {
        let world = load_data(data, version_id)?;
        let generator = world.generator(seed, Dimension::Overworld)?;
        let spawn = generator.world_spawn()?;
        if json {
            println!(
                "{}",
                serde_json::to_string_pretty(&serde_json::json!({
                    "version": entry.id,
                    "seed": seed.signed(),
                    "spawn": {"x": spawn.x, "y": spawn.y, "z": spawn.z},
                    "level": entry.capability(Aspect::Spawn).label(),
                    "note": format!("Uses the {} spawn search and generated surface rules from the official server jar.", entry.id),
                }))?
            );
        } else {
            println!("Java {} | seed {}", entry.id, seed.signed());
            println!(
                "world spawn: x {}, y {}, z {} (block {} {})",
                spawn.x,
                spawn.y,
                spawn.z,
                spawn.x >> 4,
                spawn.z >> 4
            );
            println!(
                "level: {} ({} spawn search and surface rules)",
                entry.capability(Aspect::Spawn).label(),
                entry.id
            );
        }
        return Ok(());
    }
    let version = cubiomes_version(version_id)?;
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
    edition_text: &str,
    seed_text: &str,
    center_chunk_x: i32,
    center_chunk_z: i32,
    radius: i32,
    limit: usize,
    json: bool,
) -> Result<()> {
    let edition = parse_edition_name(edition_text)?;
    let seed = parse_seed(edition, seed_text)?;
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
            let slime = match edition {
                Edition::Java => is_slime_chunk(seed, cx, cz),
                Edition::Bedrock => is_bedrock_slime_chunk(cx, cz),
            };
            if slime {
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
            .map(|(_, cx, cz)| serde_json::json!({"chunk_x": cx, "chunk_z": cz, "block_x": i64::from(*cx) * 16, "block_z": i64::from(*cz) * 16}))
            .collect();
        println!(
            "{}",
            serde_json::to_string_pretty(&serde_json::json!({
                "edition": edition.id(),
                "seed": seed.signed(),
                "seed_dependent": edition == Edition::Java,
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
            "{} {} | seed {} | chunks x {}..{} z {}..{} | {} slime chunks",
            edition_short(edition),
            if edition == Edition::Bedrock {
                "fixed seed-independent pattern"
            } else {
                "seed-based pattern"
            },
            seed.signed(),
            i64::from(center_chunk_x) - i64::from(radius),
            i64::from(center_chunk_x) + i64::from(radius),
            i64::from(center_chunk_z) - i64::from(radius),
            i64::from(center_chunk_z) + i64::from(radius),
            counts
        );
        for (_, cx, cz) in found.iter().take(limit) {
            println!(
                "  chunk ({cx}, {cz})  blocks ({}, {})",
                i64::from(*cx) * 16,
                i64::from(*cz) * 16
            );
        }
        if edition == Edition::Bedrock {
            println!("level: Compatible (fixed Bedrock pattern, independent of the world seed)");
        } else {
            println!("level: Compatible (exact Java slime chunk formula)");
        }
    }
    Ok(())
}

fn chunker_version(version_id: &str) -> Result<McVersion> {
    let version = java_version(version_id)?;
    if version.backend != "chunker-worldgen" {
        let supported = mcseedr_core::for_edition(mcseedr_core::Edition::Java)
            .filter(|entry| entry.backend == "chunker-worldgen")
            .map(|entry| entry.id)
            .collect::<Vec<_>>()
            .join(", ");
        bail!(
            "terrain generation is only enabled for Java {} in this build; Java {} uses backend {}",
            supported,
            version.id,
            version.backend
        );
    }
    McVersion::parse(version.id)
        .ok_or_else(|| anyhow!("unsupported chunker version {}", version.id))
}

fn load_data(data: &DataArgs, version_id: &str) -> Result<std::sync::Arc<Java263Data>> {
    load_data_textured(data, version_id, None)
}

fn snapshot_server_jar(id: &str, allow_download: bool) -> Result<PathBuf> {
    if server_jar_ready(id).is_none() {
        if !allow_download {
            bail!("the files of {id} are not on this computer, add --allow-download to get them");
        }
        download_version_jars(id, None, None, |step| eprintln!("{}", step.message))?;
    }
    server_jar_ready(id).ok_or_else(|| anyhow!("no usable server jar of {id}"))
}

fn load_data_textured(
    data: &DataArgs,
    version_id: &str,
    textures: Option<std::sync::Arc<BlockTextures>>,
) -> Result<std::sync::Arc<Java263Data>> {
    let cache = data.cache_dir.clone().unwrap_or_else(default_cache_dir);
    let version = chunker_version(version_id)?;
    let id = java_version(version_id)?.id;
    let jar = match data.server_jar.clone() {
        None if snapshot_release(id).is_some() => {
            Some(snapshot_server_jar(id, data.allow_download)?)
        }
        given => given.or_else(|| server_jar_ready(id)),
    };
    let download = data.allow_download;
    let world = Java263Data::open_version(&cache, version, jar.as_deref(), download, textures)?;
    let found = world.snapshot_id();
    let wanted = snapshot_release(id).map(|_| id);
    if found != wanted {
        let found = found.unwrap_or(version.id());
        bail!("the supplied server jar is of {found}, not of {id}");
    }
    Ok(world)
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
        "block_entities": chunk.block_entities.iter().map(|entry| serde_json::json!({"x": entry.x, "y": entry.y, "z": entry.z, "kind": entry.kind})).collect::<Vec<_>>(),
        "entities": chunk.mobs.iter().map(|mob| serde_json::json!({"x": mob.at[0], "y": mob.at[1], "z": mob.at[2], "yaw": mob.yaw, "kind": &*mob.look})).collect::<Vec<_>>(),
    })
}

#[allow(clippy::too_many_arguments)]
fn cmd_terrain(
    version_id: &str,
    seed_text: &str,
    dimension_text: &str,
    chunk_x: i64,
    chunk_z: i64,
    data: &DataArgs,
    json: bool,
    blocks_dump: bool,
) -> Result<()> {
    let seed = parse_java_seed(seed_text)?;
    let dimension = parse_dimension(dimension_text)?;
    let started = Instant::now();
    let world = load_data(data, version_id)?;
    let generator = world.generator(seed, dimension)?;
    let chunk = generator.generate(chunk_x, chunk_z)?;
    let elapsed = started.elapsed().as_secs_f64();
    if json {
        let mut chunk_value = chunk_json(&chunk);
        if blocks_dump {
            let mut entries: Vec<serde_json::Value> = Vec::new();
            for y in chunk.min_y..chunk.min_y + chunk.height {
                for local_z in 0..16 {
                    for local_x in 0..16 {
                        if let Some(entry) = chunk.block_at(local_x, y, local_z)
                            && !entry.air
                        {
                            entries.push(serde_json::json!([
                                chunk.position.block_x() + local_x as i64,
                                y,
                                chunk.position.block_z() + local_z as i64,
                                world.block_state_string(entry),
                            ]));
                        }
                    }
                }
            }
            chunk_value["blocks"] = serde_json::Value::Array(entries);
        }
        println!(
            "{}",
            serde_json::to_string_pretty(&serde_json::json!({
                "version": version_id,
                "backend": "chunker-worldgen",
                "seed": seed.signed(),
                "server_jar": world.jar_origin(),
                "accuracy": terrain_accuracy(version_id),
                "elapsed_seconds": elapsed,
                "chunk": chunk_value,
            }))?
        );
        return Ok(());
    }
    let summary = chunk_json(&chunk);
    println!(
        "Java {version_id} feature-decorated chunk ({chunk_x}, {chunk_z}) in {}",
        dimension.label()
    );
    println!(
        "seed: {} | backend: chunker-worldgen | {elapsed:.2}s",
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
    println!("accuracy: {}", terrain_accuracy(version_id));
    Ok(())
}

fn terrain_accuracy(version_id: &str) -> String {
    format!(
        "Terrain, structures, features, mobs and the world spawn follow the official files and rules of Java {version_id}. docs/ACCURACY.md lists the known differences."
    )
}

fn cmd_render(args: &RenderArgs, client_jar: Option<&Path>, jars_dir: Option<&Path>) -> Result<()> {
    let version = chunker_version(&args.version)?;
    for (name, value) in [
        ("yaw", args.yaw),
        ("pitch", args.pitch),
        ("distance", args.distance),
        ("fov", args.fov),
        ("fog-start", args.fog_start),
        ("fog-end", args.fog_end),
        ("daytime", args.daytime),
        ("time", args.time),
    ] {
        if !value.is_finite() {
            bail!("--{name} must be a finite number");
        }
    }
    let radius = args.chunk_radius;
    if !(0..=12).contains(&radius) {
        bail!("--chunk-radius must be between 0 and 12");
    }
    let center = (args.chunk_x, args.chunk_z);
    if center.0.unsigned_abs().max(center.1.unsigned_abs()) > 1_875_000 {
        bail!("--chunk-x and --chunk-z must stay inside the world border (1875000 chunks)");
    }
    let (width, height) = (args.width, args.height);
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
    let seed = parse_java_seed(&args.seed)?;
    let dimension = parse_dimension(&args.dimension)?;
    let started = Instant::now();
    let jars_dir = jars_dir.map_or_else(default_jars_dir, Path::to_path_buf);
    let client_jar = client_jar.map(Path::to_path_buf).or_else(|| {
        client_jar_candidates(&args.version, &jars_dir)
            .into_iter()
            .find(|path| stored_jar_ready(path, &args.version))
    });
    let textures = client_jar
        .as_deref()
        .and_then(BlockTextures::load_from_client_jar)
        .or_else(BlockTextures::load);
    let world = load_data_textured(&args.data, &args.version, textures.clone())?;
    let generator = world.generator(seed, dimension)?;
    let around = |reach: i64| -> Vec<(i64, i64)> {
        (-reach..=reach)
            .flat_map(|dz| (-reach..=reach).map(move |dx| (center.0 + dx, center.1 + dz)))
            .collect()
    };
    let chunks: HashMap<(i64, i64), ChunkData> = around(radius + 1)
        .into_par_iter()
        .map(|(x, z)| Ok(((x, z), generator.generate(x, z)?)))
        .collect::<Result<_>>()?;
    let generation_seconds = started.elapsed().as_secs_f64();

    let cut = args
        .cut_y
        .or_else(|| (dimension == Dimension::Nether).then_some(100));
    let middle = &chunks[&center];
    let visible_y = top_visible_y(middle, cut);
    let target = [
        center.0 as f64 * 16.0 + 8.5,
        visible_y as f64 + 4.0,
        center.1 as f64 * 16.0 + 8.5,
    ];
    let mut orbit = OrbitCamera::new(target, args.yaw, args.pitch, args.distance);
    orbit.fov_y_deg = args.fov.clamp(15.0, 110.0);
    let camera = orbit.camera();
    let options = GpuMeshOptions {
        max_y: cut,
        mapping: textures.as_ref().map(|entry| entry.atlas.mapping()),
        smooth_lighting: true,
    };
    let mut meshes: Vec<_> = around(radius)
        .into_par_iter()
        .map(|(x, z)| {
            let near: [Option<&dyn VoxelSource>; 9] = std::array::from_fn(|index| {
                let at = (x + index as i64 % 3 - 1, z + index as i64 / 3 - 1);
                chunks.get(&at).map(|chunk| chunk as &dyn VoxelSource)
            });
            mesh_gpu_chunk(&near, &options)
        })
        .collect();
    let mut mobs = 0;
    if let Some(textures) = &textures {
        let (motion, seconds) = if args.animate {
            (Motion::Idle, args.time.max(0.0) as f32)
        } else {
            (Motion::Still, 0.0)
        };
        let looks = meshes.iter().flat_map(|mesh| &mesh.mobs);
        let looks: BTreeSet<Arc<str>> = looks.map(|mob| mob.look.clone()).collect();
        let clips = looks.into_iter().filter_map(|look| {
            let clip = Arc::new(textures.mob_clip(&look, motion)?);
            Some((look, clip))
        });
        let clips: HashMap<_, _> = clips.collect();
        let size = [textures.atlas.width, textures.atlas.height].map(|side| side as f32);
        for mesh in &mut meshes {
            mobs += mesh.mobs.len();
            mesh.draw_mobs(seconds, size, &|look| clips.get(look).cloned());
        }
    }
    let triangles: usize = meshes.iter().map(|mesh| mesh.triangle_count()).sum();

    let eye = camera.eye.map(|value| value.floor() as i32);
    let eye_chunk = chunks.get(&(
        i64::from(eye[0].div_euclid(16)),
        i64::from(eye[2].div_euclid(16)),
    ));
    let (eye_x, eye_z) = (eye[0].rem_euclid(16), eye[2].rem_euclid(16));
    let underwater = eye_chunk
        .and_then(|chunk| chunk.block_at(eye_x, eye[1], eye_z))
        .is_some_and(|block| block.fluid == FluidKind::Water);
    let biome = eye_chunk
        .and_then(|chunk| chunk.biome_at(eye_x, eye[1], eye_z))
        .or_else(|| middle.biome_at(8, visible_y, 8))
        .map_or("minecraft:plains", |biome| biome.name.as_str());
    let server_jar = args.data.server_jar.clone();
    let server_jar = server_jar.or_else(|| server_jar_ready(&args.version));
    let environment =
        EnvironmentColors::open(version, server_jar.as_deref(), client_jar.as_deref());
    let sky = environment.sky_state(dimension, biome, (args.daytime / 24000.0) as f32, 0.0);
    let bytes = |color: [f32; 3]| color.map(|channel| (channel * 255.0).round() as u8);
    let fog = if underwater {
        let (start, end) = environment.water_fog_range(dimension, biome);
        Fog {
            color: bytes(environment.water_fog_color(dimension, biome)),
            start,
            end,
        }
    } else {
        Fog {
            color: bytes(sky.fog_color),
            start: args.fog_start as f32,
            end: args.fog_end as f32,
        }
    };
    let options = RenderOptions {
        background: if underwater {
            fog.color
        } else {
            bytes(sky.sky_color)
        },
        fog: Some(fog),
        time: args.time.max(0.0) as f32,
        animate: args.animate,
        light: Lightmap {
            ambient: sky.ambient_light,
            sky: sky.sky_light,
            block_tint: sky.block_light_tint,
            ..Lightmap::default()
        },
    };
    let drawing_started = Instant::now();
    let image = render_gpu_meshes(
        &meshes,
        &camera,
        width as usize,
        height as usize,
        &options,
        textures.as_ref().map(|entry| &entry.atlas),
    );
    let render_seconds = drawing_started.elapsed().as_secs_f64();
    write_png(&args.out, width, height, &image.rgb)?;
    let total_seconds = started.elapsed().as_secs_f64();
    if args.json {
        println!(
            "{}",
            serde_json::to_string_pretty(&serde_json::json!({
                "version": args.version,
                "seed": seed.signed(),
                "dimension": dimension.id(),
                "backend": "chunker-worldgen",
                "chunks": meshes.len(),
                "generated_chunks": chunks.len(),
                "chunk_radius": radius,
                "cut_y": cut,
                "triangles": triangles,
                "mobs": mobs,
                "render_triangles": {"opaque": image.opaque_triangles, "translucent": image.translucent_triangles},
                "image": {"width": width, "height": height, "path": args.out.display().to_string()},
                "camera": {"eye": camera.eye, "target": camera.target, "fov_y_deg": camera.fov_y_deg},
                "daytime": args.daytime,
                "time": args.time.max(0.0),
                "animate": args.animate,
                "underwater": underwater,
                "biome": biome,
                "textures": textures.as_ref().map(|entry| entry.source.clone()),
                "seconds": {"generation": generation_seconds, "render": render_seconds, "total": total_seconds},
            }))?
        );
        return Ok(());
    }
    println!(
        "Java {} terrain picture | seed {} | {}",
        args.version,
        seed.signed(),
        dimension.label()
    );
    println!(
        "made {} chunks, drew {} of them, in {generation_seconds:.2}s",
        chunks.len(),
        meshes.len()
    );
    if let Some(limit) = cut {
        println!("cut: blocks above y={limit} are hidden");
    }
    println!(
        "drew {} opaque + {} translucent of {triangles} triangles in {render_seconds:.2}s",
        image.opaque_triangles, image.translucent_triangles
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
        "wrote {width}x{height} PNG to {} ({total_seconds:.2}s total)",
        args.out.display()
    );
    if textures.is_none() {
        println!("note: no official client jar was found, so blocks have plain colors");
    }
    Ok(())
}

fn open_chunker_data(entry: &'static VersionEntry) -> Result<std::sync::Arc<Java263Data>> {
    let cache = default_cache_dir();
    let Some(jar) = server_jar_ready(entry.id) else {
        let checked = server_jar_candidates(entry.id)
            .iter()
            .map(|path| path.display().to_string())
            .collect::<Vec<_>>()
            .join(", ");
        bail!(
            "no usable official {} server jar; checked {checked}. Open World and press Download official jars in the UI, or load Java {} once",
            entry.id,
            entry.id
        );
    };
    Java263Data::open_version(&cache, chunker_version(entry.id)?, Some(&jar), false, None)
}

fn client_jar_candidates(version_id: &str, dir: &Path) -> Vec<PathBuf> {
    jar_version_ids(version_id)
        .into_iter()
        .map(|id| dir.join(&id).join(format!("client-{id}.jar")))
        .collect()
}

fn cmd_server_jar(version: &str, data: &DataArgs) -> Result<()> {
    let world = load_data(data, version)?;
    println!("Minecraft {version} server data: {}", world.jar_origin());
    Ok(())
}

fn parse_pos(text: &str) -> Result<(i64, i64)> {
    let parts: Vec<&str> = text
        .split(|ch: char| ch == ',' || ch.is_whitespace())
        .filter(|part| !part.is_empty())
        .collect();
    if parts.len() != 2 {
        bail!("position must be x,z in block coordinates (for example 0,0)");
    }
    let x = parts[0]
        .parse::<i64>()
        .with_context(|| format!("invalid position x {}", parts[0]))?;
    let z = parts[1]
        .parse::<i64>()
        .with_context(|| format!("invalid position z {}", parts[1]))?;
    Ok((x, z))
}

fn print_export_summary(summary: &ExportSummary) {
    println!(
        "Export summary: {} exported, {} skipped, {} failed in {:.1}s",
        summary.exported.len(),
        summary.skipped.len(),
        summary.failed.len(),
        summary.elapsed_ms as f64 / 1000.0
    );
    for file in &summary.exported {
        println!(
            "  exported {} [{}] -> {} ({}x{}, {} px/block, {} chunks, {:.1}s, {:.1} MB)",
            file.version,
            file.kind,
            file.path.display(),
            file.width,
            file.height,
            file.scale,
            file.chunks,
            file.elapsed_ms as f64 / 1000.0,
            file.bytes as f64 / 1_000_000.0
        );
    }
    if !summary.skipped.is_empty() {
        let ids: Vec<&str> = summary
            .skipped
            .iter()
            .map(|skip| skip.version.as_str())
            .collect();
        println!(
            "  skipped {} unsupported selections or versions without an exporter: {}",
            summary.skipped.len(),
            ids.join(", ")
        );
    }
    for failure in &summary.failed {
        println!("  failed {}: {}", failure.version, failure.error);
    }
}

fn default_saved_seeds_file() -> PathBuf {
    if let Some(value) = std::env::var_os("MCSEEDR_USER_DIR")
        && !value.is_empty()
    {
        return PathBuf::from(value).join("saved-seeds.json");
    }
    if cfg!(target_os = "windows")
        && let Some(local) = std::env::var_os("LOCALAPPDATA")
    {
        return PathBuf::from(local)
            .join("MCSEEDR")
            .join("saved-seeds.json");
    }
    if let Some(home) = std::env::var_os("HOME") {
        return PathBuf::from(home)
            .join(".config")
            .join("mcseedr")
            .join("saved-seeds.json");
    }
    std::env::temp_dir()
        .join("mcseedr")
        .join("saved-seeds.json")
}

fn saved_export_slug(value: &str) -> String {
    let mut slug = String::new();
    let mut dash = false;
    for character in value.trim().chars() {
        if character.is_ascii_alphanumeric() {
            slug.push(character.to_ascii_lowercase());
            dash = false;
        } else if !dash && !slug.is_empty() {
            slug.push('-');
            dash = true;
        }
    }
    while slug.ends_with('-') {
        slug.pop();
    }
    if slug.is_empty() {
        "seed".to_string()
    } else {
        slug
    }
}

fn cmd_saved_export(file: Option<&Path>, out: &Path, chunksize: u32, json: bool) -> Result<()> {
    let path = file
        .map(Path::to_path_buf)
        .unwrap_or_else(default_saved_seeds_file);
    let text = std::fs::read_to_string(&path)
        .with_context(|| format!("could not read saved seeds file {}", path.display()))?;
    let root: serde_json::Value =
        serde_json::from_str(&text).context("saved seeds file is not valid JSON")?;
    let seeds = root
        .get("seeds")
        .and_then(|value| value.as_array())
        .cloned()
        .unwrap_or_default();
    if seeds.is_empty() {
        bail!("no saved seeds in {}", path.display());
    }
    std::fs::create_dir_all(out)
        .with_context(|| format!("could not create output folder {}", out.display()))?;
    let mut rows = Vec::new();
    let mut exported = 0usize;
    let mut skipped = 0usize;
    let mut failed = 0usize;
    for (index, seed) in seeds.iter().enumerate() {
        let name = seed["name"].as_str().unwrap_or("").trim().to_string();
        let seed_text = seed["seed"].as_str().unwrap_or("").trim().to_string();
        let edition_text = seed["edition"].as_str().unwrap_or("java");
        let version = seed["version"]
            .as_str()
            .unwrap_or("26.3")
            .trim()
            .to_string();
        let dimension_text = seed["dimension"].as_str().unwrap_or("overworld");
        let position = seed["position"]
            .as_array()
            .filter(|values| values.len() >= 3)
            .and_then(|values| Some((values[0].as_f64()? as i64, values[2].as_f64()? as i64)))
            .unwrap_or((0, 0));
        let mut row = seed.clone();
        let edition = Edition::parse(edition_text).unwrap_or(Edition::Java);
        if edition != Edition::Java {
            skipped += 1;
            if let Some(object) = row.as_object_mut() {
                object.insert("png".to_string(), serde_json::Value::Null);
                object.insert(
                    "status".to_string(),
                    serde_json::json!("skipped: PNG export needs a Java version"),
                );
                object.insert("structures".to_string(), serde_json::json!(0));
                object.insert(
                    "structure_status".to_string(),
                    serde_json::json!("skipped: structure list needs a Java version"),
                );
                object.insert("structure_file".to_string(), serde_json::Value::Null);
            }
            rows.push(row);
            continue;
        }
        if seed_text.is_empty() {
            failed += 1;
            if let Some(object) = row.as_object_mut() {
                object.insert("png".to_string(), serde_json::Value::Null);
                object.insert(
                    "status".to_string(),
                    serde_json::json!("failed: empty seed"),
                );
                object.insert("structures".to_string(), serde_json::json!(0));
                object.insert(
                    "structure_status".to_string(),
                    serde_json::json!("skipped: empty seed"),
                );
                object.insert("structure_file".to_string(), serde_json::Value::Null);
            }
            rows.push(row);
            continue;
        }
        let display_name = if name.is_empty() { &seed_text } else { &name };
        let png_path = out.join(format!(
            "{:02}-{}.png",
            index + 1,
            saved_export_slug(display_name)
        ));
        let config = ExportConfig {
            seed_text: seed_text.clone(),
            version: version.clone(),
            dimension: Dimension::parse(dimension_text).unwrap_or(Dimension::Overworld),
            chunksize,
            pos: position,
            out: Some(png_path.clone()),
            scale: None,
            cache_dir: None,
            jars_dir: None,
            server_jar: None,
            client_jar: None,
            allow_download: false,
            threads: Some(2),
            time: 0.0,
            animate: false,
        };
        let status = match export(&config, |_| {}) {
            Ok(summary) if summary.failed.is_empty() && !summary.exported.is_empty() => {
                exported += 1;
                "exported".to_string()
            }
            Ok(summary) => {
                failed += 1;
                format!(
                    "failed: {} skipped, {} failed",
                    summary.skipped.len(),
                    summary.failed.len()
                )
            }
            Err(err) => {
                failed += 1;
                format!("failed: {err}")
            }
        };
        let center = seed["position"]
            .as_array()
            .filter(|values| values.len() >= 3)
            .map(|values| {
                [
                    values[0].as_f64().unwrap_or(0.0),
                    values[2].as_f64().unwrap_or(0.0),
                ]
            })
            .unwrap_or([0.0, 0.0]);
        let structures_path = out.join(format!(
            "{:02}-{}-structures.json",
            index + 1,
            saved_export_slug(display_name)
        ));
        let (structure_count, structure_status) =
            match mcseedr_export::structure_rows_for_saved_seed(
                &version,
                &seed_text,
                config.dimension,
                center,
                512.0,
                5,
            ) {
                Ok(rows) => {
                    let body = mcseedr_export::structure_rows_json(&rows);
                    match std::fs::write(&structures_path, body) {
                        Ok(()) => (rows.len(), "ok".to_string()),
                        Err(err) => (0, format!("failed: {err}")),
                    }
                }
                Err(err) => (0, format!("failed: {err}")),
            };
        if let Some(object) = row.as_object_mut() {
            object.insert(
                "png".to_string(),
                serde_json::json!(png_path.display().to_string()),
            );
            object.insert("status".to_string(), serde_json::json!(status));
            object.insert("structures".to_string(), serde_json::json!(structure_count));
            object.insert(
                "structure_status".to_string(),
                serde_json::json!(structure_status),
            );
            object.insert(
                "structure_file".to_string(),
                serde_json::json!(if structure_status == "ok" {
                    serde_json::json!(structures_path.display().to_string())
                } else {
                    serde_json::Value::Null
                }),
            );
        }
        rows.push(row);
    }
    let manifest_path = out.join("batch-manifest.json");
    let manifest = serde_json::to_string_pretty(&serde_json::json!({
        "version": 1,
        "entries": rows,
    }))?;
    std::fs::write(&manifest_path, manifest)?;
    if json {
        println!(
            "{}",
            serde_json::to_string_pretty(&serde_json::json!({
                "file": path.display().to_string(),
                "out": out.display().to_string(),
                "exported": exported,
                "skipped": skipped,
                "failed": failed,
                "manifest": manifest_path.display().to_string(),
            }))?
        );
    } else {
        println!(
            "Saved seeds export: {exported} exported, {skipped} skipped, {failed} failed · {}",
            manifest_path.display()
        );
    }
    Ok(())
}

fn cmd_export(cli: &Cli) -> Result<()> {
    let pos = parse_pos(cli.pos.as_deref().unwrap_or("0,0"))?;
    let dimension = parse_dimension(cli.dimension.as_deref().unwrap_or("overworld"))?;
    let config = ExportConfig {
        seed_text: cli.seed.clone().unwrap_or_else(|| "dasboot".to_string()),
        version: cli.ver.clone().unwrap_or_else(|| "26.3".to_string()),
        dimension,
        chunksize: cli.chunksize.unwrap_or(16),
        pos,
        out: cli.out.clone(),
        scale: cli.scale,
        cache_dir: cli.cache_dir.clone(),
        jars_dir: cli.jars_dir.clone(),
        server_jar: cli.server_jar.clone(),
        client_jar: cli.client_jar.clone(),
        allow_download: !cli.no_download,
        threads: cli.threads,
        time: cli.time.unwrap_or(0.0),
        animate: cli.animate,
    };
    println!(
        "MCSEEDR textured PNG export | seed {} | version {} | {}x{} chunks | pos {},{} (block coordinates) | {}",
        config.seed_text,
        config.version,
        config.chunksize,
        config.chunksize,
        config.pos.0,
        config.pos.1,
        config.dimension.label()
    );
    let mut last_stage = String::new();
    let mut last_done = 0u64;
    let mut last_time = Instant::now();
    let summary = export(&config, |progress| {
        let now = Instant::now();
        let always = matches!(
            progress.stage,
            "skip" | "start" | "done" | "error" | "encode"
        );
        let step = (progress.total / 10).max(1);
        let should_print = always
            || progress.stage != last_stage
            || progress.done == progress.total
            || progress.done.saturating_sub(last_done) >= step
            || now.duration_since(last_time).as_secs_f64() >= 2.0;
        if should_print {
            println!("{}", progress.message);
            last_stage = progress.stage.to_string();
            last_done = progress.done;
            last_time = now;
        }
    })?;
    print_export_summary(&summary);
    if !summary.failed.is_empty() {
        bail!("{} version(s) failed to export", summary.failed.len());
    }
    Ok(())
}

fn normalize_args() -> Vec<std::ffi::OsString> {
    let known = [
        "seed",
        "ver",
        "dimension",
        "chunksize",
        "pos",
        "out",
        "scale",
        "jars-dir",
        "cache-dir",
        "server-jar",
        "client-jar",
        "threads",
        "no-download",
        "time",
        "animate",
        "help",
        "version",
    ];
    std::env::args_os()
        .map(|arg| {
            if let Some(text) = arg.to_str()
                && text.starts_with('-')
                && !text.starts_with("--")
                && text.len() > 1
            {
                let body = &text[1..];
                let name = body.split('=').next().unwrap_or(body);
                if known.contains(&name) {
                    return std::ffi::OsString::from(format!("--{body}"));
                }
            }
            arg
        })
        .collect()
}

fn run(cli: Cli) -> Result<()> {
    let Some(command) = cli.command.clone() else {
        let has_export = cli.seed.is_some()
            || cli.ver.is_some()
            || cli.dimension.is_some()
            || cli.chunksize.is_some()
            || cli.pos.is_some()
            || cli.out.is_some()
            || cli.scale.is_some()
            || cli.jars_dir.is_some()
            || cli.cache_dir.is_some()
            || cli.server_jar.is_some()
            || cli.client_jar.is_some()
            || cli.threads.is_some()
            || cli.no_download
            || cli.time.is_some()
            || cli.animate;
        if has_export {
            return cmd_export(&cli);
        }
        Cli::command().print_help()?;
        println!();
        return Ok(());
    };
    match command {
        Command::Versions {
            edition,
            matrix,
            json,
        } => cmd_versions(edition.as_deref(), matrix, json),
        Command::Snapshots { id, data, json } => cmd_snapshots(id.as_deref(), &data, json),
        Command::Seed { edition, input } => cmd_seed(&edition, &input),
        Command::Biome {
            edition,
            version,
            seed,
            dimension,
            y,
            scale,
            large_biomes,
            data,
            json,
            x,
            z,
        } => cmd_biome(
            &edition,
            &version,
            &seed,
            &dimension,
            y,
            scale,
            large_biomes,
            &data,
            json,
            x,
            z,
        ),
        Command::Biomes {
            edition,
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
            relief,
            data,
            png,
            json,
        } => cmd_biomes(
            &edition,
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
            relief,
            &data,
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
            list,
            limit,
            verify,
            json,
        } => cmd_structures(
            &version,
            &seed,
            &kind,
            center_x,
            center_z,
            radius,
            attempts_only,
            list,
            limit,
            verify,
            json,
        ),
        Command::Search {
            version,
            start,
            count,
            kind,
            center_x,
            center_z,
            radius,
            min_distance,
            limit,
            threads,
            unordered,
            json,
        } => cmd_search(
            &version,
            &start,
            count,
            &kind,
            center_x,
            center_z,
            radius,
            min_distance,
            limit,
            threads,
            unordered,
            json,
        ),
        Command::Spawn {
            version,
            seed,
            data,
            json,
        } => cmd_spawn(&version, &seed, &data, json),
        Command::Slime {
            edition,
            seed,
            center_chunk_x,
            center_chunk_z,
            radius,
            limit,
            json,
        } => cmd_slime(
            &edition,
            &seed,
            center_chunk_x,
            center_chunk_z,
            radius,
            limit,
            json,
        ),
        Command::Terrain {
            version,
            seed,
            dimension,
            chunk_x,
            chunk_z,
            data,
            json,
            blocks,
        } => cmd_terrain(
            &version, &seed, &dimension, chunk_x, chunk_z, &data, json, blocks,
        ),
        Command::Render(args) => {
            cmd_render(&args, cli.client_jar.as_deref(), cli.jars_dir.as_deref())
        }
        Command::ServerJar { version, data } => cmd_server_jar(&version, &data),
        Command::Textures {
            version,
            jars_dir,
            client_jar,
            out,
            json,
        } => cmd_textures(
            &version,
            jars_dir.as_deref(),
            client_jar.as_deref(),
            out.as_deref(),
            json,
        ),
        Command::Entities(args) => cmd_entities(&args),
        Command::SavedExport {
            file,
            out,
            chunksize,
            json,
        } => cmd_saved_export(file.as_deref(), &out, chunksize, json),
        Command::Cache {
            action,
            category,
            cache_dir,
            max_bytes,
            json,
        } => cmd_cache(
            &action,
            category.as_deref(),
            cache_dir.as_deref(),
            max_bytes,
            json,
        ),
    }
}

fn cmd_cache(
    action: &str,
    category: Option<&str>,
    cache_dir: Option<&Path>,
    max_bytes: Option<u64>,
    json: bool,
) -> Result<()> {
    let base = cache_dir.map_or_else(default_cache_dir, Path::to_path_buf);
    let cache = ChunkDiskCache::new(&base, max_bytes.unwrap_or(DEFAULT_CHUNK_CACHE_BYTES));
    let mebibytes = |bytes: u64| bytes as f64 / 1_048_576.0;
    let (value, text) = match action.trim().to_ascii_lowercase().as_str() {
        "stats" | "status" => {
            let report = mcseedr_core::cache::report(&base);
            let categories: Vec<_> = report
                .iter()
                .map(|item| {
                    serde_json::json!({
                        "id": item.id,
                        "label": item.label,
                        "path": item.path.display().to_string(),
                        "files": item.size.files,
                        "bytes": item.size.bytes,
                        "clearable": item.clearable,
                        "note": item.note,
                    })
                })
                .collect();
            let lines: Vec<_> = report
                .iter()
                .map(|item| {
                    format!(
                        "{:<16}{:<26}{:>8.1} MiB {:>7} files  {}{}",
                        item.id,
                        item.label,
                        mebibytes(item.size.bytes),
                        item.size.files,
                        item.path.display(),
                        if item.clearable { "" } else { "  (protected)" }
                    )
                })
                .collect();
            (
                serde_json::json!({
                    "path": base.display().to_string(),
                    "limit_bytes": cache.max_bytes(),
                    "categories": categories,
                }),
                lines.join("\n"),
            )
        }
        "trim" | "prune" => {
            let stale = cache.prune_stale();
            let left = cache.trim();
            (
                serde_json::json!({
                    "path": cache.root().display().to_string(),
                    "files": left.files,
                    "bytes": left.bytes,
                    "limit_bytes": cache.max_bytes(),
                    "stale_files_removed": stale.files,
                    "stale_bytes_removed": stale.bytes,
                }),
                format!(
                    "World cache {}: {} files, {:.1} MiB (limit {:.1} MiB); removed {} outdated files, {:.1} MiB",
                    cache.root().display(),
                    left.files,
                    mebibytes(left.bytes),
                    mebibytes(cache.max_bytes()),
                    stale.files,
                    mebibytes(stale.bytes)
                ),
            )
        }
        "clear" | "reset" => {
            let chosen = category.unwrap_or("safe");
            let cleared =
                mcseedr_core::cache::clear(chosen, cache_dir).map_err(|err| anyhow!(err))?;
            (
                serde_json::json!({
                    "category": chosen,
                    "files_removed": cleared.files,
                    "bytes_removed": cleared.bytes,
                }),
                format!(
                    "Cleared {chosen}: {} files, {:.1} MiB; saved seeds and exports kept",
                    cleared.files,
                    mebibytes(cleared.bytes)
                ),
            )
        }
        other => bail!("unknown cache action {other}; use stats, trim or clear"),
    };
    if json {
        println!("{}", serde_json::to_string_pretty(&value)?);
    } else {
        println!("{text}");
    }
    Ok(())
}

fn resolve_client_jar(
    entry: &VersionEntry,
    jars_dir: Option<&Path>,
    client_jar: Option<&Path>,
) -> Result<PathBuf> {
    let jar = match client_jar {
        Some(path) => path.to_path_buf(),
        None => {
            let dir = jars_dir
                .map(Path::to_path_buf)
                .unwrap_or_else(default_jars_dir);
            let candidates = client_jar_candidates(entry.id, &dir);
            if let Some(ready) = candidates
                .iter()
                .find(|path| stored_jar_ready(path, entry.id))
            {
                ready.clone()
            } else {
                let checked = candidates
                    .iter()
                    .map(|path| path.display().to_string())
                    .collect::<Vec<_>>()
                    .join(", ");
                let broken = candidates.iter().any(|path| path.exists());
                if broken {
                    bail!(
                        "the official {} client jar is broken, incomplete or from another version; checked {checked}. Delete it and download jars again in the UI",
                        entry.id
                    );
                }
                bail!(
                    "no official {} client jar; checked {checked}. Open World and press Download official jars in the UI",
                    entry.id
                );
            }
        }
    };
    if !jar_file_ready(&jar) {
        bail!(
            "the supplied {} client jar at {} is missing or not a valid jar",
            entry.id,
            jar.display()
        );
    }
    Ok(jar)
}

fn cmd_textures(
    version_id: &str,
    jars_dir: Option<&Path>,
    client_jar: Option<&Path>,
    out: Option<&Path>,
    json: bool,
) -> Result<()> {
    let entry = java_version(version_id)?;
    let jar = resolve_client_jar(entry, jars_dir, client_jar)?;
    let textures = BlockTextures::load_from_client_jar(&jar)
        .ok_or_else(|| anyhow!("no block textures or models found in {}", jar.display()))?;
    if let Some(out) = out {
        let width = textures.atlas.width as usize;
        let height = textures.atlas.height as usize;
        let expected = width
            .checked_mul(height)
            .and_then(|value| value.checked_mul(4))
            .ok_or_else(|| anyhow!("atlas dimensions overflow"))?;
        let pixels = textures
            .atlas
            .mip_levels
            .first()
            .ok_or_else(|| anyhow!("atlas has no base mip level"))?;
        if pixels.len() < expected {
            bail!(
                "atlas base mip level has {} bytes, expected at least {expected}",
                pixels.len()
            );
        }
        let mut rgb = vec![0u8; width * height * 3];
        for (index, pixel) in pixels[..expected].as_chunks::<4>().0.iter().enumerate() {
            rgb[index * 3..index * 3 + 3].copy_from_slice(&pixel[..3]);
        }
        write_png(out, textures.atlas.width, textures.atlas.height, &rgb)?;
    }
    let info = serde_json::json!({
        "version": entry.id,
        "jar": jar.display().to_string(),
        "source": textures.source,
        "tile_count": textures.atlas.tile_count,
        "texture_count": textures.texture_count,
        "block_count": textures.block_count(),
        "atlas": out.map(|path| path.display().to_string()),
    });
    if json {
        println!("{}", serde_json::to_string_pretty(&info)?);
    } else {
        println!(
            "Java {} textures: {} tiles, {} blocks",
            entry.id,
            textures.atlas.tile_count,
            textures.block_count()
        );
        println!("source: {}", textures.source);
        if let Some(out) = out {
            println!(
                "wrote {}x{} atlas PNG to {}",
                textures.atlas.width,
                textures.atlas.height,
                out.display()
            );
        }
    }
    Ok(())
}

fn mob_looks(textures: &BlockTextures, variants: bool) -> Vec<String> {
    let mut looks = Vec::new();
    for kind in textures.mob_kinds() {
        looks.push(kind.clone());
        let traits = variants.then(|| textures.mob_traits(&kind));
        let traits = traits.into_iter().flatten();
        for (name, choices) in traits.filter(|(name, _)| *name != "walking") {
            let choices = choices.iter().filter(|choice| *choice != "false");
            looks.extend(choices.map(|choice| format!("{kind}[{name}={choice}]")));
        }
    }
    looks
}

fn write_label(sheet: &mut [u8], line: [usize; 4], font: &Picture, text: &str) {
    let [width, start, top, room] = line;
    let side = font.width / 16;
    let mut left = start;
    for letter in text.bytes().map(usize::from) {
        let (x, y) = (letter % 16 * side, letter / 16 * side);
        let solid = |column: usize, row: usize| {
            font.rgba[((y + row) * font.width + x + column) * 4 + 3] > 127
        };
        let filled = (0..side).rfind(|column| (0..side).any(|row| solid(*column, row)));
        for (row, column) in (0..side).flat_map(|row| (0..side).map(move |x| (row, x))) {
            let pixel = ((top + row) * width + left + column) * 3;
            if solid(column, row) && left + column < start + room {
                sheet[pixel..pixel + 3].copy_from_slice(&LABEL_COLOR);
            }
        }
        left += filled.map_or(side / 2, |last| last + 2);
    }
}

fn cmd_entities(args: &EntityArgs) -> Result<()> {
    let cell = args.cell;
    if !(32..=512).contains(&cell) {
        bail!("--cell must be between 32 and 512 pixels");
    }
    let entry = java_version(&args.version)?;
    let jar = resolve_client_jar(entry, args.jars_dir.as_deref(), args.client_jar.as_deref())?;
    let textures = BlockTextures::load_from_client_jar(&jar)
        .ok_or_else(|| anyhow!("no block textures or models found in {}", jar.display()))?;
    let looks = if args.look.is_empty() {
        mob_looks(&textures, args.variants)
    } else {
        args.look.clone()
    };
    let (mut drawn, mut empty) = (Vec::new(), Vec::new());
    for look in &looks {
        let clip = textures.mob_clip(look, Motion::Still);
        match clip.filter(|clip| !clip.layers.is_empty()) {
            Some(clip) => drawn.push((look, clip)),
            None => empty.push(look),
        }
    }
    if drawn.is_empty() {
        bail!("no mob models could be read from {}", jar.display());
    }
    let columns = ((drawn.len() as f64).sqrt().ceil() as usize).max(4);
    let (tall, rows) = (cell + LABEL_HEIGHT, drawn.len().div_ceil(columns));
    let (width, height) = (columns * cell, rows * tall);
    if let Some(out) = &args.out {
        let faces: Vec<_> = drawn
            .par_iter()
            .map(|(_, clip)| render_mob(&textures.atlas, clip, cell))
            .collect();
        let mut sheet = SHEET_COLOR.repeat(width * height);
        let font = jar_pictures(&jar, &[&["font/ascii"]]).pop().flatten();
        for (index, ((look, _), face)) in drawn.iter().zip(&faces).enumerate() {
            let (left, top) = (index % columns * cell, index / columns * tall);
            let pixels = face.iter().flat_map(|face| face.as_chunks::<4>().0);
            for (at, [r, g, b, a]) in pixels.enumerate() {
                let pixel = ((top + at / cell) * width + left + at % cell) * 3;
                for (under, over) in sheet[pixel..pixel + 3].iter_mut().zip([r, g, b]) {
                    let part = u32::from(*over) * u32::from(*a);
                    *under = ((part + u32::from(*under) * (255 - u32::from(*a))) / 255) as u8;
                }
            }
            let (kind, detail) = look.split_once('[').unwrap_or((look, ""));
            let lines = [kind, detail.trim_end_matches(']')];
            for (line, text) in lines.into_iter().enumerate() {
                if let Some(font) = &font {
                    let line = [width, left + 3, top + cell + line * 9 + 1, cell - 6];
                    write_label(&mut sheet, line, font, text);
                }
            }
        }
        write_png(out, width as u32, height as u32, &sheet)?;
    }
    if args.json {
        let entries = drawn.iter().enumerate().map(|(index, (look, clip))| {
            let faces: usize = clip.layers.iter().map(|layer| layer.mesh.faces.len()).sum();
            serde_json::json!({
                "look": look,
                "row": index / columns,
                "column": index % columns,
                "layers": clip.layers.len(),
                "faces": faces,
                "low": clip.low,
                "high": clip.high,
            })
        });
        let info = serde_json::json!({
            "version": entry.id,
            "jar": jar.display().to_string(),
            "looks": looks.len(),
            "empty": empty,
            "image": {"width": width, "height": height, "cell": cell, "columns": columns},
            "entries": entries.collect::<Vec<_>>(),
        });
        println!("{}", serde_json::to_string_pretty(&info)?);
        return Ok(());
    }
    println!(
        "Java {} mobs: {} looks drawn from {}",
        entry.id,
        drawn.len(),
        jar.display()
    );
    for look in empty {
        println!("  {look}: the game draws no model for this");
    }
    if let Some(out) = &args.out {
        println!("wrote {width}x{height} contact sheet to {}", out.display());
    }
    Ok(())
}

fn main() {
    let worker = std::thread::Builder::new()
        .stack_size(16 * 1024 * 1024)
        .spawn(|| {
            let cli = Cli::parse_from(normalize_args());
            if let Err(error) = run(cli) {
                eprintln!("error: {error:#}");
                std::process::exit(1);
            }
        });
    match worker {
        Ok(handle) => {
            if handle.join().is_err() {
                std::process::exit(1);
            }
        }
        Err(error) => {
            eprintln!("error: {error:#}");
            std::process::exit(1);
        }
    }
}
