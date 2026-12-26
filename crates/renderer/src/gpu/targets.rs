use super::pipelines::Layouts;
use super::textures::bind_all;
use wgpu::{TextureFormat, TextureUsages, TextureView};

pub(super) const SCENE: TextureFormat = TextureFormat::Rgba16Float;
pub(super) const DEPTH: TextureFormat = TextureFormat::Depth32Float;
pub(super) const OUTPUT: TextureFormat = TextureFormat::Rgba8Unorm;
pub(super) const SAMPLES: u32 = 4;
const PIXEL_LIMIT: f64 = 2560.0 * 1440.0;
const BLOOM_LEVELS: u32 = 6;
const MIRROR_LEVELS: u32 = 5;

pub(super) struct Targets {
    reflections: f32,
    pub(super) size: [u32; 2],
    pub(super) mirror_size: [u32; 2],
    pub(super) mirror_color: TextureView,
    pub(super) mirror_depth: TextureView,
    pub(super) mirror: Vec<TextureView>,
    pub(super) mirror_samples: wgpu::BindGroup,
    pub(super) from_mirror: Vec<wgpu::BindGroup>,
    pub(super) color: TextureView,
    pub(super) depth: TextureView,
    pub(super) opaque: TextureView,
    pub(super) far: TextureView,
    pub(super) soft: [TextureView; 2],
    pub(super) resolved: TextureView,
    pub(super) steady: [TextureView; 2],
    pub(super) bloom: Vec<TextureView>,
    pub(super) bloom_from: usize,
    pub(super) output: wgpu::Texture,
    pub(super) output_view: TextureView,
    pub(super) samples: wgpu::BindGroup,
    pub(super) scene: wgpu::BindGroup,
    pub(super) scene_unblurred: wgpu::BindGroup,
    pub(super) from_soft: wgpu::BindGroup,
    pub(super) from_resolved: [wgpu::BindGroup; 2],
    pub(super) from_steady: [wgpu::BindGroup; 2],
    pub(super) from_bloom: Vec<wgpu::BindGroup>,
    pub(super) present: [wgpu::BindGroup; 2],
    pub(super) blit: wgpu::BindGroup,
}

pub(super) fn scene_size(asked: [u32; 2]) -> [u32; 2] {
    let pixels = f64::from(asked[0]) * f64::from(asked[1]);
    let scale = (PIXEL_LIMIT / pixels.max(1.0)).sqrt().min(1.0);
    asked.map(|side| ((f64::from(side) * scale).round() as u32).max(1))
}

pub(super) fn attachment(
    device: &wgpu::Device,
    label: &str,
    [width, height]: [u32; 2],
    format: TextureFormat,
    [sample_count, mip_level_count]: [u32; 2],
    usage: TextureUsages,
) -> wgpu::Texture {
    device.create_texture(&wgpu::TextureDescriptor {
        label: Some(label),
        size: wgpu::Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        },
        mip_level_count,
        sample_count,
        dimension: wgpu::TextureDimension::D2,
        format,
        usage: TextureUsages::RENDER_ATTACHMENT | TextureUsages::TEXTURE_BINDING | usage,
        view_formats: &[],
    })
}

