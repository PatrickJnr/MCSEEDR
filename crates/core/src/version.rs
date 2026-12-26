use crate::Edition;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fmt;
use std::sync::Mutex;

pub const DEFAULT_JAVA_VERSION: &str = "26.4.1";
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

const fn bedrock_slime_caps() -> CapabilitySet {
    CapabilitySet::all(CapabilityLevel::Unsupported)
        .with(Aspect::SlimeChunks, CapabilityLevel::Compatible)
}

const fn bedrock_biomes_caps() -> CapabilitySet {
    bedrock_slime_caps()
        .with(Aspect::Biomes, CapabilityLevel::Compatible)
        .with(Aspect::Overworld, CapabilityLevel::Compatible)
}

const fn cubiomes_caps(nether: bool, end: bool, modern_viability: bool) -> CapabilitySet {
    let mut caps = CapabilitySet::all(CapabilityLevel::Unsupported)
        .with(Aspect::Biomes, CapabilityLevel::Compatible)
        .with(Aspect::Terrain, CapabilityLevel::Approximate)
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
        .with(Aspect::Structures, CapabilityLevel::Compatible)
        .with(Aspect::StructureViability, CapabilityLevel::Compatible)
        .with(Aspect::Features, CapabilityLevel::Compatible)
        .with(Aspect::BlockRendering, CapabilityLevel::Compatible)
        .with(Aspect::Overworld, CapabilityLevel::Compatible)
        .with(Aspect::Nether, CapabilityLevel::Compatible)
        .with(Aspect::End, CapabilityLevel::Compatible)
        .with(Aspect::Spawn, CapabilityLevel::Compatible)
        .with(Aspect::SlimeChunks, CapabilityLevel::Compatible)
}

const fn chunker_26_4_caps() -> CapabilitySet {
    CapabilitySet::all(CapabilityLevel::Unsupported)
        .with(Aspect::Biomes, CapabilityLevel::Exact)
        .with(Aspect::Terrain, CapabilityLevel::Compatible)
        .with(Aspect::Heightmaps, CapabilityLevel::Compatible)
        .with(Aspect::Caves, CapabilityLevel::Compatible)
        .with(Aspect::Structures, CapabilityLevel::Compatible)
        .with(Aspect::StructureViability, CapabilityLevel::Compatible)
        .with(Aspect::Features, CapabilityLevel::Compatible)
        .with(Aspect::BlockRendering, CapabilityLevel::Compatible)
        .with(Aspect::Overworld, CapabilityLevel::Compatible)
        .with(Aspect::Nether, CapabilityLevel::Compatible)
        .with(Aspect::End, CapabilityLevel::Compatible)
        .with(Aspect::Spawn, CapabilityLevel::Compatible)
        .with(Aspect::SlimeChunks, CapabilityLevel::Compatible)
}

const fn chunker_1_21_4_caps() -> CapabilitySet {
    chunker_26_4_caps()
}

const SNAPSHOT_NOTE: &str = "Everything is read from the jars of the snapshot itself and used with the generator of the release it leads to. The app shows what the snapshot changes in the generator and what it leaves out. Snapshots are not compared with the game, and the seed search does not know them.";

