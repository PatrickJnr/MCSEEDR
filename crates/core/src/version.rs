use crate::Edition;
use serde::{Deserialize, Serialize};
use std::fmt;

pub const DEFAULT_JAVA_VERSION: &str = "26.3";
pub const ASPECT_COUNT: usize = 13;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum CapabilityLevel {
    Exact,
    Compatible,
    Approximate,
    Unsupported,
}

impl CapabilityLevel {
    pub const fn label(self) -> &'static str {
        match self {
            CapabilityLevel::Exact => "Exact",
            CapabilityLevel::Compatible => "Compatible",
            CapabilityLevel::Approximate => "Approximate",
            CapabilityLevel::Unsupported => "Unsupported",
        }
    }

    pub const fn is_supported(self) -> bool {
        !matches!(self, CapabilityLevel::Unsupported)
    }
}

impl fmt::Display for CapabilityLevel {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.label())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[repr(u8)]
pub enum Aspect {
    Biomes = 0,
    Terrain = 1,
    Heightmaps = 2,
    Caves = 3,
    Structures = 4,
    StructureViability = 5,
    Features = 6,
    Overworld = 7,
    Nether = 8,
    End = 9,
    SlimeChunks = 10,
    Spawn = 11,
    BlockRendering = 12,
}

pub const ALL_ASPECTS: [Aspect; ASPECT_COUNT] = [
    Aspect::Biomes,
    Aspect::Terrain,
    Aspect::Heightmaps,
    Aspect::Caves,
    Aspect::Structures,
    Aspect::StructureViability,
    Aspect::Features,
    Aspect::Overworld,
    Aspect::Nether,
    Aspect::End,
    Aspect::SlimeChunks,
    Aspect::Spawn,
    Aspect::BlockRendering,
];

impl Aspect {
    pub const fn index(self) -> usize {
        self as usize
    }

