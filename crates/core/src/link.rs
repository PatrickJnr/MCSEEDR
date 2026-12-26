use crate::version::{VersionEntry, default_version, for_edition, manifest_id};
use crate::{Dimension, Edition};
use std::fmt;
use thiserror::Error;

pub const LINK_SCHEME: &str = "mcseedr";
pub const LINK_LIMIT: usize = 512;
pub const LINK_REACH: i32 = 30_000_000;
const SEED_ROUTE: &str = "seed";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SeedLink {
    pub seed: i64,
    pub at: Option<[i32; 2]>,
    pub dimension: Dimension,
    pub version: &'static str,
}

#[derive(Debug, Error, Clone, Copy, PartialEq, Eq)]
pub enum LinkNotice {
    #[error(
        "The link asks for a version that MCSEEDR does not have, so this is Java {}.",
        default_version(Edition::Java).id
    )]
    Version,
    #[error("The link names an unknown dimension, so this is the Overworld.")]
    Dimension,
    #[error("The coordinates in the link cannot be used, so you start at the world spawn.")]
    Place,
}

#[derive(Debug, Error, Clone, Copy, PartialEq, Eq)]
pub enum LinkError {
    #[error("That link is too long to be from MCSEEDR. Nothing was opened.")]
    TooLong,
    #[error("That link is damaged or not meant for MCSEEDR. Nothing was opened.")]
    Unreadable,
    #[error("That link leads to a page this MCSEEDR does not have. Nothing was opened.")]
    Route,
    #[error("The seed in that link is not a whole number Minecraft can use. Nothing was opened.")]
    Seed,
}

impl fmt::Display for SeedLink {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(out, "{LINK_SCHEME}://{SEED_ROUTE}/{}?", self.seed)?;
        if let Some([x, z]) = self.at {
            write!(out, "x={x}&z={z}&")?;
        }
        let version = manifest_id(self.version).unwrap_or_else(|| self.version.to_string());
        write!(out, "dim={}&v={version}", self.dimension.id())
    }
}

pub fn is_link(text: &str) -> bool {
    scheme_and_rest(text).is_some()
}

fn scheme_and_rest(text: &str) -> Option<&str> {
    let (scheme, rest) = text.split_once(':')?;
    scheme.eq_ignore_ascii_case(LINK_SCHEME).then_some(rest)
}

fn linkable(id: &str) -> Option<&'static VersionEntry> {
    let named = |entry: &&VersionEntry| {
        entry.id.eq_ignore_ascii_case(id)
            || manifest_id(entry.id).is_some_and(|name| name.eq_ignore_ascii_case(id))
    };
    for_edition(Edition::Java).find(named)
}

fn decode(text: &str) -> Option<String> {
    let mut bytes = Vec::with_capacity(text.len());
    let mut rest = text.as_bytes();
    while let [first, tail @ ..] = rest {
        rest = tail;
        if *first != b'%' {
            bytes.push(*first);
            continue;
        }
        let [high, low, tail @ ..] = rest else {
            return None;
        };
        let digit = |byte: u8| char::from(byte).to_digit(16);
        bytes.push((digit(*high)? * 16 + digit(*low)?) as u8);
        rest = tail;
    }
    let decoded = String::from_utf8(bytes).ok()?;
    (!decoded.chars().any(char::is_control)).then_some(decoded)
}

fn whole_number<T: std::str::FromStr>(text: &str) -> Option<T> {
    let digits = text.strip_prefix('-').unwrap_or(text);
    let plain = !digits.is_empty() && digits.bytes().all(|byte| byte.is_ascii_digit());
    plain.then(|| text.parse().ok()).flatten()
}

fn coordinate(text: &str) -> Option<i32> {
    whole_number(text).filter(|at| (-LINK_REACH..=LINK_REACH).contains(at))
}

