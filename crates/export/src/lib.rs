mod structures;
pub use structures::{BatchStructureRow, structure_rows_for_saved_seed, structure_rows_json};

use anyhow::{Context, Result, anyhow, bail};
use chunker_data::McVersion;
use mcseedr_core::cache::{default_jars_dir as core_jars_dir, exports_dir as core_export_dir};
use mcseedr_core::{
    ActorClip, Aspect, AtlasImage, AtlasMapping, CapabilityLevel, Dimension, Edition, Mob, Seed,
    VersionEntry, VoxelBlock, default_cache_dir, find, for_edition, manifest_id,
};
use mcseedr_cubiomes::{CubiomesGenerator, GenFlags, GridPos, biome_color, shaded_relief_color};
use mcseedr_java::{BlockTextures, Java263Data, Motion, SurfaceColumn, SurfaceTile};
use mcseedr_renderer::{render_mob_from_above, write_png};
use serde_json::Value;
use sha1::{Digest, Sha1};
use std::borrow::Cow;
use std::collections::{HashMap, VecDeque};
use std::fs::{self, File};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError, mpsc};
use std::thread;
use std::time::{Duration, Instant};

const MANIFEST_URL: &str = "https://piston-meta.mojang.com/mc/game/version_manifest_v2.json";
const MAX_CHUNKSIZE: u32 = 512;
const MAX_IMAGE_DIM: u32 = 16384;
const MAX_IMAGE_PIXELS: u64 = 100_000_000;
const SHALLOW_WATER: f32 = 0.5;
const WATER_CLARITY: f32 = 0.86;
const MOB_SCALE: usize = 6;
const RELIEF: f32 = 0.035;

#[derive(Clone, Debug)]
pub struct ExportConfig {
    pub seed_text: String,
    pub version: String,
    pub dimension: Dimension,
    pub chunksize: u32,
    pub pos: (i64, i64),
    pub out: Option<PathBuf>,
    pub scale: Option<u32>,
    pub cache_dir: Option<PathBuf>,
    pub jars_dir: Option<PathBuf>,
    pub server_jar: Option<PathBuf>,
    pub client_jar: Option<PathBuf>,
    pub allow_download: bool,
    pub threads: Option<usize>,
    pub time: f32,
    pub animate: bool,
}

impl Default for ExportConfig {
    fn default() -> Self {
        Self {
            seed_text: "dasboot".to_string(),
            version: "26.3".to_string(),
            dimension: Dimension::Overworld,
            chunksize: 16,
            pos: (0, 0),
            out: None,
            scale: None,
            cache_dir: None,
            jars_dir: None,
            server_jar: None,
            client_jar: None,
            allow_download: true,
            threads: None,
            time: 0.0,
            animate: false,
        }
    }
}

#[derive(Clone, Debug)]
pub struct ExportProgress {
    pub version: String,
    pub stage: &'static str,
    pub done: u64,
    pub total: u64,
    pub message: String,
}

#[derive(Clone, Debug)]
pub struct ExportFile {
    pub version: String,
    pub kind: String,
    pub path: PathBuf,
    pub width: u32,
    pub height: u32,
    pub scale: u32,
    pub chunks: u32,
    pub elapsed_ms: u128,
    pub bytes: u64,
}

#[derive(Clone, Debug)]
pub struct ExportSkip {
    pub version: String,
    pub reason: String,
}

#[derive(Clone, Debug)]
pub struct ExportFailure {
    pub version: String,
    pub error: String,
}

#[derive(Clone, Debug, Default)]
pub struct ExportSummary {
    pub exported: Vec<ExportFile>,
    pub skipped: Vec<ExportSkip>,
    pub failed: Vec<ExportFailure>,
    pub elapsed_ms: u128,
}

pub fn default_jars_dir() -> PathBuf {
    core_jars_dir()
}

pub fn default_export_dir() -> PathBuf {
    core_export_dir()
}

pub fn auto_scale(chunksize: u32) -> u32 {
    let blocks = chunksize.max(1) as u64 * 16;
    (4096u64 / blocks).clamp(1, 16) as u32
}

pub fn choose_tile_chunks(chunksize: u32) -> i32 {
    let n = chunksize.max(1) as i64;
    let mut best_t = 1i64;
    let mut best_cost = i64::MAX;
    for t in 1..=8.min(n) {
        let tiles = (n + t - 1) / t;
        let count = tiles * tiles;
        let terrain = (t + 4) * (t + 4);
        let decorate = (t + 2) * (t + 2);
        let cost = count * (terrain * 7 + decorate * 19 + t * t * 5);
        if cost < best_cost {
            best_cost = cost;
            best_t = t;
        }
    }
    best_t as i32
}

pub fn sanitize_seed(text: &str) -> String {
    let cleaned: String = text
        .trim()
        .chars()
        .map(|ch| {
            if ch.is_ascii_alphanumeric() || ch == '-' || ch == '_' {
                ch
            } else {
                '_'
            }
        })
        .collect();
    let trimmed = cleaned.trim_matches('_');
    if trimmed.is_empty() {
        "seed".to_string()
    } else {
        trimmed.to_string()
    }
}

pub fn sanitize_version(text: &str) -> String {
    let cleaned: String = text
        .trim()
        .chars()
        .map(|ch| {
            if ch.is_ascii_alphanumeric() || ch == '.' || ch == '-' || ch == '_' {
                ch
            } else {
                '_'
            }
        })
        .collect();
    if cleaned.is_empty() {
        "version".to_string()
    } else {
        cleaned
    }
}

