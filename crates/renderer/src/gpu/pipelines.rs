use super::targets::{DEPTH, OUTPUT, SAMPLES, SCENE};
use super::{actors, chunks};
use rayon::prelude::*;
use wgpu::{
    BindGroupLayout, BlendComponent, BlendFactor, BlendOperation, BlendState, CompareFunction,
    ShaderStages, TextureFormat, TextureSampleType,
};

pub(super) const SHADER: &str = concat!(
    include_str!("../shaders/common.wgsl"),
    include_str!("../shaders/sky.wgsl"),
    include_str!("../shaders/light.wgsl"),
    include_str!("../shaders/terrain.wgsl"),
    include_str!("../shaders/actors.wgsl"),
    include_str!("../shaders/water.wgsl"),
    include_str!("../shaders/scene.wgsl"),
    include_str!("../shaders/shadow.wgsl"),
    include_str!("../shaders/post.wgsl"),
);

pub(super) struct Layouts {
    pub(super) globals: BindGroupLayout,
    pub(super) shadow: BindGroupLayout,
    pub(super) cascade: BindGroupLayout,
    pub(super) samples: BindGroupLayout,
    pub(super) scene: BindGroupLayout,
    pub(super) source: BindGroupLayout,
    pub(super) bones: BindGroupLayout,
}

fn uniform(stages: ShaderStages, dynamic: bool) -> (ShaderStages, wgpu::BindingType) {
    let ty = wgpu::BindingType::Buffer {
        ty: wgpu::BufferBindingType::Uniform,
        has_dynamic_offset: dynamic,
        min_binding_size: None,
    };
    (stages, ty)
}

fn image(
    sample_type: TextureSampleType,
    view_dimension: wgpu::TextureViewDimension,
    multisampled: bool,
) -> (ShaderStages, wgpu::BindingType) {
    let ty = wgpu::BindingType::Texture {
        sample_type,
        view_dimension,
        multisampled,
    };
    (ShaderStages::FRAGMENT, ty)
}

impl Layouts {
    pub(super) fn new(device: &wgpu::Device) -> Self {
        let layout = |label, entries: &[(ShaderStages, wgpu::BindingType)]| {
            let entries: Vec<_> = entries
                .iter()
                .zip(0..)
                .map(|((visibility, ty), binding)| wgpu::BindGroupLayoutEntry {
                    binding,
                    visibility: *visibility,
                    ty: *ty,
                    count: None,
                })
                .collect();
            device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                label: Some(label),
                entries: &entries,
            })
        };
        let sampler = |ty| (ShaderStages::FRAGMENT, wgpu::BindingType::Sampler(ty));
        let (flat, array) = (
            wgpu::TextureViewDimension::D2,
            wgpu::TextureViewDimension::D2Array,
        );
        let smooth = image(TextureSampleType::Float { filterable: true }, flat, false);
        let exact = TextureSampleType::Float { filterable: false };
        let linear = sampler(wgpu::SamplerBindingType::Filtering);
        let mut frame = vec![uniform(ShaderStages::VERTEX_FRAGMENT, false)];
        frame.extend([smooth; 6]);
        frame.extend([linear; 3]);
        Self {
            globals: layout("frame", &frame),
            shadow: layout(
                "shadow",
                &[
                    image(TextureSampleType::Depth, array, false),
                    sampler(wgpu::SamplerBindingType::Comparison),
                ],
            ),
            cascade: layout("cascade", &[uniform(ShaderStages::VERTEX, true)]),
            samples: layout(
                "samples",
                &[
                    image(TextureSampleType::Depth, flat, true),
                    image(exact, flat, true),
                ],
            ),
            scene: layout(
                "scene",
                &[smooth, image(exact, flat, false), smooth, smooth],
            ),
            source: layout("source", &[smooth; 2]),
            bones: layout(
                "bones",
                &[(
                    ShaderStages::VERTEX,
                    wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Storage { read_only: true },
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                )],
            ),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Pipe {
    Solid,
    Fading,
    Cutout,
    Actor,
    ActorBlend,
    ActorGlow,
    Sky,
    Star,
    Soften,
    Water,
    Glass,
    Cloud,
    Speck,
    Fall,
    Line,
    CastSolid,
    CastCutout,
    CastActor,
    Far,
    Mirror,
    MirrorDown,
    Resolve,
    Steady,
    Half,
    HalfBlur,
    BloomFirst,
    BloomDown,
    BloomUp,
    Present,
}

const PIPES: [Pipe; 29] = [
    Pipe::Solid,
    Pipe::Fading,
    Pipe::Cutout,
    Pipe::Actor,
    Pipe::ActorBlend,
    Pipe::ActorGlow,
    Pipe::Sky,
    Pipe::Star,
    Pipe::Soften,
    Pipe::Water,
    Pipe::Glass,
    Pipe::Cloud,
    Pipe::Speck,
    Pipe::Fall,
    Pipe::Line,
    Pipe::CastSolid,
    Pipe::CastCutout,
    Pipe::CastActor,
    Pipe::Far,
    Pipe::Mirror,
    Pipe::MirrorDown,
    Pipe::Resolve,
    Pipe::Steady,
    Pipe::Half,
    Pipe::HalfBlur,
    Pipe::BloomFirst,
    Pipe::BloomDown,
    Pipe::BloomUp,
    Pipe::Present,
];

pub(super) struct Pipelines(Vec<wgpu::RenderPipeline>);

struct Recipe<'a> {
    vertex: &'a str,
    fragment: Option<&'a str>,
    groups: [Option<&'a BindGroupLayout>; 4],
    buffers: &'a [Option<wgpu::VertexBufferLayout<'a>>],
    strip: bool,
    cull: bool,
    format: Option<TextureFormat>,
    blend: Option<BlendState>,
    depth: Option<(bool, CompareFunction)>,
    casts: bool,
    samples: u32,
    constants: &'a [(&'a str, f64)],
}

