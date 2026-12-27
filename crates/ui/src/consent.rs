use serde::{Deserialize, Serialize};

pub(super) const SENT: [&str; 4] = [
    "A random ID that MCSEEDR makes up when you switch this on. It says nothing about you or your computer, and you can change it at any time.",
    "The version of MCSEEDR and the family of your system: Windows, Linux or macOS.",
    "What happened: the app was started, a seed was opened, something was exported, or a feature such as the map was used for the first time since the start.",
    "Only if you also allow it: the number of each seed you open, except those of worlds that you opened from a folder. Anyone with that number can build the same world, so leave this off for private seeds and for servers you play on.",
];
pub(super) const NEVER_SENT: &str = "Never sent: names, files, folders, hardware details, the text you typed as a seed, places, coordinates, anything from your Minecraft worlds including their seeds, or anything from a Minecraft account.";
pub(super) const YOUNG: &str = "If you are under 13, ask a parent before you switch this on.";
pub(super) const STORED: [&str; 4] = [
    "The server adds the time of arrival. Single entries are deleted after 90 days. After that only totals without any ID remain: how often something happened each day, by version and system, and how often a readable seed was opened.",
    "Your ID is kept with the times of its first and last entry, the version and the system. It is deleted 90 days after the last entry.",
    "A seed number is kept in readable form only after three different IDs have opened it. Until then the server keeps only a scrambled form of it.",
    "Your IP address is not stored with the statistics. The server keeps a scrambled form of it for up to two days to stop floods. Cloudflare and the web host keep their own access logs, as for every website.",
];
pub(super) const STOPPING: &str = "Switching this off stops all sending at once. \"Delete my data\" removes everything stored under your ID.";
pub(super) const WEBSITE: &str = "https://mcseedr.grimtech.co.uk";

const OFF: &str = "Others see nothing, and MCSEEDR does not contact Discord.";
const HIDE_SEED: &str = "Others see what you are doing (for example: Exploring a world), the dimension, whether it is the 3D view or the map, and how long this world has been open. They do not see the seed or the biome.";
const SHOW_SEED: &str = "Others also see the number of the seed and the biome around you (for example: Exploring seed 2013921, Cherry Grove, Overworld).";
pub(super) const NEVER_SHOWN: &str = "Never shown: your position, the text you typed as a seed, the seeds of worlds that you opened from a folder, names and files. MCSEEDR only talks to the Discord app on your own computer, and the status ends when you close MCSEEDR. It is separate from the usage statistics: neither switches the other on.";

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub enum PresenceMode {
    #[default]
    Off,
    HideSeed,
    ShowSeed,
}

impl PresenceMode {
    pub(super) fn promise(self) -> &'static str {
        match self {
            Self::Off => OFF,
            Self::HideSeed => HIDE_SEED,
            Self::ShowSeed => SHOW_SEED,
        }
    }
}

pub(super) const DISCORD: [(PresenceMode, &str, &str); 3] = [
    (PresenceMode::Off, "Off", "Discord shows nothing"),
    (PresenceMode::HideSeed, "Hide seed", "Exploring a world"),
    (
        PresenceMode::ShowSeed,
        "Show seed",
        "Exploring seed 2013921",
    ),
];
