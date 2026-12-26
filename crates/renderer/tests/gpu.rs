use mcseedr_core::{
    ActorBox, ActorClip, ActorFinish, ActorLayer, ActorMesh, BlockTraits, Dimension, Mob, Particle,
    VoxelBlock, VoxelFluid, VoxelSource,
};
use mcseedr_renderer::{
    Camera, Effects, FrameGlobals, GPU_FEATURES, GpuChunkMesh, GpuMeshOptions, Line, PackedMesh,
    RainColumn, RenderChunk, RenderOptions, SolidTiles, VoxelRenderer, mesh_gpu_chunk,
    render_gpu_meshes_rgba,
};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, LazyLock, Mutex, MutexGuard, PoisonError};

const SIZE: [u32; 2] = [320, 200];
static GPU: LazyLock<Option<Mutex<Gpu>>> = LazyLock::new(open);

struct Gpu {
    device: wgpu::Device,
    queue: wgpu::Queue,
    renderer: VoxelRenderer,
}

fn open() -> Option<Mutex<Gpu>> {
    let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle());
    let options = wgpu::RequestAdapterOptions::default();
    let Ok(adapter) = pollster::block_on(instance.request_adapter(&options)) else {
        eprintln!("skipping renderer check: no graphics adapter");
        return None;
    };
    let descriptor = wgpu::DeviceDescriptor {
        required_features: adapter.features() & GPU_FEATURES,
        ..wgpu::DeviceDescriptor::default()
    };
    let (device, queue) = pollster::block_on(adapter.request_device(&descriptor)).unwrap();
    let renderer = VoxelRenderer::new(&device, &queue, wgpu::TextureFormat::Bgra8Unorm);
    Some(Mutex::new(Gpu {
        device,
        queue,
        renderer,
    }))
}

fn gpu(effects: bool) -> Option<MutexGuard<'static, Gpu>> {
    let gpu = GPU.as_ref()?.lock().unwrap_or_else(PoisonError::into_inner);
    while !gpu.renderer.ready(effects) {
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    Some(gpu)
}

impl Gpu {
    fn draw(&mut self, view: &FrameGlobals, chunks: &[RenderChunk]) -> Vec<[u8; 4]> {
        let mut copied = None;
        for _ in 0..4 {
            let mut encoder = self
                .device
                .create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
            let stats = self.renderer.render(
                &self.device,
                &self.queue,
                &mut encoder,
                view,
                chunks,
                None,
                &|look| (&**look == "statue").then(statue),
            );
            let mobs = chunks.iter().flat_map(|chunk| &chunk.mesh.mobs);
            let mobs = mobs.filter(|mob| &*mob.look == "statue").count();
            assert!(stats.ready && stats.gpu_chunks == chunks.len() && stats.mobs == mobs);
            copied = self
                .renderer
                .copy_viewport_to_buffer(&self.device, &mut encoder);
            self.queue.submit([encoder.finish()]);
        }
        let (buffer, [width, height], stride) = copied.unwrap();
        assert_eq!([width, height], SIZE);
        buffer
            .slice(..)
            .map_async(wgpu::MapMode::Read, |result| result.unwrap());
        self.device
            .poll(wgpu::PollType::wait_indefinitely())
            .unwrap();
        let data = buffer.slice(..).get_mapped_range().unwrap();
        data.chunks(stride as usize)
            .flat_map(|row| row[..width as usize * 4].as_chunks::<4>().0.to_vec())
            .collect()
    }
}

