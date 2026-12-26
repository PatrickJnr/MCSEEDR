mod actors;
mod arena;
mod chunks;
mod frame;
mod photo;
mod pipelines;
mod specks;
mod steady;
mod swap;
mod targets;
mod textures;
mod timing;
mod weather;

pub use chunks::RenderChunk;
pub use frame::{AtlasPatch, CLOUD_BLOCKS_PER_SECOND, Effects, FrameGlobals, Line, RainColumn};
pub use photo::Photo;
pub use weather::RAIN_RADIUS;

use crate::actors::ClipOf;
use actors::{Actors, Finish, Herd};
use chunks::{Batch, Chunks, Layer};
use frame::{CASCADES, Cascade, Frame, SHADOW_SIZE, Uniforms};
use mcseedr_core::{AtlasImage, Dimension};
use pipelines::{Layouts, Pipe, Pipelines, SHADER};
use std::sync::{Arc, OnceLock};
use steady::Steady;
use targets::{DEPTH, Targets, scene_size};
use textures::{Textures, bind_all};
use timing::Timing;
use wgpu::util::DeviceExt;

pub const GPU_FEATURES: wgpu::Features =
    wgpu::Features::TIMESTAMP_QUERY.union(wgpu::Features::INDIRECT_FIRST_INSTANCE);
const CASCADE_STRIDE: u32 = 256;
const LINE_LIFT: f32 = 0.0006;
const MOB_CASCADES: usize = 3;
pub const SETUP_THREAD: &str = "mcseedr-graphics";
const OPAQUE: [(Layer, Option<bool>); 3] = [
    (Layer::Solid, Some(true)),
    (Layer::Solid, Some(false)),
    (Layer::Cutout, None),
];

#[derive(Clone, Debug, Default)]
pub struct FrameStats {
    pub ready: bool,
    pub settling: bool,
    pub visible_chunks: usize,
    pub gpu_chunks: usize,
    pub queued_uploads: usize,
    pub uploaded: usize,
    pub uploaded_bytes: u64,
    pub uploaded_total: usize,
    pub upload_ms: f32,
    pub triangles: u64,
    pub see_through_triangles: u64,
    pub sorted_chunks: usize,
    pub mobs: usize,
    pub moving_chunks: usize,
    pub passes: Vec<(&'static str, f32)>,
}

struct Shadows {
    layers: [wgpu::TextureView; CASCADES],
    group: wgpu::BindGroup,
    views: wgpu::Buffer,
    view_group: wgpu::BindGroup,
    drawn: Option<([Cascade; CASCADES], [u64; CASCADES])>,
}

pub struct VoxelRenderer {
    layouts: Arc<Layouts>,
    pipelines: [Arc<OnceLock<Pipelines>>; 2],
    blit: wgpu::RenderPipeline,
    textures: Textures,
    globals: [wgpu::Buffer; 2],
    globals_groups: [wgpu::BindGroup; 2],
    shadows: Shadows,
    chunks: Chunks,
    actors: Actors,
    targets: Option<Targets>,
    steady: Steady,
    stars: wgpu::Buffer,
    star_quads: u32,
    timing: Timing,
    frame: u64,
    drawn: bool,
}

fn color_target<'a>(
    view: &'a wgpu::TextureView,
    resolve_target: Option<&'a wgpu::TextureView>,
    clear: bool,
) -> Option<wgpu::RenderPassColorAttachment<'a>> {
    Some(wgpu::RenderPassColorAttachment {
        view,
        depth_slice: None,
        resolve_target,
        ops: wgpu::Operations {
            load: if clear {
                wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT)
            } else {
                wgpu::LoadOp::Load
            },
            store: wgpu::StoreOp::Store,
        },
    })
}

fn depth_target(
    view: &wgpu::TextureView,
    clear: Option<f32>,
) -> Option<wgpu::RenderPassDepthStencilAttachment<'_>> {
    Some(wgpu::RenderPassDepthStencilAttachment {
        view,
        depth_ops: Some(wgpu::Operations {
            load: clear.map_or(wgpu::LoadOp::Load, wgpu::LoadOp::Clear),
            store: wgpu::StoreOp::Store,
        }),
        stencil_ops: None,
    })
}