pub fn export<F: FnMut(ExportProgress)>(
    config: &ExportConfig,
    mut progress: F,
) -> Result<ExportSummary> {
    let started = Instant::now();
    if config.chunksize == 0 || config.chunksize > MAX_CHUNKSIZE {
        bail!("chunksize must be between 1 and {MAX_CHUNKSIZE}");
    }
    let seed = Seed::parse(Edition::Java, &config.seed_text)
        .map_err(|err| anyhow!("invalid seed: {err}"))?;
    let all_mode = config.version.eq_ignore_ascii_case("all");
    if all_mode && config.dimension != Dimension::Overworld {
        bail!("for -ver all, dimension must be overworld");
    }
    if all_mode
        && config
            .out
            .as_ref()
            .is_some_and(|path| has_png_extension(path))
    {
        bail!("for -ver all, -out must be a folder, not a PNG file");
    }
    let center_cx = config.pos.0.div_euclid(16);
    let center_cz = config.pos.1.div_euclid(16);
    let half = config.chunksize as i64 / 2;
    let min_cx = center_cx - half;
    let min_cz = center_cz - half;
    let max_cx = min_cx + config.chunksize as i64 - 1;
    let max_cz = min_cz + config.chunksize as i64 - 1;
    for value in [min_cx, min_cz, max_cx, max_cz] {
        if !(-50_000_000..=50_000_000).contains(&value) {
            bail!("export area is outside the supported chunk range");
        }
    }
    let mut summary = ExportSummary::default();
    if all_mode {
        let entries: Vec<_> = for_edition(Edition::Java).collect();
        let total = entries.len() as u64;
        for (index, entry) in entries.into_iter().enumerate() {
            let position = index as u64 + 1;
            if entry.backend == "cubiomes" && entry.capability(Aspect::Biomes).is_supported() {
                progress(ExportProgress {
                    version: entry.id.to_string(),
                    stage: "start",
                    done: position - 1,
                    total,
                    message: format!(
                        "[{position}/{total}] {} exporting Cubiomes biome + approximate relief map",
                        entry.id
                    ),
                });
                match export_cubiomes_map(entry, seed, config, true, &mut progress) {
                    Ok(file) => {
                        progress(ExportProgress {
                            version: entry.id.to_string(),
                            stage: "done",
                            done: position,
                            total,
                            message: format!(
                                "[{position}/{total}] {} wrote {} ({}, {}x{}, {:.1}s)",
                                entry.id,
                                file.path.display(),
                                file.kind,
                                file.width,
                                file.height,
                                file.elapsed_ms as f64 / 1000.0
                            ),
                        });
                        summary.exported.push(file);
                    }
                    Err(err) => {
                        let error = format!("{err:#}");
                        progress(ExportProgress {
                            version: entry.id.to_string(),
                            stage: "error",
                            done: position,
                            total,
                            message: format!("[{position}/{total}] {} failed: {error}", entry.id),
                        });
                        summary.failed.push(ExportFailure {
                            version: entry.id.to_string(),
                            error,
                        });
                    }
                }
                continue;
            }
            if entry.capability(Aspect::Terrain) == CapabilityLevel::Unsupported {
                let reason = format!(
                    "Terrain Unsupported (backend {}); no PNG is generated or faked",
                    entry.backend
                );
                progress(ExportProgress {
                    version: entry.id.to_string(),
                    stage: "skip",
                    done: position,
                    total,
                    message: format!("[{position}/{total}] {} skipped: {reason}", entry.id),
                });
                summary.skipped.push(ExportSkip {
                    version: entry.id.to_string(),
                    reason,
                });
                continue;
            }
            if entry.backend != "chunker-worldgen" {
                let reason = format!("no textured terrain exporter for backend {}", entry.backend);
                progress(ExportProgress {
                    version: entry.id.to_string(),
                    stage: "skip",
                    done: position,
                    total,
                    message: format!("[{position}/{total}] {} skipped: {reason}", entry.id),
                });
                summary.skipped.push(ExportSkip {
                    version: entry.id.to_string(),
                    reason,
                });
                continue;
            }
            progress(ExportProgress {
                version: entry.id.to_string(),
                stage: "start",
                done: position - 1,
                total,
                message: format!("[{position}/{total}] {} exporting", entry.id),
            });
            match export_one(entry.id, seed, config, true, &mut progress) {
                Ok(file) => {
                    progress(ExportProgress {
                        version: entry.id.to_string(),
                        stage: "done",
                        done: position,
                        total,
                        message: format!(
                            "[{position}/{total}] {} wrote {} ({}x{}, {:.1}s)",
                            entry.id,
                            file.path.display(),
                            file.width,
                            file.height,
                            file.elapsed_ms as f64 / 1000.0
                        ),
                    });
                    summary.exported.push(file);
                }
                Err(err) => {
                    let error = format!("{err:#}");
                    progress(ExportProgress {
                        version: entry.id.to_string(),
                        stage: "error",
                        done: position,
                        total,
                        message: format!("[{position}/{total}] {} failed: {error}", entry.id),
                    });
                    summary.failed.push(ExportFailure {
                        version: entry.id.to_string(),
                        error,
                    });
                }
            }
        }
    } else {
        let entry = find(Edition::Java, &config.version)
            .ok_or_else(|| anyhow!("unknown Java version {}", config.version))?;
        if entry.backend == "cubiomes" && entry.capability(Aspect::Biomes).is_supported() {
            let file = export_cubiomes_map(entry, seed, config, false, &mut progress)?;
            progress(ExportProgress {
                version: entry.id.to_string(),
                stage: "done",
                done: 1,
                total: 1,
                message: format!(
                    "Wrote {} ({}, {}x{}, {:.1}s)",
                    file.path.display(),
                    file.kind,
                    file.width,
                    file.height,
                    file.elapsed_ms as f64 / 1000.0
                ),
            });
            summary.exported.push(file);
            summary.elapsed_ms = started.elapsed().as_millis();
            return Ok(summary);
        }
        if entry.capability(Aspect::Terrain) == CapabilityLevel::Unsupported {
            bail!(
                "Java {} terrain is Unsupported (backend {}); cannot export a textured terrain PNG honestly",
                entry.id,
                entry.backend
            );
        }
        if entry.backend != "chunker-worldgen" {
            bail!(
                "no textured terrain exporter for Java {} backend {}",
                entry.id,
                entry.backend
            );
        }
        let file = export_one(entry.id, seed, config, false, &mut progress)?;
        progress(ExportProgress {
            version: entry.id.to_string(),
            stage: "done",
            done: 1,
            total: 1,
            message: format!(
                "Wrote {} ({}x{}, {:.1}s)",
                file.path.display(),
                file.width,
                file.height,
                file.elapsed_ms as f64 / 1000.0
            ),
        });
        summary.exported.push(file);
    }
    summary.elapsed_ms = started.elapsed().as_millis();
    Ok(summary)
}

fn has_png_extension(path: &Path) -> bool {
    path.extension()
        .and_then(|ext| ext.to_str())
        .is_some_and(|ext| ext.eq_ignore_ascii_case("png"))
}

fn resolve_output_path(
    config: &ExportConfig,
    version_id: &str,
    seed_text: &str,
    all_mode: bool,
) -> PathBuf {
    let suffix = if config.dimension == Dimension::Overworld {
        String::new()
    } else {
        format!("-{}", config.dimension.id())
    };
    let file_name = format!(
        "mcseedr-{}-{}{}.png",
        sanitize_seed(seed_text),
        sanitize_version(version_id),
        suffix
    );
    match &config.out {
        Some(out) => {
            if !all_mode && has_png_extension(out) {
                out.clone()
            } else {
                out.join(file_name)
            }
        }
        None => std::env::current_dir()
            .unwrap_or_else(|_| PathBuf::from("."))
            .join(file_name),
    }
}

#[derive(Debug)]
struct JarPaths {
    server: PathBuf,
    client: Option<PathBuf>,
}

fn ensure_jars<F: FnMut(ExportProgress)>(
    version_id: &str,
    config: &ExportConfig,
    progress: &mut F,
) -> Result<JarPaths> {
    let jars_dir = config.jars_dir.clone().unwrap_or_else(default_jars_dir);
    let version_dir = jars_dir.join(version_id);
    fs::create_dir_all(&version_dir)
        .with_context(|| format!("creating {}", version_dir.display()))?;
    let server_path = config
        .server_jar
        .clone()
        .unwrap_or_else(|| version_dir.join(format!("server-{version_id}.jar")));
    let client_path = config
        .client_jar
        .clone()
        .unwrap_or_else(|| version_dir.join(format!("client-{version_id}.jar")));
    let server_ready = match config.server_jar {
        Some(_) => jar_file_ready(&server_path),
        None => stored_jar_ready(&server_path, version_id),
    };
    let client_ready = match config.client_jar {
        Some(_) => jar_file_ready(&client_path),
        None => stored_jar_ready(&client_path, version_id),
    };
    if server_ready && client_ready {
        return Ok(JarPaths {
            server: server_path,
            client: Some(client_path),
        });
    }
    let explicit_missing = (config.server_jar.is_some() && !server_ready)
        || (config.client_jar.is_some() && !client_ready);
    if explicit_missing || !config.allow_download {
        let mut missing = Vec::new();
        if !server_ready {
            missing.push(format_missing_jar(
                version_id,
                "server jar",
                &server_path,
                config.server_jar.is_some(),
            ));
        }
        if !client_ready {
            missing.push(format_missing_jar(
                version_id,
                "client jar",
                &client_path,
                config.client_jar.is_some(),
            ));
        }
        if explicit_missing {
            bail!(
                "{}; fix or remove the path option and try again",
                missing.join("; ")
            );
        }
        bail!(
            "{}; downloads are disabled, so run with downloads enabled or pass --server-jar and --client-jar",
            missing.join("; ")
        );
    }
    let manifest = fetch_manifest()?;
    let wanted_id =
        manifest_id(version_id).ok_or_else(|| anyhow!("unknown Java version {version_id}"))?;
    let entry = manifest["versions"]
        .as_array()
        .and_then(|versions| {
            versions.iter().find(|entry| {
                entry["id"]
                    .as_str()
                    .is_some_and(|id| id.eq_ignore_ascii_case(&wanted_id))
            })
        })
        .ok_or_else(|| anyhow!("version {wanted_id} is not in the official Mojang manifest"))?;
    let meta_url = entry["url"]
        .as_str()
        .ok_or_else(|| anyhow!("version {version_id} manifest entry has no metadata url"))?;
    let meta: Value = serde_json::from_slice(&http_get(meta_url)?)
        .with_context(|| format!("parsing metadata for {version_id}"))?;
    if !server_ready {
        let server = jar_download_entry(&meta, version_id, "server", "server jar")?;
        download_jar(server, &server_path, version_id, "server jar", progress)?;
    }
    if !client_ready {
        let client = jar_download_entry(&meta, version_id, "client", "client jar")?;
        download_jar(client, &client_path, version_id, "client jar", progress)?;
    }
    Ok(JarPaths {
        server: server_path,
        client: Some(client_path),
    })
}

pub fn download_version_jars(
    version_id: &str,
    server_jar: Option<PathBuf>,
    client_jar: Option<PathBuf>,
    mut progress: impl FnMut(ExportProgress),
) -> Result<()> {
    let config = ExportConfig {
        seed_text: String::new(),
        version: version_id.to_string(),
        dimension: Dimension::Overworld,
        chunksize: 1,
        pos: (0, 0),
        out: None,
        scale: None,
        cache_dir: None,
        jars_dir: None,
        server_jar,
        client_jar,
        allow_download: true,
        threads: None,
        time: 0.0,
        animate: false,
    };
    ensure_jars(version_id, &config, &mut progress).map(|_| ())
}

