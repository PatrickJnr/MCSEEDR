//! Locating the vanilla server jar for a version.
//!
//! Only the world generation settings of 1.18.2 and 1.19 are part of this crate, because the server jars
//! of these versions do not hold them. For every other version the crate reads the built-in data pack at
//! runtime from the server jar that already sits next to the world (vanilla, Paper, Purpur, ...), from a
//! local cache, or downloads the official jar from Mojang's servers.

use std::fs;
use std::io::{Cursor, Read};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use anyhow::{Context, Result, bail};
use serde_json::Value;
use sha1::{Digest, Sha1};

use crate::{Identifier, McVersion, PackSource};

const MANIFEST_URL: &str = "https://piston-meta.mojang.com/mc/game/version_manifest_v2.json";

pub fn generated_worldgen_bytes(version: McVersion) -> Option<&'static [u8]> {
    match version.release() {
        McVersion::V1_18_2 => Some(include_bytes!("../data/1.18.2/worldgen.zip").as_slice()),
        McVersion::V1_19 => Some(include_bytes!("../data/1.19/worldgen.zip").as_slice()),
        _ => None,
    }
}

/// The inner server jar (the one with `data/` and classes) loaded in memory.
pub struct ServerJar {
    pub version: McVersion,
    pub origin: String,
    bytes: Arc<[u8]>,
}

impl ServerJar {
    pub fn bytes(&self) -> &Arc<[u8]> {
        &self.bytes
    }

    /// The id of the snapshot in this jar, which is read with the rules of `version`. `None` for a
    /// release.
    pub fn snapshot(&self) -> Option<String> {
        let about = read_zip_entry(&self.bytes, "version.json")?;
        let about: Value = serde_json::from_slice(&about).ok()?;
        let id = about.get("id")?.as_str()?;
        (about.get("stable")? == &Value::Bool(false)).then(|| id.to_owned())
    }

    /// The blocks the game names in its language file. Entries that are not blocks have neither a
    /// loot table nor the name of a wall block, which shares the table of the standing one.
    pub fn block_names(&self) -> Result<Vec<Identifier>> {
        let zip = zip::ZipArchive::new(Cursor::new(&self.bytes[..]))?;
        let text = read_zip_entry(&self.bytes, "assets/minecraft/lang/en_us.json")
            .context("no language file in the server jar")?;
        let text: Value = serde_json::from_slice(&text)?;
        let names = text.as_object().context("bad language file")?.keys();
        let names = names.filter_map(|key| key.strip_prefix("block.minecraft."));
        let table = |name: &str| format!("data/minecraft/loot_table/blocks/{name}.json");
        Ok(names
            .filter(|name| !name.contains('.'))
            .filter(|name| name.contains("_wall_") || zip.index_for_name(&table(name)).is_some())
            .filter_map(|name| Identifier::parse(&format!("minecraft:{name}")))
            .collect())
    }

    /// The vanilla data pack (`data/` at the jar root).
    pub fn vanilla_pack(&self) -> Result<PackSource> {
        PackSource::zip_bytes(format!("vanilla ({})", self.origin), self.bytes.clone(), "")
    }

    pub fn generated_worldgen_pack(&self) -> Result<Option<PackSource>> {
        let Some(bytes) = generated_worldgen_bytes(self.version) else {
            return Ok(None);
        };
        let label = match self.version.release() {
            McVersion::V1_18_2 => "generated 1.18.2 worldgen tables",
            McVersion::V1_19 => "generated 1.19 worldgen tables",
            _ => return Ok(None),
        };
        Ok(Some(PackSource::zip_bytes(
            label,
            Arc::from(bytes),
            "",
        )?))
    }

    /// A built-in feature pack (`data/minecraft/datapacks/<name>/`), e.g. `trade_rebalance`.
    pub fn builtin_pack(&self, name: &str) -> Result<Option<PackSource>> {
        let base = self.vanilla_pack()?;
        let prefix = format!("data/minecraft/datapacks/{name}/");
        let pack = base.with_prefix(&prefix).context("prefix")?;
        let PackSource::Zip { index, .. } = &pack else {
            return Ok(None);
        };
        Ok((!index.is_empty()).then_some(pack))
    }
}

fn read_zip_entry(bytes: &[u8], name: &str) -> Option<Vec<u8>> {
    let mut zip = zip::ZipArchive::new(Cursor::new(bytes)).ok()?;
    let mut entry = zip.by_name(name).ok()?;
    let mut out = Vec::with_capacity(entry.size() as usize);
    entry.read_to_end(&mut out).ok()?;
    Some(out)
}

/// Accepts either an inner server jar or a bundler jar; returns the inner jar bytes if it
/// matches `version` or is a snapshot, which is read with the rules of `version`.
fn inner_jar_for(bytes: Vec<u8>, version: McVersion) -> Option<Vec<u8>> {
    let mut id = version.id().to_owned();
    if let Some(v) = read_zip_entry(&bytes, "version.json") {
        let json: Value = serde_json::from_slice(&v).ok()?;
        let found = json.get("id").and_then(Value::as_str)?;
        if json.get("stable") == Some(&Value::Bool(false)) {
            id = found.to_owned();
        }
        if found == id {
            // Bundler jars also have version.json; only accept jars that carry the data pack.
            let mut zip = zip::ZipArchive::new(Cursor::new(&bytes)).ok()?;
            if zip
                .by_name("data/minecraft/worldgen/noise_settings/overworld.json")
                .is_ok()
            {
                return Some(bytes);
            }
            let server_manifest = matches!(version.release(), McVersion::V1_18_2 | McVersion::V1_19)
                && zip.by_name("META-INF/MANIFEST.MF").ok().is_some_and(|mut entry| {
                    let mut text = String::new();
                    entry.read_to_string(&mut text).is_ok()
                        && text.contains("Main-Class: net.minecraft.server.Main")
                });
            if server_manifest {
                return Some(bytes);
            }
        }
    }
    let nested = format!("META-INF/versions/{id}/server-{id}.jar");
    read_zip_entry(&bytes, &nested).and_then(|inner| inner_jar_for(inner, version))
}