fn statue() -> Arc<ActorClip> {
    let part = |part, low, size| ActorBox {
        part,
        uv: [0.0; 2],
        low,
        size,
        grow: 0.0,
        mirror: false,
    };
    let body = part(0, [-10.0, 0.0, -6.0], [20.0, 40.0, 12.0]);
    let head = part(1, [-8.0, 0.0, -8.0], [16.0, 16.0, 16.0]);
    let bone = |up: f32| {
        [
            [1.4, 0.0, 0.0, 0.0],
            [0.0, 1.4, 0.0, up],
            [0.0, 0.0, 1.4, 0.0],
        ]
    };
    let layer = |finish, tint, bones| ActorLayer {
        mesh: Arc::new(ActorMesh {
            parts: 2,
            faces: [&body, &head]
                .iter()
                .flat_map(|one| one.faces([64.0; 2]))
                .collect(),
        }),
        bones,
        sheet: [0, 0, 64, 64],
        finish,
        tints: vec![tint],
        bright: false,
        flat: false,
        scroll: [0.0; 2],
    };
    let bones: Arc<[_]> = [bone(0.0), bone(3.5), bone(0.0), bone(4.5)].into();
    let layers = vec![
        layer(ActorFinish::Culled, [200, 60, 50, 255], bones.clone()),
        layer(ActorFinish::Blend, [40, 200, 90, 128], bones),
    ];
    Arc::new(ActorClip::new(layers, 2, 1.0))
}

fn guests() -> &'static [Mob] {
    static GUESTS: std::sync::OnceLock<[Mob; 2]> = std::sync::OnceLock::new();
    GUESTS.get_or_init(|| {
        ["statue", "nobody"].map(|look| Mob {
            look: look.into(),
            at: [4.5, 61.0, 4.0],
            yaw: 30.0,
        })
    })
}

struct Yard;

impl VoxelSource for Yard {
    fn chunk_origin(&self) -> (i64, i64) {
        (0, 0)
    }

    fn min_y(&self) -> i32 {
        48
    }

    fn height(&self) -> i32 {
        32
    }

    fn mobs(&self) -> &[Mob] {
        guests()
    }

    fn voxel(&self, x: i32, y: i32, z: i32) -> Option<VoxelBlock> {
        if !(0..16).contains(&x) || !(0..16).contains(&z) {
            return None;
        }
        let solid = |color| VoxelBlock::untextured(color, true, true, VoxelFluid::None);
        let pool = (3..9).contains(&x) && (8..14).contains(&z);
        Some(match y {
            ..=57 => solid([110, 110, 116]),
            58..=60 if pool => VoxelBlock {
                traits: BlockTraits::source_fluid(),
                ..VoxelBlock::untextured([63, 118, 228], false, false, VoxelFluid::Water)
            },
            58..=60 => solid([96, 160, 70]),
            61..=66 if (10..12).contains(&x) && (5..7).contains(&z) => solid([180, 120, 60]),
            _ => VoxelBlock::air(),
        })
    }
}

fn yard() -> GpuChunkMesh {
    let mut sources: [Option<&dyn VoxelSource>; 9] = [None; 9];
    sources[4] = Some(&Yard);
    mesh_gpu_chunk(&sources, &GpuMeshOptions::default())
}

fn chunk(mesh: &GpuChunkMesh) -> RenderChunk {
    static NEXT: AtomicU64 = AtomicU64::new(1);
    RenderChunk {
        id: NEXT.fetch_add(1, Ordering::Relaxed),
        mesh: Arc::new(PackedMesh::new(mesh, &SolidTiles::default())),
        fade_in: false,
    }
}

fn overview() -> FrameGlobals {
    FrameGlobals {
        size: SIZE,
        camera: Camera::look_at([26.0, 74.0, 24.0], [7.0, 60.0, 8.0], 60.0),
        sun_angle: 0.6,
        moon_angle: 0.6 + std::f32::consts::PI,
        cloud_color: [1.0, 1.0, 1.0, 0.0],
        ..FrameGlobals::default()
    }
}

fn brightness([r, g, b, _]: [u8; 4]) -> f32 {
    (0.2126 * f32::from(r) + 0.7152 * f32::from(g) + 0.0722 * f32::from(b)) / 255.0
}

