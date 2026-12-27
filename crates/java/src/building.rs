use crate::Java263Generator;
use crate::growth::{Field, Growth, any_feature};
use chunker_data::blocks::{BlockRegistry, BlockState};
use chunker_worldgen::chunk::HeightmapKind;
use chunker_worldgen::feature::kinds::Feature;
use chunker_worldgen::structure::cache::Reference;
use chunker_worldgen::structure::geom::BoundingBox;
use chunker_worldgen::structure::registry::StructureRegistry;
use mcseedr_core::{Dimension, LodBox, VoxelBlock};
use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex, OnceLock, PoisonError};

const SIDES: [[i32; 3]; 6] = [
    [1, 0, 0],
    [-1, 0, 0],
    [0, 1, 0],
    [0, -1, 0],
    [0, 0, 1],
    [0, 0, -1],
];
const OPEN: u16 = u16::MAX;
const FILLED: u16 = u16::MAX - 1;
const SCALES: usize = 4;
const GRAIN: i32 = 1 << (SCALES - 1);
const FOOTING: i32 = 3;
const LEAST: usize = 3;
const LAND_STEP: i32 = 4;
const MOST_BUILDINGS: usize = 1024;
const PILLAR_CHUNKS: i32 = 3;
const HIDDEN: [&str; 8] = [
    "ancient_city",
    "buried_treasure",
    "mineshaft",
    "nether_fossil",
    "ocean_ruin",
    "stronghold",
    "trail_ruins",
    "trial_chambers",
];

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Brick {
    pub block: BlockState,
    pub low: [i32; 3],
    pub high: [i32; 3],
    pub faces: u8,
}

impl Brick {
    pub fn cut(&self, [x0, z0, x1, z1]: [i32; 4]) -> Option<Self> {
        let mut cut = *self;
        for (axis, low, high) in [(0, x0, x1), (2, z0, z1)] {
            let sides = [2 * axis, 2 * axis + 1];
            if self.high[axis] > high {
                cut.high[axis] = high;
                cut.faces &= !(1 << sides[0]);
            }
            if self.low[axis] < low {
                cut.low[axis] = low;
                cut.faces &= !(1 << sides[1]);
            }
        }
        (cut.low[0] < cut.high[0] && cut.low[2] < cut.high[2] && cut.faces != 0).then_some(cut)
    }

    pub fn solid(&self, block: VoxelBlock, origin: [i32; 2]) -> LodBox {
        let corner = |[x, y, z]: [i32; 3]| [x - origin[0], y, z - origin[1]].map(|at| at as f32);
        LodBox {
            block,
            low: corner(self.low),
            high: corner(self.high),
            faces: self.faces,
        }
    }
}

#[derive(Debug, Default)]
pub(crate) struct Building {
    scales: [Vec<Brick>; SCALES],
}

impl Building {
    pub fn of(found: &[([i32; 3], BlockState)]) -> Self {
        let Some(mut voxels) = Voxels::holding(found) else {
            return Self::default();
        };
        voxels.close();
        let mut scales = [const { Vec::new() }; SCALES];
        for bricks in &mut scales {
            *bricks = voxels.bricks();
            voxels = voxels.halved(LEAST);
        }
        Self { scales }
    }

    pub fn bricks(&self, step: i32) -> &[Brick] {
        let scale = (step / LAND_STEP).max(1).ilog2() as usize;
        self.scales.get(scale).map_or(&[], Vec::as_slice)
    }
}

pub(crate) type Buildings = Mutex<HashMap<[i32; 3], Arc<OnceLock<Arc<Building>>>>>;

struct Voxels {
    low: [i32; 3],
    size: [i32; 3],
    grain: i32,
    cells: Vec<u16>,
}

impl Voxels {
    fn new(low: [i32; 3], size: [i32; 3], grain: i32) -> Self {
        Self {
            low,
            size,
            grain,
            cells: vec![OPEN; size.iter().product::<i32>() as usize],
        }
    }

