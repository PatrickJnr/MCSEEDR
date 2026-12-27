use super::*;
use egui::RichText;

const BATCH_CHUNKS: u32 = 4;
const PICTURE_SIZES: [(u32, &str, &str); 4] = [
    (0, "Window", "As large as the window"),
    (1080, "Full HD", "1080 lines"),
    (2160, "4K", "2160 lines"),
    (
        4320,
        "8K",
        "4320 lines, needs about 3 GB of graphics memory",
    ),
];

pub(super) struct Exports {
    pub(super) folder: String,
    all_versions: bool,
    chunks: u32,
    center: [i64; 2],
    job: Job<ExportProgress, ExportSummary>,
    result: Option<ExportSummary>,
    error: Option<String>,
    batch: Job<(usize, usize), SavedExport>,
    pub(super) photo: Job<(), PathBuf>,
    slot: PhotoSlot,
}

impl Default for Exports {
    fn default() -> Self {
        Self {
            folder: default_export_dir().display().to_string(),
            all_versions: false,
            chunks: 16,
            center: [0, 0],
            job: Job::default(),
            result: None,
            error: None,
            batch: Job::default(),
            photo: Job::default(),
            slot: PhotoSlot::default(),
        }
    }
}

impl Exports {
    pub(super) fn running(&self) -> bool {
        self.job.busy() || self.batch.busy()
    }

    pub(super) fn finish_picture(&mut self) {
        let slot = self.slot.lock();
        slot.unwrap_or_else(PoisonError::into_inner).take();
        self.photo.wait(Duration::from_secs(15));
    }
}

pub(super) struct SavedExport {
    exported: usize,
    failed: usize,
    folder: PathBuf,
}

fn export_config(world: &SavedSeed, chunks: u32, out: PathBuf) -> ExportConfig {
    let [x, _, z] = world.position.unwrap_or_default();
    ExportConfig {
        seed_text: world.seed.clone(),
        version: world.version.clone(),
        dimension: world.dimension,
        chunksize: chunks,
        pos: (x as i64, z as i64),
        out: Some(out),
        scale: None,
        cache_dir: None,
        jars_dir: None,
        server_jar: None,
        client_jar: None,
        allow_download: true,
        threads: None,
        time: 0.0,
        animate: false,
    }
}

fn export_saved(
    worlds: &[SavedSeed],
    folder: PathBuf,
    report: &dyn Fn((usize, usize)),
) -> Result<SavedExport, String> {
    std::fs::create_dir_all(&folder).map_err(|err| err.to_string())?;
    let mut done = SavedExport {
        exported: 0,
        failed: 0,
        folder: folder.clone(),
    };
    let mut entries = Vec::new();
    for (index, world) in worlds.iter().enumerate() {
        report((index, worlds.len()));
        let name = format!("{:02}-{}", index + 1, export_slug(&world.name));
        let picture = folder.join(format!("{name}.png"));
        let config = export_config(world, BATCH_CHUNKS, picture.clone());
        let drawn = if world.edition == Edition::Java {
            export(&config, |_| {}).map_err(|err| format!("{err:#}"))
        } else {
            Err("Bedrock worlds cannot be drawn".to_string())
        };
        let status = match drawn {
            Ok(summary) if !summary.exported.is_empty() => "ok".to_string(),
            Ok(_) => "nothing was drawn".to_string(),
            Err(error) => error,
        };
        if status == "ok" {
            done.exported += 1;
        } else {
            done.failed += 1;
        }
        let [x, _, z] = world.position.unwrap_or_default();
        let near = structure_rows_for_saved_seed(
            &world.version,
            &world.seed,
            world.dimension,
            [x, z],
            512.0,
            5,
        );
        let list = folder.join(format!("{name}-structures.json"));
        let listed =
            near.is_ok_and(|rows| std::fs::write(&list, batch_structure_rows_json(&rows)).is_ok());
        entries.push(serde_json::json!({
            "world": world,
            "status": status,
            "picture": picture,
            "structures": listed.then_some(list),
        }));
    }
    let manifest = serde_json::json!({ "version": 2, "entries": entries });
    let text = serde_json::to_string_pretty(&manifest).map_err(|err| err.to_string())?;
    std::fs::write(folder.join("batch-manifest.json"), text).map_err(|err| err.to_string())?;
    Ok(done)
}

