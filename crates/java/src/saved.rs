use crate::building::{Building, whole};
use crate::far::{Blocks, CORE_DEPTH, SURFACE_DIP, TRUNK_STEP, middle};
use crate::growth::{Crown, blend};
use crate::signs::spell_out;
use crate::{ChunkData, Java263Generator};
use anyhow::Result;
use chunker_data::Identifier;
use chunker_data::blocks::{BlockRegistry, BlockState};
use chunker_nbt::{Compound, List, Tag, read_named};
use chunker_worldgen::biome::{BiomeId, BiomeResolver, ChunkBiomes};
use chunker_worldgen::block_set::StateSet;
use chunker_worldgen::chunk::{ChunkStatus, HeightmapKind, ProtoChunk};
use chunker_worldgen::registry::WorldgenRegistries;
use mcseedr_core::{Dimension, LodColumn, LodLayer, LodTile};
use mcseedr_saves::region::{Region, region_folder, regions_in};
use std::collections::{BTreeMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock, PoisonError};

const FINISHED: [&str; 4] = ["full", "fullchunk", "postprocessed", "mobs_spawned"];
const RENAMED: [(&str, &str); 5] = [
    ("grass", "short_grass"),
    ("grass_path", "dirt_path"),
    ("sign", "oak_sign"),
    ("wall_sign", "oak_wall_sign"),
    ("chain", "iron_chain"),
];
const LIKELY: [&str; 6] = ["", "oak_", "stone_", "cobblestone_", "iron_", "white_"];
const PLANTS: [&str; 14] = [
    "grass", "flower", "bush", "sapling", "fern", "vine", "crop", "mushroom", "root", "reed",
    "petal", "sprout", "berry", "plant",
];

const SOIL: [&str; 38] = [
    "amethyst_block",
    "andesite",
    "bedrock",
    "blue_ice",
    "calcite",
    "clay",
    "coarse_dirt",
    "deepslate",
    "diorite",
    "dirt",
    "dirt_path",
    "dripstone_block",
    "farmland",
    "granite",
    "grass_block",
    "gravel",
    "ice",
    "magma_block",
    "moss_block",
    "mud",
    "muddy_mangrove_roots",
    "mycelium",
    "obsidian",
    "packed_ice",
    "pale_moss_block",
    "podzol",
    "red_sand",
    "red_sandstone",
    "rooted_dirt",
    "sand",
    "sandstone",
    "sculk",
    "smooth_basalt",
    "snow_block",
    "stone",
    "suspicious_gravel",
    "suspicious_sand",
    "tuff",
];

pub(crate) struct Saved {
    folder: PathBuf,
    soil: OnceLock<StateSet>,
    regions: HashSet<[i32; 2]>,
    alone: bool,
    strangers: Mutex<BTreeMap<String, BlockState>>,
}

fn numbers(data: &[i64], kinds: usize, count: usize, least: u32) -> impl Fn(usize) -> usize {
    let bits = (usize::BITS - kinds.saturating_sub(1).leading_zeros()).max(least) as usize;
    let tight = data.len() * 64 == count * bits && !64usize.is_multiple_of(bits);
    let word = move |at: usize| data.get(at).copied().unwrap_or(0) as u64;
    move |at| {
        let (first, shift) = if tight {
            (at * bits / 64, at * bits % 64)
        } else {
            let row = 64 / bits;
            (at / row, at % row * bits)
        };
        let mut value = word(first) >> shift;
        if shift + bits > 64 {
            value |= word(first + 1) << (64 - shift);
        }
        (value & ((1 << bits) - 1)) as usize
    }
}

const MOST_WORDS: usize = 8;
const LEAST_GAP: i32 = 6;

fn stand_in(registry: &BlockRegistry, name: &str) -> BlockState {
    let path = name.rsplit([':', '/']).next().unwrap_or(name);
    let find = |path: &str| registry.default_state(&Identifier::parse(path)?);
    if let Some((_, now)) = RENAMED.iter().find(|(old, _)| *old == path) {
        return find(now).unwrap_or_default();
    }
    let words: Vec<&str> = path.split('_').collect();
    for from in words.len().saturating_sub(MOST_WORDS)..words.len() {
        let tail = match words[from..].join("_") {
            tail if from > 0 && tail == "bricks" => "stone_bricks".to_owned(),
            tail => tail,
        };
        let mut likely = LIKELY.iter().map(|start| format!("{start}{tail}"));
        if let Some(state) = likely.find_map(|path| find(&path)) {
            return state;
        }
    }
    let plant = PLANTS.iter().any(|word| path.contains(word));
    find(if plant {
        "short_grass"
    } else {
        "light_gray_concrete"
    })
    .unwrap_or_default()
}

impl Saved {
    fn open(world: &Path, dimension: Dimension, alone: bool) -> Option<Self> {
        let alone = alone && dimension == Dimension::Overworld;
        let folder = region_folder(world, dimension, "region").unwrap_or_default();
        let regions = regions_in(&folder);
        (alone || !regions.is_empty()).then(|| Self {
            folder,
            regions,
            alone,
            soil: OnceLock::new(),
            strangers: Mutex::default(),
        })
    }

    fn holds(&self, [x, z]: [i32; 2]) -> bool {
        self.regions.contains(&[x >> 5, z >> 5])
    }

