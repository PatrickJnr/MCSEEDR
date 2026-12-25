use crate::light::{FACE_STEPS, LightVolume};
use crate::mesh::Vertex;
use crate::pack::{
    KIND_GATEWAY, KIND_LAVA, KIND_PORTAL, KIND_WATER_SIDE, KIND_WATER_TOP, LEAF_SWAY,
};
use crate::voxel::{FACES, GpuChunkMesh, SpraySpot, WHITE_QUAD, quad, unit_byte};
use mcseedr_core::{
    AtlasMapping, Cell, FLUID_FALLING, ModelQuad, NO_FACE, SKIP_VERTICAL_ONLY, Spray,
    TRAIT_FULL_BRIGHT, TRAIT_FULL_COLLISION, TRAIT_LEAVES, TRAIT_SHADES, TRAIT_SHEER, TRAIT_SOLID,
    TRAIT_SWAY, TRAIT_SWAY_TOP, VoxelBlock, VoxelFluid, VoxelSource,
};
use std::collections::HashMap;

const UP: usize = 2;
const DOWN: usize = 3;
const SIDES: [usize; 4] = [0, 1, 4, 5];
const AO_CORNERS: [[usize; 4]; 6] = [
    [3, 2, 5, 4],
    [2, 3, 5, 4],
    [0, 1, 5, 4],
    [1, 0, 5, 4],
    [1, 0, 3, 2],
    [2, 3, 0, 1],
];
const TILE_UV: [[f32; 2]; 4] = [[0.0, 1.0], [1.0, 1.0], [1.0, 0.0], [0.0, 0.0]];
const FLUID_INSET: f32 = 0.001;
pub(crate) const WATER_SWELL: f32 = 0.42;
const SHORE_REACH: i32 = 4;
const SOURCE: u8 = 8;
const OPEN_STEPS: i32 = 4;
const PLANT_SWAY: f32 = 100.0;
const RIM_DEPTH: i32 = 4;
const DEEPEST_FALL: i32 = 40;

type Corners = [[f32; 3]; 4];

type TintLayer = Box<[[u8; 3]; 256]>;
type Sources<'a> = [Option<&'a dyn VoxelSource>; 9];

#[derive(Clone, Copy, Default)]
struct Shading {
    ao: [f32; 4],
    sky: [f32; 4],
    block: [f32; 4],
}

impl Shading {
    fn flat((sky, block): (u8, u8)) -> Self {
        Self {
            ao: [1.0; 4],
            sky: [f32::from(sky); 4],
            block: [f32::from(block); 4],
        }
    }
}

struct Block<'b> {
    pos: [i32; 3],
    cell: Cell,
    voxel: &'b VoxelBlock,
    hidden: u8,
    offset: [f32; 3],
    smooth: bool,
    shading: [[Option<Shading>; 2]; 6],
}

pub(crate) struct Terrain<'a> {
    sources: &'a Sources<'a>,
    center: &'a dyn VoxelSource,
    light: &'a LightVolume,
    mapping: Option<AtlasMapping>,
    smooth: bool,
    falls: bool,
    tints: HashMap<(u8, i32), Option<TintLayer>>,
    shores: HashMap<[i32; 3], [f32; 3]>,
}

fn step(pos: [i32; 3], face: usize) -> [i32; 3] {
    let delta = FACE_STEPS[face];
    [pos[0] + delta[0], pos[1] + delta[1], pos[2] + delta[2]]
}

fn along(face: usize, point: [f32; 3]) -> f32 {
    let value = point[face / 2].clamp(0.0, 1.0);
    if face.is_multiple_of(2) {
        value
    } else {
        1.0 - value
    }
}

fn mix_corners(values: &[f32; 4], a: f32, b: f32) -> f32 {
    (values[0] * (1.0 - b) + values[1] * b) * (1.0 - a)
        + (values[3] * (1.0 - b) + values[2] * b) * a
}

fn blend_light(mut around: [(u8, u8); 3], center: (u8, u8)) -> (f32, f32) {
    if center.0 > 2 || center.1 > 2 {
        for level in &mut around {
            if *level == (0, 0) {
                *level = center;
            } else if level.0 == 0 {
                level.0 = center.0;
            }
        }
    }
    let sum = |pick: fn((u8, u8)) -> u8| {
        f32::from(pick(center))
            + around
                .iter()
                .map(|level| f32::from(pick(*level)))
                .sum::<f32>()
    };
    (sum(|level| level.0) / 4.0, sum(|level| level.1) / 4.0)
}

