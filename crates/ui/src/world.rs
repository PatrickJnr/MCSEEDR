use super::*;
use crate::map::Source;
use egui::RichText;

const GPU_SAMPLES: usize = 180;
const RECENT_LIMIT: usize = 12;
const FIRST_SEED: &str = "dasboot";
pub(super) const HOME_PAGE: &str = "https://github.com/PatrickJnr/MCSEEDR";

pub(super) struct VersionAssets {
    textures: Option<Arc<BlockTextures>>,
    environment: EnvironmentColors,
    pictures: Vec<(StructureKind, egui::ColorImage)>,
}

#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
struct Session {
    world: Option<SavedSeed>,
    recent: Vec<SavedSeed>,
    stage: Stage,
    camera: Option<(CameraMode, Pose)>,
    save: Option<Opened>,
}

pub(super) enum Picked {
    ImportWorlds,
    ExportWorlds,
    Skin,
    Cape,
    ExportFolder,
    Save,
    LevelDat,
    SavesFolder,
}

pub(super) fn first_world() -> (String, String) {
    let version = default_version(Edition::Java);
    (FIRST_SEED.to_string(), version.id.to_string())
}

fn watch_settings(ctx: egui::Context) -> mpsc::Receiver<()> {
    let (tell, written) = mpsc::channel();
    thread::spawn(move || {
        let path = default_ui_settings_path();
        let stamp = || {
            std::fs::metadata(&path)
                .and_then(|file| file.modified())
                .ok()
        };
        let mut last = stamp();
        loop {
            thread::sleep(Duration::from_secs(2));
            let now = stamp();
            if now != last {
                last = now;
                if tell.send(()).is_err() {
                    break;
                }
                ctx.request_repaint();
            }
        }
    });
    written
}

fn session_path() -> PathBuf {
    saved_seeds::default_user_dir().join("session.json")
}

pub(super) fn same_world(a: &SavedSeed, b: &SavedSeed) -> bool {
    (&a.seed, a.edition, &a.version) == (&b.seed, b.edition, &b.version)
}

pub(super) fn describe(world: &SavedSeed) -> String {
    format!(
        "{}  ·  {}",
        game_name(world.edition, &world.version),
        world.dimension.label()
    )
}

fn version_summary(entry: &VersionEntry) -> &'static str {
    if is_terrain(entry) {
        "Real terrain, caves, plants and buildings, made block by block with the official game files."
    } else if entry.capability(Aspect::Biomes).is_supported() {
        "Maps of biomes, heights, structures and slime chunks. There is no 3D view for this version."
    } else {
        "Only slime chunks are known for this version."
    }
}

pub(super) fn snapshot_families<'a>(
    known: &[&'a str],
    open: &'a str,
) -> Vec<(&'a str, Vec<&'a str>)> {
    let mut families: Vec<(&str, Vec<&str>)> = Vec::new();
    let missing = (!known.contains(&open)).then_some(open);
    for id in missing.into_iter().chain(known.iter().copied()) {
        let Some(release) = snapshot_release(id) else {
            continue;
        };
        match families.iter_mut().find(|(name, _)| *name == release) {
            Some((_, builds)) => builds.push(id),
            None => families.push((release, vec![id])),
        }
    }
    families
}

pub(super) fn snapshot_lines(report: &SnapshotReport) -> Vec<(String, String)> {
    let rules = report.rules;
    let first = match report.changed.is_empty() {
        true => format!("Its generator is the one of {rules}."),
        false => format!("Read with the generator of {rules}, so places can differ from the game."),
    };
    let list = |pairs: &[(String, String)]| {
        let pairs = pairs.iter().map(|(what, about)| format!("{what}: {about}"));
        pairs.collect::<Vec<_>>()
    };
    let broken = report.broken.iter();
    let broken = broken.map(|(dimension, error)| format!("{}: {error}", dimension.label()));
    let changed = format!("Parts of the generator that differ from {rules}");
    let counted = [
        ("Dimensions this MCSEEDR cannot build", broken.collect()),
        (changed.as_str(), report.changed.clone()),
        (
            "New blocks, in the shape of a similar one",
            list(&report.new_blocks),
        ),
        (
            "Things this MCSEEDR cannot read and leaves out",
            list(&report.left_out),
        ),
    ];
    let counted = counted.into_iter().filter(|(_, items)| !items.is_empty());
    let counted =
        counted.map(|(text, items)| (format!("{text}: {}", items.len()), items.join("\n")));
    std::iter::once((first, String::new()))
        .chain(counted)
        .collect()
}