    fn holding(found: &[([i32; 3], BlockState)]) -> Option<Self> {
        let mut low = found.first()?.0;
        let mut high = low;
        for (at, _) in found {
            low = std::array::from_fn(|i| low[i].min(at[i]));
            high = std::array::from_fn(|i| high[i].max(at[i]));
        }
        let low = low.map(|at| at.div_euclid(GRAIN) * GRAIN);
        let size = std::array::from_fn(|i| (high[i] - low[i]) / GRAIN * GRAIN + GRAIN);
        let mut voxels = Self::new(low, size, 1);
        for (at, state) in found {
            if let Some(index) = voxels.index(std::array::from_fn(|i| at[i] - low[i])) {
                voxels.cells[index] = state.0;
            }
        }
        Some(voxels)
    }

    fn index(&self, at: [i32; 3]) -> Option<usize> {
        let inside = (0..3).all(|axis| (0..self.size[axis]).contains(&at[axis]));
        inside.then(|| ((at[1] * self.size[2] + at[2]) * self.size[0] + at[0]) as usize)
    }

    fn place(&self, index: usize) -> [i32; 3] {
        let (index, [x, _, z]) = (index as i32, self.size);
        [index % x, index / (x * z), index / x % z]
    }

    fn around(&self, index: usize) -> [Option<usize>; 6] {
        let at = self.place(index);
        SIDES.map(|side| self.index(std::array::from_fn(|i| at[i] + side[i])))
    }

    fn close(&mut self) {
        let layer = (self.size[0] * self.size[2]) as usize;
        let mut outside = vec![false; self.cells.len()];
        for index in (0..self.cells.len()).rev() {
            let sky = outside.get(index + layer).is_none_or(|above| *above);
            outside[index] = sky && self.cells[index] == OPEN;
        }
        let mut reached: Vec<usize> = (0..self.cells.len())
            .filter(|index| self.cells[*index] == OPEN && !outside[*index])
            .filter(|index| {
                let mut around = self.around(*index).into_iter();
                around.any(|next| next.is_none_or(|next| outside[next]))
            })
            .collect();
        while let Some(index) = reached.pop() {
            if !std::mem::replace(&mut outside[index], true) {
                let around = self.around(index).into_iter().flatten();
                reached.extend(around.filter(|next| self.cells[*next] == OPEN && !outside[*next]));
            }
        }
        for (cell, outside) in self.cells.iter_mut().zip(outside) {
            if *cell == OPEN && !outside {
                *cell = FILLED;
            }
        }
    }

    fn open_sides(&self, index: usize) -> usize {
        let around = self.around(index).into_iter();
        around
            .filter(|next| next.is_none_or(|next| self.cells[next] == OPEN))
            .count()
    }

    fn halved(&self, least: usize) -> Self {
        let mut half = Self::new(self.low, self.size.map(|size| size / 2), self.grain * 2);
        for index in 0..half.cells.len() {
            let corner = half.place(index).map(|at| at * 2);
            let parts: [Option<usize>; 8] = std::array::from_fn(|i| {
                let rise = [i % 2, i / 4, i / 2 % 2].map(|rise| rise as i32);
                self.index(std::array::from_fn(|axis| corner[axis] + rise[axis]))
            });
            let parts = parts.into_iter().flatten();
            let taken = parts.filter(|part| self.cells[*part] != OPEN);
            let taken: Vec<usize> = taken.collect();
            if taken.len() < least {
                continue;
            }
            let shown = taken.iter().filter(|part| self.cells[**part] < FILLED);
            let shown: Vec<(u16, usize)> = shown
                .map(|part| (self.cells[*part], self.open_sides(*part)))
                .collect();
            let weight = |cell: u16| {
                let same = shown.iter().filter(|(other, _)| *other == cell);
                same.fold((0, 0), |(open, count), (_, sides)| {
                    (open + sides, count + 1)
                })
            };
            let most = shown.iter().max_by_key(|(cell, _)| weight(*cell));
            half.cells[index] = most.map_or(FILLED, |(cell, _)| *cell);
        }
        half
    }

