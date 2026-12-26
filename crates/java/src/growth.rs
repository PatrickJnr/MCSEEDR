use crate::Java263Generator;
use chunker_data::blocks::{BlockId, BlockRegistry, BlockState};
use chunker_worldgen::biome::{BiomeId, BiomeResolver, ChunkBiomes};
use chunker_worldgen::chunk::{ChunkStatus, HeightmapKind, ProtoChunk};
use chunker_worldgen::feature::kinds::Feature;
use chunker_worldgen::feature::{PlacedFeature, Region, decorate};
use chunker_worldgen::structure::build::{PieceStates, decorate_step, writable_area};
use chunker_worldgen::structure::cache::Reference;
use std::collections::HashSet;
use std::sync::Arc;

const SHELL: i32 = 6;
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

pub(crate) struct Field {
    pub corner: [i32; 2],
    pub step: i32,
    pub side: i32,
    pub sea: i32,
    pub ground: Vec<Option<[i32; 2]>>,
    pub skin: Vec<[BlockState; 2]>,
    pub biomes: Vec<BiomeId>,
}

impl Field {
    pub fn cell(&self, x: i32, z: i32) -> usize {
        let [u, v] = [x - self.corner[0], z - self.corner[1]]
            .map(|at| at.div_euclid(self.step).clamp(0, self.side - 1));
        (v * self.side + u) as usize
    }

    pub fn top(&self, x: i32, z: i32) -> Option<i32> {
        self.ground[self.cell(x, z)].map(|[_, top]| top)
    }

    pub fn bare(&self, x: i32, y: i32, z: i32) -> Option<BlockState> {
        let cell = self.cell(x, z);
        let [_, top] = self.ground[cell]?;
        let [skin, core] = self.skin[cell];
        match top - y {
            1 => Some(skin),
            2.. => Some(core),
            _ => None,
        }
    }
}

pub(crate) struct Growth {
    first: [i32; 2],
    side: i32,
    chunks: Vec<ProtoChunk>,
    built: HashSet<[i32; 2]>,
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
                | Feature::EndIsland
                | Feature::GlowstoneBlob
                | Feature::HugeFungus(_)
                | Feature::Iceberg(_)
                | Feature::SingleBlockPillar(_)
                | Feature::Spike(_)
                | Feature::SteppedColumnCluster(_)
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
        floor: i32,
    ) -> Option<Crown> {
        let built = self.built.contains(&[x, z]);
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
        floor: i32,
    ) -> Option<(BlockState, [f32; 2])> {
        let crowns: Vec<Crown> = (0..step * step)
            .filter_map(|i| self.crown(registry, wood, [x + i % step, z + i / step], floor))
            .collect();
        blend(&crowns, step * step)
    }

    pub fn skin(
        &mut self,
        registry: &BlockRegistry,
        [x, z, step]: [i32; 3],
        y: i32,
    ) -> Option<BlockState> {
        let mut counts: Vec<(BlockState, i32)> = Vec::new();
        for i in 0..step * step {
            let state = self.block(x + i % step, y, z + i / step);
            match counts.iter_mut().find(|(known, _)| *known == state) {
                Some((_, count)) => *count += 1,
                None => counts.push((state, 1)),
            }
        }
        let (state, _) = counts.into_iter().max_by_key(|(_, count)| *count)?;
        let flags = registry.flags(state);
        (!flags.is_air() && !flags.has_fluid()).then_some(state)
    }

    pub fn trunks(
        &mut self,
        wood: &impl Fn(BlockState) -> bool,
        [x, z]: [i32; 2],
        span: std::ops::Range<i32>,
    ) -> Vec<Crown> {
        let mut trunks: Vec<Crown> = Vec::new();
        if self.built.contains(&[x, z]) {
            return trunks;
        }
        let chunk = self.chunk(x, z);
        let end = chunk.height_at(HeightmapKind::MotionBlocking, x, z) + 1;
        for y in span.start..span.end.min(end) {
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
    pub(crate) fn named(&self, wanted: &impl Fn(&Feature) -> bool) -> HashSet<String> {
        let steps = self.features.features.steps.iter();
        steps
            .flat_map(|step| &step.features)
            .filter(|placed| any_feature(placed, wanted))
            .filter_map(|placed| placed.id.clone())
            .collect()
    }

    pub(crate) fn landmarks(&self) -> &HashSet<String> {
        self.landmarks.get_or_init(|| self.named(&stands_out))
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
        for (x, z) in (0..256).map(|i| (cx * 16 + i % 16, cz * 16 + i / 16)) {
            let cell = field.cell(x, z);
            let Some([bottom, top]) = field.ground[cell] else {
                continue;
            };
            let [skin, core] = field.skin[cell];
            for y in bottom.max(top - SHELL)..top - 1 {
                chunk.set_block_raw(x, y, z, core);
            }
            chunk.set_block_raw(x, top - 1, z, skin);
            for y in (top..field.sea).filter(|y| *y < top + SHELL || *y >= field.sea - 2) {
                chunk.set_block_raw(x, y, z, fluid);
            }
        }
        chunk.prime_heightmaps(&HeightmapKind::WORLDGEN);
        chunk.prime_heightmaps(&HeightmapKind::FINAL);
        chunk
    }

    pub(crate) fn grow(
        &self,
        field: &Field,
        [cx, cz]: [i32; 2],
        size: i32,
        sites: &[Reference],
        features: &HashSet<String>,
    ) -> Growth {
        let side = size + 4;
        let first = [cx - 2, cz - 2];
        let mut chunks: Vec<ProtoChunk> = (0..side * side)
            .map(|i| self.bare_chunk(field, [first[0] + i % side, first[1] + i / side]))
            .collect();
        let mut built = HashSet::new();
        if let Some(structures) = self.structures.as_ref().filter(|_| !sites.is_empty()) {
            let pieces = PieceStates::default();
            self.each_region(&mut chunks, [cx, cz, size, 1], |region| {
                let near = sites_near(sites, region.center_x, region.center_z);
                if near.is_empty() {
                    return;
                }
                region.piece_states = pieces.clone();
                let mut area = writable_area(region);
                let place = |region: &mut Region, step, random: &mut _, seed| {
                    decorate_step(
                        region, structures, &near, step, random, seed, &mut area, None,
                    );
                };
                decorate(region, place, Some(&|_| false));
            });
            for chunk in &mut chunks {
                if sites_near(sites, chunk.x, chunk.z).is_empty() {
                    continue;
                }
                let [x, z] = [chunk.x * 16, chunk.z * 16];
                for (x, z) in (0..256).map(|i| (x + i % 16, z + i / 16)) {
                    let floor = field.top(x, z).map_or(self.min_y, |top| top.max(field.sea));
                    if chunk.height_at(HeightmapKind::MotionBlocking, x, z) >= floor {
                        built.insert([x, z]);
                    }
                }
            }
        }
        if !features.is_empty() {
            self.each_region(&mut chunks, [cx, cz, size, 1], |region| {
                decorate(
                    region,
                    |_, _, _, _| {},
                    Some(&|name| features.contains(name)),
                );
            });
        }
        Growth {
            first,
            side,
            chunks,
            built,
        }
    }
}