fn format_missing_jar(version_id: &str, label: &str, path: &Path, explicit: bool) -> String {
    if explicit {
        return format!(
            "the supplied {label} for {version_id} at {} is missing or not a valid jar",
            path.display()
        );
    }
    if path.exists() {
        format!(
            "the official {version_id} {label} at {} is broken, incomplete or from another version; delete it to redownload",
            path.display()
        )
    } else {
        let folder = path
            .parent()
            .map(|parent| parent.display().to_string())
            .unwrap_or_else(|| path.display().to_string());
        format!("the official {version_id} {label} is missing from {folder}")
    }
}

fn jar_download_entry<'a>(
    meta: &'a Value,
    version_id: &str,
    key: &str,
    label: &str,
) -> Result<&'a Value> {
    meta.get("downloads")
        .and_then(|downloads| downloads.get(key))
        .filter(|download| download.get("url").and_then(Value::as_str).is_some())
        .ok_or_else(|| anyhow!("Mojang does not publish an official {label} for Java {version_id}"))
}

pub fn jar_file_ready(path: &Path) -> bool {
    let Ok(file) = File::open(path) else {
        return false;
    };
    let Ok(meta) = file.metadata() else {
        return false;
    };
    if !meta.is_file() || meta.len() < 22 {
        return false;
    }
    let Ok(archive) = zip::ZipArchive::new(file) else {
        return false;
    };
    !archive.is_empty()
}

pub fn stored_jar_ready(path: &Path, version_id: &str) -> bool {
    jar_file_ready(path)
        && match (jar_release(path), manifest_id(version_id)) {
            (Some(found), Some(wanted)) => found.eq_ignore_ascii_case(&wanted),
            _ => true,
        }
}

fn jar_release(path: &Path) -> Option<String> {
    let mut archive = zip::ZipArchive::new(File::open(path).ok()?).ok()?;
    let about: Value = serde_json::from_reader(archive.by_name("version.json").ok()?).ok()?;
    about["id"].as_str().map(str::to_string)
}

#[derive(Clone, Debug)]
pub struct UpdateInfo {
    pub newer: bool,
    pub latest_version: Option<String>,
    pub commit: Option<String>,
    pub url: String,
}

fn version_tuple(value: &str) -> Option<(u64, u64, u64)> {
    let cleaned = value.trim().trim_start_matches(['v', 'V']);
    let mut parts = cleaned.split(|ch: char| !ch.is_ascii_digit());
    let major = parts.next()?.parse().ok()?;
    let minor = parts.next().unwrap_or("0").parse().unwrap_or(0);
    let patch = parts.next().unwrap_or("0").parse().unwrap_or(0);
    Some((major, minor, patch))
}

pub fn update_result_text(current_version: &str, result: &Result<UpdateInfo, String>) -> String {
    match result {
        Ok(info) if info.newer => format!(
            "Update available: {}. You have version {current_version}.",
            info.latest_version.as_deref().unwrap_or("new release")
        ),
        Ok(info) => {
            if let Some(latest) = &info.latest_version {
                if latest == current_version {
                    format!("Up to date. You have version {latest}.")
                } else {
                    format!(
                        "Up to date. You have version {current_version}, and the latest release is {latest}."
                    )
                }
            } else if let Some(commit) = &info.commit {
                format!("No release or tag is published yet. Latest main commit: {commit}.")
            } else {
                format!("Up to date. You have version {current_version}.")
            }
        }
        Err(_) => {
            "Could not check for updates. You may be offline, or GitHub did not answer.".to_string()
        }
    }
}

pub fn check_for_updates(current_version: &str) -> Result<UpdateInfo, String> {
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(6)))
        .user_agent("MCSEEDR-UpdateCheck")
        .build()
        .into();
    let repo = "https://github.com/PatrickJnr/MCSEEDR";
    let release_url = "https://api.github.com/repos/PatrickJnr/MCSEEDR/releases/latest";
    match agent.get(release_url).call() {
        Ok(response) => {
            let mut body = Vec::new();
            response
                .into_body()
                .into_reader()
                .read_to_end(&mut body)
                .map_err(|err| format!("reading update response: {err}"))?;
            let json: Value = serde_json::from_slice(&body)
                .map_err(|err| format!("parsing update response: {err}"))?;
            let tag = json["tag_name"]
                .as_str()
                .map(str::to_owned)
                .or_else(|| json["name"].as_str().map(str::to_owned));
            let latest = tag
                .as_deref()
                .map(|value| value.trim_start_matches(['v', 'V']).to_string());
            let newer = match (
                latest.as_deref().and_then(version_tuple),
                version_tuple(current_version),
            ) {
                (Some(latest), Some(current)) => latest > current,
                _ => latest
                    .as_deref()
                    .is_some_and(|value| value != current_version),
            };
            let url = json["html_url"]
                .as_str()
                .map(str::to_owned)
                .unwrap_or_else(|| format!("{repo}/releases"));
            Ok(UpdateInfo {
                newer,
                latest_version: latest,
                commit: None,
                url,
            })
        }
        Err(ureq::Error::StatusCode(404)) => {
            let tags_url = "https://api.github.com/repos/PatrickJnr/MCSEEDR/tags?per_page=1";
            if let Ok(response) = agent.get(tags_url).call() {
                let mut body = Vec::new();
                if response
                    .into_body()
                    .into_reader()
                    .read_to_end(&mut body)
                    .is_ok()
                    && let Ok(json) = serde_json::from_slice::<Value>(&body)
                    && let Some(tag) = json
                        .as_array()
                        .and_then(|tags| tags.first())
                        .and_then(|entry| entry["name"].as_str())
                {
                    let latest = tag.trim_start_matches(['v', 'V']).to_string();
                    let newer = match (version_tuple(&latest), version_tuple(current_version)) {
                        (Some(latest), Some(current)) => latest > current,
                        _ => latest != current_version,
                    };
                    return Ok(UpdateInfo {
                        newer,
                        latest_version: Some(latest),
                        commit: None,
                        url: format!("{repo}/releases/tag/{tag}"),
                    });
                }
            }
            let commits_url = "https://api.github.com/repos/PatrickJnr/MCSEEDR/commits/main";
            let response = agent
                .get(commits_url)
                .call()
                .map_err(|err| format!("checking GitHub main commit: {err}"))?;
            let mut body = Vec::new();
            response
                .into_body()
                .into_reader()
                .read_to_end(&mut body)
                .map_err(|err| format!("reading commit response: {err}"))?;
            let json: Value = serde_json::from_slice(&body)
                .map_err(|err| format!("parsing commit response: {err}"))?;
            let sha = json["sha"].as_str().unwrap_or("unknown");
            let short: String = sha.chars().take(10).collect();
            let date = json["commit"]["author"]["date"]
                .as_str()
                .unwrap_or("")
                .chars()
                .take(10)
                .collect::<String>();
            let url = json["html_url"]
                .as_str()
                .map(str::to_owned)
                .unwrap_or_else(|| format!("{repo}/commits/main"));
            Ok(UpdateInfo {
                newer: false,
                latest_version: None,
                commit: Some(format!("{short} {date}").trim().to_string()),
                url,
            })
        }
        Err(err) => Err(format!("checking GitHub releases: {err}")),
    }
}

#[derive(Clone, Debug)]
pub struct JarDownloadProgress {
    pub done: usize,
    pub total: usize,
    pub version: String,
    pub message: String,
}

#[derive(Clone, Debug, Default)]
pub struct JarDownloadSummary {
    pub downloaded: usize,
    pub existing: usize,
    pub files: Vec<PathBuf>,
    pub skipped: Vec<(String, String)>,
    pub failed: Vec<(String, String)>,
}

