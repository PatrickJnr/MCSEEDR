use crate::fluids::{Fluids, Ground, MOST_TICKS, Spot, World};
use crate::loading::lit_region;
use crate::{ChunkData, Java263Generator, describe_block};
use chunker_data::blocks::{BlockRegistry, BlockState};
use chunker_data::spawns::SpawnTables;
use chunker_worldgen::chunk::ProtoChunk;
use chunker_worldgen::feature::Region;
use mcseedr_core::ChunkPos;
use rustc_hash::{FxHashMap, FxHashSet};
use std::sync::Arc;

type Home = [i32; 2];

const FAR: i32 = 1 << 20;

pub struct Streams(World<Loaded>);

pub struct Flowed {
    pub chunks: Vec<ChunkData>,
    pub redraw: Vec<ChunkPos>,
}

struct Loaded {
    registry: Arc<BlockRegistry>,
    generator: Option<Arc<Java263Generator>>,
    chunks: FxHashMap<Home, Arc<ChunkData>>,
    changes: FxHashMap<Home, FxHashMap<usize, BlockState>>,
    changed: FxHashSet<Home>,
    redraw: FxHashSet<Home>,
    regions: FxHashMap<Home, ProtoChunk>,
}

fn home([x, _, z]: Spot) -> Home {
    [x >> 4, z >> 4]
}

fn around([x, z]: Home) -> [Home; 9] {
    std::array::from_fn(|index| [x - 1 + index as i32 % 3, z - 1 + index as i32 / 3])
}

fn place(index: usize, [x, z]: Home, low: i32) -> Spot {
    let index = index as i32;
    [
        x * 16 + index % 16,
        low + index / 256,
        z * 16 + index / 16 % 16,
    ]
}

impl Loaded {
    fn find(&self, [x, y, z]: Spot) -> Option<(&ChunkData, usize)> {
        let chunk = self.chunks.get(&home([x, y, z]))?;
        let inside = (chunk.min_y..chunk.min_y + chunk.height).contains(&y);
        let index = (y - chunk.min_y) * 256 + (z & 15) * 16 + (x & 15);
        inside.then_some((chunk, index as usize))
    }

    fn moved(&self, home: Home) -> impl Iterator<Item = (Spot, BlockState)> {
        let low = self.chunks.get(&home).map_or(0, |chunk| chunk.min_y);
        let changes = self.changes.get(&home).into_iter().flatten();
        changes.map(move |(index, state)| (place(*index, home, low), *state))
    }

    fn open_region(&self, generator: &Java263Generator, home: Home) -> Option<ProtoChunk> {
        let chunk = self.chunks.get(&home)?;
        let env = generator.data.env.clone();
        let mut open = ProtoChunk::new(env, home[0], home[1], chunk.min_y, chunk.height);
        let palette = chunk.block_palette.iter();
        let palette: Vec<BlockState> = palette.map(|entry| BlockState(entry.state)).collect();
        let blocks = chunk.blocks.iter().enumerate();
        let blocks = blocks.map(|(index, block)| {
            let state = palette[usize::from(*block)];
            (place(index, home, chunk.min_y), state)
        });
        let filled = blocks.filter(|(_, state)| *state != BlockState::AIR);
        for ([x, y, z], state) in filled.chain(self.moved(home)) {
            open.set_block_raw(x, y, z, state);
        }
        Some(open)
    }

    fn shown(&self, home: Home) -> Option<ChunkData> {
        let mut chunk = ChunkData::clone(self.chunks.get(&home)?);
        let textures = self.generator.as_ref();
        let textures = textures.and_then(|generator| generator.data.textures.as_deref());
        let shapes = SpawnTables::for_blocks(&self.registry);
        let known = chunk.block_palette.iter().zip(0..);
        let mut known: FxHashMap<u16, u16> =
            known.map(|(entry, index)| (entry.state, index)).collect();
        for (index, state) in self.changes.get(&home)? {
            chunk.blocks[*index] = *known.entry(state.id()).or_insert_with(|| {
                let models = &mut chunk.models;
                let entry = describe_block(&self.registry, &shapes, *state, textures, models);
                chunk.block_palette.push(entry);
                (chunk.block_palette.len() - 1) as u16
            });
        }
        Some(chunk)
    }
}

impl Ground for Loaded {
    fn state(&self, at: Spot) -> Option<BlockState> {
        let (chunk, index) = self.find(at)?;
        let changed = self.changes.get(&home(at));
        if let Some(state) = changed.and_then(|changes| changes.get(&index)) {
            return Some(*state);
        }
        let entry = chunk.block_palette.get(usize::from(chunk.blocks[index]))?;
        Some(BlockState(entry.state))
    }

