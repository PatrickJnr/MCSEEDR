mod structures;
pub use structures::{BatchStructureRow, structure_rows_for_saved_seed, structure_rows_json};

use anyhow::{Context, Result, anyhow, bail};
use chunker_data::McVersion;
use mcseedr_core::cache::{default_jars_dir as core_jars_dir, exports_dir as core_export_dir};
use mcseedr_core::{
    Aspect, CapabilityLevel, DetailTexture, Dimension, Edition, Seed, VersionEntry, VoxelBlock,
    VoxelFluid, default_cache_dir, find, for_edition, manifest_id,
};
use mcseedr_cubiomes::{CubiomesGenerator, GenFlags, GridPos, biome_color, shaded_relief_color};
use mcseedr_java::{BlockTextures, Java263Data, SurfaceTile};
use png::{BitDepth, ColorType, Compression, Encoder};
use serde_json::Value;
use sha1::{Digest, Sha1};
use std::collections::VecDeque;
use std::fs::{self, File};
use std::io::{BufWriter, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, mpsc};
use std::thread;
use std::time::{Duration, Instant};

const MANIFEST_URL: &str = "https://piston-meta.mojang.com/mc/game/version_manifest_v2.json";
const MAX_CHUNKSIZE: u32 = 512;
const MAX_IMAGE_DIM: u32 = 16384;
const MAX_IMAGE_PIXELS: u64 = 100_000_000;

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
    let server_ready = jar_file_ready(&server_path);
    let client_ready = jar_file_ready(&client_path);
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

