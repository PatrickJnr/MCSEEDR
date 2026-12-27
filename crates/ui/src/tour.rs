use super::*;

const SETTLE_TIMEOUT_SECS: f32 = 60.0;
const DRAG_STEPS: u32 = 10;

#[derive(Clone, Deserialize)]
#[serde(rename_all = "lowercase")]
enum Act {
    Move([f32; 2]),
    Click([f32; 2]),
    Double([f32; 2]),
    Right([f32; 2]),
    Drag([f32; 4]),
    Pull([f32; 4]),
    Wheel([f32; 3]),
    Key(String),
    Hold(String, u32),
    Text(String),
    Wait(u32),
}

impl Act {
    fn frames(&self) -> Vec<Vec<egui::Event>> {
        use egui::Event;
        use egui::PointerButton::{Primary, Secondary};
        let moved = |at: [f32; 2]| Event::PointerMoved(at.into());
        let button = |at: [f32; 2], button, pressed| Event::PointerButton {
            pos: at.into(),
            button,
            pressed,
            modifiers: egui::Modifiers::NONE,
        };
        let press = |at, with| vec![vec![button(at, with, true)], vec![button(at, with, false)]];
        let click = |at, with| [vec![vec![moved(at)]], press(at, with)].concat();
        let drag = |[x0, y0, x1, y1]: [f32; 4], with| {
            let at = |step: u32| {
                let part = step as f32 / DRAG_STEPS as f32;
                [x0 + (x1 - x0) * part, y0 + (y1 - y0) * part]
            };
            let mut frames = vec![vec![moved(at(0))], vec![button(at(0), with, true)]];
            frames.extend((1..=DRAG_STEPS).map(|step| vec![moved(at(step))]));
            frames.push(vec![button(at(DRAG_STEPS), with, false)]);
            frames
        };
        match self {
            Self::Move(at) => vec![vec![moved(*at)]],
            Self::Click(at) => click(*at, Primary),
            Self::Double(at) => [click(*at, Primary), press(*at, Primary)].concat(),
            Self::Right(at) => click(*at, Secondary),
            Self::Drag(path) => drag(*path, Primary),
            Self::Pull(path) => drag(*path, Secondary),
            Self::Wheel([x, y, amount]) => vec![
                vec![moved([*x, *y])],
                vec![Event::MouseWheel {
                    unit: egui::MouseWheelUnit::Point,
                    delta: egui::vec2(0.0, *amount),
                    phase: egui::TouchPhase::Move,
                    source: egui::MouseWheelSource::Wheel,
                    modifiers: egui::Modifiers::NONE,
                }],
            ],
            Self::Key(name) => Self::Hold(name.clone(), 0).frames(),
            Self::Hold(name, frames) => {
                let (modifiers, name) = match name.strip_prefix("Ctrl+") {
                    Some(name) => (egui::Modifiers::COMMAND | egui::Modifiers::CTRL, name),
                    None => (egui::Modifiers::NONE, name.as_str()),
                };
                let Some(key) = egui::Key::from_name(name) else {
                    eprintln!("TOUR FAILED unknown key {name}");
                    return Vec::new();
                };
                let event = |pressed| Event::Key {
                    key,
                    physical_key: None,
                    pressed,
                    repeat: false,
                    modifiers,
                };
                let mut script = vec![vec![Event::ModifiersChanged(modifiers), event(true)]];
                script.resize(1 + *frames as usize, Vec::new());
                script.push(vec![
                    event(false),
                    Event::ModifiersChanged(egui::Modifiers::NONE),
                ]);
                script
            }
            Self::Text(text) => vec![vec![Event::Text(text.clone())]],
            Self::Wait(frames) => vec![Vec::new(); *frames as usize],
        }
    }
}

#[derive(Clone, Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
struct Burst {
    count: u32,
    seconds: f64,
    glide: [f64; 3],
    turn: [f64; 2],
    swaps: bool,
    rush: bool,
}

