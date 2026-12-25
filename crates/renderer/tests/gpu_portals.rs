use mcseedr_core::{
    AtlasImage, BlockModel, DetailTexture, SimpleEntity, VoxelBlock, VoxelFluid, VoxelSource,
};
use mcseedr_java::BlockTextures;
use mcseedr_renderer::{
    Camera, FrameGlobals, GpuChunkMesh, GpuMesh, GpuMeshOptions, LightingMode, RenderChunk, Vertex,
    VoxelRenderer, mesh_gpu_chunk, view_projection_matrix,
};
use std::path::PathBuf;
use std::sync::Arc;

struct Gpu {
    device: wgpu::Device,
    queue: wgpu::Queue,
}

fn gpu() -> Gpu {
    let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle());
    let adapter =
        pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions::default()))
            .or_else(|_| {
                pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
                    force_fallback_adapter: true,
                    ..Default::default()
                }))
            })
            .expect("no wgpu adapter for portal tests");
    let (device, queue) =
        pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor::default()))
            .expect("wgpu device for portal tests");
    Gpu { device, queue }
}

fn globals(camera: &Camera, size: [u32; 2], time: f32, dimension: f32) -> FrameGlobals {
    let anchor = [
        camera.eye[0].floor(),
        camera.eye[1].floor(),
        camera.eye[2].floor(),
    ];
    let eye_rel = [
        (camera.eye[0] - anchor[0]) as f32,
        (camera.eye[1] - anchor[1]) as f32,
        (camera.eye[2] - anchor[2]) as f32,
    ];
    let target_rel = [
        (camera.target[0] - anchor[0]) as f32,
        (camera.target[1] - anchor[1]) as f32,
        (camera.target[2] - anchor[2]) as f32,
    ];
    let aspect = size[0] as f32 / size[1] as f32;
    let view_proj =
        view_projection_matrix(eye_rel, target_rel, camera.fov_y_deg, aspect, 0.08, 1024.0);
    let basis = camera.basis().unwrap();
    let forward = [
        basis.forward[0] as f32,
        basis.forward[1] as f32,
        basis.forward[2] as f32,
    ];
    let right = [
        basis.right[0] as f32,
        basis.right[1] as f32,
        basis.right[2] as f32,
    ];
    let up = [basis.up[0] as f32, basis.up[1] as f32, basis.up[2] as f32];
    FrameGlobals {
        view_proj,
        anchor,
        eye: camera.eye,
        fog_color: [0.0, 0.0, 0.0],
        ambient_particle: [0.0; 4],
        sky_top: [0.0, 0.0, 0.0],
        sky_bottom: [0.0, 0.0, 0.0],
        sky_fog_end: 512.0,
        fog_start: 100000.0,
        fog_end: 200000.0,
        time,
        animate: true,
        chunk_animation: false,
        underwater: false,
        water_tint: [0.247, 0.463, 0.894],
        water_fog_color: [0.02, 0.02, 0.2],
        water_clock: 0.0,
        camera_forward: forward,
        camera_right: right,
        camera_up: up,
        tan_half_fov: (camera.fov_y_deg.to_radians() * 0.5).tan() as f32,
        aspect,
        time_of_day: 0.5,
        weather: false,
        weather_snow: false,
        dimension_id: dimension,
        cloud_height: 192.0,
        sun_tile: 0.0,
        moon_tile: 0.0,
        end_sky_tile: 0.0,
        weather_tile: 0.0,
        cloud_tile: 0.0,
        layer_tiles: [0.0; 4],
        dark_disc: false,
        end_flash_tile: 0.0,
        end_flash_intensity: 0.0,
        end_flash_x: 0.0,
        end_flash_y: 0.0,
        sunrise_color: [0.0; 4],
        cloud_color: [0.0; 3],
        cloud_alpha: 0.0,
        star_angle: 0.0,
        star_brightness: 0.0,
        sky_light_factor: 1.0,
        sky_light_level: 1.0,
        sky_light_color: [1.0, 1.0, 1.0],
        moon_phase: 0.0,
        sun_angle: 0.0,
        moon_angle: 0.0,
        cloud_speed: 0.0,
        cloud_cell: 12.0,
        cloud_thickness: 4.0,
        ortho: false,
        visual_effects: false,
        bloom: false,
        shadows: false,
        ssao: false,
        reflections: false,
        water: mcseedr_renderer::WaterParams::default(),
        raymarch: false,
    }
}

