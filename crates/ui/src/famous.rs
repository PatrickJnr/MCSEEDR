use super::*;

pub(super) struct FamousPlace {
    pub name: &'static str,
    pub dimension: Dimension,
    pub x: f64,
    pub y: Option<f64>,
    pub z: f64,
}

pub(super) struct FamousSeed {
    pub name: &'static str,
    pub seed: &'static str,
    pub famous_version: &'static str,
    pub driven_version: &'static str,
    pub version_label: &'static str,
    pub note: &'static str,
    pub approximate: &'static str,
    pub places: &'static [FamousPlace],
}

impl FamousSeed {
    pub(super) fn open_at(&self, place: &FamousPlace) -> SavedSeed {
        SavedSeed {
            name: self.name.to_string(),
            seed: self.seed.to_string(),
            edition: Edition::Java,
            version: self.driven_version.to_string(),
            dimension: place.dimension,
            position: Some([place.x, place.y.unwrap_or(80.0) + 2.0, place.z]),
        }
    }
}

pub(super) static FAMOUS_SEEDS: &[FamousSeed] = &[
    FamousSeed {
        name: "Alpha 1.2.2 Pack.PNG",
        seed: "3257840388504953787",
        famous_version: "Java Alpha 1.2.2",
        driven_version: "b1.7",
        version_label: "Beta 1.7",
        note: "Iconic pack.png seed found by Minecraft@Home. The hill in the icon is at X 116 Z -31 in Alpha 1.2.2; the original viewpoint was near X 49 Z 0.",
        approximate: "Approximate: the Beta 1.7 Cubiomes map shows land (seasonal forest) at X 116 Z -31, with rough relief only. Alpha block terrain, the exact hill shape, grass and trees are not generated.",
        places: &[FamousPlace {
            name: "Pack.png hill",
            dimension: Dimension::Overworld,
            x: 116.0,
            y: None,
            z: -31.0,
        }],
    },
    FamousSeed {
        name: "Classical Title Panorama",
        seed: "2151901553968352745",
        famous_version: "Java Beta 1.7.3",
        driven_version: "b1.7",
        version_label: "Beta 1.7",
        note: "The long-lived original title screen panorama, found by Minecraft@Home. The camera was near X 61 Y 75 Z -69.",
        approximate: "Approximate: the Beta 1.7 profile stands in for Beta 1.7.3; biomes and rough relief come from Cubiomes, with no blocks or features.",
        places: &[FamousPlace {
            name: "Panorama viewpoint",
            dimension: Dimension::Overworld,
            x: 61.48,
            y: Some(75.0),
            z: -68.73,
        }],
    },
    FamousSeed {
        name: "Caves and Cliffs Panorama",
        seed: "2151901553968352745",
        famous_version: "Java 1.18 (snapshot 21w40a)",
        driven_version: "1.18",
        version_label: "Java 1.18.2",
        note: "Title screen panorama for Caves and Cliffs, found to share the classical panorama seed. The camera was near X 4.8 Y 130.2 Z -7294.3.",
        approximate: "Approximate: Java 1.18.2 terrain stands in for snapshot 21w40a; local block, biome and height detail can differ.",
        places: &[FamousPlace {
            name: "Caves and Cliffs viewpoint",
            dimension: Dimension::Overworld,
            x: 4.83,
            y: Some(130.15),
            z: -7294.28,
        }],
    },
    FamousSeed {
        name: "Trails and Tales Panorama",
        seed: "8554477380691140270",
        famous_version: "Java 1.20 (snapshot 23w14a)",
        driven_version: "1.20",
        version_label: "Java 1.20 (1.20.6)",
        note: "Title screen panorama for Trails and Tales. The camera was near X 1839 Y 128 Z 6312.",
        approximate: "Approximate: Java 1.20.6 terrain stands in for snapshot 23w14a; cherry grove, biome and height detail can differ.",
        places: &[FamousPlace {
            name: "Trails and Tales viewpoint",
            dimension: Dimension::Overworld,
            x: 1839.272,
            y: Some(128.0),
            z: 6312.295,
        }],
    },
    FamousSeed {
        name: "The Nether Update Panorama",
        seed: "6006096527635909600",
        famous_version: "Java 1.16 (snapshot 20w13a)",
        driven_version: "1.16",
        version_label: "Java 1.16 (1.16.5)",
        note: "Nether Update title screen panorama. The camera was in the Nether near X 482 Y 79 Z -1127.",
        approximate: "Approximate: Java 1.16.5 stands in for snapshot 20w13a; biome colours and rough relief come from Cubiomes, with no blocks or features.",
        places: &[FamousPlace {
            name: "Nether panorama viewpoint",
            dimension: Dimension::Nether,
            x: 482.208,
            y: Some(78.515),
            z: -1127.193,
        }],
    },
    FamousSeed {
        name: "Update Aquatic Panorama",
        seed: "1458140401",
        famous_version: "Java 1.13 (snapshot 18w22a)",
        driven_version: "1.13",
        version_label: "Java 1.13 (1.13.2)",
        note: "Update Aquatic title screen panorama. The camera was near X 1554 Y 59 Z -1163.",
        approximate: "Approximate: Java 1.13.2 stands in for snapshot 18w22a; biome colours and rough relief come from Cubiomes, with no blocks or features.",
        places: &[FamousPlace {
            name: "Update Aquatic viewpoint",
            dimension: Dimension::Overworld,
            x: 1553.76,
            y: Some(58.62),
            z: -1162.79,
        }],
    },
];