#[derive(Clone, Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
struct Shot {
    name: String,
    seed: Option<String>,
    version: Option<String>,
    edition: Option<Edition>,
    dim: Option<Dimension>,
    eye: Option<[f64; 3]>,
    orbit: Option<[f64; 4]>,
    iso: Option<[f64; 4]>,
    yaw: Option<f64>,
    pitch: Option<f64>,
    fov: Option<f64>,
    time: Option<f32>,
    clock: Option<f64>,
    day: Option<u32>,
    weather: Option<bool>,
    effects: Option<bool>,
    lighting: Option<bool>,
    brightness: Option<f32>,
    night_vision: Option<bool>,
    water: Option<String>,
    theme: Option<Theme>,
    view_distance: Option<i32>,
    lod: Option<i32>,
    clean: Option<bool>,
    panel: Option<Tool>,
    tab: u8,
    stage: Stage,
    map: Option<[f64; 3]>,
    mob: Option<String>,
    save: Option<PathBuf>,
    keys: bool,
    landmark: bool,
    #[serde(default)]
    lift: f64,
    act: Vec<Act>,
    settle: Option<f32>,
    burst: Option<Burst>,
}

#[derive(Deserialize)]
struct TourFile {
    out: PathBuf,
    shots: Vec<Shot>,
}

pub(super) struct Tour {
    out: PathBuf,
    shots: VecDeque<Shot>,
    current: Option<Shot>,
    applied_at: Instant,
    settled_at: Option<Instant>,
    script: VecDeque<Vec<egui::Event>>,
    frames: Vec<f32>,
    reported: u32,
    taken: u32,
    advance: bool,
    step: f64,
    done: bool,
    saving: Arc<AtomicBool>,
}

impl TourFile {
    fn tour(self) -> Tour {
        Tour {
            out: self.out,
            shots: self.shots.into(),
            current: None,
            applied_at: Instant::now(),
            settled_at: None,
            script: VecDeque::new(),
            frames: Vec::new(),
            reported: 0,
            taken: 0,
            advance: false,
            step: 0.0,
            done: false,
            saving: Arc::new(AtomicBool::new(false)),
        }
    }
}

impl Tour {
    #[cfg(test)]
    pub(super) fn still() -> Self {
        let (out, shots) = (PathBuf::new(), Vec::new());
        TourFile { out, shots }.tour()
    }

    pub(super) fn from_env() -> Option<Self> {
        let path = std::env::var_os("MCSEEDR_TOUR")?;
        let parsed = std::fs::read_to_string(&path)
            .map_err(|err| err.to_string())
            .and_then(|text| {
                serde_json::from_str::<TourFile>(&text).map_err(|err| err.to_string())
            });
        match parsed {
            Ok(file) => Some(file.tour()),
            Err(err) => {
                eprintln!("TOUR FAILED {}: {err}", Path::new(&path).display());
                std::process::exit(2);
            }
        }
    }

    pub(super) fn pace(&mut self) -> f64 {
        let frozen = self
            .current
            .as_ref()
            .is_some_and(|shot| shot.burst.is_some())
            && self.script.is_empty();
        if frozen {
            std::mem::take(&mut self.step)
        } else {
            1.0 / 60.0
        }
    }

    pub(super) fn feed(&mut self, raw: &mut egui::RawInput, held: bool, arrived: bool) {
        while arrived && self.script.front().is_some_and(Vec::is_empty) {
            self.script.pop_front();
        }
        let events = if held { None } else { self.script.pop_front() };
        raw.events = events.unwrap_or_default();
    }
}

impl McseedrApp {
    pub(super) fn tour_step(&mut self, ctx: &egui::Context) {
        let Some(mut tour) = self.tour.take() else {
            return;
        };
        ctx.request_repaint();
        if !tour.saving.load(Ordering::Acquire) {
            if let Some(mut shot) = tour.current.take() {
                if self.advance_shot(ctx, &mut tour, &mut shot) {
                    tour.current = Some(shot);
                }
            } else if let Some(shot) = tour.shots.pop_front() {
                self.apply_shot(ctx, &shot);
                tour.current = Some(shot);
                tour.applied_at = Instant::now();
                tour.settled_at = None;
                tour.reported = 0;
                tour.taken = 0;
            } else if !std::mem::replace(&mut tour.done, true) {
                eprintln!("TOUR DONE");
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            }
        }
        self.tour = Some(tour);
    }

    fn advance_burst(&mut self, burst: &Burst) {
        self.scene_clock = self.scene_clock.filter(|_| !burst.rush);
        self.scene_clock = self.scene_clock.map(|clock| clock + burst.seconds);
        self.prefs.chunk_animation = burst.swaps;
        let mut pose = self.rig.now();
        for (at, by) in pose.at.iter_mut().zip(burst.glide) {
            *at += by;
        }
        pose.yaw += burst.turn[0];
        pose.pitch += burst.turn[1];
        self.rig.place(self.rig.mode(), pose);
    }