fn fluid_level(cell: &Cell) -> f32 {
    f32::from(cell.traits.fluid_level & !FLUID_FALLING) / 9.0
}

fn blend_tint_layer(sources: &Sources<'_>, kind: u8, y: i32) -> Option<TintLayer> {
    const SIDE: usize = 20;
    let mut samples = [[0u32; 4]; SIDE * SIDE];
    for (index, sample) in samples.iter_mut().enumerate() {
        let (x, z) = (index % SIDE + 14, index / SIDE + 14);
        let tint = sources[z / 16 * 3 + x / 16]
            .and_then(|source| source.biome_tint((x % 16) as i32, y, (z % 16) as i32, kind));
        if let Some([r, g, b]) = tint {
            *sample = [r.into(), g.into(), b.into(), 1];
        }
    }
    let sum = |values: &[[u32; 4]], start: usize, stride: usize| {
        let mut total = [0u32; 4];
        for index in 0..5 {
            let value = values[start + index * stride];
            for channel in 0..4 {
                total[channel] += value[channel];
            }
        }
        total
    };
    let mut rows = [[0u32; 4]; SIDE * 16];
    for z in 0..SIDE {
        for x in 0..16 {
            rows[z * 16 + x] = sum(&samples, z * SIDE + x, 1);
        }
    }
    let mut layer = Box::new([[0u8; 3]; 256]);
    for (index, color) in layer.iter_mut().enumerate() {
        let [r, g, b, count] = sum(&rows, index, 16);
        if count == 0 {
            return None;
        }
        *color = [r, g, b].map(|channel| (channel / count) as u8);
    }
    Some(layer)
}

fn fallback_quads(block: &VoxelBlock) -> Vec<ModelQuad> {
    if block.plant_tile != 0 {
        let plane = |near: f32, far: f32| {
            [
                [near, 0.0, 0.05],
                [far, 0.0, 0.95],
                [far, 1.0, 0.95],
                [near, 1.0, 0.05],
            ]
        };
        let front = [plane(0.05, 0.95), plane(0.95, 0.05)];
        let back = front.map(|[a, b, c, d]| [b, a, d, c]);
        return front
            .into_iter()
            .chain(back)
            .map(|corners| ModelQuad {
                corners,
                tile: block.plant_tile,
                uv: TILE_UV,
                tint_index: 0,
                ..ModelQuad::default()
            })
            .collect();
    }
    if !block.full_cube && !block.cactus {
        return Vec::new();
    }
    FACES
        .iter()
        .enumerate()
        .map(|(dir, face)| {
            let inset = block.cactus && dir / 2 != 1;
            let mut corners = face.corners;
            if inset {
                for corner in &mut corners {
                    corner[dir / 2] = corner[dir / 2].clamp(0.0625, 0.9375);
                }
            }
            ModelQuad {
                corners,
                tile: block.face_tiles[dir],
                uv: TILE_UV,
                shade: face.shade,
                dir: dir as u8,
                cull: if inset { NO_FACE } else { dir as u8 },
                tint_index: if block.tinted & 1 << dir != 0 { 0 } else { -1 },
                ..ModelQuad::default()
            }
        })
        .collect()
}

impl<'a> Terrain<'a> {
    pub(crate) fn new(
        sources: &'a Sources<'a>,
        center: &'a dyn VoxelSource,
        light: &'a LightVolume,
        mapping: Option<AtlasMapping>,
        smooth: bool,
    ) -> Self {
        Self {
            sources,
            center,
            light,
            mapping,
            smooth,
            falls: light.any(falls),
            tints: HashMap::new(),
            shores: HashMap::new(),
        }
    }

    pub(crate) fn mesh(&mut self, mesh: &mut GpuChunkMesh) {
        for y in self.center.min_y()..=self.light.top() {
            for z in 0..16 {
                for x in 0..16 {
                    let pos = [x, y, z];
                    let cell = *self.light.cell(pos);
                    if cell.air
                        || cell.traits.occlusion == 0x3f
                            && (0..6).all(|face| self.light.cell(step(pos, face)).hides(face))
                    {
                        continue;
                    }
                    self.block(mesh, pos, cell);
                }
            }
        }
        for face in SIDES {
            (0..16).for_each(|index| self.rim(mesh, face, index));
        }
    }