fn screen_pass(
    encoder: &mut wgpu::CommandEncoder,
    timing: &mut Timing,
    label: &'static str,
    pipeline: &wgpu::RenderPipeline,
    target: &wgpu::TextureView,
    keep: bool,
    groups: [Option<&wgpu::BindGroup>; 4],
) {
    let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
        label: Some(label),
        color_attachments: &[color_target(target, None, !keep)],
        timestamp_writes: timing.pass(label),
        ..wgpu::RenderPassDescriptor::default()
    });
    pass.set_pipeline(pipeline);
    for (index, group) in groups.into_iter().enumerate() {
        if group.is_some() {
            pass.set_bind_group(index as u32, group, &[]);
        }
    }
    pass.draw(0..3, 0..1);
}

impl Shadows {
    fn new(device: &wgpu::Device, layouts: &Layouts) -> Self {
        let map = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("shadow map"),
            size: wgpu::Extent3d {
                width: SHADOW_SIZE,
                height: SHADOW_SIZE,
                depth_or_array_layers: CASCADES as u32,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: DEPTH,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
        });
        let layers = std::array::from_fn(|layer| {
            map.create_view(&wgpu::TextureViewDescriptor {
                label: Some("shadow cascade"),
                dimension: Some(wgpu::TextureViewDimension::D2),
                base_array_layer: layer as u32,
                array_layer_count: Some(1),
                ..wgpu::TextureViewDescriptor::default()
            })
        });
        let all = map.create_view(&wgpu::TextureViewDescriptor {
            label: Some("shadow map"),
            dimension: Some(wgpu::TextureViewDimension::D2Array),
            ..wgpu::TextureViewDescriptor::default()
        });
        let compare = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("shadow compare"),
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            compare: Some(wgpu::CompareFunction::LessEqual),
            ..wgpu::SamplerDescriptor::default()
        });
        let views = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("cascade views"),
            size: u64::from(CASCADE_STRIDE) * CASCADES as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let one = wgpu::BufferBinding {
            buffer: &views,
            offset: 0,
            size: wgpu::BufferSize::new(64),
        };
        Self {
            layers,
            group: bind_all(
                device,
                "shadow",
                &layouts.shadow,
                [
                    wgpu::BindingResource::TextureView(&all),
                    wgpu::BindingResource::Sampler(&compare),
                ],
            ),
            view_group: bind_all(
                device,
                "cascade",
                &layouts.cascade,
                [wgpu::BindingResource::Buffer(one)],
            ),
            views,
            drawn: None,
        }
    }

    fn plan(
        &mut self,
        wanted: &[Cascade; CASCADES],
        generation: u64,
        moving: bool,
        frame: u64,
    ) -> [bool; CASCADES] {
        let Some((drawn, stamps)) = &mut self.drawn else {
            self.drawn = Some((*wanted, [generation; CASCADES]));
            return [true; CASCADES];
        };
        let stale: [bool; CASCADES] = std::array::from_fn(|index| {
            drawn[index] != wanted[index] || stamps[index] != generation || moving && index < 2
        });
        let turn = 2 + (frame % 2) as usize;
        let redraw = std::array::from_fn(|index| {
            stale[index] && (index < 2 || index == turn || !stale[turn])
        });
        for index in (0..CASCADES).filter(|index| redraw[*index]) {
            drawn[index] = wanted[index];
            stamps[index] = generation;
        }
        redraw
    }
}