    pub const fn id(self) -> &'static str {
        match self {
            Aspect::Biomes => "biomes",
            Aspect::Terrain => "terrain",
            Aspect::Heightmaps => "heightmaps",
            Aspect::Caves => "caves",
            Aspect::Structures => "structures",
            Aspect::StructureViability => "structure_viability",
            Aspect::Features => "features",
            Aspect::Overworld => "overworld",
            Aspect::Nether => "nether",
            Aspect::End => "end",
            Aspect::SlimeChunks => "slime_chunks",
            Aspect::Spawn => "spawn",
            Aspect::BlockRendering => "block_rendering",
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            Aspect::Biomes => "Biomes",
            Aspect::Terrain => "Terrain",
            Aspect::Heightmaps => "Heightmaps",
            Aspect::Caves => "Caves",
            Aspect::Structures => "Structures",
            Aspect::StructureViability => "Structure viability",
            Aspect::Features => "Features",
            Aspect::Overworld => "Overworld",
            Aspect::Nether => "Nether",
            Aspect::End => "End",
            Aspect::SlimeChunks => "Slime chunks",
            Aspect::Spawn => "Spawn",
            Aspect::BlockRendering => "Block rendering",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct CapabilitySet {
    levels: [CapabilityLevel; ASPECT_COUNT],
}

impl CapabilitySet {
    pub const fn all(level: CapabilityLevel) -> Self {
        Self {
            levels: [level; ASPECT_COUNT],
        }
    }

    pub const fn with(mut self, aspect: Aspect, level: CapabilityLevel) -> Self {
        self.levels[aspect.index()] = level;
        self
    }

    pub const fn get(&self, aspect: Aspect) -> CapabilityLevel {
        self.levels[aspect.index()]
    }

    pub const fn levels(&self) -> &[CapabilityLevel; ASPECT_COUNT] {
        &self.levels
    }

    pub fn supports_terrain(&self) -> bool {
        self.get(Aspect::Terrain).is_supported()
    }
}

const fn unsupported_caps() -> CapabilitySet {
    CapabilitySet::all(CapabilityLevel::Unsupported)
}

const fn cubiomes_caps(nether: bool, end: bool, modern_viability: bool) -> CapabilitySet {
    let mut caps = CapabilitySet::all(CapabilityLevel::Unsupported)
        .with(Aspect::Biomes, CapabilityLevel::Compatible)
        .with(Aspect::Structures, CapabilityLevel::Compatible)
        .with(Aspect::Overworld, CapabilityLevel::Compatible)
        .with(Aspect::SlimeChunks, CapabilityLevel::Compatible)
        .with(Aspect::Spawn, CapabilityLevel::Approximate);
    caps = if modern_viability {
        caps.with(Aspect::StructureViability, CapabilityLevel::Approximate)
    } else {
        caps.with(Aspect::StructureViability, CapabilityLevel::Compatible)
    };
    if nether {
        caps = caps.with(Aspect::Nether, CapabilityLevel::Compatible);
    }
    if end {
        caps = caps.with(Aspect::End, CapabilityLevel::Compatible);
    }
    caps
}

const fn chunker_26_3_caps() -> CapabilitySet {
    CapabilitySet::all(CapabilityLevel::Unsupported)
        .with(Aspect::Biomes, CapabilityLevel::Exact)
        .with(Aspect::Terrain, CapabilityLevel::Compatible)
        .with(Aspect::Heightmaps, CapabilityLevel::Compatible)
        .with(Aspect::Caves, CapabilityLevel::Compatible)
        .with(Aspect::Overworld, CapabilityLevel::Compatible)
        .with(Aspect::Nether, CapabilityLevel::Compatible)
        .with(Aspect::End, CapabilityLevel::Compatible)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct VersionEntry {
    pub id: &'static str,
    pub edition: Edition,
    pub label: &'static str,
    pub backend: &'static str,
    pub backend_key: Option<&'static str>,
    pub notes: &'static str,
    pub capabilities: CapabilitySet,
}

impl VersionEntry {
    pub const fn capability(&self, aspect: Aspect) -> CapabilityLevel {
        self.capabilities.get(aspect)
    }

    pub fn is_supported(&self) -> bool {
        self.capabilities
            .levels()
            .iter()
            .any(|level| level.is_supported())
    }
}

const CUBIOMES_NOTE: &str = "Biome, structure, slime-chunk and rough spawn data only. No terrain, caves, features or block rendering.";

macro_rules! cubiomes {
    ($id:literal, $label:literal, $key:literal, $nether:literal, $end:literal, $modern:literal) => {
        VersionEntry {
            id: $id,
            edition: Edition::Java,
            label: $label,
            backend: "cubiomes",
            backend_key: Some($key),
            notes: CUBIOMES_NOTE,
            capabilities: cubiomes_caps($nether, $end, $modern),
        }
    };
}

macro_rules! java_pending {
    ($id:literal, $label:literal, $notes:literal) => {
        VersionEntry {
            id: $id,
            edition: Edition::Java,
            label: $label,
            backend: "none",
            backend_key: None,
            notes: $notes,
            capabilities: unsupported_caps(),
        }
    };
}

macro_rules! bedrock_pending {
    ($id:literal, $label:literal) => {
        VersionEntry {
            id: $id,
            edition: Edition::Bedrock,
            label: $label,
            backend: "none",
            backend_key: None,
            notes: "No Bedrock backend is enabled yet.",
            capabilities: unsupported_caps(),
        }
    };
}

pub static VERSIONS: &[VersionEntry] = &[
    cubiomes!("b1.7", "Beta 1.7", "Beta 1.7", false, false, false),
    cubiomes!("b1.8", "Beta 1.8", "Beta 1.8", false, false, false),
    cubiomes!("1.0", "1.0", "1.0", false, false, false),
    cubiomes!("1.1", "1.1", "1.1", false, false, false),
    cubiomes!("1.2", "1.2 (1.2.5)", "1.2", false, false, false),
    cubiomes!("1.3", "1.3 (1.3.2)", "1.3", false, false, false),
    cubiomes!("1.4", "1.4 (1.4.7)", "1.4", false, false, false),
    cubiomes!("1.5", "1.5 (1.5.2)", "1.5", false, false, false),
    cubiomes!("1.6", "1.6 (1.6.4)", "1.6", false, false, false),
    cubiomes!("1.7", "1.7 (1.7.10)", "1.7", false, false, false),
    cubiomes!("1.8", "1.8 (1.8.9)", "1.8", false, false, false),
    cubiomes!("1.9", "1.9 (1.9.4)", "1.9", false, true, false),
    cubiomes!("1.10", "1.10 (1.10.2)", "1.10", false, true, false),
    cubiomes!("1.11", "1.11 (1.11.2)", "1.11", false, true, false),
    cubiomes!("1.12", "1.12 (1.12.2)", "1.12", false, true, false),
    cubiomes!("1.13", "1.13 (1.13.2)", "1.13", false, true, false),
    cubiomes!("1.14", "1.14 (1.14.4)", "1.14", false, true, false),
    cubiomes!("1.15", "1.15 (1.15.2)", "1.15", false, true, false),
    cubiomes!("1.16.1", "1.16.1", "1.16.1", true, true, false),
    cubiomes!("1.16", "1.16 (1.16.5)", "1.16", true, true, false),
    cubiomes!("1.17", "1.17 (1.17.1)", "1.17", true, true, false),
    cubiomes!("1.18", "1.18 (1.18.2)", "1.18", true, true, true),
    cubiomes!("1.19.2", "1.19.2", "1.19.2", true, true, true),
    cubiomes!("1.19", "1.19 (1.19.4)", "1.19", true, true, true),
    cubiomes!("1.20", "1.20 (1.20.6)", "1.20", true, true, true),
    cubiomes!("1.21.1", "1.21.1", "1.21.1", true, true, true),
    cubiomes!("1.21.3", "1.21.3", "1.21.3", true, true, true),
    cubiomes!(
        "1.21.4",
        "1.21.4 (Winter Drop)",
        "1.21 WD",
        true,
        true,
        true
    ),
    java_pending!(
        "1.21.5",
        "1.21.5",
        "Not enabled. Upstream Cubiomes master stops at 1.21.4."
    ),
    java_pending!(
        "1.21.8",
        "1.21.8",
        "Not enabled. Upstream Cubiomes master stops at 1.21.4."
    ),
    java_pending!(
        "1.21.10",
        "1.21.10",
        "Not enabled. Upstream Cubiomes master stops at 1.21.4."
    ),
    java_pending!(
        "1.21.11",
        "1.21.11",
        "Not enabled. Upstream Cubiomes master stops at 1.21.4."
    ),
    java_pending!(
        "26.1",
        "26.1",
        "Not enabled. Upstream Cubiomes master stops at 1.21.4."
    ),
    java_pending!(
        "26.2",
        "26.2",
        "Not enabled. Upstream Cubiomes master stops at 1.21.4."
    ),
    VersionEntry {
        id: "26.3",
        edition: Edition::Java,
        label: "26.3",
        backend: "chunker-worldgen",
        backend_key: Some("26.3"),
        notes: "Terrain-stage generation via chunker-worldgen 0.2.1. Structures, features, beardifier, lighting and world spawn are not applied yet.",
        capabilities: chunker_26_3_caps(),
    },
    java_pending!(
        "26.4",
        "26.4",
        "Not enabled. Seedcraft has a 26.4 reference generator; no Rust backend is wired yet."
    ),
    bedrock_pending!("1.16", "Bedrock 1.16"),
    bedrock_pending!("1.17", "Bedrock 1.17"),
    bedrock_pending!("1.18", "Bedrock 1.18"),
    bedrock_pending!("1.19", "Bedrock 1.19"),
    bedrock_pending!("1.20", "Bedrock 1.20"),
    bedrock_pending!("1.21", "Bedrock 1.21"),
];

pub fn find(edition: Edition, id: &str) -> Option<&'static VersionEntry> {
    VERSIONS
        .iter()
        .find(|entry| entry.edition == edition && entry.id.eq_ignore_ascii_case(id))
}

pub fn for_edition(edition: Edition) -> impl Iterator<Item = &'static VersionEntry> {
    VERSIONS
        .iter()
        .filter(move |entry| entry.edition == edition)
}

pub fn default_version(edition: Edition) -> &'static VersionEntry {
    match edition {
        Edition::Java => find(Edition::Java, DEFAULT_JAVA_VERSION).expect("default Java version"),
        Edition::Bedrock => for_edition(Edition::Bedrock)
            .next()
            .expect("Bedrock version"),
    }
}

