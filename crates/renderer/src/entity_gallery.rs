use crate::camera::Camera;
use crate::entity_model;
use crate::raster::{
    RenderOptions, RenderResult, render_gpu_meshes, render_gpu_meshes_rgba_with_atlas_pixels,
};
use crate::voxel::{
    GalleryEntityLayer, GpuChunkMesh, GpuMeshOptions, LightingMode, gallery_entity_mesh,
    mesh_gpu_chunk,
};
use mcseedr_core::{
    AtlasImage, AtlasMapping, ENTITY_ATLAS_BASE_Y, ENTITY_ATLAS_SIZE, ENTITY_KINDS, SimpleEntity,
    VoxelBlock, VoxelSource, entity_slot,
};
use std::collections::HashSet;

pub const GALLERY_COLUMNS: usize = 10;
pub const GALLERY_ANIMATION_TIME: f32 = 1.3;
pub const GALLERY_BACKGROUND: [u8; 3] = [128, 128, 124];

#[derive(Debug, Clone)]
pub struct EntityVariantTexture {
    pub kind: String,
    pub label: String,
    pub pixels: Vec<u8>,
    pub tall: bool,
    pub model: Option<String>,
    pub overlays: Vec<(u32, Vec<u8>)>,
}

#[derive(Debug, Clone)]
pub struct EntityGalleryEntry {
    pub slot: u32,
    pub kind: &'static str,
    pub row: usize,
    pub column: usize,
    pub bounds_min: [f32; 3],
    pub bounds_max: [f32; 3],
    pub coverage: f32,
    pub foreground_pixels: usize,
    pub distinct_colors: usize,
    pub rendered_aspect: f32,
    pub expected_aspect: f32,
    pub animated_pixels: usize,
    pub opaque_triangles: usize,
    pub translucent_triangles: usize,
    pub semi_alpha_pixels: usize,
    pub transparent_pixels: usize,
    pub background_blended_pixels: usize,
    pub translucent_sort_stable: bool,
    pub blend_inconsistent_pixels: usize,
    pub cutout_background_pixels: usize,
    pub pose_frames: usize,
    pub animation_class: &'static str,
    pub animation_source: &'static str,
    pub flags: Vec<&'static str>,
}

#[derive(Debug, Clone)]
pub struct EntityVariantEntry {
    pub kind: String,
    pub label: String,
    pub row: usize,
    pub column: usize,
    pub foreground_pixels: usize,
    pub distinct_colors: usize,
    pub differs_from_base: bool,
    pub rendered_differs_from_base: bool,
    pub flags: Vec<&'static str>,
}

#[derive(Debug, Clone)]
pub struct EntityGallery {
    pub width: usize,
    pub height: usize,
    pub cell_size: usize,
    pub columns: usize,
    pub rows: usize,
    pub rgb: Vec<u8>,
    pub entries: Vec<EntityGalleryEntry>,
    pub variants: Vec<EntityVariantEntry>,
}

struct EntitySource {
    entities: Vec<SimpleEntity>,
}

impl VoxelSource for EntitySource {
    fn chunk_origin(&self) -> (i64, i64) {
        (0, 0)
    }

    fn min_y(&self) -> i32 {
        0
    }

    fn height(&self) -> i32 {
        8
    }

    fn voxel(&self, _local_x: i32, _y: i32, _local_z: i32) -> Option<VoxelBlock> {
        None
    }

    fn entities(&self) -> &[SimpleEntity] {
        &self.entities
    }
}

struct CellRender {
    image: RenderResult,
    foreground_pixels: usize,
    distinct_colors: usize,
    min_x: usize,
    max_x: usize,
    min_y: usize,
    max_y: usize,
}

fn model_bounds(parts: &[entity_model::TexturedPart]) -> ([f32; 3], [f32; 3]) {
    let mut min = [f32::INFINITY; 3];
    let mut max = [f32::NEG_INFINITY; 3];
    for part in parts {
        for axis in 0..3 {
            min[axis] = min[axis].min(part.min[axis]);
            max[axis] = max[axis].max(part.max[axis]);
        }
    }
    (min, max)
}

fn expected_aspect(camera: &Camera, mesh: &GpuChunkMesh, cell: usize) -> f32 {
    let Some(basis) = camera.basis() else {
        return 1.0;
    };
    let focal = 1.0 / (camera.fov_y_deg.to_radians() * 0.5).tan();
    let aspect = 1.0;
    let mut min_x = f64::INFINITY;
    let mut max_x = f64::NEG_INFINITY;
    let mut min_y = f64::INFINITY;
    let mut max_y = f64::NEG_INFINITY;
    for vertex in mesh
        .opaque
        .vertices
        .iter()
        .chain(mesh.translucent.vertices.iter())
    {
        let world = [
            mesh.origin[0] + vertex.position[0] as f64,
            mesh.origin[1] + vertex.position[1] as f64,
            mesh.origin[2] + vertex.position[2] as f64,
        ];
        let d = [
            world[0] - camera.eye[0],
            world[1] - camera.eye[1],
            world[2] - camera.eye[2],
        ];
        let cx = d[0] * basis.right[0] + d[1] * basis.right[1] + d[2] * basis.right[2];
        let cy = d[0] * basis.up[0] + d[1] * basis.up[1] + d[2] * basis.up[2];
        let cz = d[0] * basis.forward[0] + d[1] * basis.forward[1] + d[2] * basis.forward[2];
        if cz <= 0.05 {
            continue;
        }
        let sx = ((cx * focal / (aspect * cz) * 0.5 + 0.5) * cell as f64) as f32;
        let sy = ((1.0 - (cy * focal / cz * 0.5 + 0.5)) * cell as f64) as f32;
        min_x = min_x.min(sx as f64);
        max_x = max_x.max(sx as f64);
        min_y = min_y.min(sy as f64);
        max_y = max_y.max(sy as f64);
    }
    if !min_x.is_finite() || max_y <= min_y {
        return 1.0;
    }
    ((max_x - min_x) / (max_y - min_y)).max(0.01) as f32
}