pub fn download_all_java_jars<F: FnMut(JarDownloadProgress)>(
    jars_dir: Option<&Path>,
    mut progress: F,
) -> Result<JarDownloadSummary> {
    let jars_dir = jars_dir
        .map(Path::to_path_buf)
        .unwrap_or_else(default_jars_dir);
    let entries: Vec<_> = for_edition(Edition::Java)
        .filter(|entry| entry.capability(Aspect::Biomes).is_supported())
        .collect();
    let total = entries.len();
    progress(JarDownloadProgress {
        done: 0,
        total,
        version: String::new(),
        message: format!("Fetching Mojang version manifest for {total} Java versions"),
    });
    let manifest = fetch_manifest()?;
    let mut summary = JarDownloadSummary {
        files: Vec::new(),
        ..Default::default()
    };
    for (index, entry) in entries.iter().enumerate() {
        let version_id = entry.id;
        let version_dir = jars_dir.join(version_id);
        fs::create_dir_all(&version_dir)
            .with_context(|| format!("creating {}", version_dir.display()))?;
        let wanted = [
            (
                "server jar",
                version_dir.join(format!("server-{version_id}.jar")),
                "server",
            ),
            (
                "client jar",
                version_dir.join(format!("client-{version_id}.jar")),
                "client",
            ),
        ];
        let missing = wanted
            .iter()
            .any(|(_, path, _)| !stored_jar_ready(path, version_id));
        if !missing {
            for (_, path, _) in &wanted {
                summary.existing += 1;
                summary.files.push(path.clone());
            }
            progress(JarDownloadProgress {
                done: index + 1,
                total,
                version: version_id.to_string(),
                message: format!(
                    "Java {version_id}: already present in {}",
                    version_dir.display()
                ),
            });
            continue;
        }
        let wanted_id =
            manifest_id(version_id).ok_or_else(|| anyhow!("unknown Java version {version_id}"))?;
        let meta_result = manifest["versions"]
            .as_array()
            .and_then(|versions| {
                versions.iter().find(|item| {
                    item["id"]
                        .as_str()
                        .is_some_and(|id| id.eq_ignore_ascii_case(&wanted_id))
                })
            })
            .and_then(|item| item["url"].as_str().map(str::to_owned))
            .ok_or_else(|| anyhow!("Java {wanted_id} is not in the official Mojang manifest"));
        let meta_url = match meta_result {
            Ok(url) => url,
            Err(err) => {
                summary
                    .failed
                    .push((version_id.to_string(), err.to_string()));
                progress(JarDownloadProgress {
                    done: index + 1,
                    total,
                    version: version_id.to_string(),
                    message: format!("Java {version_id}: {err}"),
                });
                continue;
            }
        };
        let meta: Value = match http_get(&meta_url)
            .and_then(|bytes| serde_json::from_slice(&bytes).context("parsing version metadata"))
        {
            Ok(meta) => meta,
            Err(err) => {
                let message = format!("{err:#}");
                summary
                    .failed
                    .push((version_id.to_string(), message.clone()));
                progress(JarDownloadProgress {
                    done: index + 1,
                    total,
                    version: version_id.to_string(),
                    message: format!("Java {version_id}: {message}"),
                });
                continue;
            }
        };
        for (label, path, key) in &wanted {
            if stored_jar_ready(path, version_id) {
                summary.existing += 1;
                summary.files.push(path.clone());
                continue;
            }
            let download = match jar_download_entry(&meta, &wanted_id, key, label) {
                Ok(download) => download,
                Err(err) => {
                    let message = err.to_string();
                    summary
                        .skipped
                        .push((version_id.to_string(), message.clone()));
                    progress(JarDownloadProgress {
                        done: index + 1,
                        total,
                        version: version_id.to_string(),
                        message: format!("Java {version_id}: {message}"),
                    });
                    continue;
                }
            };
            progress(JarDownloadProgress {
                done: index,
                total,
                version: version_id.to_string(),
                message: format!(
                    "Downloading Java {version_id} {label} into {}",
                    version_dir.display()
                ),
            });
            let mut sink = |item: ExportProgress| {
                progress(JarDownloadProgress {
                    done: index,
                    total,
                    version: version_id.to_string(),
                    message: item.message,
                });
            };
            match download_jar(download, path, version_id, label, &mut sink) {
                Ok(()) => {
                    summary.downloaded += 1;
                    summary.files.push(path.clone());
                }
                Err(err) => {
                    summary
                        .failed
                        .push((version_id.to_string(), format!("{err:#}")));
                }
            }
        }
        progress(JarDownloadProgress {
            done: index + 1,
            total,
            version: version_id.to_string(),
            message: format!("Java {version_id}: checked {}", version_dir.display()),
        });
    }
    Ok(summary)
}

fn fetch_manifest() -> Result<Value> {
    let bytes = http_get(MANIFEST_URL).with_context(
        || "could not download the Mojang version manifest; check your internet connection",
    )?;
    serde_json::from_slice(&bytes).context("parsing Mojang version manifest")
}

fn http_get(url: &str) -> Result<Vec<u8>> {
    let response = ureq::get(url)
        .call()
        .with_context(|| format!("could not fetch {url}; check your internet connection"))?;
    let mut bytes = Vec::new();
    response
        .into_body()
        .into_reader()
        .read_to_end(&mut bytes)
        .with_context(|| format!("could not read {url}; check your internet connection"))?;
    Ok(bytes)
}

fn download_jar<F: FnMut(ExportProgress)>(
    download: &Value,
    dest: &Path,
    version_id: &str,
    label: &str,
    progress: &mut F,
) -> Result<()> {
    let url = download["url"].as_str().ok_or_else(|| {
        anyhow!("Mojang metadata has no download url for the {version_id} {label}")
    })?;
    let expected_sha1 = download["sha1"].as_str().unwrap_or("");
    let expected_size = download["size"].as_u64().unwrap_or(0);
    if expected_sha1.is_empty() || expected_size == 0 {
        anyhow::bail!(
            "Mojang metadata for the {version_id} {label} has no SHA-1 or size; refusing an unverified download"
        );
    }
    let response = ureq::get(url).call().with_context(|| {
        format!(
            "could not download the {version_id} {label} from Mojang; check your internet connection ({url})"
        )
    })?;
    let total = response.body().content_length().unwrap_or(expected_size);
    progress(ExportProgress {
        version: version_id.to_string(),
        stage: "download",
        done: 0,
        total,
        message: format!(
            "Downloading official {version_id} {label} ({:.1} MB) from Mojang",
            total as f64 / 1_000_000.0
        ),
    });
    let tmp = dest.with_extension("jar.tmp");
    if let Some(parent) = dest.parent() {
        fs::create_dir_all(parent).with_context(|| format!("creating {}", parent.display()))?;
    }
    let outcome: Result<()> = (|| {
        let mut file = File::create(&tmp).with_context(|| format!("creating {}", tmp.display()))?;
        let mut reader = response.into_body().into_reader();
        let mut hasher = Sha1::new();
        let mut buffer = [0u8; 65_536];
        let mut done = 0u64;
        let mut last_report = 0u64;
        loop {
            let read = reader.read(&mut buffer).with_context(|| {
                format!(
                    "could not finish downloading the {version_id} {label}; check your internet connection"
                )
            })?;
            if read == 0 {
                break;
            }
            file.write_all(&buffer[..read])
                .with_context(|| format!("writing {}", tmp.display()))?;
            hasher.update(&buffer[..read]);
            done += read as u64;
            if done - last_report >= 1_000_000 || done == total {
                last_report = done;
                progress(ExportProgress {
                    version: version_id.to_string(),
                    stage: "download",
                    done,
                    total: total.max(done),
                    message: format!(
                        "Downloading official {version_id} {label}: {:.1}/{:.1} MB",
                        done as f64 / 1_000_000.0,
                        total.max(done) as f64 / 1_000_000.0
                    ),
                });
            }
        }
        file.flush()?;
        drop(file);
        let digest: String = hasher
            .finalize()
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect();
        if digest != expected_sha1 {
            bail!("downloaded {version_id} {label} failed the SHA-1 check; try the download again");
        }
        if done != expected_size {
            bail!(
                "downloaded {version_id} {label} is incomplete ({done} of {expected_size} bytes); try the download again"
            );
        }
        if !jar_file_ready(&tmp) {
            bail!("downloaded {version_id} {label} is not a readable jar; try the download again");
        }
        Ok(())
    })();
    if let Err(err) = outcome {
        let _ = fs::remove_file(&tmp);
        return Err(err);
    }
    if let Err(err) = mcseedr_core::paths::replace_file(&tmp, dest) {
        let _ = fs::remove_file(&tmp);
        return Err(err).with_context(|| format!("moving {} into place", dest.display()));
    }
    Ok(())
}

