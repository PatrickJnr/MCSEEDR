use eframe::egui;
use eframe::egui_wgpu::{self, wgpu};
use mcseedr_core::ActorClip;
use mcseedr_java::BlockTextures;
use mcseedr_renderer::{Camera, FrameGlobals, FrameStats, Photo, RenderChunk, VoxelRenderer};
use std::sync::{Arc, Mutex, PoisonError};

#[derive(Clone, Default)]
pub struct SharedStats(Arc<Mutex<FrameStats>>);

impl SharedStats {
    pub fn read(&self) -> FrameStats {
        self.0
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }

    fn write(&self, stats: FrameStats) {
        *self.0.lock().unwrap_or_else(PoisonError::into_inner) = stats;
    }
}

const LARGEST_SIDE: f32 = 8192.0;

pub struct PhotoOrder {
    pub lines: u32,
    pub done: Box<dyn FnOnce(Result<Photo, String>) + Send>,
}

pub type PhotoSlot = Arc<Mutex<Option<PhotoOrder>>>;

pub fn photo_size(view: [u32; 2], lines: u32) -> [u32; 2] {
    let [width, height] = view.map(|side| side.max(1) as f32);
    let lines = if lines == 0 { height } else { lines as f32 };
    let scale = (lines / height).min(LARGEST_SIDE / width.max(height));
    [width, height].map(|side| (side * scale).round() as u32)
}

pub struct ViewportCallback {
    pub ctx: egui::Context,
    pub globals: FrameGlobals,
    pub chunks: Arc<Vec<RenderChunk>>,
    pub textures: Option<Arc<BlockTextures>>,
    pub player: Option<Arc<ActorClip>>,
    pub stats: SharedStats,
    pub photo: Option<PhotoSlot>,
}

impl egui_wgpu::CallbackTrait for ViewportCallback {
    fn prepare(
        &self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        _screen_descriptor: &egui_wgpu::ScreenDescriptor,
        encoder: &mut wgpu::CommandEncoder,
        callback_resources: &mut egui_wgpu::CallbackResources,
    ) -> Vec<wgpu::CommandBuffer> {
        if let Some(renderer) = callback_resources.get_mut::<VoxelRenderer>() {
            let textures = self.textures.as_ref();
            let atlas = textures.map(|textures| &textures.atlas);
            let clip_of = |look: &Arc<str>| match &**look {
                "player" => self.player.clone(),
                _ => textures?.clip(look),
            };
            let (globals, chunks) = (&self.globals, &self.chunks);
            let slot = self.photo.as_ref();
            let slot = slot.map(|slot| slot.lock().unwrap_or_else(PoisonError::into_inner));
            if let Some(order) = slot.and_then(|mut slot| slot.take()) {
                let view = FrameGlobals {
                    size: photo_size(globals.size, order.lines),
                    exact: true,
                    chunk_animation: false,
                    ..globals.clone()
                };
                (order.done)(renderer.photograph(device, queue, &view, chunks, atlas, &clip_of));
            }
            let stats = renderer.render(device, queue, encoder, globals, chunks, atlas, &clip_of);
            let settling = stats.settling;
            self.stats.write(stats);
            if settling || textures.is_some_and(|textures| textures.clips_pending()) {
                self.ctx.request_repaint();
            }
        }
        Vec::new()
    }

    fn paint(
        &self,
        _info: egui::PaintCallbackInfo,
        render_pass: &mut wgpu::RenderPass<'static>,
        callback_resources: &egui_wgpu::CallbackResources,
    ) {
        if let Some(renderer) = callback_resources.get::<VoxelRenderer>() {
            renderer.paint(render_pass);
        }
    }
}

pub fn install_renderer(render_state: &egui_wgpu::RenderState) {
    let renderer = VoxelRenderer::new(
        &render_state.device,
        &render_state.queue,
        render_state.target_format,
    );
    render_state
        .renderer
        .write()
        .callback_resources
        .insert(renderer);
}

