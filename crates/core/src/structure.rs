use crate::Dimension;
use serde::{Deserialize, Serialize};
use std::fmt;
use std::str::FromStr;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum StructureKind {
    Village,
    Stronghold,
    DesertPyramid,
    JungleTemple,
    SwampHut,
    Igloo,
    OceanRuin,
    Shipwreck,
    Monument,
    Mansion,
    Outpost,
    RuinedPortal,
    RuinedPortalNether,
    AncientCity,
    BuriedTreasure,
    Mineshaft,
    DesertWell,
    Geode,
    Fortress,
    Bastion,
    EndCity,
    EndGateway,
    EndIsland,
    TrailRuins,
    TrialChambers,
    AbandonedCamp,
    WorldSpawn,
    Dungeon,
    Ravine,
    BlueIceIceberg,
}

impl StructureKind {
    pub const ALL: [StructureKind; 30] = [
        StructureKind::Village,
        StructureKind::Stronghold,
        StructureKind::DesertPyramid,
        StructureKind::JungleTemple,
        StructureKind::SwampHut,
        StructureKind::Igloo,
        StructureKind::OceanRuin,
        StructureKind::Shipwreck,
        StructureKind::Monument,
        StructureKind::Mansion,
        StructureKind::Outpost,
        StructureKind::RuinedPortal,
        StructureKind::RuinedPortalNether,
        StructureKind::AncientCity,
        StructureKind::BuriedTreasure,
        StructureKind::Mineshaft,
        StructureKind::DesertWell,
        StructureKind::Geode,
        StructureKind::Fortress,
        StructureKind::Bastion,
        StructureKind::EndCity,
        StructureKind::EndGateway,
        StructureKind::EndIsland,
        StructureKind::TrailRuins,
        StructureKind::TrialChambers,
        StructureKind::AbandonedCamp,
        StructureKind::WorldSpawn,
        StructureKind::Dungeon,
        StructureKind::Ravine,
        StructureKind::BlueIceIceberg,
    ];

