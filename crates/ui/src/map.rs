use super::*;
use crate::pool::{Pool, Work};
use crate::stream::World;
use egui::emath::GuiRounding;
use egui::{Color32, Pos2, Rect};
use mcseedr_core::{BiomeId, LodColumn, VoxelBlock, is_bedrock_slime_chunk, is_slime_chunk};
use mcseedr_cubiomes::{GridPos, biome_color, biome_color_by_name, biome_name};
use mcseedr_java::ChunkArea;
use rayon::prelude::*;
use rustc_hash::{FxHashMap, FxHashSet};
use std::sync::OnceLock;

pub(super) const REGION: i32 = 1024;
const CELLS: i32 = 64;
const SIDE: i32 = CELLS + 2;
const AREA: usize = (SIDE * SIDE) as usize;
const TOP_LEVEL: u8 = 8;
const PREVIEW: u8 = 3;
const SHEET_COLUMNS: usize = 32;
const SHEET_SLOTS: usize = SHEET_COLUMNS * SHEET_COLUMNS;
const KEEP_TILES: usize = 1800;
const PAINTS_PER_FRAME: u32 = 40;
const FADE_SECONDS: f32 = 0.18;
pub(super) const VOID: i16 = i16::MIN;
const VOID_COLOR: [u8; 3] = [14, 10, 24];
const BLANK: [u8; 3] = [52, 57, 66];
const FLAT: u8 = 128;
const TOP: usize = 2;
const CONTOUR_STEP: i16 = 8;
const MAX_STRONGHOLDS: usize = 128;