    fn rim(&self, mesh: &mut GpuChunkMesh, face: usize, index: i32) {
        let [x, z] = match face {
            0 => [15, index],
            1 => [0, index],
            4 => [index, 15],
            _ => [index, 0],
        };
        let [next_x, _, next_z] = step([x, 0, z], face);
        let full = |x, y, z| self.light.cell([x, y, z]).traits.occlusion == 0x3f;
        let buried = |y: &i32| full(x, *y, z) && full(next_x, *y, next_z);
        let mut heights = self.center.min_y()..=self.light.top();
        let Some(top) = heights.rfind(buried) else {
            return;
        };
        let (sky, glow) = self.light.levels([next_x, top + 1, next_z]);
        let Some(voxel) = self.center.voxel(x, top, z).filter(|_| sky > 0) else {
            return;
        };
        let depth = (1..RIM_DEPTH).take_while(|down| buried(&(top - down)));
        let low = top - depth.count() as i32;
        let corners = FACES[face].corners.map(|[cx, cy, cz]| {
            let y = if cy > 0.5 { top + 1 } else { low };
            [x as f32 + cx, y as f32, z as f32 + cz]
        });
        let tile = voxel.face_tiles[face];
        let (uvs, [r, g, b]) = match &self.mapping {
            Some(map) if tile != 0 => (map.tile_uv(tile), voxel.face_tint(face)),
            Some(map) => (map.white_quad(), voxel.color),
            None => (WHITE_QUAD, voxel.color),
        };
        let base = Vertex {
            color: [r, g, b, 255],
            light: f32::from(sky) / 15.0,
            glow: f32::from(glow) / 15.0,
            shade: [unit_byte(FACES[face].shade), 255, 0, 0],
            ..Vertex::default()
        };
        mesh.push(false, quad(corners, uvs, base), false);
    }

    fn tint(&mut self, kind: u8, [x, y, z]: [i32; 3]) -> Option<[u8; 3]> {
        let sources = self.sources;
        self.tints
            .entry((kind, y >> 2))
            .or_insert_with(|| blend_tint_layer(sources, kind, y))
            .as_ref()
            .map(|layer| layer[(z * 16 + x) as usize])
    }

    fn face_shade(&self, shade: f32) -> f32 {
        if self.center.even_vertical_shade() && (shade == 1.0 || shade == 0.5) {
            0.9
        } else {
            shade
        }
    }

    fn block(&mut self, mesh: &mut GpuChunkMesh, pos: [i32; 3], cell: Cell) {
        let [x, y, z] = pos;
        let center = self.center;
        let Some(mut voxel) = center.voxel(x, y, z) else {
            return;
        };
        let blended = match voxel.tint_kind {
            1 | 2 => self.tint(1, pos),
            12 => self.tint(1, step(pos, DOWN)),
            3 => self.tint(2, pos),
            7 => self.tint(3, pos),
            _ => None,
        };
        voxel.tint = blended.unwrap_or(voxel.tint);
        if cell.fluid != VoxelFluid::None {
            self.fluid(mesh, pos, &cell, &voxel);
        }
        push_layer(mesh, pos.map(|value| value as f32), voxel.layer);
        let (origin_x, origin_z) = center.chunk_origin();
        let world = [origin_x as i32 + x, y, origin_z as i32 + z];
        self.sprays(
            mesh,
            pos,
            &cell,
            &voxel,
            cell.traits.offset.at(world[0], world[2]),
        );
        let model = center
            .model(voxel.model_id)
            .filter(|model| !model.is_empty());
        let mut block = Block {
            pos,
            cell,
            voxel: &voxel,
            hidden: self.hidden_faces(&cell, pos),
            offset: cell.traits.offset.at(world[0], world[2]),
            smooth: self.smooth
                && cell.emission == 0
                && model.map_or(voxel.plant_tile == 0, |model| model.ambient_occlusion),
            shading: Default::default(),
        };
        match model {
            Some(model) => model.for_each_at(world, |quad| self.quad(mesh, &mut block, quad)),
            None => fallback_quads(&voxel)
                .iter()
                .for_each(|quad| self.quad(mesh, &mut block, quad)),
        }
    }