fn export_one<F: FnMut(ExportProgress)>(
    version_id: &str,
    seed: Seed,
    config: &ExportConfig,
    all_mode: bool,
    progress: &mut F,
) -> Result<ExportFile> {
    let started = Instant::now();
    let jars = ensure_jars(version_id, config, progress)?;
    let textures = jars
        .client
        .as_deref()
        .and_then(BlockTextures::load_from_client_jar)
        .or_else(BlockTextures::load)
        .ok_or_else(|| {
            anyhow!(
                "no Minecraft client textures available for {version_id}; expected client jar at {}",
                jars.client
                    .as_ref()
                    .map(|path| path.display().to_string())
                    .unwrap_or_else(|| "unknown path".to_string())
            )
        })?;
    let cache = config.cache_dir.clone().unwrap_or_else(default_cache_dir);
    let mc_version = McVersion::parse(version_id)
        .ok_or_else(|| anyhow!("unsupported chunker version {version_id}"))?;
    let data = Java263Data::open_version(
        &cache,
        mc_version,
        Some(&jars.server),
        false,
        Some(textures.clone()),
    )
    .with_context(|| format!("opening Minecraft {version_id} worldgen data"))?;
    let chunksize = config.chunksize;
    if !(1..=MAX_CHUNKSIZE).contains(&chunksize) {
        bail!("chunksize must be between 1 and {MAX_CHUNKSIZE}");
    }
    let blocks = chunksize
        .checked_mul(16)
        .ok_or_else(|| anyhow!("image dimensions overflow"))?;
    let scale = config.scale.unwrap_or_else(|| auto_scale(chunksize));
    if scale == 0 || scale > 32 {
        bail!("scale must be between 1 and 32 pixels per block");
    }
    let width = blocks
        .checked_mul(scale)
        .ok_or_else(|| anyhow!("image dimensions overflow"))?;
    let height = width;
    if width > MAX_IMAGE_DIM || height > MAX_IMAGE_DIM {
        bail!("image {width}x{height} exceeds the {MAX_IMAGE_DIM} pixel limit");
    }
    if width as u64 * height as u64 > MAX_IMAGE_PIXELS {
        bail!("image {width}x{height} exceeds the pixel limit");
    }
    let center_cx = config.pos.0.div_euclid(16);
    let center_cz = config.pos.1.div_euclid(16);
    let half = chunksize as i64 / 2;
    let cx0 = center_cx - half;
    let cz0 = center_cz - half;
    let origin_block_x = cx0 * 16;
    let origin_block_z = cz0 * 16;
    let tile_chunks = choose_tile_chunks(chunksize);
    let tiles_x = chunksize.div_ceil(tile_chunks as u32);
    let tiles_y = chunksize.div_ceil(tile_chunks as u32);
    let total_tiles = (tiles_x * tiles_y) as u64;
    progress(ExportProgress {
        version: version_id.to_string(),
        stage: "generate",
        done: 0,
        total: total_tiles,
        message: format!(
            "Generating {chunksize}x{chunksize} chunks ({blocks}x{blocks} blocks) at {width}x{height} px ({scale} px/block, {tile_chunks}-chunk tiles)"
        ),
    });
    let tile_cache = TileCache::new(&textures, scale, config.time, config.animate);
    let generator = data
        .generator(seed, config.dimension)
        .with_context(|| format!("starting the Minecraft {version_id} generator"))?;
    let queue = Mutex::new(VecDeque::new());
    {
        let mut jobs = queue.lock().expect("export queue lock");
        for tile_z in 0..tiles_y as i64 {
            for tile_x in 0..tiles_x as i64 {
                let base_cx = cx0 + tile_x * tile_chunks as i64;
                let base_cz = cz0 + tile_z * tile_chunks as i64;
                jobs.push_back((base_cx, base_cz));
            }
        }
    }
    let worker_count = config
        .threads
        .unwrap_or_else(|| {
            thread::available_parallelism()
                .map(|value| value.get())
                .unwrap_or(4)
                .min(12)
        })
        .clamp(1, 32)
        .min(total_tiles.max(1) as usize);
    let mut image = vec![0u8; width as usize * height as usize * 3];
    let mut heights = vec![0i32; blocks as usize * blocks as usize];
    let mut figures = Vec::new();
    let (tx, rx) = mpsc::sync_channel::<(i64, i64, Result<Drawn, String>)>(
        worker_count.saturating_mul(2).max(1),
    );
    let cancelled = std::sync::atomic::AtomicBool::new(false);
    let mut first_error: Option<String> = None;
    let mut done_tiles = 0u64;
    thread::scope(|scope| {
        let mut handles = Vec::with_capacity(worker_count);
        for _ in 0..worker_count {
            let tx = tx.clone();
            let (queue, generator) = (&queue, &generator);
            let (tile_cache, cancelled) = (&tile_cache, &cancelled);
            handles.push(scope.spawn(move || {
                loop {
                    let job = if cancelled.load(std::sync::atomic::Ordering::Relaxed) {
                        None
                    } else {
                        let mut jobs = queue.lock().expect("export queue lock");
                        jobs.pop_front()
                    };
                    let Some((base_cx, base_cz)) = job else {
                        break;
                    };
                    let result = generator
                        .generate_surface_tile(base_cx, base_cz, tile_chunks, config.dimension)
                        .map(|tile| Drawn {
                            pixels: render_surface_tile(&tile, tile_cache),
                            figures: tile_cache.figures(&tile),
                            tile,
                        })
                        .map_err(|err| format!("{err:#}"));
                    if result.is_err() {
                        cancelled.store(true, std::sync::atomic::Ordering::Relaxed);
                    }
                    if tx.send((base_cx, base_cz, result)).is_err() {
                        break;
                    }
                }
            }));
        }
        drop(tx);
        for (base_cx, base_cz, result) in rx {
            match result {
                Ok(Drawn {
                    pixels,
                    figures: seen,
                    tile,
                }) => {
                    for (index, column) in tile.columns.iter().enumerate() {
                        let x = base_cx * 16 - origin_block_x + (index % tile.size) as i64;
                        let z = base_cz * 16 - origin_block_z + (index / tile.size) as i64;
                        if x < i64::from(blocks) && z < i64::from(blocks) {
                            heights[(z * i64::from(blocks) + x) as usize] = column.height;
                        }
                    }
                    let tile_px = (tile_chunks as usize * 16) * scale as usize;
                    let offset_x = (base_cx * 16 - origin_block_x) * scale as i64;
                    let offset_y = (base_cz * 16 - origin_block_z) * scale as i64;
                    composite_tile(
                        &mut image,
                        width as usize,
                        height as usize,
                        &pixels,
                        tile_px,
                        offset_x,
                        offset_y,
                    );
                    figures.extend(seen.into_iter().map(|figure| Figure {
                        at: [figure.at[0] + offset_x, figure.at[1] + offset_y],
                        ..figure
                    }));
                }
                Err(error) => {
                    if first_error.is_none() {
                        first_error = Some(error);
                    }
                }
            }
            done_tiles += 1;
            progress(ExportProgress {
                version: version_id.to_string(),
                stage: "generate",
                done: done_tiles,
                total: total_tiles,
                message: format!("Generating tiles {done_tiles}/{total_tiles}"),
            });
        }
        for handle in handles {
            if handle.join().is_err() && first_error.is_none() {
                first_error = Some("export worker thread stopped unexpectedly".to_string());
            }
        }
    });
    if let Some(error) = first_error {
        bail!("export failed: {error}");
    }
    if done_tiles != total_tiles {
        bail!("export stopped after {done_tiles}/{total_tiles} tiles");
    }
    shade_relief(&mut image, &heights, blocks as usize, scale as usize);
    for figure in &figures {
        figure.stamp(&mut image, width as usize);
    }
    let out_path = resolve_output_path(config, version_id, &config.seed_text, all_mode);
    if let Some(parent) = out_path.parent()
        && !parent.as_os_str().is_empty()
    {
        fs::create_dir_all(parent)
            .with_context(|| format!("creating output folder {}", parent.display()))?;
    }
    progress(ExportProgress {
        version: version_id.to_string(),
        stage: "encode",
        done: 0,
        total: 1,
        message: format!(
            "Encoding PNG {}x{} to {}",
            width,
            height,
            out_path.display()
        ),
    });
    write_png(&out_path, width, height, &image)?;
    let bytes = fs::metadata(&out_path).map(|meta| meta.len()).unwrap_or(0);
    let elapsed_ms = started.elapsed().as_millis();
    Ok(ExportFile {
        version: version_id.to_string(),
        kind: {
            let base = match version_id {
                "26.4" => "textured 26.4 terrain",
                "26.3" => "textured 26.3 terrain",
                "26.2" => "textured 26.2 terrain",
                "26.1" => "textured 26.1 terrain",
                "1.21.11" => "textured 1.21.11 terrain",
                "1.21.10" => "textured 1.21.10 terrain",
                "1.21.9" => "textured 1.21.9 terrain",
                "1.21.8" => "textured 1.21.8 terrain",
                "1.21.7" => "textured 1.21.7 terrain",
                "1.21.6" => "textured 1.21.6 terrain",
                "1.21.5" => "textured 1.21.5 terrain",
                "1.21.4" => "textured 1.21.4 terrain",
                "1.21.3" => "textured 1.21.3 terrain",
                "1.21.1" => "textured 1.21.1 terrain",
                "1.20" => "textured 1.20 (1.20.6) terrain",
                "1.20.4" => "textured 1.20.4 terrain",
                "1.20.1" => "textured 1.20.1 terrain",
                "1.18" => "textured 1.18.2 terrain",
                "1.19" => "textured 1.19 terrain",
                "1.19.3" => "textured 1.19.3 terrain",
                "1.19.4" => "textured 1.19.4 terrain",
                _ => "textured terrain",
            };
            match config.dimension {
                Dimension::Overworld => base.to_string(),
                Dimension::Nether => format!("{base} (Nether)"),
                Dimension::End => format!("{base} (End)"),
            }
        },
        path: out_path,
        width,
        height,
        scale,
        chunks: chunksize,
        elapsed_ms,
        bytes,
    })
}