    pub const fn id(self) -> &'static str {
        match self {
            StructureKind::Village => "village",
            StructureKind::Stronghold => "stronghold",
            StructureKind::DesertPyramid => "desert_pyramid",
            StructureKind::JungleTemple => "jungle_temple",
            StructureKind::SwampHut => "swamp_hut",
            StructureKind::Igloo => "igloo",
            StructureKind::OceanRuin => "ocean_ruin",
            StructureKind::Shipwreck => "shipwreck",
            StructureKind::Monument => "monument",
            StructureKind::Mansion => "mansion",
            StructureKind::Outpost => "outpost",
            StructureKind::RuinedPortal => "ruined_portal",
            StructureKind::RuinedPortalNether => "ruined_portal_nether",
            StructureKind::AncientCity => "ancient_city",
            StructureKind::BuriedTreasure => "buried_treasure",
            StructureKind::Mineshaft => "mineshaft",
            StructureKind::DesertWell => "desert_well",
            StructureKind::Geode => "geode",
            StructureKind::Fortress => "fortress",
            StructureKind::Bastion => "bastion",
            StructureKind::EndCity => "end_city",
            StructureKind::EndGateway => "end_gateway",
            StructureKind::EndIsland => "end_island",
            StructureKind::TrailRuins => "trail_ruins",
            StructureKind::TrialChambers => "trial_chambers",
            StructureKind::AbandonedCamp => "abandoned_camp",
            StructureKind::WorldSpawn => "world_spawn",
            StructureKind::Dungeon => "dungeon",
            StructureKind::Ravine => "ravine",
            StructureKind::BlueIceIceberg => "blue_ice_iceberg",
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            StructureKind::Village => "Village",
            StructureKind::Stronghold => "Stronghold",
            StructureKind::DesertPyramid => "Desert Pyramid",
            StructureKind::JungleTemple => "Jungle Temple",
            StructureKind::SwampHut => "Swamp Hut",
            StructureKind::Igloo => "Igloo",
            StructureKind::OceanRuin => "Ocean Ruin",
            StructureKind::Shipwreck => "Shipwreck",
            StructureKind::Monument => "Ocean Monument",
            StructureKind::Mansion => "Woodland Mansion",
            StructureKind::Outpost => "Pillager Outpost",
            StructureKind::RuinedPortal => "Ruined Portal",
            StructureKind::RuinedPortalNether => "Ruined Portal (Nether)",
            StructureKind::AncientCity => "Ancient City",
            StructureKind::BuriedTreasure => "Buried Treasure",
            StructureKind::Mineshaft => "Mineshaft",
            StructureKind::DesertWell => "Desert Well",
            StructureKind::Geode => "Amethyst Geode",
            StructureKind::Fortress => "Nether Fortress",
            StructureKind::Bastion => "Bastion Remnant",
            StructureKind::EndCity => "End City",
            StructureKind::EndGateway => "End Gateway",
            StructureKind::EndIsland => "End Island",
            StructureKind::TrailRuins => "Trail Ruins",
            StructureKind::TrialChambers => "Trial Chambers",
            StructureKind::AbandonedCamp => "Abandoned Camp",
            StructureKind::WorldSpawn => "World Spawn",
            StructureKind::Dungeon => "Dungeon",
            StructureKind::Ravine => "Ravine",
            StructureKind::BlueIceIceberg => "Blue Ice Iceberg",
        }
    }

    pub const fn default_dimension(self) -> Dimension {
        match self {
            StructureKind::Fortress
            | StructureKind::Bastion
            | StructureKind::RuinedPortalNether => Dimension::Nether,
            StructureKind::EndCity | StructureKind::EndGateway | StructureKind::EndIsland => {
                Dimension::End
            }
            _ => Dimension::Overworld,
        }
    }

    pub const fn is_world_spawn(self) -> bool {
        matches!(self, StructureKind::WorldSpawn)
    }

    pub const fn is_non_structure(self) -> bool {
        matches!(
            self,
            StructureKind::Geode
                | StructureKind::Dungeon
                | StructureKind::Ravine
                | StructureKind::BlueIceIceberg
                | StructureKind::DesertWell
                | StructureKind::EndGateway
                | StructureKind::EndIsland
        )
    }

    pub const fn non_structure_note(self) -> Option<&'static str> {
        match self {
            StructureKind::Geode => Some(
                "Amethyst geode is a placed feature in Java, not a structure; no structure position is returned.",
            ),
            StructureKind::Dungeon => Some(
                "Dungeon (monster room) is a placed feature in Java, not a structure; no structure position is returned.",
            ),
            StructureKind::Ravine => Some(
                "Ravine is terrain carved by a carver in Java, not a structure; no structure position is returned.",
            ),
            StructureKind::BlueIceIceberg => Some(
                "Blue ice iceberg is part of the iceberg placed feature in Java, not a structure; no structure position is returned.",
            ),
            StructureKind::DesertWell => Some(
                "Desert well is a placed feature, not a structure; no structure position is returned.",
            ),
            StructureKind::EndGateway => Some(
                "End gateway is generated by the End platform/fight logic, not a structure; no structure position is returned.",
            ),
            StructureKind::EndIsland => Some(
                "End island is generated by the End biome/feature logic, not a structure; no structure position is returned.",
            ),
            _ => None,
        }
    }

    pub const fn cubiomes_type(self) -> Option<i32> {
        match self {
            StructureKind::DesertPyramid => Some(1),
            StructureKind::JungleTemple => Some(2),
            StructureKind::SwampHut => Some(3),
            StructureKind::Igloo => Some(4),
            StructureKind::Village => Some(5),
            StructureKind::OceanRuin => Some(6),
            StructureKind::Shipwreck => Some(7),
            StructureKind::Monument => Some(8),
            StructureKind::Mansion => Some(9),
            StructureKind::Outpost => Some(10),
            StructureKind::RuinedPortal => Some(11),
            StructureKind::RuinedPortalNether => Some(12),
            StructureKind::AncientCity => Some(13),
            StructureKind::BuriedTreasure => Some(14),
            StructureKind::Mineshaft => Some(15),
            StructureKind::DesertWell => Some(16),
            StructureKind::Geode => Some(17),
            StructureKind::Fortress => Some(18),
            StructureKind::Bastion => Some(19),
            StructureKind::EndCity => Some(21),
            StructureKind::EndGateway => Some(22),
            StructureKind::EndIsland => Some(23),
            StructureKind::TrailRuins => Some(24),
            StructureKind::TrialChambers => Some(25),
            StructureKind::AbandonedCamp => Some(26),
            StructureKind::Stronghold
            | StructureKind::WorldSpawn
            | StructureKind::Dungeon
            | StructureKind::Ravine
            | StructureKind::BlueIceIceberg => None,
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        let normalized = value.trim().to_ascii_lowercase().replace(['-', ' '], "_");
        match normalized.as_str() {
            "desert_temple" => Some(StructureKind::DesertPyramid),
            "witch_hut" => Some(StructureKind::SwampHut),
            "ocean_ruins" => Some(StructureKind::OceanRuin),
            "amethyst_geode" => Some(StructureKind::Geode),
            "spawn" | "worldspawn" => Some(StructureKind::WorldSpawn),
            "iceberg" | "blue_iceberg" => Some(StructureKind::BlueIceIceberg),
            _ => Self::ALL.into_iter().find(|kind| kind.id() == normalized),
        }
    }
}

impl fmt::Display for StructureKind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.label())
    }
}

impl FromStr for StructureKind {
    type Err = String;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        Self::parse(value).ok_or_else(|| format!("unknown structure: {value}"))
    }
}

pub const STRUCTURE_START: &str = "jar structure start";
pub const CANDIDATE: &str = "candidate, not confirmed";
pub const CANDIDATE_NOTE: &str = "Structures of this version are candidates, not confirmed. Place and biome fit, but MCSEEDR cannot build this version to check.";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct StructureConfig {
    pub region_size: i32,
    pub chunk_range: i32,
    pub dimension: Dimension,
    pub salt: i32,
}