    fn sprays(
        &self,
        mesh: &mut GpuChunkMesh,
        pos: [i32; 3],
        cell: &Cell,
        voxel: &VoxelBlock,
        offset: [f32; 3],
    ) {
        let near = |face: usize| self.light.cell(step(pos, face));
        let open = |[x, y, z]: [i32; 3]| {
            let cell = self.light.cell([x, y, z]);
            !cell.has(TRAIT_FULL_COLLISION) && cell.fluid == VoxelFluid::None
        };
        let mut add = |kind, way, foot: [i32; 3], from: [i32; 3]| {
            let [x, y, z] = from;
            let falls = (0..DEEPEST_FALL).take_while(|fall| open([x, y - fall, z]));
            let floor = y + 1 - falls.count() as i32;
            let (sky, glow) = self.light.levels(from);
            mesh.sprays.push(SpraySpot {
                at: std::array::from_fn(|axis| foot[axis] as f32 + offset[axis]),
                kind,
                way,
                drop: (foot[1] - floor).max(0) as u8,
                light: [sky, glow].map(|level| f32::from(level) / 15.0),
                tint: voxel.tint,
            });
        };
        let below = step(pos, DOWN);
        if cell.fluid != VoxelFluid::None
            && self.light.cell(below).has(TRAIT_FULL_COLLISION)
            && open(step(below, DOWN))
        {
            let lava = u8::from(cell.fluid == VoxelFluid::Lava);
            add(Spray::Ceiling, lava, below, step(below, DOWN));
        }
        if self.falls && falls(cell) && !falls(self.light.cell(below)) {
            let side = SIDES.into_iter().find(|side| near(*side).air);
            if let Some(side) = side {
                let [x, y, z] = pos;
                let above = (1..16).take_while(|up| falls(self.light.cell([x, y + up, z])));
                add(Spray::Waterfall, above.count() as u8, pos, step(pos, side));
            }
        }
        match voxel.spray {
            Spray::None => {}
            Spray::Leaves | Spray::Stalactite => {
                if open(below) {
                    add(voxel.spray, voxel.way, pos, below);
                }
            }
            Spray::Lava | Spray::Mycelium => {
                if near(UP).air {
                    add(voxel.spray, voxel.way, pos, step(pos, UP));
                }
            }
            Spray::CryingObsidian => {
                for face in (0..6).filter(|face| *face != UP && !near(*face).hides(*face)) {
                    add(voxel.spray, face as u8, pos, step(pos, face));
                }
            }
            Spray::SporeBlossom => {
                add(voxel.spray, 0, pos, pos);
                for corner in 0..8 {
                    let back = [corner & 1, corner >> 1 & 1, corner >> 2].map(|half| half * 10);
                    let foot = [pos[0] - back[0], pos[1] - 5 - back[1] / 2, pos[2] - back[2]];
                    let middle = [foot[0] + 5, foot[1] + 2, foot[2] + 5];
                    if open(middle) {
                        add(Spray::Spores, 0, foot, middle);
                    }
                }
            }
            kind => add(kind, voxel.way, pos, pos),
        }
    }

    fn hidden_faces(&self, cell: &Cell, pos: [i32; 3]) -> u8 {
        let skip = cell.traits.skip;
        (0..6).fold(0, |mask, face| {
            let next = self.light.cell(step(pos, face));
            let skipped = skip != 0
                && skip == next.traits.skip
                && (skip & SKIP_VERTICAL_ONLY == 0 || face / 2 == 1);
            mask | u8::from(next.hides(face) || skipped) << face
        })
    }