    fn advance_shot(&mut self, ctx: &egui::Context, tour: &mut Tour, shot: &mut Shot) -> bool {
        if std::mem::take(&mut tour.advance)
            && let Some(burst) = &shot.burst
        {
            if self.expedition.active() {
                tour.step = burst.seconds;
            } else {
                self.advance_burst(burst);
            }
            shot.settle = Some(0.0);
            tour.applied_at = Instant::now() - Duration::from_secs(1);
            tour.settled_at = None;
            return true;
        }
        let waited = tour.applied_at.elapsed().as_secs_f32();
        let gpu = self.gpu_stats.read();
        let queued = gpu.queued_uploads;
        let status = &self.stream_status;
        let shown = if self.in_studio() {
            gpu.ready
        } else if self.stage() == Stage::Map {
            self.chart.ready()
        } else {
            let small = !self.prefs.minimap || self.shell.clean || self.chart.ready();
            self.world_active && status.settled() && gpu.ready && queued == 0 && small
        };
        let baking = self
            .textures
            .as_ref()
            .is_some_and(|textures| textures.clips_pending());
        let shown = shown && !baking && !self.gallery.busy() && !self.saves.busy();
        let rush = shot.burst.as_ref().is_some_and(|burst| burst.rush);
        let started = self.assets_ready() && !self.pending_load && self.world_active;
        let ready = started && (rush || waited > 0.3 && shown);
        let late = waited > SETTLE_TIMEOUT_SECS;
        if !ready && !late || !tour.script.is_empty() {
            tour.settled_at = None;
        } else if !shot.act.is_empty() {
            tour.script = shot.act.drain(..).flat_map(|act| act.frames()).collect();
        } else if tour.settled_at.is_none() {
            tour.settled_at = Some(Instant::now());
            tour.frames.clear();
        }
        let Some(settled_at) = tour.settled_at else {
            if waited as u32 / 5 > tour.reported {
                tour.reported = waited as u32 / 5;
                eprintln!(
                    "TOUR waiting {} {waited:.0}s near={}/{} far={}/{} jobs={} uploads={queued} frame_ms={:.1} {}",
                    shot.name,
                    status.near_loaded,
                    status.near_total,
                    status.far_loaded,
                    status.far_total,
                    status.queued,
                    self.frame_ms,
                    self.expedition.report(),
                );
            }
            return true;
        };
        tour.frames.push(self.frame_ms);
        if settled_at.elapsed().as_secs_f32() < shot.settle.unwrap_or(0.6) {
            return true;
        }
        let passes: Vec<String> = gpu
            .passes
            .iter()
            .map(|(name, millis)| format!("{name} {millis:.2}"))
            .collect();
        eprintln!(
            "TOUR {} {} at={:.0?} ready={ready} wait={waited:.1}s frame_ms={:.2} gpu_ms={:.2} tris={} near={}/{} far={}/{} err={:?} [{}]",
            shot.name,
            self.expedition.report(),
            self.rig.goal().at,
            median_ms(std::mem::take(&mut tour.frames)),
            gpu.passes.iter().map(|(_, millis)| millis).sum::<f32>(),
            gpu.triangles,
            status.near_loaded,
            status.near_total,
            status.far_loaded,
            status.far_total,
            self.trouble.shown,
            passes.join(", "),
        );
        tour.saving.store(true, Ordering::Release);
        let saving = tour.saving.clone();
        let count = shot.burst.as_ref().map_or(0, |burst| burst.count);
        let path = tour.out.join(match count {
            0 => format!("{}.png", shot.name),
            _ => format!("{}-{:02}.png", shot.name, tour.taken),
        });
        let repaint = ctx.clone();
        ctx.request_screenshot(move |image| {
            if let Err(err) = write_color_image_png(&image, &path) {
                eprintln!("TOUR FAILED {}: {err}", path.display());
            }
            saving.store(false, Ordering::Release);
            repaint.request_repaint();
        });
        tour.taken += 1;
        tour.advance = tour.taken < count;
        tour.advance
    }

