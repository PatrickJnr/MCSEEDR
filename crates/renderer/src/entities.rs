use crate::entity_animation::{
    PartAnimation, apply_keyframe_step, dragon_frames, keyframe_frames, keyframe_steps,
    part_animation, rotate_point,
};
use crate::entity_model::{self, TexturedPart};
use crate::light::LightVolume;
use crate::mesh::Vertex;
use crate::voxel::{FACES, Face, GpuChunkMesh, GpuMeshOptions, WHITE_QUAD, quad, unit_byte};
use mcseedr_core::{
    AtlasMapping, ItemModel, ItemTransform, SimpleEntity, VoxelSource, block_model_state,
    entity_slot, item_model, item_model_code, item_model_state,
};

const WHITE: [u8; 3] = [255; 3];
const SHULKER_LID: f32 = 22.0;
const HELD_UNIT: f32 = 0.032;
const SPRITE: [[f32; 2]; 4] = [[0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0]];
const LAMP: [f32; 3] = [0.161_69, 0.808_45, -0.565_92];

struct Stand<'a> {
    entity: &'a SimpleEntity,
    map: &'a AtlasMapping,
    cos: f32,
    sin: f32,
    light: [f32; 2],
    nether: bool,
}

impl<'a> Stand<'a> {
    fn new(entity: &'a SimpleEntity, map: &'a AtlasMapping, light: [f32; 2], nether: bool) -> Self {
        let (sin, cos) = (entity.yaw + 180.0).to_radians().sin_cos();
        Self {
            entity,
            map,
            cos,
            sin,
            light,
            nether,
        }
    }

    fn place(&self, [x, y, z]: [f32; 3]) -> [f32; 3] {
        [
            self.entity.x + x * self.cos - z * self.sin,
            self.entity.y + y,
            self.entity.z + x * self.sin + z * self.cos,
        ]
    }

    fn vertex(&self, [r, g, b]: [u8; 3], shade: f32) -> Vertex {
        Vertex {
            color: [r, g, b, 255],
            light: self.light[0],
            glow: self.light[1],
            shade: [unit_byte(shade), 255, 0, 0],
            ..Vertex::default()
        }
    }

    fn lamp_shade(&self, corners: &[[f32; 3]; 4]) -> f32 {
        let edge = |index: usize| -> [f32; 3] {
            std::array::from_fn(|axis| corners[index][axis] - corners[0][axis])
        };
        let ([ax, ay, az], [bx, by, bz]) = (edge(1), edge(3));
        let normal = [ay * bz - az * by, az * bx - ax * bz, ax * by - ay * bx];
        let length = normal[0].hypot(normal[1]).hypot(normal[2]).max(1e-9);
        let facing = |lamp: [f32; 3]| {
            let dot: f32 = (0..3).map(|axis| normal[axis] * lamp[axis]).sum();
            (dot / length).max(0.0)
        };
        let second = [
            -LAMP[0],
            if self.nether { -LAMP[1] } else { LAMP[1] },
            -LAMP[2],
        ];
        ((facing(LAMP) + facing(second)) * 0.6 + 0.4).min(1.0)
    }
}

fn box_corners(face: &Face, min: [f32; 3], max: [f32; 3]) -> [[f32; 3]; 4] {
    face.corners.map(|corner| {
        std::array::from_fn(|axis| {
            if corner[axis] > 0.5 {
                max[axis]
            } else {
                min[axis]
            }
        })
    })
}

fn turn(transform: &ItemTransform, offset: [f32; 3], unit: f32) -> [f32; 3] {
    let scaled = std::array::from_fn(|axis| offset[axis] * unit * transform.scale[axis]);
    rotate_point(scaled, [0.0; 3], transform.rotation.map(f32::to_radians))
}

struct Skin<'a> {
    kind: &'a str,
    slot: u32,
    equipment: bool,
    tint: [u8; 3],
    anim_time: Option<f32>,
}

impl<'a> Skin<'a> {
    fn plain(kind: &'a str, slot: u32, equipment: bool) -> Self {
        Self {
            kind,
            slot,
            equipment,
            tint: WHITE,
            anim_time: None,
        }
    }
}