const fn snapshot_caps() -> CapabilitySet {
    CapabilitySet::all(CapabilityLevel::Approximate)
        .with(Aspect::SlimeChunks, CapabilityLevel::Compatible)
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

const CUBIOMES_NOTE: &str = "Biomes, version-appropriate structure search, slime chunks, rough spawn and Approximate surface-height relief maps from Cubiomes. No block terrain, caves, features or block rendering.";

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

macro_rules! bedrock_biomes {
    ($id:literal, $label:literal, $key:literal, $note:literal) => {
        VersionEntry {
            id: $id,
            edition: Edition::Bedrock,
            label: $label,
            backend: "cubiomes-biomes",
            backend_key: Some($key),
            notes: $note,
            capabilities: bedrock_biomes_caps(),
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
            notes: "Slime chunks only. Bedrock before 1.18 uses an older biome generator and 32-bit seeds, and no available library reproduces it.",
            capabilities: bedrock_slime_caps(),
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
    VersionEntry {
        id: "1.18",
        edition: Edition::Java,
        label: "1.18.2",
        backend: "chunker-worldgen",
        backend_key: Some("1.18.2"),
        notes: "Terrain, features and jar-derived structures via chunker-worldgen with a 1.18.2 block table generated from vanilla reports/blocks.json and data/1.18.2 tables. Structure pieces and templates are read from the official 1.18.2 server jar at runtime. Worldgen JSON tables are generated from official 1.18.2 server --reports output because the 1.18.2 server jar has no worldgen data files. Legacy 1.18.2 density, feature and placement JSON is adapted by the vendored compatibility layer.",
        capabilities: chunker_1_21_4_caps(),
    },
    VersionEntry {
        id: "1.19",
        edition: Edition::Java,
        label: "1.19",
        backend: "chunker-worldgen",
        backend_key: Some("1.19.2"),
        notes: "Terrain, features and jar-derived structures via chunker-worldgen with a 1.19 block table generated from vanilla reports/blocks.json and data/1.19 tables. Structure pieces and templates are read from the official 1.19 server jar at runtime. Worldgen JSON tables are generated from official 1.19 server --reports output because the 1.19 server jar has no worldgen data files. The 1.19 biome preset has 7,593 parameter entries and 52 biomes. Legacy 1.19 density, feature and placement JSON is adapted by the vendored compatibility layer.",
        capabilities: chunker_1_21_4_caps(),
    },
    VersionEntry {
        id: "1.19.2",
        edition: Edition::Java,
        label: "1.19.2",
        backend: "chunker-worldgen",
        backend_key: Some("1.19.2"),
        notes: "Worlds of 1.19.2 are those of 1.19: Mojang's data generator writes the same world generation tables and block states for both, and the generator classes are the same. Everything is read from the 1.19.2 jars.",
        capabilities: chunker_1_21_4_caps(),
    },
    VersionEntry {
        id: "1.19.3",
        edition: Edition::Java,
        label: "1.19.3",
        backend: "chunker-worldgen",
        backend_key: Some("1.19.4"),
        notes: "Terrain, features and jar-derived structures via chunker-worldgen with a 1.19.3 block table generated from vanilla reports/blocks.json and data/1.19.3 tables. Structure pieces and templates are read from the official 1.19.3 server jar at runtime. The 1.19.3 biome preset has 7,593 parameter entries and 52 biomes. Legacy 1.19.3 density, feature and placement JSON is adapted by the vendored compatibility layer.",
        capabilities: chunker_1_21_4_caps(),
    },
    VersionEntry {
        id: "1.19.4",
        edition: Edition::Java,
        label: "1.19.4",
        backend: "chunker-worldgen",
        backend_key: Some("1.19.4"),
        notes: "Terrain, features and jar-derived structures via chunker-worldgen with a 1.19.4 block table generated from vanilla reports/blocks.json and data/1.19.4 tables. Structure pieces and templates are read from the official 1.19.4 server jar at runtime. The 1.19.4 biome preset has 7,593 parameter entries and 52 biomes without cherry grove. Legacy 1.19.4 density, feature and placement JSON is adapted by the vendored compatibility layer.",
        capabilities: chunker_1_21_4_caps(),
    },
    VersionEntry {
        id: "1.20.1",
        edition: Edition::Java,
        label: "1.20.1",
        backend: "chunker-worldgen",
        backend_key: Some("1.20.6"),
        notes: "Terrain, features and jar-derived structures via chunker-worldgen with a 1.20.1 block table generated from vanilla reports/blocks.json and data/1.20.1 tables. Structure pieces and templates are read from the official 1.20.1 server jar at runtime. The 1.20.1 biome preset has 7,593 parameter entries and 53 biomes. Legacy 1.20.1 density, feature and placement JSON is adapted by the vendored compatibility layer.",
        capabilities: chunker_1_21_4_caps(),
    },
    VersionEntry {
        id: "1.20.4",
        edition: Edition::Java,
        label: "1.20.4",
        backend: "chunker-worldgen",
        backend_key: Some("1.20.6"),
        notes: "Terrain, features and jar-derived structures via chunker-worldgen with a 1.20.4 block table generated from vanilla reports/blocks.json and data/1.20.4 tables. Structure pieces and templates are read from the official 1.20.4 server jar at runtime. The 1.20.4 biome preset has 7,593 parameter entries and 53 biomes. Legacy 1.20.4 density, feature and placement JSON is adapted by the vendored compatibility layer.",
        capabilities: chunker_1_21_4_caps(),
    },
    VersionEntry {
        id: "1.20",
        edition: Edition::Java,
        label: "1.20 (1.20.6)",
        backend: "chunker-worldgen",
        backend_key: Some("1.20.6"),
        notes: "Terrain, features and jar-derived structures via chunker-worldgen with a 1.20.6 block table generated from vanilla reports/blocks.json and data/1.20.6 tables. Structure pieces and templates are read from the official 1.20.6 server jar at runtime. The 1.20.6 biome preset has 7,593 parameter entries and 53 biomes. Legacy 1.20.6 density, feature and placement JSON is adapted by the vendored compatibility layer.",
        capabilities: chunker_1_21_4_caps(),
    },
    VersionEntry {
        id: "1.21.1",
        edition: Edition::Java,
        label: "1.21.1",
        backend: "chunker-worldgen",
        backend_key: Some("1.21.1"),
        notes: "Terrain, features and jar-derived structures via chunker-worldgen with a 1.21.1 block table generated from vanilla reports/blocks.json and data/1.21.1 tables. Structure pieces and templates are read from the official 1.21.1 server jar at runtime. The 1.21.1 biome preset has 7,593 parameter entries and 53 biomes without pale garden. Legacy 1.21.1 density, feature and placement JSON is adapted by the vendored compatibility layer.",
        capabilities: chunker_1_21_4_caps(),
    },
    VersionEntry {
        id: "1.21.3",
        edition: Edition::Java,
        label: "1.21.3",
        backend: "chunker-worldgen",
        backend_key: Some("1.21.3"),
        notes: "Terrain, features and jar-derived structures via chunker-worldgen with a 1.21.3 block table generated from vanilla reports/blocks.json and data/1.21.3 tables. Structure pieces and templates are read from the official 1.21.3 server jar at runtime. The 1.21.3 biome preset has 7,593 parameter entries and 53 biomes without pale garden. Legacy 1.21.3 density, feature and placement JSON is adapted by the vendored compatibility layer.",
        capabilities: chunker_1_21_4_caps(),
    },
    VersionEntry {
        id: "1.21.4",
        edition: Edition::Java,
        label: "1.21.4 (Winter Drop)",
        backend: "chunker-worldgen",
        backend_key: Some("1.21.4"),
        notes: "Terrain, features and jar-derived structures via chunker-worldgen with a 1.21.4 block table generated from vanilla reports/blocks.json and data/1.21.4 tables. Structure pieces and templates are read from the official 1.21.4 server jar at runtime. The 1.21.4 biome preset has 7,593 parameter entries and 54 biomes. All 49 feature types used in 1.21.4 biomes are implemented, including basalt_columns, basalt_pillar, desert_well, glowstone_blob, kelp, nether_forest_vegetation, sea_pickle, seagrass, twisting_vines, weeping_vines and void_start_platform. Legacy 1.21.4 density, feature and placement JSON is adapted by the vendored compatibility layer.",
        capabilities: chunker_1_21_4_caps(),
    },
    VersionEntry {
        id: "1.21.5",
        edition: Edition::Java,
        label: "1.21.5",
        backend: "chunker-worldgen",
        backend_key: Some("1.21.5"),
        notes: "Terrain, features and jar-derived structures via chunker-worldgen with a 1.21.5 block table generated from vanilla reports/blocks.json and data/1.21.5 tables. Structure pieces and templates are read from the official 1.21.5 server jar at runtime. The 1.21.5 biome preset has 7,593 parameter entries and 54 biomes. All 49 feature types used in 1.21.5 biomes are implemented. Legacy 1.21.5 density, feature and placement JSON is adapted by the vendored compatibility layer.",
        capabilities: chunker_1_21_4_caps(),
    },
    VersionEntry {
        id: "1.21.6",
        edition: Edition::Java,
        label: "1.21.6",
        backend: "chunker-worldgen",
        backend_key: Some("1.21.6"),
        notes: "Terrain, features and jar-derived structures via chunker-worldgen with a 1.21.6 block table generated from vanilla reports/blocks.json and data/1.21.6 tables. Structure pieces and templates are read from the official 1.21.6 server jar at runtime. The 1.21.6 biome preset has 7,593 parameter entries and 54 biomes. All 49 feature types used in 1.21.6 biomes are implemented. Legacy 1.21.6 density, feature and placement JSON is adapted by the vendored compatibility layer.",
        capabilities: chunker_1_21_4_caps(),
    },
    VersionEntry {
        id: "1.21.7",
        edition: Edition::Java,
        label: "1.21.7",
        backend: "chunker-worldgen",
        backend_key: Some("1.21.6"),
        notes: "Terrain, features and jar-derived structures via chunker-worldgen with a 1.21.7 block table generated from vanilla reports/blocks.json and data/1.21.7 tables. Structure pieces and templates are read from the official 1.21.7 server jar at runtime. The 1.21.7 biome preset has 7,593 parameter entries and 54 biomes. All 49 feature types used in 1.21.7 biomes are implemented. Legacy 1.21.7 density, feature and placement JSON is adapted by the vendored compatibility layer.",
        capabilities: chunker_1_21_4_caps(),
    },
    VersionEntry {
        id: "1.21.8",
        edition: Edition::Java,
        label: "1.21.8",
        backend: "chunker-worldgen",
        backend_key: Some("1.21.6"),
        notes: "Terrain, features and jar-derived structures via chunker-worldgen with a 1.21.8 block table generated from vanilla reports/blocks.json and data/1.21.8 tables. Structure pieces and templates are read from the official 1.21.8 server jar at runtime. The 1.21.8 biome preset has 7,593 parameter entries and 54 biomes. All 49 feature types used in 1.21.8 biomes are implemented. Legacy 1.21.8 density, feature and placement JSON is adapted by the vendored compatibility layer.",
        capabilities: chunker_1_21_4_caps(),
    },
    VersionEntry {
        id: "1.21.9",
        edition: Edition::Java,
        label: "1.21.9",
        backend: "chunker-worldgen",
        backend_key: Some("1.21.9"),
        notes: "Terrain, features and jar-derived structures via chunker-worldgen with a 1.21.9 block table generated from vanilla reports/blocks.json and data/1.21.9 tables. Structure pieces and templates are read from the official 1.21.9 server jar at runtime. The 1.21.9 biome preset has 7,593 parameter entries and 54 biomes. All 49 feature types used in 1.21.9 biomes are implemented. Legacy 1.21.9 density, feature and placement JSON is adapted by the vendored compatibility layer.",
        capabilities: chunker_1_21_4_caps(),
    },
    VersionEntry {
        id: "1.21.10",
        edition: Edition::Java,
        label: "1.21.10",
        backend: "chunker-worldgen",
        backend_key: Some("1.21.9"),
        notes: "Terrain, features and jar-derived structures via chunker-worldgen with a 1.21.10 block table generated from vanilla reports/blocks.json and data/1.21.10 tables. Structure pieces and templates are read from the official 1.21.10 server jar at runtime. The 1.21.10 biome preset has 7,593 parameter entries and 54 biomes. All 49 feature types used in 1.21.10 biomes are implemented. Legacy 1.21.10 density, feature and placement JSON is adapted by the vendored compatibility layer.",
        capabilities: chunker_1_21_4_caps(),
    },
    VersionEntry {
        id: "1.21.11",
        edition: Edition::Java,
        label: "1.21.11",
        backend: "chunker-worldgen",
        backend_key: Some("1.21.11"),
        notes: "Terrain, features and jar-derived structures via chunker-worldgen with a 1.21.11 block table generated from vanilla reports/blocks.json and data/1.21.11 tables. Structure pieces and templates are read from the official 1.21.11 server jar at runtime. The 1.21.11 biome preset has 7,593 parameter entries and 54 biomes. All 49 feature types used in 1.21.11 biomes are implemented. Legacy 1.21.11 density, feature and placement JSON is adapted by the vendored compatibility layer.",
        capabilities: chunker_1_21_4_caps(),
    },
    VersionEntry {
        id: "26.1",
        edition: Edition::Java,
        label: "26.1",
        backend: "chunker-worldgen",
        backend_key: Some("26.1"),
        notes: "Terrain, features and jar-derived structures via chunker-worldgen with a 26.1 block table generated from vanilla reports/blocks.json and data/26.1 tables. Structure pieces and templates are read from the official 26.1 server jar at runtime. The 26.1 biome preset has 7,593 parameter entries and 54 biomes. All 47 feature types used in 26.1 biomes are implemented. Legacy 26.1 density, feature and placement JSON is adapted by the vendored compatibility layer.",
        capabilities: chunker_1_21_4_caps(),
    },
    VersionEntry {
        id: "26.2",
        edition: Edition::Java,
        label: "26.2",
        backend: "chunker-worldgen",
        backend_key: Some("26.2"),
        notes: "Terrain, features and jar-derived structures via chunker-worldgen with a 26.2 block table generated from vanilla reports/blocks.json and data/26.2 tables. Structure pieces and templates are read from the official 26.2 server jar at runtime. The 26.2 biome preset has 7,594 parameter entries and 55 biomes, including sulfur_caves. All 48 feature types used in 26.2 biomes are implemented. Legacy 26.2 density, feature and placement JSON is adapted by the vendored compatibility layer.",
        capabilities: chunker_1_21_4_caps(),
    },
    VersionEntry {
        id: "26.3",
        edition: Edition::Java,
        label: "26.3",
        backend: "chunker-worldgen",
        backend_key: Some("26.3"),
        notes: "Terrain, features and jar-derived structures with structure starts and beardifier via chunker-worldgen. Structure pieces and templates are read from the official server jar at runtime. World spawn runs the 26.3 spawn search and surface rules. Lighting propagates 15-level sky and block light with smooth corners and a Display toggle. Block entity positions and simple entities are captured; chests, signs and banners use improved shapes.",
        capabilities: chunker_26_3_caps(),
    },
    VersionEntry {
        id: "26.4",
        edition: Edition::Java,
        label: "26.4",
        backend: "chunker-worldgen",
        backend_key: Some("26.4"),
        notes: "Terrain, features and jar-derived structures via chunker-worldgen with a 26.4 block table generated from vanilla reports/blocks.json. Structure pieces and templates are read from the official 26.4 server jar at runtime. The 26.4 ice cave feature types crevasse and large_speleothem are implemented, and icicle_cluster placement options (placement_mode, base_block_transformer and allow_water_placement) are honoured. All 26.4 feature types use the shared implementation. Lighting propagates 15-level sky and block light with a Display toggle. Block entity positions and simple entities are captured; chests, signs and banners use improved shapes.",
        capabilities: chunker_26_4_caps(),
    },
    VersionEntry {
        id: "26.4.1",
        edition: Edition::Java,
        label: "26.4.1",
        backend: "chunker-worldgen",
        backend_key: Some("26.4"),
        notes: "Worlds of 26.4.1 are those of 26.4: the official jars hold the same world generation data, templates and generator classes. Everything is read from the 26.4.1 jars.",
        capabilities: chunker_26_4_caps(),
    },
    bedrock_pending!("1.16", "Bedrock 1.16"),
    bedrock_pending!("1.17", "Bedrock 1.17"),
    bedrock_biomes!(
        "1.18",
        "Bedrock 1.18",
        "1.18",
        "Overworld biome queries use the Cubiomes 1.18 profile. Bedrock 1.18.30+ uses the same 64-bit seeds, text-seed hash and Overworld biome model as Java 1.18. Overworld biome maps and the fixed seed-independent Bedrock slime-chunk pattern are supported. Block terrain, features, caves, structures, spawn and the Nether and End are Unsupported."
    ),
    bedrock_biomes!(
        "1.19",
        "Bedrock 1.19",
        "1.19.2",
        "Overworld biome queries use the Cubiomes 1.19.2 profile. Modern Bedrock shares the Java Overworld biome model from 1.18.30 onward. Overworld biome maps and the fixed seed-independent Bedrock slime-chunk pattern are supported. Block terrain, features, caves, structures, spawn and the Nether and End are Unsupported."
    ),
    bedrock_biomes!(
        "1.20",
        "Bedrock 1.20",
        "1.20",
        "Overworld biome queries use the Cubiomes 1.20 profile. Modern Bedrock shares the Java Overworld biome model from 1.18.30 onward. Overworld biome maps and the fixed seed-independent Bedrock slime-chunk pattern are supported. Block terrain, features, caves, structures, spawn and the Nether and End are Unsupported."
    ),
    bedrock_biomes!(
        "1.21",
        "Bedrock 1.21",
        "1.21.4",
        "Overworld biome queries use the Cubiomes 1.21.4 profile, including the pale garden added in Bedrock 1.21.50. Earlier 1.21 releases before the pale garden can differ only in pale garden regions. Overworld biome maps and the fixed seed-independent Bedrock slime-chunk pattern are supported. Block terrain, features, caves, structures, spawn and the Nether and End are Unsupported."
    ),
];

fn mojang_alias(id: &str) -> Option<&'static str> {
    match id {
        "b1.7" => Some("b1.7.3"),
        "b1.8" => Some("b1.8.1"),
        "1.2" => Some("1.2.5"),
        "1.3" => Some("1.3.2"),
        "1.4" => Some("1.4.7"),
        "1.5" => Some("1.5.2"),
        "1.6" => Some("1.6.4"),
        "1.7" => Some("1.7.10"),
        "1.8" => Some("1.8.9"),
        "1.9" => Some("1.9.4"),
        "1.10" => Some("1.10.2"),
        "1.11" => Some("1.11.2"),
        "1.12" => Some("1.12.2"),
        "1.13" => Some("1.13.2"),
        "1.14" => Some("1.14.4"),
        "1.15" => Some("1.15.2"),
        "1.16" => Some("1.16.5"),
        "1.17" => Some("1.17.1"),
        "1.18" => Some("1.18.2"),
        "1.20" => Some("1.20.6"),
        _ => None,
    }
}

pub fn find(edition: Edition, id: &str) -> Option<&'static VersionEntry> {
    let known = VERSIONS.iter().find(|entry| {
        entry.edition == edition
            && (entry.id.eq_ignore_ascii_case(id)
                || (entry.edition == Edition::Java
                    && mojang_alias(entry.id).is_some_and(|alias| alias.eq_ignore_ascii_case(id))))
    });
    known.or_else(|| match edition {
        Edition::Java => snapshot(&id.to_ascii_lowercase()),
        Edition::Bedrock => None,
    })
}

pub fn snapshot_release(id: &str) -> Option<&str> {
    let (release, build) = id.split_once('-')?;
    let (kind, number) = build.split_once('-')?;
    let numbered = |text: &str| {
        (1..=4).contains(&text.len()) && text.bytes().all(|byte| byte.is_ascii_digit())
    };
    let parts: Vec<&str> = release.split('.').collect();
    let fits = matches!(kind, "snapshot" | "pre" | "rc")
        && numbered(number)
        && matches!(parts.len(), 2 | 3)
        && parts.iter().all(|part| numbered(part))
        && parts[0].parse().is_ok_and(|year: u32| year >= 26);
    fits.then_some(release)
}

fn snapshot(id: &str) -> Option<&'static VersionEntry> {
    static KNOWN: Mutex<BTreeMap<String, &VersionEntry>> = Mutex::new(BTreeMap::new());
    snapshot_release(id)?;
    let mut known = KNOWN.lock().unwrap_or_else(|broken| broken.into_inner());
    let entry = known.entry(id.to_string()).or_insert_with(|| {
        let id = id.to_string().leak();
        Box::leak(Box::new(VersionEntry {
            id,
            edition: Edition::Java,
            label: id,
            backend: "chunker-worldgen",
            backend_key: None,
            notes: SNAPSHOT_NOTE,
            capabilities: snapshot_caps(),
        }))
    });
    Some(entry)
}

