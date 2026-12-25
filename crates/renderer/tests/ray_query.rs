use mcseedr_core::AtlasImage;
use mcseedr_renderer::{
    Camera, FrameGlobals, RAY_QUAD_CUTOUT, RAYMARCH_FLAG_BOX, RAYMARCH_FLAG_BOX_TWO,
    RAYMARCH_FLAG_MODEL, RayBox, RayQuad, RaymarchMaterial, RaymarchWorld, RaymarchWorldBuilder,
    VoxelRenderer, pack_ray_boxes, view_projection_matrix,
};
use std::path::PathBuf;

const SKY_BYTE: u32 = 255;

fn dxc_path() -> String {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../native/dxc/x64/dxcompiler.dll")
        .to_string_lossy()
        .into_owned()
}

fn create_instance(compiler: wgpu::Dx12Compiler) -> wgpu::Instance {
    let mut descriptor = wgpu::InstanceDescriptor::new_without_display_handle();
    descriptor.backend_options.dx12.shader_compiler = compiler;
    wgpu::Instance::new(descriptor)
}

fn request_adapter(instance: &wgpu::Instance) -> Option<wgpu::Adapter> {
    pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions::default()))
        .or_else(|_| {
            pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
                force_fallback_adapter: true,
                ..Default::default()
            }))
        })
        .ok()
}

struct Gpu {
    device: wgpu::Device,
    queue: wgpu::Queue,
}

fn create_gpu(dxc: &str, ray_query: bool) -> Option<(Gpu, bool)> {
    let instance = create_instance(wgpu::Dx12Compiler::DynamicDxc {
        dxc_path: dxc.to_string(),
    });
    let adapter =
        pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions::default()))
            .or_else(|_| {
                pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
                    force_fallback_adapter: true,
                    ..Default::default()
                }))
            })
            .ok()?;
    let supported = adapter
        .features()
        .contains(wgpu::Features::EXPERIMENTAL_RAY_QUERY);
    if ray_query && !supported {
        return None;
    }
    let mut features = wgpu::Features::empty();
    let mut limits = wgpu::Limits::default();
    let mut experimental = wgpu::ExperimentalFeatures::disabled();
    if ray_query {
        features |= wgpu::Features::EXPERIMENTAL_RAY_QUERY;
        experimental = unsafe { wgpu::ExperimentalFeatures::enabled() };
        limits = limits.using_acceleration_structure_values(adapter.limits());
    }
    let (device, queue) = pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor {
        required_features: features,
        required_limits: limits,
        experimental_features: experimental,
        ..Default::default()
    }))
    .ok()?;
    Some((Gpu { device, queue }, supported))
}

fn material(base_color: u32, flags: u32) -> RaymarchMaterial {
    RaymarchMaterial {
        base_color,
        tint: 0xffffff,
        top_tint: 0xffffff,
        flags,
        ..RaymarchMaterial::default()
    }
}

fn test_world() -> RaymarchWorld {
    test_world_with_emitters(true, false)
}