impl McseedrApp {
    pub(super) fn entry(&self) -> Option<&'static VersionEntry> {
        find(self.edition, &self.version_key)
    }

    pub(super) fn has_terrain(&self) -> bool {
        self.entry().is_some_and(is_terrain)
    }

    pub(super) fn dimensions(&self) -> Vec<Dimension> {
        let Some(entry) = self.entry() else {
            return Vec::new();
        };
        [
            (Dimension::Overworld, Aspect::Overworld),
            (Dimension::Nether, Aspect::Nether),
            (Dimension::End, Aspect::End),
        ]
        .into_iter()
        .filter(|(_, aspect)| entry.capability(*aspect).is_supported())
        .map(|(dimension, _)| dimension)
        .collect()
    }

    pub(super) fn seed(&self) -> Option<Seed> {
        Seed::parse(self.edition, &self.loaded_seed).ok()
    }

    pub(super) fn world_ready(&self) -> bool {
        self.world_active || self.chart.atlas.source().is_some()
    }

    pub(super) fn streaming(&self) -> Option<Option<f32>> {
        if self.assets.busy() || self.download.busy() || self.search.flying() {
            return Some(None);
        }
        let building = self.world_active
            && self.stage() == Stage::World
            && !self.stream_status.settled()
            && !self.in_studio();
        building.then(|| Some(self.stream_status.progress()))
    }

    pub(super) fn startup(&mut self, ctx: &egui::Context) {
        thread::spawn(|| {
            let cache = ChunkDiskCache::new(&default_cache_dir(), DEFAULT_CHUNK_CACHE_BYTES);
            let _ = cache.prune_stale();
            let _ = cache.trim();
        });
        if self.tour.is_some() {
            return;
        }
        self.settings_written = watch_settings(ctx.clone());
        self.saves.recall();
        if self.prefs.update_on_launch && self.links.first.is_none() {
            self.check_updates(true, ctx);
        }
        let session: Session = std::fs::read_to_string(session_path())
            .ok()
            .and_then(|text| serde_json::from_str(&text).ok())
            .unwrap_or_default();
        self.recent = session.recent;
        self.shell.stage = session.stage;
        if let Some(world) = session.world {
            self.edition = world.edition;
            self.version_key = world.version;
            self.seed_text = world.seed;
            self.dimension = world.dimension;
        }
        self.saves.open = session.save;
        if !self.first_link(ctx) {
            self.go_home();
            self.load(ctx, false);
            if let Some((mode, pose)) = session.camera
                && pose.at.iter().all(|value| value.is_finite())
            {
                self.rig.place(mode, pose);
                self.landing = Landing::Done;
                self.chart.center_on([pose.at[0], pose.at[2]]);
            }
            self.read_save_again(ctx);
        }
        self.shell.hint();
    }

    pub(super) fn keep_session(&self) {
        if self.tour.is_some() || self.loaded_seed.is_empty() {
            return;
        }
        let session = Session {
            world: Some(self.this_world()),
            recent: self.recent.clone(),
            stage: self.shell.stage,
            camera: Some((self.rig.mode(), self.rig.goal())),
            save: self.saves.open.clone(),
        };
        let _ = write_whole(&session_path(), &session);
    }

    pub(super) fn heed_other_windows(&mut self) {
        if self.settings_written.try_iter().count() == 0 {
            return;
        }
        let Some(saved) = UiSettings::read(&default_ui_settings_path()) else {
            return;
        };
        let mut agreed = self.kept.clone();
        agreed.take_choices(&saved);
        if agreed != self.kept {
            self.prefs.take_choices(&saved);
            self.kept = agreed;
        }
    }

    pub(super) fn keep_settings(&mut self) {
        self.kept_at = Instant::now();
        if self.tour.is_some() || self.expedition.active() {
            return;
        }
        self.prefs.fov = self.rig.fov;
        self.prefs.camera_mode = self.rig.mode();
        let mut next = self.prefs.clone();
        if next.time_cycle {
            next.time_of_day = self.kept.time_of_day;
        }
        if next != self.kept {
            if let Err(error) = self.prefs.save(&default_ui_settings_path()) {
                self.shell.warn(error);
            }
            self.kept = self.prefs.clone();
        }
    }

    pub(super) fn this_world(&self) -> SavedSeed {
        SavedSeed {
            name: self.loaded_seed.clone(),
            seed: self.loaded_seed.clone(),
            edition: self.edition,
            version: self.version_key.clone(),
            dimension: self.dimension,
            position: Some(self.rig.goal().at),
        }
    }

    fn saved_index(&self) -> Option<usize> {
        let here = self.this_world();
        let entries = self.saved_seeds.entries.iter();
        entries.enumerate().find_map(|(index, world)| {
            (same_world(world, &here) && world.dimension == here.dimension).then_some(index)
        })
    }

    pub(super) fn is_saved(&self) -> bool {
        self.saved_index().is_some()
    }

    fn write_saved(&mut self) {
        if let Err(error) = self.saved_seeds.save() {
            self.shell
                .warn(format!("Could not write the saved worlds: {error}"));
        }
    }

    pub(super) fn toggle_saved(&mut self) {
        if let Some(index) = self.saved_index() {
            self.saved_seeds.remove(index);
            self.shell.say("Removed from your saved worlds");
        } else if self.loaded_seed.is_empty() {
            self.shell.warn("Load a world first");
            return;
        } else {
            self.saved_seeds.add(self.this_world());
            self.shell.say("World saved");
        }
        self.write_saved();
    }

    pub(super) fn open_world(&mut self, world: &SavedSeed, ctx: &egui::Context) {
        self.edition = world.edition;
        self.version_key = world.version.clone();
        self.seed_text = world.seed.clone();
        self.dimension = world.dimension;
        self.go_home();
        self.load(ctx, true);
        if let Some(at) = world.position {
            self.rig.place(CameraMode::Orbit, Rig::home(at));
            self.landing = Landing::Here;
            self.chart.center_on([at[0], at[2]]);
        }
    }

    pub(super) fn go_home(&mut self) {
        let height = if self.dimension == Dimension::End {
            66.0
        } else {
            80.0
        };
        self.rig
            .place(CameraMode::Orbit, Rig::home([0.5, height, 0.5]));
        self.applied_cut = None;
        self.landing = Landing::Surface;
        self.chart.center_on([0.0, 0.0]);
    }

    pub(super) fn switch_dimension(&mut self, dimension: Dimension, ctx: &egui::Context) {
        let factor = match (self.dimension, dimension) {
            (Dimension::Overworld, Dimension::Nether) => Some(1.0 / 8.0),
            (Dimension::Nether, Dimension::Overworld) => Some(8.0),
            _ => None,
        };
        self.dimension = dimension;
        let goal = self.rig.goal();
        self.go_home();
        if let Some(factor) = factor {
            let [x, _, z] = goal.at;
            let at = [x * factor, 80.0, z * factor];
            self.rig.place(CameraMode::Orbit, Rig::home(at));
            self.chart.center_on([at[0], at[2]]);
        }
        self.load(ctx, false);
    }

    fn close_world(&mut self) {
        self.streamer.stop();
        self.air = None;
        self.world_active = false;
        self.chart.atlas.open(None);
    }

    pub(super) fn load(&mut self, ctx: &egui::Context, fetch: bool) {
        self.trouble = Trouble::default();
        self.pending_load = false;
        self.search.clear();
        self.places.spawn.stop();
        self.hover = None;
        self.biomes.clear();
        self.stream_status = StreamStatus::default();
        ctx.request_repaint();
        let text = self.seed_text.trim().to_string();
        let Some(entry) = self.entry() else {
            let version = &self.version_key;
            self.shell
                .warn(format!("This MCSEEDR does not know version {version}"));
            return;
        };
        let Ok(seed) = Seed::parse(self.edition, &text) else {
            self.shell.warn("That seed cannot be read");
            return;
        };
        self.loaded_seed = text;
        self.saves.leave_for(&self.this_world());
        self.presence
            .open_world(self.edition, &self.version_key, &self.loaded_seed);
        if !self.dimensions().contains(&self.dimension) {
            self.dimension = Dimension::Overworld;
        }
        self.learn_structures(entry, ctx);
        if !is_terrain(entry) {
            self.close_world();
            self.read_assets(ctx);
            let source = Source::classic(entry, seed, self.dimension);
            self.chart.atlas.open(Some(source));
            self.remember_world();
            return;
        }
        let server = server_jar_ready(&self.version_key);
        if fetch && (server.is_none() || client_jar_ready(&self.version_key).is_none()) {
            self.close_world();
            self.fetch_jars(ctx);
            return;
        }
        let Some(jar_path) = server else {
            self.close_world();
            return;
        };
        if !self.assets_ready() {
            self.close_world();
            self.read_assets(ctx);
            self.pending_load = true;
            return;
        }
        self.air = Air::of(&self.version_key, seed, self.textures.as_deref());
        self.streamer.begin(WorldSpec {
            seed,
            dimension: self.dimension,
            version_id: self.version_key.clone(),
            cache_dir: default_cache_dir(),
            jar_path,
            textures: self.textures.clone(),
            save: self.saves.land(),
        });
        let mapped = self.streamer.world().filter(|_| !self.only_saved_land());
        let source = mapped.map(|world| Source::Jar {
            world: world.clone(),
            seed,
        });
        self.chart.atlas.open(source);
        self.world_active = true;
        self.water_auto_skip = 0;
        self.water_auto_samples.clear();
        self.remember_world();
    }

    fn remember_world(&mut self) {
        let here = SavedSeed {
            position: None,
            ..self.this_world()
        };
        self.recent.retain(|world| !same_world(world, &here));
        self.recent.insert(0, here);
        self.recent.truncate(RECENT_LIMIT);
        self.keep_session();
    }

    fn learn_structures(&mut self, entry: &'static VersionEntry, ctx: &egui::Context) {
        if self.kinds_for == entry.id {
            return;
        }
        self.kinds_job.stop();
        self.kinds = Vec::new();
        self.snapshot = None;
        self.kinds_for = entry.id;
        if !entry.capability(Aspect::Structures).is_supported() {
            return;
        }
        if !is_terrain(entry) {
            self.kinds = supported_structures(entry);
            return;
        }
        let Some(jar) = server_jar_ready(entry.id) else {
            self.kinds_for = "";
            return;
        };
        self.kinds_job.run(ctx, move |_| {
            let version = McVersion::parse(entry.id).ok_or("unknown version")?;
            let game =
                Java263Data::open_version(&default_cache_dir(), version, Some(&jar), false, None);
            let found = game.and_then(|game| Ok((game.structure_inventory()?, game)));
            let (found, game) = found.map_err(|err| format!("{err:#}"))?;
            let kinds = found.into_iter().map(|detail| detail.kind).collect();
            Ok((kinds, game.snapshot_report()))
        });
    }

    pub(super) fn model_version(&self) -> String {
        if self.has_terrain() {
            self.version_key.clone()
        } else {
            default_version(Edition::Java).id.to_string()
        }
    }

    pub(super) fn assets_ready(&self) -> bool {
        !self.assets.busy() && self.textures_version == self.model_version()
    }

    pub(super) fn read_assets(&mut self, ctx: &egui::Context) {
        let version = self.model_version();
        if self.textures_version == version {
            return;
        }
        self.textures_version = version.clone();
        self.assets.run(ctx, move |_| {
            let server = server_jar_ready(&version);
            let client = client_jar_ready(&version);
            let textures = client
                .as_deref()
                .and_then(BlockTextures::load_from_client_jar)
                .or_else(BlockTextures::load);
            let environment = McVersion::parse(&version)
                .map(|version| {
                    EnvironmentColors::open(version, server.as_deref(), client.as_deref())
                })
                .unwrap_or_default();
            let pictures = match &textures {
                Some(textures) => structure_pictures(Path::new(&textures.source)),
                None => Vec::new(),
            };
            Ok(VersionAssets {
                textures,
                environment,
                pictures,
            })
        });
    }

    pub(super) fn fetch_jars(&mut self, ctx: &egui::Context) {
        if self.download.busy() {
            return;
        }
        let version = self.model_version();
        self.download.run(ctx, move |report| {
            download_version_jars(
                &version,
                server_jar_ready(&version),
                client_jar_ready(&version),
                |progress| report(progress.message),
            )
            .map_err(|err| format!("{err:#}"))
        });
    }

    pub(super) fn pick(&mut self, what: Picked, ctx: &egui::Context) {
        if self.picker.busy() {
            return;
        }
        let dialog = rfd::FileDialog::new();
        let choose = move || {
            let path = match what {
                Picked::ImportWorlds => dialog.add_filter("Saved worlds", &["json"]).pick_file(),
                Picked::ExportWorlds => dialog
                    .add_filter("Saved worlds", &["json"])
                    .set_file_name("saved-worlds.json")
                    .save_file(),
                Picked::Skin | Picked::Cape => {
                    dialog.add_filter("Minecraft picture", &["png"]).pick_file()
                }
                Picked::LevelDat => dialog
                    .add_filter("Minecraft world", &["dat", "dat_old"])
                    .pick_file(),
                Picked::ExportFolder | Picked::Save | Picked::SavesFolder => dialog.pick_folder(),
            };
            Ok((what, path))
        };
        if cfg!(target_os = "macos") {
            self.picker.callback(ctx)(choose());
        } else {
            self.picker.run(ctx, move |_| choose());
        }
    }

    fn picked(&mut self, what: Picked, path: PathBuf, ctx: &egui::Context) {
        match what {
            Picked::ImportWorlds => match self.saved_seeds.import_from(&path) {
                Ok((added, updated)) => {
                    self.write_saved();
                    self.shell
                        .say(format!("{added} worlds added, {updated} updated"));
                }
                Err(error) => self
                    .shell
                    .warn(format!("Could not read that file: {error}")),
            },
            Picked::ExportWorlds => match self.saved_seeds.export_to(&path) {
                Ok(()) => self.shell.say_file("Saved worlds written", path),
                Err(error) => self
                    .shell
                    .warn(format!("Could not write that file: {error}")),
            },
            Picked::Skin => self.load_player_path(path, player::PlayerFileMode::Skin),
            Picked::Cape => self.load_player_path(path, player::PlayerFileMode::Cape),
            Picked::ExportFolder => self.exports.folder = path.display().to_string(),
            Picked::Save | Picked::LevelDat => self.open_save(path, ctx),
            Picked::SavesFolder => self.add_saves_folder(path, ctx),
        }
        ctx.request_repaint();
    }

    pub(super) fn poll(&mut self, ctx: &egui::Context) {
        if let Some(result) = self.assets.poll() {
            match result {
                Ok(assets) => {
                    if assets.textures.is_none() && self.has_terrain() {
                        self.shell
                            .warn("No Minecraft textures were found, so blocks are plain colours");
                    }
                    self.textures = assets.textures;
                    self.environment = assets.environment;
                    self.chart.set_pictures(assets.pictures, ctx);
                    self.apply_default_player_skin();
                }
                Err(error) => self.trouble.report(&error),
            }
            if std::mem::take(&mut self.pending_load) {
                self.load(ctx, false);
            }
        }
        if let Some(result) = self.download.poll() {
            self.textures_version.clear();
            self.kinds_for = "";
            self.load(ctx, false);
            if let Err(error) = result {
                self.trouble.report(&format!(
                    "The {} game files could not be downloaded from Mojang. Check your connection and try again. {error}",
                    self.model_version()
                ));
            }
        }
        if let Some(result) = self.kinds_job.poll() {
            match result {
                Ok((kinds, snapshot)) => {
                    self.kinds = kinds;
                    self.snapshot = snapshot;
                }
                Err(error) => self.trouble.report(&error),
            }
        }
        if let Some(result) = self.snapshot_job.poll() {
            match result {
                Ok(snapshots) => self.prefs.snapshots = snapshots,
                Err(error) => self.shell.warn(error),
            }
        }
        if let Some(Ok((what, Some(path)))) = self.picker.poll() {
            self.picked(what, path, ctx);
        }
        let dropped = ctx.input(|input| input.raw.dropped_files.clone());
        for file in dropped {
            let path = file.path().to_path_buf();
            if path.is_dir() {
                self.open_save(path, ctx);
                continue;
            }
            let kind = path.extension().and_then(|kind| kind.to_str());
            match kind.map(str::to_ascii_lowercase).as_deref() {
                Some("png") => {
                    self.shell.open(Tool::Player, 0);
                    self.picked(Picked::Skin, path, ctx);
                }
                Some("json") => self.picked(Picked::ImportWorlds, path, ctx),
                Some("dat" | "dat_old") => self.open_save(path, ctx),
                _ => self.shell.warn(
                    "Drop the folder of a world, a level.dat, a skin picture or a saved worlds file here",
                ),
            }
        }
        self.poll_saves(ctx);
        self.poll_search(ctx);
        self.poll_mobs(ctx);
        self.poll_places(ctx);
        self.poll_exports();
        self.poll_data(ctx);
        self.watch_use();
    }

    pub(super) fn frame_tick(&mut self) {
        let now = Instant::now();
        let dt = self
            .last_frame
            .map(|last| now.duration_since(last).as_secs_f32())
            .unwrap_or(0.016)
            .clamp(0.0005, 0.25);
        self.last_frame = Some(now);
        self.frame_ms = dt * 1000.0;
        self.tune_water();
        if self.prefs.time_cycle && self.prefs.animations {
            let previous = self.prefs.time_of_day;
            self.prefs.time_of_day = (previous + dt / 1200.0).rem_euclid(1.0);
            if self.prefs.time_of_day < previous {
                self.day_counter = self.day_counter.wrapping_add(1);
            }
        }
        self.frame_times.push_back(dt);
        if self.frame_times.len() > 60 {
            self.frame_times.pop_front();
        }
        let total: f32 = self.frame_times.iter().sum();
        self.fps = self.frame_times.len() as f32 / total.max(0.001);
        if self.kept_at.elapsed().as_secs_f32() > 1.5 {
            self.keep_settings();
        }
    }

    pub(super) fn water_choice(&self) -> WaterQuality {
        WaterQuality::from_label(&self.prefs.water_resolved).unwrap_or(WaterQuality::Cinematic)
    }

    fn tune_water(&mut self) {
        if self.prefs.water_preset != "auto"
            || !self.world_active
            || !self.stream_status.settled()
            || self.stage() != Stage::World
        {
            self.water_auto_samples.clear();
            return;
        }
        if self.water_auto_skip < mcseedr_renderer::AUTO_WARMUP_FRAMES {
            self.water_auto_skip += 1;
            return;
        }
        let gpu = self.gpu_stats.read();
        let gpu_ms: f32 = gpu.passes.iter().map(|(_, millis)| millis).sum();
        if gpu_ms <= 0.0 {
            return;
        }
        self.water_auto_samples.push(gpu_ms);
        if self.water_auto_samples.len() < GPU_SAMPLES {
            return;
        }
        let mut samples = std::mem::take(&mut self.water_auto_samples);
        samples.sort_by(f32::total_cmp);
        let p95 = samples[samples.len() * 95 / 100];
        let chosen = mcseedr_renderer::auto_preset_for_p95(p95, self.water_choice());
        self.prefs.water_resolved = chosen.label().to_string();
    }

    pub(super) fn version_chips(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) -> bool {
        let mut picked = None;
        let groups = [
            ("3D worlds and maps", Edition::Java, true),
            ("Maps only", Edition::Java, false),
            ("Bedrock, maps only", Edition::Bedrock, false),
        ];
        for (title, edition, terrain) in groups {
            section(ui, title);
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = egui::vec2(4.0, 4.0);
                for entry in for_edition(edition).filter(|entry| is_terrain(entry) == terrain) {
                    let on = self.edition == edition && self.version_key == entry.id;
                    let known = entry.backend != "none";
                    let tip = if known { entry.label } else { entry.notes };
                    let name = version_name(edition, entry.id);
                    let chip = btn(&name).small().on(on).tip(tip).enabled(known);
                    if chip.clicked(ui) {
                        picked = Some((edition, entry.id));
                    }
                }
            });
        }
        if let Some(id) = self.snapshot_chips(ui, ctx) {
            picked = Some((Edition::Java, id));
        }
        if let Some((edition, id)) = picked {
            self.choose_version(edition, id, ctx);
        }
        picked.is_some()
    }

    fn snapshot_chips(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) -> Option<&'static str> {
        section(ui, "Snapshots");
        let mut picked = None;
        let known: Vec<_> = self.prefs.snapshots.iter().map(String::as_str).collect();
        let families = snapshot_families(&known, &self.version_key);
        if !families
            .iter()
            .any(|(name, _)| *name == self.snapshot_family)
        {
            let own = snapshot_release(&self.version_key);
            let first = own.or(families.first().map(|(name, _)| *name));
            self.snapshot_family = first.unwrap_or_default().to_string();
        }
        let mut family = self.snapshot_family.clone();
        let busy = self.snapshot_job.busy();
        let mut ask = false;
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = egui::vec2(4.0, 4.0);
            for (name, _) in &families {
                let on = *name == family;
                if btn(name).small().on(on).clicked(ui) {
                    family = name.to_string();
                }
            }
            let tip = "Ask Mojang which snapshots there are";
            ask = match known.is_empty() {
                true => btn("Show snapshots").small().tip(tip),
                false => icon_btn(icons::ARROW_CLOCKWISE, tip).small(),
            }
            .enabled(!busy)
            .clicked(ui);
        });
        let builds = families.iter().find(|(name, _)| *name == family);
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = egui::vec2(4.0, 4.0);
            for id in builds.map_or(&[][..], |(_, builds)| builds) {
                let short = id[family.len() + 1..].replace('-', " ");
                let on = self.edition == Edition::Java && self.version_key == *id;
                if btn(&short).small().on(on).tip(id).clicked(ui) {
                    picked = find(Edition::Java, id).map(|entry| entry.id);
                }
            }
        });
        self.snapshot_family = family;
        if ask {
            let list = |_: &dyn Fn(())| list_snapshots().map_err(|err| format!("{err:#}"));
            self.snapshot_job.run(ctx, list);
        }
        picked
    }

    pub(super) fn choose_version(&mut self, edition: Edition, id: &str, ctx: &egui::Context) {
        if (edition, id) != (self.edition, self.version_key.as_str()) {
            self.edition = edition;
            self.version_key = id.to_string();
            self.land();
            self.load(ctx, false);
        }
    }

    pub(super) fn random_world(&mut self, ctx: &egui::Context) {
        self.seed_text = random_seed().to_string();
        self.go_home();
        self.load(ctx, true);
    }

    pub(super) fn version_panel(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        let Some(entry) = self.entry() else {
            return;
        };
        let title = match entry.edition {
            Edition::Java => format!("Java {}", entry.label),
            Edition::Bedrock => entry.label.to_string(),
        };
        section(ui, &title);
        note(ui, version_summary(entry)).on_hover_text(entry.notes);
        for (text, more) in self.snapshot.iter().flat_map(snapshot_lines) {
            let line = note(ui, text);
            if !more.is_empty() {
                line.on_hover_text(more);
            }
        }
        ui.add_space(4.0);
        ui.spacing_mut().item_spacing.y = 3.0;
        for aspect in ALL_ASPECTS {
            let level = entry.capability(aspect);
            ui.horizontal(|ui| {
                let (spot, _) =
                    ui.allocate_exact_size(egui::vec2(12.0, 18.0), egui::Sense::hover());
                dot(ui.painter(), spot.center(), capability_color(level));
                ui.label(aspect.label());
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let text = RichText::new(level.label()).size(11.5).color(c_muted());
                    ui.label(text).on_hover_text(level_explanation(level));
                });
            });
        }
        ui.spacing_mut().item_spacing.y = 7.0;
        self.version_chips(ui, ctx);
    }

    pub(super) fn worlds_panel(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        if let Some(seed) = self.seed() {
            let number = seed.signed().to_string();
            let title = if self.loaded_seed == number {
                "This world".to_string()
            } else {
                self.loaded_seed.clone()
            };
            let here = Row {
                icon: dimension_icon(self.dimension).into(),
                title: &title,
                detail: &number,
                on: true,
            };
            let link = self.link_here();
            let (response, (copy, share)) = here.show(ui, |ui| {
                (
                    icon_btn(icons::COPY, "Copy the seed").small().clicked(ui),
                    link_btn(&link).small().clicked(ui),
                )
            });
            if share {
                self.copy_link(link, ctx);
            } else if copy || response.on_hover_text("Copy the seed").clicked() {
                self.copy(ctx, number);
            }
        }
        let mut open: Option<SavedSeed> = None;
        let mut share: Option<String> = None;
        section(ui, "Saved worlds");
        if self.saved_seeds.entries.is_empty() {
            note(ui, "Press the star in the top bar to keep a world here.");
        }
        let mut remove = None;
        for (index, world) in self.saved_seeds.entries.iter().enumerate() {
            if let Some((editing, name)) = &mut self.renaming
                && *editing == index
            {
                let field = text_field(ui, name, f32::INFINITY, "Name");
                if field.lost_focus() {
                    let name = std::mem::take(name);
                    self.renaming = None;
                    self.saved_seeds.rename(index, &name);
                    self.write_saved();
                    break;
                }
                field.request_focus();
                continue;
            }
            let detail = if world.name == world.seed {
                describe(world)
            } else {
                format!("{}  ·  {}", world.seed, describe(world))
            };
            let line = Row {
                icon: dimension_icon(world.dimension).into(),
                title: &world.name,
                detail: &detail,
                on: false,
            };
            let mut rename = None;
            let link = link_to(world);
            let (response, _) = line.show(ui, |ui| {
                if icon_btn(icons::TRASH, "Remove").small().clicked(ui) {
                    remove = Some(index);
                }
                if icon_btn(icons::PENCIL_SIMPLE, "Rename").small().clicked(ui) {
                    rename = Some((index, world.name.clone()));
                }
                if link_btn(&link).small().clicked(ui) {
                    share = link;
                }
            });
            if response.clicked() {
                open = Some(world.clone());
            }
            if rename.is_some() {
                self.renaming = rename;
            }
        }
        if let Some(index) = remove {
            self.saved_seeds.remove(index);
            self.write_saved();
        }
        ui.horizontal(|ui| {
            if btn("Import")
                .icon(icons::DOWNLOAD_SIMPLE)
                .small()
                .clicked(ui)
            {
                self.pick(Picked::ImportWorlds, ctx);
            }
            let any = !self.saved_seeds.entries.is_empty();
            let export = btn("Export")
                .icon(icons::UPLOAD_SIMPLE)
                .small()
                .enabled(any);
            if export.clicked(ui) {
                self.pick(Picked::ExportWorlds, ctx);
            }
        });
        let here = self.this_world();
        let others = || self.recent.iter().filter(|world| !same_world(world, &here));
        if others().next().is_some() {
            section(ui, "Recent");
            for world in others().take(6) {
                let detail = describe(world);
                let line = Row {
                    icon: icons::CLOCK_COUNTER_CLOCKWISE.into(),
                    title: &world.seed,
                    detail: &detail,
                    on: false,
                };
                let link = link_to(world);
                let (response, pressed) = line.show(ui, |ui| link_btn(&link).small().clicked(ui));
                if pressed {
                    share = link;
                } else if response.clicked() {
                    open = Some(world.clone());
                }
            }
        }
        section(ui, "Famous worlds");
        for world in famous::FAMOUS_SEEDS {
            let detail = format!(
                "{}  ·  first seen in {}",
                world.version_label, world.famous_version
            );
            let line = Row {
                icon: icons::STAR.into(),
                title: world.name,
                detail: &detail,
                on: false,
            };
            let link = link_to(&world.open_at(&world.places[0]));
            let (line, pressed) = line.show(ui, |ui| link_btn(&link).small().clicked(ui));
            if pressed {
                share = link;
                continue;
            }
            let line = line.on_hover_text(format!("{}\n\n{}", world.note, world.approximate));
            let mut place = line.clicked().then(|| &world.places[0]);
            if world.places.len() > 1 {
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing = egui::vec2(4.0, 4.0);
                    for spot in world.places {
                        if btn(spot.name).small().clicked(ui) {
                            place = Some(spot);
                        }
                    }
                });
            }
            open = place.map(|place| world.open_at(place)).or(open);
        }
        if share.is_some() {
            self.copy_link(share, ctx);
        } else if let Some(world) = open {
            self.open_world(&world, ctx);
        }
    }

    pub(super) fn welcome(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        let window = ctx.content_rect();
        let free = self.free_rect(window);
        let card = egui::Rect::from_center_size(
            free.center(),
            egui::vec2(400.0_f32.min(free.width()), 230.0),
        );
        ui.scope_builder(egui::UiBuilder::new().max_rect(card), |ui| {
            float_frame(22).show(ui, |ui| {
                ui.set_width(card.width() - 46.0);
                ui.vertical_centered(|ui| self.welcome_text(ui, ctx));
            });
        });
    }

    fn welcome_text(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        self.shell.mark(ui, 64.0);
        let name = game_name(self.edition, &self.version_key);
        if self.download.busy() {
            ui.label(bold(format!("Getting {name}"), 16.0));
            let text = self.download.progress.clone();
            note(
                ui,
                text.unwrap_or_else(|| "Asking Mojang for the files".to_string()),
            );
            ui.add_space(6.0);
            progress_bar(ui, None, 6.0);
            return;
        }
        if self.assets.busy() {
            ui.label(bold(format!("Opening {name}"), 16.0));
            note(ui, "Reading blocks, models and sky from the game files");
            ui.add_space(6.0);
            progress_bar(ui, None, 6.0);
            return;
        }
        ui.label(bold(format!("{name} is not on this computer yet"), 16.0));
        note(
            ui,
            "MCSEEDR builds the world from the official game files. They come from Mojang, take about 100 MB and stay in your own cache folder.",
        );
        if let Some(error) = &self.trouble.shown {
            problem(ui, error);
        }
        ui.add_space(8.0);
        let get = btn("Download and open")
            .icon(icons::DOWNLOAD_SIMPLE)
            .primary();
        if get.width(220.0).clicked(ui) {
            self.load(ctx, true);
        }
    }
}