fn render(
    gpu: &Gpu,
    chunks: &[RenderChunk],
    atlas: &AtlasImage,
    camera: &Camera,
    frame: &FrameGlobals,
    size: [u32; 2],
) -> Vec<u8> {
    let mut renderer =
        VoxelRenderer::new(&gpu.device, &gpu.queue, wgpu::TextureFormat::Rgba8UnormSrgb);
    let mut encoder = gpu
        .device
        .create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
    renderer.render(
        &gpu.device,
        &gpu.queue,
        &mut encoder,
        size,
        frame,
        chunks,
        None,
        atlas.id,
        Some(atlas),
        camera,
    );
    let (buffer, scene_size, bytes_per_row, bgra, _srgb) = renderer
        .copy_viewport_to_buffer(&gpu.device, &mut encoder)
        .expect("viewport readback");
    gpu.queue.submit(std::iter::once(encoder.finish()));
    let slice = buffer.slice(..);
    let (sender, receiver) = std::sync::mpsc::channel();
    slice.map_async(wgpu::MapMode::Read, move |result| {
        let _ = sender.send(result);
    });
    let _ = gpu.device.poll(wgpu::PollType::wait_indefinitely());
    receiver.recv().expect("map channel").expect("map buffer");
    let data = slice.get_mapped_range().expect("mapped range").to_vec();
    buffer.unmap();
    let mut pixels = Vec::with_capacity((scene_size[0] * scene_size[1] * 4) as usize);
    for y in 0..scene_size[1] {
        let row = &data[(y * bytes_per_row) as usize..((y + 1) * bytes_per_row) as usize];
        for x in 0..scene_size[0] {
            let pixel = &row[(x * 4) as usize..(x * 4 + 4) as usize];
            if bgra {
                pixels.extend_from_slice(&[pixel[2], pixel[1], pixel[0], pixel[3]]);
            } else {
                pixels.extend_from_slice(pixel);
            }
        }
    }
    pixels
}

fn pixel(pixels: &[u8], width: u32, x: u32, y: u32) -> [u8; 4] {
    let offset = ((y * width + x) * 4) as usize;
    [
        pixels[offset],
        pixels[offset + 1],
        pixels[offset + 2],
        pixels[offset + 3],
    ]
}

fn vertex(position: [f32; 3], anim: f32, uv: [f32; 2]) -> Vertex {
    Vertex {
        position,
        color: [255, 255, 255, 255],
        uv,
        anim,
        light: 1.0,
        glow: 0.0,
        anim_pivot: [0.0; 3],
        anim_parent: [0.0; 3],

        anim_entity: [0.0; 4],

        anim_params: [0.0; 4],
    }
}

