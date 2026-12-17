use anyhow::{Result, bail};
use eframe::egui;
use mcseedr_core::{
    Aspect, ChunkPos, Dimension, Edition, Seed, default_cache_dir, find, for_edition,
};
use mcseedr_java::{Java263Data, top_visible_y};
use mcseedr_renderer::{ChunkMesh, OrbitCamera, RenderOptions, mesh_chunk_cropped, render_meshes};
use std::sync::Arc;
use std::time::Instant;

const FULL_SIZE: [usize; 2] = [960, 540];
const DRAFT_SIZE: [usize; 2] = [480, 270];

#[derive(Clone, Copy, PartialEq, Eq)]
enum Quality {
    Draft,
    Full,
}

struct Scene {
    meshes: Vec<ChunkMesh>,
    chunks: usize,
    triangles: usize,
    generation_ms: f64,
    mesh_ms: f64,
    home: OrbitCamera,
}

struct RenderStats {
    width: usize,
    height: usize,
    render_ms: f64,
    opaque_triangles: usize,
    translucent_triangles: usize,
}

struct McseedrApp {
    version_key: String,
    seed_text: String,
    dimension: Dimension,
    chunk_x: i64,
    chunk_z: i64,
    radius: i32,
    orbit: OrbitCamera,
    data: Option<Arc<Java263Data>>,
    data_origin: Option<String>,
    scene: Option<Scene>,
    texture: Option<egui::TextureHandle>,
    texture_size: [usize; 2],
    render_stats: Option<RenderStats>,
    pending: Option<Quality>,
    error: Option<String>,
    notice: Option<String>,
    last_generation_note: String,
    started: bool,
}

impl McseedrApp {
    fn new() -> Self {
        Self {
            version_key: "26.3".to_string(),
            seed_text: "20261130".to_string(),
            dimension: Dimension::Overworld,
            chunk_x: 9,
            chunk_z: 2,
            radius: 2,
            orbit: OrbitCamera::new([152.5, 80.0, 40.5], 35.0, 25.0, 90.0),
            data: None,
            data_origin: None,
            scene: None,
            texture: None,
            texture_size: FULL_SIZE,
            render_stats: None,
            pending: None,
            error: None,
            notice: None,
            last_generation_note: String::new(),
            started: false,
        }
    }

    fn jar_path() -> std::path::PathBuf {
        default_cache_dir().join("26.3").join("server-26.3.jar")
    }

    fn startup(&mut self) {
        if Self::jar_path().is_file() {
            if let Err(err) = self.generate_scene(false) {
                self.error = Some(format!("{err:#}"));
            }
        } else {
            self.notice = Some(format!(
                "No 26.3 server data yet at {}. Click the load button to download the official server jar into the cache.",
                Self::jar_path().display()
            ));
        }
    }

    fn ensure_data(&mut self, allow_download: bool) -> Result<Arc<Java263Data>> {
        if let Some(data) = &self.data {
            return Ok(data.clone());
        }
        let cache = default_cache_dir();
        let data = Java263Data::open(&cache, None, allow_download)?;
        self.data_origin = Some(data.jar_origin().to_string());
        self.data = Some(data.clone());
        Ok(data)
    }