#[test]
fn plain_look_matches_the_software_renderer() {
    let Some(mut gpu) = gpu(false) else {
        return;
    };
    let mut view = overview();
    view.effects.enabled = false;
    let mut mesh = yard();
    let drawn = gpu.draw(&view, &[chunk(&mesh)]);
    mesh.draw_mobs(0.0, [64.0; 2], &|look| (&**look == "statue").then(statue));
    assert_eq!(mesh.translucent.vertices.len() % 4, 0);
    let [width, height] = SIZE.map(|side| side as usize);
    let expected = render_gpu_meshes_rgba(
        &[mesh],
        &view.camera,
        width,
        height,
        &RenderOptions::default(),
        None,
        None,
    );
    let expected = expected.rgba.as_chunks::<4>().0;
    let (mut compared, mut wrong) = (0, 0);
    for y in 1..height - 1 {
        for x in 1..width - 1 {
            let near = |channel: usize| {
                (0..9).map(move |i| expected[(y + i / 3 - 1) * width + x + i % 3 - 1][channel])
            };
            if near(3).any(|alpha| alpha < 255) {
                continue;
            }
            compared += 1;
            wrong += usize::from((0..3).any(|channel| {
                let value = drawn[y * width + x][channel];
                let (low, high) = (near(channel).min(), near(channel).max());
                value.saturating_add(4) < low.unwrap() || value > high.unwrap().saturating_add(4)
            }));
        }
    }
    assert!(compared > width * height / 6, "only {compared} pixels");
    assert!(
        wrong * 200 < compared,
        "{wrong} of {compared} pixels differ"
    );
}

#[test]
fn sunlight_casts_shadows_and_water_reflects() {
    let Some(mut gpu) = gpu(true) else {
        return;
    };
    let chunks = [chunk(&yard())];
    let mut view = overview();
    let lit = gpu.draw(&view, &chunks);
    view.effects.shadows = false;
    let flat = gpu.draw(&view, &chunks);
    let darker = lit
        .iter()
        .zip(&flat)
        .filter(|(lit, flat)| brightness(**lit) < brightness(**flat) * 0.8)
        .count();
    assert!(darker > 200, "{darker} shadowed pixels");
    view.effects.shadows = true;
    view.water.wave_intensity = 0.0;
    let calm = gpu.draw(&view, &chunks);
    let moved = lit.iter().zip(&calm).filter(|(a, b)| a != b).count();
    assert!(moved > 200, "{moved} pixels follow the waves");
}