    fn bricks(&self) -> Vec<Brick> {
        let mut faces: Vec<u8> = (0..self.cells.len())
            .map(|index| {
                if self.cells[index] >= FILLED {
                    return 0;
                }
                let open = |next: &Option<usize>| next.is_none_or(|next| self.cells[next] == OPEN);
                let around = self.around(index).into_iter().enumerate();
                let seen = around.filter(|(_, next)| open(next));
                seen.map(|(face, _)| 1 << face).sum()
            })
            .collect();
        let mut bricks = Vec::new();
        for index in 0..self.cells.len() {
            let (block, seen) = (self.cells[index], faces[index]);
            if seen == 0 {
                continue;
            }
            let low = self.place(index);
            let mut high = low.map(|at| at + 1);
            let cells = |low: [i32; 3], high: [i32; 3]| {
                (low[1]..high[1])
                    .flat_map(move |y| (low[2]..high[2]).map(move |z| (y, z)))
                    .flat_map(move |(y, z)| (low[0]..high[0]).map(move |x| [x, y, z]))
            };
            for axis in [0, 2, 1] {
                loop {
                    let (mut from, mut to) = (low, high);
                    (from[axis], to[axis]) = (high[axis], high[axis] + 1);
                    let same = cells(from, to).all(|at| {
                        self.index(at)
                            .is_some_and(|next| self.cells[next] == block && faces[next] == seen)
                    });
                    if !same {
                        break;
                    }
                    high = to;
                }
            }
            for at in cells(low, high) {
                if let Some(index) = self.index(at) {
                    faces[index] = 0;
                }
            }
            let spot = |at: [i32; 3]| std::array::from_fn(|i| self.low[i] + at[i] * self.grain);
            bricks.push(Brick {
                block: BlockState(block),
                low: spot(low),
                high: spot(high),
                faces: seen,
            });
        }
        bricks
    }
}

pub(crate) fn whole(registry: &BlockRegistry, state: BlockState) -> bool {
    let flags = registry.flags(state);
    let name = registry.name_of(state).path();
    let panel = ["_pane", "_door", "iron_bars"];
    flags.is_full_collision()
        || flags.is_sturdy_up()
        || flags.is_sturdy_down()
        || panel.iter().any(|end| name.ends_with(end))
}

pub(crate) fn plants(found: &[([i32; 3], BlockState)], step: i32) -> Vec<Brick> {
    let Some(mut voxels) = Voxels::holding(found) else {
        return Vec::new();
    };
    while voxels.grain < step {
        voxels = voxels.halved(2);
    }
    voxels.bricks()
}

fn hidden(id: &str) -> bool {
    HIDDEN.iter().any(|hidden| id.contains(hidden))
}

pub(crate) fn hidden_sets(registry: &StructureRegistry) -> Vec<usize> {
    let hides = |set: &usize| {
        let mut list = registry.sets[*set].structures.iter();
        list.all(|(structure, _)| hidden(registry.structures[*structure].id.as_str()))
    };
    (0..registry.sets.len()).filter(hides).collect()
}

impl Java263Generator {
    pub(crate) fn sites(&self, low: [i32; 2], high: [i32; 2]) -> Vec<Reference> {
        let Some(structures) = &self.structures else {
            return Vec::new();
        };
        let ids = &structures.registry.structures;
        let [x0, z0] = low.map(|at| (at >> 4) - 8);
        let [x1, z1] = high.map(|at| (at >> 4) + 8);
        let mut sites = Vec::new();
        for (chunk_x, chunk_z) in (x0..=x1).flat_map(|x| (z0..=z1).map(move |z| (x, z))) {
            let starts = self
                .sights
                .starts(structures, &self.generator, chunk_x, chunk_z);
            for (index, start) in starts.iter().enumerate() {
                let id = ids[start.structure].id.as_str();
                let near = start.bbox.intersects_xz(low[0], low[1], high[0], high[1]);
                if near && !hidden(id) {
                    sites.push(Reference {
                        structure: start.structure,
                        chunk_x,
                        chunk_z,
                        starts: starts.clone(),
                        index,
                    });
                }
            }
        }
        sites.sort_by(|a, b| {
            let [one, other] = [a, b].map(|site| ids[site.structure].id.as_str());
            one.cmp(other)
        });
        sites
    }