const fn mix(src_factor: BlendFactor, dst_factor: BlendFactor) -> BlendState {
    let part = BlendComponent {
        src_factor,
        dst_factor,
        operation: BlendOperation::Add,
    };
    BlendState {
        color: part,
        alpha: part,
    }
}

const ADD: BlendState = mix(BlendFactor::One, BlendFactor::One);
const OVER: BlendState = mix(BlendFactor::SrcAlpha, BlendFactor::OneMinusSrcAlpha);
const MULTIPLY: BlendState = BlendState {
    color: mix(BlendFactor::Dst, BlendFactor::Zero).color,
    alpha: mix(BlendFactor::Zero, BlendFactor::Zero).alpha,
};
const VEIL: BlendState = BlendState {
    color: OVER.color,
    alpha: mix(BlendFactor::Zero, BlendFactor::One).alpha,
};
const FLEETING: BlendState = BlendState {
    color: OVER.color,
    alpha: mix(BlendFactor::One, BlendFactor::OneMinusSrcAlpha).alpha,
};

fn build(
    device: &wgpu::Device,
    module: &wgpu::ShaderModule,
    label: &str,
    recipe: &Recipe<'_>,
) -> wgpu::RenderPipeline {
    let used = recipe
        .groups
        .iter()
        .rposition(Option::is_some)
        .map_or(0, |last| last + 1);
    let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
        label: Some(label),
        bind_group_layouts: &recipe.groups[..used],
        immediate_size: 0,
    });
    let options = wgpu::PipelineCompilationOptions {
        constants: recipe.constants,
        ..wgpu::PipelineCompilationOptions::default()
    };
    let targets = [recipe.format.map(|format| wgpu::ColorTargetState {
        format,
        blend: recipe.blend,
        write_mask: wgpu::ColorWrites::ALL,
    })];
    device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some(label),
        layout: Some(&layout),
        vertex: wgpu::VertexState {
            module,
            entry_point: Some(recipe.vertex),
            compilation_options: options.clone(),
            buffers: recipe.buffers,
        },
        primitive: wgpu::PrimitiveState {
            topology: if recipe.strip {
                wgpu::PrimitiveTopology::TriangleStrip
            } else {
                wgpu::PrimitiveTopology::TriangleList
            },
            cull_mode: recipe.cull.then_some(wgpu::Face::Back),
            ..wgpu::PrimitiveState::default()
        },
        depth_stencil: recipe
            .depth
            .map(|(write, compare)| wgpu::DepthStencilState {
                format: DEPTH,
                depth_write_enabled: Some(write),
                depth_compare: Some(compare),
                stencil: wgpu::StencilState::default(),
                bias: wgpu::DepthBiasState {
                    constant: if recipe.casts { 2 } else { 0 },
                    slope_scale: if recipe.casts { 2.0 } else { 0.0 },
                    clamp: 0.0,
                },
            }),
        multisample: wgpu::MultisampleState {
            count: recipe.samples,
            ..wgpu::MultisampleState::default()
        },
        fragment: recipe.fragment.map(|entry| wgpu::FragmentState {
            module,
            entry_point: Some(entry),
            compilation_options: options,
            targets: if recipe.format.is_some() {
                &targets
            } else {
                &[]
            },
        }),
        multiview_mask: None,
        cache: None,
    })
}