#[test]
fn every_look_draws_without_errors() {
    let Some(mut gpu) = gpu(true) else {
        return;
    };
    while !gpu.renderer.ready(false) {
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    let chunks = [chunk(&yard())];
    let column = |x, snow| RainColumn {
        x,
        z: 12,
        bottom: 61.0,
        top: 84.0,
        sky: 1.0,
        block: 0.0,
        snow,
    };
    for enabled in [true, false] {
        for dimension in [Dimension::Overworld, Dimension::Nether, Dimension::End] {
            for (water_surface, ortho_half_height) in
                [(None, None), (Some(60.9), None), (None, Some(20.0))]
            {
                let mut view = overview();
                view.dimension = dimension;
                view.water_surface = water_surface;
                view.ortho_half_height = ortho_half_height;
                view.effects.enabled = enabled;
                view.time = 3.7;
                view.animate = true;
                view.star_brightness = 0.5;
                view.end_flash = [0.8, 10.0, 20.0];
                view.cloud_color[3] = 0.8;
                view.cloud_height = 90.0;
                view.rain = 1.0;
                view.rain_columns = vec![column(20, false), column(22, true)];
                view.particles = (0..200)
                    .map(|index| Particle {
                        at: [f64::from(index % 16), 61.5, f64::from(index / 16)],
                        size: 0.1,
                        roll: 0.5,
                        tile: 1,
                        color: [0.9, 0.4, 0.1],
                        alpha: 0.8,
                        sky: 1.0,
                        block: 0.5,
                        glows: index % 2 == 0,
                        wet: index % 3 == 0,
                    })
                    .collect();
                view.lines = vec![Line {
                    from: [0.0, 61.1, 0.0],
                    to: [16.0, 61.1, 16.0],
                    color: [1.0, 0.9, 0.2, 1.0],
                    width: 2.0,
                }];
                let pixels = gpu.draw(&view, &chunks);
                let light: Vec<f32> = pixels.iter().map(|pixel| brightness(*pixel)).collect();
                let mean = light.iter().sum::<f32>() / light.len() as f32;
                let spread = light
                    .iter()
                    .map(|value| (value - mean).powi(2))
                    .sum::<f32>();
                assert!(
                    mean > 0.01 && spread / light.len() as f32 > 1e-5,
                    "{enabled} {dimension:?} {water_surface:?} {ortho_half_height:?}: {mean}"
                );
            }
        }
    }
}

#[test]
fn photos_show_the_view_at_any_size() {
    let Some(mut gpu) = gpu(true) else {
        return;
    };
    let gpu = &mut *gpu;
    let mesh = yard();
    let chunks = [chunk(&mesh)];
    let view = overview();
    let seen = gpu.draw(&view, &chunks);
    for scale in [1, 11] {
        let view = FrameGlobals {
            size: SIZE.map(|side| side * scale),
            exact: true,
            ..view.clone()
        };
        let clip_of = |look: &Arc<str>| (&**look == "statue").then(statue);
        let (device, queue) = (&gpu.device, &gpu.queue);
        let photo = gpu
            .renderer
            .photograph(device, queue, &view, &chunks, None, &clip_of)
            .unwrap();
        assert_eq!(photo.size, view.size);
        let photo = photo.read().unwrap();
        let photo = photo.as_chunks::<4>().0;
        let mut sums = vec![0.0; seen.len()];
        for (row, line) in photo.chunks(view.size[0] as usize).enumerate() {
            for (column, pixel) in line.iter().enumerate() {
                let small = row / scale as usize * SIZE[0] as usize + column / scale as usize;
                sums[small] += brightness(*pixel) / (scale * scale) as f32;
            }
        }
        let off = seen.iter().zip(&sums);
        let off = off.map(|(pixel, mean)| (brightness(*pixel) - mean).abs());
        let off = off.sum::<f32>() / seen.len() as f32;
        assert!(off < 0.004, "x{scale} is off by {off}");
    }
}

#[test]
fn mobs_move_and_cast_shadows() {
    let Some(mut gpu) = gpu(true) else {
        return;
    };
    let mesh = yard();
    let mut bare = mesh.clone();
    bare.mobs.clear();
    let mut view = overview();
    let [shaded, lit] = [true, false].map(|shadows| {
        let mut above = overview();
        above.camera = Camera::look_at([8.0, 90.0, 9.0], [8.0, 60.0, 8.0], 40.0);
        above.effects.shadows = shadows;
        [&mesh, &bare].map(|mesh| gpu.draw(&above, &[chunk(mesh)]))
    });
    let cast = (0..lit[0].len()).filter(|at| {
        let [with, without] = [&shaded[0], &shaded[1]].map(|frame| brightness(frame[*at]));
        lit[0][*at] == lit[1][*at] && with < without - 0.05
    });
    assert!(cast.count() > 40);
    let differ = |left: &[[u8; 4]], right: &[[u8; 4]]| {
        let pairs = left.iter().zip(right);
        pairs.filter(|(left, right)| left != right).count()
    };
    let still = gpu.draw(&view, &[chunk(&mesh)]);
    view.animate = true;
    view.water.wave_intensity = 0.0;
    let mut frames = Vec::new();
    for time in [10.0, 10.5] {
        view.time = time;
        frames.push(gpu.draw(&view, &[chunk(&mesh)]));
    }
    assert!(differ(&frames[0], &frames[1]) > 150);
    let red = still.iter().filter(|[r, g, b, _]| *r > *g / 2 && *g > *b);
    assert!(red.count() > 300);
}

#[test]
fn quiet_effects_can_be_switched_off_one_by_one() {
    let Some(mut gpu) = gpu(true) else {
        return;
    };
    let chunks = [chunk(&yard())];
    let every = Effects::default();
    for effects in [
        Effects {
            bloom: false,
            ..every
        },
        Effects {
            ambient_occlusion: false,
            light_shafts: false,
            ..every
        },
        Effects {
            shadows: false,
            ..every
        },
    ] {
        let view = FrameGlobals {
            effects,
            ..overview()
        };
        let pixels = gpu.draw(&view, &chunks);
        assert!(pixels.iter().any(|pixel| brightness(*pixel) > 0.3));
    }
}