impl Targets {
    pub(super) fn new(
        device: &wgpu::Device,
        layouts: &Layouts,
        size: [u32; 2],
        reflections: f32,
    ) -> Self {
        let view = |label: &str, size: [u32; 2], format: TextureFormat, samples: u32| {
            attachment(
                device,
                label,
                size,
                format,
                [samples, 1],
                TextureUsages::empty(),
            )
            .create_view(&wgpu::TextureViewDescriptor::default())
        };
        let mirror_size = size.map(|side| ((side as f32 * reflections) as u32).max(1));
        let mirror_color = view("mirror samples", mirror_size, SCENE, SAMPLES);
        let mirror_depth = view("mirror depth", mirror_size, DEPTH, SAMPLES);
        let levels = MIRROR_LEVELS.min(mirror_size[0].min(mirror_size[1]).ilog2() + 1);
        let mirror_texture = attachment(
            device,
            "mirror",
            mirror_size,
            SCENE,
            [1, levels],
            TextureUsages::empty(),
        );
        let mirror_whole = mirror_texture.create_view(&wgpu::TextureViewDescriptor::default());
        let mirror: Vec<TextureView> = (0..levels)
            .map(|level| {
                mirror_texture.create_view(&wgpu::TextureViewDescriptor {
                    label: Some("mirror level"),
                    base_mip_level: level,
                    mip_level_count: Some(1),
                    ..wgpu::TextureViewDescriptor::default()
                })
            })
            .collect();
        let half = size.map(|side| side.div_ceil(2));
        let color = view("scene samples", size, SCENE, SAMPLES);
        let depth = view("depth samples", size, DEPTH, SAMPLES);
        let opaque = view("opaque scene", size, SCENE, 1);
        let far = view("scene depth", size, TextureFormat::R32Float, 1);
        let soft = ["soft light", "soft light blurred"].map(|label| view(label, half, SCENE, 1));
        let resolved = view("scene", size, SCENE, 1);
        let steady =
            ["steady scene", "steady scene swapped"].map(|label| view(label, size, SCENE, 1));
        let bloom_from = (size[1].max(1).ilog2() as usize).clamp(10, 12) - 10;
        let bloom: Vec<TextureView> = (1..=BLOOM_LEVELS + bloom_from as u32)
            .map(|level| {
                let size = size.map(|side| (side >> level).max(1));
                view("bloom", size, SCENE, 1)
            })
            .collect();
        let output = attachment(
            device,
            "viewport",
            size,
            OUTPUT,
            [1, 1],
            TextureUsages::COPY_SRC,
        );
        let output_view = output.create_view(&wgpu::TextureViewDescriptor::default());
        let blank = view("blank", [1; 2], SCENE, 1);
        let bind = |label: &str, layout: &wgpu::BindGroupLayout, views: &[&TextureView]| {
            let views = views
                .iter()
                .copied()
                .map(wgpu::BindingResource::TextureView);
            bind_all(device, label, layout, views)
        };
        let source = |from: &TextureView, extra| bind("source", &layouts.source, &[from, extra]);
        let scene = |soft: &TextureView| {
            let views = [&opaque, &far, soft, &mirror_whole];
            bind("scene", &layouts.scene, &views)
        };
        Self {
            reflections,
            samples: bind("samples", &layouts.samples, &[&depth, &color]),
            mirror_samples: bind("samples", &layouts.samples, &[&mirror_depth, &mirror_color]),
            from_mirror: mirror.iter().map(|view| source(view, &blank)).collect(),
            scene: scene(&soft[1]),
            scene_unblurred: scene(&blank),
            from_soft: source(&soft[0], &blank),
            from_resolved: [1, 0].map(|before: usize| source(&resolved, &steady[before])),
            from_steady: steady.each_ref().map(|view| source(view, &blank)),
            from_bloom: bloom.iter().map(|view| source(view, &blank)).collect(),
            present: steady
                .each_ref()
                .map(|view| source(view, &bloom[bloom_from])),
            blit: source(&output_view, &blank),
            size,
            mirror_size,
            mirror_color,
            mirror_depth,
            mirror,
            color,
            depth,
            opaque,
            far,
            soft,
            resolved,
            steady,
            bloom,
            bloom_from,
            output,
            output_view,
        }
    }

    pub(super) fn fits(&self, size: [u32; 2], reflections: f32) -> bool {
        self.size == size && self.reflections == reflections
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn large_viewports_are_rendered_smaller() {
        assert_eq!(scene_size([1440, 900]), [1440, 900]);
        assert_eq!(scene_size([3840, 2160]), [2560, 1440]);
        assert_eq!(scene_size([0, 0]), [1, 1]);
    }
}