    pub(crate) fn building(&self, site: &Reference) -> Arc<Building> {
        let key = [site.structure as i32, site.chunk_x, site.chunk_z];
        let slot = {
            let mut known = self
                .buildings
                .lock()
                .unwrap_or_else(PoisonError::into_inner);
            if known.len() >= MOST_BUILDINGS {
                known.clear();
            }
            known.entry(key).or_default().clone()
        };
        slot.get_or_init(|| Arc::new(self.build(site))).clone()
    }

    fn build(&self, site: &Reference) -> Building {
        let mut pieces = site.start().pieces.iter().map(|piece| *piece.bbox());
        let Some(first) = pieces.next() else {
            return Building::default();
        };
        let bounds = pieces.fold(first, |mut all: BoundingBox, piece| {
            all.encapsulate(&piece);
            all
        });
        let chunk = [bounds.min_x >> 4, bounds.min_z >> 4];
        let span = [
            (bounds.max_x >> 4) - chunk[0],
            (bounds.max_z >> 4) - chunk[1],
        ];
        let size = span[0].max(span[1]) + 1;
        let sites = [site.clone()];
        let field = self.field(
            chunk.map(|at| at * 16 - LAND_STEP),
            size * 16 / LAND_STEP + 2,
            LAND_STEP,
            &sites,
        );
        let ground = self.bare_chunks(&field, chunk, size);
        let growth = self.grow(ground, chunk, size, &sites, &HashSet::new());
        self.scan(&field, growth, chunk, size)
    }

    pub(crate) fn pillars(&self) -> Arc<Building> {
        let build = || {
            let (chunk, size) = ([-PILLAR_CHUNKS; 2], 2 * PILLAR_CHUNKS);
            let field = self.field(
                chunk.map(|at| at * 16 - LAND_STEP),
                size * 16 / LAND_STEP + 2,
                LAND_STEP,
                &[],
            );
            let spike = |feature: &Feature| matches!(feature, Feature::EndSpike(_));
            let spikes = self.named(|placed| any_feature(placed, &spike));
            let ground = self.bare_chunks(&field, chunk, size);
            let growth = self.grow(ground, chunk, size, &[], &spikes);
            Arc::new(self.scan(&field, growth, chunk, size))
        };
        self.pillars.get_or_init(build).clone()
    }

