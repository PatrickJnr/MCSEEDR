use super::*;
use std::fs;
use std::io::Write;

pub(super) const CRASH_LOG_LIMIT: u64 = 256 * 1024;

fn logical_threads() -> usize {
    thread::available_parallelism().map_or(4, |value| value.get())
}

pub(super) fn ui_stream_threads() -> usize {
    logical_threads().saturating_sub(2).max(1)
}

pub(super) fn ui_seed_search_threads() -> usize {
    (logical_threads() / 2).max(1)
}

pub(super) fn is_terrain(entry: &VersionEntry) -> bool {
    entry.backend == "chunker-worldgen"
}

pub(super) fn server_jar_candidates(version_id: &str) -> Vec<PathBuf> {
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

pub(super) fn server_jar_ready(version_id: &str) -> Option<PathBuf> {
    server_jar_candidates(version_id)
        .into_iter()
        .find(|path| stored_jar_ready(path, version_id))
}

pub(super) fn client_jar_candidates(version_id: &str) -> Vec<PathBuf> {
    jar_version_ids(version_id)
        .into_iter()
        .map(|id| {
            default_jars_dir()
                .join(&id)
                .join(format!("client-{id}.jar"))
        })
        .collect()
}

pub(super) fn client_jar_ready(version_id: &str) -> Option<PathBuf> {
    client_jar_candidates(version_id)
        .into_iter()
        .find(|path| stored_jar_ready(path, version_id))
}

pub(super) fn strip_ns(name: &str) -> &str {
    name.strip_prefix("minecraft:").unwrap_or(name)
}

fn tell_trouble(trouble: &str, details: &str) {
    if std::env::var_os("MCSEEDR_TOUR").is_some() {
        return;
    }
    let log = crash_log_path();
    let text = format!("{trouble}\n\n{details}\n\nLog: {}", log.display());
    let dialog = rfd::MessageDialog::new()
        .set_level(rfd::MessageLevel::Error)
        .set_title("MCSEEDR")
        .set_description(text);
    let _ = thread::spawn(move || dialog.show()).join();
}

fn crash_log_path() -> PathBuf {
    saved_seeds::default_user_dir().join("crash.log")
}

pub(super) fn log_crash(path: &Path, thread: &str, details: &str) -> std::io::Result<()> {
    if let Some(folder) = path.parent() {
        fs::create_dir_all(folder)?;
    }
    if fs::metadata(path).is_ok_and(|file| file.len() > CRASH_LOG_LIMIT) {
        fs::remove_file(path)?;
    }
    let mut file = fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(path)?;
    let seconds = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |since| since.as_secs());
    let version = env!("CARGO_PKG_VERSION");
    writeln!(file, "[{seconds}] MCSEEDR {version}, {thread}: {details}\n")
}

pub(super) fn watch_for_crashes() {
    let print = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |panic| {
        print(panic);
        let thread = thread::current();
        let name = thread.name().unwrap_or("worker");
        let details = panic.to_string();
        let _ = log_crash(&crash_log_path(), name, &details);
        match name {
            "main" => tell_trouble("MCSEEDR has to close.", &details),
            SETUP_THREAD => tell_trouble("The 3D view could not start.", &details),
            _ => {}
        }
    }));
}

pub(super) fn report_failed_start(error: &eframe::Error) {
    let details = error.to_string();
    let _ = log_crash(&crash_log_path(), "start", &details);
    tell_trouble("MCSEEDR could not start.", &details);
}

pub(super) fn open_folder(path: &Path) {
    let folder = if path.is_dir() {
        path.to_path_buf()
    } else {
        path.parent()
            .map(Path::to_path_buf)
            .unwrap_or_else(|| path.to_path_buf())
    };
    #[cfg(target_os = "windows")]
    {
        let _ = std::process::Command::new("explorer").arg(&folder).spawn();
    }
    #[cfg(target_os = "macos")]
    {
        let _ = std::process::Command::new("open").arg(&folder).spawn();
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        let _ = std::process::Command::new("xdg-open").arg(&folder).spawn();
    }
}

