use crate::Java263Generator;
use crate::building::whole;
use chunker_data::blocks::{BlockId, BlockRegistry, BlockState};
use chunker_worldgen::biome::{BiomeId, BiomeResolver, ChunkBiomes};
use chunker_worldgen::chunk::{ChunkStatus, HeightmapKind, ProtoChunk};
use chunker_worldgen::feature::kinds::Feature;
use chunker_worldgen::feature::placement::Placement;
use chunker_worldgen::feature::{PlacedFeature, Region, decorate};
use chunker_worldgen::structure::build::{PieceStates, decorate_step, writable_area};
use chunker_worldgen::structure::cache::Reference;
use mcseedr_core::Dimension;
use std::collections::HashSet;
use std::sync::Arc;

const SHELL: i32 = 6;
const PIT: i32 = 8;
const CORE: [f32; 2] = [0.25, 0.75];
const BUD: [f32; 2] = [0.0625, 0.9375];
pub(crate) const ALL_FACES: u8 = 0b11_1111;
const LIMBS: [(&str, [[f32; 2]; 2], u8); 4] = [
    ("east", [[0.75, 1.0], CORE], 0b11_1100),
    ("west", [[0.0, 0.25], CORE], 0b11_1100),
    ("south", [CORE, [0.75, 1.0]], 0b00_1111),
    ("north", [CORE, [0.0, 0.25]], 0b00_1111),
];

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Crown {
    pub block: BlockState,
    pub bottom: i32,
    pub top: i32,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Stalk {
    pub block: BlockState,
    pub low: [f32; 3],
    pub high: [f32; 3],
    pub faces: u8,
}

pub(crate) fn blend(crowns: &[Crown], columns: i32) -> Option<(BlockState, [f32; 2])> {
    let count = crowns.len() as i32;
    if count == 0 || count * 2 < columns {
        return None;
    }
    let mean = |side: fn(&Crown) -> i32| (crowns.iter().map(side).sum::<i32>() / count) as f32;
    Some((
        crowns[0].block,
        [mean(|crown| crown.bottom), mean(|crown| crown.top)],
    ))
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Slab {
    pub bottom: i32,
    pub top: i32,
    pub blocks: [BlockState; 3],
}

impl Slab {
    pub fn at(&self, y: i32) -> Option<BlockState> {
        let part = match y {
            _ if y == self.top - 1 => 0,
            _ if y == self.bottom => 2,
            _ => 1,
        };
        (self.bottom..self.top)
            .contains(&y)
            .then_some(self.blocks[part])
    }

    pub fn without(&self, gone: impl Fn(i32) -> bool) -> Vec<Self> {
        let part = |bottom: i32, top: i32| Self {
            bottom,
            top,
            blocks: [
                self.at(top - 1).unwrap_or_default(),
                self.blocks[1],
                self.at(bottom).unwrap_or_default(),
            ],
        };
        let mut parts = Vec::new();
        let mut end = None;
        for y in (self.bottom..self.top).rev() {
            match (gone(y), end) {
                (false, None) => end = Some(y + 1),
                (true, Some(top)) => {
                    parts.push(part(y + 1, top));
                    end = None;
                }
                _ => {}
            }
        }
        parts.extend(end.map(|top| part(self.bottom, top)));
        parts
    }
}

pub(crate) struct Field {
    pub corner: [i32; 2],
    pub step: i32,
    pub side: i32,
    pub sea: i32,
    pub slabs: Vec<Vec<Slab>>,
    pub floods: Vec<i32>,
    pub biomes: Vec<BiomeId>,
}

impl Field {
    pub fn cell(&self, x: i32, z: i32) -> usize {
        let [u, v] = [x - self.corner[0], z - self.corner[1]]
            .map(|at| at.div_euclid(self.step).clamp(0, self.side - 1));
        (v * self.side + u) as usize
    }

    pub fn top(&self, x: i32, z: i32) -> Option<i32> {
        self.slabs[self.cell(x, z)].first().map(|slab| slab.top)
    }

    pub fn bare(&self, x: i32, y: i32, z: i32) -> Option<BlockState> {
        let slabs = &self.slabs[self.cell(x, z)];
        slabs.iter().find_map(|slab| slab.at(y))
    }
}

pub(crate) struct Growth {
    first: [i32; 2],
    side: i32,
    chunks: Vec<ProtoChunk>,
    before: Vec<ProtoChunk>,
    tops: Vec<i32>,
    floors: Vec<i32>,
    built: HashSet<[i32; 2]>,
}

fn heights(chunks: &mut [ProtoChunk], kind: HeightmapKind) -> Vec<i32> {
    let mut heights = Vec::with_capacity(chunks.len() * 256);
    for chunk in chunks {
        let [x, z] = [chunk.x * 16, chunk.z * 16];
        heights.extend((0..256).map(|i| chunk.height_at(kind, x + i % 16, z + i / 16) + 1));
    }
    heights
}

pub(crate) fn any_feature(placed: &PlacedFeature, wanted: &impl Fn(&Feature) -> bool) -> bool {
    let any = |placed: &Arc<PlacedFeature>| any_feature(placed, wanted);
    match &*placed.feature {
        feature if wanted(feature) => true,
        Feature::RandomSelector(pick) => {
            any(&pick.default) || pick.features.iter().any(|(placed, _)| any(placed))
        }
        Feature::SimpleRandomSelector(list) | Feature::Sequence(list) | Feature::Overlay(list) => {
            list.iter().any(any)
        }
        Feature::RandomBooleanSelector(one, other) => any(one) || any(other),
        Feature::WeightedRandomSelector(list) => list.entries.iter().any(|(placed, _)| any(placed)),
        _ => false,
    }
}

pub(crate) fn grows_trees(feature: &Feature) -> bool {
    matches!(feature, Feature::Tree(_) | Feature::HugeMushroom(_))
}

fn stands_out(feature: &Feature) -> bool {
    grows_trees(feature)
        || matches!(
            feature,
            Feature::Bamboo(_)
                | Feature::BasaltColumns(_)
                | Feature::BasaltPillar
                | Feature::ChorusPlant
                | Feature::Delta(_)
                | Feature::EndIsland
                | Feature::GlowstoneBlob
                | Feature::HugeFungus(_)
                | Feature::Iceberg(_)
                | Feature::RandomNeighborSpread(_)
                | Feature::SingleBlockPillar(_)
                | Feature::Spike(_)
                | Feature::SteppedColumnCluster(_)
                | Feature::WeepingVines
        )
}

pub(crate) fn sites_near(sites: &[Reference], cx: i32, cz: i32) -> Vec<Reference> {
    let [x, z] = [cx * 16, cz * 16];
    let near = |site: &&Reference| site.start().bbox.intersects_xz(x, z, x + 15, z + 15);
    sites.iter().filter(near).cloned().collect()
}

impl Growth {
    fn chunk(&mut self, x: i32, z: i32) -> &mut ProtoChunk {
        let [u, v] = [(x >> 4) - self.first[0], (z >> 4) - self.first[1]];
        &mut self.chunks[(v * self.side + u) as usize]
    }

    fn column(&self, x: i32, z: i32) -> usize {
        let [u, v] = [(x >> 4) - self.first[0], (z >> 4) - self.first[1]];
        ((v * self.side + u) * 256 + (z & 15) * 16 + (x & 15)) as usize
    }

    pub fn dug(&self, slab: Slab, [x, z]: [i32; 2]) -> Slab {
        let top = self.tops[self.column(x, z)];
        Slab { top, ..slab }
    }

    pub fn height(&mut self, kind: HeightmapKind, x: i32, z: i32) -> i32 {
        self.chunk(x, z).height_at(kind, x, z)
    }

    pub fn block(&mut self, x: i32, y: i32, z: i32) -> BlockState {
        self.chunk(x, z).get_block(x, y, z)
    }

    fn crown(
        &mut self,
        registry: &BlockRegistry,
        wood: &impl Fn(BlockState) -> bool,
        [x, z]: [i32; 2],
    ) -> Option<Crown> {
        let built = self.built.contains(&[x, z]);
        let floor = self.floors[self.column(x, z)];
        let chunk = self.chunk(x, z);
        let highest = chunk.height_at(HeightmapKind::MotionBlocking, x, z);
        if highest < floor || built {
            return None;
        }
        let mut bottom = highest;
        for y in (floor..highest).rev() {
            let state = chunk.get_block(x, y, z);
            if registry.flags(state).is_air() {
                break;
            }
            if !wood(state) {
                bottom = y;
            }
        }
        Some(Crown {
            block: chunk.get_block(x, highest, z),
            bottom,
            top: highest + 1,
        })
    }

    pub fn over(
        &mut self,
        registry: &BlockRegistry,
        wood: &impl Fn(BlockState) -> bool,
        [x, z, step]: [i32; 3],
    ) -> Option<(BlockState, [f32; 2])> {
        let crowns: Vec<Crown> = (0..step * step)
            .filter_map(|i| self.crown(registry, wood, [x + i % step, z + i / step]))
            .collect();
        blend(&crowns, step * step)
    }

    pub fn skin(
        &mut self,
        registry: &BlockRegistry,
        [x, z, step]: [i32; 3],
        y: Option<i32>,
    ) -> Option<BlockState> {
        let mut counts: Vec<(BlockState, i32)> = Vec::new();
        for i in 0..step * step {
            let [x, z] = [x + i % step, z + i / step];
            let y = y.unwrap_or(self.tops[self.column(x, z)] - 1);
            let state = self.block(x, y, z);
            match counts.iter_mut().find(|(known, _)| *known == state) {
                Some((_, count)) => *count += 1,
                None => counts.push((state, 1)),
            }
        }
        let (state, _) = counts.into_iter().max_by_key(|(_, count)| *count)?;
        (!registry.flags(state).is_air()).then_some(state)
    }

    pub fn risen(
        &self,
        registry: &BlockRegistry,
        origin: [i32; 2],
        span: i32,
    ) -> Vec<([i32; 3], BlockState)> {
        let inside = |chunk: &ProtoChunk| {
            let corner = [chunk.x * 16, chunk.z * 16];
            (0..2).all(|i| (origin[i] - 15..origin[i] + span).contains(&corner[i]))
        };
        let pairs = self.before.iter().zip(&self.chunks);
        let mut found = Vec::new();
        for (old, new) in pairs.filter(|(_, new)| inside(new)) {
            let layers = new.sections.iter().enumerate();
            let layers = layers.filter(|(_, section)| !section.has_only_air());
            let levels = layers.flat_map(|(layer, _)| (0..16).map(move |y| layer as i32 * 16 + y));
            for (y, i) in levels.flat_map(|y| (0..256).map(move |i| (new.min_y + y, i))) {
                let [x, z] = [new.x * 16 + i % 16, new.z * 16 + i / 16];
                let [was, state] = [old, new].map(|chunk| chunk.get_block(x, y, z));
                if state != was {
                    let gone = registry.flags(was);
                    if (gone.is_air() || gone.has_fluid()) && whole(registry, state) {
                        found.push(([x, y, z], state));
                    }
                }
            }
        }
        found
    }

    pub fn trunks(
        &mut self,
        [wood, leaves]: [&dyn Fn(BlockState) -> bool; 2],
        [x, z]: [i32; 2],
        roof: i32,
    ) -> Vec<Crown> {
        let mut trunks: Vec<Crown> = Vec::new();
        if self.built.contains(&[x, z]) {
            return trunks;
        }
        let floor = self.floors[self.column(x, z)];
        let chunk = self.chunk(x, z);
        let end = chunk.height_at(HeightmapKind::MotionBlocking, x, z) + 1;
        for y in floor..roof.min(end) {
            let block = chunk.get_block(x, y, z);
            match trunks.last_mut() {
                Some(trunk) if trunk.top == y && trunk.block == block => trunk.top += 1,
                _ if wood(block) => trunks.push(Crown {
                    block,
                    bottom: y,
                    top: y + 1,
                }),
                _ => {}
            }
        }
        trunks.retain(|trunk| {
            let sides = [[x - 1, z], [x + 1, z], [x, z - 1], [x, z + 1]];
            trunk.bottom == floor
                || trunk.top > trunk.bottom + 1
                || !sides
                    .iter()
                    .any(|&[x, z]| leaves(self.block(x, trunk.bottom, z)))
        });
        trunks
    }

    pub fn stalks(
        &mut self,
        registry: &BlockRegistry,
        [plant, flower]: [BlockId; 2],
        [x, z]: [i32; 2],
        floor: i32,
    ) -> [Vec<Stalk>; 2] {
        let (mut stems, mut limbs) = (Vec::<Stalk>::new(), Vec::new());
        for y in floor..=self.height(HeightmapKind::WorldSurface, x, z) {
            let block = self.block(x, y, z);
            let kind = registry.block_of(block);
            let part = |[x, z]: [[f32; 2]; 2], rise: [f32; 2], faces| Stalk {
                block,
                low: [x[0], y as f32 + rise[0], z[0]],
                high: [x[1], y as f32 + rise[1], z[1]],
                faces,
            };
            if kind == flower {
                limbs.push(part([BUD; 2], BUD, ALL_FACES));
            }
            if kind != plant {
                continue;
            }
            let joins = |side: &str| registry.get_property(block, side) == Some("true");
            let rise = [
                if joins("down") { 0.0 } else { CORE[0] },
                if joins("up") { 1.0 } else { CORE[1] },
            ];
            let stem = part([CORE; 2], rise, ALL_FACES);
            match stems.last_mut() {
                Some(below) if below.high[1] == stem.low[1] => below.high[1] = stem.high[1],
                _ => stems.push(stem),
            }
            let joined = LIMBS.iter().filter(|(side, ..)| joins(side));
            limbs.extend(joined.map(|(_, area, faces)| part(*area, CORE, *faces)));
        }
        [stems, limbs]
    }
}

impl Java263Generator {
    pub(crate) fn named(&self, wanted: impl Fn(&PlacedFeature) -> bool) -> HashSet<String> {
        let steps = self.features.features.steps.iter();
        steps
            .flat_map(|step| &step.features)
            .filter(|placed| wanted(placed))
            .filter_map(|placed| placed.id.clone())
            .collect()
    }

    pub(crate) fn landmarks(&self) -> &HashSet<String> {
        let open = self.dimension == Dimension::Overworld;
        let deep = |rule: &Placement| matches!(rule, Placement::HeightRange(_));
        self.landmarks.get_or_init(|| {
            self.named(|placed| {
                any_feature(placed, &stands_out) || (open && !placed.placement.iter().any(deep))
            })
        })
    }

    pub(crate) fn veins(&self) -> &HashSet<String> {
        self.veins.get_or_init(|| {
            let vein = |feature: &Feature| matches!(feature, Feature::Ore(_));
            let veins = self.named(|placed| any_feature(placed, &vein));
            self.landmarks().iter().cloned().chain(veins).collect()
        })
    }

    pub(crate) fn bare_chunks(
        &self,
        field: &Field,
        [cx, cz]: [i32; 2],
        size: i32,
    ) -> Vec<ProtoChunk> {
        let side = size + 4;
        (0..side * side)
            .map(|i| self.bare_chunk(field, [cx - 2 + i % side, cz - 2 + i / side]))
            .collect()
    }

    fn bare_chunk(&self, field: &Field, [cx, cz]: [i32; 2]) -> ProtoChunk {
        let layers = self.height / 4;
        let mut chunk = ProtoChunk::new(self.data.env.clone(), cx, cz, self.min_y, self.height);
        chunk.status = ChunkStatus::Terrain;
        let layer = (0..16).map(|i| {
            let [x, z] = [cx * 16 + i % 4 * 4, cz * 16 + i / 4 * 4];
            field.biomes[field.cell(x, z)]
        });
        chunk.biomes = ChunkBiomes::Quarts(BiomeResolver {
            min_qx: cx * 4,
            min_qy: self.min_y >> 2,
            min_qz: cz * 4,
            size_y: layers,
            biomes: layer.collect::<Vec<_>>().repeat(layers as usize),
        });
        let fluid = self.generator.settings.default_fluid;
        let nether = self.dimension == Dimension::Nether;
        let deep = if nether { self.height } else { SHELL };
        for (x, z) in (0..256).map(|i| (cx * 16 + i % 16, cz * 16 + i / 16)) {
            let slabs = &field.slabs[field.cell(x, z)];
            let Some(top) = slabs.first().map(|slab| slab.top) else {
                continue;
            };
            if nether {
                for y in self.min_y..field.sea {
                    chunk.set_block_raw(x, y, z, fluid);
                }
            }
            for slab in slabs {
                for y in slab.bottom.max(slab.top - deep)..slab.top {
                    chunk.set_block_raw(x, y, z, slab.at(y).unwrap_or_default());
                }
            }
            for y in (top..field.sea).filter(|y| *y < top + SHELL || *y >= field.sea - 2) {
                chunk.set_block_raw(x, y, z, fluid);
            }
        }
        chunk.prime_heightmaps(&HeightmapKind::WORLDGEN);
        chunk.prime_heightmaps(&HeightmapKind::FINAL);
        chunk
    }

    pub(crate) fn plant(
        &self,
        chunks: &mut [ProtoChunk],
        [cx, cz, size]: [i32; 3],
        sites: &[Reference],
        features: &HashSet<String>,
    ) {
        let pieces = PieceStates::default();
        self.each_region(chunks, [cx, cz, size, 1], |region| {
            let near = sites_near(sites, region.center_x, region.center_z);
            if near.is_empty() && features.is_empty() {
                return;
            }
            region.piece_states = pieces.clone();
            let area = writable_area(region);
            let place = |region: &mut Region, step, random: &mut _, seed| {
                if let Some(structures) = &self.structures {
                    decorate_step(region, structures, &near, step, random, seed, area, None);
                }
            };
            decorate(region, place, Some(&|name| features.contains(name)));
        });
    }

    pub(crate) fn grow(
        &self,
        mut chunks: Vec<ProtoChunk>,
        [cx, cz]: [i32; 2],
        size: i32,
        sites: &[Reference],
        features: &HashSet<String>,
    ) -> Growth {
        let mut tops = heights(&mut chunks, HeightmapKind::OceanFloor);
        let floors = heights(&mut chunks, HeightmapKind::MotionBlocking);
        let mut built = HashSet::new();
        if !sites.is_empty() {
            self.plant(&mut chunks, [cx, cz, size], sites, &HashSet::new());
            let raised = heights(&mut chunks, HeightmapKind::MotionBlocking);
            for (index, _) in (raised.iter().zip(&floors).enumerate()).filter(|(_, (a, b))| a > b) {
                let chunk = &chunks[index / 256];
                let [x, z] = [index % 16, index / 16 % 16].map(|at| at as i32);
                built.insert([chunk.x * 16 + x, chunk.z * 16 + z]);
            }
        }
        let mut before = Vec::new();
        if !features.is_empty() {
            if self.dimension == Dimension::Nether {
                before.clone_from(&chunks);
            }
            self.plant(&mut chunks, [cx, cz, size], &[], features);
        }
        if self.dimension == Dimension::Overworld {
            let registry = &self.data.registries.blocks;
            for (index, top) in tops.iter_mut().enumerate() {
                let chunk = &chunks[index / 256];
                let [x, z] = [index % 16, index / 16 % 16].map(|at| at as i32);
                let [x, z] = [chunk.x * 16 + x, chunk.z * 16 + z];
                let open = |y: i32| registry.flags(chunk.get_block(x, y, z)).is_air();
                let end = (*top - PIT).max(self.min_y);
                while *top > end && open(*top - 1) && !built.contains(&[x, z]) {
                    *top -= 1;
                }
            }
        }
        Growth {
            first: [cx - 2, cz - 2],
            side: size + 4,
            chunks,
            before,
            tops,
            floors,
            built,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn caves_cut_a_slab_into_parts() {
        let [skin, core, under] = [1, 2, 3].map(BlockState);
        let slab = |bottom, top, blocks| Slab {
            bottom,
            top,
            blocks,
        };
        let whole = slab(10, 30, [skin, core, under]);
        assert_eq!(whole.without(|_| false), [whole]);
        assert!(whole.without(|_| true).is_empty());
        let parts = whole.without(|y| (15..20).contains(&y) || y == 29);
        let upper = slab(20, 29, [core; 3]);
        assert_eq!(parts, [upper, slab(10, 15, [core, core, under])]);
    }
}