impl SeedLink {
    pub fn can_carry(edition: Edition, version: &str) -> Option<&'static str> {
        (edition == Edition::Java)
            .then(|| linkable(version))
            .flatten()
            .map(|entry| entry.id)
    }

    pub fn parse(text: &str) -> Result<(Self, Vec<LinkNotice>), LinkError> {
        if text.len() > LINK_LIMIT {
            return Err(LinkError::TooLong);
        }
        let printable = |byte: u8| byte.is_ascii_graphic() && !matches!(byte, b'"' | b'\\' | b'#');
        if !text.bytes().all(printable) {
            return Err(LinkError::Unreadable);
        }
        let rest = scheme_and_rest(text).and_then(|rest| rest.strip_prefix("//"));
        let rest = rest.ok_or(LinkError::Unreadable)?;
        let (path, query) = rest.split_once('?').unwrap_or((rest, ""));
        let (route, seed) = path.split_once('/').unwrap_or((path, ""));
        let mut asked: [Option<String>; 4] = Default::default();
        for pair in query.split('&') {
            let (name, value) = pair.split_once('=').unwrap_or((pair, ""));
            let name = decode(name).ok_or(LinkError::Unreadable)?;
            let value = decode(value).ok_or(LinkError::Unreadable)?;
            if [&name, &value]
                .iter()
                .any(|part| part.contains([':', '/', '\\']))
            {
                return Err(LinkError::Unreadable);
            }
            let known = ["x", "z", "dim", "v"]
                .iter()
                .position(|known| *known == name);
            if let Some(slot) = known {
                asked[slot].get_or_insert(value);
            }
        }
        let seed = decode(seed).ok_or(LinkError::Unreadable)?;
        if !route.eq_ignore_ascii_case(SEED_ROUTE) {
            return Err(LinkError::Route);
        }
        let seed = whole_number(&seed).ok_or(LinkError::Seed)?;

        let mut notices = Vec::new();
        let [x, z, dimension, version] = asked;
        let version = match version.map(|id| linkable(&id)) {
            Some(Some(entry)) => entry.id,
            missing => {
                notices.extend(missing.is_some().then_some(LinkNotice::Version));
                default_version(Edition::Java).id
            }
        };
        let dimension = match dimension.map(|id| {
            let mut all = Dimension::ALL.into_iter();
            all.find(|known| known.id().eq_ignore_ascii_case(&id))
        }) {
            Some(Some(dimension)) => dimension,
            missing => {
                notices.extend(missing.is_some().then_some(LinkNotice::Dimension));
                Dimension::Overworld
            }
        };
        let given = x.is_some() || z.is_some();
        let at = x
            .zip(z)
            .and_then(|(x, z)| Some([coordinate(&x)?, coordinate(&z)?]));
        notices.extend((given && at.is_none()).then_some(LinkNotice::Place));
        let link = Self {
            seed,
            at,
            dimension,
            version,
        };
        Ok((link, notices))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn opened(text: &str) -> (SeedLink, Vec<LinkNotice>) {
        SeedLink::parse(text).unwrap_or_else(|error| panic!("{text}: {error}"))
    }

    fn refused(text: &str, error: LinkError) {
        assert_eq!(SeedLink::parse(text), Err(error), "{text:?}");
    }

    #[test]
    fn a_full_link_opens_everything_it_names() {
        let (link, notices) = opened("mcseedr://seed/-42?x=-120&z=3000&dim=nether&v=1.21.4");
        let wanted = SeedLink {
            seed: -42,
            at: Some([-120, 3000]),
            dimension: Dimension::Nether,
            version: "1.21.4",
        };
        assert_eq!((link, notices), (wanted, Vec::new()));
        assert_eq!(
            link.to_string(),
            "mcseedr://seed/-42?x=-120&z=3000&dim=nether&v=1.21.4"
        );
    }

    #[test]
    fn a_bare_seed_opens_at_spawn_in_the_default_version() {
        for text in [
            "mcseedr://seed/7",
            "mcseedr://seed/7?",
            "MCSEEDR://Seed/007?&&",
        ] {
            let (link, notices) = opened(text);
            assert_eq!((link.seed, link.at), (7, None));
            assert_eq!(link.dimension, Dimension::Overworld);
            assert_eq!(link.version, crate::DEFAULT_JAVA_VERSION);
            assert!(notices.is_empty(), "{text}");
        }
    }

    #[test]
    fn seeds_are_whole_numbers_of_64_bits() {
        for seed in [0, 1, -1, i64::MIN, i64::MAX] {
            assert_eq!(opened(&format!("mcseedr://seed/{seed}")).0.seed, seed);
        }
        assert_eq!(opened("mcseedr://seed/%2D%31").0.seed, -1);
        for seed in [
            "",
            "-",
            "--1",
            "+1",
            "1.0",
            "1e3",
            "0x10",
            "1_000",
            "1,000",
            "1%20",
            "1/",
            "1/2",
            "..",
            "../1",
            "%2e%2e%2f1",
            "%252D1",
            "abc",
            "12abc",
            "NaN",
            "%EF%BC%91",
            "%D9%A1",
            "9223372036854775808",
            "-9223372036854775809",
            "99999999999999999999999999999999999999999999",
        ] {
            refused(&format!("mcseedr://seed/{seed}"), LinkError::Seed);
        }
        refused("mcseedr://seed", LinkError::Seed);
        refused("mcseedr://seed?x=1&z=1", LinkError::Seed);
    }

    #[test]
    fn coordinates_come_in_pairs_and_stay_inside_the_world() {
        let edge = "mcseedr://seed/1?x=30000000&z=-30000000";
        assert_eq!(opened(edge).0.at, Some([30_000_000, -30_000_000]));
        for query in [
            "x=1",
            "z=1",
            "x=1&z=",
            "x=&z=",
            "x=30000001&z=0",
            "x=0&z=-30000001",
            "x=99999999999&z=0",
            "x=1.5&z=2",
            "x=0x1&z=2",
            "x=+1&z=2",
            "x=1e3&z=2",
            "x=bad&x=1&z=2",
            "X=1&z=2",
        ] {
            let (link, notices) = opened(&format!("mcseedr://seed/1?{query}"));
            assert_eq!(link.at, None, "{query}");
            assert_eq!(notices, [LinkNotice::Place], "{query}");
        }
    }

    #[test]
    fn only_listed_versions_and_dimensions_count() {
        for entry in for_edition(Edition::Java) {
            let name = manifest_id(entry.id).unwrap();
            for id in [entry.id, &name] {
                let (link, notices) = opened(&format!("mcseedr://seed/1?v={id}"));
                assert_eq!((link.version, notices.len()), (entry.id, 0), "{id}");
            }
        }
        for dimension in Dimension::ALL {
            let (link, notices) = opened(&format!("mcseedr://seed/1?dim={}", dimension.id()));
            assert_eq!((link.dimension, notices.len()), (dimension, 0));
        }
        for version in [
            "",
            "9.9",
            "latest",
            "26.5-snapshot-1",
            "1.21.4%20",
            "1.21.4;calc",
        ] {
            let (link, notices) = opened(&format!("mcseedr://seed/1?v={version}"));
            assert_eq!(link.version, crate::DEFAULT_JAVA_VERSION);
            assert_eq!(notices, [LinkNotice::Version], "{version}");
        }
        for dimension in ["", "the_end", "twilight", "-1"] {
            let (link, notices) = opened(&format!("mcseedr://seed/1?dim={dimension}"));
            assert_eq!(link.dimension, Dimension::Overworld);
            assert_eq!(notices, [LinkNotice::Dimension], "{dimension}");
        }
        assert!(SeedLink::can_carry(Edition::Bedrock, "1.21").is_none());
        assert!(SeedLink::can_carry(Edition::Java, "26.5-snapshot-1").is_none());
        assert_eq!(SeedLink::can_carry(Edition::Java, "1.18.2"), Some("1.18"));
    }

    #[test]
    fn the_first_of_a_repeated_parameter_wins_and_unknown_ones_are_ignored() {
        let text = "mcseedr://seed/5?x=1&x=2&utm=a,b&z=3&z=4&dim=end&dim=nether&v=1.20.1&v=1.19";
        let (link, notices) = opened(text);
        assert_eq!(link.at, Some([1, 3]));
        assert_eq!((link.dimension, link.version), (Dimension::End, "1.20.1"));
        assert!(notices.is_empty());
    }

    #[test]
    fn hostile_links_open_nothing() {
        for text in [
            "",
            "mcseedr:",
            "mcseedr:/seed/1",
            "mcseedr:seed/1",
            "http://seed/1",
            "https://example.com/?u=mcseedr://seed/1",
            "file:///C:/Windows",
            " mcseedr://seed/1",
            "mcseedr://seed/1 ",
            "mcseedr://seed/1\n",
            "mcseedr://seed/1\0",
            "mcseedr://seed/1%00",
            "mcseedr://seed/1?x=%0A&z=1",
            "mcseedr://seed/1\" --export C:\\x",
            "mcseedr://seed/1\\..\\..",
            "mcseedr://seed/1#x",
            "mcseedr://seed/1%",
            "mcseedr://seed/1%2",
            "mcseedr://seed/1%zz",
            "mcseedr://seed/%ff",
            "mcseedr://seed/1?other=%",
            "mcseedr://seed/1?other=%C3%28",
            "mcseedr://seed/1?next=https://example.com",
            "mcseedr://seed/1?next=https%3A%2F%2Fexample.com",
            "mcseedr://seed/1?v=mcseedr%3A%2F%2Fseed%2F2",
            "mcseedr://seed/1?v=..%2F..%2Fx",
            "mcseedr://seed/1?v=C:%5Cx",
            "mcseedr://seed/1?javascript:alert(1)",
            "mcseedr://seed/\u{0661}",
            "mcseedr://seed/1?dim=\u{1f600}",
        ] {
            refused(text, LinkError::Unreadable);
        }
        for text in [
            "mcseedr://",
            "mcseedr:///1",
            "mcseedr://open/1",
            "mcseedr://seeds/1",
            "mcseedr://user:secret@seed/1",
            "mcseedr://user@seed/1",
            "mcseedr://seed:80/1",
            "mcseedr://seed./1",
            "mcseedr://%73eed/1",
            "mcseedr://../seed/1",
            "mcseedr://settings/update?now=1",
        ] {
            refused(text, LinkError::Route);
        }
        let long = format!("mcseedr://seed/1?a={}", "b".repeat(LINK_LIMIT));
        refused(&long, LinkError::TooLong);
        let zeros = format!("mcseedr://seed/{}1", "0".repeat(LINK_LIMIT - 16));
        assert_eq!(zeros.len(), LINK_LIMIT);
        assert_eq!(opened(&zeros).0.seed, 1);
    }

    #[test]
    fn links_survive_the_way_through_text() {
        for entry in for_edition(Edition::Java) {
            for dimension in Dimension::ALL {
                for at in [None, Some([0, -7]), Some([-LINK_REACH, LINK_REACH])] {
                    let link = SeedLink {
                        seed: i64::MIN,
                        at,
                        dimension,
                        version: entry.id,
                    };
                    let text = link.to_string();
                    assert!(text.len() < 100, "{text}");
                    assert_eq!(opened(&text), (link, Vec::new()));
                }
            }
        }
    }

    #[test]
    fn random_damage_never_panics() {
        let mut state = 0x9e37_79b9_7f4a_7c15_u64;
        let mut roll = move |sides: usize| {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            (state % sides as u64) as usize
        };
        let pieces = [
            "mcseedr",
            "MCSEEDR",
            ":",
            "/",
            "//",
            "seed",
            "?",
            "&",
            "=",
            "x",
            "z",
            "dim",
            "v",
            "-",
            "+",
            "0",
            "7",
            "9223372036854775808",
            "30000000",
            "1.5",
            "0x1F",
            "1e9",
            "nether",
            "end",
            "1.21.4",
            "26.4.1",
            "%",
            "%2",
            "%2D",
            "%00",
            "%25",
            "%C3%A9",
            "%FF",
            "\0",
            " ",
            "\"",
            "\\",
            "..",
            "@",
            "#",
            "\u{e9}",
            "\u{1f30d}",
            "\u{202e}",
            "https://a.b",
            "file:",
            "\r\n",
        ];
        let base = "mcseedr://seed/-123456789?x=-1200&z=88&dim=nether&v=1.21.4";
        let mut good = 0;
        for round in 0..200_000 {
            let text: String = match round % 3 {
                0 => (0..roll(14)).map(|_| pieces[roll(pieces.len())]).collect(),
                1 => {
                    let mut letters: Vec<char> = base.chars().collect();
                    for _ in 0..=roll(3) {
                        let at = roll(letters.len());
                        match roll(3) {
                            0 => drop(letters.remove(at)),
                            1 => letters.insert(at, char::from(roll(256) as u8)),
                            _ => letters[at] = char::from(roll(128) as u8),
                        }
                    }
                    letters.into_iter().collect()
                }
                _ => {
                    let bytes: Vec<u8> = (0..roll(700)).map(|_| roll(256) as u8).collect();
                    let noise = String::from_utf8_lossy(&bytes).into_owned();
                    format!("mcseedr://seed/{}{noise}", roll(100))
                }
            };
            if let Ok((link, _)) = SeedLink::parse(&text) {
                good += 1;
                assert_eq!(opened(&link.to_string()), (link, Vec::new()), "{text:?}");
                let inside = |at: &i32| (-LINK_REACH..=LINK_REACH).contains(at);
                assert!(link.at.is_none_or(|at| at.iter().all(inside)), "{text:?}");
            }
        }
        assert!(
            good > 1_000,
            "only {good} of the damaged links were still readable"
        );
    }
}