pub(super) fn pretty(name: &str) -> String {
    let short = strip_ns(name);
    let mut out = String::new();
    for (index, word) in short.split('_').enumerate() {
        if index > 0 {
            out.push(' ');
        }
        let mut chars = word.chars();
        if let Some(first) = chars.next() {
            out.extend(first.to_uppercase());
            out.push_str(chars.as_str());
        }
    }
    out
}

pub(super) fn all_versions_text() -> String {
    let java: Vec<&str> = for_edition(Edition::Java).map(|entry| entry.id).collect();
    let bedrock: Vec<&str> = for_edition(Edition::Bedrock)
        .map(|entry| entry.id)
        .collect();
    format!(
        "{} entries: Java {} ({}); Bedrock {} ({}).",
        java.len() + bedrock.len(),
        java.len(),
        java.join(", "),
        bedrock.len(),
        bedrock.join(", ")
    )
}

pub(super) fn edition_short(edition: Edition) -> &'static str {
    match edition {
        Edition::Java => "Java",
        Edition::Bedrock => "Bedrock",
    }
}

pub(super) fn blend_slime_color(color: [u8; 3]) -> [u8; 3] {
    let overlay = [64u8, 230, 140];
    [
        ((color[0] as u16 * 72 + overlay[0] as u16 * 28) / 100) as u8,
        ((color[1] as u16 * 72 + overlay[1] as u16 * 28) / 100) as u8,
        ((color[2] as u16 * 72 + overlay[2] as u16 * 28) / 100) as u8,
    ]
}

pub(super) fn compare_summary(result: &Result<Vec<StructureRow>, String>) -> String {
    let rows = match result {
        Ok(rows) => rows,
        Err(message) => return message.clone(),
    };
    let nearest = rows.iter().map(|row| row.distance).min_by(f64::total_cmp);
    match nearest {
        Some(nearest) => format!("{} found, nearest {nearest:.0} blocks", rows.len()),
        None => "None found".to_string(),
    }
}