    fn smooth_light(&self, pos: [i32; 3], dir: usize, cubic: bool) -> Shading {
        let light = self.light;
        let ahead = step(pos, dir);
        let base = if cubic { ahead } else { pos };
        let shade = |cell: &Cell| if cell.has(TRAIT_SHADES) { 0.2 } else { 1.0 };
        let solid = |cell: &Cell| cell.traits.occlusion == 0x3f && cell.traits.dampening != 0;
        let sides = AO_CORNERS[dir];
        let side = sides.map(|face| {
            let at = step(base, face);
            (
                shade(light.cell(at)),
                light.levels(at),
                !solid(light.cell(step(at, dir))),
            )
        });
        let corner = |a: usize, b: usize| {
            if side[a].2 || side[b].2 {
                let at = step(step(base, sides[a]), sides[b]);
                (shade(light.cell(at)), light.levels(at))
            } else {
                (side[0].0, side[0].1)
            }
        };
        let center_light = if cubic || !solid(light.cell(ahead)) {
            light.levels(ahead)
        } else {
            light.levels(pos)
        };
        let center_shade = shade(light.cell(base));
        let mut shading = Shading::default();
        for (index, (a, b)) in [(0, 3), (0, 2), (1, 2), (1, 3)].into_iter().enumerate() {
            let (diagonal_shade, diagonal_light) = corner(a, b);
            shading.ao[index] = (side[a].0 + side[b].0 + diagonal_shade + center_shade) / 4.0;
            (shading.sky[index], shading.block[index]) =
                blend_light([side[b].1, side[a].1, diagonal_light], center_light);
        }
        shading
    }

    fn quad(&self, mesh: &mut GpuChunkMesh, block: &mut Block<'_>, quad: &ModelQuad) {
        let culled = quad.cull < NO_FACE;
        if culled && block.hidden & 1 << quad.cull != 0 {
            return;
        }
        let (pos, cell) = (block.pos, &block.cell);
        let dir = usize::from(quad.dir.min(5));
        let plane = quad.corners[0][dir / 2];
        let flat = quad
            .corners
            .iter()
            .all(|corner| (corner[dir / 2] - plane).abs() < 1e-4);
        let outer = if dir.is_multiple_of(2) {
            plane > 0.9999
        } else {
            plane < 1e-4
        };
        let cubic = flat && (outer || cell.has(TRAIT_FULL_COLLISION));
        let shading = if block.smooth {
            *block.shading[dir][usize::from(cubic)]
                .get_or_insert_with(|| self.smooth_light(pos, dir, cubic))
        } else {
            let at = if culled {
                step(pos, usize::from(quad.cull))
            } else if cubic {
                step(pos, dir)
            } else {
                pos
            };
            let (sky, glow) = self.light.levels(at);
            Shading::flat(if cell.has(TRAIT_FULL_BRIGHT) {
                (15, 15)
            } else {
                (sky, glow.max(cell.emission))
            })
        };
        let textured = self.mapping.is_some() && quad.tile != 0;
        let uvs = match &self.mapping {
            Some(map) if quad.tile != 0 => quad.uv.map(|[u, v]| map.tile_uv_at(quad.tile, u, v)),
            Some(map) => map.white_quad(),
            None => WHITE_QUAD,
        };
        let [r, g, b] = if !textured {
            block.voxel.color
        } else if quad.tint_index >= 0 {
            block.voxel.tint
        } else {
            [255; 3]
        };
        let sides = AO_CORNERS[dir];
        let face_shade = unit_byte(self.face_shade(quad.shade));
        let emission = f32::from(quad.emission);
        let own = if quad.dull { 0 } else { cell.emission };
        let glow_byte = quad.emission.max(own).min(15) * 17;
        let mut bright = [0.0; 4];
        let vertices: [Vertex; 4] = std::array::from_fn(|index| {
            let corner = quad.corners[index];
            let (a, b_) = (along(sides[1], corner), along(sides[2], corner));
            let ao = mix_corners(&shading.ao, a, b_);
            let light = mix_corners(&shading.sky, a, b_).max(emission) / 15.0;
            let glow = mix_corners(&shading.block, a, b_).max(emission) / 15.0;
            bright[index] = ao * (0.2 + light.max(glow));
            Vertex {
                position: std::array::from_fn(|axis| {
                    pos[axis] as f32 + corner[axis] + block.offset[axis]
                }),
                color: [r, g, b, 255],
                uv: uvs[index],
                light,
                glow,
                shade: [face_shade, unit_byte(ao), sway(cell, corner[1]), glow_byte],
                ..Vertex::default()
            }
        });
        let flip = bright[0] + bright[2] < bright[1] + bright[3];
        mesh.push(quad.translucent, vertices, flip);
    }

    fn fluid_height(&self, fluid: VoxelFluid, pos: [i32; 3]) -> f32 {
        let cell = self.light.cell(pos);
        if cell.fluid == fluid {
            if self.light.cell(step(pos, UP)).fluid == fluid {
                1.0
            } else {
                fluid_level(cell)
            }
        } else if cell.has(TRAIT_SOLID) || !self.light.loaded(pos[0], pos[2]) {
            -1.0
        } else {
            0.0
        }
    }