impl McseedrApp {
    pub(super) fn take_picture(&mut self, ctx: &egui::Context) {
        let studio = self.in_studio();
        if self.exports.photo.busy() || !self.world_ready() && !studio {
            return;
        }
        self.shell.press_shutter();
        ctx.request_repaint();
        let (name, version) = match self.shell.tool {
            Some(Tool::Mobs) => (self.gallery.kind.as_str(), &self.textures_version),
            Some(Tool::Player) => ("player", &self.textures_version),
            _ => (self.loaded_seed.as_str(), &self.version_key),
        };
        let path = picture_path(&default_export_dir().join("screenshots"), name, version);
        let done = self.exports.photo.callback(ctx);
        if self.stage() == Stage::Map && !studio {
            ctx.request_screenshot(move |image| {
                thread::spawn(move || done(write_color_image_png(&image, &path).map(|()| path)));
            });
            return;
        }
        let save = move |photo: Result<Photo, String>| {
            let photo = photo?;
            let size = photo.size;
            write_picture(size, &photo.read()?, &path)?;
            Ok(path)
        };
        let order = PhotoOrder {
            lines: self.prefs.picture_lines,
            done: Box::new(move |photo| {
                thread::spawn(move || done(save(photo)));
            }),
        };
        self.order_photo(order);
    }

    pub(super) fn order_photo(&self, order: PhotoOrder) {
        *self
            .exports
            .slot
            .lock()
            .unwrap_or_else(PoisonError::into_inner) = Some(order);
    }

    pub(super) fn save_end_card(&mut self, ctx: &egui::Context) {
        let folder = default_export_dir().join("screenshots");
        let path = picture_path(&folder, "expedition", &self.version_key);
        let done = self.exports.photo.callback(ctx);
        ctx.request_screenshot(move |image| {
            thread::spawn(move || done(write_color_image_png(&image, &path).map(|()| path)));
        });
    }

    pub(super) fn photo_slot(&self) -> Option<PhotoSlot> {
        (self.shell.exposed() || self.expedition.active()).then(|| self.exports.slot.clone())
    }

    fn start_map_export(&mut self, ctx: &egui::Context) {
        let mut world = self.this_world();
        world.position = Some([
            self.exports.center[0] as f64,
            0.0,
            self.exports.center[1] as f64,
        ]);
        if self.exports.all_versions {
            world.version = "all".to_string();
            world.dimension = Dimension::Overworld;
        }
        let folder = match self.exports.folder.trim() {
            "" => default_export_dir(),
            folder => PathBuf::from(folder),
        };
        let config = export_config(&world, self.exports.chunks, folder);
        self.exports.result = None;
        self.exports.error = None;
        self.exports.job.run(ctx, move |report| {
            export(&config, report).map_err(|err| format!("{err:#}"))
        });
    }

    pub(super) fn poll_exports(&mut self) {
        match self.exports.photo.poll() {
            Some(Ok(path)) => self.shell.say_file("Picture saved", path),
            Some(Err(error)) => self
                .shell
                .warn(format!("The picture was not saved: {error}")),
            None => {}
        }
        match self.exports.job.poll() {
            Some(Ok(summary)) => {
                if let Some(last) = summary.exported.last() {
                    let count = summary.exported.len();
                    let text = if count == 1 {
                        "Map written".to_string()
                    } else {
                        format!("{count} maps written")
                    };
                    self.shell.say_file(text, last.path.clone());
                }
                self.exports.result = Some(summary);
            }
            Some(Err(error)) => self.exports.error = Some(error),
            None => {}
        }
        match self.exports.batch.poll() {
            Some(Ok(done)) => {
                let text = match done.failed {
                    0 => format!("{} worlds written", done.exported),
                    failed => format!("{} worlds written, {failed} failed", done.exported),
                };
                self.shell.say_file(text, done.folder);
            }
            Some(Err(error)) => self.shell.warn(error),
            None => {}
        }
    }

