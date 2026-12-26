use super::*;
use crate::jvm::{Value as Java, Vm, names::Names, unpack};
use chunker_worldgen::biome::climate::{Parameter, ParameterPoint};
use std::io::Cursor;

const CLASSES: &str = include_str!("generator-classes.txt");
const LAYOUT_FUEL: u64 = 100_000_000;

type Layout = Vec<(ParameterPoint, Identifier)>;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SnapshotReport {
    pub id: String,
    pub rules: &'static str,
    pub changed: Vec<String>,
    pub new_blocks: Vec<(String, String)>,
    pub left_out: Vec<(String, String)>,
    pub broken: Vec<(Dimension, String)>,
}

pub(crate) struct Snapshot {
    id: String,
    changed: Vec<String>,
    new_blocks: Vec<(Identifier, Identifier)>,
    pub(crate) layout: Option<Layout>,
}

impl Snapshot {
    pub(crate) fn read(
        id: String,
        jar: &Arc<[u8]>,
        rules: McVersion,
        new_blocks: Vec<(Identifier, Identifier)>,
    ) -> Result<Self> {
        let changed = changed_classes(jar, rules)?;
        let own_layout = changed
            .iter()
            .any(|name| ["OverworldBiomeBuilder", "Climate"].contains(&name.as_str()));
        let layout = own_layout.then(|| {
            overworld_layout(jar, &id).with_context(|| format!("reading the biome layout of {id}"))
        });
        Ok(Self {
            layout: layout.transpose()?,
            id,
            changed,
            new_blocks,
        })
    }
}

impl Java263Data {
    pub fn snapshot_id(&self) -> Option<&str> {
        self.snapshot.as_ref().map(|snapshot| snapshot.id.as_str())
    }

    pub fn snapshot_report(self: &Arc<Self>) -> Option<SnapshotReport> {
        let snapshot = self.snapshot.as_ref()?;
        let broken = |dimension| {
            let error = self
                .build_generator(Seed::from_signed(0), dimension)
                .err()?;
            Some((dimension, format!("{error:#}")))
        };
        let broken = Dimension::ALL.into_iter().filter_map(broken).collect();
        let path = |id: &Identifier| id.path().to_string();
        let blocks = snapshot.new_blocks.iter();
        Some(SnapshotReport {
            id: snapshot.id.clone(),
            rules: self.version.id(),
            changed: snapshot.changed.clone(),
            new_blocks: blocks.map(|(new, like)| (path(new), path(like))).collect(),
            left_out: self.registries.packs.left_out(),
            broken,
        })
    }
}

fn is_generator(path: &str) -> bool {
    let homes = [
        "world/level/levelgen/",
        "world/level/biome/",
        "util/valueproviders/",
        "server/level/WorldGenRegion",
    ];
    path.strip_prefix("net/minecraft/").is_some_and(|rest| {
        rest.ends_with(".class") && homes.iter().any(|home| rest.starts_with(home))
    })
}

fn class_mark(path: &str, crc: u32) -> u32 {
    let text = format!("{path} {crc:08x}");
    text.bytes().fold(0x811c_9dc5, |hash, byte| {
        (hash ^ u32::from(byte)).wrapping_mul(0x0100_0193)
    })
}

fn changed_classes(jar: &Arc<[u8]>, rules: McVersion) -> Result<Vec<String>> {
    let release = rules.release().id();
    let known = CLASSES
        .lines()
        .find_map(|line| line.strip_prefix(release)?.strip_prefix(' '))
        .with_context(|| format!("no generator classes of {release} to compare with"))?;
    let known: HashSet<u32> = known
        .split(' ')
        .map(|mark| u32::from_str_radix(mark, 16))
        .collect::<Result<_, _>>()?;
    let mut archive = zip::ZipArchive::new(Cursor::new(jar.clone()))?;
    let mut changed = BTreeSet::new();
    for index in 0..archive.len() {
        let file = archive.by_index_raw(index)?;
        let path = file.name()?.into_owned();
        if is_generator(&path) && !known.contains(&class_mark(&path, file.crc32())) {
            let name = path.trim_end_matches(".class").rsplit('/').next();
            let outer = name.and_then(|name| name.split('$').next());
            changed.extend(outer.map(str::to_string));
        }
    }
    Ok(changed.into_iter().collect())
}