fn export_cubiomes_map<F: FnMut(ExportProgress)>(
    version: &'static VersionEntry,
    seed: Seed,
    config: &ExportConfig,
    all_mode: bool,
    progress: &mut F,
) -> Result<ExportFile> {
    let started = Instant::now();
    let chunksize = config.chunksize;
    if !(1..=MAX_CHUNKSIZE).contains(&chunksize) {
        bail!("chunksize must be between 1 and {MAX_CHUNKSIZE}");
    }
    let blocks = chunksize
        .checked_mul(16)
        .ok_or_else(|| anyhow!("image dimensions overflow"))?;
    let scale = config.scale.unwrap_or_else(|| auto_scale(chunksize));
    if scale == 0 || scale > 32 {
        bail!("scale must be between 1 and 32 pixels per block");
    }
    let width = blocks
        .checked_mul(scale)
        .ok_or_else(|| anyhow!("image dimensions overflow"))?;
    let height = width;
    if width > MAX_IMAGE_DIM || height > MAX_IMAGE_DIM {
        bail!("image {width}x{height} exceeds the {MAX_IMAGE_DIM} pixel limit");
    }
    if width as u64 * height as u64 > MAX_IMAGE_PIXELS {
        bail!("image {width}x{height} exceeds the pixel limit");
    }
    let center_cx = config.pos.0.div_euclid(16);
    let center_cz = config.pos.1.div_euclid(16);
    let half = chunksize as i64 / 2;
    let cx0 = center_cx - half;
    let cz0 = center_cz - half;
    let cells = (chunksize as usize) * 4;
    let cell_x = i32::try_from(cx0 * 4)
        .map_err(|_| anyhow!("map origin x is outside the Cubiomes range"))?;
    let cell_z = i32::try_from(cz0 * 4)
        .map_err(|_| anyhow!("map origin z is outside the Cubiomes range"))?;
    progress(ExportProgress {
        version: version.id.to_string(),
        stage: "generate",
        done: 0,
        total: 1,
        message: format!(
            "Generating Cubiomes {cells}x{cells} cells (1:4 scale) for {}x{} blocks at {width}x{height} px",
            blocks, blocks
        ),
    });
    let generator = CubiomesGenerator::new(version, config.dimension, seed, GenFlags::NONE)
        .with_context(|| format!("Cubiomes generator for Java {}", version.id))?;
    let grid = generator
        .biomes(
            4,
            GridPos {
                x: cell_x,
                y: 63,
                z: cell_z,
            },
            [cells, 1, cells],
        )
        .with_context(|| format!("Cubiomes biome grid for Java {}", version.id))?;
    let heights = if config.dimension == Dimension::Overworld {
        generator.approx_heights(cell_x, cell_z, cells, cells).ok()
    } else {
        None
    };
    let pixel_cell = width as usize / cells;
    let mut rgb = vec![0u8; width as usize * height as usize * 3];
    for iz in 0..cells {
        for ix in 0..cells {
            let biome = mcseedr_core::BiomeId(grid.get(ix, 0, iz).unwrap_or(-1));
            let mut color = biome_color(biome);
            if let Some(heights) = heights.as_deref() {
                color = shaded_relief_color(color, heights, cells, cells, ix, iz);
            }
            for py in iz * pixel_cell..(iz + 1) * pixel_cell {
                for px in ix * pixel_cell..(ix + 1) * pixel_cell {
                    let offset = (py * width as usize + px) * 3;
                    rgb[offset] = color[0];
                    rgb[offset + 1] = color[1];
                    rgb[offset + 2] = color[2];
                }
            }
        }
    }
    let kind = match (heights.is_some(), config.dimension) {
        (true, Dimension::Overworld) => {
            "Cubiomes biome + approximate relief map (not block terrain)".to_string()
        }
        (true, dimension) => format!(
            "Cubiomes biome + approximate relief map, {} (not block terrain)",
            dimension.label()
        ),
        (false, Dimension::Overworld) => {
            "Cubiomes biome map (relief unavailable; not block terrain)".to_string()
        }
        (false, dimension) => format!(
            "Cubiomes biome map, {} (relief unavailable; not block terrain)",
            dimension.label()
        ),
    };
    progress(ExportProgress {
        version: version.id.to_string(),
        stage: "encode",
        done: 0,
        total: 1,
        message: format!(
            "Encoding PNG {}x{} for Java {} ({kind})",
            width, height, version.id
        ),
    });
    let out_path = resolve_output_path(config, version.id, &config.seed_text, all_mode);
    if let Some(parent) = out_path.parent()
        && !parent.as_os_str().is_empty()
    {
        fs::create_dir_all(parent)
            .with_context(|| format!("creating output folder {}", parent.display()))?;
    }
    write_png(&out_path, width, height, &rgb)?;
    let bytes = fs::metadata(&out_path).map(|meta| meta.len()).unwrap_or(0);
    let elapsed_ms = started.elapsed().as_millis();
    Ok(ExportFile {
        version: version.id.to_string(),
        kind,
        path: out_path,
        width,
        height,
        scale,
        chunks: chunksize,
        elapsed_ms,
        bytes,
    })
}

fn composite_tile(
    image: &mut [u8],
    width: usize,
    height: usize,
    tile: &[u8],
    tile_px: usize,
    offset_x: i64,
    offset_y: i64,
) {
    let dst_x0 = offset_x.max(0) as usize;
    let dst_y0 = offset_y.max(0) as usize;
    let src_x0 = (-offset_x).max(0) as usize;
    let src_y0 = (-offset_y).max(0) as usize;
    if dst_x0 >= width || dst_y0 >= height || src_x0 >= tile_px || src_y0 >= tile_px {
        return;
    }
    let copy_w = (tile_px - src_x0).min(width - dst_x0);
    let copy_h = (tile_px - src_y0).min(height - dst_y0);
    for row in 0..copy_h {
        let src = ((src_y0 + row) * tile_px + src_x0) * 3;
        let dst = ((dst_y0 + row) * width + dst_x0) * 3;
        image[dst..dst + copy_w * 3].copy_from_slice(&tile[src..src + copy_w * 3]);
    }
}

const TOP: usize = 2;

struct Figure {
    at: [i64; 2],
    side: usize,
    rgba: Vec<u8>,
    clear: f32,
}

impl Figure {
    fn stamp(&self, image: &mut [u8], width: usize) {
        let height = image.len() / 3 / width;
        for (index, [r, g, b, a]) in self.rgba.as_chunks::<4>().0.iter().enumerate() {
            let x = usize::try_from(self.at[0] + (index % self.side) as i64);
            let y = usize::try_from(self.at[1] + (index / self.side) as i64);
            let (Ok(x), Ok(y)) = (x, y) else {
                continue;
            };
            if x < width && y < height {
                let part = f32::from(*a) / 255.0 * self.clear;
                let pixel = &mut image[(y * width + x) * 3..][..3];
                for (under, over) in pixel.iter_mut().zip([r, g, b]) {
                    let (low, high) = (f32::from(*under), f32::from(*over));
                    *under = (low + (high - low) * part).round() as u8;
                }
            }
        }
    }
}

struct Drawn {
    pixels: Vec<u8>,
    figures: Vec<Figure>,
    tile: SurfaceTile,
}

struct TileCache<'a> {
    textures: &'a BlockTextures,
    clips: Mutex<HashMap<Arc<str>, Option<Arc<ActorClip>>>>,
    atlas: &'a AtlasImage,
    mapping: AtlasMapping,
    pixels: Cow<'a, [u8]>,
    level: u32,
    scale: u32,
    time: f32,
}

impl<'a> TileCache<'a> {
    fn new(textures: &'a BlockTextures, scale: u32, time: f32, animate: bool) -> Self {
        let atlas = &textures.atlas;
        let level = (atlas.tile_size / scale.max(1)).max(1).ilog2();
        let level = level.min(atlas.mip_levels.len().saturating_sub(1) as u32);
        let pixels = atlas.mip_levels.get(level as usize);
        let pixels = pixels.map_or(&[][..], Vec::as_slice);
        Self {
            textures,
            clips: Mutex::default(),
            mapping: atlas.mapping(),
            pixels: if animate && level == 0 {
                Cow::Owned(atlas.animated_pixels(pixels, time, true))
            } else {
                Cow::Borrowed(pixels)
            },
            atlas,
            level,
            scale,
            time,
        }
    }

    fn clip(&self, look: &Arc<str>) -> Option<Arc<ActorClip>> {
        let mut clips = self.clips.lock().unwrap_or_else(PoisonError::into_inner);
        let bake = || self.textures.mob_clip(look, Motion::Still).map(Arc::new);
        clips.entry(look.clone()).or_insert_with(bake).clone()
    }