pub(super) fn search_structures(
    version: &'static VersionEntry,
    seed: Seed,
    kind: StructureKind,
    center: [f64; 2],
    radius: f64,
    min_distance: f64,
    limit: usize,
) -> Result<(Dimension, Vec<StructureRow>), String> {
    let [center_x, center_z] = center;
    if !version.capability(Aspect::Structures).is_supported() {
        return Err(format!(
            "Structures are {} for Java {} in this build.",
            version.capability(Aspect::Structures).label(),
            version.id
        ));
    }
    if let Some(note) = kind.non_structure_note() {
        return Err(note.to_string());
    }
    if version.backend != "chunker-worldgen"
        && !kind.is_world_spawn()
        && !is_structure_supported(version, kind)
    {
        return Err(format!(
            "{} is not available for Java {} in the Cubiomes finder.",
            kind.label(),
            version.id
        ));
    }
    if version.backend == "chunker-worldgen" {
        let cache = default_cache_dir();
        let Some(jar) = server_jar_ready(version.id) else {
            return Err(format!(
                "The files of Java {} are not on this computer yet. Press Load to get them.",
                version.id
            ));
        };
        let dimension = kind.default_dimension();
        let mc_version = McVersion::parse(version.id)
            .ok_or_else(|| format!("unsupported chunker version {}", version.id))?;
        let data = Java263Data::open_version(&cache, mc_version, Some(&jar), false, None)
            .map_err(|err| format!("{err:#}"))?;
        if !kind.is_world_spawn() {
            let inventory = data
                .structure_inventory()
                .map_err(|err| format!("{err:#}"))?;
            if !inventory.iter().any(|detail| detail.kind == kind) {
                return Err(format!(
                    "{} is not present in the loaded official {} server jar structure data.",
                    kind.label(),
                    version.id
                ));
            }
        }
        let jar_fp = jar_fingerprint(&jar);
        let cache = ChunkDiskCache::new(&cache, DEFAULT_CHUNK_CACHE_BYTES);
        let key = structure_cache_key(&StructureCacheRequest {
            version_id: version.id,
            seed,
            dimension,
            kind: kind.id(),
            center: [center_x, center_z],
            radius,
            min_distance,
            limit,
            revision: CHUNK_CACHE_REVISION,
            jar_fingerprint: jar_fp,
        });
        let sites = if let Some(sites) = cache.load_structures(&key) {
            sites
        } else {
            let generator = data
                .generator(seed, dimension)
                .map_err(|err| format!("{err:#}"))?;
            let sites = generator
                .find_structures(kind, center_x, center_z, radius, min_distance, limit)
                .map_err(|err| format!("{err:#}"))?;
            cache.store_structures(&key, &sites);
            sites
        };
        let status = if kind.is_world_spawn() {
            "jar world spawn"
        } else {
            "jar structure start"
        };
        let rows = sites
            .into_iter()
            .map(|site| StructureRow {
                dimension,
                kind,
                x: site.x,
                y: Some(site.y),
                z: site.z,
                distance: site.distance,
                status,
            })
            .collect::<Vec<_>>();
        return Ok((dimension, rows));
    }
    if kind.is_world_spawn() {
        let mut generator =
            CubiomesGenerator::new(version, Dimension::Overworld, seed, GenFlags::NONE)
                .map_err(|err| err.to_string())?;
        let spawn = generator.spawn().map_err(|err| err.to_string())?;
        let distance =
            ((spawn.x as f64 - center_x).powi(2) + (spawn.z as f64 - center_z).powi(2)).sqrt();
        let rows = if (radius == 0.0 || distance <= radius) && distance >= min_distance && limit > 0
        {
            vec![StructureRow {
                dimension: Dimension::Overworld,
                kind,
                x: spawn.x,
                y: None,
                z: spawn.z,
                distance,
                status: "cubiomes spawn estimate (approximate)",
            }]
        } else {
            Vec::new()
        };
        return Ok((Dimension::Overworld, rows));
    }
    if kind == StructureKind::Stronghold {
        let mut generator =
            CubiomesGenerator::new(version, Dimension::Overworld, seed, GenFlags::NONE)
                .map_err(|err| err.to_string())?;
        let mut search = generator
            .start_strongholds()
            .map_err(|err| err.to_string())?;
        let mut rows = Vec::new();
        while rows.len() < limit {
            let Some(position) = search.next(&generator).map_err(|err| err.to_string())? else {
                break;
            };
            let distance = ((position.x as f64 - center_x).powi(2)
                + (position.z as f64 - center_z).powi(2))
            .sqrt();
            if (radius > 0.0 && distance > radius) || distance < min_distance {
                continue;
            }
            rows.push(StructureRow {
                dimension: Dimension::Overworld,
                kind,
                x: position.x,
                y: None,
                z: position.z,
                distance,
                status: "ring-viable",
            });
        }
        rows.sort_by(|a, b| {
            a.distance
                .partial_cmp(&b.distance)
                .unwrap_or(std::cmp::Ordering::Equal)
        });
        return Ok((Dimension::Overworld, rows));
    }
    let Some(config) = structure_config(version, kind).map_err(|err| err.to_string())? else {
        return Err(format!(
            "{} is not in the Cubiomes region-grid finder.",
            kind.label()
        ));
    };
    let region_size = i64::from(config.region_size.max(1));
    let center_chunk_x = (center_x / 16.0).floor() as i64;
    let center_chunk_z = (center_z / 16.0).floor() as i64;
    let radius_chunks = (radius / 16.0).ceil().max(0.0) as i64;
    let min_rx = (center_chunk_x - radius_chunks).div_euclid(region_size);
    let max_rx = (center_chunk_x + radius_chunks).div_euclid(region_size);
    let min_rz = (center_chunk_z - radius_chunks).div_euclid(region_size);
    let max_rz = (center_chunk_z + radius_chunks).div_euclid(region_size);
    let count = (max_rx - min_rx + 1) * (max_rz - min_rz + 1);
    if count > 2_500_000 {
        return Err(format!(
            "Search area covers {count} regions. Reduce the radius."
        ));
    }
    let mut generator = CubiomesGenerator::new(version, config.dimension, seed, GenFlags::NONE)
        .map_err(|err| err.to_string())?;
    let mut rows = Vec::new();
    for rz in min_rz..=max_rz {
        for rx in min_rx..=max_rx {
            let rx32 = i32::try_from(rx)
                .map_err(|_| "region x is outside the supported range".to_string())?;
            let rz32 = i32::try_from(rz)
                .map_err(|_| "region z is outside the supported range".to_string())?;
            let Some(position) =
                structure_pos(version, kind, seed, rx32, rz32).map_err(|err| err.to_string())?
            else {
                continue;
            };
            let distance = ((position.x as f64 - center_x).powi(2)
                + (position.z as f64 - center_z).powi(2))
            .sqrt();
            if (radius > 0.0 && distance > radius) || distance < min_distance {
                continue;
            }
            let x = i32::try_from(position.x)
                .map_err(|_| "structure x is outside the supported range".to_string())?;
            let z = i32::try_from(position.z)
                .map_err(|_| "structure z is outside the supported range".to_string())?;
            let viable = if kind == StructureKind::Mineshaft {
                true
            } else {
                generator
                    .structure_viable(kind, x, z)
                    .map_err(|err| err.to_string())?
            };
            if viable {
                rows.push(StructureRow {
                    dimension: config.dimension,
                    kind,
                    x: position.x,
                    y: None,
                    z: position.z,
                    distance,
                    status: "biome-viable",
                });
            }
        }
    }
    rows.sort_by(|a, b| {
        a.distance
            .partial_cmp(&b.distance)
            .unwrap_or(std::cmp::Ordering::Equal)
    });
    rows.truncate(limit);
    Ok((config.dimension, rows))
}