fn push_parts(mesh: &mut GpuChunkMesh, stand: &Stand<'_>, skin: &Skin<'_>, parts: &[TexturedPart]) {
    let frames = skin.anim_time.and_then(|time| {
        if skin.kind == "ender_dragon" {
            Some(dragon_frames(time))
        } else {
            keyframe_frames(skin.kind, stand.entity, time)
        }
    });
    for part in parts {
        let exact = part.anim > 24.5;
        let animation = if frames.is_some() || exact {
            PartAnimation::default()
        } else {
            part_animation(skin.kind, stand.entity, parts, part)
        };
        let steps = frames
            .as_ref()
            .map(|frames| keyframe_steps(part, parts, frames))
            .unwrap_or_default();
        let animated = animation.role > 0.5;
        let anim = if skin.kind == "shulker" && part.name == "lid" {
            SHULKER_LID
        } else {
            part.anim
        };
        let pivot = if animated {
            animation.pivot
        } else {
            part.pivot
        };
        let parent_pivot = parts
            .iter()
            .find(|candidate| !part.parent.is_empty() && candidate.name == part.parent)
            .map_or(pivot, |candidate| candidate.pivot);
        let mut ancestors = Vec::new();
        let mut parent = part.parent;
        while let Some(found) = parts
            .iter()
            .find(|candidate| !parent.is_empty() && candidate.name == parent)
        {
            ancestors.push(found);
            parent = found.parent;
        }
        let lean = |point: [f32; 3]| {
            ancestors.iter().rev().fold(point, |point, ancestor| {
                rotate_point(point, ancestor.pivot, ancestor.rot)
            })
        };
        let own_pivot = lean(part.pivot);
        for (index, face) in FACES.iter().enumerate() {
            let corners = box_corners(face, part.min, part.max).map(|corner| {
                let mut local = lean(corner);
                if !exact {
                    local = rotate_point(local, own_pivot, part.rot);
                }
                stand.place(steps.iter().fold(local, apply_keyframe_step))
            });
            let uvs = entity_model::face_uvs(
                stand.map,
                skin.slot,
                part.uv[index],
                index,
                part.mirror,
                skin.equipment,
            );
            let base = Vertex {
                anim,
                anim_pivot: stand.place(pivot),
                anim_parent: stand.place(parent_pivot),
                anim_entity: animation.entity_data(),
                anim_params: animation.params(),
                ..stand.vertex(skin.tint, stand.lamp_shade(&corners))
            };
            mesh.push(part.translucent, quad(corners, uvs, base), false);
        }
    }
}

fn push_equipment_layer(
    mesh: &mut GpuChunkMesh,
    stand: &Stand<'_>,
    kind: &str,
    slot: u32,
    parts: &[TexturedPart],
    upper: Option<bool>,
    inflate: f32,
) {
    if !stand.map.has_equipment(slot) {
        return;
    }
    let layer: Vec<TexturedPart> = parts
        .iter()
        .filter(|part| match upper {
            Some(true) => part.min[1] >= 0.65,
            Some(false) => part.max[1] <= 0.8,
            None => true,
        })
        .map(|part| TexturedPart {
            min: part.min.map(|value| value - inflate),
            max: part.max.map(|value| value + inflate),
            ..*part
        })
        .collect();
    push_parts(mesh, stand, &Skin::plain(kind, slot, true), &layer);
}

fn held_sprite_part(side: f32) -> TexturedPart {
    TexturedPart {
        name: "held_item",
        parent: "",
        min: [side * 0.36, 0.58, -0.46],
        max: [side * 0.36 + 0.68, 1.26, -0.44],
        uv: [[0.0, 0.0, 1.0, 1.0]; 6],
        translucent: false,
        rot: [0.0, 0.0, side * 0.45],
        pivot: [side * 0.40, 0.82, -0.45],
        anim: 0.0,
        mirror: side < 0.0,
    }
}

fn hold(
    stand: &Stand<'_>,
    transform: &ItemTransform,
    anchor: [f32; 3],
    unit: f32,
    offset: [f32; 3],
) -> [f32; 3] {
    let turned = turn(transform, offset, 16.0);
    stand.place(std::array::from_fn(|axis| {
        anchor[axis] + (turned[axis] + transform.translation[axis]) * unit
    }))
}

