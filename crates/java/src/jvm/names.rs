use rustc_hash::FxHashMap;
use std::sync::Arc;

const TABLE: &str = include_str!("names.txt");

type Pairs = Vec<(Arc<str>, Arc<str>)>;

#[derive(Debug, Default)]
pub(crate) struct Names {
    classes: FxHashMap<String, Arc<str>>,
    members: FxHashMap<String, Pairs>,
    plain: bool,
}

impl Names {
    pub(crate) fn open<'a>(version: &str, files: impl Iterator<Item = &'a str>) -> Option<Self> {
        let mut names = Self::default();
        for file in files {
            let Some(path) = file.strip_suffix(".class") else {
                continue;
            };
            let short = path.rsplit('/').next().unwrap_or(path);
            names.plain |= short == "EntityRenderers";
            let known = names.classes.get(short);
            if known.is_none_or(|known| path.len() < known.len()) && !path.contains("/references/")
            {
                names.classes.insert(short.to_string(), path.into());
            }
        }
        let mut lines = TABLE.lines();
        let column = lines.next()?.split('\t').position(|name| name == version);
        let Some(column) = column else {
            return names.plain.then_some(names);
        };
        for line in lines {
            let mut cells = line.split('\t');
            let (Some(key), Some(cell)) = (cells.next(), cells.nth(column - 1)) else {
                continue;
            };
            if cell.is_empty() {
                continue;
            }
            if key.contains('.') {
                let known = names.members.entry(key.to_string()).or_default();
                known.extend(cell.split(' ').map(|part| {
                    let split = part.find(['(', '=']).unwrap_or(part.len());
                    (part[..split].into(), part[split..].into())
                }));
            } else {
                names.classes.insert(key.to_string(), cell.into());
            }
        }
        Some(names)
    }

    pub(crate) fn class(&self, short: &str) -> Option<Arc<str>> {
        self.classes.get(short).cloned()
    }

    pub(crate) fn member(&self, key: &str) -> Pairs {
        if let Some(known) = self.members.get(key) {
            return known.clone();
        }
        let name = key.split_once('.').map_or(key, |(_, name)| name);
        match self.plain || name == "<init>" {
            true => vec![(name.into(), "".into())],
            false => Vec::new(),
        }
    }

    pub(crate) fn clear(&self, owner: &str, real: &str) -> Option<String> {
        if self.plain {
            return Some(real.to_string());
        }
        let found = self.members.iter().find(|(key, known)| {
            key.split_once('.').is_some_and(|(class, _)| class == owner)
                && known.iter().any(|(name, _)| **name == *real)
        });
        found.and_then(|(key, _)| Some(key.split_once('.')?.1.to_string()))
    }
}
