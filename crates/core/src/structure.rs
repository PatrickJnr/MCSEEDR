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
}

impl StructureKind {
    pub const ALL: [StructureKind; 25] = [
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
            StructureKind::EndCity => Some(20),
            StructureKind::EndGateway => Some(21),
            StructureKind::EndIsland => Some(22),
            StructureKind::TrailRuins => Some(23),
            StructureKind::TrialChambers => Some(24),
            StructureKind::Stronghold => None,
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        let normalized = value.trim().to_ascii_lowercase().replace(['-', ' '], "_");
        Self::ALL.into_iter().find(|kind| kind.id() == normalized)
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

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct StructureConfig {
    pub region_size: i32,
    pub chunk_range: i32,
    pub dimension: Dimension,
    pub salt: i32,
}