    fn fluid_corner_height(&self, fluid: VoxelFluid, pos: [i32; 3], x: usize, z: usize) -> f32 {
        let own = self.fluid_height(fluid, pos);
        let toward_x = step(pos, 1 - x);
        let toward_z = step(pos, 5 - z);
        let sides = [toward_x, toward_z].map(|at| self.fluid_height(fluid, at));
        if own >= 1.0 || sides.iter().any(|height| *height >= 1.0) {
            return 1.0;
        }
        let mut heights = vec![own, sides[0], sides[1]];
        if sides.iter().any(|height| *height > 0.0) {
            let diagonal = self.fluid_height(fluid, step(toward_x, 5 - z));
            if diagonal >= 1.0 {
                return 1.0;
            }
            heights.push(diagonal);
        }
        let (total, weight) = heights.into_iter().filter(|height| *height >= 0.0).fold(
            (0.0, 0.0),
            |(total, weight), height| {
                let own_weight = if height >= 0.8 { 10.0 } else { 1.0 };
                (total + height * own_weight, weight + own_weight)
            },
        );
        total / weight
    }

    fn fluid_flow(&self, fluid: VoxelFluid, pos: [i32; 3]) -> [f32; 2] {
        let own = fluid_level(self.light.cell(pos));
        let mut flow = [0.0f32; 2];
        for face in SIDES {
            let next = step(pos, face);
            let cell = self.light.cell(next);
            if !self.light.loaded(next[0], next[2])
                || cell.fluid != VoxelFluid::None && cell.fluid != fluid
            {
                continue;
            }
            let drop = if cell.fluid == fluid {
                own - fluid_level(cell)
            } else {
                let below = self.light.cell(step(next, DOWN));
                if cell.has(TRAIT_SOLID) || below.fluid != fluid {
                    0.0
                } else {
                    own - (fluid_level(below) - 8.0 / 9.0)
                }
            };
            flow[0] += FACE_STEPS[face][0] as f32 * drop;
            flow[1] += FACE_STEPS[face][2] as f32 * drop;
        }
        let length = flow[0].hypot(flow[1]);
        if length > 1e-6 {
            flow.map(|value| value / length)
        } else {
            [0.0; 2]
        }
    }

    fn fluid_corner_light(&self, [x, y, z]: [i32; 3]) -> [f32; 2] {
        let mut total = [0.0f32; 2];
        let mut count = 0.0;
        for (dx, dz) in [(-1, -1), (0, -1), (-1, 0), (0, 0)] {
            let at = [x + dx, y, z + dz];
            if self.light.cell(at).traits.dampening >= 15 {
                continue;
            }
            let (sky, glow) = self.light.levels(at);
            let (sky_above, glow_above) = self.light.levels(step(at, UP));
            total[0] += f32::from(sky.max(sky_above));
            total[1] += f32::from(glow.max(glow_above));
            count += 15.0;
        }
        total.map(|value| if count > 0.0 { value / count } else { 0.0 })
    }

    fn water_shore(&mut self, corner: [i32; 3]) -> [f32; 3] {
        if let Some(known) = self.shores.get(&corner) {
            return *known;
        }
        let [x, y, z] = corner;
        let wet = |at: [i32; 3]| self.light.cell(at).fluid == VoxelFluid::Water;
        let around = [(-1, -1), (0, -1), (-1, 0), (0, 0)].map(|(dx, dz)| [x + dx, y, z + dz]);
        let mut depth = 0.0;
        for [x, y, z] in around {
            let column = (0..16).take_while(|down| wet([x, y - down, z]));
            depth += column.count() as f32 / 4.0;
        }
        let source = |at: [i32; 3]| self.light.cell(at).traits.fluid_level == SOURCE;
        let pool = self.falls && around.into_iter().any(source);
        let [mut nearest, mut churned] = [SHORE_REACH as f32; 2];
        for dz in -SHORE_REACH..SHORE_REACH {
            for dx in -SHORE_REACH..SHORE_REACH {
                let at = [x + dx, y, z + dz];
                let dry = self.light.loaded(at[0], at[2]) && !wet(at);
                let hit =
                    pool && [at, step(at, UP)].map(|at| falls(self.light.cell(at))) != [false; 2];
                if dry || hit {
                    let gap = |delta: i32| delta.max(-1 - delta).max(0) as f32;
                    let away = gap(dx).hypot(gap(dz));
                    nearest = nearest.min(away);
                    churned = if hit { churned.min(away) } else { churned };
                }
            }
        }
        let clear = |at: &[i32; 2]| !self.light.loaded(at[0], at[1]) || wet([at[0], y, at[1]]);
        let sight = |(dx, dz): (i32, i32)| {
            let steps = (1..=OPEN_STEPS).map(|step| [x + dx * step, z + dz * step]);
            steps.take_while(clear).count() as f32
        };
        let round = (-1..=1).flat_map(|dx| (-1..=1).map(move |dz| (dx * 3, dz * 3)));
        let seen: f32 = round.filter(|way| *way != (0, 0)).map(sight).sum();
        let open = (seen / (8 * OPEN_STEPS) as f32 - 0.28) / 0.3;
        let shore = [
            depth,
            1.0 - nearest / SHORE_REACH as f32,
            open.clamp(0.0, 1.0).max(1.0 - churned / 2.0),
        ];
        self.shores.insert(corner, shore);
        shore
    }

