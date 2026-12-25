use super::*;

const SETTLE_TIMEOUT_SECS: f32 = 60.0;

#[derive(Clone, Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
struct Shot {
    name: String,
    seed: Option<String>,
    version: Option<String>,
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
    water: Option<String>,
    theme: Option<Theme>,
    view_distance: Option<i32>,
    lod: Option<i32>,
    clean: Option<bool>,
    panel: Option<PanelKind>,
    settle: Option<f32>,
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
    frames: Vec<f32>,
    reported: u32,
    saving: Arc<AtomicBool>,
}

impl Tour {
    pub(super) fn from_env() -> Option<Self> {
        let path = std::env::var_os("MCSEEDR_TOUR")?;
        let parsed = std::fs::read_to_string(&path)
            .map_err(|err| err.to_string())
            .and_then(|text| {
                serde_json::from_str::<TourFile>(&text).map_err(|err| err.to_string())
            });
        match parsed {
            Ok(file) => Some(Self {
                out: file.out,
                shots: file.shots.into(),
                current: None,
                applied_at: Instant::now(),
                settled_at: None,
                frames: Vec::new(),
                reported: 0,
                saving: Arc::new(AtomicBool::new(false)),
            }),
            Err(err) => {
                eprintln!("TOUR FAILED {}: {err}", Path::new(&path).display());
                std::process::exit(2);
            }
        }
    }
}

impl McseedrApp {
    pub(super) fn tour_step(&mut self, ctx: &egui::Context) {
        let Some(mut tour) = self.tour.take() else {
            return;
        };
        ctx.request_repaint();
        if !tour.saving.load(Ordering::Acquire) {
            if let Some(shot) = tour.current.clone() {
                self.advance_shot(ctx, &mut tour, &shot);
            } else if let Some(shot) = tour.shots.pop_front() {
                self.apply_shot(ctx, &shot);
                tour.current = Some(shot);
                tour.applied_at = Instant::now();
                tour.settled_at = None;
                tour.reported = 0;
            } else {
                eprintln!("TOUR DONE");
                std::process::exit(0);
            }
        }
        self.tour = Some(tour);
    }

    fn advance_shot(&mut self, ctx: &egui::Context, tour: &mut Tour, shot: &Shot) {
        let waited = tour.applied_at.elapsed().as_secs_f32();
        let needs_world = !matches!(shot.panel, Some(PanelKind::Gallery | PanelKind::Player));
        let gpu = self.gpu_stats.read();
        let queued = gpu.queued_uploads;
        let status = &self.stream_status;
        let world_ready = self.world_active && status.settled() && gpu.ready && queued == 0;
        let ready = waited > 0.3
            && self.assets_ready()
            && !self.pending_load
            && (world_ready || !needs_world);
        if tour.settled_at.is_none() && (ready || waited > SETTLE_TIMEOUT_SECS) {
            tour.settled_at = Some(Instant::now());
            tour.frames.clear();
        }
        let Some(settled_at) = tour.settled_at else {
            if waited as u32 / 5 > tour.reported {
                tour.reported = waited as u32 / 5;
                eprintln!(
                    "TOUR waiting {} {waited:.0}s near={}/{} far={}/{} jobs={} uploads={queued}",
                    shot.name,
                    status.near_loaded,
                    status.near_total,
                    status.far_loaded,
                    status.far_total,
                    status.queued,
                );
            }
            return;
        };
        tour.frames.push(self.frame_ms);
        if settled_at.elapsed().as_secs_f32() < shot.settle.unwrap_or(0.6) {
            return;
        }
        let passes: Vec<String> = gpu
            .passes
            .iter()
            .map(|(name, millis)| format!("{name} {millis:.2}"))
            .collect();
        eprintln!(
            "TOUR {} ready={ready} wait={waited:.1}s frame_ms={:.2} gpu_ms={:.2} tris={} near={}/{} far={}/{} err={:?} [{}]",
            shot.name,
            median_ms(std::mem::take(&mut tour.frames)),
            gpu.passes.iter().map(|(_, millis)| millis).sum::<f32>(),
            gpu.triangles,
            status.near_loaded,
            status.near_total,
            status.far_loaded,
            status.far_total,
            self.load_error,
            passes.join(", "),
        );
        tour.current = None;
        tour.saving.store(true, Ordering::Release);
        let saving = tour.saving.clone();
        let path = tour.out.join(format!("{}.png", shot.name));
        let repaint = ctx.clone();
        ctx.request_screenshot(move |image| {
            if let Err(err) = write_color_image_png(&image, &path) {
                eprintln!("TOUR FAILED {}: {err}", path.display());
            }
            saving.store(false, Ordering::Release);
            repaint.request_repaint();
        });
    }

    fn apply_shot(&mut self, ctx: &egui::Context, shot: &Shot) {
        let mut reload = !self.world_active;
        if let Some(seed) = &shot.seed {
            reload |= *seed != self.seed_text;
            self.seed_text = seed.clone();
        }
        if let Some(version) = &shot.version {
            reload |= *version != self.version_key;
            self.version_key = version.clone();
        }
        if let Some(dimension) = shot.dim {
            reload |= dimension != self.dimension;
            self.dimension = dimension;
        }
        self.animations = true;
        self.chunk_animation = false;
        self.time_cycle = false;
        self.continuous = true;
        self.pending_auto_y = false;
        if reload {
            self.apply_world_change(ctx, false);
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
        self.rig.no_clip = true;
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
        self.time_of_day = shot.time.unwrap_or(self.time_of_day);
        self.day_counter = shot.day.unwrap_or(self.day_counter);
        self.weather = shot.weather.unwrap_or(self.weather);
        self.rain = f32::from(u8::from(self.weather));
        self.visual_effects = shot.effects.unwrap_or(self.visual_effects);
        self.view_distance = shot.view_distance.unwrap_or(self.view_distance);
        self.export_clean = shot.clean.unwrap_or(self.export_clean);
        self.smooth_lighting = shot.lighting.unwrap_or(self.smooth_lighting);
        if let Some(water) = &shot.water {
            self.water_preset = water.clone();
        }
        if let Some(range) = shot.lod {
            self.lod_enabled = range > 0;
            self.lod_range = range.max(stream::LOD_RANGE_MIN);
        }
        if let Some(theme) = shot.theme {
            self.theme = theme;
            apply_theme(ctx, theme);
        }
        self.panel_open = shot.panel.is_some();
        if let Some(panel) = shot.panel {
            self.show_panel(panel);
        }
    }
}