fn instances(attributes: &[wgpu::VertexAttribute]) -> [Option<wgpu::VertexBufferLayout<'_>>; 1] {
    [Some(wgpu::VertexBufferLayout {
        array_stride: 48,
        step_mode: wgpu::VertexStepMode::Instance,
        attributes,
    })]
}

impl Pipelines {
    pub(super) fn new(
        device: &wgpu::Device,
        module: &wgpu::ShaderModule,
        layouts: &Layouts,
        effects: bool,
    ) -> Self {
        let build = |pipe: &Pipe| Self::create(device, module, layouts, effects, *pipe);
        Self(PIPES.par_iter().map(build).collect())
    }

    pub(super) fn get(&self, pipe: Pipe) -> &wgpu::RenderPipeline {
        &self.0[pipe as usize]
    }

    fn create(
        device: &wgpu::Device,
        module: &wgpu::ShaderModule,
        layouts: &Layouts,
        effects: bool,
        pipe: Pipe,
    ) -> wgpu::RenderPipeline {
        let look = [("EFFECTS", f64::from(u8::from(effects)))];
        let bloom = [("BLOOM_FIRST", 1.0)];
        let blocks = chunks::vertex_layouts();
        let actors = actors::vertex_layouts();
        let star = wgpu::vertex_attr_array![0 => Float32x3, 1 => Float32];
        let stars = [Some(wgpu::VertexBufferLayout {
            array_stride: 16,
            step_mode: wgpu::VertexStepMode::Vertex,
            attributes: &star,
        })];
        let triple = wgpu::vertex_attr_array![0 => Float32x4, 1 => Float32x4, 2 => Float32x4];
        let strips = instances(&triple);
        let globals = Some(&layouts.globals);
        let shadow = Some(&layouts.shadow);
        let cascade = Some(&layouts.cascade);
        let samples = Some(&layouts.samples);
        let scene = Some(&layouts.scene);
        let source = Some(&layouts.source);
        let bones = Some(&layouts.bones);
        let (nearer, farther) = (CompareFunction::Greater, CompareFunction::GreaterEqual);
        let surface = Recipe {
            vertex: "vs_block",
            fragment: Some("fs_solid"),
            groups: [globals, shadow, None, None],
            buffers: &blocks,
            strip: false,
            cull: true,
            format: Some(SCENE),
            blend: None,
            depth: Some((true, farther)),
            casts: false,
            samples: SAMPLES,
            constants: &look,
        };
        let screen = Recipe {
            vertex: "vs_far",
            groups: [globals, None, None, None],
            buffers: &[],
            cull: false,
            depth: None,
            samples: 1,
            ..surface
        };
        let effect = Recipe {
            groups: [globals, None, None, None],
            buffers: &strips,
            strip: true,
            cull: false,
            blend: Some(FLEETING),
            depth: Some((false, nearer)),
            ..surface
        };
        let cast = Recipe {
            vertex: "vs_cast_block",
            fragment: Some("fs_cast"),
            groups: [globals, cascade, None, None],
            cull: false,
            format: None,
            depth: Some((true, CompareFunction::LessEqual)),
            casts: true,
            samples: 1,
            ..surface
        };
        let actor = Recipe {
            vertex: "vs_actor",
            fragment: Some("fs_actor"),
            groups: [globals, shadow, None, bones],
            buffers: &actors,
            cull: false,
            ..surface
        };
        let recipe = match pipe {
            Pipe::Solid => surface,
            Pipe::Fading => Recipe {
                fragment: Some("fs_fading"),
                ..surface
            },
            Pipe::Cutout => Recipe {
                fragment: Some("fs_cutout"),
                ..surface
            },
            Pipe::Actor => actor,
            Pipe::ActorBlend => Recipe {
                fragment: Some("fs_actor_blend"),
                blend: Some(VEIL),
                ..actor
            },
            Pipe::ActorGlow => Recipe {
                fragment: Some("fs_actor_glow"),
                blend: Some(ADD),
                depth: Some((false, nearer)),
                ..actor
            },
            Pipe::Sky => Recipe {
                fragment: Some("fs_sky"),
                depth: Some((false, farther)),
                samples: SAMPLES,
                ..screen
            },
            Pipe::Star => Recipe {
                vertex: "vs_star",
                fragment: Some("fs_star"),
                groups: [globals, None, None, None],
                buffers: &stars,
                cull: false,
                blend: Some(ADD),
                depth: Some((false, farther)),
                ..surface
            },
            Pipe::Soften => Recipe {
                fragment: Some("fs_soften"),
                groups: [globals, None, scene, None],
                blend: Some(MULTIPLY),
                depth: Some((false, CompareFunction::Always)),
                samples: SAMPLES,
                ..screen
            },
            Pipe::Water => Recipe {
                vertex: "vs_water",
                fragment: Some("fs_water"),
                groups: [globals, shadow, scene, None],
                cull: false,
                ..surface
            },
            Pipe::Glass => Recipe {
                fragment: Some("fs_translucent"),
                cull: false,
                blend: Some(VEIL),
                depth: Some((false, nearer)),
                ..surface
            },
            Pipe::Cloud => Recipe {
                fragment: Some(if effects { "fs_cloud_lit" } else { "fs_cloud" }),
                groups: [globals, None, effects.then_some(scene).flatten(), None],
                blend: Some(VEIL),
                depth: Some((false, nearer)),
                samples: SAMPLES,
                ..screen
            },
            Pipe::Speck => Recipe {
                vertex: "vs_speck",
                fragment: Some("fs_speck"),
                groups: [globals, shadow, None, None],
                ..effect
            },
            Pipe::Fall => Recipe {
                vertex: "vs_fall",
                fragment: Some("fs_fall"),
                ..effect
            },
            Pipe::Line => Recipe {
                vertex: "vs_line",
                fragment: Some("fs_line"),
                blend: Some(VEIL),
                ..effect
            },
            Pipe::CastSolid => Recipe {
                fragment: None,
                ..cast
            },
            Pipe::CastCutout => cast,
            Pipe::CastActor => Recipe {
                vertex: "vs_cast_actor",
                fragment: Some("fs_cast_actor"),
                groups: [globals, cascade, None, bones],
                buffers: &actors,
                ..cast
            },
            Pipe::Far => Recipe {
                fragment: Some("fs_depth"),
                groups: [globals, samples, None, None],
                format: Some(TextureFormat::R32Float),
                ..screen
            },
            Pipe::Mirror => Recipe {
                fragment: Some("fs_mirror"),
                groups: [globals, samples, None, None],
                ..screen
            },
            Pipe::MirrorDown => Recipe {
                fragment: Some("fs_mirror_down"),
                groups: [globals, None, None, source],
                ..screen
            },
            Pipe::Resolve => Recipe {
                fragment: Some("fs_resolve"),
                groups: [globals, samples, None, None],
                ..screen
            },
            Pipe::Steady => Recipe {
                fragment: Some("fs_steady"),
                groups: [globals, samples, scene, source],
                ..screen
            },
            Pipe::Half => Recipe {
                fragment: Some("fs_half"),
                groups: [globals, shadow, scene, None],
                ..screen
            },
            Pipe::HalfBlur => Recipe {
                fragment: Some("fs_half_blur"),
                groups: [globals, None, None, source],
                ..screen
            },
            Pipe::BloomFirst => Recipe {
                fragment: Some("fs_bloom_down"),
                groups: [globals, None, None, source],
                constants: &bloom,
                ..screen
            },
            Pipe::BloomDown => Recipe {
                fragment: Some("fs_bloom_down"),
                groups: [globals, None, None, source],
                ..screen
            },
            Pipe::BloomUp => Recipe {
                fragment: Some("fs_bloom_up"),
                groups: [globals, None, None, source],
                blend: Some(ADD),
                ..screen
            },
            Pipe::Present => Recipe {
                fragment: Some("fs_present"),
                groups: [globals, None, None, source],
                format: Some(OUTPUT),
                ..screen
            },
        };
        build(device, module, &format!("{pipe:?}"), &recipe)
    }
}