fn test_world_with_emitters(emitters: bool, two_box: bool) -> RaymarchWorld {
    let mut builder = RaymarchWorldBuilder::new(0, 0, 0, 48, 32, 48);
    let stone = builder.intern_material(material(0x7f6f5f, 4 | 8));
    let water = builder.intern_material(material(0x2a4a8a, 1 | 4));
    let lava = builder.intern_material(material(0xd85a1a, 2 | 4 | 8 | (15 << 8)));
    let glow = builder.intern_material(material(0xf0d060, 4 | 8 | (15 << 8)));
    let lava_block = if emitters { lava } else { stone };
    let glow_block = if emitters { glow } else { stone };
    let (box0, box1, box2) = pack_ray_boxes(&[RayBox {
        min: [0.4, 0.0, 0.4],
        max: [0.6, 0.9, 0.6],
    }])
    .unwrap();
    let torch = builder.intern_material(RaymarchMaterial {
        base_color: 0xffc060,
        flags: RAYMARCH_FLAG_BOX | (14 << 8),
        pad0: box0,
        pad1: box1,
        pad2: box2,
        ..RaymarchMaterial::default()
    });
    let sky = |id: u32| id | (SKY_BYTE << 16);
    for x in 0..48 {
        for z in 0..48 {
            for y in 0..=3 {
                builder.put_voxel(x, y, z, sky(stone));
            }
        }
    }
    for x in 20..28 {
        for z in 20..28 {
            builder.put_voxel(x, 3, z, sky(water));
        }
    }
    for y in 4..=11 {
        builder.put_voxel(12, y, 18, sky(stone));
        builder.put_voxel(13, y, 18, sky(stone));
        builder.put_voxel(14, y, 18, sky(stone));
    }
    for y in 4..=7 {
        builder.put_voxel(30, y, 30, sky(stone));
        builder.put_voxel(31, y, 30, sky(stone));
        builder.put_voxel(30, y, 31, sky(stone));
        builder.put_voxel(31, y, 31, sky(stone));
    }
    builder.put_voxel(32, 4, 24, sky(lava_block));
    builder.put_voxel(33, 4, 24, sky(lava_block));
    builder.put_voxel(28, 4, 14, sky(glow_block));
    builder.put_voxel(29, 4, 14, sky(glow_block));
    builder.put_voxel(28, 5, 14, sky(glow_block));
    builder.put_voxel(29, 5, 14, sky(glow_block));
    if emitters {
        builder.put_voxel(26, 4, 20, sky(torch));
        builder.put_voxel(27, 4, 20, sky(torch));
        builder.put_voxel(26, 4, 21, sky(torch));
    }
    if emitters && two_box {
        let (fire0, fire1, fire2) = pack_ray_boxes(&[
            RayBox {
                min: [0.0, 0.0, 0.45],
                max: [1.0, 1.0, 0.55],
            },
            RayBox {
                min: [0.45, 0.0, 0.0],
                max: [0.55, 1.0, 1.0],
            },
        ])
        .unwrap();
        let fire = builder.intern_material(RaymarchMaterial {
            base_color: 0xffa040,
            tint: 0xffffff,
            top_tint: 0xffffff,
            tiles0: 1,
            flags: RAYMARCH_FLAG_BOX | RAYMARCH_FLAG_BOX_TWO | (15 << 8),
            pad0: fire0,
            pad1: fire1,
            pad2: fire2,
            ..RaymarchMaterial::default()
        });
        for (x, z) in [(27, 21), (28, 21), (27, 22), (28, 22)] {
            builder.put_voxel(x, 4, z, sky(fire));
        }
        let model_quads = [
            RayQuad {
                c0: [0.5, 0.0, 0.0, 1.0],
                c1: [0.5, 0.0, 1.0, 1.0],
                c2: [0.5, 1.3, 1.0, 1.0],
                c3: [0.5, 1.3, 0.0, 1.0],
                uv0: [0.0, 0.0, 1.0, 0.0],
                uv1: [1.0, 1.0, 0.0, 1.0],
                tile: 1,
                tint: 0xffffff,
                shade: 1.0,
                qflags: RAY_QUAD_CUTOUT,
            },
            RayQuad {
                c0: [0.0, 0.0, 0.5, 1.0],
                c1: [1.0, 0.0, 0.5, 1.0],
                c2: [1.0, 1.3, 0.5, 1.0],
                c3: [0.0, 1.3, 0.5, 1.0],
                uv0: [0.0, 0.0, 1.0, 0.0],
                uv1: [1.0, 1.0, 0.0, 1.0],
                tile: 1,
                tint: 0xffffff,
                shade: 0.9,
                qflags: RAY_QUAD_CUTOUT,
            },
        ];
        let (geom_offset, geom_count) = builder.add_quads(&model_quads);
        let model_fire = builder.intern_material(RaymarchMaterial {
            base_color: 0xffa040,
            tint: 0xffffff,
            top_tint: 0xffffff,
            flags: RAYMARCH_FLAG_MODEL | (15 << 8),
            geom_offset,
            geom_count,
            ..RaymarchMaterial::default()
        });
        builder.put_voxel(25, 4, 22, sky(model_fire));
    }
    builder.finish()
}