pub fn for_edition(edition: Edition) -> impl Iterator<Item = &'static VersionEntry> {
    VERSIONS
        .iter()
        .filter(move |entry| entry.edition == edition)
}

pub fn manifest_id(id: &str) -> Option<String> {
    let entry = find(Edition::Java, id)?;
    let mapped = mojang_alias(entry.id).unwrap_or(entry.id);
    Some(mapped.to_string())
}

pub fn jar_version_ids(id: &str) -> Vec<String> {
    let mut ids = vec![id.to_string()];
    if let Some(entry) = find(Edition::Java, id) {
        ids[0] = entry.id.to_string();
        if let Some(mapped) = manifest_id(entry.id)
            && mapped != entry.id
        {
            ids.push(mapped);
        }
    }
    ids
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
        ALL_ASPECTS, Aspect, CapabilityLevel, VERSIONS, default_version, find, for_edition,
        jar_version_ids, manifest_id, matrix_markdown, snapshot_release,
    };
    use crate::Edition;

    #[test]
    fn snapshots_are_versions_of_their_own() {
        let entry = find(Edition::Java, "26.5-Snapshot-3").unwrap();
        assert_eq!(
            (entry.id, entry.label),
            ("26.5-snapshot-3", "26.5-snapshot-3")
        );
        assert!(std::ptr::eq(entry, find(Edition::Java, entry.id).unwrap()));
        assert_eq!(jar_version_ids(entry.id), [entry.id]);
        assert_eq!(
            entry.capability(Aspect::Terrain),
            CapabilityLevel::Approximate
        );
        assert_eq!(snapshot_release("26.4.1-rc-1"), Some("26.4.1"));
        assert!(find(Edition::Bedrock, entry.id).is_none());
        assert!(for_edition(Edition::Java).all(|known| snapshot_release(known.id).is_none()));
        for other in [
            "26.4",
            "26.4-snapshot",
            "26.4-beta-1",
            "26-rc-1",
            "26.4-rc-x",
            "26.4-rc-12345",
            "1.21.11-rc-1",
            "25w14a",
            "../26.4-rc-1",
            "26.4-rc-1/..",
            "26.4.-rc-1",
            "",
        ] {
            assert!(snapshot_release(other).is_none(), "{other}");
        }
    }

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
            CapabilityLevel::Compatible
        );
        assert_eq!(
            entry.capability(Aspect::StructureViability),
            CapabilityLevel::Compatible
        );
        assert_eq!(
            entry.capability(Aspect::Features),
            CapabilityLevel::Compatible
        );
        assert_eq!(
            entry.capability(Aspect::BlockRendering),
            CapabilityLevel::Compatible
        );
    }

    #[test]
    fn cubiomes_entries_never_claim_block_terrain() {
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
                CapabilityLevel::Approximate
            );
            assert_eq!(
                entry.capability(Aspect::Heightmaps),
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
        assert_eq!(count, 21);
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
    fn bedrock_versions_split_biome_support_from_unsupported() {
        assert_eq!(for_edition(Edition::Bedrock).count(), 6);
        for id in ["1.16", "1.17"] {
            let entry = find(Edition::Bedrock, id).unwrap();
            assert_eq!(entry.backend, "none");
            for aspect in ALL_ASPECTS {
                let known = entry.capability(aspect).is_supported();
                assert_eq!(known, aspect == Aspect::SlimeChunks, "{id} {aspect:?}");
            }
        }
        for id in ["1.18", "1.19", "1.20", "1.21"] {
            let entry = find(Edition::Bedrock, id).unwrap();
            assert_eq!(entry.backend, "cubiomes-biomes");
            assert!(entry.backend_key.is_some());
            assert_eq!(
                entry.capability(Aspect::Biomes),
                CapabilityLevel::Compatible
            );
            assert_eq!(
                entry.capability(Aspect::Overworld),
                CapabilityLevel::Compatible
            );
            assert_eq!(
                entry.capability(Aspect::SlimeChunks),
                CapabilityLevel::Compatible
            );
            for aspect in ALL_ASPECTS {
                if !matches!(
                    aspect,
                    Aspect::Biomes | Aspect::Overworld | Aspect::SlimeChunks
                ) {
                    assert_eq!(
                        entry.capability(aspect),
                        CapabilityLevel::Unsupported,
                        "{id} {aspect:?}"
                    );
                }
            }
        }
        let entry = find(Edition::Java, "1.20").unwrap();
        assert_eq!(entry.backend, "chunker-worldgen");
        assert_eq!(entry.capability(Aspect::Biomes), CapabilityLevel::Exact);
        assert_eq!(
            entry.capability(Aspect::Terrain),
            CapabilityLevel::Compatible
        );
        assert_eq!(entry.capability(Aspect::Spawn), CapabilityLevel::Compatible);
    }

    #[test]
    fn java_26_4_is_honest_about_scope() {
        let entry = find(Edition::Java, "26.4").unwrap();
        assert_eq!(entry.backend, "chunker-worldgen");
        assert_eq!(entry.capability(Aspect::Biomes), CapabilityLevel::Exact);
        assert_eq!(
            entry.capability(Aspect::Terrain),
            CapabilityLevel::Compatible
        );
        assert_eq!(
            entry.capability(Aspect::Features),
            CapabilityLevel::Compatible
        );
        assert!(entry.notes.contains("crevasse"));
        assert!(entry.notes.contains("large_speleothem"));
        assert!(entry.notes.contains("placement options"));
        assert!(!entry.notes.contains("not implemented"));
    }

    #[test]
    fn java_1_21_11_26_1_and_26_2_are_honest_about_scope() {
        for (id, entries, biomes, features) in [
            ("1.21.5", "7,593", "54", "49"),
            ("1.21.6", "7,593", "54", "49"),
            ("1.21.7", "7,593", "54", "49"),
            ("1.21.8", "7,593", "54", "49"),
            ("1.21.9", "7,593", "54", "49"),
            ("1.21.10", "7,593", "54", "49"),
            ("1.21.11", "7,593", "54", "49"),
            ("26.1", "7,593", "54", "47"),
            ("26.2", "7,594", "55", "48"),
        ] {
            let entry = find(Edition::Java, id).unwrap();
            assert_eq!(entry.backend, "chunker-worldgen");
            assert_eq!(entry.capability(Aspect::Biomes), CapabilityLevel::Exact);
            assert_eq!(
                entry.capability(Aspect::Terrain),
                CapabilityLevel::Compatible
            );
            assert_eq!(
                entry.capability(Aspect::Features),
                CapabilityLevel::Compatible
            );
            assert!(entry.notes.contains(entries));
            assert!(entry.notes.contains(biomes));
            assert!(entry.notes.contains(&format!("{features} feature types")));
        }
    }

    #[test]
    fn java_1_21_4_feature_coverage_is_complete() {
        let entry = find(Edition::Java, "1.21.4").unwrap();
        assert_eq!(entry.backend, "chunker-worldgen");
        assert_eq!(entry.capability(Aspect::Biomes), CapabilityLevel::Exact);
        assert_eq!(
            entry.capability(Aspect::Terrain),
            CapabilityLevel::Compatible
        );
        assert!(entry.notes.contains("7,593"));
        assert!(entry.notes.contains("49 feature types"));
        for name in [
            "basalt_columns",
            "basalt_pillar",
            "desert_well",
            "glowstone_blob",
            "kelp",
            "nether_forest_vegetation",
            "sea_pickle",
            "seagrass",
            "twisting_vines",
            "weeping_vines",
            "void_start_platform",
        ] {
            assert!(entry.notes.contains(name), "missing {name}");
        }
        assert!(!entry.notes.contains("not implemented"));
    }

    #[test]
    fn chunker_versions_claim_slime_chunks() {
        for id in [
            "1.18", "1.19", "1.19.2", "1.19.3", "1.19.4", "1.20", "1.20.1", "1.20.4", "1.21.1",
            "1.21.3", "1.21.4", "1.21.5", "1.21.6", "1.21.7", "1.21.8", "1.21.9", "1.21.10",
            "1.21.11", "26.1", "26.2", "26.3", "26.4", "26.4.1",
        ] {
            let entry = find(Edition::Java, id).unwrap();
            assert_eq!(
                entry.capability(Aspect::SlimeChunks),
                CapabilityLevel::Compatible,
                "{id}"
            );
        }
    }

    #[test]
    fn pre_1_18_java_entries_stay_map_only() {
        for id in ["1.16", "1.17"] {
            let entry = find(Edition::Java, id).unwrap();
            assert_eq!(entry.backend, "cubiomes");
            assert_eq!(
                entry.capability(Aspect::Biomes),
                CapabilityLevel::Compatible
            );
            assert_eq!(
                entry.capability(Aspect::Terrain),
                CapabilityLevel::Approximate
            );
            assert_eq!(
                entry.capability(Aspect::Features),
                CapabilityLevel::Unsupported
            );
        }
    }

    #[test]
    fn manifest_ids_map_to_official_release_names() {
        assert_eq!(manifest_id("b1.7").as_deref(), Some("b1.7.3"));
        assert_eq!(manifest_id("1.12").as_deref(), Some("1.12.2"));
        assert_eq!(manifest_id("1.19").as_deref(), Some("1.19"));
        assert_eq!(manifest_id("1.19.3").as_deref(), Some("1.19.3"));
        assert_eq!(manifest_id("1.20").as_deref(), Some("1.20.6"));
        assert_eq!(manifest_id("1.21.4").as_deref(), Some("1.21.4"));
        assert_eq!(manifest_id("26.4.1").as_deref(), Some("26.4.1"));
        assert_eq!(manifest_id("26.4").as_deref(), Some("26.4"));
        assert_eq!(manifest_id("1.99"), None);
    }

    #[test]
    fn jar_version_ids_include_manifest_names() {
        assert_eq!(jar_version_ids("1.18"), vec!["1.18", "1.18.2"]);
        assert_eq!(jar_version_ids("1.20"), vec!["1.20", "1.20.6"]);
        assert_eq!(jar_version_ids("1.21.4"), vec!["1.21.4"]);
        assert_eq!(jar_version_ids("1.16"), vec!["1.16", "1.16.5"]);
        assert_eq!(jar_version_ids("unknown"), vec!["unknown"]);
    }

    #[test]
    fn canonical_mojang_ids_resolve_to_registry_entries() {
        assert_eq!(
            find(Edition::Java, "1.20.6").map(|entry| entry.id),
            Some("1.20")
        );
        assert_eq!(
            find(Edition::Java, "1.18.2").map(|entry| entry.id),
            Some("1.18")
        );
        assert_eq!(
            find(Edition::Java, "1.7.10").map(|entry| entry.id),
            Some("1.7")
        );
        assert_eq!(
            find(Edition::Java, "b1.7.3").map(|entry| entry.id),
            Some("b1.7")
        );
        assert_eq!(manifest_id("1.20.6").as_deref(), Some("1.20.6"));
        assert_eq!(manifest_id("1.18.2").as_deref(), Some("1.18.2"));
        assert!(find(Edition::Bedrock, "1.18.2").is_none());
    }

    #[test]
    fn defaults_and_matrix_work() {
        assert_eq!(default_version(Edition::Java).id, "26.4.1");
        assert_eq!(default_version(Edition::Bedrock).edition, Edition::Bedrock);
        let bedrock_matrix = matrix_markdown(Edition::Bedrock);
        assert!(
            bedrock_matrix
                .contains("| Bedrock 1.21 | cubiomes-biomes | Compatible | Unsupported |")
        );
        let matrix = matrix_markdown(Edition::Java);
        assert!(matrix.contains("| 26.3 | chunker-worldgen | Exact | Compatible |"));
        assert!(
            matrix.contains("| 1.21.4 (Winter Drop) | chunker-worldgen | Exact | Compatible |")
        );
    }
}
