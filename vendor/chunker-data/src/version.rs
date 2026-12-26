use std::fmt;

/// Minecraft Java Edition versions supported by chunker-worldgen, oldest first.
///
/// Versions are ordered, so code that depends on one reads `version >= McVersion::V26_4`. Hotfixes
/// that generate the same world share the tables of their release ([`McVersion::release`]) and
/// differ only in the data version and the server jar.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
#[non_exhaustive]
pub enum McVersion {
    V1_18_2,
    V1_19,
    V1_19_2,
    V1_19_3,
    V1_19_4,
    V1_20_1,
    V1_20_4,
    V1_20_6,
    V1_21_1,
    V1_21_3,
    V1_21_4,
    V1_21_5,
    V1_21_6,
    V1_21_7,
    V1_21_8,
    V1_21_9,
    V1_21_10,
    V1_21_11,
    V26_1,
    V26_2,
    V26_3,
    V26_4,
    V26_4_1,
}

impl McVersion {
    pub const LATEST: McVersion = McVersion::V26_4_1;
    pub const ALL: &'static [McVersion] = &[
        McVersion::V1_18_2,
        McVersion::V1_19,
        McVersion::V1_19_2,
        McVersion::V1_19_3,
        McVersion::V1_19_4,
        McVersion::V1_20_1,
        McVersion::V1_20_4,
        McVersion::V1_20_6,
        McVersion::V1_21_1,
        McVersion::V1_21_3,
        McVersion::V1_21_4,
        McVersion::V1_21_5,
        McVersion::V1_21_6,
        McVersion::V1_21_7,
        McVersion::V1_21_8,
        McVersion::V1_21_9,
        McVersion::V1_21_10,
        McVersion::V1_21_11,
        McVersion::V26_1,
        McVersion::V26_2,
        McVersion::V26_3,
        McVersion::V26_4,
        McVersion::V26_4_1,
    ];

    pub fn id(self) -> &'static str {
        match self {
            McVersion::V1_18_2 => "1.18.2",
            McVersion::V1_19 => "1.19",
            McVersion::V1_19_2 => "1.19.2",
            McVersion::V1_19_3 => "1.19.3",
            McVersion::V1_19_4 => "1.19.4",
            McVersion::V1_20_1 => "1.20.1",
            McVersion::V1_20_4 => "1.20.4",
            McVersion::V1_20_6 => "1.20.6",
            McVersion::V1_21_1 => "1.21.1",
            McVersion::V1_21_3 => "1.21.3",
            McVersion::V1_21_4 => "1.21.4",
            McVersion::V1_21_5 => "1.21.5",
            McVersion::V1_21_6 => "1.21.6",
            McVersion::V1_21_7 => "1.21.7",
            McVersion::V1_21_8 => "1.21.8",
            McVersion::V1_21_9 => "1.21.9",
            McVersion::V1_21_10 => "1.21.10",
            McVersion::V1_21_11 => "1.21.11",
            McVersion::V26_1 => "26.1",
            McVersion::V26_2 => "26.2",
            McVersion::V26_3 => "26.3",
            McVersion::V26_4 => "26.4",
            McVersion::V26_4_1 => "26.4.1",
        }
    }

    /// `SharedConstants.WORLD_VERSION` / chunk `DataVersion`.
    pub fn data_version(self) -> i32 {
        match self {
            McVersion::V1_18_2 => 2975,
            McVersion::V1_19 => 3105,
            McVersion::V1_19_2 => 3120,
            McVersion::V1_19_3 => 3218,
            McVersion::V1_19_4 => 3337,
            McVersion::V1_20_1 => 3465,
            McVersion::V1_20_4 => 3700,
            McVersion::V1_20_6 => 3839,
            McVersion::V1_21_1 => 3955,
            McVersion::V1_21_3 => 4082,
            McVersion::V1_21_4 => 4189,
            McVersion::V1_21_5 => 4325,
            McVersion::V1_21_6 => 4435,
            McVersion::V1_21_7 => 4438,
            McVersion::V1_21_8 => 4440,
            McVersion::V1_21_9 => 4554,
            McVersion::V1_21_10 => 4556,
            McVersion::V1_21_11 => 4671,
            McVersion::V26_1 => 4786,
            McVersion::V26_2 => 4903,
            McVersion::V26_3 => 5023,
            McVersion::V26_4 => 5136,
            McVersion::V26_4_1 => 5141,
        }
    }

    /// The version whose generator and block tables this one uses: itself, or for a hotfix the
    /// release it fixes.
    pub fn release(self) -> McVersion {
        match self {
            McVersion::V1_19_2 => McVersion::V1_19,
            McVersion::V26_4_1 => McVersion::V26_4,
            v => v,
        }
    }

    /// The version whose rules drive a world of the game version `s`. A snapshot, any id with a
    /// dash, has those of the release it leads to, or of the newest release while that one is not
    /// known.
    pub fn parse(s: &str) -> Option<Self> {
        let known = |id: &str| Self::ALL.iter().copied().find(|v| v.id() == id);
        match s {
            "1.20" => Some(McVersion::V1_20_6),
            "1.18" => Some(McVersion::V1_18_2),
            _ => match s.split_once('-') {
                Some((release, _)) => known(release).or(Some(Self::LATEST)),
                None => known(s),
            },
        }
    }

    pub fn from_data_version(data_version: i32) -> Option<Self> {
        Self::ALL
            .iter()
            .copied()
            .find(|v| v.data_version() == data_version)
    }
}

impl fmt::Display for McVersion {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.id())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lookups_round_trip() {
        for &v in McVersion::ALL {
            assert_eq!(McVersion::parse(v.id()), Some(v));
            assert_eq!(McVersion::from_data_version(v.data_version()), Some(v));
            assert_eq!(v.release().release(), v.release());
        }
        assert_eq!(McVersion::parse("26.4-snapshot-10"), Some(McVersion::V26_4));
        assert_eq!(McVersion::parse("26.4.1-rc-1"), Some(McVersion::V26_4_1));
        assert_eq!(McVersion::parse("99.1-pre-2"), Some(McVersion::LATEST));
        assert_eq!(McVersion::parse("25w14a"), None);
        assert!(McVersion::ALL.is_sorted());
        assert_eq!(McVersion::ALL.last(), Some(&McVersion::LATEST));
    }
}