    fn soil(&self, registries: &WorldgenRegistries) -> &StateSet {
        self.soil.get_or_init(|| {
            let blocks = &registries.blocks;
            let rock = registries.block_tag(&Identifier::vanilla("base_stone_overworld"));
            let mut soil = rock.map_or_else(|_| StateSet::empty(blocks), |rock| (*rock).clone());
            soil.insert_where(blocks, |state| {
                let name = blocks.name_of(state).path();
                let baked = name.ends_with("terracotta") && !name.ends_with("glazed_terracotta");
                SOIL.contains(&name) || name.ends_with("_ore") || baked
            });
            soil
        })
    }

    fn read(&self, kind: &str, [x, z]: [i32; 2]) -> Option<Compound> {
        let folder = self.folder.with_file_name(kind);
        let index = (z & 31) * 32 + (x & 31);
        let bytes = Region::open(&folder, [x >> 5, z >> 5])?.chunk(index as u64)?;
        read_named(&mut &bytes[..]).ok().map(|(_, tag)| tag)
    }

    fn state<'a>(&self, registry: &BlockRegistry, tag: &'a Tag) -> BlockState {
        let plain = |parts: &'a Compound| parts.get("");
        let tag = tag.as_compound().and_then(plain).unwrap_or(tag);
        let parts = tag.as_compound();
        let text = |now: &str, old: &str| parts?.get_str(now).or(parts?.get_str(old));
        let Some(name) = tag.as_str().or_else(|| text("id", "Name")) else {
            return BlockState::AIR;
        };
        let known = Identifier::parse(name).and_then(|name| registry.default_state(&name));
        let mut state = known.unwrap_or_else(|| {
            let mut strangers = self
                .strangers
                .lock()
                .unwrap_or_else(PoisonError::into_inner);
            *strangers
                .entry(name.to_owned())
                .or_insert_with(|| stand_in(registry, name))
        });
        let properties = parts.and_then(|tag| {
            ["properties", "Properties"]
                .iter()
                .find_map(|name| tag.get_compound(name))
        });
        for (key, value) in properties.into_iter().flat_map(Compound::iter) {
            let value = value.as_str().unwrap_or_default();
            state = registry.with_property(state, key, value).unwrap_or(state);
        }
        state
    }
}

struct Look {
    ground: Option<(i32, BlockState)>,
    water: Option<(i32, BlockState)>,
    crown: Option<Crown>,
    snow: bool,
}

pub(crate) struct Kept {
    cells: Vec<Option<(LodColumn, BiomeId)>>,
    boxes: Vec<mcseedr_core::LodBox>,
}

impl Kept {
    pub fn whole(&self) -> bool {
        self.cells.iter().all(Option::is_some)
    }

    pub fn over(self, mut tile: LodTile) -> LodTile {
        let side = tile.cells + 2;
        let cell = |low: f32, high: f32| {
            let at = (low + high) / 2.0 / tile.step as f32;
            (at.floor() as i32 + 1).clamp(0, side as i32 - 1) as usize
        };
        tile.boxes.retain(|part| {
            let [x, z] = [0, 2].map(|axis| cell(part.low[axis], part.high[axis]));
            self.cells[z * side + x].is_none()
        });
        tile.boxes.extend(self.boxes);
        for (at, cell) in self.cells.into_iter().enumerate() {
            let Some((column, biome)) = cell else {
                continue;
            };
            for sheet in tile.columns.iter_mut().skip(at).step_by(side * side) {
                *sheet = LodColumn::default();
            }
            tile.columns[at] = column;
            tile.biomes[at] = biome.0;
        }
        tile
    }
}

impl Java263Generator {
    pub fn with_saved(mut self, world: &Path, alone: bool) -> Self {
        self.saved = Saved::open(world, self.dimension, alone);
        self
    }

    pub(crate) fn alone(&self) -> bool {
        self.saved.as_ref().is_some_and(|saved| saved.alone)
    }

    pub(crate) fn empty_chunk(&self, [cx, cz]: [i32; 2]) -> ProtoChunk {
        let mut chunk = ProtoChunk::new(self.data.env.clone(), cx, cz, self.min_y, self.height);
        chunk.status = ChunkStatus::Full;
        chunk.biomes = ChunkBiomes::Quarts(BiomeResolver {
            min_qx: cx * 4,
            min_qy: self.min_y >> 2,
            min_qz: cz * 4,
            size_y: self.height / 4,
            biomes: vec![self.plains(); (self.height / 4 * 16) as usize],
        });
        chunk.prime_heightmaps(&HeightmapKind::WORLDGEN);
        chunk.prime_heightmaps(&HeightmapKind::FINAL);
        chunk
    }

    fn plains(&self) -> BiomeId {
        let plains = self.data.biomes.get(&Identifier::vanilla("plains"));
        plains.unwrap_or(BiomeId(0))
    }

    pub fn unknown_blocks(&self) -> Vec<String> {
        let saved = self.saved.iter();
        let names = saved.flat_map(|saved| {
            let strangers = saved.strangers.lock();
            let strangers = strangers.unwrap_or_else(PoisonError::into_inner);
            strangers.keys().cloned().collect::<Vec<_>>()
        });
        let path = |name: &str| name.strip_prefix("minecraft:").unwrap_or(name).to_owned();
        names
            .filter(|name| !RENAMED.iter().any(|(old, _)| *old == path(name)))
            .collect()
    }

    pub fn saved_tile(&self, tile_x: i64, tile_z: i64) -> [Option<ChunkData>; 4] {
        std::array::from_fn(|index| {
            let [x, z] = [tile_x * 2 + index as i64 % 2, tile_z * 2 + index as i64 / 2];
            let place = [i32::try_from(x).ok()?, i32::try_from(z).ok()?];
            let empty = || self.alone().then(|| self.empty_chunk(place));
            let mut chunk = self.saved_chunk(place, true).or_else(empty)?;
            let shown = [self.min_y, self.height];
            self.extract_chunk(&mut chunk, x, z, shown).ok()
        })
    }