fn push_item_model(
    mesh: &mut GpuChunkMesh,
    stand: &Stand<'_>,
    model: &ItemModel,
    transform: &ItemTransform,
    side: f32,
) {
    let (low, high) = (model.bounds_min, model.bounds_max);
    let size: [f32; 3] = std::array::from_fn(|axis| high[axis] - low[axis]);
    let mut grip: [f32; 3] = std::array::from_fn(|axis| (low[axis] + high[axis]) * 0.5);
    if size[1] > size[0].max(size[2]) * 1.5 {
        grip[1] = low[1] + size[1] * 0.12;
    }
    for item in &model.quads {
        let corners = item.corners.map(|corner| {
            let offset = std::array::from_fn(|axis| corner[axis] - grip[axis]);
            hold(
                stand,
                transform,
                [side * 0.46, 0.94, -0.50],
                HELD_UNIT,
                offset,
            )
        });
        let uvs = item.uv.map(|[u, v]| stand.map.tile_uv_at(item.tile, u, v));
        let base = stand.vertex(WHITE, stand.lamp_shade(&corners));
        mesh.push(item.translucent, quad(corners, uvs, base), false);
    }
}

fn push_shield(mesh: &mut GpuChunkMesh, stand: &Stand<'_>, transform: &ItemTransform, side: f32) {
    let slot = entity_model::SHIELD_BASE;
    if !stand.map.has_entity(slot) {
        return;
    }
    let grip = ItemTransform {
        translation: [0.0; 3],
        ..*transform
    };
    for part in &entity_model::shield_parts() {
        for (index, face) in FACES.iter().enumerate() {
            let corners = box_corners(face, part.min, part.max)
                .map(|corner| hold(stand, &grip, [side * 0.55, 0.95, 0.0], 0.0625, corner));
            let uvs = entity_model::face_uvs(stand.map, slot, part.uv[index], index, false, false);
            let base = stand.vertex(WHITE, stand.lamp_shade(&corners));
            mesh.push(false, quad(corners, uvs, base), false);
        }
    }
}

fn push_sprite(mesh: &mut GpuChunkMesh, stand: &Stand<'_>, tile: u16, corners: [[f32; 3]; 4]) {
    let uvs = SPRITE.map(|[u, v]| stand.map.tile_uv_at(tile, u, 1.0 - v));
    let base = stand.vertex(WHITE, stand.lamp_shade(&corners));
    let front = quad(corners, uvs, base);
    mesh.push(false, front, false);
    let [a, b, c, d] = front;
    mesh.push(false, [d, c, b, a], false);
}

fn push_item_entity(mesh: &mut GpuChunkMesh, stand: &Stand<'_>) {
    let entity = stand.entity;
    let Some(model) = item_model(entity.carried) else {
        return;
    };
    let transform = model.ground;
    let place = |corner: [f32; 3]| -> [f32; 3] {
        let turned = turn(&transform, corner.map(|value| value - 0.5), 1.0);
        std::array::from_fn(|axis| {
            turned[axis] + (transform.translation[axis] * 0.0625).clamp(-5.0, 5.0)
        })
    };
    let sprite = SPRITE.map(|[u, v]| place([u, v, 0.5]));
    let quads: Vec<[[f32; 3]; 4]> = model
        .quads
        .iter()
        .map(|item| item.corners.map(place))
        .collect();
    let lowest = if quads.is_empty() {
        std::slice::from_ref(&sprite)
    } else {
        &quads
    }
    .iter()
    .flatten()
    .map(|corner| corner[1])
    .fold(f32::INFINITY, f32::min);
    let lift = 0.0625 - lowest + (entity.age / 10.0).sin() * 0.1 + 0.1;
    let (sin, cos) = (entity.age / 20.0).sin_cos();
    let stand = Stand { cos, sin, ..*stand };
    let settle = |corners: [[f32; 3]; 4]| corners.map(|[x, y, z]| stand.place([x, y + lift, z]));
    for (item, corners) in model.quads.iter().zip(quads) {
        let corners = settle(corners);
        let uvs = item.uv.map(|[u, v]| stand.map.tile_uv_at(item.tile, u, v));
        let base = stand.vertex(WHITE, stand.lamp_shade(&corners));
        mesh.push(item.translucent, quad(corners, uvs, base), false);
    }
    if model.quads.is_empty()
        && let Some(tile) = model.fallback_tile
    {
        push_sprite(mesh, &stand, tile, settle(sprite));
    }
}

