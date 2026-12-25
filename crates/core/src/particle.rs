#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
#[repr(u8)]
pub enum Spray {
    #[default]
    None,
    Torch,
    RedstoneTorch,
    Candle,
    Campfire,
    Fire,
    Spawner,
    TrialSpawner,
    Vault,
    BrewingStand,
    EndRod,
    EnderChest,
    FireflyBush,
    SporeBlossom,
    Mycelium,
    CryingObsidian,
    Stalactite,
    Leaves,
    Lava,
    Ceiling,
    Waterfall,
    Spores,
}

impl Spray {
    pub const ALL: [Self; 22] = [
        Self::None,
        Self::Torch,
        Self::RedstoneTorch,
        Self::Candle,
        Self::Campfire,
        Self::Fire,
        Self::Spawner,
        Self::TrialSpawner,
        Self::Vault,
        Self::BrewingStand,
        Self::EndRod,
        Self::EnderChest,
        Self::FireflyBush,
        Self::SporeBlossom,
        Self::Mycelium,
        Self::CryingObsidian,
        Self::Stalactite,
        Self::Leaves,
        Self::Lava,
        Self::Ceiling,
        Self::Waterfall,
        Self::Spores,
    ];
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum Speck {
    Flame,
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
    Leaves,
}

pub const SPECK_FILES: [&str; 17] = [
    "flame",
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
    "tinted_leaves",
    "cherry_leaves",
    "pale_oak_leaves",
    "red_poplar_leaves",
    "orange_poplar_leaves",
    "yellow_poplar_leaves",
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stored_numbers_find_their_way_back() {
        for (index, spray) in Spray::ALL.into_iter().enumerate() {
            assert_eq!(spray as usize, index);
        }
        assert_eq!(SPECK_FILES[Speck::Rain as usize], "rain");
        assert_eq!(SPECK_FILES[Speck::Leaves as usize], "tinted_leaves");
    }
}