    fn generate_scene(&mut self, allow_download: bool) -> Result<()> {
        if self.version_key != "26.3" {
            bail!(
                "3D chunk generation is only wired for Java 26.3 in this build. The CLI biome and structure commands cover {} through map-only backends.",
                self.version_key
            );
        }
        let seed = Seed::parse(Edition::Java, self.seed_text.trim())
            .map_err(|err| anyhow::anyhow!(err.to_string()))?;
        let data = self.ensure_data(allow_download)?;
        let dimension = self.dimension;
        let generator = data.generator(seed, dimension)?;
        let radius = self.radius.clamp(1, 4) as i64;
        let chunk_x = self.chunk_x;
        let chunk_z = self.chunk_z;
        let start = Instant::now();
        let mut chunks = Vec::with_capacity(((radius * 2 + 1) * (radius * 2 + 1)) as usize);
        for dz in -radius..=radius {
            for dx in -radius..=radius {
                chunks.push(generator.generate(chunk_x + dx, chunk_z + dz)?);
            }
        }
        let generation_ms = start.elapsed().as_secs_f64() * 1000.0;
        let center = chunks
            .iter()
            .find(|chunk| chunk.position == ChunkPos::new(chunk_x, chunk_z))
            .ok_or_else(|| anyhow::anyhow!("center chunk was not generated"))?;
        let cut_y = (dimension == Dimension::Nether).then_some(100);
        let visible_y = top_visible_y(center, cut_y);
        let target = [
            chunk_x as f64 * 16.0 + 8.5,
            visible_y as f64 + 4.0,
            chunk_z as f64 * 16.0 + 8.5,
        ];
        let mesh_start = Instant::now();
        let meshes: Vec<ChunkMesh> = chunks
            .iter()
            .map(|chunk| mesh_chunk_cropped(chunk, cut_y))
            .collect();
        let mesh_ms = mesh_start.elapsed().as_secs_f64() * 1000.0;
        let triangles: usize = meshes.iter().map(|chunk| chunk.mesh.triangle_count()).sum();
        let home = OrbitCamera::new(target, 35.0, 25.0, 90.0 + (radius - 2) as f64 * 24.0);
        self.orbit = home;
        self.scene = Some(Scene {
            meshes,
            chunks: chunks.len(),
            triangles,
            generation_ms,
            mesh_ms,
            home,
        });
        self.last_generation_note = format!(
            "Java 26.3 terrain stage | seed {} | {} | chunk ({}, {}) radius {} | {} chunks | {} triangles | {}",
            seed.signed(),
            dimension.label(),
            chunk_x,
            chunk_z,
            radius,
            self.scene.as_ref().map(|scene| scene.chunks).unwrap_or(0),
            triangles,
            match cut_y {
                Some(limit) => format!("blocks above y={limit} hidden"),
                None => "full column".to_string(),
            }
        );
        self.error = None;
        self.notice = None;
        self.pending = Some(Quality::Full);
        Ok(())
    }

    fn render_now(&mut self, ctx: &egui::Context, size: [usize; 2]) {
        let Some(scene) = &self.scene else { return };
        let camera = self.orbit.camera();
        let options = RenderOptions::default();
        let start = Instant::now();
        let result = render_meshes(&scene.meshes, &camera, size[0], size[1], &options);
        let render_ms = start.elapsed().as_secs_f64() * 1000.0;
        let image = egui::ColorImage::from_rgb(size, &result.rgb);
        match &mut self.texture {
            Some(texture) => texture.set(image, egui::TextureOptions::LINEAR),
            None => {
                self.texture =
                    Some(ctx.load_texture("mcseedr-viewport", image, egui::TextureOptions::LINEAR));
            }
        }
        self.texture_size = size;
        self.render_stats = Some(RenderStats {
            width: result.width,
            height: result.height,
            render_ms,
            opaque_triangles: result.opaque_triangles,
            translucent_triangles: result.translucent_triangles,
        });
    }

    fn process_pending(&mut self, ctx: &egui::Context) {
        let Some(quality) = self.pending else { return };
        if self.scene.is_none() {
            self.pending = None;
            return;
        }
        let size = match quality {
            Quality::Draft => DRAFT_SIZE,
            Quality::Full => FULL_SIZE,
        };
        self.render_now(ctx, size);
        if quality == Quality::Full {
            self.pending = None;
        }
    }