    fn put(&mut self, at: Spot, state: BlockState) {
        const LIGHT: i32 = 15;
        let old = self.state(at).unwrap_or(state);
        if let Some((_, index)) = self.find(at) {
            let glows = |state| self.registry.flags(state).light_emission() > 0;
            let near = if glows(old) || glows(state) { LIGHT } else { 1 };
            let [x, y, z] = at;
            for z in [z - near, z, z + near] {
                self.redraw
                    .extend([x - near, x, x + near].map(|x| home([x, y, z])));
            }
            let changes = self.changes.entry(home(at)).or_default();
            changes.insert(index, state);
            self.changed.insert(home(at));
            if let Some(open) = self.regions.get_mut(&home(at)) {
                open.set_block_raw(x, y, z, state);
            }
        }
    }

    fn ready(&self, at: Spot) -> bool {
        let mut around = around(home(at)).into_iter();
        around.all(|home| self.chunks.contains_key(&home))
    }

    fn region(&mut self, at: Spot, work: &mut dyn FnMut(&mut Region)) {
        let Some(generator) = self.generator.clone() else {
            return;
        };
        let around = around(home(at));
        for home in around {
            if !self.regions.contains_key(&home)
                && let Some(open) = self.open_region(&generator, home)
            {
                self.regions.insert(home, open);
            }
        }
        let open = self.regions.get_disjoint_mut(around.each_ref());
        if let Some(open) = open.into_iter().collect() {
            work(&mut lit_region(&generator.features, home(at), open));
        }
    }
}

impl Streams {
    pub(crate) fn new(
        rules: Arc<Fluids>,
        registry: Arc<BlockRegistry>,
        generator: Option<Arc<Java263Generator>>,
    ) -> Self {
        let loaded = Loaded {
            registry: registry.clone(),
            generator,
            chunks: FxHashMap::default(),
            changes: FxHashMap::default(),
            changed: FxHashSet::default(),
            redraw: FxHashSet::default(),
            regions: FxHashMap::default(),
        };
        Self(World::new(rules, registry, loaded, FAR))
    }

    pub fn add(&mut self, chunk: Arc<ChunkData>) {
        let new = [chunk.position.x as i32, chunk.position.z as i32];
        let mut wet = chunk.streams.clone();
        let loaded = &mut self.0.ground;
        loaded.regions.remove(&new);
        loaded.chunks.insert(new, chunk);
        for home in around(new).into_iter().filter(|home| *home != new) {
            let cut = loaded.chunks.get(&home).into_iter();
            let cut = cut.flat_map(|chunk| chunk.streams.iter().copied());
            let beside = |[x, _, z]: &Spot| {
                let near = |at: i32, home: i32| (home * 16 - 1..=home * 16 + 16).contains(&at);
                near(*x, new[0]) && near(*z, new[1])
            };
            let moved = loaded.moved(home).map(|(at, _)| at);
            wet.extend(cut.chain(moved).filter(beside));
        }
        for at in wet {
            self.0.wake(at);
        }
    }

    pub fn remove(&mut self, chunk: ChunkPos) {
        let home = [chunk.x as i32, chunk.z as i32];
        let loaded = &mut self.0.ground;
        loaded.chunks.remove(&home);
        loaded.changes.remove(&home);
        loaded.changed.remove(&home);
        loaded.regions.remove(&home);
    }