pub(super) fn blit(
    device: &wgpu::Device,
    module: &wgpu::ShaderModule,
    layouts: &Layouts,
    format: TextureFormat,
) -> wgpu::RenderPipeline {
    let linear = [("BLIT_LINEAR", f64::from(u8::from(format.is_srgb())))];
    let recipe = Recipe {
        vertex: "vs_far",
        fragment: Some("fs_blit"),
        groups: [Some(&layouts.globals), None, None, Some(&layouts.source)],
        buffers: &[],
        strip: false,
        cull: false,
        format: Some(format),
        blend: None,
        depth: None,
        casts: false,
        samples: 1,
        constants: &linear,
    };
    build(device, module, "blit", &recipe)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shaders_validate() {
        let module = naga::front::wgsl::parse_str(SHADER)
            .unwrap_or_else(|error| panic!("{}", error.emit_to_string(SHADER)));
        naga::valid::Validator::new(
            naga::valid::ValidationFlags::all(),
            naga::valid::Capabilities::MULTISAMPLED_SHADING,
        )
        .validate(&module)
        .unwrap_or_else(|error| panic!("{}", error.emit_to_string(SHADER)));
    }

    #[test]
    fn pipes_are_listed_in_order() {
        for (index, pipe) in PIPES.iter().enumerate() {
            assert_eq!(*pipe as usize, index);
        }
    }
}