#[derive(Clone, Copy)]
pub struct Lens {
    pub camera: Camera,
    pub ortho: Option<f64>,
    pub ahead: [f64; 3],
    right: [f64; 3],
    up: [f64; 3],
    half: [f64; 2],
    rect: egui::Rect,
}

fn dot(a: [f64; 3], b: [f64; 3]) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

impl Lens {
    pub fn new(camera: Camera, ortho: Option<f64>, rect: egui::Rect) -> Self {
        let (ahead, right, up) = camera.basis().map_or(
            ([0.0, 0.0, 1.0], [-1.0, 0.0, 0.0], [0.0, 1.0, 0.0]),
            |basis| (basis.forward, basis.right, basis.up),
        );
        let tall = ortho.unwrap_or_else(|| (camera.fov_y_deg.to_radians() * 0.5).tan());
        let aspect = f64::from(rect.width() / rect.height().max(1.0)).max(0.1);
        Self {
            camera,
            ortho,
            ahead,
            right,
            up,
            half: [tall * aspect, tall],
            rect,
        }
    }

    pub fn slide(&self, right: f64, up: f64) -> [f64; 3] {
        std::array::from_fn(|axis| self.right[axis] * right + self.up[axis] * up)
    }

    pub fn ray(&self, at: egui::Pos2) -> ([f64; 3], [f64; 3]) {
        let from_middle = at - self.rect.center();
        let x = f64::from(from_middle.x / self.rect.width().max(1.0)) * 2.0;
        let y = f64::from(from_middle.y / self.rect.height().max(1.0)) * -2.0;
        let shift = self.slide(x * self.half[0], y * self.half[1]);
        let eye = self.camera.eye;
        if self.ortho.is_some() {
            return (
                std::array::from_fn(|axis| eye[axis] + shift[axis]),
                self.ahead,
            );
        }
        let dir: [f64; 3] = std::array::from_fn(|axis| self.ahead[axis] + shift[axis]);
        let length = dot(dir, dir).sqrt();
        (eye, dir.map(|value| value / length))
    }

    pub fn place(&self, point: [f64; 3]) -> Option<egui::Pos2> {
        let to: [f64; 3] = std::array::from_fn(|axis| point[axis] - self.camera.eye[axis]);
        let depth = dot(to, self.ahead);
        if depth < 0.05 {
            return None;
        }
        let shrink = if self.ortho.is_some() { 1.0 } else { depth };
        let x = dot(to, self.right) / (shrink * self.half[0]);
        let y = dot(to, self.up) / (shrink * self.half[1]);
        let at = self.rect.center()
            + egui::vec2(
                x as f32 * self.rect.width() * 0.5,
                y as f32 * self.rect.height() * -0.5,
            );
        self.rect.expand(8.0).contains(at).then_some(at)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn photos_keep_the_shape_of_the_view() {
        assert_eq!(photo_size([1600, 1000], 0), [1600, 1000]);
        assert_eq!(photo_size([1600, 1000], 2160), [3456, 2160]);
        assert_eq!(photo_size([1600, 900], 4320), [7680, 4320]);
        assert_eq!(photo_size([2400, 1000], 4320), [8192, 3413]);
    }

    #[test]
    fn a_screen_point_and_its_ray_agree() {
        let rect = egui::Rect::from_min_size(egui::pos2(40.0, 20.0), egui::vec2(900.0, 600.0));
        let camera = Camera::look_at([10.0, 90.0, -4.0], [60.0, 70.0, 33.0], 70.0);
        for ortho in [None, Some(48.0)] {
            let lens = Lens::new(camera, ortho, rect);
            for at in [
                rect.center(),
                egui::pos2(100.0, 90.0),
                egui::pos2(800.0, 500.0),
            ] {
                let (origin, dir) = lens.ray(at);
                let point = std::array::from_fn(|axis| origin[axis] + dir[axis] * 40.0);
                let back = lens.place(point).expect("the point is in front");
                assert!((back - at).length() < 0.01, "{at:?} came back as {back:?}");
            }
            assert!(lens.place([-90.0, 130.0, -80.0]).is_none());
        }
    }
}