fn frame_globals(
    camera: &Camera,
    size: [u32; 2],
    sun_angle: f32,
    moon_angle: f32,
    night: bool,
) -> FrameGlobals {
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
    FrameGlobals {
        view_proj,
        anchor,
        eye: camera.eye,
        fog_color: [0.0, 0.0, 0.0],
        ambient_particle: [0.0; 4],
        sky_top: [0.2, 0.35, 0.7],
        sky_bottom: [0.5, 0.6, 0.8],
        sky_fog_end: 512.0,
        fog_start: 100000.0,
        fog_end: 200000.0,
        time: 0.0,
        animate: false,
        chunk_animation: false,
        underwater: false,
        water_tint: [0.247, 0.463, 0.894],
        water_fog_color: [0.02, 0.02, 0.2],
        water_clock: 0.0,
        camera_forward: [
            basis.forward[0] as f32,
            basis.forward[1] as f32,
            basis.forward[2] as f32,
        ],
        camera_right: [
            basis.right[0] as f32,
            basis.right[1] as f32,
            basis.right[2] as f32,
        ],
        camera_up: [basis.up[0] as f32, basis.up[1] as f32, basis.up[2] as f32],
        tan_half_fov: (camera.fov_y_deg.to_radians() * 0.5).tan() as f32,
        aspect,
        time_of_day: 0.5,
        weather: false,
        weather_snow: false,
        dimension_id: 0.0,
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
        sky_light_factor: if night { 0.0 } else { 1.0 },
        sky_light_level: if night { 0.3 } else { 1.0 },
        sky_light_color: if night {
            [0.55, 0.65, 1.0]
        } else {
            [1.0, 1.0, 1.0]
        },
        moon_phase: 0.0,
        sun_angle,
        moon_angle,
        cloud_speed: 0.0,
        cloud_cell: 12.0,
        cloud_thickness: 4.0,
        ortho: false,
        visual_effects: true,
        bloom: false,
        shadows: true,
        ssao: false,
        reflections: false,
        water: mcseedr_renderer::WaterParams::default(),
        raymarch: true,
    }
}

fn render_frame(
    gpu: &Gpu,
    renderer: &mut VoxelRenderer,
    world: Option<&RaymarchWorld>,
    camera: &Camera,
    frame: &FrameGlobals,
    size: [u32; 2],
) -> Vec<u8> {
    render_frame_atlas(gpu, renderer, world, camera, frame, size, 0, None)
}