fn format_missing_jar(version_id: &str, label: &str, path: &Path, explicit: bool) -> String {
    if explicit {
        return format!(
            "the supplied {label} for {version_id} at {} is missing or not a valid jar",
            path.display()
        );
    }
    if path.exists() {
        format!(
            "the official {version_id} {label} at {} is broken or incomplete; delete it to redownload",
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
        let missing = wanted.iter().any(|(_, path, _)| !jar_file_ready(path));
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
            if jar_file_ready(path) {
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
    let tile_cache = Arc::new(TileCache::new_at(&textures, config.time, config.animate));
    let queue = Arc::new(Mutex::new(VecDeque::new()));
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
    let (tx, rx) = mpsc::sync_channel::<(i64, i64, Result<Vec<u8>, String>)>(
        worker_count.saturating_mul(2).max(1),
    );
    let cancelled = std::sync::atomic::AtomicBool::new(false);
    let mut first_error: Option<String> = None;
    let mut done_tiles = 0u64;
    let dimension = config.dimension;
    thread::scope(|scope| {
        let mut handles = Vec::with_capacity(worker_count);
        for _ in 0..worker_count {
            let queue = queue.clone();
            let tx = tx.clone();
            let data = data.clone();
            let tile_cache = tile_cache.clone();
            let cancelled = &cancelled;
            handles.push(scope.spawn(move || {
                let generator = match data.generator(seed, dimension) {
                    Ok(generator) => generator,
                    Err(err) => {
                        let message = format!("{err:#}");
                        cancelled.store(true, std::sync::atomic::Ordering::Relaxed);
                        let mut jobs = queue.lock().expect("export queue lock");
                        while let Some((base_cx, base_cz)) = jobs.pop_front() {
                            let _ = tx.send((base_cx, base_cz, Err(message.clone())));
                        }
                        return;
                    }
                };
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
                        .map(|tile| render_surface_tile_with_cache(&tile, &tile_cache, scale))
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
                Ok(pixels) => {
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

pub fn write_png(path: &Path, width: u32, height: u32, rgb: &[u8]) -> Result<()> {
    let name = path
        .file_name()
        .map(|value| value.to_string_lossy().to_string())
        .unwrap_or_else(|| "image.png".to_string());
    let tmp = path.with_file_name(format!("{name}.tmp"));
    let outcome: Result<()> = (|| {
        let file = File::create(&tmp).with_context(|| format!("creating {}", tmp.display()))?;
        let mut encoder = Encoder::new(BufWriter::new(file), width, height);
        encoder.set_color(ColorType::Rgb);
        encoder.set_depth(BitDepth::Eight);
        encoder.set_compression(Compression::Fast);
        let mut writer = encoder
            .write_header()
            .with_context(|| format!("writing PNG header for {}", tmp.display()))?;
        writer
            .write_image_data(rgb)
            .with_context(|| format!("writing PNG pixels to {}", tmp.display()))?;
        Ok(())
    })();
    if let Err(err) = outcome {
        let _ = fs::remove_file(&tmp);
        return Err(err);
    }
    if let Err(err) = mcseedr_core::paths::replace_file(&tmp, path) {
        let _ = fs::remove_file(&tmp);
        return Err(err).with_context(|| format!("moving {} into place", path.display()));
    }
    Ok(())
}

const PORTAL_COLORS: [[f32; 3]; 16] = [
    [0.022087, 0.098399, 0.110818],
    [0.011892, 0.095924, 0.089485],
    [0.027636, 0.101689, 0.100326],
    [0.046564, 0.109883, 0.114838],
    [0.064901, 0.117696, 0.097189],
    [0.063761, 0.086895, 0.123646],
    [0.084817, 0.111994, 0.166380],
    [0.097489, 0.154120, 0.091064],
    [0.106152, 0.131144, 0.195191],
    [0.097721, 0.110188, 0.187229],
    [0.133516, 0.138278, 0.148582],
    [0.070006, 0.243332, 0.235792],
    [0.196766, 0.142899, 0.214696],
    [0.047281, 0.315338, 0.321970],
    [0.204675, 0.390010, 0.302066],
    [0.080955, 0.314821, 0.661491],
];

struct TileCache {
    atlas: Vec<u8>,
    atlas_width: usize,
    atlas_height: usize,
    cell_size: usize,
    tile_cols: usize,
    pad: usize,
    layer_tiles: [u16; 4],
    end_sky: Option<DetailTexture>,
    fx: Option<DetailTexture>,
}

impl TileCache {
    fn new(textures: &BlockTextures) -> Self {
        Self::new_at(textures, 0.0, false)
    }

    fn new_at(textures: &BlockTextures, time: f32, animate: bool) -> Self {
        let base = textures
            .atlas
            .mip_levels
            .first()
            .cloned()
            .unwrap_or_default();
        let atlas = if animate {
            textures.atlas.animated_pixels(&base, time, animate)
        } else {
            base
        };
        let atlas_width = textures.atlas.width as usize;
        let atlas_height = textures.atlas.height as usize;
        let cell_size = textures.atlas.cell_size.max(1) as usize;
        let pad = textures.atlas.pad as usize;
        Self {
            atlas,
            atlas_width,
            atlas_height,
            cell_size,
            tile_cols: textures.atlas.tile_cols as usize,
            pad,
            layer_tiles: textures.atlas.layer_tiles,
            end_sky: textures.atlas.end_sky.clone(),
            fx: textures.atlas.fx.clone(),
        }
    }

    fn texel(&self, scale: u32, sx: u32, sy: u32) -> (usize, usize) {
        let tx = ((sx as u64 * 16) / scale.max(1) as u64).min(15) as usize;
        let ty = ((sy as u64 * 16) / scale.max(1) as u64).min(15) as usize;
        (tx, ty)
    }

    fn atlas_rgba(&self, tile: u16, tx: usize, ty: usize) -> ([u8; 3], u8) {
        let cols = self.tile_cols.max(1);
        let col = tile as usize % cols;
        let row = tile as usize / cols;
        let ax = col * self.cell_size + self.pad + tx;
        let ay = row * self.cell_size + self.pad + ty;
        if ax >= self.atlas_width || ay >= self.atlas_height {
            return ([255, 0, 255], 255);
        }
        let idx = (ay * self.atlas_width + ax) * 4;
        if idx + 3 >= self.atlas.len() {
            return ([255, 0, 255], 255);
        }
        (
            [self.atlas[idx], self.atlas[idx + 1], self.atlas[idx + 2]],
            self.atlas[idx + 3],
        )
    }

    fn detail_sample(texture: Option<&DetailTexture>, u: f32, v: f32) -> Option<[f32; 3]> {
        let texture = texture?;
        let width = texture.width as usize;
        let height = texture.height as usize;
        if width == 0 || height == 0 || texture.rgba.len() < width * height * 4 {
            return None;
        }
        let x = (u.rem_euclid(1.0) * width as f32).floor() as usize % width;
        let y = (v.rem_euclid(1.0) * height as f32).floor() as usize % height;
        let offset = (y * width + x) * 4;
        Some([
            texture.rgba[offset] as f32 / 255.0,
            texture.rgba[offset + 1] as f32 / 255.0,
            texture.rgba[offset + 2] as f32 / 255.0,
        ])
    }

    fn portal_top(&self, scale: u32, sx: u32, sy: u32) -> Option<[u8; 3]> {
        let (tx, ty) = self.texel(scale, sx, sy);
        let u = (tx as f32 + 0.5) / 16.0;
        let v = 1.0 - (ty as f32 + 0.5) / 16.0;
        let sky = Self::detail_sample(self.end_sky.as_ref(), u, v)?;
        let mut color = [
            sky[0] * PORTAL_COLORS[0][0],
            sky[1] * PORTAL_COLORS[0][1],
            sky[2] * PORTAL_COLORS[0][2],
        ];
        let s = u * 0.5 + 0.25;
        let t = v * 0.5 + 0.25;
        for (index, palette) in PORTAL_COLORS.iter().enumerate() {
            let layer = (index + 1) as f32;
            let tx_layer = s + 17.0 / layer;
            let ty_layer = t + (2.0 + layer / 1.5) * 3.0;
            let angle = ((layer * layer * 4321.0 + layer * 9.0) * 2.0).to_radians();
            let scale_layer = (4.5 - layer / 4.0) * 2.0;
            let (sin, cos) = angle.sin_cos();
            let uv = [
                (scale_layer * (tx_layer * cos - ty_layer * sin)).rem_euclid(1.0),
                (scale_layer * (tx_layer * sin + ty_layer * cos)).rem_euclid(1.0),
            ];
            let tex = Self::detail_sample(self.fx.as_ref(), uv[0], uv[1])?;
            color[0] += tex[0] * palette[0];
            color[1] += tex[1] * palette[1];
            color[2] += tex[2] * palette[2];
        }
        Some([
            (color[0].clamp(0.0, 1.0) * 255.0).round() as u8,
            (color[1].clamp(0.0, 1.0) * 255.0).round() as u8,
            (color[2].clamp(0.0, 1.0) * 255.0).round() as u8,
        ])
    }

    fn gateway_top(&self, scale: u32, sx: u32, sy: u32) -> Option<[u8; 3]> {
        let tile = self.layer_tiles[0];
        if tile == 0 {
            return None;
        }
        let (tx, ty) = self.texel(scale, sx, sy);
        let (rgb, _) = self.atlas_rgba(tile, tx, ty);
        Some([
            (rgb[0] as f32 * 0.55 * 1.2).round().clamp(0.0, 255.0) as u8,
            (rgb[1] as f32 * 0.3 * 1.2).round().clamp(0.0, 255.0) as u8,
            (rgb[2] as f32 * 0.95 * 1.2).round().clamp(0.0, 255.0) as u8,
        ])
    }

    fn sample_ground(&self, tile: u16, scale: u32, sx: u32, sy: u32) -> [u8; 3] {
        if tile == 0 {
            return [255, 255, 255];
        }
        let (tx, ty) = self.texel(scale, sx, sy);
        self.atlas_rgba(tile, tx, ty).0
    }

    fn sample_plant(&self, tile: u16, scale: u32, sx: u32, sy: u32) -> Option<([u8; 3], f32)> {
        if tile == 0 {
            return None;
        }
        let (tx, ty) = self.texel(scale, sx, sy);
        let (rgb, alpha) = self.atlas_rgba(tile, tx, ty);
        if alpha < 16 {
            None
        } else {
            let boost = if scale <= 2 {
                1.6
            } else if scale <= 4 {
                1.3
            } else {
                1.0
            };
            Some((rgb, (alpha as f32 / 255.0 * boost).min(1.0)))
        }
    }
}

fn apply_tint(rgb: [u8; 3], tint: [u8; 3]) -> [u8; 3] {
    [
        ((rgb[0] as u32 * tint[0] as u32 + 127) / 255) as u8,
        ((rgb[1] as u32 * tint[1] as u32 + 127) / 255) as u8,
        ((rgb[2] as u32 * tint[2] as u32 + 127) / 255) as u8,
    ]
}

fn sample_block_top(
    block: &VoxelBlock,
    cache: &TileCache,
    scale: u32,
    sx: u32,
    sy: u32,
) -> [u8; 3] {
    if block.layer == 1
        && let Some(rgb) = cache.portal_top(scale, sx, sy)
    {
        return rgb;
    }
    if block.layer == 2
        && let Some(rgb) = cache.gateway_top(scale, sx, sy)
    {
        return rgb;
    }
    let tile = block.face_tiles[2];
    if tile != 0 {
        apply_tint(cache.sample_ground(tile, scale, sx, sy), block.top_tint)
    } else {
        block.color
    }
}

pub fn render_surface_tile(tile: &SurfaceTile, textures: &BlockTextures, scale: u32) -> Vec<u8> {
    let cache = TileCache::new(textures);
    render_surface_tile_with_cache(tile, &cache, scale)
}

fn render_surface_tile_with_cache(tile: &SurfaceTile, cache: &TileCache, scale: u32) -> Vec<u8> {
    let scale_usize = scale as usize;
    let tile_px = tile.size * scale_usize;
    let mut out = vec![0u8; tile_px * tile_px * 3];
    for bz in 0..tile.size {
        for bx in 0..tile.size {
            let column = &tile.columns[bz * tile.size + bx];
            let shade = 0.88 + 0.12 * (((column.height - 40) as f32) / 120.0).clamp(0.0, 1.0);
            for sy in 0..scale {
                for sx in 0..scale {
                    let mut rgb = if column.ground.fluid == VoxelFluid::Water {
                        let floor = column
                            .floor
                            .as_ref()
                            .map(|block| sample_block_top(block, cache, scale, sx, sy))
                            .unwrap_or([24, 42, 78]);
                        let water = sample_block_top(&column.ground, cache, scale, sx, sy);
                        let alpha = 176.0 / 255.0;
                        [
                            (floor[0] as f32 * (1.0 - alpha) + water[0] as f32 * alpha)
                                .round()
                                .clamp(0.0, 255.0) as u8,
                            (floor[1] as f32 * (1.0 - alpha) + water[1] as f32 * alpha)
                                .round()
                                .clamp(0.0, 255.0) as u8,
                            (floor[2] as f32 * (1.0 - alpha) + water[2] as f32 * alpha)
                                .round()
                                .clamp(0.0, 255.0) as u8,
                        ]
                    } else {
                        sample_block_top(&column.ground, cache, scale, sx, sy)
                    };
                    rgb = [
                        (rgb[0] as f32 * shade).round().clamp(0.0, 255.0) as u8,
                        (rgb[1] as f32 * shade).round().clamp(0.0, 255.0) as u8,
                        (rgb[2] as f32 * shade).round().clamp(0.0, 255.0) as u8,
                    ];
                    if let Some(plant) = column.plant
                        && let Some((plant_rgb, plant_alpha)) =
                            cache.sample_plant(plant.plant_tile, scale, sx, sy)
                    {
                        let plant_rgb = apply_tint(plant_rgb, plant.tint);
                        rgb = [
                            (rgb[0] as f32 * (1.0 - plant_alpha)
                                + plant_rgb[0] as f32 * plant_alpha)
                                .round()
                                .clamp(0.0, 255.0) as u8,
                            (rgb[1] as f32 * (1.0 - plant_alpha)
                                + plant_rgb[1] as f32 * plant_alpha)
                                .round()
                                .clamp(0.0, 255.0) as u8,
                            (rgb[2] as f32 * (1.0 - plant_alpha)
                                + plant_rgb[2] as f32 * plant_alpha)
                                .round()
                                .clamp(0.0, 255.0) as u8,
                        ];
                    }
                    let px = bx * scale_usize + sx as usize;
                    let py = bz * scale_usize + sy as usize;
                    let idx = (py * tile_px + px) * 3;
                    out[idx..idx + 3].copy_from_slice(&rgb);
                }
            }
        }
    }
    for entity in &tile.entities {
        let px = ((entity.x - tile.base_block_x as f32) * scale as f32).floor() as i32;
        let py = ((entity.z - tile.base_block_z as f32) * scale as f32).floor() as i32;
        let radius = ((scale as f32 * 0.35).round() as i32).max(1);
        let color = entity_marker_color(&entity.kind);
        for dy in -radius..=radius {
            for dx in -radius..=radius {
                let x = px + dx;
                let y = py + dy;
                if x < 0 || y < 0 || x >= tile_px as i32 || y >= tile_px as i32 {
                    continue;
                }
                let index = (y as usize * tile_px + x as usize) * 3;
                out[index..index + 3].copy_from_slice(&color);
            }
        }
    }
    out
}

fn entity_marker_color(kind: &str) -> [u8; 3] {
    match mcseedr_core::animation_class(kind) {
        mcseedr_core::AnimationClass::Walk => [232, 128, 64],
        mcseedr_core::AnimationClass::Humanoid => [230, 64, 64],
        mcseedr_core::AnimationClass::Swim => [64, 150, 235],
        mcseedr_core::AnimationClass::Fly => [240, 220, 80],
        mcseedr_core::AnimationClass::Sit => [80, 200, 120],
        mcseedr_core::AnimationClass::Hop => [190, 120, 240],
        mcseedr_core::AnimationClass::Crawl => [140, 90, 60],
        mcseedr_core::AnimationClass::Float => [80, 220, 220],
        mcseedr_core::AnimationClass::Idle => [220, 220, 220],
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use mcseedr_java::SurfaceColumn;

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

    #[test]
    fn biome_tint_multiplies_export_texels() {
        assert_eq!(apply_tint([200, 100, 50], [255, 255, 255]), [200, 100, 50]);
        assert_eq!(apply_tint([200, 100, 50], [128, 160, 200]), [100, 63, 39]);
        let Some(textures) = BlockTextures::load() else {
            return;
        };
        let grass = textures.appearance("grass_block");
        if grass.face_tiles[2] == 0 {
            return;
        }
        let make = |tint: [u8; 3]| VoxelBlock {
            color: [110, 170, 70],
            air: false,
            opaque: true,
            full_cube: true,
            fluid: VoxelFluid::None,
            face_tiles: grass.face_tiles,
            plant_tile: 0,
            tint: [255, 255, 255],
            top_tint: tint,
            cactus: false,
            model_id: 0,
            waterlogged: false,
            emission: 0,
            fluid_tile: 0,
            layer: 0,
            tint_kind: 0,
        };
        let plains = SurfaceTile {
            base_block_x: 0,
            base_block_z: 0,
            size: 1,
            entities: Vec::new(),
            columns: vec![column(make([145, 189, 89]), None, None)],
        };
        let desert = SurfaceTile {
            base_block_x: 0,
            base_block_z: 0,
            size: 1,
            entities: Vec::new(),
            columns: vec![column(make([191, 183, 85]), None, None)],
        };
        let plains_pixels = render_surface_tile(&plains, &textures, 16);
        let desert_pixels = render_surface_tile(&desert, &textures, 16);
        assert_ne!(plains_pixels, desert_pixels);
        assert!(
            plains_pixels
                .as_chunks::<3>()
                .0
                .iter()
                .any(|pixel| pixel[1] > pixel[0])
        );
    }

    #[test]
    fn top_down_export_draws_end_portal_and_gateway_fx() {
        let Some(textures) = BlockTextures::load() else {
            return;
        };
        let mut base = VoxelBlock::untextured([12, 34, 56], false, false, VoxelFluid::None);
        base.layer = 1;
        let portal = SurfaceTile {
            base_block_x: 0,
            base_block_z: 0,
            size: 1,
            entities: Vec::new(),
            columns: vec![column(base, None, None)],
        };
        base.layer = 2;
        let gateway = SurfaceTile {
            base_block_x: 0,
            base_block_z: 0,
            size: 1,
            entities: Vec::new(),
            columns: vec![column(base, None, None)],
        };
        let portal_pixels = render_surface_tile(&portal, &textures, 16);
        let gateway_pixels = render_surface_tile(&gateway, &textures, 16);
        assert_ne!(portal_pixels, gateway_pixels);
        assert!(
            portal_pixels
                .as_chunks::<3>()
                .0
                .iter()
                .any(|pixel| pixel[2] > pixel[0] + 15 || pixel[1] > pixel[0] + 15)
        );
        assert!(
            gateway_pixels
                .as_chunks::<3>()
                .0
                .iter()
                .any(|pixel| pixel[2] > pixel[0] + 20)
        );
    }

    #[test]
    fn fallback_colors_align_to_columns() {
        let textures = BlockTextures::load_from_client_jar(Path::new("missing.jar"));
        assert!(textures.is_none());
        let Some(real) = BlockTextures::load() else {
            return;
        };
        let red = VoxelBlock::untextured([200, 0, 0], true, true, VoxelFluid::None);
        let green = VoxelBlock::untextured([0, 200, 0], true, true, VoxelFluid::None);
        let blue = VoxelBlock::untextured([0, 0, 200], true, true, VoxelFluid::None);
        let yellow = VoxelBlock::untextured([200, 200, 0], true, true, VoxelFluid::None);
        let tile = SurfaceTile {
            base_block_x: 0,
            base_block_z: 0,
            size: 2,
            entities: Vec::new(),
            columns: vec![
                column(red, None, None),
                column(green, None, None),
                column(blue, None, None),
                column(yellow, None, None),
            ],
        };
        let pixels = render_surface_tile(&tile, &real, 2);
        let width = 4usize;
        let at = |x: usize, y: usize| {
            let idx = (y * width + x) * 3;
            [pixels[idx], pixels[idx + 1], pixels[idx + 2]]
        };
        let shade = 0.88 + 0.12 * ((64 - 40) as f32 / 120.0);
        let expected = |rgb: [u8; 3]| {
            [
                (rgb[0] as f32 * shade).round() as u8,
                (rgb[1] as f32 * shade).round() as u8,
                (rgb[2] as f32 * shade).round() as u8,
            ]
        };
        assert_eq!(at(0, 0), expected([200, 0, 0]));
        assert_eq!(at(2, 0), expected([0, 200, 0]));
        assert_eq!(at(0, 2), expected([0, 0, 200]));
        assert_eq!(at(2, 2), expected([200, 200, 0]));
    }

    #[test]
    fn water_blends_floor_and_plant_overlays() {
        let Some(textures) = BlockTextures::load() else {
            return;
        };
        let water_app = textures.appearance("water");
        let sand_app = textures.appearance("sand");
        let dead_bush = textures.appearance("dead_bush");
        let water = VoxelBlock {
            color: [52, 104, 220],
            air: false,
            opaque: false,
            full_cube: false,
            fluid: VoxelFluid::Water,
            face_tiles: water_app.face_tiles,
            plant_tile: 0,
            tint: [63, 118, 228],
            top_tint: [63, 118, 228],
            cactus: false,
            model_id: 0,
            waterlogged: false,
            emission: 0,
            fluid_tile: 0,
            layer: 0,
            tint_kind: 0,
        };
        let sand = VoxelBlock {
            color: [219, 207, 163],
            air: false,
            opaque: true,
            full_cube: true,
            fluid: VoxelFluid::None,
            face_tiles: sand_app.face_tiles,
            plant_tile: 0,
            tint: [255, 255, 255],
            top_tint: [255, 255, 255],
            cactus: false,
            model_id: 0,
            waterlogged: false,
            emission: 0,
            fluid_tile: 0,
            layer: 0,
            tint_kind: 0,
        };
        let plant = VoxelBlock {
            color: [120, 90, 60],
            air: false,
            opaque: false,
            full_cube: false,
            fluid: VoxelFluid::None,
            face_tiles: [0; 6],
            plant_tile: dead_bush.plant_tile,
            tint: [255, 255, 255],
            top_tint: [255, 255, 255],
            cactus: false,
            model_id: 0,
            waterlogged: false,
            emission: 0,
            fluid_tile: 0,
            layer: 0,
            tint_kind: 0,
        };
        let tile = SurfaceTile {
            base_block_x: 0,
            base_block_z: 0,
            size: 2,
            entities: Vec::new(),
            columns: vec![
                column(water, None, Some(sand)),
                column(sand, Some(plant), None),
                column(sand, None, None),
                column(water, None, Some(sand)),
            ],
        };
        let pixels = render_surface_tile(&tile, &textures, 16);
        let width = 32usize;
        let at = |x: usize, y: usize| {
            let idx = (y * width + x) * 3;
            [pixels[idx], pixels[idx + 1], pixels[idx + 2]]
        };
        let water_pixel = at(8, 8);
        let sand_pixel = at(24, 8);
        assert_ne!(water_pixel, sand_pixel);
        assert!(water_pixel[2] > water_pixel[0]);
        let mut plant_changed = false;
        for y in 16..32 {
            for x in 16..32 {
                if at(x, y) != sand_pixel {
                    plant_changed = true;
                }
            }
        }
        assert!(plant_changed);
    }

    #[test]
    fn textured_ground_uses_nearest_atlas_texels() {
        let Some(textures) = BlockTextures::load() else {
            return;
        };
        let cactus = textures.appearance("cactus");
        let tile = cactus.face_tiles[2];
        if tile == 0 {
            return;
        }
        let block = VoxelBlock {
            color: [90, 130, 45],
            air: false,
            opaque: true,
            full_cube: true,
            fluid: VoxelFluid::None,
            face_tiles: cactus.face_tiles,
            plant_tile: 0,
            tint: [255, 255, 255],
            top_tint: [255, 255, 255],
            cactus: true,
            model_id: 0,
            waterlogged: false,
            emission: 0,
            fluid_tile: 0,
            layer: 0,
            tint_kind: 0,
        };
        let tile_data = SurfaceTile {
            base_block_x: 0,
            base_block_z: 0,
            size: 1,
            entities: Vec::new(),
            columns: vec![SurfaceColumn {
                ground: block,
                plant: None,
                floor: None,
                height: 160,
            }],
        };
        let cache = TileCache::new(&textures);
        for scale in [8u32, 16u32] {
            let pixels = render_surface_tile(&tile_data, &textures, scale);
            let width = scale as usize;
            let mut distinct = std::collections::HashSet::new();
            for sy in 0..scale {
                for sx in 0..scale {
                    let tx = ((sx as u64 * 16) / scale as u64) as usize;
                    let ty = ((sy as u64 * 16) / scale as u64) as usize;
                    let expected = cache.atlas_rgba(tile, tx, ty).0;
                    let idx = ((sy as usize) * width + sx as usize) * 3;
                    let actual = [pixels[idx], pixels[idx + 1], pixels[idx + 2]];
                    assert_eq!(actual, expected, "scale {scale} pixel {sx},{sy}");
                    distinct.insert(expected);
                }
            }
            assert!(distinct.len() > 4, "cactus tile should contain detail");
        }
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
        assert!(broken.contains("broken or incomplete"));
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
    fn top_down_export_marks_entities_by_animation_class() {
        let Some(textures) = BlockTextures::load() else {
            return;
        };
        let grass = textures.appearance("grass_block");
        let ground = VoxelBlock {
            color: [145, 189, 89],
            air: false,
            opaque: true,
            full_cube: true,
            fluid: VoxelFluid::None,
            face_tiles: grass.face_tiles,
            plant_tile: 0,
            tint: [255, 255, 255],
            top_tint: [255, 255, 255],
            cactus: false,
            model_id: 0,
            waterlogged: false,
            emission: 0,
            fluid_tile: 0,
            layer: 0,
            tint_kind: 0,
        };
        let tile = SurfaceTile {
            base_block_x: 0,
            base_block_z: 0,
            size: 2,
            columns: vec![column(ground, None, None); 4],
            entities: vec![
                mcseedr_core::SimpleEntity {
                    kind: "cow".to_string(),
                    x: 0.5,
                    y: 64.0,
                    z: 0.5,
                    yaw: 0.0,
                    biome: 255,
                    collar: 255,
                    variant: 0,
                    marking: 0,
                    color: 0,
                    flags: 0,
                    strength: 0,
                    equipment: [0; 8],
                    held_items: [0; 2],
                    held_use: [0.0; 2],
                    held_charge: [0; 2],
                    carried: 0,
                    age: 0.0,
                },
                mcseedr_core::SimpleEntity {
                    kind: "zombie".to_string(),
                    x: 1.5,
                    y: 64.0,
                    z: 1.5,
                    yaw: 0.0,
                    biome: 255,
                    collar: 255,
                    variant: 0,
                    marking: 0,
                    color: 0,
                    flags: 0,
                    strength: 0,
                    equipment: [0; 8],
                    held_items: [0; 2],
                    held_use: [0.0; 2],
                    held_charge: [0; 2],
                    carried: 0,
                    age: 0.0,
                },
            ],
        };
        let pixels = render_surface_tile(&tile, &textures, 8);
        let at = |x: usize, y: usize| {
            let idx = (y * 16 + x) * 3;
            [pixels[idx], pixels[idx + 1], pixels[idx + 2]]
        };
        assert_eq!(at(4, 4), [232, 128, 64]);
        assert_eq!(at(12, 12), [230, 64, 64]);
        let empty = SurfaceTile {
            entities: Vec::new(),
            ..tile
        };
        let base = render_surface_tile(&empty, &textures, 8);
        assert_ne!(pixels, base);
    }

    #[test]
    fn tile_cache_animation_matches_core_at_same_time() {
        let Some(textures) = BlockTextures::load() else {
            return;
        };
        let base = textures
            .atlas
            .mip_levels
            .first()
            .cloned()
            .unwrap_or_default();
        let mut distinct = 0usize;
        let mut previous: Option<Vec<u8>> = None;
        for time in [0.0f32, 0.13, 0.47, 1.0] {
            let cache = TileCache::new_at(&textures, time, true);
            let expected = textures.atlas.animated_pixels(&base, time, true);
            assert_eq!(cache.atlas, expected);
            if previous.as_ref().is_some_and(|old| old != &expected) {
                distinct += 1;
            }
            previous = Some(expected);
        }
        assert!(distinct > 0);
    }
}
