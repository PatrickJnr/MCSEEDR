use mcseedr_renderer::{
    Camera, FrameGlobals, RaymarchMaterial, RaymarchWorld, RaymarchWorldBuilder, VoxelRenderer,
    view_projection_matrix,
};

fn material(base_color: u32, flags: u32) -> RaymarchMaterial {
    RaymarchMaterial {
        base_color,
        tint: 0xffffff,
        top_tint: 0xffffff,
        flags,
        ..RaymarchMaterial::default()
    }
}

fn bench_world() -> RaymarchWorld {
    let mut builder = RaymarchWorldBuilder::new(0, 0, 0, 64, 48, 64);
    let stone = builder.intern_material(material(0x7f6f5f, 4 | 8));
    let dirt = builder.intern_material(material(0x6b5138, 4 | 8));
    let water = builder.intern_material(material(0x2a4a8a, 1 | 4));
    let lava = builder.intern_material(material(0xd85a1a, 2 | 4 | 8 | (15 << 8)));
    let glow = builder.intern_material(material(0xf0d060, 4 | 8 | (15 << 8)));
    let sky = |id: u32| id | (255 << 16);
    for x in 0..64 {
        for z in 0..64 {
            let hill = 12 + ((x * 7 + z * 13) % 5);
            for y in 0..=hill {
                let id = if y + 1 == hill { dirt } else { stone };
                builder.put_voxel(x, y, z, sky(id));
            }
        }
    }
    for x in 20..36 {
        for z in 20..36 {
            for y in 12..=14 {
                builder.put_voxel(x, y, z, sky(water));
            }
        }
    }
    for y in 15..=27 {
        builder.put_voxel(18, y, 18, sky(stone));
        builder.put_voxel(19, y, 18, sky(stone));
        builder.put_voxel(18, y, 19, sky(stone));
        builder.put_voxel(19, y, 19, sky(stone));
    }
    for y in 15..=23 {
        builder.put_voxel(44, y, 40, sky(stone));
        builder.put_voxel(45, y, 40, sky(stone));
        builder.put_voxel(46, y, 40, sky(stone));
        builder.put_voxel(47, y, 40, sky(stone));
    }
    for index in 0..8i32 {
        builder.put_voxel(48 + index, 15, 24, sky(lava));
        builder.put_voxel(30 + index, 15, 44, sky(glow));
    }
    builder.finish()
}

fn frame_globals(camera: &Camera, size: [u32; 2]) -> FrameGlobals {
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
        sky_light_factor: 1.0,
        sky_light_level: 1.0,
        sky_light_color: [1.0, 1.0, 1.0],
        moon_phase: 0.0,
        sun_angle: 40.0,
        moon_angle: 220.0,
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

fn main() {
    if std::env::var_os("MCSEEDR_GPU_PROFILE").is_none() {
        unsafe {
            std::env::set_var("MCSEEDR_GPU_PROFILE", "1");
        }
    }
    let dxc = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../native/dxc/x64/dxcompiler.dll")
        .to_string_lossy()
        .into_owned();
    let mut descriptor = wgpu::InstanceDescriptor::new_without_display_handle();
    descriptor.backend_options.dx12.shader_compiler =
        wgpu::Dx12Compiler::DynamicDxc { dxc_path: dxc };
    let instance = wgpu::Instance::new(descriptor);
    let Some(adapter) =
        pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions::default()))
            .or_else(|_| {
                pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
                    force_fallback_adapter: true,
                    ..Default::default()
                }))
            })
            .ok()
    else {
        eprintln!("BENCH_UNAVAILABLE no adapter");
        return;
    };
    let available = adapter.features();
    if !available
        .contains(wgpu::Features::TIMESTAMP_QUERY | wgpu::Features::TIMESTAMP_QUERY_INSIDE_PASSES)
    {
        eprintln!("BENCH_UNAVAILABLE no timestamp queries");
        return;
    }
    let ray_available = available.contains(wgpu::Features::EXPERIMENTAL_RAY_QUERY);
    let mut features =
        wgpu::Features::TIMESTAMP_QUERY | wgpu::Features::TIMESTAMP_QUERY_INSIDE_PASSES;
    let mut limits = wgpu::Limits::default();
    let mut experimental = wgpu::ExperimentalFeatures::disabled();
    if ray_available {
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
    .expect("bench device");
    let info = adapter.get_info();
    eprintln!(
        "BENCH_DEVICE {} {} ray_query={}",
        info.name, info.backend, ray_available
    );
    let world = bench_world();
    let sizes = [(1600u32, 900u32), (1920u32, 1080u32), (2560u32, 1440u32)];
    for (width, height) in sizes {
        let camera = Camera::look_at([4.5, 24.0, 4.5], [32.0, 14.0, 32.0], 60.0);
        let frame = frame_globals(&camera, [width, height]);
        for (label, enabled) in [("dda", false), ("ray_query", true)] {
            if enabled && !ray_available {
                eprintln!("BENCH_SKIP size={width}x{height} path={label} reason=no_feature");
                continue;
            }
            let mut renderer =
                VoxelRenderer::new(&device, &queue, wgpu::TextureFormat::Rgba8UnormSrgb);
            renderer.set_ray_query_enabled(enabled);
            eprintln!("BENCH_BEGIN size={width}x{height} path={label} frames=32");
            for _ in 0..32 {
                let mut encoder =
                    device.create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
                renderer.render(
                    &device,
                    &queue,
                    &mut encoder,
                    [width, height],
                    &frame,
                    &[],
                    Some(&world),
                    0,
                    None,
                    &camera,
                );
                queue.submit(std::iter::once(encoder.finish()));
                let _ = device.poll(wgpu::PollType::wait_indefinitely());
            }
            eprintln!("BENCH_END size={width}x{height} path={label}");
        }
    }
}