fn push_falling_block(mesh: &mut GpuChunkMesh, stand: &Stand<'_>) {
    let entity = stand.entity;
    let Some(model) = block_model_state(entity.carried) else {
        return;
    };
    for block in &model.quads {
        let corners = block
            .corners
            .map(|[x, y, z]| [entity.x - 0.5 + x, entity.y + y, entity.z - 0.5 + z]);
        let uvs = block
            .uv
            .map(|[u, v]| stand.map.tile_uv_at(block.tile, u, v));
        let base = stand.vertex(WHITE, block.shade);
        mesh.push(block.translucent, quad(corners, uvs, base), false);
    }
}

fn push_equipment(mesh: &mut GpuChunkMesh, stand: &Stand<'_>, parts: &[TexturedPart]) {
    let entity = stand.entity;
    let kind = entity.kind.as_str();
    let armor = match kind {
        "skeleton" | "stray" | "bogged" | "parched" | "wither_skeleton" => Some((3, 11)),
        "piglin" => Some((1, 9)),
        "player" => Some((2, 10)),
        "zombie" | "husk" | "drowned" | "zombie_villager" => Some((0, 8)),
        "copper_golem" => Some((5, 13)),
        _ => None,
    };
    if let Some((upper, lower)) = armor
        && entity.equipment[..4].iter().any(|item| *item != 0)
    {
        push_equipment_layer(mesh, stand, kind, upper, parts, Some(true), 0.018);
        push_equipment_layer(mesh, stand, kind, lower, parts, Some(false), 0.014);
    }
    if matches!(kind, "horse" | "skeleton_horse" | "zombie_horse")
        && let Some(slot) = entity_model::horse_armor_tile(entity.equipment[6])
    {
        push_equipment_layer(mesh, stand, kind, slot, parts, None, 0.022);
    }
    let saddle = match kind {
        "horse" => Some(17),
        "camel" | "camel_husk" => Some(18),
        "pig" => Some(19),
        "strider" => Some(20),
        "donkey" => Some(21),
        "mule" => Some(22),
        "skeleton_horse" => Some(23),
        "zombie_horse" => Some(24),
        "nautilus" => Some(25),
        _ => None,
    };
    if let Some(slot) = saddle
        && entity.saddle()
    {
        push_equipment_layer(mesh, stand, kind, slot, parts, None, 0.022);
    }
    for (slot, code) in entity_model::held_item_codes(entity) {
        let right = slot == 4;
        let hand = usize::from(!right);
        let Some(model) = item_model_state(code, entity.held_use[hand], entity.held_charge[hand])
        else {
            continue;
        };
        let (side, transform) = if right {
            (1.0, &model.hand_right)
        } else {
            (-1.0, &model.hand_left)
        };
        if code == item_model_code("shield") {
            push_shield(mesh, stand, transform, side);
        } else if !model.quads.is_empty() {
            push_item_model(mesh, stand, model, transform, side);
        } else if let Some(tile) = model.fallback_tile {
            let corners = SPRITE.map(|[u, v]| {
                let offset = [u, v, 0.0];
                let offset = std::array::from_fn(|axis| {
                    offset[axis] - (model.bounds_min[axis] + model.bounds_max[axis]) * 0.5
                });
                hold(
                    stand,
                    transform,
                    [side * 0.34, 0.72, -0.28],
                    HELD_UNIT,
                    offset,
                )
            });
            push_sprite(mesh, stand, tile, corners);
        } else if let Some(slot) = model.fallback_slot
            && stand.map.has_equipment(slot)
        {
            push_parts(
                mesh,
                stand,
                &Skin::plain(kind, slot, true),
                &[held_sprite_part(side)],
            );
        }
    }
    if matches!(kind, "llama" | "trader_llama") && entity.chest() {
        let skin = entity_model::skin_tile(kind, entity);
        let slot = skin.or_else(|| entity_slot(kind)).unwrap_or(0);
        push_parts(
            mesh,
            stand,
            &Skin::plain(kind, slot, skin.is_some()),
            &entity_model::llama_chest_parts(kind),
        );
    }
}

pub(crate) struct GalleryEntityLayer<'a> {
    pub kind: &'a str,
    pub parts: &'a [TexturedPart],
    pub slot: u32,
    pub tint: [u8; 3],
}