pub fn matrix_markdown(edition: Edition) -> String {
    let mut out = String::new();
    out.push_str("| Version | Backend |");
    for aspect in ALL_ASPECTS {
        out.push(' ');
        out.push_str(aspect.label());
        out.push_str(" |");
    }
    out.push('\n');
    out.push_str("|---|---|");
    for _ in ALL_ASPECTS {
        out.push_str("---|");
    }
    out.push('\n');
    for entry in for_edition(edition) {
        out.push_str("| ");
        out.push_str(entry.label);
        out.push_str(" | ");
        out.push_str(entry.backend);
        out.push_str(" |");
        for aspect in ALL_ASPECTS {
            out.push(' ');
            out.push_str(entry.capability(aspect).label());
            out.push_str(" |");
        }
        out.push('\n');
    }
    out
}

#[cfg(test)]
mod tests {
    use super::{
        Aspect, CapabilityLevel, VERSIONS, default_version, find, for_edition, matrix_markdown,
    };
    use crate::Edition;

    #[test]
    fn java_26_3_is_honest_about_scope() {
        let entry = find(Edition::Java, "26.3").unwrap();
        assert_eq!(entry.backend, "chunker-worldgen");
        assert_eq!(entry.capability(Aspect::Biomes), CapabilityLevel::Exact);
        assert_eq!(
            entry.capability(Aspect::Terrain),
            CapabilityLevel::Compatible
        );
        assert_eq!(
            entry.capability(Aspect::Structures),
            CapabilityLevel::Unsupported
        );
        assert_eq!(
            entry.capability(Aspect::Features),
            CapabilityLevel::Unsupported
        );
        assert_eq!(
            entry.capability(Aspect::BlockRendering),
            CapabilityLevel::Unsupported
        );
    }