    pub(crate) fn scan(
        &self,
        field: &Field,
        mut growth: Growth,
        chunk: [i32; 2],
        size: i32,
    ) -> Building {
        let registry = &self.data.registries.blocks;
        let path = registry.block_of(registry.vanilla_default("dirt_path"));
        let mut known = HashMap::new();
        let mut whole = |state: BlockState| {
            let known = known.entry(state);
            *known.or_insert_with(|| whole(registry, state))
        };
        let nether = self.dimension == Dimension::Nether;
        let mut found: Vec<([i32; 3], BlockState)> = Vec::new();
        let corner = chunk.map(|at| at * 16);
        for index in 0..size * size * 256 {
            let [x, z] = [
                corner[0] + index % (size * 16),
                corner[1] + index / (size * 16),
            ];
            let ground = field.top(x, z).filter(|_| !nether);
            let from = ground.map_or(self.min_y, |top| top - FOOTING);
            let start = found.len();
            for y in from..=growth.height(HeightmapKind::WorldSurface, x, z) {
                let state = growth.block(x, y, z);
                if whole(state) && field.bare(x, y, z) != Some(state) {
                    found.push(([x, y, z], state));
                }
            }
            let built = found[start..].last().is_some_and(|([_, y, _], state)| {
                ground.is_none_or(|top| *y >= top)
                    && !self.features.t.dirt.contains(*state)
                    && registry.block_of(*state) != path
            });
            if !built {
                found.truncate(start);
            }
        }
        Building::of(&found)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const WALL: u16 = 5;

    fn house(open_roof: bool) -> Voxels {
        let mut voxels = Voxels::new([-8, 64, 16], [8; 3], 1);
        for index in 0..voxels.cells.len() {
            let [x, y, z] = voxels.place(index);
            let room = [x, z].iter().all(|at| (1..7).contains(at)) && y < 5;
            let chimney = open_roof && [x, z] == [3, 3];
            if y < 6 && !room && !chimney {
                voxels.cells[index] = WALL;
            }
        }
        voxels
    }

    fn area(bricks: &[Brick]) -> i32 {
        let size = |brick: &Brick, face: usize| -> i32 {
            let sides = (0..3).filter(|axis| *axis != face / 2);
            sides
                .map(|axis| brick.high[axis] - brick.low[axis])
                .product()
        };
        let faces = |brick: &Brick| -> i32 {
            let seen = (0..6).filter(|face| brick.faces >> face & 1 != 0);
            seen.map(|face| size(brick, face)).sum()
        };
        bricks.iter().map(faces).sum()
    }

    #[test]
    fn buildings_only_keep_the_faces_that_are_seen_from_outside() {
        let outside = 2 * 8 * 8 + 4 * 8 * 6;
        let floor = 6 * 6;
        let mut closed = house(false);
        for index in 0..closed.cells.len() {
            if closed.place(index)[1] == 0 {
                closed.cells[index] = WALL;
            }
        }
        closed.close();
        let bricks = closed.bricks();
        assert_eq!(area(&bricks), outside);
        assert!(bricks.len() <= 26, "{}", bricks.len());
        assert!(
            bricks
                .iter()
                .all(|brick| brick.low[1] >= 64 && brick.high[1] <= 70)
        );
        let mut hollow = house(true);
        hollow.close();
        let inside = 4 * 6 * 5 + (floor - 1) + 4;
        assert_eq!(area(&hollow.bricks()), outside - floor - 1 + inside);
    }

    #[test]
    fn coarser_buildings_keep_walls_and_lose_poles() {
        let mut voxels = house(false);
        voxels.close();
        for y in 0..8 {
            let pole = voxels.index([7, y, 7]).unwrap();
            voxels.cells[pole] = WALL;
        }
        let half = voxels.halved(LEAST);
        assert_eq!((half.size, half.grain), ([4; 3], 2));
        let solid = |at: [i32; 3]| half.cells[half.index(at).unwrap()] != OPEN;
        assert!((0..4).all(|x| (0..3).all(|y| solid([x, y, 0]))));
        assert!(!solid([3, 3, 3]));
        let tops = half.bricks().into_iter().map(|brick| brick.high[1]);
        assert_eq!(tops.max(), Some(70));
    }

    #[test]
    fn coarser_buildings_show_the_block_that_faces_the_open() {
        const SKIN: u16 = 7;
        let mut voxels = Voxels::new([0; 3], [4; 3], 1);
        for index in 0..voxels.cells.len() {
            let [_, y, _] = voxels.place(index);
            voxels.cells[index] = if y == 0 { SKIN } else { WALL };
        }
        let half = voxels.halved(LEAST);
        let block = |y| half.cells[half.index([0, y, 0]).unwrap()];
        assert_eq!([block(0), block(1)], [SKIN, WALL]);
    }

    #[test]
    fn parts_of_a_brick_have_the_faces_of_the_whole() {
        let brick = Brick {
            block: BlockState(WALL),
            low: [-4, 60, 3],
            high: [20, 64, 9],
            faces: 0b11_1111,
        };
        let chunks = [-16, 0, 16].map(|x| [x, 0, x + 16, 16]);
        let parts: Vec<Brick> = chunks.iter().filter_map(|area| brick.cut(*area)).collect();
        assert_eq!(parts.len(), 3);
        assert_eq!(area(&parts), area(&[brick]));
        assert_eq!(brick.cut([32, 0, 48, 16]), None);
    }
}