    pub(crate) fn saved_chunk(&self, place: [i32; 2], lively: bool) -> Option<ProtoChunk> {
        let saved = self.saved.as_ref().filter(|saved| saved.holds(place))?;
        let tag = saved.read("region", place)?;
        let mut chunk = self.decode(saved, &tag, place)?;
        if lively {
            let apart = saved.read("entities", place);
            let body = tag.get_compound("Level").unwrap_or(&tag);
            for tag in apart.iter().chain([body]) {
                let entities = tag.get_list("Entities").or(tag.get_list("entities"));
                let entities = entities.into_iter().flat_map(List::compounds);
                chunk.entities.extend(entities.cloned());
            }
        }
        Some(chunk)
    }

    fn decode(&self, saved: &Saved, tag: &Compound, [cx, cz]: [i32; 2]) -> Option<ProtoChunk> {
        let registry = &self.data.registries.blocks;
        let body = tag.get_compound("Level").unwrap_or(tag);
        let status = body.get_str("status").or(body.get_str("Status"))?;
        if !FINISHED.contains(&status.strip_prefix("minecraft:").unwrap_or(status)) {
            return None;
        }
        let mut chunk = ProtoChunk::new(self.data.env.clone(), cx, cz, self.min_y, self.height);
        chunk.status = ChunkStatus::Full;
        let mut biomes: Vec<Option<BiomeId>> = vec![None; (self.height / 4 * 16) as usize];
        let sections = body.get_list("sections").or(body.get_list("Sections"))?;
        for section in sections.compounds() {
            let layer = section.get_i64("Y").unwrap_or(i64::MIN);
            let layer = layer.saturating_sub(i64::from(self.min_y >> 4));
            let Some(layer) = usize::try_from(layer)
                .ok()
                .filter(|layer| *layer < chunk.sections.len())
            else {
                continue;
            };
            let blocks = section.get_compound("block_states");
            let (palette, data) = match blocks {
                Some(blocks) => (blocks.get_list("palette"), blocks.get_long_array("data")),
                None => (
                    section.get_list("Palette"),
                    section.get_long_array("BlockStates"),
                ),
            };
            let palette = palette.into_iter().flat_map(List::iter);
            let palette: Vec<BlockState> = palette.map(|tag| saved.state(registry, tag)).collect();
            let index = numbers(data.unwrap_or_default(), palette.len(), 4096, 4);
            if palette.iter().any(|state| *state != BlockState::AIR) {
                for at in 0..4096 {
                    let state = palette.get(index(at)).copied().unwrap_or_default();
                    if state != BlockState::AIR {
                        let [x, y, z] = [at & 15, at >> 8, at >> 4 & 15];
                        chunk.sections[layer].set(registry, x, y, z, state);
                    }
                }
            }
            let Some(own) = section.get_compound("biomes") else {
                continue;
            };
            let palette = own.get_list("palette").into_iter().flat_map(List::iter);
            let palette: Vec<Option<BiomeId>> = palette
                .map(|tag| self.data.biomes.get(&Identifier::parse(tag.as_str()?)?))
                .collect();
            let data = own.get_long_array("data").unwrap_or_default();
            let fine = data.len() > 32;
            let index = numbers(data, palette.len(), if fine { 4096 } else { 64 }, 1);
            for at in 0..64 {
                let [x, y, z] = [at & 3, at >> 4, at >> 2 & 3];
                let block = [x, y, z].map(|at| at * 4 + 2);
                let place = if fine {
                    block[1] << 8 | block[2] << 4 | block[0]
                } else {
                    at
                };
                biomes[layer * 64 + at] = palette.get(index(place)).copied().flatten();
            }
        }
        let known: Option<Vec<BiomeId>> = biomes.iter().copied().collect();
        let mut resolver = match &known {
            Some(_) => BiomeResolver {
                min_qx: cx * 4,
                min_qy: self.min_y >> 2,
                min_qz: cz * 4,
                size_y: self.height / 4,
                biomes: Vec::new(),
            },
            None => self
                .generator
                .resolve_biomes(cx, cz, self.min_y, self.height),
        };
        resolver.biomes = known.unwrap_or_else(|| {
            let own = resolver.biomes.iter().zip(&biomes);
            own.map(|(own, saved)| saved.unwrap_or(*own)).collect()
        });
        chunk.biomes = ChunkBiomes::Quarts(resolver);
        let data_version = tag.get_i64("DataVersion").unwrap_or(0);
        let things = body
            .get_list("block_entities")
            .or(body.get_list("TileEntities"));
        for thing in things.into_iter().flat_map(List::compounds) {
            let place = ["x", "y", "z"].map(|axis| thing.get_i32(axis));
            let [Some(x), Some(y), Some(z)] = place else {
                continue;
            };
            if [x >> 4, z >> 4] == [cx, cz] {
                let mut thing = thing.clone();
                spell_out(&mut thing, data_version);
                chunk.block_entities.insert((x, y, z), thing);
            }
        }
        chunk.prime_heightmaps(&HeightmapKind::WORLDGEN);
        chunk.prime_heightmaps(&HeightmapKind::FINAL);
        self.lower_surface(&mut chunk);
        Some(chunk)
    }