    #[test]
    fn cubiomes_entries_never_claim_terrain() {
        let mut count = 0;
        for entry in VERSIONS.iter().filter(|entry| entry.backend == "cubiomes") {
            count += 1;
            assert!(entry.backend_key.is_some());
            assert_eq!(
                entry.capability(Aspect::Biomes),
                CapabilityLevel::Compatible
            );
            assert_eq!(
                entry.capability(Aspect::Terrain),
                CapabilityLevel::Unsupported
            );
            assert_eq!(
                entry.capability(Aspect::Caves),
                CapabilityLevel::Unsupported
            );
            assert_eq!(
                entry.capability(Aspect::Structures),
                CapabilityLevel::Compatible
            );
        }
        assert_eq!(count, 28);
    }

    #[test]
    fn early_versions_have_no_nether_or_end_biomes() {
        assert_eq!(
            find(Edition::Java, "b1.7")
                .unwrap()
                .capability(Aspect::Nether),
            CapabilityLevel::Unsupported
        );
        assert_eq!(
            find(Edition::Java, "b1.7").unwrap().capability(Aspect::End),
            CapabilityLevel::Unsupported
        );
        assert_eq!(
            find(Edition::Java, "1.8").unwrap().capability(Aspect::End),
            CapabilityLevel::Unsupported
        );
        assert_eq!(
            find(Edition::Java, "1.9").unwrap().capability(Aspect::End),
            CapabilityLevel::Compatible
        );
        assert_eq!(
            find(Edition::Java, "1.15")
                .unwrap()
                .capability(Aspect::Nether),
            CapabilityLevel::Unsupported
        );
        assert_eq!(
            find(Edition::Java, "1.16")
                .unwrap()
                .capability(Aspect::Nether),
            CapabilityLevel::Compatible
        );
    }

    #[test]
    fn bedrock_and_pending_versions_are_unsupported() {
        assert_eq!(for_edition(Edition::Bedrock).count(), 6);
        for entry in for_edition(Edition::Bedrock) {
            assert!(
                entry
                    .capabilities
                    .levels()
                    .iter()
                    .all(|level| *level == CapabilityLevel::Unsupported)
            );
        }
        for id in ["1.21.5", "1.21.11", "26.2", "26.4"] {
            let entry = find(Edition::Java, id).unwrap();
            assert!(
                entry
                    .capabilities
                    .levels()
                    .iter()
                    .all(|level| *level == CapabilityLevel::Unsupported)
            );
        }
    }

    #[test]
    fn defaults_and_matrix_work() {
        assert_eq!(default_version(Edition::Java).id, "26.3");
        assert_eq!(default_version(Edition::Bedrock).edition, Edition::Bedrock);
        let matrix = matrix_markdown(Edition::Java);
        assert!(matrix.contains("| 26.3 | chunker-worldgen | Exact | Compatible |"));
        assert!(matrix.contains("| 1.21.4 (Winter Drop) | cubiomes | Compatible | Unsupported |"));
    }
}