#[test]
fn end_portal_gpu_shader_outputs_animated_portal_pixels() {
    let gpu = gpu();
    let fx = DetailTexture {
        width: 2,
        height: 2,
        rgba: vec![
            255, 0, 0, 255, 0, 255, 0, 255, 0, 0, 255, 255, 255, 255, 0, 255,
        ],
    };
    let end_sky = DetailTexture {
        width: 1,
        height: 1,
        rgba: vec![180, 120, 220, 255],
    };
    let atlas = AtlasImage {
        id: 41,
        width: 2,
        height: 2,
        mip_levels: vec![vec![
            255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255,
        ]],
        tile_size: 1,
        cell_size: 1,
        tile_cols: 64,
        pad: 0,
        tile_count: 1,
        white_uv: [0.25, 0.25],
        source: "test".to_string(),
        texture_count: 1,
        entity_mask: [0; 4],
        entity_tall_mask: [0; 4],
        equipment_mask: 0,
        animations: Vec::new(),
        layer_tiles: [0; 4],
        end_sky: Some(end_sky),
        fx: Some(fx),
        clouds: None,
        celestial: None,
    };
    let quad = GpuMesh {
        vertices: vec![
            vertex([0.0, 0.0, 1.0], 50.0, [0.0, 0.0]),
            vertex([1.0, 0.0, 1.0], 50.0, [1.0, 0.0]),
            vertex([1.0, 1.0, 1.0], 50.0, [1.0, 1.0]),
            vertex([0.0, 1.0, 1.0], 50.0, [0.0, 1.0]),
        ],
        indices: vec![0, 1, 2, 0, 2, 3, 0, 2, 1, 0, 3, 2],
    };
    let mesh = GpuChunkMesh {
        origin: [0.0, 0.0, 0.0],
        bounds_min: [0.0, 0.0, 1.0],
        bounds_max: [1.0, 1.0, 1.0],
        translucent: quad,
        ..GpuChunkMesh::default()
    };
    let chunk = RenderChunk {
        id: 1,
        origin: [0.0, 0.0, 0.0],
        bounds_min: [0.0, 0.0, 1.0],
        bounds_max: [1.0, 1.0, 1.0],
        mesh: Arc::new(mesh),
        fade_in: false,
    };
    let camera = Camera::look_at([0.5, 0.5, 3.0], [0.5, 0.5, 1.0], 55.0);
    let size = [64, 64];
    let first = render(
        &gpu,
        std::slice::from_ref(&chunk),
        &atlas,
        &camera,
        &globals(&camera, size, 0.0, 2.0),
        size,
    );
    let second = render(
        &gpu,
        std::slice::from_ref(&chunk),
        &atlas,
        &camera,
        &globals(&camera, size, 0.7, 2.0),
        size,
    );
    let empty = render(
        &gpu,
        &[],
        &atlas,
        &camera,
        &globals(&camera, size, 0.0, 2.0),
        size,
    );
    let center_a = pixel(&first, size[0], 32, 32);
    let center_b = pixel(&second, size[0], 32, 32);
    let center_empty = pixel(&empty, size[0], 32, 32);
    assert_ne!(center_a, center_empty);
    assert_ne!(center_a, center_b);
    assert!(center_a[2] > 25 || center_a[0] > 25, "{center_a:?}");
    assert!(center_a[3] == 255 && center_empty[3] == 255);
}

struct PortalFixture {
    portal: VoxelBlock,
    wall: VoxelBlock,
    model: BlockModel,
}

impl VoxelSource for PortalFixture {
    fn chunk_origin(&self) -> (i64, i64) {
        (0, 0)
    }

    fn min_y(&self) -> i32 {
        60
    }

    fn height(&self) -> i32 {
        16
    }

    fn voxel(&self, local_x: i32, y: i32, local_z: i32) -> Option<VoxelBlock> {
        match (local_x, y, local_z) {
            (8, 64, 8) => Some(self.portal),
            (8, 64, 10) => Some(self.wall),
            _ => None,
        }
    }

    fn model(&self, id: u16) -> Option<&BlockModel> {
        (id == 1).then_some(&self.model)
    }

    fn entities(&self) -> &[SimpleEntity] {
        &[]
    }
}

fn cached_client_jar() -> Option<PathBuf> {
    std::env::var_os("LOCALAPPDATA")
        .map(|base| {
            PathBuf::from(base)
                .join("MCSEEDR")
                .join("jars")
                .join("26.3")
                .join("client-26.3.jar")
        })
        .filter(|path| path.exists())
}