#[allow(clippy::too_many_arguments)]
fn render_frame_atlas(
    gpu: &Gpu,
    renderer: &mut VoxelRenderer,
    world: Option<&RaymarchWorld>,
    camera: &Camera,
    frame: &FrameGlobals,
    size: [u32; 2],
    atlas_id: u64,
    atlas: Option<&AtlasImage>,
) -> Vec<u8> {
    let mut encoder = gpu
        .device
        .create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
    renderer.render(
        &gpu.device,
        &gpu.queue,
        &mut encoder,
        size,
        frame,
        &[],
        world,
        atlas_id,
        atlas,
        camera,
    );
    let output = gpu.device.create_texture(&wgpu::TextureDescriptor {
        label: Some("ray-query-test-output"),
        size: wgpu::Extent3d {
            width: size[0],
            height: size[1],
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Rgba8UnormSrgb,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
        view_formats: &[],
    });
    let output_view = output.create_view(&wgpu::TextureViewDescriptor::default());
    {
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("ray-query-test-paint"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: &output_view,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                    store: wgpu::StoreOp::Store,
                },
            })],
            depth_stencil_attachment: None,
            timestamp_writes: None,
            occlusion_query_set: None,
            multiview_mask: None,
        });
        renderer.paint(&mut pass);
    }
    let scene_size = size;
    let bytes_per_row = (size[0] * 4 + 255) & !255;
    let buffer = gpu.device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("ray-query-test-readback"),
        size: bytes_per_row as u64 * size[1] as u64,
        usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
        mapped_at_creation: false,
    });
    encoder.copy_texture_to_buffer(
        wgpu::TexelCopyTextureInfo {
            texture: &output,
            mip_level: 0,
            origin: wgpu::Origin3d::ZERO,
            aspect: wgpu::TextureAspect::All,
        },
        wgpu::TexelCopyBufferInfo {
            buffer: &buffer,
            layout: wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(bytes_per_row),
                rows_per_image: Some(size[1]),
            },
        },
        wgpu::Extent3d {
            width: size[0],
            height: size[1],
            depth_or_array_layers: 1,
        },
    );
    let bgra = false;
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

fn render_pair(
    gpu: &Gpu,
    enabled: bool,
    world: &RaymarchWorld,
    camera: &Camera,
    frame: &FrameGlobals,
    size: [u32; 2],
) -> Vec<u8> {
    render_pair_atlas(gpu, enabled, world, camera, frame, size, 0, None)
}

#[allow(clippy::too_many_arguments)]
fn render_pair_atlas(
    gpu: &Gpu,
    enabled: bool,
    world: &RaymarchWorld,
    camera: &Camera,
    frame: &FrameGlobals,
    size: [u32; 2],
    atlas_id: u64,
    atlas: Option<&AtlasImage>,
) -> Vec<u8> {
    let mut renderer =
        VoxelRenderer::new(&gpu.device, &gpu.queue, wgpu::TextureFormat::Rgba8UnormSrgb);
    renderer.set_ray_query_enabled(enabled);
    render_frame_atlas(
        gpu,
        &mut renderer,
        Some(world),
        camera,
        frame,
        size,
        atlas_id,
        atlas,
    )
}

fn compare(a: &[u8], b: &[u8]) -> (f64, f64, f64, f64) {
    let mut sum = 0.0;
    let mut max_sum = 0.0;
    let mut over6 = 0usize;
    let mut over24 = 0usize;
    let pixels = a.len() / 4;
    for index in 0..pixels {
        let offset = index * 4;
        let mut max_diff = 0u32;
        for channel in 0..3 {
            let diff = (i32::from(a[offset + channel]) - i32::from(b[offset + channel])).abs();
            sum += f64::from(diff);
            max_diff = max_diff.max(diff as u32);
        }
        max_sum += f64::from(max_diff);
        if max_diff > 6 {
            over6 += 1;
        }
        if max_diff > 24 {
            over24 += 1;
        }
    }
    let channels = (pixels * 3).max(1) as f64;
    let count = pixels.max(1) as f64;
    (
        sum / channels,
        max_sum / count,
        100.0 * over6 as f64 / count,
        100.0 * over24 as f64 / count,
    )
}