    fn lower_surface(&self, chunk: &mut ProtoChunk) {
        let registry = &self.data.registries.blocks;
        let kinds = &self.features.t;
        let kind = HeightmapKind::WorldSurfaceWg;
        for at in 0..256 {
            let [x, z] = [at & 15, at >> 4];
            let mut y = chunk.height_at(kind, x, z);
            while y >= self.min_y {
                let state = chunk.get_block(x, y, z);
                let tree = kinds.leaves.contains(state) || kinds.logs.contains(state);
                let firm = registry.flags(state).has_fluid() || whole(registry, state);
                if firm && !tree {
                    break;
                }
                y -= 1;
            }
            chunk.heightmaps.set_height(kind, x, z, y + 1);
        }
    }

    fn underside(&self, chunk: &ProtoChunk, [x, z]: [i32; 2], top: i32) -> Option<i32> {
        let registry = &self.data.registries.blocks;
        let alone = self.saved.as_ref().is_some_and(|saved| saved.alone);
        let sea = self.generator.settings.sea_level;
        let floor = if alone { self.min_y } else { sea };
        let mut bottom = top;
        let mut gap = 0;
        for y in (floor.max(self.min_y)..top).rev() {
            let state = chunk.get_block(x, y, z);
            let flags = registry.flags(state);
            let open = flags.is_air() || !(flags.has_fluid() || whole(registry, state));
            if open {
                gap += 1;
            } else if gap >= LEAST_GAP.max(top - bottom + 1) {
                break;
            } else {
                bottom = y;
                gap = 0;
            }
        }
        (gap >= LEAST_GAP.max(top - bottom + 1)).then_some(bottom)
    }

    fn look(
        &self,
        chunk: &mut ProtoChunk,
        [x, z]: [i32; 2],
        soil: Option<&StateSet>,
        found: &mut Vec<([i32; 3], BlockState)>,
    ) -> Look {
        let registry = &self.data.registries.blocks;
        let kinds = &self.features.t;
        let snow = registry.block_of(registry.vanilla_default("snow"));
        let mut look = Look {
            ground: None,
            water: None,
            crown: None,
            snow: false,
        };
        let mut hanging = false;
        let mut afloat = i32::MAX;
        for y in (self.min_y..=chunk.height_at(HeightmapKind::WorldSurface, x, z)).rev() {
            let state = chunk.get_block(x, y, z);
            let flags = registry.flags(state);
            if kinds.leaves.contains(state) {
                match &mut look.crown {
                    Some(crown) if hanging => crown.bottom = y,
                    Some(_) => {}
                    None => {
                        hanging = true;
                        look.crown = Some(Crown {
                            block: state,
                            bottom: y,
                            top: y + 1,
                        });
                    }
                }
            } else if flags.is_air() {
                hanging = false;
            } else if whole(registry, state) {
                let trunk = look.crown.is_some() && kinds.logs.contains(state);
                let built = soil.is_some_and(|soil| !soil.contains(state));
                let firm = !built && !(soil.is_none() && trunk);
                if firm && y < afloat && self.dimension != Dimension::End {
                    let bottom = self.underside(chunk, [x, z], y);
                    afloat = bottom.unwrap_or(i32::MAX);
                    if bottom.is_some() {
                        look.water = None;
                        look.snow = false;
                    }
                }
                match soil {
                    Some(_) if built || y >= afloat => found.push(([x, y, z], state)),
                    None if trunk => {}
                    None if y >= afloat => {
                        let body = Crown {
                            block: state,
                            bottom: y,
                            top: y + 1,
                        };
                        look.crown.get_or_insert(body).bottom = afloat;
                    }
                    _ => {
                        look.ground = Some((y, state));
                        break;
                    }
                }
            } else if flags.has_fluid() && look.water.is_none() {
                let wet = flags.fluid().is_water();
                let fluid = registry.vanilla_default(if wet { "water" } else { "lava" });
                look.water = Some((y, fluid));
            } else if registry.block_of(state) == snow {
                look.snow = true;
            }
        }
        look
    }