    fn fluid(&mut self, mesh: &mut GpuChunkMesh, pos: [i32; 3], cell: &Cell, voxel: &VoxelBlock) {
        let fluid = cell.fluid;
        let water = fluid == VoxelFluid::Water;
        let light = self.light;
        let shown = |face: usize| {
            let next = light.cell(step(pos, face));
            let covered = cell.traits.dampening < 15 && cell.traits.occlusion & 1 << face != 0;
            next.fluid != fluid && !covered && (face == UP || !next.hides(face))
        };
        let visible: [bool; 6] = std::array::from_fn(|face| {
            let next = step(pos, face);
            shown(face) && (!water || face / 2 == 1 || light.loaded(next[0], next[2]))
        });
        if !visible.contains(&true) {
            return;
        }
        let height: [[f32; 2]; 2] = std::array::from_fn(|x| {
            std::array::from_fn(|z| self.fluid_corner_height(fluid, pos, x, z))
        });
        let lowest = height.iter().flatten().copied().fold(1.0, f32::min);
        let [x, y, z] = pos;
        let still = voxel.fluid_tile;
        let map = self.mapping.filter(|_| still != 0);
        let [r, g, b] = match map {
            None => voxel.color,
            Some(_) if water => self.tint(4, pos).unwrap_or(voxel.tint),
            Some(_) => [255; 3],
        };
        let color = [r, g, b, if water && map.is_none() { 176 } else { 255 }];
        let [water_flow, lava_flow, overlay] = map.map_or([0; 3], |map| map.flow_tiles);
        let flowing = if water { water_flow } else { lava_flow };
        let place = |tile: u16, uv: [f32; 2]| match (&map, &self.mapping) {
            (Some(map), _) => map.tile_uv_at(tile, uv[0], uv[1]),
            (None, Some(map)) => map.white_uv,
            (None, None) => WHITE_QUAD[0],
        };
        let flow = self.fluid_flow(fluid, pos);
        let mut quads: Vec<(usize, Corners, [[f32; 2]; 4])> = Vec::with_capacity(6);
        if visible[UP] && !(lowest >= 1.0 && light.cell(step(pos, UP)).hides(UP)) {
            let corners = FACES[UP]
                .corners
                .map(|[cx, _, cz]| [cx, height[cx as usize][cz as usize] - FLUID_INSET, cz]);
            let uvs = if flow == [0.0; 2] || flowing == 0 {
                TILE_UV.map(|uv| place(still, uv))
            } else {
                let angle = flow[1].atan2(flow[0]) - std::f32::consts::FRAC_PI_2;
                let (sin, cos) = angle.sin_cos();
                TILE_UV.map(|[u, v]| {
                    let (u, v) = (u - 0.5, v - 0.5);
                    place(flowing, [1.0 + u * cos + v * sin, 1.0 - u * sin + v * cos])
                })
            };
            quads.push((UP, corners, uvs));
        }
        if visible[DOWN] {
            let corners = FACES[DOWN].corners.map(|[cx, _, cz]| [cx, FLUID_INSET, cz]);
            quads.push((DOWN, corners, TILE_UV.map(|uv| place(still, uv))));
        }
        let floor = if visible[DOWN] { FLUID_INSET } else { 0.0 };
        for face in SIDES {
            if !visible[face] {
                continue;
            }
            let next = light.cell(step(pos, face));
            let covered = water && overlay != 0 && next.has(TRAIT_SHEER | TRAIT_LEAVES);
            let (tile, span) = if covered {
                (overlay, 0.5)
            } else if flowing != 0 {
                (flowing, 1.0)
            } else {
                (still, 1.0)
            };
            let inset = FLUID_INSET * if face.is_multiple_of(2) { -1.0 } else { 1.0 };
            let tops = FACES[face]
                .corners
                .map(|[cx, _, cz]| height[cx as usize][cz as usize]);
            let corners = std::array::from_fn(|index| {
                let mut corner = FACES[face].corners[index];
                corner[1] = if corner[1] > 0.5 { tops[index] } else { floor };
                corner[face / 2] += inset;
                corner
            });
            let uvs = std::array::from_fn(|index| {
                let [u, v] = TILE_UV[index];
                let v = if v < 0.5 { 1.0 - tops[index] } else { 1.0 };
                place(tile, [u * span, v * span])
            });
            quads.push((face, corners, uvs));
        }
        for (face, corners, uvs) in quads {
            let shade = self.face_shade(FACES[face].shade)
                * if SIDES.contains(&face) {
                    self.face_shade(1.0)
                } else {
                    1.0
                };
            let vertices: [Vertex; 4] = std::array::from_fn(|index| {
                let [cx, cy, cz] = corners[index];
                let foot = [x + cx.round() as i32, y, z + cz.round() as i32];
                let [sky, glow] = if self.smooth {
                    self.fluid_corner_light(foot)
                } else {
                    let (sky, glow) = light.levels(pos);
                    let (sky_above, glow_above) = light.levels(step(pos, UP));
                    [sky.max(sky_above), glow.max(glow_above)].map(|level| f32::from(level) / 15.0)
                };
                let shore = if water && face == UP {
                    self.water_shore(foot)
                } else {
                    [0.0; 3]
                };
                Vertex {
                    position: [x as f32 + cx, y as f32 + cy, z as f32 + cz],
                    color,
                    uv: uvs[index],
                    kind: match (water, face) {
                        (false, _) => KIND_LAVA,
                        (true, UP) => KIND_WATER_TOP,
                        _ => KIND_WATER_SIDE,
                    },
                    light: sky,
                    glow: glow.max(f32::from(cell.emission) / 15.0),
                    shade: [unit_byte(shade), 255, 0, 0],
                    water: shore,
                    flow,
                }
            });
            mesh.push(water, vertices, false);
            if water && face == UP {
                mesh.include_height(y as f32 + lowest - WATER_SWELL);
                mesh.include_height(y as f32 + 1.0 + WATER_SWELL);
            }
        }
    }
}