#[test]
fn ray_query_matches_dda_on_the_same_camera() {
    let dxc = dxc_path();
    let Some((gpu, supported)) = create_gpu(&dxc, true) else {
        eprintln!("SKIP ray query parity: no DXC ray query adapter on this machine");
        return;
    };
    assert!(supported);
    let world = test_world_with_emitters(true, true);
    let size = [96, 96];
    let cases: [(&str, Camera, f32, f32, bool); 4] = [
        (
            "day",
            Camera::look_at([8.5, 13.0, 8.5], [24.0, 4.0, 26.0], 60.0),
            40.0,
            220.0,
            false,
        ),
        (
            "moon",
            Camera::look_at([8.5, 13.0, 8.5], [24.0, 4.0, 26.0], 60.0),
            220.0,
            40.0,
            true,
        ),
        (
            "inside-water",
            Camera::look_at([23.5, 3.4, 23.5], [31.0, 5.0, 28.0], 70.0),
            40.0,
            220.0,
            false,
        ),
        (
            "inside-solid",
            Camera::look_at([13.5, 8.0, 18.5], [32.5, 4.5, 24.5], 65.0),
            40.0,
            220.0,
            false,
        ),
    ];
    for (name, camera, sun, moon, night) in cases {
        let frame = frame_globals(&camera, size, sun, moon, night);
        let dda = render_pair(&gpu, false, &world, &camera, &frame, size);
        let query = render_pair(&gpu, true, &world, &camera, &frame, size);
        let sky = render_pair(&gpu, true, &RaymarchWorld::empty(), &camera, &frame, size);
        let (mean, mean_max, over6, over24) = compare(&dda, &query);
        let (sky_mean, _, _, _) = compare(&query, &sky);
        eprintln!(
            "RAY_QUERY_PARITY case={name} mean_abs={mean:.3} mean_max={mean_max:.3} over6={over6:.2}% over24={over24:.2}% sky_mean={sky_mean:.3}"
        );
        assert!(
            sky_mean > 1.0,
            "case {name}: query path did not hit the world"
        );
        assert!(
            mean < 1.0 && over24 < 0.5,
            "case {name}: query path diverged from DDA mean={mean:.3} over24={over24:.2}%"
        );
    }
}

#[test]
fn ray_bloom_only_affects_emissive_geometry() {
    let dxc = dxc_path();
    let Some((gpu, supported)) = create_gpu(&dxc, true) else {
        eprintln!("SKIP bloom check: no DXC ray query adapter on this machine");
        return;
    };
    assert!(supported);
    let size = [96, 96];
    let camera = Camera::look_at([8.5, 13.0, 8.5], [24.0, 4.0, 26.0], 60.0);
    let dark = frame_globals(&camera, size, 40.0, 220.0, false);
    let mut lit = dark.clone();
    lit.bloom = true;
    let with_emitters = test_world_with_emitters(true, false);
    let off = render_pair(&gpu, true, &with_emitters, &camera, &dark, size);
    let on = render_pair(&gpu, true, &with_emitters, &camera, &lit, size);
    let mut changed = 0usize;
    let mut max_diff = 0i32;
    for index in 0..size[0] * size[1] {
        let offset = (index * 4) as usize;
        let mut diff = 0i32;
        for channel in 0..3 {
            diff = diff
                .max((i32::from(off[offset + channel]) - i32::from(on[offset + channel])).abs());
        }
        max_diff = max_diff.max(diff);
        if diff > 1 {
            changed += 1;
        }
    }
    let fraction = changed as f64 / f64::from(size[0] * size[1]);
    eprintln!("RAY_BLOOM_EMISSIVE changed={changed} fraction={fraction:.4} max_diff={max_diff}");
    assert!(
        changed > 0 && max_diff > 2,
        "ray bloom did not lift emitters"
    );
    assert!(
        fraction < 0.4,
        "ray bloom spread over too much of the frame"
    );
    let flat_world = test_world_with_emitters(false, false);
    let flat_off = render_pair(&gpu, true, &flat_world, &camera, &dark, size);
    let flat_on = render_pair(&gpu, true, &flat_world, &camera, &lit, size);
    let (flat_mean, flat_max, _, _) = compare(&flat_off, &flat_on);
    eprintln!("RAY_BLOOM_FLAT mean={flat_mean:.4} max={flat_max:.4}");
    assert!(
        flat_max < 0.001,
        "ray bloom caused haze over flat lit geometry max={flat_max:.4}"
    );
}