pub(super) fn csv_escape(value: &str) -> String {
    if value.contains([',', '"', '\n', '\r']) {
        format!("\"{}\"", value.replace('"', "\"\""))
    } else {
        value.to_string()
    }
}

pub(super) fn structure_rows_csv(rows: &[StructureRow]) -> String {
    let mut out = String::from("kind,x,z,distance,status,dimension\n");
    for row in rows {
        out.push_str(&format!(
            "{},{},{},{:.1},{},{}\n",
            csv_escape(row.kind.label()),
            row.x,
            row.z,
            row.distance,
            csv_escape(row.status),
            csv_escape(row.dimension.label())
        ));
    }
    out
}

pub(super) fn structure_rows_json(rows: &[StructureRow]) -> String {
    let entries: Vec<serde_json::Value> = rows
        .iter()
        .map(|row| {
            serde_json::json!({
                "kind": row.kind.label(),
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

pub(super) fn export_structure_rows(
    rows: &[StructureRow],
    seed: &str,
    version: &str,
    dimension: Dimension,
    format: &str,
) -> Result<PathBuf, String> {
    let dir = default_export_dir().join("structures");
    std::fs::create_dir_all(&dir).map_err(|err| format!("creating {}: {err}", dir.display()))?;
    let extension = if format.eq_ignore_ascii_case("json") {
        "json"
    } else {
        "csv"
    };
    let file_name = format!(
        "structures-{}-{}-{}.{extension}",
        sanitize_file_part(seed),
        sanitize_file_part(version),
        sanitize_file_part(dimension.label())
    );
    let path = dir.join(file_name);
    let body = if extension == "json" {
        structure_rows_json(rows)
    } else {
        structure_rows_csv(rows)
    };
    std::fs::write(&path, body).map_err(|err| format!("writing {}: {err}", path.display()))?;
    Ok(path)
}

pub(super) fn sanitize_file_part(value: &str) -> String {
    let cleaned: String = value
        .chars()
        .map(|ch| {
            if ch.is_ascii_alphanumeric() || ch == '-' || ch == '_' {
                ch
            } else {
                '_'
            }
        })
        .take(32)
        .collect();
    if cleaned.is_empty() {
        "view".to_string()
    } else {
        cleaned
    }
}

pub(super) fn median_ms(mut samples: Vec<f32>) -> f32 {
    if samples.is_empty() {
        return 0.0;
    }
    samples.sort_by(|a, b| a.total_cmp(b));
    let middle = samples.len() / 2;
    if samples.len() % 2 == 1 {
        samples[middle]
    } else {
        (samples[middle - 1] + samples[middle]) * 0.5
    }
}

pub(super) fn picture_path(dir: &Path, seed: &str, version: &str) -> PathBuf {
    let stamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_millis())
        .unwrap_or(0);
    let file_name = format!(
        "mcseedr-view-{}-{}-{stamp}.png",
        sanitize_file_part(seed),
        sanitize_file_part(version)
    );
    dir.join(file_name)
}

pub(super) fn write_color_image_png(image: &egui::ColorImage, path: &Path) -> Result<(), String> {
    let rgba: Vec<u8> = image
        .pixels()
        .iter()
        .flat_map(|pixel| pixel.to_array())
        .collect();
    write_picture(image.resolution().map(|side| side as u32), &rgba, path)
}

pub(super) fn write_picture(size: [u32; 2], rgba: &[u8], path: &Path) -> Result<(), String> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).map_err(|err| format!("creating {}: {err}", dir.display()))?;
    }
    let file =
        std::fs::File::create(path).map_err(|err| format!("creating {}: {err}", path.display()))?;
    let mut encoder = png::Encoder::new(std::io::BufWriter::new(file), size[0], size[1]);
    encoder.set_color(png::ColorType::Rgb);
    encoder.set_depth(png::BitDepth::Eight);
    let mut writer = encoder
        .write_header()
        .map_err(|err| format!("writing PNG header: {err}"))?;
    let rgb: Vec<u8> = rgba
        .as_chunks::<4>()
        .0
        .iter()
        .flat_map(|pixel| [pixel[0], pixel[1], pixel[2]])
        .collect();
    writer
        .write_image_data(&rgb)
        .map_err(|err| format!("writing PNG data: {err}"))
}

pub(super) fn decode_picture(bytes: &[u8]) -> Option<egui::ColorImage> {
    let mut reader = png::Decoder::new(std::io::Cursor::new(bytes))
        .read_info()
        .ok()?;
    let mut buffer = vec![0u8; reader.output_buffer_size()?];
    let info = reader.next_frame(&mut buffer).ok()?;
    let size = [info.width as usize, info.height as usize];
    let data = &buffer[..info.buffer_size()];
    match info.color_type {
        png::ColorType::Rgba => Some(egui::ColorImage::from_rgba_unmultiplied(size, data)),
        png::ColorType::Rgb => Some(egui::ColorImage::from_rgb(size, data)),
        _ => None,
    }
}

pub(super) fn load_icon() -> Option<Arc<egui::IconData>> {
    let bytes = include_bytes!("../../../assets/branding/icon/mcseedr-icon-small-256.png");
    let image = decode_picture(bytes)?;
    let [width, height] = image.resolution().map(|side| side as u32);
    let pixels = image.pixels().iter();
    Some(Arc::new(egui::IconData {
        rgba: pixels
            .flat_map(|pixel| pixel.to_srgba_unmultiplied())
            .collect(),
        width,
        height,
    }))
}