#[test]
fn nether_portal_real_jar_fixture_stays_translucent() {
    let Some(jar) = cached_client_jar() else {
        eprintln!("skipping nether portal GPU fixture: cached 26.3 client jar not found");
        return;
    };
    let Some(textures) = BlockTextures::load_from_client_jar(&jar) else {
        eprintln!("skipping nether portal GPU fixture: client jar has no textures");
        return;
    };
    let state = textures.appearance_state("nether_portal", &[("axis", "x")]);
    let Some(model) = state.model.clone() else {
        eprintln!("skipping nether portal GPU fixture: nether_portal model missing");
        return;
    };
    let portal = VoxelBlock {
        color: [255, 255, 255],
        air: false,
        opaque: false,
        full_cube: false,
        fluid: VoxelFluid::None,
        face_tiles: [0; 6],
        plant_tile: 0,
        tint: [255, 255, 255],
        top_tint: [255, 255, 255],
        cactus: false,
        model_id: 1,
        waterlogged: false,
        emission: 15,
        fluid_tile: 0,
        layer: 0,
        tint_kind: 0,
    };
    let wall = |color: [u8; 3]| VoxelBlock {
        color,
        air: false,
        opaque: true,
        full_cube: true,
        fluid: VoxelFluid::None,
        face_tiles: [0; 6],
        plant_tile: 0,
        tint: [255, 255, 255],
        top_tint: [255, 255, 255],
        cactus: false,
        model_id: 0,
        waterlogged: false,
        emission: 0,
        fluid_tile: 0,
        layer: 0,
        tint_kind: 0,
    };
    let mapping = textures.atlas.mapping();
    let make_chunk = |wall_color: [u8; 3]| {
        let source = PortalFixture {
            portal,
            wall: wall(wall_color),
            model: model.as_ref().clone(),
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
                model_version: Some("26.3"),
                anim_time: None,
            },
        );
        assert!(mesh.translucent.triangle_count() > 0);
        RenderChunk {
            id: 2,
            origin: [0.0, 0.0, 0.0],
            bounds_min: mesh.bounds_min,
            bounds_max: mesh.bounds_max,
            mesh: Arc::new(mesh),
            fade_in: false,
        }
    };
    let gpu = gpu();
    let camera = Camera::look_at([8.5, 64.5, 4.0], [8.5, 64.5, 8.5], 55.0);
    let size = [64, 64];
    let red = make_chunk([255, 0, 0]);
    let green = make_chunk([0, 255, 0]);
    let red_pixels = render(
        &gpu,
        std::slice::from_ref(&red),
        &textures.atlas,
        &camera,
        &globals(&camera, size, 0.0, 1.0),
        size,
    );
    let green_pixels = render(
        &gpu,
        std::slice::from_ref(&green),
        &textures.atlas,
        &camera,
        &globals(&camera, size, 0.0, 1.0),
        size,
    );
    let red_center = pixel(&red_pixels, size[0], 32, 32);
    let green_center = pixel(&green_pixels, size[0], 32, 32);
    assert_ne!(red_center, green_center);
    assert!(
        red_center[0] > red_center[1] + 20 || green_center[1] > green_center[0] + 20,
        "{red_center:?} {green_center:?}"
    );
}

#[test]
fn ambient_particles_use_jar_biome_colour() {
    let gpu = gpu();
    let atlas = AtlasImage {
        id: 43,
        width: 1,
        height: 1,
        mip_levels: vec![vec![255, 255, 255, 255]],
        tile_size: 1,
        cell_size: 1,
        tile_cols: 64,
        pad: 0,
        tile_count: 1,
        white_uv: [0.5, 0.5],
        source: "test".to_string(),
        texture_count: 1,
        entity_mask: [0; 4],
        entity_tall_mask: [0; 4],
        equipment_mask: 0,
        animations: Vec::new(),
        layer_tiles: [0; 4],
        end_sky: None,
        fx: None,
        clouds: None,
        celestial: None,
    };
    let mut quad = GpuMesh {
        vertices: vec![
            vertex([-2.0, -2.0, 0.0], 0.0, [0.5, 0.5]),
            vertex([6.0, -2.0, 0.0], 0.0, [0.5, 0.5]),
            vertex([6.0, 6.0, 0.0], 0.0, [0.5, 0.5]),
            vertex([-2.0, 6.0, 0.0], 0.0, [0.5, 0.5]),
        ],
        indices: vec![0, 1, 2, 0, 2, 3],
    };
    for v in &mut quad.vertices {
        v.color = [40, 40, 40, 255];
    }
    let mesh = GpuChunkMesh {
        origin: [0.0, 0.0, 0.0],
        bounds_min: [-2.0, -2.0, 0.0],
        bounds_max: [6.0, 6.0, 0.0],
        opaque: quad,
        ..GpuChunkMesh::default()
    };
    let chunk = RenderChunk {
        id: 7,
        origin: [0.0, 0.0, 0.0],
        bounds_min: [-2.0, -2.0, 0.0],
        bounds_max: [6.0, 6.0, 0.0],
        mesh: Arc::new(mesh),
        fade_in: false,
    };
    let wall_camera = Camera::look_at([2.0, 2.0, 4.0], [2.0, 2.0, 0.0], 60.0);
    let enabled = FrameGlobals {
        ambient_particle: [1.0, 0.025, 1.0, 0.0],
        ..globals(&wall_camera, [128, 128], 2.5, 1.0)
    };
    let disabled = FrameGlobals {
        ambient_particle: [0.0; 4],
        ..enabled.clone()
    };
    let with = render(
        &gpu,
        std::slice::from_ref(&chunk),
        &atlas,
        &wall_camera,
        &enabled,
        [128, 128],
    );
    let without = render(
        &gpu,
        std::slice::from_ref(&chunk),
        &atlas,
        &wall_camera,
        &disabled,
        [128, 128],
    );
    let brighter = with
        .as_chunks::<4>()
        .0
        .iter()
        .zip(without.as_chunks::<4>().0.iter())
        .filter(|(left, right)| left[..3] != right[..3] && left[0] > right[0])
        .count();
    assert!(
        brighter > 10,
        "expected crimson particles to tint pixels, got {brighter}"
    );
}