/// Candidate jar locations inside a server directory, most specific first.
fn candidates(server_dir: &Path, version: McVersion) -> Vec<PathBuf> {
    let v = version.id();
    let mut out = vec![
        server_dir
            .join("versions")
            .join(v)
            .join(format!("server-{v}.jar")),
        server_dir.join("cache").join(format!("mojang_{v}.jar")),
        server_dir
            .join("libraries/com/mojang/minecraft")
            .join(v)
            .join(format!("minecraft-server-{v}.jar")),
    ];
    if let Ok(entries) = fs::read_dir(server_dir) {
        let mut jars: Vec<PathBuf> = entries
            .flatten()
            .map(|e| e.path())
            .filter(|p| p.extension().is_some_and(|e| e == "jar"))
            .collect();
        jars.sort();
        out.extend(jars);
    }
    out
}

/// Finds the server jar: explicit path, server directory, cache, then download.
pub fn locate(
    version: McVersion,
    explicit: Option<&Path>,
    server_dir: Option<&Path>,
    cache_dir: &Path,
    allow_download: bool,
) -> Result<ServerJar> {
    if let Some(path) = explicit {
        let bytes = fs::read(path).with_context(|| format!("reading {}", path.display()))?;
        let inner = inner_jar_for(bytes, version)
            .with_context(|| format!("{} is not a Minecraft {version} server jar", path.display()))?;
        return Ok(ServerJar {
            version,
            origin: path.display().to_string(),
            bytes: inner.into(),
        });
    }
    let cached = cache_dir
        .join(version.id())
        .join(format!("server-{}.jar", version.id()));
    let mut search: Vec<PathBuf> = server_dir.map(|d| candidates(d, version)).unwrap_or_default();
    search.push(cached.clone());
    for path in search {
        if !path.is_file() {
            continue;
        }
        let Ok(bytes) = fs::read(&path) else { continue };
        if let Some(inner) = inner_jar_for(bytes, version) {
            tracing::info!("using server jar {}", path.display());
            return Ok(ServerJar {
                version,
                origin: path.display().to_string(),
                bytes: inner.into(),
            });
        }
    }
    if !allow_download {
        bail!(
            "no usable Minecraft {version} server jar in {}; run with downloads enabled or pass --server-jar",
            cache_dir.display()
        );
    }
    tracing::info!("downloading Minecraft {version} server jar from Mojang");
    let bundler = download_server_jar(version)?;
    let inner = inner_jar_for(bundler, version).context("downloaded jar has no inner server jar")?;
    if let Some(parent) = cached.parent() {
        fs::create_dir_all(parent)?;
    }
    fs::write(&cached, &inner)?;
    Ok(ServerJar {
        version,
        origin: cached.display().to_string(),
        bytes: inner.into(),
    })
}

fn http_get(url: &str) -> Result<Vec<u8>> {
    let resp = ureq::get(url).call().with_context(|| format!("GET {url}"))?;
    let mut bytes = Vec::new();
    resp.into_body().into_reader().read_to_end(&mut bytes)?;
    Ok(bytes)
}

fn download_server_jar(version: McVersion) -> Result<Vec<u8>> {
    let manifest_bytes = http_get(MANIFEST_URL).with_context(|| {
        "could not download the Mojang version manifest; check your internet connection"
    })?;
    let manifest: Value = serde_json::from_slice(&manifest_bytes)
        .context("parsing the Mojang version manifest")?;
    let entry = manifest["versions"]
        .as_array()
        .and_then(|v| v.iter().find(|e| e["id"] == version.id()))
        .with_context(|| format!("version {version} is not in the official Mojang manifest"))?;
    let meta_url = entry["url"].as_str().context("version manifest entry has no url")?;
    let meta_bytes = http_get(meta_url).with_context(|| {
        format!(
            "could not download metadata for Minecraft {version}; check your internet connection"
        )
    })?;
    let meta: Value = serde_json::from_slice(&meta_bytes)
        .with_context(|| format!("parsing metadata for Minecraft {version}"))?;
    let server = meta
        .get("downloads")
        .and_then(|downloads| downloads.get("server"))
        .ok_or_else(|| {
            anyhow::anyhow!("Mojang does not publish an official server jar for Minecraft {version}")
        })?;
    let url = server["url"].as_str().context("server download has no url")?;
    let jar = http_get(url).with_context(|| {
        format!(
            "could not download the Minecraft {version} server jar; check your internet connection"
        )
    })?;
    let digest: String = Sha1::digest(&jar).iter().map(|b| format!("{b:02x}")).collect();
    if Some(digest.as_str()) != server["sha1"].as_str() {
        bail!("downloaded Minecraft {version} server jar failed the SHA-1 check; try again");
    }
    Ok(jar)
}