fn overworld_layout(jar: &Arc<[u8]>, id: &str) -> Result<Layout> {
    let (files, source) = unpack(Cursor::new(jar.clone())).context("not a jar")?;
    let names = Names::open(id, files.iter().map(String::as_str)).context("unreadable names")?;
    let mut vm = Vm::new(names, source);
    vm.refuel(LAYOUT_FUEL);
    vm.freeze("Biomes", "biome");
    let list = vm.series(Vec::new());
    let builder = vm.build("OverworldBiomeBuilder.<init>", &[]);
    vm.ask(builder, "OverworldBiomeBuilder.addBiomes", &[list])
        .map_err(|fault| anyhow!("the game's biome builder stopped: {fault:?}"))?;
    let points = vm.list(list).to_vec();
    anyhow::ensure!(!points.is_empty(), "the game's biome builder gave nothing");
    let read = |vm: &mut Vm, entry: Java| {
        let (point, biome) = vm.pair(entry)?;
        let (_, name) = vm.tagged(biome)?;
        let biome = vm.text(*name.first()?)?.to_string();
        let mut part = |key: &'static str| {
            let range = vm.fetch(point, key);
            Parameter {
                min: vm.fetch(range, "Climate$Parameter.min").long(),
                max: vm.fetch(range, "Climate$Parameter.max").long(),
            }
        };
        let mut layout = ParameterPoint {
            temperature: part("Climate$ParameterPoint.temperature"),
            humidity: part("Climate$ParameterPoint.humidity"),
            continentalness: part("Climate$ParameterPoint.continentalness"),
            erosion: part("Climate$ParameterPoint.erosion"),
            depth: part("Climate$ParameterPoint.depth"),
            weirdness: part("Climate$ParameterPoint.weirdness"),
            offset: 0,
        };
        layout.offset = vm.fetch(point, "Climate$ParameterPoint.offset").long();
        Some((layout, Identifier::vanilla(&biome)))
    };
    let points = points.into_iter().map(|entry| read(&mut vm, entry));
    points
        .collect::<Option<_>>()
        .context("the game's biome builder gave something else than biomes")
}

#[cfg(test)]
mod tests {
    use super::*;
    use chunker_worldgen::biome::overworld_parameters;

    #[test]
    fn the_game_and_the_tables_agree_on_the_biome_layout_when_jars_are_present() {
        let jars = mcseedr_core::cache::default_jars_dir();
        let read = |version: &McVersion| {
            let stored = |id: String| jars.join(&id).join(format!("server-{id}.jar"));
            let mut paths = mcseedr_core::jar_version_ids(version.id()).into_iter();
            let path = paths.find_map(|id| Some(stored(id)).filter(|path| path.is_file()))?;
            let jar = vanilla::locate(*version, Some(&path), None, &jars, false).unwrap();
            let layout = overworld_layout(jar.bytes(), version.id()).unwrap();
            let layout = layout.iter().map(|(point, biome)| (*point, biome.path()));
            let known = overworld_parameters(*version);
            assert!(layout.eq(known), "{}", version.id());
            Some(())
        };
        let plain = McVersion::ALL
            .iter()
            .filter(|version| **version >= McVersion::V26_1);
        let read = plain.filter_map(read).count();
        eprintln!("read the biome layout of {read} releases");
    }

    #[test]
    fn stored_snapshots_open_and_say_what_differs() {
        let jars = mcseedr_core::cache::default_jars_dir();
        let cache = std::env::temp_dir().join("mcseedr-snapshot-test");
        let folders = std::fs::read_dir(&jars).into_iter().flatten().flatten();
        let names = folders.filter_map(|folder| folder.file_name().into_string().ok());
        let mut read = 0;
        for id in names.filter(|name| mcseedr_core::snapshot_release(name).is_some()) {
            let jar = jars.join(&id).join(format!("server-{id}.jar"));
            let version = McVersion::parse(&id).unwrap();
            let data = Java263Data::open_version(&cache, version, Some(&jar), false, None).unwrap();
            let report = data.snapshot_report().unwrap();
            assert_eq!(report.id, id);
            assert_eq!(report.rules, version.id());
            let same = report.changed.is_empty() && report.left_out.is_empty();
            assert!(same || !id.contains("-rc-"), "{report:?}");
            for (_, error) in report.broken {
                assert!(error.contains("unknown density function"), "{id}: {error}");
            }
            read += 1;
        }
        eprintln!("opened {read} snapshots");
    }
}