    fn load_button_label(&self) -> &'static str {
        if self.data.is_none() {
            "Load 26.3 data and generate"
        } else {
            "Generate terrain"
        }
    }

    fn world_panel(&mut self, ui: &mut egui::Ui) {
        egui::ScrollArea::vertical().show(ui, |ui| {
            ui.heading("MCSEEDR");
            ui.label("Minecraft seed explorer and real terrain viewer");
            ui.separator();

            ui.label("Java version");
            let selected_label = find(Edition::Java, &self.version_key)
                .map(|entry| format!("Java {} - {}", entry.id, entry.backend))
                .unwrap_or_else(|| self.version_key.clone());
            egui::ComboBox::from_id_salt("version")
                .selected_text(selected_label)
                .width(260.0)
                .show_ui(ui, |ui| {
                    for entry in for_edition(Edition::Java) {
                        ui.selectable_value(&mut self.version_key, entry.id.to_string(), format!("Java {} ({})", entry.id, entry.backend));
                    }
                });
            if let Some(entry) = find(Edition::Java, &self.version_key) {
                ui.small(format!(
                    "Biomes: {} | Terrain: {} | Structures: {} | Features: {} | Blocks: {}",
                    entry.capability(Aspect::Biomes),
                    entry.capability(Aspect::Terrain),
                    entry.capability(Aspect::Structures),
                    entry.capability(Aspect::Features),
                    entry.capability(Aspect::BlockRendering)
                ));
                ui.small(entry.notes);
            }
            if self.version_key != "26.3" {
                ui.colored_label(
                    egui::Color32::from_rgb(235, 190, 90),
                    "3D chunk rendering is not wired for this version. Use the CLI biome and structure map commands for map-only versions.",
                );
            }
            ui.separator();

            ui.label("Seed (number or text)");
            ui.add(egui::TextEdit::singleline(&mut self.seed_text).desired_width(250.0));
            match Seed::parse(Edition::Java, self.seed_text.trim()) {
                Ok(seed) => {
                    ui.small(format!("64-bit seed: {}", seed.signed()));
                }
                Err(err) => {
                    ui.colored_label(egui::Color32::from_rgb(255, 140, 120), err.to_string());
                }
            }
            ui.separator();

            ui.label("Dimension");
            for dimension in Dimension::ALL {
                ui.radio_value(&mut self.dimension, dimension, dimension.label());
            }
            ui.separator();

            ui.label("Center chunk");
            ui.horizontal(|ui| {
                ui.label("X");
                ui.add(egui::DragValue::new(&mut self.chunk_x).range(-100_000_000..=100_000_000));
                ui.label("Z");
                ui.add(egui::DragValue::new(&mut self.chunk_z).range(-100_000_000..=100_000_000));
            });
            ui.add(egui::Slider::new(&mut self.radius, 1..=4).text("chunk radius"));
            ui.small(format!(
                "Generates {} x {} chunks around the center. Larger radii take longer.",
                self.radius * 2 + 1,
                self.radius * 2 + 1
            ));
            ui.separator();

            let enabled = self.version_key == "26.3";
            let button = ui.add_enabled(enabled, egui::Button::new(self.load_button_label()));
            if button.clicked()
                && let Err(err) = self.generate_scene(true)
            {
                self.error = Some(format!("{err:#}"));
            }
            if self.data.is_none() {
                ui.small("The first load downloads the official 26.3 server jar into the local cache. No server jar is stored in the repository.");
            } else if let Some(origin) = &self.data_origin {
                ui.small(format!("Worldgen data: {origin}"));
            }
            ui.separator();

            if let Some(error) = &self.error {
                ui.colored_label(egui::Color32::from_rgb(255, 130, 120), error);
            }
            if let Some(notice) = &self.notice {
                ui.colored_label(egui::Color32::from_rgb(240, 205, 120), notice);
            }
            ui.small("Terrain stage only: structures, features, beardifier, lighting and world spawn are not applied. Colors are temporary block map colors, not Minecraft textures.");
        });
    }

    fn camera_panel(&mut self, ui: &mut egui::Ui) {
        egui::ScrollArea::vertical().show(ui, |ui| {
            ui.heading("Camera");
            let mut changed = false;
            changed |= ui.add(egui::Slider::new(&mut self.orbit.yaw_deg, 0.0..=360.0).text("yaw")).changed();
            changed |= ui.add(egui::Slider::new(&mut self.orbit.pitch_deg, -89.0..=89.0).text("pitch")).changed();
            changed |= ui.add(egui::Slider::new(&mut self.orbit.distance, 8.0..=600.0).text("distance")).changed();
            changed |= ui.add(egui::Slider::new(&mut self.orbit.fov_y_deg, 20.0..=100.0).text("fov")).changed();
            if ui.button("Reset camera").clicked()
                && let Some(scene) = &self.scene
            {
                self.orbit = scene.home;
                changed = true;
            }
            if changed {
                self.pending = Some(Quality::Full);
            }
            ui.small("Drag in the viewport to orbit. Scroll over the viewport to zoom.");
            ui.separator();

            ui.heading("Scene");
            if let Some(scene) = &self.scene {
                ui.label(format!("Chunks: {}", scene.chunks));
                ui.label(format!("Triangles: {}", scene.triangles));
                ui.label(format!("Generation: {:.0} ms", scene.generation_ms));
                ui.label(format!("Meshing: {:.0} ms", scene.mesh_ms));
            } else {
                ui.label("No scene generated yet.");
            }
            ui.separator();

            ui.heading("Render");
            if let Some(stats) = &self.render_stats {
                ui.label(format!("Image: {} x {}", stats.width, stats.height));
                ui.label(format!("Raster time: {:.0} ms", stats.render_ms));
                ui.label(format!("Opaque triangles: {}", stats.opaque_triangles));
                ui.label(format!("Translucent triangles: {}", stats.translucent_triangles));
            } else {
                ui.label("No frame rendered yet.");
            }
            ui.small("Viewport: CPU z-buffer rasterizer presented through the wgpu egui backend. Direct GPU mesh rendering is not implemented yet.");
            ui.separator();

            if !self.last_generation_note.is_empty() {
                ui.heading("Last generated");
                ui.small(&self.last_generation_note);
            }
        });
    }

    fn viewport_panel(&mut self, ui: &mut egui::Ui) {
        let available = ui.available_size();
        let usable_height = (available.y - 24.0).max(120.0);
        let usable_width = available.x.max(120.0);
        let scale = (usable_width / 16.0).min(usable_height / 9.0);
        let size = egui::vec2(scale * 16.0, scale * 9.0);
        let mut drag_changed = false;
        let mut released = false;
        let mut zoomed = false;

        ui.vertical_centered(|ui| {
            let (rect, response) = ui.allocate_exact_size(size, egui::Sense::click_and_drag());
            if response.dragged() {
                let delta = response.drag_delta();
                self.orbit
                    .orbit(-delta.x as f64 * 0.35, -delta.y as f64 * 0.3);
                drag_changed = true;
            }
            if response.drag_stopped() {
                released = true;
            }
            if response.double_clicked()
                && let Some(scene) = &self.scene
            {
                self.orbit = scene.home;
                released = true;
            }
            let scroll = ui.input(|input| input.smooth_scroll_delta.y);
            if response.hovered() && scroll.abs() > 0.0 {
                self.orbit.zoom((-scroll as f64 * 0.002).exp());
                zoomed = true;
            }

            if drag_changed {
                self.pending = Some(Quality::Draft);
                ui.ctx().request_repaint();
            }
            if released || zoomed {
                self.pending = Some(Quality::Full);
            }

            self.process_pending(ui.ctx());

            let painter = ui.painter();
            if let Some(texture) = &self.texture {
                let uv = egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0));
                painter.image(texture.id(), rect, uv, egui::Color32::WHITE);
            } else {
                let message = if self.data.is_none() {
                    "Load the 26.3 server data to generate real terrain."
                } else {
                    "Choose a seed and chunk, then generate terrain."
                };
                painter.text(
                    rect.center(),
                    egui::Align2::CENTER_CENTER,
                    message,
                    egui::FontId::proportional(16.0),
                    egui::Color32::from_rgb(230, 235, 245),
                );
            }
        });

        ui.add_space(4.0);
        let hint = if self.scene.is_some() {
            "Drag to orbit | scroll to zoom | double-click to reset camera | terrain stage only, temporary block colors"
        } else {
            "Terrain stage only: structures, features, lighting and textures are not applied yet."
        };
        ui.horizontal_centered(|ui| {
            ui.small(hint);
        });
    }
}

impl eframe::App for McseedrApp {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        if !self.started {
            self.started = true;
            self.startup();
        }
        egui::Panel::left("world")
            .default_size(300.0)
            .resizable(true)
            .show(ui, |ui| self.world_panel(ui));
        egui::Panel::right("camera")
            .default_size(250.0)
            .resizable(true)
            .show(ui, |ui| self.camera_panel(ui));
        egui::CentralPanel::default().show(ui, |ui| self.viewport_panel(ui));
    }
}

fn main() -> eframe::Result {
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("MCSEEDR")
            .with_inner_size([1280.0, 820.0])
            .with_min_inner_size([960.0, 640.0]),
        renderer: eframe::Renderer::Wgpu,
        ..Default::default()
    };
    eframe::run_native(
        "MCSEEDR",
        options,
        Box::new(|_cc| Ok(Box::new(McseedrApp::new()))),
    )
}
