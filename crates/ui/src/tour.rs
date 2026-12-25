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
    day: Option<u32>,
    weather: Option<bool>,
    ray: Option<bool>,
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
        let queued = self
            .gpu_stats
            .lock()
            .map(|stats| stats.queued_uploads)
            .unwrap_or(0);
        let status = &self.stream_status;
        let world_ready = self.world_active
            && status.near_total > 0
            && status.near_loaded >= status.near_total
            && status.lod_loaded >= status.lod_total
            && !status.busy
            && queued == 0;
        let ready = waited > 0.3
            && self.textures_ready()
            && !self.pending_start_load
            && self.pending_apply_world.is_none()
            && (world_ready || !needs_world);
        if tour.settled_at.is_none() && (ready || waited > SETTLE_TIMEOUT_SECS) {
            tour.settled_at = Some(Instant::now());
            tour.frames.clear();
        }
        let Some(settled_at) = tour.settled_at else {
            if waited as u32 / 5 > tour.reported {
                tour.reported = waited as u32 / 5;
                eprintln!(
                    "TOUR waiting {} {waited:.0}s near={}/{} lod={}/{} busy={} jobs={} uploads={queued}",
                    shot.name,
                    status.near_loaded,
                    status.near_total,
                    status.lod_loaded,
                    status.lod_total,
                    status.busy,
                    status.queued_jobs,
                );
            }
            return;
        };
        tour.frames.push(self.frame_ms);
        if settled_at.elapsed().as_secs_f32() < shot.settle.unwrap_or(0.6) {
            return;
        }
        let gpu = self
            .gpu_stats
            .lock()
            .map(|stats| stats.clone())
            .unwrap_or_default();
        eprintln!(
            "TOUR {} ready={ready} wait={waited:.1}s frame_ms={:.2} tris={} near={}/{} lod={}/{} err={:?}",
            shot.name,
            median_ms(std::mem::take(&mut tour.frames)),
            gpu.triangles_drawn,
            self.stream_status.near_loaded,
            self.stream_status.near_total,
            self.stream_status.lod_loaded,
            self.stream_status.lod_total,
            self.stream_status.last_error,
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
        if let Some(eye) = shot.eye {
            self.iso_enabled = false;
            self.camera_mode = CameraMode::Fly;
            self.fly_no_clip = true;
            self.fly_pos = eye;
        }
        if let Some([x, y, z, distance]) = shot.orbit {
            self.iso_enabled = false;
            self.camera_mode = CameraMode::Orbit;
            self.orbit_target = [x, y, z];
            self.orbit_distance = distance;
        }
        if let Some([x, y, z, scale]) = shot.iso {
            self.iso_enabled = true;
            self.iso_target = [x, y, z];
            self.iso_scale = scale;
        }
        if let Some(yaw) = shot.yaw {
            self.fly_yaw = yaw;
            self.orbit_yaw = yaw;
            self.iso_yaw = yaw;
        }
        if let Some(pitch) = shot.pitch {
            self.fly_pitch = pitch;
            self.orbit_pitch = pitch;
            self.iso_pitch = pitch;
        }
        self.orbit_goal_target = self.orbit_target;
        self.orbit_goal_distance = self.orbit_distance;
        self.orbit_goal_yaw = self.orbit_yaw;
        self.orbit_goal_pitch = self.orbit_pitch;
        self.iso_goal_target = self.iso_target;
        self.iso_goal_scale = self.iso_scale;
        self.iso_goal_yaw = self.iso_yaw;
        self.iso_goal_pitch = self.iso_pitch;
        self.fov = shot.fov.unwrap_or(self.fov);
        self.time_of_day = shot.time.unwrap_or(self.time_of_day);
        self.day_counter = shot.day.unwrap_or(self.day_counter);
        self.weather = shot.weather.unwrap_or(self.weather);
        self.raymarch = shot.ray.unwrap_or(self.raymarch);
        self.visual_effects = shot.effects.unwrap_or(self.visual_effects);
        self.view_distance = shot.view_distance.unwrap_or(self.view_distance);
        self.export_clean = shot.clean.unwrap_or(self.export_clean);
        if let Some(full) = shot.lighting {
            self.lighting_mode = if full {
                LightingMode::Full15
            } else {
                LightingMode::Simple
            };
        }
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