pub(super) type TileKey = (u8, i32, i32);

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub(super) enum MapStyle {
    #[default]
    Terrain,
    Biomes,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub(super) struct Paint {
    pub(super) style: MapStyle,
    pub(super) slime: bool,
    pub(super) contours: bool,
    pub(super) only: Option<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub(super) struct BiomeTone {
    pub(super) name: String,
    pub(super) color: [u8; 3],
}

pub(super) struct MapTile {
    land: Vec<[u8; 3]>,
    shade: Vec<u8>,
    height: Vec<i16>,
    biome: Vec<u8>,
    biomes: Vec<BiomeTone>,
}

#[derive(Clone, Debug)]
pub(super) struct Site {
    pub(super) kind: StructureKind,
    pub(super) x: i64,
    pub(super) y: Option<i64>,
    pub(super) z: i64,
}

pub(super) struct Classic {
    version: &'static VersionEntry,
    seed: Seed,
    dimension: Dimension,
    strongholds: OnceLock<Vec<Site>>,
}

pub(super) enum Source {
    Jar { world: Arc<World>, seed: Seed },
    Classic(Classic),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(super) enum Job {
    Tile(TileKey),
    Region(i32, i32),
    Spawn,
}

pub(super) enum Done {
    Tile(MapTile),
    Region(Vec<Site>),
    Spawn(Site),
}

impl Work for Source {
    type Job = Job;
    type Task = Job;
    type Done = Done;

    fn job(task: &Job) -> Job {
        *task
    }

    fn run(&self, task: Job) -> Result<Done, String> {
        match task {
            Job::Tile(key) => self.tile(key).map(Done::Tile),
            Job::Region(x, z) => self.sites([x, z]).map(Done::Region),
            Job::Spawn => self.spawn().map(Done::Spawn),
        }
    }
}

fn named_color(name: &str) -> [u8; 3] {
    biome_color_by_name(name).unwrap_or_else(|| {
        let hash = name.bytes().fold(0x811C_9DC5u32, |hash, byte| {
            (hash ^ u32::from(byte)).wrapping_mul(0x0100_0193)
        });
        [hash, hash >> 8, hash >> 16].map(|part| 70 + (part & 0x7F) as u8)
    })
}

struct Biomes<Id> {
    known: FxHashMap<Id, u8>,
    list: Vec<BiomeTone>,
}

impl<Id: std::hash::Hash + Eq> Biomes<Id> {
    fn new() -> Self {
        Self {
            known: FxHashMap::default(),
            list: Vec::new(),
        }
    }

    fn index(&mut self, id: Id, tone: impl FnOnce() -> BiomeTone) -> u8 {
        *self.known.entry(id).or_insert_with(|| {
            self.list.push(tone());
            (self.list.len() - 1).min(255) as u8
        })
    }
}

fn scaled(color: [u8; 3], by: f32) -> [u8; 3] {
    color.map(|value| (f32::from(value) * by).round().clamp(0.0, 255.0) as u8)
}

fn blended(from: [u8; 3], to: [u8; 3], part: f32) -> [u8; 3] {
    std::array::from_fn(|index| {
        let (from, to) = (f32::from(from[index]), f32::from(to[index]));
        (from + (to - from) * part).round() as u8
    })
}

fn block_color(block: &VoxelBlock, tiles: &[[u8; 3]]) -> [u8; 3] {
    let texture = tiles.get(usize::from(block.face_tiles[TOP]));
    let base = texture.copied().unwrap_or(block.color);
    if block.tinted >> TOP & 1 == 0 {
        return base;
    }
    std::array::from_fn(|index| (u16::from(base[index]) * u16::from(block.tint[index]) / 255) as u8)
}

fn column_top(column: &LodColumn) -> Option<f32> {
    [column.ground, column.water, column.cover]
        .iter()
        .flatten()
        .map(|layer| layer.top)
        .reduce(f32::max)
}

fn column_color(column: &LodColumn, tiles: &[[u8; 3]]) -> [u8; 3] {
    let Some(ground) = column.ground else {
        return VOID_COLOR;
    };
    let land = block_color(&ground.block, tiles);
    if let Some(cover) = column.cover {
        return scaled(block_color(&cover.block, tiles), 0.86);
    }
    let Some(water) = column.water else {
        return land;
    };
    let depth = (water.top - ground.top).max(0.0);
    let deep = scaled(water.block.tint, 0.62);
    let part = 1.0 - (-depth / 11.0).exp() * 0.62;
    let murky = blended(scaled(land, 0.8), deep, part);
    scaled(murky, 1.0 - 0.22 * (1.0 - (-depth / 40.0).exp()))
}

fn relief(step: i32, west: f32, east: f32, north: f32, south: f32) -> u8 {
    let slope = ((east - west) + (south - north)) / (2.0 * step as f32);
    let strength = 0.30 * (step as f32).powf(0.42);
    let light = (slope * strength).clamp(-0.42, 0.34);
    (f32::from(FLAT) * (1.0 + light)).round() as u8
}

impl Source {
    pub(super) fn classic(
        version: &'static VersionEntry,
        seed: Seed,
        dimension: Dimension,
    ) -> Self {
        Self::Classic(Classic {
            version,
            seed,
            dimension,
            strongholds: OnceLock::new(),
        })
    }

    fn dimension(&self) -> Dimension {
        match self {
            Self::Jar { world, .. } => world.dimension(),
            Self::Classic(classic) => classic.dimension,
        }
    }

    fn slime(&self, chunk_x: i32, chunk_z: i32) -> bool {
        match self {
            _ if self.dimension() != Dimension::Overworld => false,
            Self::Classic(classic) if classic.version.edition == Edition::Bedrock => {
                is_bedrock_slime_chunk(chunk_x, chunk_z)
            }
            Self::Classic(classic) => is_slime_chunk(classic.seed, chunk_x, chunk_z),
            Self::Jar { seed, .. } => is_slime_chunk(*seed, chunk_x, chunk_z),
        }
    }

    pub(super) fn only_slime(&self) -> bool {
        matches!(self, Self::Classic(classic) if classic.only_slime())
    }

    fn tile(&self, (level, x, z): TileKey) -> Result<MapTile, String> {
        let step = 1 << level;
        let min = [x, z].map(|at| at * CELLS * step - step);
        match self {
            Self::Jar { world, .. } if world.dimension() == Dimension::Nether => {
                jar_biome_tile(world, min, step)
            }
            Self::Jar { world, .. } => jar_tile(world, min, step),
            Self::Classic(classic) => classic.tile(min, step),
        }
    }

    pub(super) fn biome_names(&self) -> Result<Vec<BiomeTone>, String> {
        match self {
            Self::Jar { world, .. } => Ok(world
                .generator()?
                .dimension_biomes()
                .into_iter()
                .map(|biome| BiomeTone {
                    color: named_color(&biome.name),
                    name: biome.name,
                })
                .collect()),
            Self::Classic(classic) if classic.only_slime() => Ok(Vec::new()),
            Self::Classic(_) => {
                let mut found = FxHashSet::default();
                for level in [5, 8] {
                    for at in [(-1, -1), (0, -1), (-1, 0), (0, 0)] {
                        let tile = self.tile((level, at.0, at.1))?;
                        found.extend(tile.biomes.into_iter().map(|biome| biome.name));
                    }
                }
                let mut names: Vec<String> = found.into_iter().collect();
                names.sort();
                Ok(names
                    .into_iter()
                    .map(|name| BiomeTone {
                        color: named_color(&name),
                        name,
                    })
                    .collect())
            }
        }
    }

    pub(super) fn biomes(
        &self,
        min: [i32; 2],
        side: i32,
        step: i32,
    ) -> Result<Vec<String>, String> {
        match self {
            Self::Jar { world, .. } => {
                let generator = world.generator()?;
                let grid = generator.biome_grid(min, side, step);
                let mut names: FxHashMap<u16, String> = FxHashMap::default();
                Ok(grid
                    .into_iter()
                    .map(|id| {
                        let name = names.entry(id).or_insert_with(|| generator.biome(id).name);
                        name.clone()
                    })
                    .collect())
            }
            Self::Classic(classic) => {
                let grid = classic.biome_ids(min, side, step)?;
                Ok(grid
                    .into_iter()
                    .map(|id| biome_name(classic.version, BiomeId(id)))
                    .collect())
            }
        }
    }

    fn sites(&self, [x, z]: [i32; 2]) -> Result<Vec<Site>, String> {
        match self {
            Self::Jar { world, .. } => {
                let chunks = REGION / 16;
                let min = [x * chunks, z * chunks];
                let area = ChunkArea {
                    min,
                    max: min.map(|edge| edge + chunks - 1),
                };
                let found = world.generator()?.structures_in(area);
                Ok(found
                    .map_err(|err| format!("{err:#}"))?
                    .into_iter()
                    .map(|site| Site {
                        kind: site.kind,
                        x: site.x,
                        y: Some(site.y),
                        z: site.z,
                    })
                    .collect())
            }
            Self::Classic(classic) => classic.sites([x, z]),
        }
    }

    fn spawn(&self) -> Result<Site, String> {
        let (x, y, z) = match self {
            Self::Jar { world, .. } => {
                let spawn = world.generator()?.world_spawn();
                let spawn = spawn.map_err(|err| format!("{err:#}"))?;
                (
                    i64::from(spawn.x),
                    Some(i64::from(spawn.y)),
                    i64::from(spawn.z),
                )
            }
            Self::Classic(classic) => {
                let spawn = classic.generator()?.spawn();
                let spawn = spawn.map_err(|err| err.to_string())?;
                (spawn.x, None, spawn.z)
            }
        };
        Ok(Site {
            kind: StructureKind::WorldSpawn,
            x,
            y,
            z,
        })
    }
}

fn jar_biome_tile(world: &World, min: [i32; 2], step: i32) -> Result<MapTile, String> {
    let generator = world.generator()?;
    let grid = generator.biome_grid(min.map(|edge| edge + step / 2), SIDE, step);
    let mut biomes = Biomes::new();
    let biome: Vec<u8> = grid
        .into_iter()
        .map(|id| {
            biomes.index(id, || {
                let name = generator.biome(id).name;
                BiomeTone {
                    color: named_color(&name),
                    name,
                }
            })
        })
        .collect();
    Ok(MapTile {
        land: biome
            .iter()
            .map(|index| biomes.list[usize::from(*index)].color)
            .collect(),
        shade: vec![FLAT; AREA],
        height: vec![VOID; AREA],
        biome,
        biomes: biomes.list,
    })
}

pub(super) struct LandPicture {
    pub(super) image: egui::ColorImage,
    pub(super) min: [f64; 2],
    pub(super) size: [f64; 2],
}

pub(super) fn land_picture(
    world: &World,
    low: [f64; 2],
    high: [f64; 2],
) -> Result<LandPicture, String> {
    let step = (0..TOP_LEVEL)
        .map(|level| 1 << level)
        .find(|step| high[0] - low[0] <= f64::from(step * 1100))
        .unwrap_or(1 << TOP_LEVEL);
    let wide = CELLS * step;
    let first = low.map(|edge| (edge / f64::from(wide)).floor() as i32);
    let count = [0, 1].map(|axis| (high[axis] / f64::from(wide)).ceil() as i32 - first[axis]);
    let tiles: Vec<MapTile> = (0..count[0] * count[1])
        .into_par_iter()
        .map(|index| {
            let at = [first[0] + index % count[0], first[1] + index / count[0]];
            jar_tile(world, at.map(|at| at * wide - step), step)
        })
        .collect::<Result<_, _>>()?;
    let [columns, rows] = count.map(|tiles| tiles * CELLS);
    let pixels = (0..columns * rows).map(|index| {
        let (x, z) = (index % columns, index / columns);
        let tile = &tiles[(z / CELLS * count[0] + x / CELLS) as usize];
        let cell = ((z % CELLS + 1) * SIDE + x % CELLS + 1) as usize;
        let [r, g, b] = scaled(
            tile.land[cell],
            f32::from(tile.shade[cell]) / f32::from(FLAT),
        );
        Color32::from_rgb(r, g, b)
    });
    Ok(LandPicture {
        image: egui::ColorImage::new([columns as usize, rows as usize], pixels.collect()),
        min: first.map(|edge| f64::from(edge * wide)),
        size: count.map(|tiles| f64::from(tiles * wide)),
    })
}

fn jar_tile(world: &World, min: [i32; 2], step: i32) -> Result<MapTile, String> {
    let generator = world.generator()?;
    let tiles = world.tile_colors();
    let [x, z] = min.map(i64::from);
    let far = generator
        .far_tile(x, z, SIDE as usize, step)
        .map_err(|err| format!("{err:#}"))?;
    let tops = far.tops();
    let height = |x: i32, z: i32| match [x, z].iter().all(|at| (0..SIDE).contains(at)) {
        true => tops[(z * SIDE + x) as usize].map(|(top, _)| top),
        false => column_top(far.column(x, z)),
    };
    let mut biomes = Biomes::new();
    let mut tile = MapTile {
        land: Vec::with_capacity(AREA),
        shade: Vec::with_capacity(AREA),
        height: Vec::with_capacity(AREA),
        biome: Vec::with_capacity(AREA),
        biomes: Vec::new(),
    };
    for z in 0..SIDE {
        for x in 0..SIDE {
            let column = far.column(x, z);
            let top = height(x, z);
            let at = |x: i32, z: i32| height(x, z).or(top).unwrap_or(0.0);
            tile.land.push(match tops[(z * SIDE + x) as usize] {
                Some((_, roof)) if top > column_top(column) => block_color(roof, tiles),
                _ => column_color(column, tiles),
            });
            tile.shade.push(match top {
                Some(_) => relief(step, at(x - 1, z), at(x + 1, z), at(x, z - 1), at(x, z + 1)),
                None => FLAT,
            });
            tile.height
                .push(top.map_or(VOID, |top| top.ceil() as i16 - 1));
            let id = far.biomes[((z + 1) * (SIDE + 2) + x + 1) as usize];
            tile.biome.push(biomes.index(id, || {
                let name = generator.biome(id).name;
                BiomeTone {
                    color: named_color(&name),
                    name,
                }
            }));
        }
    }
    tile.biomes = biomes.list;
    Ok(tile)
}

impl Classic {
    fn generator(&self) -> Result<CubiomesGenerator, String> {
        CubiomesGenerator::new(self.version, self.dimension, self.seed, GenFlags::NONE)
            .map_err(|err| err.to_string())
    }

    fn biome_ids(&self, min: [i32; 2], side: i32, step: i32) -> Result<Vec<i32>, String> {
        let scale = match step {
            ..16 => 4,
            16..64 => 16,
            64..256 => 64,
            _ => 256,
        };
        let edge = min.map(|edge| edge.div_euclid(scale));
        let last = min.map(|edge| (edge + (side - 1) * step).div_euclid(scale));
        let [width, height] = [last[0] - edge[0] + 1, last[1] - edge[1] + 1];
        let origin = GridPos {
            x: edge[0],
            y: 63,
            z: edge[1],
        };
        let grid = self
            .generator()?
            .biomes(scale, origin, [width as usize, 1, height as usize])
            .map_err(|err| err.to_string())?;
        let cell = |index: i32, axis: usize| {
            ((min[axis] + index * step).div_euclid(scale) - edge[axis]) as usize
        };
        Ok((0..side * side)
            .map(|i| {
                grid.get(cell(i % side, 0), 0, cell(i / side, 1))
                    .unwrap_or(-1)
            })
            .collect())
    }

    fn heights(&self, min: [i32; 2], step: i32) -> Option<Vec<f32>> {
        let known = self.dimension == Dimension::Overworld
            && step <= 16
            && self.version.capability(Aspect::Terrain).is_supported();
        if !known {
            return None;
        }
        let side = SIDE + 2;
        let min = min.map(|edge| edge - step);
        let edge = min.map(|edge| edge.div_euclid(4));
        let last = min.map(|edge| (edge + (side - 1) * step).div_euclid(4));
        let [width, height] = [last[0] - edge[0] + 1, last[1] - edge[1] + 1].map(|n| n as usize);
        let grid = self
            .generator()
            .ok()?
            .approx_heights(edge[0], edge[1], width, height)
            .ok()?;
        let cell = |index: i32, axis: usize| {
            ((min[axis] + index * step).div_euclid(4) - edge[axis]) as usize
        };
        let heights = (0..side * side).map(|i| grid[cell(i / side, 1) * width + cell(i % side, 0)]);
        Some(heights.collect())
    }

    fn only_slime(&self) -> bool {
        !self.version.capability(Aspect::Biomes).is_supported()
    }

    fn tile(&self, min: [i32; 2], step: i32) -> Result<MapTile, String> {
        if self.only_slime() {
            return Ok(MapTile::blank());
        }
        let ids = self.biome_ids(min, SIDE, step)?;
        let heights = self.heights(min, step);
        let mut biomes = Biomes::new();
        let biome: Vec<u8> = ids
            .into_iter()
            .map(|id| {
                biomes.index(id, || BiomeTone {
                    name: biome_name(self.version, BiomeId(id)),
                    color: biome_color(BiomeId(id)),
                })
            })
            .collect();
        let at = |x: i32, z: i32| {
            let heights = heights.as_ref()?;
            let height = heights[((z + 1) * (SIDE + 2) + x + 1) as usize];
            height.is_finite().then_some(height)
        };
        let cells = || (0..SIDE).flat_map(|z| (0..SIDE).map(move |x| (x, z)));
        Ok(MapTile {
            land: biome
                .iter()
                .map(|index| biomes.list[usize::from(*index)].color)
                .collect(),
            shade: cells()
                .map(|(x, z)| {
                    let Some(middle) = at(x, z).filter(|height| *height >= 62.0) else {
                        return FLAT;
                    };
                    let near = |x, z| at(x, z).unwrap_or(middle);
                    relief(
                        step.max(4),
                        near(x - 1, z),
                        near(x + 1, z),
                        near(x, z - 1),
                        near(x, z + 1),
                    )
                })
                .collect(),
            height: cells()
                .map(|(x, z)| at(x, z).map_or(VOID, |height| height.round() as i16))
                .collect(),
            biome,
            biomes: biomes.list,
        })
    }

    fn sites(&self, [region_x, region_z]: [i32; 2]) -> Result<Vec<Site>, String> {
        if self.version.edition == Edition::Bedrock
            || !self.version.capability(Aspect::Structures).is_supported()
        {
            return Ok(Vec::new());
        }
        let min = [region_x, region_z].map(|at| i64::from(at) * i64::from(REGION));
        let inside = |x: i64, z: i64| {
            (min[0]..min[0] + i64::from(REGION)).contains(&x)
                && (min[1]..min[1] + i64::from(REGION)).contains(&z)
        };
        let mut generator = self.generator()?;
        let mut found = Vec::new();
        for kind in supported_structures(self.version) {
            if kind == StructureKind::Stronghold {
                continue;
            }
            let Ok(Some(config)) = structure_config(self.version, kind) else {
                continue;
            };
            if config.dimension != self.dimension || config.region_size <= 0 {
                continue;
            }
            let span = i64::from(config.region_size) * 16;
            let cells = |axis: usize| {
                let last = min[axis] + i64::from(REGION) - 1;
                min[axis].div_euclid(span) - 1..=last.div_euclid(span)
            };
            for z in cells(1) {
                for x in cells(0) {
                    let place = structure_pos(self.version, kind, self.seed, x as i32, z as i32);
                    let Ok(Some(place)) = place else {
                        continue;
                    };
                    if inside(place.x, place.z)
                        && generator
                            .structure_viable(kind, place.x as i32, place.z as i32)
                            .unwrap_or(false)
                    {
                        found.push(Site {
                            kind,
                            x: place.x,
                            y: None,
                            z: place.z,
                        });
                    }
                }
            }
        }
        if self.dimension == Dimension::Overworld {
            let strongholds = self.strongholds.get_or_init(|| self.all_strongholds());
            let near = strongholds.iter().filter(|site| inside(site.x, site.z));
            found.extend(near.cloned());
        }
        Ok(found)
    }

    fn all_strongholds(&self) -> Vec<Site> {
        let Ok(mut generator) = self.generator() else {
            return Vec::new();
        };
        let Ok(mut search) = generator.start_strongholds() else {
            return Vec::new();
        };
        std::iter::from_fn(|| search.next(&generator).ok().flatten())
            .take(MAX_STRONGHOLDS)
            .map(|place| Site {
                kind: StructureKind::Stronghold,
                x: place.x,
                y: None,
                z: place.z,
            })
            .collect()
    }
}

impl MapTile {
    fn blank() -> Self {
        let biome = BiomeTone {
            name: "unknown biome".to_string(),
            color: BLANK,
        };
        Self {
            land: vec![BLANK; AREA],
            shade: vec![FLAT; AREA],
            height: vec![VOID; AREA],
            biome: vec![0; AREA],
            biomes: vec![biome],
        }
    }

    fn paint(&self, (level, x, z): TileKey, paint: &Paint, source: &Source) -> egui::ColorImage {
        let step = 1 << level;
        let min = [x, z].map(|at| at * CELLS * step - step);
        let only = paint
            .only
            .as_ref()
            .map(|name| self.biomes.iter().position(|biome| biome.name == *name));
        let slime = (paint.slime || source.only_slime()) && step <= 8;
        let mut slime_chunks: FxHashMap<(i32, i32), bool> = FxHashMap::default();
        let band = |index: usize| self.height[index].div_euclid(CONTOUR_STEP);
        let pixels = (0..AREA).map(|index| {
            let (x, z) = (index as i32 % SIDE, index as i32 / SIDE);
            let biome = usize::from(self.biome[index]);
            let light = f32::from(self.shade[index]) / f32::from(FLAT);
            let mut color = match paint.style {
                MapStyle::Terrain => scaled(self.land[index], light),
                MapStyle::Biomes => scaled(self.biomes[biome].color, 1.0 + (light - 1.0) * 0.6),
            };
            if paint.contours && self.height[index] != VOID && x + 1 < SIDE && z + 1 < SIDE {
                let here = band(index);
                if here != band(index + 1) || here != band(index + SIDE as usize) {
                    color = scaled(color, 0.68);
                }
            }
            if let Some(only) = only
                && only != Some(biome)
            {
                let gray = color.iter().map(|value| u32::from(*value)).sum::<u32>() / 3;
                color = scaled([gray as u8; 3], 0.38);
            }
            if slime {
                let chunk = (
                    (min[0] + x * step).div_euclid(16),
                    (min[1] + z * step).div_euclid(16),
                );
                let green = slime_chunks
                    .entry(chunk)
                    .or_insert_with(|| source.slime(chunk.0, chunk.1));
                if *green {
                    color = blend_slime_color(color);
                }
            }
            let [r, g, b] = color;
            Color32::from_rgb(r, g, b)
        });
        egui::ColorImage::new([SIDE as usize; 2], pixels.collect())
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct MapView {
    pub(super) center: [f64; 2],
    pub(super) scale: f64,
}

impl MapView {
    pub(super) fn to_screen(self, rect: Rect, x: f64, z: f64) -> Pos2 {
        let away =
            [x - self.center[0], z - self.center[1]].map(|value| (value / self.scale) as f32);
        rect.center() + egui::vec2(away[0], away[1])
    }

    pub(super) fn to_world(self, rect: Rect, at: Pos2) -> [f64; 2] {
        let away = at - rect.center();
        [
            self.center[0] + f64::from(away.x) * self.scale,
            self.center[1] + f64::from(away.y) * self.scale,
        ]
    }

    fn level(self) -> u8 {
        self.scale.log2().ceil().clamp(0.0, f64::from(TOP_LEVEL)) as u8
    }

    fn cells(self, rect: Rect, size: f64) -> impl Iterator<Item = (i32, i32)> {
        let [low, high] = [rect.min, rect.max].map(|corner| self.to_world(rect, corner));
        let edge = move |value: f64| (value / size).floor() as i32;
        (edge(low[1])..=edge(high[1]))
            .flat_map(move |z| (edge(low[0])..=edge(high[0])).map(move |x| (x, z)))
    }
}

struct Sheet {
    texture: Option<egui::TextureHandle>,
    options: egui::TextureOptions,
    place: FxHashMap<TileKey, u16>,
    owner: Vec<Option<TileKey>>,
    used: Vec<u64>,
}

impl Sheet {
    fn new(options: egui::TextureOptions) -> Self {
        Self {
            texture: None,
            options,
            place: FxHashMap::default(),
            owner: vec![None; SHEET_SLOTS],
            used: vec![0; SHEET_SLOTS],
        }
    }

    fn clear(&mut self) {
        self.place.clear();
        self.owner.fill(None);
        self.used.fill(0);
    }

    fn slot(
        &mut self,
        ctx: &egui::Context,
        key: TileKey,
        stamp: u64,
        budget: &mut u32,
        image: impl FnOnce() -> egui::ColorImage,
    ) -> Option<u16> {
        if let Some(slot) = self.place.get(&key) {
            self.used[usize::from(*slot)] = stamp;
            return Some(*slot);
        }
        *budget = budget.checked_sub(1)?;
        let slot = (0..SHEET_SLOTS).min_by_key(|slot| self.used[*slot])?;
        if self.used[slot] == stamp {
            return None;
        }
        if let Some(old) = self.owner[slot].replace(key) {
            self.place.remove(&old);
        }
        self.place.insert(key, slot as u16);
        self.used[slot] = stamp;
        let side = SIDE as usize;
        let options = self.options;
        let texture = self.texture.get_or_insert_with(|| {
            let blank = egui::ColorImage::filled([SHEET_COLUMNS * side; 2], Color32::BLACK);
            ctx.load_texture("map-tiles", blank, options)
        });
        let at = [slot % SHEET_COLUMNS * side, slot / SHEET_COLUMNS * side];
        texture.set_partial(at, image(), options);
        Some(slot as u16)
    }
}

struct Entry {
    tile: Arc<MapTile>,
    used: u64,
    born: Instant,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(super) struct MapStatus {
    pub(super) wanted: usize,
    pub(super) ready: usize,
}

pub(super) struct Atlas {
    pool: Pool<Source>,
    source: Option<Arc<Source>>,
    tiles: FxHashMap<TileKey, Entry>,
    regions: FxHashMap<(i32, i32), Vec<Site>>,
    spawn: Option<Site>,
    failed: FxHashSet<Job>,
    asked: Vec<Job>,
    sheets: [Sheet; 2],
    paint: Paint,
    stamp: u64,
    pub(super) error: Option<String>,
}

fn parent((level, x, z): TileKey, up: u8) -> TileKey {
    (level + up, x >> up, z >> up)
}

fn quad(mesh: &mut egui::Mesh, rect: Rect, slot: u16, part: Rect, tint: Color32) {
    let whole = SHEET_COLUMNS as f32 * SIDE as f32;
    let slot = usize::from(slot);
    let corner = egui::vec2(
        (slot % SHEET_COLUMNS) as f32 * SIDE as f32 + 1.0,
        (slot / SHEET_COLUMNS) as f32 * SIDE as f32 + 1.0,
    );
    let uv = |at: Pos2| ((at.to_vec2() * CELLS as f32 + corner) / whole).to_pos2();
    mesh.add_rect_with_uv(rect, Rect::from_min_max(uv(part.min), uv(part.max)), tint);
}

impl Atlas {
    pub(super) fn new(threads: usize, wake: impl Fn() + Clone + Send + 'static) -> Self {
        Self {
            pool: Pool::new("map", threads, wake),
            source: None,
            tiles: FxHashMap::default(),
            regions: FxHashMap::default(),
            spawn: None,
            failed: FxHashSet::default(),
            asked: Vec::new(),
            sheets: [egui::TextureOptions::LINEAR, egui::TextureOptions::NEAREST].map(Sheet::new),
            paint: Paint::default(),
            stamp: 0,
            error: None,
        }
    }

    pub(super) fn open(&mut self, source: Option<Source>) {
        self.source = source.map(Arc::new);
        self.tiles.clear();
        self.regions.clear();
        self.spawn = None;
        self.failed.clear();
        self.asked.clear();
        self.error = None;
        self.sheets.iter_mut().for_each(Sheet::clear);
        self.pool.begin(self.source.clone());
    }

    pub(super) fn source(&self) -> Option<&Arc<Source>> {
        self.source.as_ref()
    }

    pub(super) fn slime(&self, chunk_x: i32, chunk_z: i32) -> bool {
        let source = self.source.as_ref();
        source.is_some_and(|source| source.slime(chunk_x, chunk_z))
    }

    pub(super) fn idle(&self) -> bool {
        self.asked.is_empty()
    }

    pub(super) fn rest(&mut self) {
        self.ask(Vec::new());
    }

    pub(super) fn scout(&mut self, rect: Rect, view: MapView) {
        self.collect();
        let jobs = self.missing_regions(rect, view);
        self.ask(jobs);
    }

    fn missing_regions(&self, rect: Rect, view: MapView) -> Vec<Job> {
        view.cells(rect, f64::from(REGION))
            .filter(|at| !self.regions.contains_key(at))
            .map(|(x, z)| Job::Region(x, z))
            .collect()
    }

    fn ask(&mut self, mut jobs: Vec<Job>) {
        jobs.retain(|job| !self.failed.contains(job));
        if jobs != self.asked {
            self.pool.assign(jobs.iter().rev().copied().collect());
            self.asked = jobs;
        }
    }

    fn collect(&mut self) {
        for report in self.pool.collect() {
            match (report.job, report.done) {
                (Job::Tile(key), Ok(Done::Tile(tile))) => {
                    let entry = Entry {
                        tile: Arc::new(tile),
                        used: self.stamp,
                        born: Instant::now(),
                    };
                    self.tiles.insert(key, entry);
                }
                (Job::Region(x, z), Ok(Done::Region(sites))) => {
                    self.regions.insert((x, z), sites);
                }
                (_, Ok(Done::Spawn(site))) => self.spawn = Some(site),
                (job, Err(error)) => {
                    self.failed.insert(job);
                    if matches!(job, Job::Tile(_)) {
                        self.error = Some(error);
                    }
                }
                _ => {}
            }
        }
        if self.tiles.len() > KEEP_TILES {
            let mut ages: Vec<u64> = self.tiles.values().map(|entry| entry.used).collect();
            let spare = ages.len() - KEEP_TILES * 3 / 4;
            let (_, limit, _) = ages.select_nth_unstable(spare);
            let limit = *limit;
            self.tiles.retain(|_, entry| entry.used >= limit);
        }
    }

    pub(super) fn draw(
        &mut self,
        painter: &egui::Painter,
        rect: Rect,
        view: MapView,
        paint: &Paint,
        with_sites: bool,
    ) -> MapStatus {
        self.stamp += 1;
        self.collect();
        let Some(source) = self.source.clone() else {
            return MapStatus::default();
        };
        if self.paint != *paint {
            self.paint = paint.clone();
            self.sheets.iter_mut().for_each(Sheet::clear);
        }
        let ctx = painter.ctx().clone();
        let level = view.level();
        let size = f64::from(CELLS << level);
        let middle = view.center.map(|at| (at / size - 0.5) as f32);
        let mut keys: Vec<TileKey> = view.cells(rect, size).map(|(x, z)| (level, x, z)).collect();
        keys.sort_by(|a, b| {
            let away = |key: &TileKey| (key.1 as f32 - middle[0]).hypot(key.2 as f32 - middle[1]);
            away(a).total_cmp(&away(b))
        });
        let mut wanted: Vec<Job> = Vec::new();
        let mut previews: Vec<TileKey> = Vec::new();
        let mut layers: [Vec<(TileKey, TileKey, f32)>; 3] = Default::default();
        let mut status = MapStatus {
            wanted: keys.len(),
            ready: 0,
        };
        for key in keys {
            let age = self.touch(key);
            if let Some(age) = age {
                status.ready += 1;
                layers[2].push((key, key, age));
                if age >= 1.0 {
                    continue;
                }
            } else {
                wanted.push(Job::Tile(key));
            }
            let above = (1..=TOP_LEVEL - level)
                .map(|up| parent(key, up))
                .find(|key| self.touch(*key).is_some());
            match above {
                Some(above) => layers[0].push((above, key, 1.0)),
                None => previews.push(parent(key, PREVIEW.min(TOP_LEVEL - level))),
            }
            if level > 0 && age.is_none() {
                for index in 0..4 {
                    let child = (level - 1, key.1 * 2 + index % 2, key.2 * 2 + index / 2);
                    if self.touch(child).is_some() {
                        layers[1].push((child, child, 1.0));
                    }
                }
            }
        }
        let crisp = usize::from(view.scale < 0.5);
        let mut budget = PAINTS_PER_FRAME;
        let mut mesh = egui::Mesh::default();
        for (from, key, alpha) in layers.into_iter().flatten() {
            let entry = &self.tiles[&from];
            let slot = self.sheets[crisp].slot(&ctx, from, self.stamp, &mut budget, || {
                entry.tile.paint(from, paint, &source)
            });
            let Some(slot) = slot else {
                continue;
            };
            let size = f64::from(CELLS << key.0);
            let corner = |x: i32, z: i32| {
                let at = view.to_screen(rect, f64::from(x) * size, f64::from(z) * size);
                at.round_to_pixels(painter.pixels_per_point())
            };
            let target = Rect::from_min_max(corner(key.1, key.2), corner(key.1 + 1, key.2 + 1));
            let up = from.0 - key.0;
            let share = 1.0 / (1u32 << up) as f32;
            let first = egui::pos2(
                (key.1 - (from.1 << up)) as f32 * share,
                (key.2 - (from.2 << up)) as f32 * share,
            );
            let part = Rect::from_min_size(first, egui::Vec2::splat(share));
            quad(
                &mut mesh,
                target,
                slot,
                part,
                Color32::WHITE.gamma_multiply(alpha),
            );
        }
        if let Some(texture) = &self.sheets[crisp].texture {
            mesh.texture_id = texture.id();
            painter.add(mesh);
        }
        previews.sort_unstable();
        previews.dedup();
        let mut jobs: Vec<Job> = previews.into_iter().map(Job::Tile).collect();
        jobs.append(&mut wanted);
        if with_sites {
            if self.spawn.is_none() && source.dimension() == Dimension::Overworld {
                jobs.push(Job::Spawn);
            }
            jobs.extend(self.missing_regions(rect, view));
        }
        self.ask(jobs);
        if budget == 0 || status.ready > 0 && self.fading() {
            ctx.request_repaint();
        }
        status
    }

    fn fading(&self) -> bool {
        self.tiles.values().any(|entry| {
            entry.used == self.stamp && entry.born.elapsed().as_secs_f32() < FADE_SECONDS
        })
    }

    fn touch(&mut self, key: TileKey) -> Option<f32> {
        let entry = self.tiles.get_mut(&key)?;
        entry.used = self.stamp;
        Some((entry.born.elapsed().as_secs_f32() / FADE_SECONDS).min(1.0))
    }

    pub(super) fn sites(&self, rect: Rect, view: MapView) -> Vec<&Site> {
        let mut found: Vec<&Site> = view
            .cells(rect.expand(20.0), f64::from(REGION))
            .filter_map(|at| self.regions.get(&at))
            .flatten()
            .collect();
        found.extend(&self.spawn);
        found
    }

    pub(super) fn sample(&self, view: MapView, [x, z]: [f64; 2]) -> Option<(&str, Option<i16>)> {
        let level = view.level();
        (level..=TOP_LEVEL)
            .chain((0..level).rev())
            .find_map(|level| {
                let step = 1 << level;
                let cell = [x, z].map(|at| (at.floor() as i64).div_euclid(step) as i32);
                let key = (level, cell[0].div_euclid(CELLS), cell[1].div_euclid(CELLS));
                let tile = &self.tiles.get(&key)?.tile;
                let [x, z] = cell.map(|cell| cell.rem_euclid(CELLS) + 1);
                let index = (z * SIDE + x) as usize;
                let biome = tile.biomes.get(usize::from(tile.biome[index]))?;
                let height = Some(tile.height[index]).filter(|height| *height != VOID);
                Some((biome.name.as_str(), height))
            })
    }

    pub(super) fn legend(&self, rect: Rect, view: MapView) -> Vec<(BiomeTone, f32)> {
        let level = view.level();
        let mut counts: Vec<(&BiomeTone, usize)> = Vec::new();
        let mut total = 0;
        for (x, z) in view.cells(rect, f64::from(CELLS << level)) {
            let Some(entry) = self.tiles.get(&(level, x, z)) else {
                continue;
            };
            let mut here = vec![0usize; entry.tile.biomes.len()];
            for index in &entry.tile.biome {
                here[usize::from(*index)] += 1;
            }
            total += AREA;
            for (tone, count) in entry.tile.biomes.iter().zip(here) {
                match counts.iter_mut().find(|(known, _)| *known == tone) {
                    Some((_, sum)) => *sum += count,
                    None => counts.push((tone, count)),
                }
            }
        }
        counts.sort_by_key(|(_, count)| std::cmp::Reverse(*count));
        counts
            .into_iter()
            .map(|(tone, count)| (tone.clone(), count as f32 / total.max(1) as f32))
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn map_positions_survive_the_round_trip() {
        let rect = Rect::from_min_size(egui::pos2(80.0, 40.0), egui::vec2(900.0, 600.0));
        let view = MapView {
            center: [-1234.5, 987.0],
            scale: 3.0,
        };
        let at = view.to_screen(rect, -1000.0, 800.0);
        let [x, z] = view.to_world(rect, at);
        assert!((x + 1000.0).abs() < 0.01 && (z - 800.0).abs() < 0.01);
        assert_eq!(view.level(), 2);
    }

    #[test]
    fn classic_tiles_match_their_direct_biome_samples() {
        let version = find(Edition::Java, "1.17").expect("version");
        let seed = Seed::parse(Edition::Java, "dasboot").expect("seed");
        let source = Source::classic(version, seed, Dimension::Overworld);
        let tile = source.tile((2, 3, -5)).expect("tile");
        let direct = source
            .biomes([3 * CELLS * 4, -5 * CELLS * 4], CELLS, 4)
            .expect("biomes");
        for (index, name) in direct.iter().enumerate() {
            let [x, z] = [index as i32 % CELLS, index as i32 / CELLS];
            let own = tile.biome[((z + 1) * SIDE + x + 1) as usize];
            assert_eq!(tile.biomes[usize::from(own)].name, *name);
        }
    }

    #[test]
    fn slime_chunks_tint_the_tile() {
        let version = find(Edition::Bedrock, "1.21").expect("version");
        let seed = Seed::parse(Edition::Bedrock, "dasboot").expect("seed");
        let source = Source::classic(version, seed, Dimension::Overworld);
        let tile = source.tile((0, 0, 0)).expect("tile");
        let plain = tile.paint((0, 0, 0), &Paint::default(), &source);
        let slimy = Paint {
            slime: true,
            ..Paint::default()
        };
        let slimy = tile.paint((0, 0, 0), &slimy, &source);
        for index in 0..AREA {
            let [x, z] = [index as i32 % SIDE, index as i32 / SIDE].map(|cell| cell - 1);
            let slime = is_bedrock_slime_chunk(x.div_euclid(16), z.div_euclid(16));
            assert_eq!(plain.pixels()[index] != slimy.pixels()[index], slime);
        }
    }

    #[test]
    fn versions_without_biomes_show_their_slime_chunks() {
        let version = find(Edition::Bedrock, "1.16").expect("version");
        let seed = Seed::parse(Edition::Bedrock, "-99").expect("seed");
        let source = Source::classic(version, seed, Dimension::Overworld);
        let tile = source.tile((0, 0, 0)).expect("tile");
        let shown = tile.paint((0, 0, 0), &Paint::default(), &source);
        let [r, g, b] = BLANK;
        for (index, pixel) in shown.pixels().iter().enumerate() {
            let [x, z] = [index as i32 % SIDE, index as i32 / SIDE].map(|cell| cell - 1);
            let slime = is_bedrock_slime_chunk(x.div_euclid(16), z.div_euclid(16));
            assert_eq!(*pixel != Color32::from_rgb(r, g, b), slime);
        }
        assert!(source.biome_names().expect("names").is_empty());
        assert!(source.sites([0, 0]).expect("sites").is_empty());
    }
}