fn falls(cell: &Cell) -> bool {
    cell.fluid == VoxelFluid::Water && cell.traits.fluid_level & FLUID_FALLING != 0
}

fn sway(cell: &Cell, height: f32) -> u8 {
    if cell.has(TRAIT_LEAVES) {
        LEAF_SWAY
    } else if cell.has(TRAIT_SWAY) {
        let below = if cell.has(TRAIT_SWAY_TOP) { 1.0 } else { 0.0 };
        ((height.clamp(0.0, 1.0) + below) * PLANT_SWAY) as u8
    } else {
        0
    }
}

fn push_layer(mesh: &mut GpuChunkMesh, pos: [f32; 3], layer: u8) {
    let mut face = |index: usize, low: f32, high: f32, kind: u8| {
        let corners = FACES[index].corners.map(|[x, y, z]| {
            let y = if y > 0.5 { high } else { low };
            [pos[0] + x, pos[1] + y, pos[2] + z]
        });
        let base = Vertex {
            kind,
            ..Vertex::default()
        };
        mesh.push(true, quad(corners, WHITE_QUAD, base), false);
    };
    match layer {
        1 => {
            face(UP, 0.0, 0.75, KIND_PORTAL);
            face(DOWN, 0.375, 0.75, KIND_PORTAL);
        }
        2 => (0..6).for_each(|index| face(index, 0.0, 1.0, KIND_GATEWAY)),
        _ => {}
    }
}