    fn figure(&self, tile: &SurfaceTile, mob: &Mob) -> Option<Figure> {
        let [x, y, z] = mob.at;
        let inside = |part: f32| (0.0..tile.size as f32).contains(&part);
        if !inside(x) || !inside(z) {
            return None;
        }
        let column = &tile.columns[z as usize * tile.size + x as usize];
        let below = column.height - y.floor() as i32;
        let clear = if below <= 0 {
            1.0
        } else if below <= column.depth {
            SHALLOW_WATER * WATER_CLARITY.powi(below - 1)
        } else {
            return None;
        };
        let clip = self.clip(&mob.look)?;
        let scale = self.scale as usize;
        let (side, rgba) = render_mob_from_above(self.atlas, &clip, mob.yaw, scale.max(MOB_SCALE));
        let at = [x, z].map(|part| (part * scale as f32).round() as i64 - side as i64 / 2);
        Some(Figure {
            at,
            side,
            rgba,
            clear,
        })
    }

    fn figures(&self, tile: &SurfaceTile) -> Vec<Figure> {
        let figures = tile.mobs.iter().map(|mob| self.figure(tile, mob));
        figures.flatten().collect()
    }

    fn texel(&self, tile: u16, at: [f32; 2]) -> [f32; 4] {
        let side = (self.mapping.tile_size >> self.level) as f32;
        let (x, y) = self.mapping.tile_origin(tile);
        let [x, y] = [(x, at[0]), (y, at[1])]
            .map(|(origin, part)| (origin >> self.level) as usize + (part * side) as usize);
        let index = y * (self.mapping.width >> self.level) as usize + x;
        let texel = self.pixels.as_chunks::<4>().0.get(index);
        texel.map_or([1.0, 0.0, 1.0, 1.0], |texel| {
            texel.map(|channel| f32::from(channel) / 255.0)
        })
    }

    fn top(&self, block: &VoxelBlock, at: [f32; 2]) -> [f32; 3] {
        if block.layer > 0 {
            return self
                .atlas
                .portal_color(at, 14 + usize::from(block.layer), self.time);
        }
        let tile = block.face_tiles[TOP];
        if tile == 0 {
            return block.color.map(|channel| f32::from(channel) / 255.0);
        }
        tinted(self.texel(tile, at), block.face_tint(TOP))
    }

    fn column(&self, column: &SurfaceColumn, at: [f32; 2]) -> [f32; 3] {
        let mut color = self.top(&column.ground, at);
        if let Some(floor) = &column.floor {
            let clear = SHALLOW_WATER * WATER_CLARITY.powi(column.depth - 1);
            color = mix(color, self.top(floor, at), clear);
        }
        if let Some(plant) = &column.plant {
            let texel = self.texel(plant.plant_tile, at);
            let bold = 1.0 + 0.2 * self.level as f32;
            let color_of_plant = tinted(texel, plant.tint);
            color = mix(color, color_of_plant, (texel[3] * bold).min(1.0));
        }
        color
    }
}

fn tinted(texel: [f32; 4], tint: [u8; 3]) -> [f32; 3] {
    std::array::from_fn(|i| texel[i] * f32::from(tint[i]) / 255.0)
}

fn mix(from: [f32; 3], to: [f32; 3], part: f32) -> [f32; 3] {
    std::array::from_fn(|i| from[i] + (to[i] - from[i]) * part)
}

fn render_surface_tile(tile: &SurfaceTile, cache: &TileCache) -> Vec<u8> {
    let scale = cache.scale as usize;
    let tile_px = tile.size * scale;
    let mut out = vec![0u8; tile_px * tile_px * 3];
    for (index, column) in tile.columns.iter().enumerate() {
        let (bx, bz) = (index % tile.size, index / tile.size);
        for (sy, sx) in (0..scale).flat_map(|sy| (0..scale).map(move |sx| (sy, sx))) {
            let at = [sx, sy].map(|part| (part as f32 + 0.5) / scale as f32);
            let color = cache.column(column, at);
            let pixel = ((bz * scale + sy) * tile_px + bx * scale + sx) * 3;
            out[pixel..pixel + 3]
                .copy_from_slice(&color.map(|channel| (channel * 255.0).round() as u8));
        }
    }
    out
}