fn entity_mesh(
    mapping: AtlasMapping,
    kind: &str,
    x: f32,
    z: f32,
    variant: u8,
    version: Option<&'static str>,
) -> GpuChunkMesh {
    let source = EntitySource {
        entities: vec![SimpleEntity {
            kind: kind.to_string(),
            x,
            y: 0.0,
            z,
            yaw: 0.0,
            biome: 255,
            collar: if kind == "wolf" || kind == "cat" {
                14
            } else {
                255
            },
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
        }],
    };
    let sources: [Option<&dyn VoxelSource>; 9] = [
        None,
        None,
        None,
        None,
        Some(&source),
        None,
        None,
        None,
        None,
    ];
    mesh_gpu_chunk(
        &sources,
        &GpuMeshOptions {
            max_y: None,
            lod_step: 1,
            mapping: Some(mapping),
            lighting: LightingMode::Simple,
            entity_variant: variant,
            model_version: version,
            anim_time: None,
        },
    )
}

fn reverse_translucent(mesh: &GpuChunkMesh) -> GpuChunkMesh {
    let mut reversed = mesh.clone();
    let mut triangles: Vec<[u32; 3]> = reversed.translucent.indices.as_chunks::<3>().0.to_vec();
    triangles.reverse();
    reversed.translucent.indices = triangles.into_iter().flatten().collect();
    reversed
}