#[test]
fn underwater_fog_uses_fog_color_rgb() {
    let gpu = gpu();
    let atlas = AtlasImage {
        id: 42,
        width: 1,
        height: 1,
        mip_levels: vec![vec![255, 255, 255, 255]],
        tile_size: 1,
        cell_size: 1,
        tile_cols: 64,
        pad: 0,
        tile_count: 1,
        white_uv: [0.5, 0.5],
        source: "test".to_string(),
        texture_count: 1,
        entity_mask: [0; 4],
        entity_tall_mask: [0; 4],
        equipment_mask: 0,
        animations: Vec::new(),
        layer_tiles: [0; 4],
        end_sky: None,
        fx: None,
        clouds: None,
        celestial: None,
    };
    let quad = GpuMesh {
        vertices: vec![
            vertex([0.0, 0.0, 1.0], 0.0, [0.5, 0.5]),
            vertex([1.0, 0.0, 1.0], 0.0, [0.5, 0.5]),
            vertex([1.0, 1.0, 1.0], 0.0, [0.5, 0.5]),
            vertex([0.0, 1.0, 1.0], 0.0, [0.5, 0.5]),
        ],
        indices: vec![0, 1, 2, 0, 2, 3],
    };
    let mesh = GpuChunkMesh {
        origin: [0.0, 0.0, 0.0],
        bounds_min: [0.0, 0.0, 1.0],
        bounds_max: [1.0, 1.0, 1.0],
        opaque: quad,
        ..GpuChunkMesh::default()
    };
    let chunk = RenderChunk {
        id: 3,
        origin: [0.0, 0.0, 0.0],
        bounds_min: [0.0, 0.0, 1.0],
        bounds_max: [1.0, 1.0, 1.0],
        mesh: Arc::new(mesh),
        fade_in: false,
    };
    let camera = Camera::look_at([0.5, 0.5, 3.0], [0.5, 0.5, 1.0], 55.0);
    let size = [64, 64];
    let render_fog = |color: [f32; 3]| {
        let mut frame = globals(&camera, size, 0.0, 0.0);
        frame.underwater = true;
        frame.fog_start = 0.0;
        frame.fog_end = 1.0;
        frame.fog_color = color;
        frame.water_fog_color = color;
        frame.water_tint = color;
        pixel(
            &render(
                &gpu,
                std::slice::from_ref(&chunk),
                &atlas,
                &camera,
                &frame,
                size,
            ),
            size[0],
            32,
            32,
        )
    };
    let red = render_fog([1.0, 0.0, 0.0]);
    let blue = render_fog([0.0, 0.0, 1.0]);
    assert!(
        red[0] > 200 && red[2] < 60 && blue[2] > 200 && blue[0] < 60,
        "{red:?} {blue:?}"
    );
}