pub(crate) fn gallery_entity_mesh(
    mapping: AtlasMapping,
    entity_kind: &str,
    x: f32,
    z: f32,
    layers: &[GalleryEntityLayer<'_>],
) -> GpuChunkMesh {
    let mut mesh = GpuChunkMesh {
        bounds_min: [f32::INFINITY; 3],
        bounds_max: [f32::NEG_INFINITY; 3],
        has_entities: true,
        ..GpuChunkMesh::default()
    };
    let entity = SimpleEntity {
        kind: entity_kind.to_string(),
        x,
        y: 0.0,
        z,
        yaw: 0.0,
        biome: 255,
        collar: 255,
        variant: 0,
        marking: 0,
        color: 0,
        flags: 0,
        strength: 0,
        equipment: [0; 8],
        held_items: [0; 2],
        held_use: [0.0; 2],
        held_charge: [0; 2],
        carried: 0,
        age: 0.0,
    };
    let stand = Stand::new(&entity, &mapping, [1.0, 0.0], false);
    for layer in layers {
        let skin = Skin {
            tint: layer.tint,
            ..Skin::plain(layer.kind, layer.slot, false)
        };
        push_parts(&mut mesh, &stand, &skin, layer.parts);
    }
    mesh
}

fn push_plain_entity(mesh: &mut GpuChunkMesh, stand: &Stand<'_>, white: [[f32; 2]; 4]) {
    const WOOD: [u8; 3] = [104, 70, 42];
    let kind = stand.entity.kind.as_str();
    let boxes: Vec<([f32; 3], [f32; 3], [u8; 3])> = match kind {
        "painting" => vec![
            ([-0.5, 0.1, -0.07], [-0.43, 0.78, 0.07], WOOD),
            ([0.43, 0.1, -0.07], [0.5, 0.78, 0.07], WOOD),
            ([-0.5, 0.71, -0.07], [0.5, 0.78, 0.07], WOOD),
            ([-0.5, 0.1, -0.07], [0.5, 0.17, 0.07], WOOD),
            ([-0.43, 0.17, -0.04], [0.43, 0.71, 0.04], [220, 204, 160]),
            ([-0.36, 0.42, -0.045], [0.36, 0.65, 0.045], [150, 186, 214]),
            ([-0.36, 0.21, -0.05], [0.36, 0.44, 0.05], [116, 148, 86]),
            ([-0.24, 0.52, -0.055], [-0.12, 0.64, 0.055], [232, 200, 108]),
        ],
        "item_frame" | "glow_item_frame" => {
            vec![([-0.32, 0.2, -0.05], [0.32, 0.8, 0.05], [134, 96, 56])]
        }
        _ => {
            let hash = kind.bytes().fold(37u32, |hash, value| {
                hash.wrapping_mul(31).wrapping_add(value.into())
            });
            let color = [
                140 + (hash % 80) as u8,
                130 + ((hash >> 8) % 80) as u8,
                120 + ((hash >> 16) % 80) as u8,
            ];
            vec![([-0.26, 0.0, -0.26], [0.26, 0.95, 0.26], color)]
        }
    };
    for (min, max, color) in boxes {
        for face in &FACES {
            let corners = box_corners(face, min, max).map(|corner| stand.place(corner));
            let base = stand.vertex(color, stand.lamp_shade(&corners));
            mesh.push(false, quad(corners, white, base), false);
        }
    }
}

fn push_textured_entity(
    mesh: &mut GpuChunkMesh,
    stand: &Stand<'_>,
    slot: u32,
    options: &GpuMeshOptions,
) {
    let (entity, map) = (stand.entity, stand.map);
    let kind = entity.kind.as_str();
    let version = options.model_version;
    let profession = (75..=88).contains(&slot);
    let model_slot = if profession { 7 } else { slot };
    let baby_parts = entity
        .baby()
        .then(|| mcseedr_core::ENTITY_KINDS.get(model_slot as usize))
        .flatten()
        .and_then(|kind| entity_model::baby_override(kind))
        .and_then(|(baby, _)| crate::extracted_models::parts(baby));
    let Some(parts) = baby_parts.or_else(|| {
        entity_model::variant_model(
            model_slot,
            map.has_tall_entity(slot),
            options.entity_variant,
            version,
        )
    }) else {
        return;
    };
    if profession {
        let type_slot = 119 + u32::from(entity.biome);
        let base_slot = if entity.biome <= 6 && map.has_entity(type_slot) {
            type_slot
        } else {
            7
        };
        for slot in [base_slot, slot] {
            push_parts(mesh, stand, &Skin::plain("villager", slot, false), &parts);
        }
        return;
    }
    let extra_tile = match kind {
        "boat" => Some(132),
        "minecart" => Some(134),
        "arrow" => Some(149),
        _ => None,
    };
    let skin_tile = entity_model::skin_tile(kind, entity);
    let base_slot = extra_tile.or(skin_tile).unwrap_or(slot);
    let base_equipment = extra_tile.is_none() && skin_tile.is_some_and(|tile| tile < 128);
    let (base_parts, hair_parts) = match kind {
        "strider" => entity_model::strider_hair(&parts),
        "llama" | "trader_llama" => (entity_model::without_llama_chest(&parts), Vec::new()),
        _ => (parts.clone(), Vec::new()),
    };
    let base = Skin {
        anim_time: options.anim_time,
        ..Skin::plain(kind, base_slot, base_equipment)
    };
    push_parts(mesh, stand, &base, &base_parts);
    let hair = Skin::plain(kind, base_slot, base_equipment);
    push_parts(mesh, stand, &hair, &hair_parts);
    for (slot, layer, tint) in entity_model::layer_passes_entity(kind, &parts, entity, version) {
        if map.has_equipment(slot) {
            let skin = Skin {
                tint,
                ..Skin::plain(kind, slot, true)
            };
            push_parts(mesh, stand, &skin, &layer);
        }
    }
    let dye = |color: u8| {
        let last = entity_model::DYE_TINT.len() - 1;
        entity_model::DYE_TINT[usize::from(color).min(last)]
    };
    let (wool_slot, cat_collar_slot) = if entity.baby() {
        (entity_model::SHEEP_WOOL_BABY, entity_model::CAT_COLLAR_BABY)
    } else {
        (118, 126)
    };
    if slot == 2 && !entity.sheared() && map.has_entity(wool_slot) {
        let wool = if entity.baby() {
            crate::extracted_models::parts("baby_sheep")
        } else {
            entity_model::overlay_model("sheep_wool", version)
        };
        let skin = Skin {
            tint: dye(entity.color),
            ..Skin::plain("sheep", wool_slot, false)
        };
        push_parts(mesh, stand, &skin, &wool.unwrap_or_default());
    }
    let collar_slot = if slot == 10 { 127 } else { cat_collar_slot };
    if matches!(slot, 10 | 11) && entity.tame() && entity.collar < 16 && map.has_entity(collar_slot)
    {
        let skin = Skin {
            tint: dye(entity.collar),
            ..Skin::plain(kind, collar_slot, false)
        };
        push_parts(mesh, stand, &skin, &parts);
    }
    if slot == 49
        && let Some(outer) = entity_model::overlay_model("drowned_outer", version)
    {
        push_parts(mesh, stand, &Skin::plain("drowned", 49, false), &outer);
    }
    push_equipment(mesh, stand, &base_parts);
}

pub(crate) fn push_entities(
    mesh: &mut GpuChunkMesh,
    center: &dyn VoxelSource,
    volume: &LightVolume,
    options: &GpuMeshOptions,
) {
    mesh.has_entities = !center.entities().is_empty();
    let unmapped = AtlasMapping::default();
    let map = options.mapping.as_ref().unwrap_or(&unmapped);
    for entity in center.entities() {
        let at = [entity.x, entity.y + 0.6, entity.z].map(|value| value.floor() as i32);
        let (sky, glow) = volume.levels(at);
        let light = [sky, glow].map(|level| f32::from(level) / 15.0);
        let stand = Stand::new(entity, map, light, center.even_vertical_shade());
        if options.mapping.is_some() {
            match entity.kind.as_str() {
                "item" => {
                    push_item_entity(mesh, &stand);
                    continue;
                }
                "falling_block" => {
                    push_falling_block(mesh, &stand);
                    continue;
                }
                _ => {}
            }
        }
        match entity_slot(&entity.kind) {
            Some(slot) if options.mapping.is_some() && map.has_entity(slot) => {
                push_textured_entity(mesh, &stand, slot, options);
            }
            _ => {
                let white = options.mapping.map_or(WHITE_QUAD, |map| map.white_quad());
                push_plain_entity(mesh, &stand, white);
            }
        }
    }
}