fn entity_camera(bounds_min: [f32; 3], bounds_max: [f32; 3], kind: &str) -> Camera {
    let center_y = (bounds_min[1] + bounds_max[1]) * 0.5;
    let dx = (bounds_max[0] - bounds_min[0]) as f64;
    let dy = (bounds_max[1] - bounds_min[1]) as f64;
    let dz = (bounds_max[2] - bounds_min[2]) as f64;
    let radius = ((dx * dx + dy * dy + dz * dz).sqrt() * 0.5).max(0.1);
    let distance = if kind == "ender_dragon" {
        radius * 2.0
    } else {
        radius * 2.95
    };
    let yaw = 145.0_f64.to_radians();
    let pitch = if kind == "ender_dragon" {
        28.0_f64
    } else {
        20.0_f64
    }
    .to_radians();
    let target = [8.5, center_y as f64, 8.5];
    let eye = [
        target[0] + yaw.sin() * pitch.cos() * distance,
        target[1] + pitch.sin() * distance,
        target[2] + yaw.cos() * pitch.cos() * distance,
    ];
    Camera::look_at(eye, target, 40.0)
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GalleryLayerInfo {
    pub key: &'static str,
    pub slot: u32,
    pub equipment: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GalleryMobDetails {
    pub parts: usize,
    pub layers: Vec<GalleryLayerInfo>,
}

#[derive(Debug, Clone)]
pub struct GalleryPreview {
    pub width: usize,
    pub height: usize,
    pub rgba: Vec<u8>,
}

pub fn gallery_baby_model(kind: &str) -> Option<&'static str> {
    entity_model::baby_override(kind).map(|(model, _)| model)
}

pub fn gallery_mob_details(kind: &str, entity: &SimpleEntity) -> GalleryMobDetails {
    let slot = entity_slot(kind).unwrap_or(0);
    let profession = (75..=88).contains(&slot);
    let model_kind = if profession { "villager" } else { kind };
    let model_slot = entity_slot(model_kind).unwrap_or(slot);
    let parts = entity_model::model_entity(model_slot, false, entity, None).unwrap_or_default();
    let parts_count = parts.len();
    let extra_tile = match kind {
        "boat" => Some(132),
        "minecart" => Some(134),
        "arrow" => Some(149),
        _ => None,
    };
    let skin_tile = entity_model::skin_tile(kind, entity);
    let base_slot = extra_tile.or(skin_tile).unwrap_or(slot);
    let base_equipment = extra_tile.is_none() && skin_tile.is_some_and(|tile| tile < 128);
    let mut layers = vec![GalleryLayerInfo {
        key: "base",
        slot: base_slot,
        equipment: base_equipment,
    }];
    if kind == "strider" && parts.iter().any(|part| part.name.contains("bristle")) {
        layers.push(GalleryLayerInfo {
            key: "strider_hair",
            slot: base_slot,
            equipment: base_equipment,
        });
    }
    let layer_key = match kind {
        "horse" => Some("horse_marking"),
        "llama" => Some("llama_carpet"),
        "trader_llama" => Some("trader_llama_decor"),
        "wolf" => Some("wolf_tame"),
        "mooshroom" => Some("mooshroom_mushroom"),
        _ => None,
    };
    if let Some(key) = layer_key {
        for (layer_slot, _, _) in entity_model::layer_passes_entity(kind, &parts, entity, None) {
            layers.push(GalleryLayerInfo {
                key,
                slot: layer_slot,
                equipment: true,
            });
        }
    }
    let armor = match kind {
        "skeleton" | "stray" | "bogged" | "parched" | "wither_skeleton" => Some((3, 11)),
        "piglin" => Some((1, 9)),
        "player" => Some((2, 10)),
        "zombie" | "husk" | "drowned" | "zombie_villager" => Some((0, 8)),
        "copper_golem" => Some((5, 13)),
        _ => None,
    };
    if let Some((upper_slot, lower_slot)) = armor
        && (entity.equipment[0] != 0
            || entity.equipment[1] != 0
            || entity.equipment[2] != 0
            || entity.equipment[3] != 0)
    {
        layers.push(GalleryLayerInfo {
            key: "armour_upper",
            slot: upper_slot,
            equipment: true,
        });
        layers.push(GalleryLayerInfo {
            key: "armour_lower",
            slot: lower_slot,
            equipment: true,
        });
    }
    if matches!(kind, "horse" | "skeleton_horse" | "zombie_horse")
        && let Some(horse_slot) = entity_model::horse_armor_tile(entity.equipment[6])
    {
        layers.push(GalleryLayerInfo {
            key: "horse_armor",
            slot: horse_slot,
            equipment: true,
        });
    }
    let mounted = match kind {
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
    if let Some(saddle_slot) = mounted
        && entity.saddle()
    {
        layers.push(GalleryLayerInfo {
            key: "saddle",
            slot: saddle_slot,
            equipment: true,
        });
    }
    for (hand, code) in entity_model::held_item_codes(entity) {
        if code != 0 {
            layers.push(GalleryLayerInfo {
                key: if hand == 4 { "held_main" } else { "held_off" },
                slot: code,
                equipment: true,
            });
        }
    }
    if matches!(kind, "llama" | "trader_llama") && entity.chest() {
        layers.push(GalleryLayerInfo {
            key: "llama_chest",
            slot: 98,
            equipment: false,
        });
    }
    if kind == "sheep" && !entity.sheared() {
        layers.push(GalleryLayerInfo {
            key: "sheep_wool",
            slot: if entity.baby() {
                entity_model::SHEEP_WOOL_BABY
            } else {
                118
            },
            equipment: false,
        });
    }
    if (slot == 10 || slot == 11) && entity.tame() && entity.collar < 16 {
        layers.push(GalleryLayerInfo {
            key: "collar",
            slot: if slot == 10 {
                127
            } else if entity.baby() {
                entity_model::CAT_COLLAR_BABY
            } else {
                126
            },
            equipment: false,
        });
    }
    if slot == 49 {
        layers.push(GalleryLayerInfo {
            key: "drowned_outer",
            slot: 49,
            equipment: false,
        });
    }
    GalleryMobDetails {
        parts: parts_count,
        layers,
    }
}

pub struct GalleryMobMesh {
    mesh: GpuChunkMesh,
    bounds_min: [f32; 3],
    bounds_max: [f32; 3],
    kind: String,
}

pub fn gallery_keyframed(kind: &str, baby: bool) -> bool {
    crate::entity_animation::keyframed(kind, baby)
}

pub fn gallery_mob_mesh(
    atlas: &AtlasImage,
    entity: &SimpleEntity,
    time: f32,
) -> Option<GalleryMobMesh> {
    let mapping = atlas.mapping();
    let mut centered = entity.clone();
    centered.x = 8.5;
    centered.y = 0.0;
    centered.z = 8.5;
    centered.yaw = 0.0;
    let kind = entity.kind.as_str();
    let slot = entity_slot(kind).unwrap_or(0);
    let profession = (75..=88).contains(&slot);
    let model_kind = if profession { "villager" } else { kind };
    let model_slot = entity_slot(model_kind).unwrap_or(slot);
    let parts = entity_model::model_entity(model_slot, false, &centered, None)?;
    if parts.is_empty() {
        return None;
    }
    let source = EntitySource {
        entities: vec![centered],
    };
    let sources: [Option<&dyn VoxelSource>; 9] = [
        None,
        None,
        None,
        None,
        Some(&source),
        None,
        None,
        None,
        None,
    ];
    let mesh = mesh_gpu_chunk(
        &sources,
        &GpuMeshOptions {
            max_y: None,
            lod_step: 1,
            mapping: Some(mapping),
            lighting: LightingMode::Simple,
            entity_variant: 0,
            model_version: None,
            anim_time: Some(time),
        },
    );
    let (bounds_min, bounds_max) = model_bounds(&parts);
    Some(GalleryMobMesh {
        mesh,
        bounds_min,
        bounds_max,
        kind: kind.to_string(),
    })
}

#[allow(clippy::too_many_arguments)]
pub fn render_gallery_mesh(
    atlas: &AtlasImage,
    mob: &GalleryMobMesh,
    yaw_deg: f64,
    time: f32,
    width: usize,
    height: usize,
    atlas_pixels: Option<&[u8]>,
) -> Option<GalleryPreview> {
    let width = width.max(32);
    let height = height.max(32);
    let center = [
        8.5 + ((mob.bounds_min[0] + mob.bounds_max[0]) * 0.5) as f64,
        ((mob.bounds_min[1] + mob.bounds_max[1]) * 0.5) as f64,
        8.5 + ((mob.bounds_min[2] + mob.bounds_max[2]) * 0.5) as f64,
    ];
    let dx = (mob.bounds_max[0] - mob.bounds_min[0]) as f64;
    let dy = (mob.bounds_max[1] - mob.bounds_min[1]) as f64;
    let dz = (mob.bounds_max[2] - mob.bounds_min[2]) as f64;
    let radius = ((dx * dx + dy * dy + dz * dz).sqrt() * 0.5).max(0.1);
    let distance = if mob.kind == "ender_dragon" {
        radius * 2.0
    } else {
        radius * 3.05
    };
    let yaw = yaw_deg.to_radians();
    let pitch = if mob.kind == "ender_dragon" {
        28.0_f64
    } else {
        20.0_f64
    }
    .to_radians();
    let eye = [
        center[0] + yaw.sin() * pitch.cos() * distance,
        center[1] + pitch.sin() * distance,
        center[2] + yaw.cos() * pitch.cos() * distance,
    ];
    let camera = Camera::look_at(eye, center, 40.0);
    let options = RenderOptions {
        background: GALLERY_BACKGROUND,
        fog_start: 1_000.0,
        fog_end: 2_000.0,
        near: 0.05,
        time,
        animate: true,
        chunk_settle: 1.0,
        cull_back: false,
        sort_translucent: true,
        underwater: false,
        underwater_fog: [5, 5, 51],
        ambient_particle: [0.0; 4],
        exposure: 1.18,
        lift: 0.13,
    };
    let image = render_gpu_meshes_rgba_with_atlas_pixels(
        std::slice::from_ref(&mob.mesh),
        &camera,
        width,
        height,
        &options,
        Some(atlas),
        atlas_pixels,
    );
    Some(GalleryPreview {
        width,
        height,
        rgba: image.rgba,
    })
}

pub fn render_gallery_mob(
    atlas: &AtlasImage,
    entity: &SimpleEntity,
    yaw_deg: f64,
    time: f32,
    width: usize,
    height: usize,
) -> Option<GalleryPreview> {
    let mob = gallery_mob_mesh(atlas, entity, time)?;
    render_gallery_mesh(atlas, &mob, yaw_deg, time, width, height, None)
}

fn render_cell(
    mesh: &GpuChunkMesh,
    camera: &Camera,
    atlas: &AtlasImage,
    cell: usize,
    background: [u8; 3],
    time: f32,
    animate: bool,
) -> CellRender {
    let options = RenderOptions {
        background,
        fog_start: 1_000.0,
        fog_end: 2_000.0,
        near: 0.05,
        time,
        animate,
        chunk_settle: 1.0,
        cull_back: false,
        sort_translucent: true,
        underwater: false,
        underwater_fog: [5, 5, 51],
        ambient_particle: [0.0; 4],
        exposure: 1.18,
        lift: 0.13,
    };
    let image = render_gpu_meshes(
        std::slice::from_ref(mesh),
        camera,
        cell,
        cell,
        &options,
        Some(atlas),
    );
    let mut colors = HashSet::new();
    let mut foreground_pixels = 0;
    let mut min_x = cell;
    let mut max_x = 0usize;
    let mut min_y = cell;
    let mut max_y = 0usize;
    for (index, pixel) in image.rgb.as_chunks::<3>().0.iter().enumerate() {
        if *pixel != background {
            foreground_pixels += 1;
            colors.insert(*pixel);
            let x = index % cell;
            let y = index / cell;
            min_x = min_x.min(x);
            max_x = max_x.max(x);
            min_y = min_y.min(y);
            max_y = max_y.max(y);
        }
    }
    CellRender {
        image,
        foreground_pixels,
        distinct_colors: colors.len(),
        min_x,
        max_x,
        min_y,
        max_y,
    }
}

fn atlas_cell_pixels(atlas: &AtlasImage, slot: u32) -> Option<&[u8]> {
    let size = ENTITY_ATLAS_SIZE as usize;
    let width = atlas.width as usize;
    let height = atlas.height as usize;
    let origin_x = (slot as usize % 32) * size;
    let origin_y = ENTITY_ATLAS_BASE_Y as usize + (slot as usize / 32) * size;
    let pixels = atlas.mip_levels.first()?;
    if pixels.len() != width * height * 4 || origin_x + size > width || origin_y + size > height {
        return None;
    }
    Some(pixels)
}

fn cell_alpha_stats(atlas: &AtlasImage, slot: u32) -> (usize, usize) {
    let size = ENTITY_ATLAS_SIZE as usize;
    let width = atlas.width as usize;
    let origin_x = (slot as usize % 32) * size;
    let origin_y = ENTITY_ATLAS_BASE_Y as usize + (slot as usize / 32) * size;
    let Some(pixels) = atlas_cell_pixels(atlas, slot) else {
        return (0, 0);
    };
    let mut semi = 0;
    let mut transparent = 0;
    for y in 0..size {
        let row = (origin_y + y) * width + origin_x;
        for x in 0..size {
            let offset = (row + x) * 4;
            let alpha = pixels[offset + 3];
            if alpha == 0 {
                transparent += 1;
            } else if (16..=240).contains(&alpha) {
                semi += 1;
            }
        }
    }
    (semi, transparent)
}

fn apply_variant(atlas: &mut AtlasImage, slot: u32, pixels: &[u8], tall: bool) -> bool {
    let size = ENTITY_ATLAS_SIZE as usize;
    let width = atlas.width as usize;
    let height = atlas.height as usize;
    let origin_x = (slot as usize % 32) * size;
    let origin_y = ENTITY_ATLAS_BASE_Y as usize + (slot as usize / 32) * size;
    let Some(target) = atlas.mip_levels.first_mut() else {
        return false;
    };
    if pixels.len() != size * size * 4
        || target.len() != width * height * 4
        || origin_x + size > width
        || origin_y + size > height
    {
        return false;
    }
    for y in 0..size {
        let dst = ((origin_y + y) * width + origin_x) * 4;
        let src = y * size * 4;
        target[dst..dst + size * 4].copy_from_slice(&pixels[src..src + size * 4]);
    }
    atlas.entity_mask[slot as usize / 128] |= 1u128 << (slot % 128);
    if tall {
        atlas.entity_tall_mask[slot as usize / 128] |= 1u128 << (slot % 128);
    } else {
        atlas.entity_tall_mask[slot as usize / 128] &= !(1u128 << (slot % 128));
    }
    true
}

fn write_cell(
    sheet: &mut [u8],
    width: usize,
    row: usize,
    column: usize,
    cell: usize,
    pixels: &[u8],
) {
    for y in 0..cell {
        let src = y * cell * 3;
        let dst = ((row * cell + y) * width + column * cell) * 3;
        sheet[dst..dst + cell * 3].copy_from_slice(&pixels[src..src + cell * 3]);
    }
}

fn fill_cell(
    sheet: &mut [u8],
    width: usize,
    row: usize,
    column: usize,
    cell: usize,
    color: [u8; 3],
) {
    for y in 0..cell {
        for x in 0..cell {
            let dst = ((row * cell + y) * width + column * cell + x) * 3;
            sheet[dst..dst + 3].copy_from_slice(&color);
        }
    }
}

fn cell_background(row: usize, column: usize) -> [u8; 3] {
    if (row + column).is_multiple_of(2) {
        [116, 122, 134]
    } else {
        [132, 138, 150]
    }
}

pub fn is_pose_kind(kind: &str) -> bool {
    matches!(
        kind,
        "slime"
            | "ghast"
            | "phantom"
            | "allay"
            | "vex"
            | "squid"
            | "glow_squid"
            | "cow"
            | "pig"
            | "sheep"
            | "chicken"
            | "horse"
            | "wolf"
            | "cat"
            | "fox"
            | "polar_bear"
            | "panda"
            | "goat"
            | "camel"
            | "armadillo"
            | "hoglin"
            | "ravager"
            | "sniffer"
            | "blaze"
            | "guardian"
            | "ender_dragon"
            | "bat"
            | "cod"
            | "salmon"
            | "tropical_fish"
            | "pufferfish"
            | "spider"
            | "enderman"
            | "warden"
            | "wither"
            | "creeper"
            | "villager"
            | "wandering_trader"
            | "pillager"
            | "vindicator"
            | "evoker"
            | "witch"
            | "shulker"
            | "piglin"
            | "zombie_villager"
            | "player"
            | "zombie"
            | "husk"
            | "drowned"
            | "skeleton"
            | "stray"
            | "wither_skeleton"
    ) || kind.starts_with("villager_")
}

fn gallery_variant_slot(kind: &str) -> Option<u32> {
    entity_slot(kind).or_else(|| match kind {
        "cave_spider" => entity_slot("spider"),
        "illusioner" => entity_slot("evoker"),
        "armor_stand" => entity_slot("player"),
        "zombified_piglin" | "piglin_brute" => entity_slot("piglin"),
        "zoglin" => entity_slot("hoglin"),
        "zombie_nautilus" | "zombie_nautilus_coral" => entity_slot("nautilus"),
        "giant" => entity_slot("zombie"),
        _ => None,
    })
}

pub fn render_entity_gallery(
    atlas: &AtlasImage,
    variants: &[EntityVariantTexture],
    cell_size: usize,
) -> EntityGallery {
    let cell = cell_size.max(32);
    let columns = GALLERY_COLUMNS;
    let kinds: Vec<(usize, &str)> = ENTITY_KINDS
        .iter()
        .enumerate()
        .filter(|(_, kind)| !matches!(**kind, "item" | "falling_block"))
        .map(|(index, kind)| (index, *kind))
        .collect();
    let total = kinds.len() + variants.len();
    let rows = total.div_ceil(columns);
    let width = columns * cell;
    let height = rows * cell;
    let mut sheet = vec![0u8; width * height * 3];
    let mapping = atlas.mapping();
    let mut entries = Vec::with_capacity(kinds.len());
    let mut variant_entries = Vec::with_capacity(variants.len());
    let mut base_renders: Vec<Option<Vec<u8>>> = vec![None; ENTITY_KINDS.len()];
    for (index, (slot, kind)) in kinds.iter().enumerate() {
        let slot = *slot as u32;
        let row = index / columns;
        let column = index % columns;
        let background = cell_background(row, column);
        let mut flags = Vec::new();
        let version = None;
        let mut parts = entity_model::model(slot, mapping.has_tall_entity(slot), version);
        let (bounds_min, bounds_max) = match &parts {
            Some(parts) if !parts.is_empty() => model_bounds(parts),
            _ => {
                flags.push("missing model");
                ([0.0; 3], [0.0; 3])
            }
        };
        if let Some(parts) = &parts {
            let uv_ok = parts.iter().all(|part| {
                part.uv.iter().all(|rect| {
                    rect.iter()
                        .all(|value| value.is_finite() && (0.0..=1.0).contains(value))
                })
            });
            if !uv_ok {
                flags.push("uv out of bounds");
            }
            let uv_area_ok = parts.iter().all(|part| {
                part.uv
                    .iter()
                    .all(|rect| rect[2] > rect[0] && rect[3] > rect[1])
            });
            if !uv_area_ok {
                flags.push("uv zero area");
            }
            let bounds_ok = parts
                .iter()
                .all(|part| (0..3).all(|axis| part.min[axis] < part.max[axis]));
            if !bounds_ok {
                flags.push("invalid bounds");
            }
        }
        if !mapping.has_entity(slot) {
            flags.push("missing texture");
        }
        let (semi_alpha_pixels, transparent_pixels) = cell_alpha_stats(atlas, slot);
        if semi_alpha_pixels > 1
            && matches!(*kind, "allay" | "vex" | "sulfur_cube")
            && let Some(parts) = parts.as_mut()
        {
            for part in parts {
                part.translucent = true;
            }
        }
        let mut coverage = 0.0;
        let mut foreground_pixels = 0;
        let mut distinct_colors = 0;
        let mut rendered_aspect = 1.0;
        let mut expected = 1.0;
        let mut animated_pixels = 0;
        let mut opaque_triangles = 0;
        let mut translucent_triangles = 0;
        let mut background_blended_pixels = 0;
        let mut translucent_sort_stable = true;
        let mut blend_inconsistent_pixels = 0;
        let mut cutout_background_pixels = 0;
        let mut pose_frames = 0;
        if parts.is_some() && mapping.has_entity(slot) {
            let mesh = entity_mesh(mapping, kind, 8.5, 8.5, 0, version);
            let camera = entity_camera(bounds_min, bounds_max, kind);
            expected = expected_aspect(&camera, &mesh, cell);
            let first = render_cell(&mesh, &camera, atlas, cell, background, 0.0, false);
            let second = render_cell(
                &mesh,
                &camera,
                atlas,
                cell,
                background,
                GALLERY_ANIMATION_TIME,
                true,
            );
            animated_pixels = first
                .image
                .rgb
                .as_chunks::<3>()
                .0
                .iter()
                .zip(second.image.rgb.as_chunks::<3>().0.iter())
                .filter(|(left, right)| left != right)
                .count();
            opaque_triangles = first.image.opaque_triangles;
            translucent_triangles = first.image.translucent_triangles;
            foreground_pixels = first.foreground_pixels;
            distinct_colors = first.distinct_colors;
            coverage = foreground_pixels as f32 / (cell * cell) as f32;
            if first.max_x > first.min_x && first.max_y > first.min_y {
                rendered_aspect =
                    (first.max_x - first.min_x + 1) as f32 / (first.max_y - first.min_y + 1) as f32;
            }
            if opaque_triangles + translucent_triangles == 0
                || foreground_pixels < cell * cell / 200
            {
                flags.push("empty render");
            } else if distinct_colors <= 2 {
                flags.push("flat render");
            }
            if first.max_x > first.min_x
                && first.max_y > first.min_y
                && (rendered_aspect / expected).max(expected / rendered_aspect) > 2.0
            {
                flags.push("wrong aspect");
            }
            if animated_pixels == 0 {
                flags.push("no animation");
            }
            if semi_alpha_pixels > 1 && translucent_triangles == 0 {
                flags.push("alpha rendered opaque");
            }
            if semi_alpha_pixels == 0 && translucent_triangles > 0 {
                flags.push("unexpected translucency");
            }
            let mut alternate: Option<CellRender> = None;
            if translucent_triangles > 0 {
                let alt = render_cell(&mesh, &camera, atlas, cell, [200, 40, 200], 0.0, false);
                background_blended_pixels = first
                    .image
                    .rgb
                    .as_chunks::<3>()
                    .0
                    .iter()
                    .zip(alt.image.rgb.as_chunks::<3>().0.iter())
                    .filter(|(left, right)| left != right)
                    .count();
                if background_blended_pixels == 0 {
                    flags.push("translucent not blended");
                }
                let reversed_mesh = reverse_translucent(&mesh);
                let reversed =
                    render_cell(&reversed_mesh, &camera, atlas, cell, background, 0.0, false);
                translucent_sort_stable = reversed.image.rgb == first.image.rgb;
                if !translucent_sort_stable {
                    flags.push("translucent sort order");
                }
                let black = render_cell(&mesh, &camera, atlas, cell, [0, 0, 0], 0.0, false);
                let white = render_cell(&mesh, &camera, atlas, cell, [255, 255, 255], 0.0, false);
                for (dark, light) in black
                    .image
                    .rgb
                    .as_chunks::<3>()
                    .0
                    .iter()
                    .zip(white.image.rgb.as_chunks::<3>().0.iter())
                {
                    if dark == light {
                        continue;
                    }
                    let dr = light[0].abs_diff(dark[0]);
                    let dg = light[1].abs_diff(dark[1]);
                    let db = light[2].abs_diff(dark[2]);
                    let spread = dr.max(dg).max(db) - dr.min(dg).min(db);
                    if spread > 2 {
                        blend_inconsistent_pixels += 1;
                    }
                }
                if blend_inconsistent_pixels > 0 {
                    flags.push("translucent blend inconsistent");
                }
                alternate = Some(alt);
            }
            if matches!(*kind, "ghast" | "phantom") {
                let alt = alternate.unwrap_or_else(|| {
                    render_cell(&mesh, &camera, atlas, cell, [200, 40, 200], 0.0, false)
                });
                cutout_background_pixels = first
                    .image
                    .rgb
                    .as_chunks::<3>()
                    .0
                    .iter()
                    .zip(alt.image.rgb.as_chunks::<3>().0.iter())
                    .filter(|(left, right)| **left == background && **right == [200, 40, 200])
                    .count();
            }
            if matches!(*kind, "ghast" | "phantom" | "slime") && transparent_pixels == 0 {
                flags.push("no alpha cutout");
            }
            if matches!(*kind, "ghast" | "phantom")
                && cutout_background_pixels == 0
                && !flags.contains(&"no alpha cutout")
            {
                flags.push("no alpha cutout");
            }
            if is_pose_kind(kind) {
                let mut frames: Vec<Vec<u8>> = Vec::new();
                for time in [0.0, 0.65, 1.3, 2.1] {
                    let frame = render_cell(&mesh, &camera, atlas, cell, background, time, true);
                    if !frames.iter().any(|existing| existing == &frame.image.rgb) {
                        frames.push(frame.image.rgb);
                    }
                }
                pose_frames = frames.len();
                if pose_frames < 3 {
                    flags.push("pose animation missing");
                }
            }
            base_renders[index] = Some(first.image.rgb.clone());
            let sheet_frame = if std::env::var_os("MCSEEDR_GALLERY_ANIM").is_some() {
                &second.image.rgb
            } else {
                &first.image.rgb
            };
            write_cell(&mut sheet, width, row, column, cell, sheet_frame);
        } else {
            fill_cell(&mut sheet, width, row, column, cell, background);
        }
        entries.push(EntityGalleryEntry {
            slot,
            kind,
            row,
            column,
            bounds_min,
            bounds_max,
            coverage,
            foreground_pixels,
            distinct_colors,
            rendered_aspect,
            expected_aspect: expected,
            animated_pixels,
            opaque_triangles,
            translucent_triangles,
            semi_alpha_pixels,
            transparent_pixels,
            background_blended_pixels,
            translucent_sort_stable,
            blend_inconsistent_pixels,
            cutout_background_pixels,
            pose_frames,
            animation_class: entity_model::animation_class(kind).name(),
            animation_source: entity_model::animation_class(kind).jar_source(),
            flags,
        });
    }
    for (variant_index, variant) in variants.iter().enumerate() {
        let index = kinds.len() + variant_index;
        let row = index / columns;
        let column = index % columns;
        let background = cell_background(row, column);
        let mut flags = Vec::new();
        let slot = gallery_variant_slot(&variant.kind);
        let mut foreground_pixels = 0;
        let mut distinct_colors = 0;
        let mut differs_from_base = false;
        let mut rendered_differs_from_base = false;
        if variant.pixels.len() != ENTITY_ATLAS_SIZE as usize * ENTITY_ATLAS_SIZE as usize * 4 {
            flags.push("missing variant texture");
        } else if let Some(slot) = slot {
            let base_pixels = atlas_cell_pixels(atlas, slot);
            let size = ENTITY_ATLAS_SIZE as usize;
            let width_px = atlas.width as usize;
            let origin_x = (slot as usize % 32) * size;
            let origin_y = ENTITY_ATLAS_BASE_Y as usize + (slot as usize / 32) * size;
            if let Some(base_pixels) = base_pixels {
                for y in 0..size {
                    let row_offset = (origin_y + y) * width_px + origin_x;
                    for x in 0..size {
                        let base_offset = (row_offset + x) * 4;
                        let variant_offset = (y * size + x) * 4;
                        if base_pixels[base_offset..base_offset + 4]
                            != variant.pixels[variant_offset..variant_offset + 4]
                        {
                            differs_from_base = true;
                        }
                    }
                }
            }
            let mut variant_atlas = atlas.clone();
            if apply_variant(&mut variant_atlas, slot, &variant.pixels, variant.tall) {
                let variant_code = if variant.label.starts_with("tropical_fish:b") {
                    1
                } else {
                    0
                };
                let model_kind = variant.model.as_deref().unwrap_or(variant.kind.as_str());
                let parts = crate::extracted_models::parts(model_kind).or_else(|| {
                    entity_model::variant_model(slot, variant.tall, variant_code, None)
                });
                if let Some(parts) = parts.filter(|parts| !parts.is_empty()) {
                    let mut layer_parts: Vec<(String, Vec<entity_model::TexturedPart>, u32)> =
                        vec![(model_kind.to_string(), parts.clone(), slot)];
                    let mut overlays_ok = true;
                    for (overlay_slot, overlay_pixels) in &variant.overlays {
                        if overlay_slot != &118 {
                            overlays_ok = false;
                            break;
                        }
                        if !apply_variant(
                            &mut variant_atlas,
                            *overlay_slot,
                            overlay_pixels,
                            variant.tall,
                        ) {
                            overlays_ok = false;
                            break;
                        }
                        if let Some(wool) = entity_model::overlay_model("sheep_wool", None) {
                            layer_parts.push(("sheep".to_string(), wool, *overlay_slot));
                        }
                    }
                    if !overlays_ok {
                        flags.push("missing overlay");
                        fill_cell(&mut sheet, width, row, column, cell, background);
                    } else {
                        let variant_mapping = variant_atlas.mapping();
                        let layers: Vec<GalleryEntityLayer<'_>> = layer_parts
                            .iter()
                            .map(|(kind, parts, layer_slot)| GalleryEntityLayer {
                                kind,
                                parts,
                                slot: *layer_slot,
                                tint: [255, 255, 255],
                            })
                            .collect();
                        let mesh =
                            gallery_entity_mesh(variant_mapping, &variant.kind, 8.5, 8.5, &layers);
                        let (bounds_min, bounds_max) = model_bounds(&parts);
                        let camera = entity_camera(bounds_min, bounds_max, &variant.kind);
                        let expected = expected_aspect(&camera, &mesh, cell);
                        let rendered = render_cell(
                            &mesh,
                            &camera,
                            &variant_atlas,
                            cell,
                            background,
                            0.0,
                            false,
                        );
                        foreground_pixels = rendered.foreground_pixels;
                        distinct_colors = rendered.distinct_colors;
                        let opaque_triangles = rendered.image.opaque_triangles;
                        let translucent_triangles = rendered.image.translucent_triangles;
                        if opaque_triangles + translucent_triangles == 0
                            || foreground_pixels < cell * cell / 200
                        {
                            flags.push("empty render");
                        } else if distinct_colors <= 2 {
                            flags.push("flat render");
                        }
                        if rendered.max_x > rendered.min_x
                            && rendered.max_y > rendered.min_y
                            && (rendered_aspect_value(&rendered) / expected)
                                .max(expected / rendered_aspect_value(&rendered))
                                > 2.0
                        {
                            flags.push("wrong aspect");
                        }
                        if let Some(base) = base_renders
                            .get(slot as usize)
                            .and_then(|value| value.as_ref())
                        {
                            let base_bg =
                                cell_background(slot as usize / columns, slot as usize % columns);
                            rendered_differs_from_base = base
                                .as_chunks::<3>()
                                .0
                                .iter()
                                .zip(rendered.image.rgb.as_chunks::<3>().0.iter())
                                .any(|(base_pixel, rendered_pixel)| {
                                    base_pixel != rendered_pixel
                                        && !(*base_pixel == base_bg
                                            && *rendered_pixel == background)
                                });
                        }
                        write_cell(&mut sheet, width, row, column, cell, &rendered.image.rgb);
                    }
                } else {
                    flags.push("missing model");
                    fill_cell(&mut sheet, width, row, column, cell, background);
                }
            } else {
                flags.push("missing variant texture");
                fill_cell(&mut sheet, width, row, column, cell, background);
            }
        } else {
            flags.push("missing model");
            fill_cell(&mut sheet, width, row, column, cell, background);
        }
        if differs_from_base && !rendered_differs_from_base {
            flags.push("variant not visible");
        }
        variant_entries.push(EntityVariantEntry {
            kind: variant.kind.clone(),
            label: variant.label.clone(),
            row,
            column,
            foreground_pixels,
            distinct_colors,
            differs_from_base,
            rendered_differs_from_base,
            flags,
        });
    }
    EntityGallery {
        width,
        height,
        cell_size: cell,
        columns,
        rows,
        rgb: sheet,
        entries,
        variants: variant_entries,
    }
}

fn rendered_aspect_value(rendered: &CellRender) -> f32 {
    if rendered.max_x > rendered.min_x && rendered.max_y > rendered.min_y {
        (rendered.max_x - rendered.min_x + 1) as f32 / (rendered.max_y - rendered.min_y + 1) as f32
    } else {
        1.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn test_atlas() -> AtlasImage {
        let width = 2048u32;
        let height = 2048u32;
        let mut pixels = vec![0u8; (width * height * 4) as usize];
        for y in 0..height as usize {
            for x in 0..width as usize {
                let index = (y * width as usize + x) * 4;
                pixels[index] = (x % 251) as u8;
                pixels[index + 1] = (y % 241) as u8;
                pixels[index + 2] = ((x + y) % 239) as u8;
                pixels[index + 3] = 255;
            }
        }
        let size = ENTITY_ATLAS_SIZE as usize;
        for slot in [14u32, 60, 61] {
            let origin_x = (slot as usize % 32) * size;
            let origin_y = ENTITY_ATLAS_BASE_Y as usize + (slot as usize / 32) * size;
            for y in 0..size {
                for x in 0..size {
                    let offset = ((origin_y + y) * width as usize + origin_x + x) * 4;
                    pixels[offset + 3] = if (x + y) % 3 == 0 { 180 } else { 255 };
                }
            }
        }
        for slot in [42u32, 48] {
            let origin_x = (slot as usize % 32) * size;
            let origin_y = ENTITY_ATLAS_BASE_Y as usize + (slot as usize / 32) * size;
            for y in 0..size {
                for x in 0..size {
                    let offset = ((origin_y + y) * width as usize + origin_x + x) * 4;
                    pixels[offset + 3] = if (x + y) % 5 == 0 { 0 } else { 255 };
                }
            }
        }
        AtlasImage {
            id: 1,
            width,
            height,
            tile_size: 16,
            cell_size: 24,
            tile_cols: 64,
            pad: 4,
            tile_count: 0,
            white_uv: [0.01, 0.01],
            source: "test".to_string(),
            texture_count: 0,
            mip_levels: vec![pixels],
            entity_mask: [(1u128 << ENTITY_KINDS.len()) - 1, 0, 0, 0],
            animations: Vec::new(),
            layer_tiles: [0; 4],
            entity_tall_mask: [
                (1u128 << 15) | (1u128 << 18) | (1u128 << 42) | (1u128 << 69),
                0,
                0,
                0,
            ],
            equipment_mask: 0,
            end_sky: None,
            fx: None,
            clouds: None,
            celestial: None,
        }
    }

    fn variant_pixels(seed: u8) -> Vec<u8> {
        let size = ENTITY_ATLAS_SIZE as usize;
        let mut pixels = vec![0u8; size * size * 4];
        for y in 0..size {
            for x in 0..size {
                let offset = (y * size + x) * 4;
                if (x / 4 + y / 4 + seed as usize).is_multiple_of(2) {
                    pixels[offset] = seed.wrapping_mul(3).wrapping_add(80);
                    pixels[offset + 1] = seed.wrapping_mul(5).wrapping_add(60);
                    pixels[offset + 2] = seed.wrapping_mul(7).wrapping_add(40);
                    pixels[offset + 3] = 255;
                }
            }
        }
        pixels
    }

    #[test]
    fn gallery_renders_every_entity_kind() {
        let atlas = test_atlas();
        let gallery = render_entity_gallery(&atlas, &[], 64);
        assert_eq!(gallery.entries.len(), ENTITY_KINDS.len() - 2);
        assert!(gallery.variants.is_empty());
        assert_eq!(gallery.columns, GALLERY_COLUMNS);
        assert_eq!(gallery.width, GALLERY_COLUMNS * 64);
        assert_eq!(gallery.height, gallery.rows * 64);
        assert_eq!(gallery.rgb.len(), gallery.width * gallery.height * 3);
        for entry in &gallery.entries {
            assert!(
                !entry.flags.contains(&"missing model"),
                "{} missing model",
                entry.kind
            );
            assert!(
                !entry.flags.contains(&"missing texture"),
                "{} missing texture",
                entry.kind
            );
            assert!(
                !entry.flags.contains(&"uv out of bounds"),
                "{} uv out of bounds",
                entry.kind
            );
            assert!(
                !entry.flags.contains(&"empty render"),
                "{} empty render",
                entry.kind
            );
            assert!(
                !entry.flags.contains(&"no animation"),
                "{} no animation",
                entry.kind
            );
        }
        for kind in [
            "slime",
            "ghast",
            "blaze",
            "guardian",
            "phantom",
            "cod",
            "salmon",
            "tropical_fish",
            "pufferfish",
        ] {
            let entry = gallery
                .entries
                .iter()
                .find(|entry| entry.kind == kind)
                .expect("entity kind");
            assert!(entry.animated_pixels > 0, "{kind} did not animate");
        }
        let slime = gallery
            .entries
            .iter()
            .find(|entry| entry.kind == "slime")
            .expect("slime");
        assert!(slime.semi_alpha_pixels > 0);
        assert!(slime.translucent_triangles > 0);
        assert!(slime.background_blended_pixels > 0);
        assert!(slime.translucent_sort_stable);
        assert_eq!(slime.blend_inconsistent_pixels, 0);
        assert!(slime.pose_frames >= 3);
        assert!(!slime.flags.contains(&"alpha rendered opaque"));
        assert!(!slime.flags.contains(&"translucent sort order"));
        assert!(!slime.flags.contains(&"translucent blend inconsistent"));
        let ghast = gallery
            .entries
            .iter()
            .find(|entry| entry.kind == "ghast")
            .expect("ghast");
        assert_eq!(ghast.translucent_triangles, 0);
        assert!(ghast.cutout_background_pixels > 0);
        assert!(ghast.pose_frames >= 3);
        assert!(!ghast.flags.contains(&"no alpha cutout"));
        assert!(!ghast.flags.contains(&"pose animation missing"));
        let phantom = gallery
            .entries
            .iter()
            .find(|entry| entry.kind == "phantom")
            .expect("phantom");
        assert_eq!(phantom.translucent_triangles, 0);
        assert!(phantom.cutout_background_pixels > 0);
        assert!(phantom.pose_frames >= 3);
        assert!(!phantom.flags.contains(&"no alpha cutout"));
        assert!(!phantom.flags.contains(&"pose animation missing"));
        for kind in [
            "allay",
            "vex",
            "squid",
            "glow_squid",
            "spider",
            "enderman",
            "warden",
            "wither",
            "creeper",
            "villager",
            "wandering_trader",
            "pillager",
            "vindicator",
            "evoker",
            "witch",
            "shulker",
            "piglin",
            "zombie_villager",
            "villager_armorer",
            "cow",
            "pig",
            "sheep",
            "chicken",
            "horse",
            "wolf",
            "cat",
            "fox",
            "polar_bear",
            "panda",
            "goat",
            "camel",
            "armadillo",
            "hoglin",
            "ravager",
            "sniffer",
            "blaze",
            "guardian",
            "ender_dragon",
            "bat",
            "cod",
            "salmon",
            "tropical_fish",
            "pufferfish",
        ] {
            let entry = gallery
                .entries
                .iter()
                .find(|entry| entry.kind == kind)
                .expect("pose kind");
            assert!(entry.pose_frames >= 3, "{kind} pose frames");
            assert!(!entry.flags.contains(&"pose animation missing"), "{kind}");
        }
    }

    #[test]
    fn gallery_renders_variants() {
        let atlas = test_atlas();
        let variants = vec![
            EntityVariantTexture {
                kind: "rabbit".to_string(),
                label: "rabbit:white".to_string(),
                pixels: variant_pixels(2),
                tall: true,
                model: None,
                overlays: Vec::new(),
            },
            EntityVariantTexture {
                kind: "tropical_fish".to_string(),
                label: "tropical_fish:b_pattern_1".to_string(),
                pixels: variant_pixels(3),
                tall: false,
                model: None,
                overlays: Vec::new(),
            },
            EntityVariantTexture {
                kind: "villager".to_string(),
                label: "villager:farmer".to_string(),
                pixels: variant_pixels(4),
                tall: false,
                model: None,
                overlays: Vec::new(),
            },
            EntityVariantTexture {
                kind: "rabbit".to_string(),
                label: "rabbit:missing".to_string(),
                pixels: Vec::new(),
                tall: false,
                model: None,
                overlays: Vec::new(),
            },
        ];
        let gallery = render_entity_gallery(&atlas, &variants, 64);
        assert_eq!(gallery.entries.len(), ENTITY_KINDS.len() - 2);
        assert_eq!(gallery.variants.len(), variants.len());
        assert_eq!(gallery.height, gallery.rows * 64);
        for variant in gallery.variants.iter().take(3) {
            assert!(variant.flags.is_empty(), "{:?}", variant.flags);
            assert!(variant.foreground_pixels > 0, "{}", variant.label);
            assert!(variant.distinct_colors > 2, "{}", variant.label);
            assert!(
                variant.rendered_differs_from_base,
                "{} rendered like base",
                variant.label
            );
        }
        assert!(
            gallery.variants[3]
                .flags
                .contains(&"missing variant texture")
        );
    }
}