    pub fn flow(&mut self) -> Flowed {
        self.0.unpark();
        if self.0.advance(MOST_TICKS) {
            self.0.origins.clear();
        }
        let loaded = &mut self.0.ground;
        loaded.regions.clear();
        let changed = std::mem::take(&mut loaded.changed);
        let redraw = loaded.redraw.drain();
        let redraw = redraw.map(|[x, z]| ChunkPos::new(i64::from(x), i64::from(z)));
        Flowed {
            redraw: redraw.collect(),
            chunks: changed
                .into_iter()
                .filter_map(|home| loaded.shown(home))
                .collect(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::loading::habits;
    use chunker_data::McVersion;
    use chunker_worldgen::feature::behaviour::Kind;
    use mcseedr_core::{Dimension, Edition, Seed};

    const HIGH: i32 = 48;
    const SPRING: Spot = [2, 41, 8];

    fn streams() -> Streams {
        let registry = BlockRegistry::for_version(McVersion::LATEST);
        let kind = |block| match registry.block(block).name.path() {
            "water" | "lava" => Kind::Liquid,
            _ => Kind::Default,
        };
        let rules = Fluids::new(&registry, None, habits(&registry, kind), false);
        Streams::new(Arc::new(rules), registry, None)
    }

    fn slope(x: i64, z: i64) -> Arc<ChunkData> {
        let registry = BlockRegistry::for_version(McVersion::LATEST);
        let shapes = SpawnTables::for_blocks(&registry);
        let palette = ["air", "stone", "water"].map(|name| {
            let state = registry.vanilla_default(name);
            describe_block(&registry, &shapes, state, None, &mut Vec::new())
        });
        let blocks = (0..HIGH * 256).map(|index| {
            let at = [x as i32 * 16 + index % 16, index / 256, z as i32 * 16];
            let at = [at[0], at[1], at[2] + index / 16 % 16];
            if at == SPRING {
                2
            } else {
                u16::from(at[1] <= 40 - at[0].max(0) / 4)
            }
        });
        Arc::new(ChunkData {
            position: ChunkPos::new(x, z),
            dimension: Dimension::Overworld,
            min_y: 0,
            height: HIGH,
            blocks: blocks.collect(),
            block_palette: palette.into(),
            biome_quarts: Vec::new(),
            biome_palette: Vec::new(),
            surface_heights: Vec::new(),
            models: Vec::new(),
            block_entities: Vec::new(),
            mobs: Vec::new(),
            streams: if [x, z] == [0, 0] {
                vec![SPRING]
            } else {
                Vec::new()
            },
        })
    }

    fn wet(streams: &Streams) -> Vec<Spot> {
        let loaded = &streams.0.ground;
        let moved = loaded.chunks.keys().flat_map(|home| loaded.moved(*home));
        let mut wet: Vec<Spot> = moved.map(|(at, _)| at).collect();
        wet.sort_unstable();
        wet
    }

    fn furthest(streams: &Streams) -> i32 {
        wet(streams).last().map_or(0, |at| at[0])
    }

    #[test]
    fn streams_run_on_as_chunks_arrive_and_come_back() {
        let all = || (-1..=7).flat_map(|x| (-1..=1).map(move |z| (x, z)));
        let mut whole = streams();
        all().for_each(|(x, z)| whole.add(slope(x, z)));
        whole.flow();
        assert!((96..=112).contains(&furthest(&whole)));

        let mut parts = streams();
        let gap = |(x, _): &(i64, i64)| *x == 3;
        for (x, z) in all().filter(|at| !gap(at)) {
            parts.add(slope(x, z));
            parts.flow();
        }
        assert!((32..48).contains(&furthest(&parts)));
        all().filter(gap).for_each(|(x, z)| parts.add(slope(x, z)));
        let flowed = parts.flow();
        assert_eq!(wet(&parts), wet(&whole));

        let redrawn = |x, z| flowed.redraw.contains(&ChunkPos::new(x, z));
        assert!(!flowed.chunks.is_empty() && redrawn(3, 0) && !redrawn(3, 1));
        assert!(parts.flow().chunks.is_empty());
        parts.remove(ChunkPos::new(3, 0));
        parts.add(slope(3, 0));
        let again = parts.flow();
        assert_eq!(wet(&parts), wet(&whole));
        let middle = again
            .chunks
            .iter()
            .find(|chunk| chunk.position.x == 3)
            .unwrap();
        let count = (0..HIGH).filter(|y| {
            let block = middle.block_at(9, *y, 8).unwrap();
            block.name == "minecraft:water"
        });
        assert_eq!(count.count(), 1);
    }

    #[test]
    fn streams_across_chunks_equal_one_run_over_all_of_them() {
        const SIZE: i32 = 12;
        const RIM: i32 = 2;
        let corner = [344, -472];
        let cache = mcseedr_core::default_cache_dir();
        let jar = cache.join("26.3").join("server-26.3.jar");
        if !jar.is_file() {
            return;
        }
        let game = McVersion::V26_3;
        let data = crate::Java263Data::open_version(&cache, game, Some(&jar), false, None).unwrap();
        let seed = Seed::parse(Edition::Java, "dasboot").unwrap();
        let generator = Arc::new(data.generator(seed, Dimension::Overworld).unwrap());
        let mut streams = generator.streams();
        for tile in 0..SIZE * SIZE / 4 {
            let [x, z] = [tile * 2 % SIZE, tile * 2 / SIZE * 2];
            let [x, z] = [corner[0] + x, corner[1] + z].map(|at| i64::from(at / 2));
            for chunk in generator.generate_tile(x, z).unwrap() {
                streams.add(Arc::new(chunk));
            }
        }
        let flowed = streams.flow().chunks;
        let parts = &streams.0.ground;
        let whole = generator.loaded_area(corner[0], corner[1], SIZE, FAR);
        let inner = |at: i32, corner: i32| (corner + RIM..corner + SIZE - RIM).contains(&at);
        let inner = whole
            .iter()
            .filter(|chunk| inner(chunk.x, corner[0]) && inner(chunk.z, corner[1]));
        let flags = |state| parts.registry.flags(state);
        let mut moved = 0;
        for chunk in inner {
            let home = [chunk.x, chunk.z];
            moved += parts.changes.get(&home).map_or(0, FxHashMap::len);
            for index in 0..chunk.height as usize * 256 {
                let at = place(index, home, chunk.min_y);
                let states = [
                    parts.state(at).unwrap(),
                    chunk.get_block(at[0], at[1], at[2]),
                ];
                if states.iter().any(|state| flags(*state).has_fluid()) {
                    assert_eq!(states[0], states[1], "{at:?}");
                }
            }
        }
        println!("{moved} blocks, {} chunks", flowed.len());
        assert!(moved > 200);
    }
}