    pub(crate) fn kept(&self, origin: [i32; 2], cells: usize, step: i32) -> Result<Option<Kept>> {
        let Some(saved) = self
            .saved
            .as_ref()
            .filter(|_| self.dimension != Dimension::Nether)
        else {
            return Ok(None);
        };
        let side = cells as i32 + 2;
        let span = cells as i32 * step;
        let fine = step <= TRUNK_STEP;
        let mut groups: BTreeMap<[i32; 2], Vec<usize>> = BTreeMap::new();
        for index in 0..side * side {
            let cell = [index % side - 1, index / side - 1];
            let chunk = [0, 1].map(|axis| (origin[axis] + cell[axis] * step + middle(step)) >> 4);
            if saved.holds(chunk) {
                groups.entry(chunk).or_default().push(index as usize);
            }
        }
        if groups.is_empty() && !saved.alone {
            return Ok(None);
        }
        let soil = saved.soil(&self.data.registries);
        let registry = &self.data.registries.blocks;
        let end = self.dimension == Dimension::End;
        let mut blocks = Blocks::new(self);
        let mut kept = Kept {
            cells: vec![
                saved.alone.then(|| (LodColumn::default(), self.plains()));
                (side * side) as usize
            ],
            boxes: Vec::new(),
        };
        let mut found = Vec::new();
        for (place, group) in groups {
            let Some(mut chunk) = self.saved_chunk(place, false) else {
                continue;
            };
            for index in group {
                let cell = [index as i32 % side - 1, index as i32 / side - 1];
                let [x, z] = [0, 1].map(|axis| origin[axis] + cell[axis] * step + middle(step));
                let inside = cell.iter().all(|at| (0..cells as i32).contains(at));
                let start = found.len();
                let spots: Vec<[i32; 2]> = if fine {
                    let spots = 0..step * step;
                    spots.map(|i| [x + i % step, z + i / step]).collect()
                } else {
                    [[2, 2], [5, 2], [2, 5], [5, 5]]
                        .map(|[u, v]| [x + u, z + v])
                        .to_vec()
                };
                let looks = spots.iter().map(|spot| {
                    let soil = (fine && !end).then_some(soil);
                    self.look(&mut chunk, *spot, soil, &mut found)
                });
                let mut looks: Vec<Look> = looks.collect();
                let height = |look: &Look| look.ground.map(|(y, _)| y);
                let built = found.len() > start;
                let base = looks.iter().filter_map(height).min();
                if let Some(base) = base.filter(|_| built) {
                    for ([x, z], look) in spots.iter().zip(&looks) {
                        let raised = base + 1..=height(look).unwrap_or(base);
                        let raised = raised.map(|y| ([*x, y, *z], chunk.get_block(*x, y, *z)));
                        found.extend(raised.filter(|(_, state)| whole(registry, *state)));
                    }
                }
                if !inside {
                    found.truncate(start);
                }
                let crowns: Vec<Crown> = looks.iter().filter_map(|look| look.crown).collect();
                if !fine {
                    looks.sort_by_key(height);
                } else if built {
                    looks.sort_by_key(|look| height(look).unwrap_or(i32::MAX));
                }
                let look = &looks[usize::from(!fine)];
                let floor = look.ground.map_or(self.min_y, |(y, _)| y);
                let biome = chunk.noise_biome(x >> 2, floor.max(self.min_y) >> 2, z >> 2);
                let ground = look.ground.map(|(y, state)| {
                    let mut bottom = y;
                    while end && bottom > self.min_y && {
                        let under = chunk.get_block(x, bottom - 1, z);
                        !registry.flags(under).is_air()
                    } {
                        bottom -= 1;
                    }
                    let core = chunk.get_block(x, (y - CORE_DEPTH).max(self.min_y), z);
                    let hollow = !registry.flags(core).is_solid_render();
                    let rock = self.generator.settings.default_block;
                    let block = blocks.paint(state, biome, [x, z]);
                    LodLayer {
                        block: if look.snow {
                            blocks.snowy(block)
                        } else {
                            block
                        },
                        core: blocks.core(if hollow { rock } else { core }),
                        bottom: if end {
                            bottom as f32
                        } else {
                            f32::NEG_INFINITY
                        },
                        top: (y + 1) as f32 + if look.snow { 0.125 } else { 0.0 },
                    }
                });
                let water = look.water.map(|(y, state)| LodLayer {
                    block: blocks.paint(state, biome, [x, z]),
                    core: 0,
                    bottom: ground
                        .as_ref()
                        .map_or(self.min_y as f32, |ground| ground.top),
                    top: (y + 1) as f32 - SURFACE_DIP,
                });
                let cover = blend(&crowns, looks.len() as i32).map(|(leaves, [low, high])| {
                    let block = blocks.paint(leaves, biome, [x, z]);
                    LodLayer {
                        block: if look.snow {
                            blocks.snowy(block)
                        } else {
                            block
                        },
                        core: 0,
                        bottom: low,
                        top: high,
                    }
                });
                let column = LodColumn {
                    ground,
                    water,
                    cover,
                    lit: None,
                };
                kept.cells[index] = Some((column, biome));
            }
        }
        let building = Building::of(&found);
        let biome = |x: i32, z: i32| {
            let [u, v] = [(x - origin[0]) / step + 1, (z - origin[1]) / step + 1];
            let cell = kept.cells[(v * side + u) as usize].as_ref();
            cell.map_or(BiomeId(0), |(_, biome)| *biome)
        };
        let bricks = building.bricks(step).iter();
        kept.boxes = self.lay(&mut blocks, bricks, [origin[0], origin[1], span, 16], biome);
        Ok(Some(kept))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Java263Data;
    use chunker_data::McVersion;
    use chunker_nbt::write_named;
    use chunker_worldgen::chunk::serialize::write_chunk;
    use mcseedr_core::{Edition, Seed, default_cache_dir};
    use mcseedr_saves::region::{LZ4_MAGIC, SECTOR};
    use std::io::Write;

    fn pack(kind: u8, bytes: &[u8]) -> Vec<u8> {
        let level = flate2::Compression::fast();
        match kind {
            1 => {
                let mut out = flate2::write::GzEncoder::new(Vec::new(), level);
                out.write_all(bytes).unwrap();
                out.finish().unwrap()
            }
            2 => {
                let mut out = flate2::write::ZlibEncoder::new(Vec::new(), level);
                out.write_all(bytes).unwrap();
                out.finish().unwrap()
            }
            3 => bytes.to_vec(),
            _ => {
                let head = |method: u8, inside: usize, outside: usize| {
                    let mut head = LZ4_MAGIC.to_vec();
                    head.push(method);
                    head.extend((inside as u32).to_le_bytes());
                    head.extend((outside as u32).to_le_bytes());
                    head.extend([0; 4]);
                    head
                };
                let mut out = Vec::new();
                for (at, part) in bytes.chunks(1 << 16).enumerate() {
                    let small = lz4_flex::block::compress(part);
                    let plain = at % 2 == 1;
                    let body = if plain { part } else { &small[..] };
                    out.extend(head(
                        if plain { 0x16 } else { 0x26 },
                        body.len(),
                        part.len(),
                    ));
                    out.extend(body);
                }
                out.extend(head(0x16, 0, 0));
                out
            }
        }
    }

    fn write_region(folder: &Path, place: [i32; 2], chunks: &[(usize, u8, Vec<u8>)]) {
        std::fs::create_dir_all(folder).unwrap();
        let mut file = vec![0; 2 * SECTOR as usize];
        for (index, kind, body) in chunks {
            let start = file.len() / SECTOR as usize;
            file.extend((body.len() as u32 + 1).to_be_bytes());
            file.push(*kind);
            file.extend(body);
            file.resize(file.len().next_multiple_of(SECTOR as usize), 0);
            let sectors = file.len() / SECTOR as usize - start;
            let entry = (start as u32) << 8 | sectors as u32;
            file[index * 4..index * 4 + 4].copy_from_slice(&entry.to_be_bytes());
        }
        let [x, z] = place;
        std::fs::write(folder.join(format!("r.{x}.{z}.mca")), file).unwrap();
    }

    fn fresh(name: &str) -> PathBuf {
        let folder = std::env::temp_dir().join(format!("{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        folder
    }

    #[test]
    fn chunks_open_in_every_packing_and_damage_is_passed_over() {
        let folder = fresh("mcseedr-region");
        let mut root = Compound::new();
        root.insert(
            "Numbers",
            (0..25_000).map(|at| at / 3).collect::<Vec<i64>>(),
        );
        let bytes = write_named("", &root);
        let mut chunks: Vec<_> = (1..=4)
            .map(|kind| (kind as usize, kind, pack(kind, &bytes)))
            .collect();
        chunks.push((33, 128 | 2, Vec::new()));
        chunks.push((40, 2, pack(2, &bytes)[..200].to_vec()));
        chunks.push((41, 9, bytes.clone()));
        chunks.push((42, 4, vec![7; 90]));
        write_region(&folder, [-1, 2], &chunks);
        std::fs::write(folder.join("c.-31.65.mcc"), pack(2, &bytes)).unwrap();
        std::fs::write(folder.join("r.0.0.mca"), []).unwrap();
        std::fs::write(folder.join("r.0.0.1.mca"), vec![0; 9000]).unwrap();
        assert_eq!(regions_in(&folder), HashSet::from([[-1, 2]]));
        let mut region = Region::open(&folder, [-1, 2]).unwrap();
        for index in [1, 2, 3, 4, 33] {
            assert_eq!(region.chunk(index).as_ref(), Some(&bytes), "chunk {index}");
        }
        for index in [0, 40, 41, 42, 1023] {
            assert_eq!(region.chunk(index), None, "chunk {index}");
        }
        let path = folder.join("r.-1.2.mca");
        let whole = std::fs::read(&path).unwrap();
        for length in [0, 3, 4100, 8192, 8195, 9000] {
            std::fs::write(&path, &whole[..length]).unwrap();
            let mut region = Region::open(&folder, [-1, 2]).unwrap();
            assert_eq!(region.chunk(2), None, "{length} bytes");
        }
        let _ = std::fs::remove_dir_all(&folder);
    }

    #[test]
    fn numbers_are_read_with_and_without_gaps() {
        let values: Vec<usize> = (0..4096).map(|at| at * 7 % 19).collect();
        let mut loose = vec![0i64; 4096usize.div_ceil(12)];
        let mut tight = vec![0i64; 4096 * 5 / 64];
        for (at, value) in values.iter().enumerate() {
            loose[at / 12] |= (*value as i64) << (at % 12 * 5);
            for bit in (0..5).filter(|bit| value >> bit & 1 == 1) {
                let place = at * 5 + bit;
                tight[place / 64] |= 1 << (place % 64);
            }
        }
        for data in [loose, tight] {
            let read = numbers(&data, 19, 4096, 4);
            assert!(
                values
                    .iter()
                    .enumerate()
                    .all(|(at, value)| read(at) == *value)
            );
        }
        assert_eq!(numbers(&[], 1, 4096, 4)(4095), 0);
    }

    #[test]
    fn saved_chunks_come_back_as_they_were_when_data_is_present() {
        let cache = default_cache_dir();
        let jar = cache.join("26.3").join("server-26.3.jar");
        if !jar.exists() {
            return;
        }
        let version = McVersion::V26_3;
        let data = Java263Data::open_version(&cache, version, Some(&jar), false, None).unwrap();
        let make = |seed: &str| {
            let seed = Seed::parse(Edition::Java, seed).unwrap();
            data.generator(seed, Dimension::Overworld).unwrap()
        };
        let registry = &data.registries.blocks;
        let block = |name: &str| registry.default_state(&Identifier::vanilla(name)).unwrap();
        for (old, now) in [
            ("somemod:marble_bricks", "stone_bricks"),
            ("somemod:redwood_planks", "oak_planks"),
            ("minecraft:grass", "short_grass"),
            ("somemod:blue_flower", "short_grass"),
            ("somemod:machine", "light_gray_concrete"),
        ] {
            assert_eq!(stand_in(registry, old), block(now), "{old}");
        }

        let maker = make("dasboot");
        let mut chunks = maker.decorated_area(0, 0, 2);
        let mut chunks: Vec<ProtoChunk> = [14, 15, 20, 21]
            .into_iter()
            .rev()
            .map(|at| chunks.swap_remove(at))
            .collect();
        chunks.sort_by_key(|chunk| (chunk.z, chunk.x));
        for chunk in &mut chunks {
            chunk.status = ChunkStatus::Full;
        }
        let home = &mut chunks[0];
        let floor = home.height_at(HeightmapKind::WorldSurface, 6, 6) + 1;
        for at in 0..8 * 8 * 5 {
            let [x, y, z] = [at % 8, at / 64, at / 8 % 8];
            let wall = [x, z].iter().any(|at| [0, 7].contains(at));
            let state = if y == 4 {
                block("oak_planks")
            } else if wall {
                block("white_terracotta")
            } else {
                BlockState::AIR
            };
            home.set_block(x + 4, floor + y, z + 4, state);
        }
        let sign = registry
            .with_property(block("oak_sign"), "rotation", "5")
            .unwrap();
        home.set_block(8, floor, 8, sign);
        home.set_block(9, floor, 9, block("red_bed"));
        home.set_block(10, floor, 9, block("diamond_block"));
        for at in 0..16 * 16 * 3 {
            let [x, y, z] = [at % 16, 200 + at / 256, at / 16 % 16];
            chunks[3].set_block(x, y, z, block("stone"));
        }

        let world = fresh("mcseedr-save");
        let folder = world.join("dimensions/minecraft/overworld/region");
        let packed: Vec<_> = chunks
            .iter()
            .map(|chunk| {
                let tag = write_chunk(chunk, &data.biomes, version.data_version(), 0);
                let bytes = write_named("", &tag);
                let kind = (chunk.x + chunk.z * 2) as u8 % 4 + 1;
                ((chunk.z * 32 + chunk.x) as usize, kind, pack(kind, &bytes))
            })
            .collect();
        write_region(&folder, [0, 0], &packed);
        let reader = make("another seed").with_saved(&world, false);
        let saved = reader.saved_tile(0, 0);
        for (own, saved) in chunks.iter_mut().zip(&saved) {
            let [x, z] = [own.x, own.z].map(i64::from);
            let own = maker
                .extract_chunk(own, x, z, [maker.min_y, maker.height])
                .unwrap();
            let saved = saved.as_ref().expect("the chunk is in the save");
            assert_eq!(saved.position, own.position);
            let names = |chunk: &ChunkData| -> Vec<String> {
                let palette = &chunk.block_palette;
                let names = palette
                    .iter()
                    .map(|entry| format!("{} {:?}", entry.name, entry.state));
                names.collect()
            };
            let (before, after) = (names(&own), names(saved));
            let same = own.blocks.iter().zip(&saved.blocks);
            let wrong = same.filter(|(a, b)| before[usize::from(**a)] != after[usize::from(**b)]);
            assert_eq!(wrong.count(), 0);
            let level = own.surface_heights.iter().zip(&saved.surface_heights);
            let level = level.filter(|(own, saved)| own == saved).count();
            let lifted = [x, z] == [1, 1];
            assert!(lifted || level >= 256 - 64 - 8, "{level} columns");
            let roof = [x, z] == [0, 0];
            assert!(!roof || saved.surface_y(6, 6) == Some(floor + 4));
            assert_eq!(saved.biome_quarts, own.biome_quarts);
            assert_eq!(saved.block_entities.len(), own.block_entities.len());
        }
        assert!(reader.unknown_blocks().is_empty());
        assert!(reader.saved_tile(1, 0).iter().all(Option::is_none));

        let near = reader.far_chunks(0, 0).unwrap();
        let beds = near.iter().filter(|chunk| {
            let mut palette = chunk.block_palette.iter();
            palette.any(|entry| entry.name == "minecraft:diamond_block")
        });
        assert_eq!(beds.count(), 1);
        for step in [2, 4] {
            let tile = reader.far_tile(0, 0, 32, step).unwrap();
            let roof = tile.boxes.iter().any(|part| {
                let inside = (4.0..=12.0).contains(&((part.low[0] + part.high[0]) / 2.0));
                inside && (part.high[1] - (floor + 5) as f32).abs() < step as f32
            });
            assert!(roof, "no roof at step {step}");
            let bare = maker.far_tile(0, 0, 32, step).unwrap();
            let near = 32 / step;
            let (mut close, mut total) = (0, 0);
            for index in 0..near * near {
                let [x, z] = [index % near, index / near];
                let top = |tile: &LodTile| tile.column(x, z).ground.map(|ground| ground.top);
                let indoors = [x, z].iter().all(|at| (4..12).contains(&(at * step)));
                let height = top(&tile).unwrap_or(0.0);
                assert!(!indoors || height < (floor + 2) as f32, "{x} {z} {height}");
                if let (Some(own), Some(saved)) = (top(&bare), top(&tile)) {
                    close += usize::from((own - saved).abs() <= 1.5);
                    total += 1;
                }
            }
            assert!(total > 0 && close * 10 > total * 8, "{close} of {total}");
            let mut parts = tile.boxes.iter();
            let afloat = parts.any(|part| part.low[1] >= 200.0 && part.high[1] <= 203.0);
            assert!(afloat, "no floating stone at step {step}");
            let under = tile.column(20 / step, 20 / step).ground.unwrap();
            assert!(under.top < 190.0, "a wall of {} at step {step}", under.top);
        }
        for step in [8, 16] {
            let tile = reader.far_tile(0, 0, 32, step).unwrap();
            let column = tile.column(16 / step, 16 / step);
            let cover = column.cover.unwrap();
            assert_eq!([cover.bottom, cover.top], [200.0, 203.0], "step {step}");
            assert!(column.ground.unwrap().top < 190.0);
        }

        let alone = make("another seed").with_saved(&world, true);
        assert!(alone.saved_tile(0, 0).iter().all(Option::is_some));
        for chunk in alone.saved_tile(1, 0).into_iter().flatten() {
            assert_eq!(chunk.surface_y(6, 6), Some(alone.min_y - 1));
        }
        assert!(alone.saved_tile(40, 0).iter().all(Option::is_some));
        let air = |chunk: &ChunkData| {
            let entry = |at: &u16| &chunk.block_palette[usize::from(*at)];
            chunk
                .blocks
                .iter()
                .all(|at| entry(at).name == "minecraft:air")
        };
        assert!(alone.far_chunks(80, 0).unwrap().iter().all(air));
        assert_eq!(
            alone
                .far_chunks(0, 0)
                .unwrap()
                .iter()
                .filter(|chunk| air(chunk))
                .count(),
            12
        );
        let grounds = |x: i64| {
            let tile = alone.far_tile(x, 0, 32, 2).unwrap();
            let cells = (0..32 * 32).filter(|at| tile.column(at % 32, at / 32).ground.is_some());
            (cells.count(), tile.boxes.len())
        };
        assert!(grounds(0).0 > 240);
        assert_eq!(grounds(4096), (0, 0));
        let _ = std::fs::remove_dir_all(&world);
    }

    #[test]
    fn damaged_chunks_never_stop_the_app_when_data_is_present() {
        let cache = default_cache_dir();
        let jar = cache.join("26.3").join("server-26.3.jar");
        if !jar.exists() {
            return;
        }
        let version = McVersion::V26_3;
        let data = Java263Data::open_version(&cache, version, Some(&jar), false, None).unwrap();
        let seed = Seed::parse(Edition::Java, "dasboot").unwrap();
        let maker = data.generator(seed, Dimension::Overworld).unwrap();
        let mut chunk = maker.decorated_area(0, 0, 0).swap_remove(0);
        chunk.status = ChunkStatus::Full;
        let registry = &data.registries.blocks;
        let floor = chunk.height_at(HeightmapKind::WorldSurface, 6, 6) + 1;
        let kinds = [
            ("oak_sign", "sign"),
            ("white_banner", "banner"),
            ("player_head", "skull"),
            ("chest", "chest"),
            ("red_bed", "bed"),
            ("decorated_pot", "decorated_pot"),
            ("lectern", "lectern"),
        ];
        let map = |entries: Vec<(&str, Tag)>| {
            let mut map = Compound::new();
            for (name, value) in entries {
                map.insert(name, value);
            }
            map
        };
        let list = |items: Vec<Compound>| {
            let mut list = List::new();
            for item in items {
                list.push(Tag::Compound(item));
            }
            Tag::List(list)
        };
        let text = |words: &str| Tag::String(words.into());
        let mut parts = Vec::new();
        for (at, (block, kind)) in (0..).zip(kinds) {
            let state = registry.default_state(&Identifier::vanilla(block)).unwrap();
            chunk.set_block(at * 2, floor, 6, state);
            let words = map(vec![("text", text("Home")), ("color", text("red"))]);
            let lines = map(vec![
                ("messages", list(vec![words.clone(), words])),
                ("color", text("lime")),
            ]);
            let pattern = map(vec![
                ("pattern", text("minecraft:creeper")),
                ("color", text("blue")),
            ]);
            parts.push(map(vec![
                ("id", text(&format!("minecraft:{kind}"))),
                ("x", Tag::Int(at * 2)),
                ("y", Tag::Int(floor)),
                ("z", Tag::Int(6)),
                ("front_text", Tag::Compound(lines)),
                ("patterns", list(vec![pattern])),
                ("Text1", text("{\"text\":\"Old\"}")),
            ]));
        }
        let mut tag = write_chunk(&chunk, &data.biomes, version.data_version(), 0);
        tag.insert("block_entities", list(parts));
        let whole = write_named("", &tag);

        let mut state = 0x9e37_79b9_7f4a_7c15_u64;
        let mut roll = |most: usize| {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            (state % most as u64) as usize
        };
        let names: Vec<usize> = (0..whole.len() - 3)
            .filter(|at| whole[*at..].starts_with(b"front_text"))
            .collect();
        let start = names[0].saturating_sub(200);
        let chunks: Vec<_> = (0..1024)
            .map(|index| {
                let mut bytes = whole.clone();
                for _ in 0..index % 7 {
                    let from = if index % 2 == 0 { start } else { 0 };
                    let at = from + roll(bytes.len() - from);
                    bytes[at] = roll(256) as u8;
                }
                (index, 3, bytes)
            })
            .collect();
        let world = fresh("mcseedr-damaged");
        let folder = world.join("dimensions/minecraft/overworld/region");
        write_region(&folder, [0, 0], &chunks);
        let reader = data.generator(seed, Dimension::Overworld).unwrap();
        let reader = reader.with_saved(&world, false);
        let mut opened = 0;
        for tile in 0..256 {
            let tile = reader.saved_tile(tile % 16, tile / 16);
            opened += tile.iter().flatten().count();
        }
        println!("{opened} of 1024 opened");
        assert!((300..1024).contains(&opened), "{opened}");
        reader.far_chunks(0, 0).unwrap();
        for step in [2, 4, 8] {
            reader.far_tile(0, 0, 32, step).unwrap();
        }
        std::fs::remove_dir_all(&world).unwrap();
    }
}