    fn apply_shot(&mut self, ctx: &egui::Context, shot: &Shot) {
        if self.expedition.active() {
            if shot.landmark {
                self.stand_near_landmark();
            }
            if shot.lift > 0.0 || shot.eye.is_some() {
                let mut pose = self.rig.goal();
                pose.at = shot.eye.unwrap_or(pose.at);
                pose.at[1] += shot.lift;
                pose.yaw = shot.yaw.unwrap_or(pose.yaw);
                pose.pitch = shot.pitch.unwrap_or(pose.pitch);
                self.rig.place(CameraMode::Walk, pose);
            }
            return;
        }
        if shot.landmark {
            eprintln!("TOUR FAILED {}: no expedition is running", shot.name);
        }
        let mut reload = !self.world_active;
        if let Some(seed) = &shot.seed {
            reload |= *seed != self.seed_text;
            self.seed_text = seed.clone();
        }
        if let Some(version) = &shot.version {
            let edition = shot.edition.unwrap_or(Edition::Java);
            reload |= (edition, version) != (self.edition, &self.version_key);
            (self.edition, self.version_key) = (edition, version.clone());
        }
        if let Some(dimension) = shot.dim {
            reload |= dimension != self.dimension;
            self.dimension = dimension;
        }
        self.prefs.animations = true;
        self.prefs.chunk_animation = false;
        self.prefs.time_cycle = false;
        self.prefs.continuous = true;
        let posed = shot.eye.is_some() || shot.orbit.is_some() || shot.iso.is_some();
        if posed {
            self.landing = Landing::Done;
        } else if reload {
            self.go_home();
        }
        if reload {
            self.load(ctx, false);
        }
        let look = |mode: CameraMode, at: [f64; 3], away: f64| {
            let (yaw, pitch) = (shot.yaw.unwrap_or(35.0), shot.pitch.unwrap_or(30.0));
            let (yaw, pitch) = if mode.at_eye() {
                (yaw, pitch)
            } else {
                (yaw + 180.0, -pitch)
            };
            Pose {
                at,
                yaw,
                pitch,
                away,
            }
        };
        self.rig.no_clip = posed;
        if let Some(eye) = shot.eye {
            self.rig
                .place(CameraMode::Fly, look(CameraMode::Fly, eye, 48.0));
        }
        if let Some([x, y, z, away]) = shot.orbit {
            self.rig
                .place(CameraMode::Orbit, look(CameraMode::Orbit, [x, y, z], away));
        }
        if let Some([x, y, z, away]) = shot.iso {
            self.rig
                .place(CameraMode::Map, look(CameraMode::Map, [x, y, z], away));
        }
        self.rig.fov = shot.fov.unwrap_or(self.rig.fov);
        self.scene_clock = Some(shot.clock.unwrap_or(100.0));
        self.biomes.clear();
        self.air.iter_mut().for_each(Air::pose_again);
        self.prefs.time_of_day = shot.time.unwrap_or(self.prefs.time_of_day);
        self.day_counter = shot.day.unwrap_or(self.day_counter);
        self.prefs.weather = shot.weather.unwrap_or(self.prefs.weather);
        self.rain = f32::from(u8::from(self.prefs.weather));
        self.prefs.visual_effects = shot.effects.unwrap_or(self.prefs.visual_effects);
        self.prefs.view_distance = shot.view_distance.unwrap_or(self.prefs.view_distance);
        self.shell.clean = shot.clean.unwrap_or(self.shell.clean);
        self.prefs.smooth_lighting = shot.lighting.unwrap_or(self.prefs.smooth_lighting);
        self.prefs.brightness = shot.brightness.unwrap_or(self.prefs.brightness);
        self.prefs.night_vision = shot.night_vision.unwrap_or(self.prefs.night_vision);
        if let Some(water) = &shot.water {
            self.prefs.water_preset = water.clone();
        }
        if let Some(range) = shot.lod {
            self.prefs.lod_enabled = range > 0;
            self.prefs.lod_range = range.max(stream::LOD_RANGE_MIN);
        }
        if let Some(theme) = shot.theme {
            self.prefs.theme = theme;
            apply_theme(ctx, theme);
        }
        egui::Popup::close_all(ctx);
        self.shell.tool = None;
        if let Some(tool) = shot.panel {
            self.shell.open(tool, shot.tab);
        }
        self.shell.stage = shot.stage;
        self.shell.keys_open = shot.keys;
        if let Some([x, z, scale]) = shot.map {
            self.chart.look_at([x, z], scale);
        }
        if let Some(mob) = &shot.mob {
            self.gallery.choose(mob);
        }
        if let Some(save) = &shot.save {
            self.open_save(save.clone(), ctx);
        }
        self.prefs.turntable = false;
        self.studio.settle();
        if let (Some(yaw), Some(pitch), true) = (shot.yaw, shot.pitch, self.in_studio()) {
            self.studio.aim(yaw, pitch);
        }
    }
}