impl VoxelRenderer {
    pub fn new(
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        target_format: wgpu::TextureFormat,
    ) -> Self {
        let layouts = Arc::new(Layouts::new(device));
        let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("renderer"),
            source: wgpu::ShaderSource::Wgsl(SHADER.into()),
        });
        let blit = pipelines::blit(device, &module, &layouts, target_format);
        let pipelines: [Arc<OnceLock<Pipelines>>; 2] = std::array::from_fn(|_| Arc::default());
        let (slots, device_handle, shared) = (pipelines.clone(), device.clone(), layouts.clone());
        let build = move || {
            for effects in [true, false] {
                slots[usize::from(effects)]
                    .get_or_init(|| Pipelines::new(&device_handle, &module, &shared, effects));
            }
        };
        std::thread::Builder::new()
            .name(SETUP_THREAD.to_string())
            .spawn(build)
            .expect("the graphics setup needs a thread");
        let textures = Textures::new(device, queue);
        let globals = ["frame", "mirrored frame"].map(|label| {
            device.create_buffer(&wgpu::BufferDescriptor {
                label: Some(label),
                size: size_of::<Uniforms>() as u64,
                usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            })
        });
        let stars = crate::sky::star_corners();
        let star_data: Vec<[f32; 4]> = stars
            .iter()
            .enumerate()
            .flat_map(|(index, corners)| corners.map(|[x, y, z]| [x, y, z, index as f32]))
            .collect();
        Self {
            blit,
            pipelines,
            globals_groups: globals
                .each_ref()
                .map(|globals| textures.bind(device, &layouts.globals, globals)),
            textures,
            globals,
            shadows: Shadows::new(device, &layouts),
            chunks: Chunks::new(device, wgpu::BufferUsages::empty()),
            actors: Actors::new(),
            targets: None,
            steady: Steady::default(),
            stars: device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("stars"),
                contents: bytemuck::cast_slice(&star_data),
                usage: wgpu::BufferUsages::VERTEX,
            }),
            star_quads: stars.len() as u32,
            timing: Timing::new(device, queue),
            frame: 0,
            drawn: false,
            layouts,
        }
    }

    pub fn ready(&self, effects: bool) -> bool {
        self.pipelines[usize::from(effects)].get().is_some()
    }

    #[allow(clippy::too_many_arguments)]
    pub fn render(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        encoder: &mut wgpu::CommandEncoder,
        view: &FrameGlobals,
        chunks: &[RenderChunk],
        atlas: Option<&AtlasImage>,
        clip_of: ClipOf<'_>,
    ) -> FrameStats {
        self.frame += 1;
        let enabled = view.effects.enabled;
        let mut activity = self.chunks.sync(device, queue, chunks, view);
        if self.textures.sync(device, queue, encoder, atlas, view) {
            let layout = &self.layouts.globals;
            self.globals_groups = self
                .globals
                .each_ref()
                .map(|globals| self.textures.bind(device, layout, globals));
        }
        let mut stats = FrameStats {
            gpu_chunks: self.chunks.len(),
            queued_uploads: activity.queued,
            uploaded: activity.uploaded,
            uploaded_bytes: activity.uploaded_bytes,
            uploaded_total: self.chunks.uploaded_total,
            upload_ms: activity.upload_ms,
            ..FrameStats::default()
        };
        let slot = self.pipelines[usize::from(enabled)].clone();
        let Some(pipelines) = slot.get() else {
            return stats;
        };
        let reflections = if enabled {
            view.water.sanitized().reflections
        } else {
            0.0
        };
        let size = if view.exact {
            view.size
        } else {
            scene_size(view.size)
        };
        if !self
            .targets
            .as_ref()
            .is_some_and(|targets| targets.fits(size, reflections))
        {
            let targets = Targets::new(device, &self.layouts, size, reflections);
            self.targets = Some(targets);
            self.steady = Steady::default();
        }
        let Some(targets) = &self.targets else {
            return stats;
        };
        self.drawn = true;

        let (step, turn) = (self.steady.step(), self.steady.turn);
        let mut frame = Frame::new(view, targets.size, step, None);
        self.steady.follow(view, &mut frame);
        self.chunks
            .place(device, queue, view, &frame, &mut activity);
        activity.sorted = self.chunks.sort_see_through(device, queue, view);
        let bones = &self.layouts.bones;
        let fresh = self
            .actors
            .gather(device, queue, bones, view, &self.chunks, clip_of);
        self.chunks.generation += u64::from(fresh);
        let redraw = match &frame.cascades {
            Some(wanted) => {
                let moving = view.animate || activity.moving > 0;
                let generation = self.chunks.generation;
                self.shadows.plan(wanted, generation, moving, self.frame)
            }
            None => {
                self.shadows.drawn = None;
                [false; CASCADES]
            }
        };
        let submerged = view.water_surface.is_some();
        let level = self
            .chunks
            .water_level(view.camera.eye)
            .filter(|_| reflections > 0.0 && !submerged);
        let mut mirror = level.map(|level| {
            let mirror = Frame::new(view, targets.mirror_size, step, Some(level));
            frame.use_mirror(&mirror, level);
            mirror
        });
        if let Some((cascades, _)) = &self.shadows.drawn {
            for frame in [&mut frame].into_iter().chain(&mut mirror) {
                frame.use_cascades(cascades);
            }
        }
        for (frame, buffer) in [&frame].into_iter().chain(&mirror).zip(&self.globals) {
            queue.write_buffer(buffer, 0, bytemuck::bytes_of(&frame.uniforms));
        }
        let casts: Vec<(usize, [Batch; 2], Herd)> = match &self.shadows.drawn {
            Some((cascades, _)) => (0..CASCADES)
                .filter(|index| redraw[*index])
                .map(|index| {
                    let touches = |low, high| cascades[index].touches(low, high);
                    let layers = [(Layer::Solid, None), (Layer::Cutout, None)];
                    let herd = if index < MOB_CASCADES {
                        self.actors.list(touches)
                    } else {
                        Herd::default()
                    };
                    let viewer = cascades[index].viewer();
                    let lists = self
                        .chunks
                        .lists(layers, |tile| tile.solid, viewer, touches);
                    (index, lists, herd)
                })
                .collect(),
            None => Vec::new(),
        };
        let reflected = mirror.as_ref().map(|mirror| {
            let herd = self.actors.list(|low, high| mirror.sees(low, high));
            let sees = |low, high| mirror.sees(low, high);
            let batches = self.chunks.lists(OPAQUE, |_| true, mirror.viewer, sees);
            (batches, herd)
        });
        let herd = self.actors.list(|low, high| frame.sees(low, high));
        let [settled, fading, cutout] = OPAQUE;
        let layers = [settled, fading, cutout, (Layer::Water, None)];
        let sees = |low, high| frame.sees(low, high);
        let [settled, fading, cutout, water] =
            self.chunks
                .lists(layers, |tile| tile.visible, frame.viewer, sees);
        let opaque = ([settled, fading, cutout], herd);
        self.chunks.upload_commands(device, queue);
        self.actors.upload(device, queue);

        self.timing.begin();
        let timing = &mut self.timing;
        let (scene, actors) = (&self.chunks, &self.actors);
        let [globals_group, mirror_group] = &self.globals_groups;
        let groups = |pass: &mut wgpu::RenderPass<'_>, globals: &wgpu::BindGroup| {
            pass.set_bind_group(0, globals, &[]);
            pass.set_bind_group(1, &self.shadows.group, &[]);
            scene.bind(pass);
        };
        let overworld = view.dimension == Dimension::Overworld;
        let clouds = overworld && !submerged && view.cloud_color[3] > 0.0;
        let draw_clouds = |pass: &mut wgpu::RenderPass<'_>| {
            pass.set_pipeline(pipelines.get(Pipe::Cloud));
            if enabled {
                pass.set_bind_group(2, &targets.scene, &[]);
            }
            pass.draw(0..3, 0..1);
        };
        let draw_opaque = |pass: &mut wgpu::RenderPass<'_>,
                           (batches, herd): &([Batch; 3], Herd)| {
            let pipes = [Pipe::Solid, Pipe::Fading, Pipe::Cutout];
            let mut drawn = 0;
            for (pipe, batch) in pipes.into_iter().zip(batches) {
                pass.set_pipeline(pipelines.get(pipe));
                drawn += scene.draw(pass, batch);
            }
            drawn += actors.draw(pass, pipelines.get(Pipe::Actor), herd, &[Finish::Solid]);
            pass.set_pipeline(pipelines.get(Pipe::Sky));
            pass.draw(0..3, 0..1);
            if overworld && !submerged && view.star_brightness > 0.0 {
                pass.set_pipeline(pipelines.get(Pipe::Star));
                pass.set_vertex_buffer(0, self.stars.slice(..));
                pass.draw_indexed(0..self.star_quads * 6, 0, 0..1);
            }
            for (pipe, finish) in [
                (Pipe::ActorBlend, Finish::Blend),
                (Pipe::ActorGlow, Finish::Glow),
            ] {
                drawn += actors.draw(pass, pipelines.get(pipe), herd, &[finish]);
            }
            drawn
        };

        if let Some((cascades, _)) = &self.shadows.drawn {
            for (index, batches, herd) in &casts {
                let index = *index;
                let offset = index as u32 * CASCADE_STRIDE;
                let matrix = cascades[index].matrix(frame.anchor);
                queue.write_buffer(
                    &self.shadows.views,
                    u64::from(offset),
                    bytemuck::bytes_of(&matrix),
                );
                let label = ["shadow 1", "shadow 2", "shadow 3", "shadow 4"][index];
                let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                    label: Some(label),
                    depth_stencil_attachment: depth_target(&self.shadows.layers[index], Some(1.0)),
                    timestamp_writes: timing.pass(label),
                    ..wgpu::RenderPassDescriptor::default()
                });
                pass.set_bind_group(0, globals_group, &[]);
                pass.set_bind_group(1, &self.shadows.view_group, &[offset]);
                scene.bind(&mut pass);
                for (pipe, batch) in [Pipe::CastSolid, Pipe::CastCutout].into_iter().zip(batches) {
                    pass.set_pipeline(pipelines.get(pipe));
                    scene.draw(&mut pass, batch);
                }
                let solid = [Finish::Solid, Finish::Blend];
                actors.draw(&mut pass, pipelines.get(Pipe::CastActor), herd, &solid);
            }
        }

        if let Some(batches) = &reflected {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("reflection"),
                color_attachments: &[color_target(&targets.mirror_color, None, true)],
                depth_stencil_attachment: depth_target(&targets.mirror_depth, Some(0.0)),
                timestamp_writes: timing.pass("reflection"),
                ..wgpu::RenderPassDescriptor::default()
            });
            groups(&mut pass, mirror_group);
            stats.triangles += draw_opaque(&mut pass, batches);
            if clouds {
                draw_clouds(&mut pass);
            }
            drop(pass);
            let mut follow_up = |pipe, target, group, source| {
                let pipeline = pipelines.get(pipe);
                let groups = [Some(mirror_group), group, None, source];
                screen_pass(
                    encoder,
                    timing,
                    "reflection",
                    pipeline,
                    target,
                    false,
                    groups,
                );
            };
            let samples = Some(&targets.mirror_samples);
            follow_up(Pipe::Mirror, &targets.mirror[0], samples, None);
            for (level, source) in targets.mirror.iter().skip(1).zip(&targets.from_mirror) {
                follow_up(Pipe::MirrorDown, level, None, Some(source));
            }
        }

        let draw_strips = |pass: &mut wgpu::RenderPass<'_>, pipe, strips: &[specks::Quad]| {
            if strips.is_empty() {
                return;
            }
            let buffer = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("strips"),
                contents: bytemuck::cast_slice(strips),
                usage: wgpu::BufferUsages::VERTEX,
            });
            pass.set_pipeline(pipelines.get(pipe));
            pass.set_vertex_buffer(0, buffer.slice(..));
            pass.draw(0..4, 0..strips.len() as u32);
        };
        let [across_water, specks] = specks::specks(view, &frame);

        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("terrain"),
            color_attachments: &[color_target(
                &targets.color,
                enabled.then_some(&targets.opaque),
                true,
            )],
            depth_stencil_attachment: depth_target(&targets.depth, Some(0.0)),
            timestamp_writes: timing.pass("terrain"),
            ..wgpu::RenderPassDescriptor::default()
        });
        groups(&mut pass, globals_group);
        stats.triangles += draw_opaque(&mut pass, &opaque);
        draw_strips(&mut pass, Pipe::Speck, &across_water);
        drop(pass);

        let effects = view.effects;
        let globals = Some(globals_group);
        let shadow = Some(&self.shadows.group);
        let soft = enabled && (effects.ambient_occlusion || effects.light_shafts);
        if enabled {
            screen_pass(
                encoder,
                timing,
                "depth copy",
                pipelines.get(Pipe::Far),
                &targets.far,
                false,
                [globals, Some(&targets.samples), None, None],
            );
        }
        if soft {
            screen_pass(
                encoder,
                timing,
                "soft light",
                pipelines.get(Pipe::Half),
                &targets.soft[0],
                false,
                [globals, shadow, Some(&targets.scene_unblurred), None],
            );
            screen_pass(
                encoder,
                timing,
                "soft light blur",
                pipelines.get(Pipe::HalfBlur),
                &targets.soft[1],
                false,
                [globals, None, None, Some(&targets.from_soft)],
            );
        }

        let streaks = weather::streaks(view, frame.anchor);
        let lines: Vec<specks::Quad> = view
            .lines
            .iter()
            .map(|line| {
                let at = |p: [f64; 3], w: f32| {
                    let [x, y, z] = std::array::from_fn(|i| (p[i] - frame.anchor[i]) as f32);
                    [x, y, z, w]
                };
                [
                    at(line.from, line.width),
                    at(line.to, LINE_LIFT),
                    line.color,
                ]
            })
            .collect();

        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("see through"),
            color_attachments: &[color_target(&targets.color, None, false)],
            depth_stencil_attachment: depth_target(&targets.depth, None),
            timestamp_writes: timing.pass("see through"),
            ..wgpu::RenderPassDescriptor::default()
        });
        groups(&mut pass, globals_group);
        if enabled {
            pass.set_bind_group(2, &targets.scene, &[]);
            if effects.ambient_occlusion {
                pass.set_pipeline(pipelines.get(Pipe::Soften));
                pass.draw(0..3, 0..1);
            }
            pass.set_pipeline(pipelines.get(Pipe::Water));
            stats.see_through_triangles += scene.draw(&mut pass, &water);
        }
        let below = view.camera.eye[1] < view.cloud_height;
        if clouds && below {
            draw_clouds(&mut pass);
        }
        pass.set_pipeline(pipelines.get(Pipe::Glass));
        stats.see_through_triangles += scene.draw_see_through(&mut pass, !enabled);
        if clouds && !below {
            draw_clouds(&mut pass);
        }
        draw_strips(&mut pass, Pipe::Speck, &specks);
        draw_strips(&mut pass, Pipe::Fall, &streaks);
        draw_strips(&mut pass, Pipe::Line, &lines);
        drop(pass);

        screen_pass(
            encoder,
            timing,
            "resolve",
            pipelines.get(Pipe::Resolve),
            &targets.resolved,
            false,
            [globals, Some(&targets.samples), None, None],
        );
        screen_pass(
            encoder,
            timing,
            "steady",
            pipelines.get(Pipe::Steady),
            &targets.steady[turn],
            false,
            [
                globals,
                Some(&targets.samples),
                Some(&targets.scene),
                Some(&targets.from_resolved[turn]),
            ],
        );
        if enabled && effects.bloom {
            for (index, target) in targets.bloom.iter().enumerate() {
                let (pipe, source) = match index {
                    0 => (Pipe::BloomFirst, &targets.from_steady[turn]),
                    _ => (Pipe::BloomDown, &targets.from_bloom[index - 1]),
                };
                screen_pass(
                    encoder,
                    timing,
                    "bloom",
                    pipelines.get(pipe),
                    target,
                    false,
                    [globals, None, None, Some(source)],
                );
            }
            for index in (targets.bloom_from..targets.bloom.len() - 1).rev() {
                screen_pass(
                    encoder,
                    timing,
                    "bloom",
                    pipelines.get(Pipe::BloomUp),
                    &targets.bloom[index],
                    true,
                    [globals, None, None, Some(&targets.from_bloom[index + 1])],
                );
            }
        }
        screen_pass(
            encoder,
            timing,
            "present",
            pipelines.get(Pipe::Present),
            &targets.output_view,
            false,
            [globals, None, None, Some(&targets.present[turn])],
        );
        timing.finish(encoder);

        stats.ready = true;
        stats.settling = self.steady.settling() || activity.moving > 0;
        stats.visible_chunks = scene.placed.iter().filter(|chunk| chunk.visible).count();
        stats.triangles += stats.see_through_triangles;
        stats.sorted_chunks = activity.sorted;
        stats.mobs = opaque.1.mobs;
        stats.moving_chunks = activity.moving;
        for (label, time) in &self.timing.passes {
            match stats.passes.iter_mut().find(|(name, _)| name == label) {
                Some((_, total)) => *total += time,
                None => stats.passes.push((label, *time)),
            }
        }
        stats
    }

    pub fn paint(&self, pass: &mut wgpu::RenderPass<'_>) {
        if let Some(targets) = self.targets.as_ref().filter(|_| self.drawn) {
            pass.set_pipeline(&self.blit);
            pass.set_bind_group(0, &self.globals_groups[0], &[]);
            pass.set_bind_group(3, &targets.blit, &[]);
            pass.draw(0..3, 0..1);
        }
    }

    pub fn copy_viewport_to_buffer(
        &self,
        device: &wgpu::Device,
        encoder: &mut wgpu::CommandEncoder,
    ) -> Option<(wgpu::Buffer, [u32; 2], u32)> {
        let targets = self.targets.as_ref().filter(|_| self.drawn)?;
        let [width, height] = targets.size;
        let bytes_per_row = (width * 4).next_multiple_of(wgpu::COPY_BYTES_PER_ROW_ALIGNMENT);
        let buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("viewport copy"),
            size: u64::from(bytes_per_row) * u64::from(height),
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        encoder.copy_texture_to_buffer(
            targets.output.as_image_copy(),
            wgpu::TexelCopyBufferInfo {
                buffer: &buffer,
                layout: wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(bytes_per_row),
                    rows_per_image: None,
                },
            },
            targets.output.size(),
        );
        Some((buffer, targets.size, bytes_per_row))
    }
}
