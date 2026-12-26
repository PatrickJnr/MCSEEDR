#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
#[repr(u8)]
pub enum Spray {
    #[default]
    None,
    Torch,
    SoulTorch,
    CopperTorch,
    RedstoneTorch,
    RedstoneWire,
    Repeater,
    Lever,
    Candle,
    Campfire,
    SoulCampfire,
    Fire,
    SoulFire,
    Spawner,
    TrialSpawner,
    Vault,
    BrewingStand,
    EndRod,
    EnderChest,
    NetherPortal,
    EndPortal,
    EndGateway,
    FireflyBush,
    SporeBlossom,
    Mycelium,
    CryingObsidian,
    WetSponge,
    DriedGhast,
    Stalactite,
    Icicle,
    Dust,
    Leaves,
    BubbleColumn,
    PotentSulfur,
    Waterfall,
}

impl Spray {
    pub const ALL: [Self; 35] = [
        Self::None,
        Self::Torch,
        Self::SoulTorch,
        Self::CopperTorch,
        Self::RedstoneTorch,
        Self::RedstoneWire,
        Self::Repeater,
        Self::Lever,
        Self::Candle,
        Self::Campfire,
        Self::SoulCampfire,
        Self::Fire,
        Self::SoulFire,
        Self::Spawner,
        Self::TrialSpawner,
        Self::Vault,
        Self::BrewingStand,
        Self::EndRod,
        Self::EnderChest,
        Self::NetherPortal,
        Self::EndPortal,
        Self::EndGateway,
        Self::FireflyBush,
        Self::SporeBlossom,
        Self::Mycelium,
        Self::CryingObsidian,
        Self::WetSponge,
        Self::DriedGhast,
        Self::Stalactite,
        Self::Icicle,
        Self::Dust,
        Self::Leaves,
        Self::BubbleColumn,
        Self::PotentSulfur,
        Self::Waterfall,
    ];

    pub fn is_steady(self) -> bool {
        matches!(
            self,
            Self::Campfire
                | Self::SoulCampfire
                | Self::Spawner
                | Self::TrialSpawner
                | Self::Vault
                | Self::PotentSulfur
                | Self::Waterfall
        )
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[repr(u8)]
pub enum Speck {
    Flame,
    SoulFlame,
    CopperFlame,
    Smoke,
    Lava,
    Campfire,
    EndRod,
    Portal,
    Firefly,
    Hanging,
    Falling,
    Landed,
    Rain,
    Ash,
    Glint,
    Bubble,
    BubblePop,
    SulfurBubble,
    Gas,
    GeyserBase,
    GeyserPlume,
    GeyserPoof,
    Leaf,
    CherryLeaf,
    PaleOakLeaf,
    RedPoplarLeaf,
    OrangePoplarLeaf,
    YellowPoplarLeaf,
}

pub const SPECK_FILES: [&str; 28] = [
    "flame",
    "soul_fire_flame",
    "copper_fire_flame",
    "smoke",
    "lava",
    "campfire_cosy_smoke",
    "end_rod",
    "portal",
    "firefly",
    "dripping_water",
    "falling_water",
    "landing_lava",
    "rain",
    "ash",
    "happy_villager",
    "bubble_column_up",
    "bubble_pop",
    "sulfur_bubbles",
    "noxious_gas",
    "geyser_base",
    "geyser_plume",
    "geyser_poof",
    "tinted_leaves",
    "cherry_leaves",
    "pale_oak_leaves",
    "red_poplar_leaves",
    "orange_poplar_leaves",
    "yellow_poplar_leaves",
];

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Particle {
    pub at: [f64; 3],
    pub size: f32,
    pub roll: f32,
    pub tile: u16,
    pub color: [f32; 3],
    pub alpha: f32,
    pub sky: f32,
    pub block: f32,
    pub glows: bool,
    pub wet: bool,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stored_numbers_find_their_way_back() {
        for (index, spray) in Spray::ALL.into_iter().enumerate() {
            assert_eq!(spray as usize, index);
        }
        assert_eq!(SPECK_FILES[Speck::Rain as usize], "rain");
        assert_eq!(SPECK_FILES[Speck::GeyserPoof as usize], "geyser_poof");
        assert_eq!(SPECK_FILES[Speck::Leaf as usize], "tinted_leaves");
        assert_eq!(
            SPECK_FILES[Speck::YellowPoplarLeaf as usize],
            "yellow_poplar_leaves"
        );
    }
}