#[test]
fn ray_query_matches_dda_on_model_quads() {
    let dxc = dxc_path();
    let Some((gpu, supported)) = create_gpu(&dxc, true) else {
        eprintln!("SKIP model quad parity: no DXC ray query adapter on this machine");
        return;
    };
    assert!(supported);
    let size = [96, 96];
    let camera = Camera::look_at([4.5, 4.5, 5.2], [4.5, 4.5, 4.5], 60.0);
    let frame = frame_globals(&camera, size, 40.0, 220.0, false);
    let mut builder = RaymarchWorldBuilder::new(0, 0, 0, 16, 16, 16);
    let quad = RayQuad {
        c0: [0.0, 0.0, 0.5, 1.0],
        c1: [1.0, 0.0, 0.5, 1.0],
        c2: [1.0, 1.0, 0.5, 1.0],
        c3: [0.0, 1.0, 0.5, 1.0],
        uv0: [0.0, 0.0, 1.0, 0.0],
        uv1: [1.0, 1.0, 0.0, 1.0],
        tile: 0,
        tint: 0xff2020,
        shade: 1.0,
        qflags: RAY_QUAD_CUTOUT,
    };
    let (geom_offset, geom_count) = builder.add_quads(&[quad]);
    let panel = builder.intern_material(RaymarchMaterial {
        base_color: 0xff2020,
        tint: 0xffffff,
        top_tint: 0xffffff,
        flags: RAYMARCH_FLAG_MODEL,
        geom_offset,
        geom_count,
        ..RaymarchMaterial::default()
    });
    builder.put_voxel(4, 4, 4, panel | (SKY_BYTE << 16));
    let world = builder.finish();
    let dda = render_pair(&gpu, false, &world, &camera, &frame, size);
    let query = render_pair(&gpu, true, &world, &camera, &frame, size);
    let empty = render_pair(&gpu, true, &RaymarchWorld::empty(), &camera, &frame, size);
    let (mean, _, _, _) = compare(&dda, &query);
    let (panel_diff, _, _, _) = compare(&query, &empty);
    eprintln!("RAY_MODEL_PARITY mean_abs={mean:.3} panel_diff={panel_diff:.3}");
    assert!(panel_diff > 5.0, "model quad panel was not rendered");
    assert!(
        mean < 0.5,
        "model quad query diverged from DDA mean={mean:.3}"
    );
}

