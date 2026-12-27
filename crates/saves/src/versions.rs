use crate::nbt::Tag;
use mcseedr_core::Edition;
use mcseedr_core::version::{default_version, find, for_edition, manifest_id, snapshot_release};

pub(crate) const DATA_VERSIONS: [(i64, &str); 33] = [
    (184, "1.9"),
    (512, "1.10"),
    (922, "1.11"),
    (1343, "1.12"),
    (1631, "1.13"),
    (1976, "1.14"),
    (2230, "1.15"),
    (2567, "1.16.1"),
    (2586, "1.16"),
    (2730, "1.17"),
    (2975, "1.18"),
    (3105, "1.19"),
    (3120, "1.19.2"),
    (3218, "1.19.3"),
    (3337, "1.19.4"),
    (3465, "1.20.1"),
    (3700, "1.20.4"),
    (3839, "1.20"),
    (3955, "1.21.1"),
    (4082, "1.21.3"),
    (4189, "1.21.4"),
    (4325, "1.21.5"),
    (4435, "1.21.6"),
    (4438, "1.21.7"),
    (4440, "1.21.8"),
    (4554, "1.21.9"),
    (4556, "1.21.10"),
    (4671, "1.21.11"),
    (4786, "26.1"),
    (4903, "26.2"),
    (5023, "26.3"),
    (5136, "26.4"),
    (5141, "26.4.1"),
];

const TWINS: [(Numbers, Numbers); 6] = [
    ([1, 19, 1], [1, 19, 2]),
    ([1, 20, 0], [1, 20, 1]),
    ([1, 20, 3], [1, 20, 4]),
    ([1, 20, 5], [1, 20, 6]),
    ([1, 21, 0], [1, 21, 1]),
    ([1, 21, 2], [1, 21, 3]),
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Fit {
    Same,
    Near,
    Newer,
    Guess,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Choice {
    pub id: String,
    pub fit: Fit,
}

type Numbers = [u32; 3];

fn numbers(name: &str) -> Option<Numbers> {
    let mut parts = name.split('.');
    let mut next = || parts.next().map(str::parse).transpose().ok();
    let numbers = [next()??, next()??, next()?.unwrap_or(0)];
    parts.next().is_none().then_some(numbers)
}

fn snapshot_id(name: &str) -> Option<String> {
    const KINDS: [(&str, &str); 3] = [
        (" Snapshot ", "-snapshot-"),
        (" Pre-Release ", "-pre-"),
        (" Release Candidate ", "-rc-"),
    ];
    let id = KINDS
        .iter()
        .fold(name.to_string(), |id, (from, to)| id.replace(from, to));
    snapshot_release(&id)?;
    Some(id)
}

pub(crate) fn bedrock_name(data: &Tag) -> Option<String> {
    let numbers = data.get("lastOpenedWithVersion")?.items();
    let numbers: Vec<i64> = numbers.iter().filter_map(Tag::whole).take(3).collect();
    let [one, two, three] = numbers[..] else {
        return None;
    };
    Some(format!("{one}.{two}.{three}"))
}

pub(crate) fn choose(
    edition: Edition,
    name: Option<&str>,
    data_version: Option<i64>,
    data: &Tag,
) -> Choice {
    let choice = |id: &str, fit| Choice {
        id: id.to_string(),
        fit,
    };
    if edition == Edition::Java
        && let Some(id) = name.and_then(snapshot_id)
    {
        return choice(&id, Fit::Same);
    }
    if let Some(choice) = name
        .and_then(numbers)
        .and_then(|saved| closest(edition, saved))
    {
        return choice;
    }
    if edition == Edition::Bedrock {
        let newest = for_edition(edition)
            .last()
            .unwrap_or(default_version(edition));
        return choice(newest.id, Fit::Guess);
    }
    if let Some(saved) = data_version {
        let later = DATA_VERSIONS.iter().find(|(known, _)| *known >= saved);
        return match later {
            Some((known, id)) if *known == saved => choice(id, Fit::Same),
            Some((_, id)) => choice(id, Fit::Near),
            None => choice(default_version(edition).id, Fit::Newer),
        };
    }
    choice(guess(data), Fit::Guess)
}

fn closest(edition: Edition, saved: Numbers) -> Option<Choice> {
    let known = for_edition(edition).filter_map(|entry| {
        let full = match edition {
            Edition::Java => manifest_id(entry.id)?,
            Edition::Bedrock => entry.id.to_string(),
        };
        Some((numbers(&full)?, entry.id))
    });
    let mut known: Vec<(Numbers, &str)> = known.collect();
    known.sort();
    let family = known
        .iter()
        .filter(|(version, _)| version[..2] == saved[..2]);
    let family: Vec<_> = family.collect();
    let later = family.iter().find(|(version, _)| version[2] >= saved[2]);
    let (version, id, fit) = match (later.or(family.last()), known.last()?) {
        (Some((version, id)), _) => (*version, *id, Fit::Near),
        (None, (newest, id)) if saved > *newest => (*newest, *id, Fit::Newer),
        _ => {
            let (version, id) = known.iter().find(|(version, _)| *version >= saved)?;
            (*version, *id, Fit::Near)
        }
    };
    let same = match edition {
        Edition::Java => version == saved || TWINS.contains(&(saved, version)),
        Edition::Bedrock => version == saved || fit == Fit::Near,
    };
    Some(Choice {
        id: id.to_string(),
        fit: if same { Fit::Same } else { fit },
    })
}

fn guess(data: &Tag) -> &'static str {
    let has = |name| data.get(name).is_some();
    let rules = data.get("GameRules");
    let guess = match () {
        () if has("Difficulty") => "1.8",
        () if rules.is_some_and(|rules| rules.get("doDaylightCycle").is_some()) => "1.7",
        () if rules.is_some() => "1.5",
        () if has("allowCommands") => "1.3",
        () if has("generatorVersion") => "1.2",
        () if has("generatorName") => "1.1",
        () if has("hardcore") => "1.0",
        () if has("GameType") => "b1.8",
        () => "b1.7",
    };
    find(Edition::Java, guess).map_or(guess, |entry| entry.id)
}