    pub(super) fn picture_panel(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        note(ui, "Saves the view as a PNG, without the interface.");
        let width = ui.available_width();
        let map = self.stage() == Stage::Map;
        ui.add_enabled_ui(!map, |ui| {
            segments(
                ui,
                &PICTURE_SIZES,
                &mut self.prefs.picture_lines,
                Some(width),
            );
        });
        let window = ctx.content_rect().size() * ctx.pixels_per_point();
        let window = [window.x, window.y].map(|side| side.round() as u32);
        let lines = if map { 0 } else { self.prefs.picture_lines };
        let [wide, tall] = photo_size(window, lines);
        note(ui, format!("{wide} x {tall} pixels"));
        let take = btn("Take a picture")
            .icon(icons::CAMERA)
            .primary()
            .tip("F2");
        let ready = self.world_ready() && !self.exports.photo.busy();
        if take.enabled(ready).width(width).clicked(ui) {
            self.take_picture(ctx);
        }
        let folder = default_export_dir().join("screenshots");
        if row(
            ui,
            icons::FOLDER_OPEN,
            "Pictures folder",
            &folder.display().to_string(),
        )
        .clicked()
        {
            let _ = std::fs::create_dir_all(&folder);
            open_folder(&folder);
        }
    }

    pub(super) fn map_export_panel(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        note(
            ui,
            "Draws this world block by block from above and saves a PNG.",
        );
        if self.saves.land().is_some() {
            let text = "The map is made from the seed. What you built is not on it.";
            note(ui, text);
        }
        let half = (ui.available_width() - 8.0) * 0.5;
        ui.horizontal(|ui| {
            let [x, z] = &mut self.exports.center;
            number_field(ui, "X", x, -30_000_000..=30_000_000, half);
            number_field(ui, "Z", z, -30_000_000..=30_000_000, half);
        });
        if btn("Use the view")
            .icon(icons::CROSSHAIR)
            .small()
            .clicked(ui)
        {
            let at = if self.stage() == Stage::Map {
                self.chart.view.center
            } else {
                let [x, _, z] = self.rig.goal().at;
                [x, z]
            };
            self.exports.center = at.map(|value| value.round() as i64);
        }
        slider(
            ui,
            "Size",
            &mut self.exports.chunks,
            2..=256,
            2.0,
            |chunks| format!("{0:.0} x {0:.0} blocks", chunks * 16.0),
        );
        toggle(
            ui,
            &mut self.exports.all_versions,
            "One picture per version",
            "Draws the Overworld in every version that is supported.",
        );
        let folder = self.exports.folder.clone();
        if row(ui, icons::FOLDER_OPEN, "Save to", &folder).clicked() {
            self.pick(Picked::ExportFolder, ctx);
        }
        let width = ui.available_width();
        let busy = self.exports.job.busy();
        let text = if busy { "Drawing" } else { "Write the map" };
        let start = btn(text).icon(icons::EXPORT).primary().width(width);
        let ready = !busy && self.edition == Edition::Java && self.seed().is_some();
        if start.enabled(ready).clicked(ui) {
            self.start_map_export(ctx);
        }
        if let Some(progress) = &self.exports.job.progress {
            let part = (progress.total > 0).then(|| progress.done as f32 / progress.total as f32);
            progress_bar(ui, part, 6.0);
            note(ui, &progress.message);
        }
        if let Some(error) = &self.exports.error {
            problem(ui, error);
        }
        if let Some(result) = &self.exports.result {
            for file in &result.exported {
                let title = format!("{}  ·  {} x {}", file.version, file.width, file.height);
                let path = file.path.display().to_string();
                if row(ui, icons::IMAGE, &title, &path).clicked() {
                    open_folder(&file.path);
                }
            }
            for failure in &result.failed {
                problem(ui, format!("{}: {}", failure.version, failure.error));
            }
        }
        section(ui, "Saved worlds");
        note(
            ui,
            "One small map and a structure list for each of your saved worlds.",
        );
        let worlds = self.saved_seeds.entries.len();
        let busy = self.exports.batch.busy();
        let text = match worlds {
            0 => "No saved worlds yet".to_string(),
            1 => "Write 1 world".to_string(),
            worlds => format!("Write {worlds} worlds"),
        };
        let all = btn(&text).icon(icons::STACK).width(width);
        if all.enabled(worlds > 0 && !busy).clicked(ui) {
            let worlds = self.saved_seeds.entries.clone();
            let folder = PathBuf::from(&self.exports.folder).join("saved-worlds");
            self.exports
                .batch
                .run(ctx, move |report| export_saved(&worlds, folder, report));
        }
        if let Some((done, total)) = self.exports.batch.progress {
            progress_bar(ui, Some(done as f32 / total.max(1) as f32), 6.0);
            ui.label(
                RichText::new(format!("{done} of {total}"))
                    .size(11.5)
                    .color(c_muted()),
            );
        }
    }
}