#[test]
fn ray_query_cutout_quad_matches_dda_through_transparent_texels() {
    let dxc = dxc_path();
    let Some((gpu, supported)) = create_gpu(&dxc, true) else {
        eprintln!("SKIP cutout parity: no DXC ray query adapter on this machine");
        return;
    };
    assert!(supported);
    let width = 48u32;
    let height = 24u32;
    let mut rgba = vec![0u8; (width * height * 4) as usize];
    for y in 0..height {
        for x in 28..44 {
            let index = ((y * width + x) * 4) as usize;
            rgba[index] = 40;
            rgba[index + 1] = 200;
            rgba[index + 2] = 60;
            rgba[index + 3] = if x >= 36 { 255 } else { 0 };
        }
    }
    let atlas = AtlasImage {
        id: 91,
        width,
        height,
        mip_levels: vec![rgba],
        tile_size: 16,
        cell_size: 24,
        tile_cols: width / 24,
        pad: 4,
        tile_count: 2,
        white_uv: [0.5, 0.5],
        source: "test".to_string(),
        texture_count: 2,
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
    let size = [96, 96];
    let camera = Camera::look_at([4.5, 4.5, 2.5], [4.5, 4.5, 6.5], 60.0);
    let frame = frame_globals(&camera, size, 40.0, 220.0, false);
    let mut builder = RaymarchWorldBuilder::new(0, 0, 0, 16, 16, 16);
    let quad = RayQuad {
        c0: [0.0, 0.0, 0.5, 1.0],
        c1: [1.0, 0.0, 0.5, 1.0],
        c2: [1.0, 1.0, 0.5, 1.0],
        c3: [0.0, 1.0, 0.5, 1.0],
        uv0: [0.0, 0.0, 1.0, 0.0],
        uv1: [0.0, 1.0, 1.0, 1.0],
        tile: 1,
        tint: 0xffffff,
        shade: 1.0,
        qflags: RAY_QUAD_CUTOUT,
    };
    let (geom_offset, geom_count) = builder.add_quads(&[quad]);
    let cutout = builder.intern_material(RaymarchMaterial {
        base_color: 0xffffff,
        tint: 0xffffff,
        top_tint: 0xffffff,
        flags: RAYMARCH_FLAG_MODEL,
        geom_offset,
        geom_count,
        ..RaymarchMaterial::default()
    });
    let wall = builder.intern_material(material(0x3040ff, 4 | 8));
    let sky = |id: u32| id | (SKY_BYTE << 16);
    for y in 0..=10 {
        for x in 0..=10 {
            builder.put_voxel(x, y, 6, sky(wall));
        }
    }
    builder.put_voxel(4, 4, 4, sky(cutout));
    let world = builder.finish();
    let dda = render_pair_atlas(&gpu, false, &world, &camera, &frame, size, 1, Some(&atlas));
    let query = render_pair_atlas(&gpu, true, &world, &camera, &frame, size, 1, Some(&atlas));
    let (mean, max_mean, over6, over24) = compare(&dda, &query);
    eprintln!(
        "RAY_CUTOUT_PARITY mean={mean:.3} max={max_mean:.3} over6={over6:.2} over24={over24:.2}"
    );
    assert!(mean < 0.5, "cutout query diverged from DDA mean={mean:.3}");
    let empty = render_pair_atlas(
        &gpu,
        true,
        &RaymarchWorld::empty(),
        &camera,
        &frame,
        size,
        1,
        Some(&atlas),
    );
    let (wall_diff, _, _, _) = compare(&query, &empty);
    assert!(wall_diff > 5.0, "cutout panel was not visible");
}

#[test]
fn renderer_falls_back_to_dda_when_feature_is_not_enabled() {
    let dxc = dxc_path();
    let Some((gpu, _)) = create_gpu(&dxc, false) else {
        eprintln!("SKIP fallback test: no wgpu adapter on this machine");
        return;
    };
    let mut renderer =
        VoxelRenderer::new(&gpu.device, &gpu.queue, wgpu::TextureFormat::Rgba8UnormSrgb);
    assert!(!renderer.ray_query_supported());
    renderer.set_ray_query_enabled(true);
    let world = test_world();
    let size = [96, 96];
    let camera = Camera::look_at([8.5, 13.0, 8.5], [24.0, 4.0, 26.0], 60.0);
    let frame = frame_globals(&camera, size, 40.0, 220.0, false);
    let fallback = render_frame(&gpu, &mut renderer, Some(&world), &camera, &frame, size);
    let reference = render_pair(&gpu, false, &world, &camera, &frame, size);
    let (mean, _, _, _) = compare(&fallback, &reference);
    eprintln!("RAY_QUERY_FALLBACK mean_abs={mean:.3}");
    assert!(
        mean < 0.05,
        "fallback render differed from DDA mean={mean:.3}"
    );
}

#[test]
fn adapter_without_dxc_does_not_expose_ray_query() {
    let instance = create_instance(wgpu::Dx12Compiler::Fxc);
    let Some(adapter) = request_adapter(&instance) else {
        eprintln!("SKIP no-DXC adapter check: no FXC adapter on this machine");
        return;
    };
    assert!(
        !adapter
            .features()
            .contains(wgpu::Features::EXPERIMENTAL_RAY_QUERY)
    );
    let device = pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor::default()));
    if let Ok((device, queue)) = device {
        let mut renderer = VoxelRenderer::new(&device, &queue, wgpu::TextureFormat::Rgba8UnormSrgb);
        assert!(!renderer.ray_query_supported());
        renderer.set_ray_query_enabled(true);
        assert!(!renderer.ray_query_supported());
    }
}