fn shade_relief(image: &mut [u8], heights: &[i32], blocks: usize, scale: usize) {
    for (row, pixels) in image.chunks_exact_mut(blocks * scale * 3).enumerate() {
        let z = row / scale;
        for (column, pixel) in pixels.as_chunks_mut::<3>().0.iter_mut().enumerate() {
            let x = column / scale;
            let height = heights[z * blocks + x];
            let north = heights[z.saturating_sub(1) * blocks + x];
            let west = heights[z * blocks + x.saturating_sub(1)];
            let slope = (height - north).clamp(-4, 4) + (height - west).clamp(-4, 4);
            let altitude = 0.9 + 0.1 * ((height - 40) as f32 / 120.0).clamp(0.0, 1.0);
            let light = altitude * (1.0 + slope as f32 * RELIEF);
            *pixel = pixel.map(|channel| (f32::from(channel) * light).round() as u8);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use mcseedr_core::VoxelFluid;

    fn column(
        ground: VoxelBlock,
        plant: Option<VoxelBlock>,
        floor: Option<VoxelBlock>,
    ) -> SurfaceColumn {
        SurfaceColumn {
            ground,
            plant,
            floor,
            height: 64,
            depth: 1,
        }
    }

    #[test]
    fn export_defaults_use_core_paths() {
        assert_eq!(default_jars_dir(), mcseedr_core::cache::default_jars_dir());
        assert_eq!(default_export_dir(), mcseedr_core::cache::exports_dir());
    }

    #[test]
    fn update_result_text_is_plain_in_every_case() {
        let current = "0.1.0";
        let available = Ok(UpdateInfo {
            newer: true,
            latest_version: Some("0.2.0".to_string()),
            commit: None,
            url: "https://example.invalid".to_string(),
        });
        assert_eq!(
            update_result_text(current, &available),
            "Update available: 0.2.0. You have version 0.1.0."
        );
        let same = Ok(UpdateInfo {
            newer: false,
            latest_version: Some("0.1.0".to_string()),
            commit: None,
            url: "https://example.invalid".to_string(),
        });
        assert_eq!(
            update_result_text(current, &same),
            "Up to date. You have version 0.1.0."
        );
        let older = Ok(UpdateInfo {
            newer: false,
            latest_version: Some("0.1.0".to_string()),
            commit: None,
            url: "https://example.invalid".to_string(),
        });
        assert_eq!(
            update_result_text("0.2.0", &older),
            "Up to date. You have version 0.2.0, and the latest release is 0.1.0."
        );
        let commit = Ok(UpdateInfo {
            newer: false,
            latest_version: None,
            commit: Some("abc123".to_string()),
            url: "https://example.invalid".to_string(),
        });
        assert_eq!(
            update_result_text(current, &commit),
            "No release or tag is published yet. Latest main commit: abc123."
        );
        assert_eq!(
            update_result_text(current, &Err("rate limited".to_string())),
            "Could not check for updates. You may be offline, or GitHub did not answer."
        );
    }

    fn tile(size: usize, columns: Vec<SurfaceColumn>) -> SurfaceTile {
        SurfaceTile {
            size,
            mobs: Vec::new(),
            columns,
        }
    }

    fn textured(textures: &BlockTextures, name: &str) -> VoxelBlock {
        let look = textures.appearance(name);
        VoxelBlock {
            face_tiles: look.face_tiles,
            plant_tile: look.plant_tile,
            ..VoxelBlock::untextured([120, 90, 60], true, true, VoxelFluid::None)
        }
    }

    fn draw(tile: &SurfaceTile, textures: &BlockTextures, scale: u32) -> Vec<[u8; 3]> {
        let cache = TileCache::new(textures, scale, 0.0, false);
        let pixels = render_surface_tile(tile, &cache);
        pixels.as_chunks::<3>().0.to_vec()
    }

    #[test]
    fn biome_tint_colors_the_top_texels() {
        let Some(textures) = BlockTextures::load() else {
            return;
        };
        let grass = |tint: [u8; 3]| VoxelBlock {
            tint,
            tinted: 1 << TOP,
            ..textured(&textures, "grass_block")
        };
        let show = |tint| {
            draw(
                &tile(1, vec![column(grass(tint), None, None)]),
                &textures,
                16,
            )
        };
        let (plains, desert) = (show([145, 189, 89]), show([191, 183, 85]));
        assert_ne!(plains, desert);
        assert!(plains.iter().any(|pixel| pixel[1] > pixel[0]));
        let small = draw(
            &tile(1, vec![column(grass([145, 189, 89]), None, None)]),
            &textures,
            1,
        );
        let mean = |channel: usize| {
            plains
                .iter()
                .map(|pixel| i32::from(pixel[channel]))
                .sum::<i32>()
                / 256
        };
        assert!((0..3).all(|i| (i32::from(small[0][i]) - mean(i)).abs() < 24));
    }

    #[test]
    fn top_down_export_draws_end_portals_and_gateways() {
        let Some(textures) = BlockTextures::load() else {
            return;
        };
        let show = |layer: u8| {
            let block = VoxelBlock {
                layer,
                ..VoxelBlock::untextured([12, 34, 56], false, false, VoxelFluid::None)
            };
            draw(&tile(1, vec![column(block, None, None)]), &textures, 16)
        };
        let (portal, gateway) = (show(1), show(2));
        assert_ne!(portal, gateway);
        assert!(portal.iter().any(|pixel| *pixel != portal[0]));
    }

    #[test]
    fn colors_align_to_columns() {
        let Some(textures) = BlockTextures::load() else {
            return;
        };
        let colors = [[200, 0, 0], [0, 200, 0], [0, 0, 200], [200, 200, 0]];
        let columns = colors
            .map(|color| VoxelBlock::untextured(color, true, true, VoxelFluid::None))
            .map(|block| column(block, None, None));
        let pixels = draw(&tile(2, columns.into()), &textures, 2);
        assert_eq!([pixels[0], pixels[2], pixels[8], pixels[10]], colors);
    }

    #[test]
    fn water_hides_its_floor_with_depth_and_plants_cover_the_ground() {
        let Some(textures) = BlockTextures::load() else {
            return;
        };
        let water = VoxelBlock::untextured([50, 100, 220], false, false, VoxelFluid::Water);
        let sand = VoxelBlock::untextured([219, 207, 163], true, true, VoxelFluid::None);
        let flooded = |depth: i32| SurfaceColumn {
            depth,
            ..column(water, None, Some(sand))
        };
        let bush = textured(&textures, "dead_bush");
        let columns = vec![
            flooded(1),
            flooded(20),
            column(sand, Some(bush), None),
            column(sand, None, None),
        ];
        let pixels = draw(&tile(2, columns), &textures, 16);
        let (shallow, deep) = (pixels[0], pixels[16]);
        assert!(shallow[0] > deep[0] && deep[0] >= 50 && deep[0] < 60);
        let at = |x: usize, y: usize| pixels[(16 + y) * 32 + x];
        assert_eq!(at(20, 4), [219, 207, 163]);
        assert!((0..256).any(|i| at(i % 16, i / 16) != at(20, 4)));
    }

    #[test]
    fn textured_ground_uses_nearest_atlas_texels() {
        let Some(textures) = BlockTextures::load() else {
            return;
        };
        let cactus = textured(&textures, "cactus");
        let Some(top) = Some(cactus.face_tiles[TOP]).filter(|top| *top != 0) else {
            return;
        };
        let pixels = draw(&tile(1, vec![column(cactus, None, None)]), &textures, 16);
        let (x, y) = textures.atlas.mapping().tile_origin(top);
        let row = textures.atlas.width as usize;
        let texels = textures.atlas.mip_levels[0].as_chunks::<4>().0;
        for (index, pixel) in pixels.iter().enumerate() {
            let [r, g, b, _] = texels[(y as usize + index / 16) * row + x as usize + index % 16];
            assert_eq!(*pixel, [r, g, b]);
        }
        let distinct: std::collections::HashSet<_> = pixels.iter().collect();
        assert!(distinct.len() > 4, "cactus tile should contain detail");
    }

    #[test]
    fn relief_lights_rising_slopes_and_darkens_falling_ones() {
        let mut image = vec![100u8; 3 * 3 * 3];
        shade_relief(&mut image, &[64, 66, 64, 64, 66, 64, 64, 66, 64], 3, 1);
        let [flat, rise, fall] = [image[9], image[12], image[15]];
        assert!(rise > flat && flat > fall);
    }

    #[test]
    fn scale_and_tile_choices_are_sensible() {
        assert_eq!(auto_scale(4), 16);
        assert_eq!(auto_scale(16), 16);
        assert_eq!(auto_scale(32), 8);
        assert_eq!(auto_scale(256), 1);
        assert_eq!(choose_tile_chunks(4), 4);
        assert_eq!(choose_tile_chunks(16), 8);
        assert_eq!(choose_tile_chunks(256), 8);
        assert_eq!(sanitize_seed("dasboot"), "dasboot");
        assert_eq!(sanitize_seed("hello world!"), "hello_world");
        assert_eq!(sanitize_version("26.3"), "26.3");
    }

    #[test]
    fn jar_file_ready_checks_zip_archive() {
        let dir = std::env::temp_dir().join(format!("mcseedr-jar-ready-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let missing = dir.join("missing.jar");
        assert!(!jar_file_ready(&missing));
        let empty = dir.join("empty.jar");
        fs::write(&empty, b"").unwrap();
        assert!(!jar_file_ready(&empty));
        let garbage = dir.join("garbage.jar");
        fs::write(&garbage, b"not a jar archive at all, just some bytes").unwrap();
        assert!(!jar_file_ready(&garbage));
        let valid = dir.join("valid.jar");
        let file = File::create(&valid).unwrap();
        let mut writer = zip::ZipWriter::new(file);
        writer
            .start_file(
                "META-INF/MANIFEST.MF",
                zip::write::SimpleFileOptions::default(),
            )
            .unwrap();
        writer
            .write_all(
                b"Manifest-Version: 1.0
",
            )
            .unwrap();
        writer.finish().unwrap();
        assert!(jar_file_ready(&valid));
        assert!(stored_jar_ready(&valid, "1.19"));
        let named = dir.join("named.jar");
        let mut writer = zip::ZipWriter::new(File::create(&named).unwrap());
        writer
            .start_file("version.json", zip::write::SimpleFileOptions::default())
            .unwrap();
        writer.write_all(b"{\"id\": \"1.19.4\"}").unwrap();
        writer.finish().unwrap();
        assert!(stored_jar_ready(&named, "1.19.4"));
        assert!(!stored_jar_ready(&named, "1.19"));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn ensure_jars_reports_missing_and_broken_jars_plainly() {
        let dir = std::env::temp_dir().join(format!("mcseedr-ensure-jars-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let config = ExportConfig {
            version: "1.20".to_string(),
            jars_dir: Some(dir.clone()),
            allow_download: false,
            ..Default::default()
        };
        let mut progress = |_: ExportProgress| {};
        let missing = ensure_jars("1.20", &config, &mut progress)
            .unwrap_err()
            .to_string();
        assert!(missing.contains("official 1.20 server jar is missing"));
        assert!(missing.contains("official 1.20 client jar is missing"));
        assert!(missing.contains("downloads are disabled"));
        let version_dir = dir.join("1.20");
        fs::create_dir_all(&version_dir).unwrap();
        fs::write(version_dir.join("server-1.20.jar"), b"broken").unwrap();
        let broken = ensure_jars("1.20", &config, &mut progress)
            .unwrap_err()
            .to_string();
        assert!(broken.contains("server jar"));
        assert!(broken.contains("broken, incomplete or from another version"));
        let explicit = ExportConfig {
            server_jar: Some(version_dir.join("custom.jar")),
            ..config
        };
        let supplied = ensure_jars("1.20", &explicit, &mut progress)
            .unwrap_err()
            .to_string();
        assert!(supplied.contains("supplied server jar"));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn top_down_export_draws_mobs_that_can_be_seen_from_above() {
        let Some(textures) = BlockTextures::load() else {
            return;
        };
        let sand = VoxelBlock::untextured([219, 207, 163], true, true, VoxelFluid::None);
        let mut scene = tile(3, vec![column(sand, None, None); 9]);
        let cow = |y: f32| Mob {
            look: "cow".into(),
            at: [1.5, y, 1.5],
            yaw: 0.0,
        };
        scene.mobs = vec![cow(65.0), cow(20.0)];
        let cache = TileCache::new(&textures, 16, 0.0, false);
        let figures = cache.figures(&scene);
        assert_eq!(figures.len(), 1);
        let mut pixels = render_surface_tile(&scene, &cache);
        figures[0].stamp(&mut pixels, 48);
        let changed = |x: usize, y: usize| pixels[(y * 48 + x) * 3..][..3] != [219, 207, 163];
        assert!(changed(24, 24) && !changed(2, 2) && !changed(8, 24));
        let long = (0..48).filter(|y| changed(24, *y)).count();
        let wide = (0..48).filter(|x| changed(*x, 24)).count();
        assert!(long > wide + 6 && long > 24 && wide > 10, "{long} {wide}");
    }
}
