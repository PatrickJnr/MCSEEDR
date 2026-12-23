use eframe::egui;
use eframe::egui_wgpu::{self, wgpu};
use mcseedr_core::AtlasImage;
use mcseedr_renderer::{
    Camera, FrameGlobals, RaymarchWorld, RenderChunk, TranslucencyState, VoxelRenderer,
};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

pub struct ReadbackImage {
    pub width: u32,
    pub height: u32,
    pub bytes_per_row: u32,
    pub pixels: Vec<u8>,
    pub bgra: bool,
    pub srgb: bool,
    pub globals: FrameGlobals,
    pub camera: Camera,
}

struct PendingReadback {
    buffer: wgpu::Buffer,
    width: u32,
    height: u32,
    bytes_per_row: u32,
    bgra: bool,
    srgb: bool,
    requested: bool,
    mapped: Arc<AtomicBool>,
    failed: Arc<AtomicBool>,
    globals: FrameGlobals,
    camera: Camera,
}

#[derive(Default)]
pub struct ReadbackState {
    requested: bool,
    pending: Option<PendingReadback>,
    result: Option<Result<ReadbackImage, String>>,
}

impl ReadbackState {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn request(&mut self) {
        self.requested = true;
    }

    pub fn take_result(&mut self) -> Option<Result<ReadbackImage, String>> {
        self.result.take()
    }
}

#[derive(Clone, Debug, Default)]
pub struct GpuStats {
    pub visible_chunks: usize,
    pub gpu_chunks: usize,
    pub queued_uploads: usize,
    pub uploaded_this_frame: usize,
    pub uploaded_bytes_this_frame: u64,
    pub triangles_drawn: u64,
    pub translucent_triangles_drawn: u64,
    pub translucency: TranslucencyState,
    pub translucent_resorts: u64,
    pub animating_chunks: usize,
    pub leaving_chunks: usize,
    pub min_settle: f32,
    pub rendered_frames: u64,
    pub last_render_us: f32,
    pub upload_ms_last: f32,
    pub upload_ms_total: f32,
    pub uploaded_total: usize,
    pub ray_query_supported: bool,
    pub ray_query_active: bool,
    pub ray_query_preferred: bool,
    pub ray_query_feature_enabled: bool,
}

pub struct ViewportCallback {
    pub size_px: [u32; 2],
    pub globals: FrameGlobals,
    pub chunks: Arc<Vec<RenderChunk>>,
    pub raymarch_world: Option<Arc<RaymarchWorld>>,
    pub ray_query: bool,
    pub stats: Arc<Mutex<GpuStats>>,
    pub atlas_id: u64,
    pub atlas: Option<Arc<AtlasImage>>,
    pub readback: Arc<Mutex<ReadbackState>>,
    pub camera: Camera,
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
        let Some(renderer) = callback_resources.get_mut::<VoxelRenderer>() else {
            return Vec::new();
        };
        let started = std::time::Instant::now();
        renderer.set_ray_query_enabled(self.ray_query);
        let frame = renderer.render(
            device,
            queue,
            encoder,
            self.size_px,
            &self.globals,
            &self.chunks,
            self.raymarch_world.as_deref(),
            self.atlas_id,
            self.atlas.as_deref(),
            &self.camera,
        );
        if let Ok(mut state) = self.readback.lock() {
            if let Some(pending) = state.pending.as_mut() {
                if !pending.requested {
                    let buffer = pending.buffer.clone();
                    let mapped = pending.mapped.clone();
                    let failed = pending.failed.clone();
                    buffer
                        .slice(..)
                        .map_async(wgpu::MapMode::Read, move |result| {
                            if result.is_ok() {
                                mapped.store(true, Ordering::Release);
                            } else {
                                failed.store(true, Ordering::Release);
                            }
                        });
                    pending.requested = true;
                    let _ = device.poll(wgpu::PollType::Poll);
                } else {
                    let _ = device.poll(wgpu::PollType::Poll);
                    if pending.failed.load(Ordering::Acquire) {
                        state.result = Some(Err("readback map failed".to_string()));
                        state.pending = None;
                    } else if pending.mapped.load(Ordering::Acquire) {
                        let read = pending.buffer.slice(..).get_mapped_range();
                        match read {
                            Ok(data) => {
                                let pixels = data.to_vec();
                                drop(data);
                                pending.buffer.unmap();
                                let image = ReadbackImage {
                                    width: pending.width,
                                    height: pending.height,
                                    bytes_per_row: pending.bytes_per_row,
                                    pixels,
                                    bgra: pending.bgra,
                                    srgb: pending.srgb,
                                    globals: pending.globals.clone(),
                                    camera: pending.camera,
                                };
                                state.result = Some(Ok(image));
                                state.pending = None;
                            }
                            Err(err) => {
                                state.result = Some(Err(format!("readback failed: {err}")));
                                state.pending = None;
                            }
                        }
                    }
                }
            }
            if state.requested && state.pending.is_none() {
                state.requested = false;
                if let Some((buffer, size, bytes_per_row, bgra, srgb)) =
                    renderer.copy_viewport_to_buffer(device, encoder)
                {
                    state.pending = Some(PendingReadback {
                        buffer,
                        width: size[0],
                        height: size[1],
                        bytes_per_row,
                        bgra,
                        srgb,
                        requested: false,
                        mapped: Arc::new(AtomicBool::new(false)),
                        failed: Arc::new(AtomicBool::new(false)),
                        globals: self.globals.clone(),
                        camera: self.camera,
                    });
                } else {
                    state.result = Some(Err("viewport is not ready".to_string()));
                }
            }
        }
        if let Ok(mut stats) = self.stats.lock() {
            stats.visible_chunks = frame.visible_chunks;
            stats.gpu_chunks = frame.gpu_chunks;
            stats.queued_uploads = frame.queued_uploads;
            stats.uploaded_this_frame = frame.uploaded_this_frame;
            stats.uploaded_bytes_this_frame = frame.uploaded_bytes_this_frame;
            stats.triangles_drawn = frame.triangles_drawn;
            stats.translucent_triangles_drawn = frame.translucent_triangles_drawn;
            stats.translucency = frame.translucency;
            stats.translucent_resorts = frame.translucent_resorts;
            stats.animating_chunks = frame.animating_chunks;
            stats.leaving_chunks = frame.leaving_chunks;
            stats.min_settle = frame.min_settle;
            stats.rendered_frames += 1;
            stats.last_render_us = started.elapsed().as_secs_f32() * 1_000_000.0;
            stats.upload_ms_last = frame.upload_ms;
            if frame.uploaded_this_frame > 0 {
                stats.upload_ms_total += frame.upload_ms;
            }
            stats.uploaded_total = frame.uploaded_total;
            stats.ray_query_supported = frame.ray_query_supported;
            stats.ray_query_active = frame.ray_query_active;
            stats.ray_query_preferred = frame.ray_query_preferred;
            stats.ray_query_feature_enabled = frame.ray_query_feature_enabled;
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
