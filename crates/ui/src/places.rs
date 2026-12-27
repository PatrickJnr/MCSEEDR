use super::*;
use egui::RichText;

const HISTORY_LIMIT: usize = 10;
const CUT_ABOVE: f64 = 9.0;
const ROOM_ABOVE: f64 = 4.0;
const SPOT_AWAY: f64 = 44.0;
const DEEP: f64 = 50.0;

#[derive(Clone, Serialize, Deserialize)]
pub(super) struct Pin {
    pub(super) name: String,
    pub(super) seed: String,
    pub(super) version: String,
    pub(super) dimension: Dimension,
    pub(super) x: f64,
    pub(super) y: f64,
    pub(super) z: f64,
    yaw: f64,
    pitch: f64,
    distance: f64,
    fov: f64,
    time_of_day: f32,
    underground: bool,
    #[serde(default)]
    camera_mode: CameraMode,
}

#[derive(Clone, Debug, PartialEq)]
struct Visit {
    dimension: Dimension,
    at: [i64; 3],
}

#[derive(Default)]
pub(super) struct Places {
    pub(super) list: Vec<Pin>,
    name: String,
    renaming: Option<(usize, String)>,
    next: usize,
    target: [i64; 3],
    history: Vec<Visit>,
    pub(super) spawn: Job<(), Vec<StructureRow>>,
}

fn places_path() -> PathBuf {
    default_cache_dir().join("spots.json")
}

fn first_places() -> Vec<Pin> {
    let place = |name: &str, x: f64, y: f64, z: f64, time: f32, underground: bool| Pin {
        name: name.to_string(),
        seed: "dasboot".to_string(),
        version: "26.3".to_string(),
        dimension: Dimension::Overworld,
        x,
        y,
        z,
        yaw: 35.0,
        pitch: if underground { 12.0 } else { 30.0 },
        distance: if underground { 14.0 } else { 28.0 },
        fov: 70.0,
        time_of_day: time,
        underground,
        camera_mode: CameraMode::Orbit,
    };
    vec![
        place("Fire", 2073.0, 65.0, -2045.0, 0.25, false),
        place("Taiga lake", 2056.0, 65.0, -2041.0, 0.5, false),
        place("Desert village", 35.0, 66.0, 159.0, 0.5, false),
        place("Stronghold portal room", 825.0, -48.0, -1714.0, 0.5, true),
    ]
}

fn cut_above(kind: StructureKind) -> Option<f64> {
    use StructureKind::{AncientCity, Bastion, Fortress, Mineshaft, Stronghold, TrialChambers};
    match kind {
        AncientCity | Mineshaft | Stronghold | TrialChambers => Some(CUT_ABOVE),
        Fortress => Some(6.0),
        Bastion => Some(40.0),
        _ => None,
    }
}

fn remember(history: &mut Vec<Visit>, visit: Visit) {
    history.retain(|old| *old != visit);
    history.insert(0, visit);
    history.truncate(HISTORY_LIMIT);
}

impl Pin {
    fn eye_height(mode: CameraMode) -> f64 {
        if mode == CameraMode::Walk { 1.62 } else { 0.0 }
    }

    fn stored_angles(mode: CameraMode, yaw: f64, pitch: f64) -> (f64, f64) {
        if mode.at_eye() {
            (yaw, pitch)
        } else {
            ((yaw + 180.0).rem_euclid(360.0), -pitch)
        }
    }

    fn pose(&self) -> Pose {
        let (yaw, pitch) = Self::stored_angles(self.camera_mode, self.yaw, self.pitch);
        Pose {
            at: [self.x, self.y + Self::eye_height(self.camera_mode), self.z],
            yaw,
            pitch,
            away: self.distance,
        }
    }
}

impl Places {
    pub(super) fn load() -> Self {
        let list = std::fs::read_to_string(places_path())
            .ok()
            .and_then(|text| serde_json::from_str(&text).ok())
            .unwrap_or_else(first_places);
        Self {
            list,
            ..Self::default()
        }
    }

    fn save(&self) -> Result<(), String> {
        write_whole(&places_path(), &self.list)
    }
}

impl McseedrApp {
    fn write_places(&mut self) {
        if let Err(error) = self.places.save() {
            self.shell
                .warn(format!("Could not write the saved places: {error}"));
        }
    }

    fn add_place(&mut self, place: Pin) {
        self.shell.say(format!("Saved {}", place.name));
        self.places.list.push(place);
        self.write_places();
    }

    pub(super) fn save_place(&mut self) {
        if !self.world_ready() {
            return;
        }
        let typed = std::mem::take(&mut self.places.name);
        let name = if typed.trim().is_empty() {
            let here = self.here().map(|here| here.title);
            here.unwrap_or_else(|| format!("Place {}", self.places.list.len() + 1))
        } else {
            typed.trim().to_string()
        };
        let mode = self.rig.mode();
        let mut pose = self.rig.goal();
        if self.stage() == Stage::Map {
            let [x, z] = self.chart.view.center;
            pose.at = [x, pose.at[1], z];
        }
        let (yaw, pitch) = Pin::stored_angles(mode, pose.yaw, pose.pitch);
        self.add_place(Pin {
            name,
            seed: self.loaded_seed.clone(),
            version: self.version_key.clone(),
            dimension: self.dimension,
            x: pose.at[0],
            y: pose.at[1] - Pin::eye_height(mode),
            z: pose.at[2],
            yaw,
            pitch,
            distance: pose.away,
            fov: self.rig.fov,
            time_of_day: self.prefs.time_of_day,
            underground: self.applied_cut.is_some(),
            camera_mode: mode,
        });
    }

    pub(super) fn save_mark(&mut self, mark: &Mark, dimension: Dimension) {
        let buried = matches!(mark.look, Look::Kind(kind) if cut_above(kind).is_some());
        self.add_place(Pin {
            name: mark.name.clone(),
            seed: self.loaded_seed.clone(),
            version: self.version_key.clone(),
            dimension,
            x: mark.x,
            y: mark.y.unwrap_or(70.0),
            z: mark.z,
            yaw: 35.0,
            pitch: 32.0,
            distance: 90.0,
            fov: self.rig.fov,
            time_of_day: self.prefs.time_of_day,
            underground: buried,
            camera_mode: CameraMode::Orbit,
        });
    }

    pub(super) fn open_place(&mut self, place: &Pin, ctx: &egui::Context) {
        let same = place.seed.eq_ignore_ascii_case(&self.loaded_seed)
            && place.version == self.version_key
            && place.dimension == self.dimension;
        if !same {
            self.edition = Edition::Java;
            self.seed_text = place.seed.clone();
            self.version_key = place.version.clone();
            self.dimension = place.dimension;
            self.load(ctx, true);
        }
        self.rig.fov = place.fov.clamp(30.0, 100.0);
        self.prefs.time_of_day = place.time_of_day;
        self.prefs.time_cycle = false;
        self.applied_cut = place
            .underground
            .then(|| (place.y + CUT_ABOVE).round() as i32);
        self.y_slider = self.applied_cut.unwrap_or(self.y_slider);
        if same {
            self.rig.glide(place.camera_mode, place.pose());
        } else {
            self.rig.place(place.camera_mode, place.pose());
        }
        self.landing = Landing::Done;
        self.chart.center_on([place.x, place.z]);
        ctx.request_repaint();
    }

    pub(super) fn next_place(&mut self, ctx: &egui::Context) {
        let own: Vec<Pin> = self.own_places().cloned().collect();
        if own.is_empty() {
            self.shell.say("No saved places in this world yet");
            return;
        }
        self.places.next = (self.places.next + 1) % own.len();
        let place = &own[self.places.next];
        self.open_place(place, ctx);
        self.shell.say(place.name.clone());
    }

    pub(super) fn go_to(
        &mut self,
        dimension: Dimension,
        x: f64,
        y: Option<f64>,
        z: f64,
        ctx: &egui::Context,
    ) {
        let at = [x, y.unwrap_or(80.0), z].map(|value| value.floor() as i64);
        remember(&mut self.places.history, Visit { dimension, at });
        if self.dimension != dimension {
            self.dimension = dimension;
            self.load(ctx, false);
        }
        self.applied_cut = None;
        let mode = match self.rig.mode() {
            CameraMode::Map => CameraMode::Map,
            _ => CameraMode::Orbit,
        };
        let goal = self.rig.goal();
        let pose = Pose {
            at: [x, y.map_or(goal.at[1], |y| y + 2.0), z],
            yaw: goal.yaw,
            pitch: goal.pitch.clamp(-62.0, -20.0),
            away: 96.0,
        };
        if dimension == Dimension::Nether {
            self.rig.place(mode, pose);
        } else {
            self.rig.glide(mode, pose);
        }
        self.landing = match y {
            Some(_) => Landing::Here,
            None => Landing::Surface,
        };
        self.chart.center_on([x, z]);
        ctx.request_repaint();
    }

    pub(super) fn visit(&mut self, mark: &Mark, dimension: Dimension, ctx: &egui::Context) {
        self.go_to(dimension, mark.x, mark.y, mark.z, ctx);
        let above = match (mark.look, mark.y) {
            (Look::Kind(kind), _) => cut_above(kind),
            (Look::Spot(_), Some(y)) => {
                let pose = Pose {
                    away: SPOT_AWAY,
                    ..self.rig.goal()
                };
                self.rig.glide(self.rig.mode(), pose);
                match dimension {
                    Dimension::Nether => Some(ROOM_ABOVE),
                    Dimension::Overworld => {
                        (y < DEEP && !self.only_saved_land()).then_some(ROOM_ABOVE)
                    }
                    Dimension::End => None,
                }
            }
            _ => None,
        };
        if let (Some(above), Some(y)) = (above, mark.y) {
            self.y_slider = (y + above).round() as i32;
            self.applied_cut = Some(self.y_slider);
            self.shell
                .say("Cut open to show the inside. The slider on the right moves the cut.");
        }
    }

    pub(super) fn poll_places(&mut self, ctx: &egui::Context) {
        match self.places.spawn.poll() {
            Some(Ok(rows)) => match rows.first() {
                Some(row) => {
                    let y = row.y.map(|y| y as f64);
                    let [x, z] = [row.x, row.z].map(|value| value as f64 + 0.5);
                    self.go_to(row.dimension, x, y, z, ctx);
                }
                None => self.spawn_missing("The world spawn was not found"),
            },
            Some(Err(error)) => self.spawn_missing(error),
            None if self.landing != Landing::Spawn || self.places.spawn.busy() => {}
            None if self.world_ready() => self.find_spawn(ctx),
            None => {}
        }
    }

    fn spawn_missing(&mut self, reason: impl Into<String>) {
        self.shell.warn(reason);
        if self.landing == Landing::Spawn {
            self.landing = Landing::Surface;
        }
    }

    pub(super) fn find_spawn(&mut self, ctx: &egui::Context) {
        if let Some((dimension, [x, y, z])) = self.saves.spawn() {
            self.go_to(dimension, x, Some(y), z, ctx);
            return;
        }
        let (Some(entry), Some(seed)) = (self.entry(), self.seed()) else {
            return;
        };
        self.places.spawn.run(ctx, move |_| {
            let spawn = StructureKind::WorldSpawn;
            search_structures(entry, seed, spawn, [0.0, 0.0], 0.0, 0.0, 1).map(|(_, rows)| rows)
        });
    }

    pub(super) fn places_panel(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        ui.horizontal(|ui| {
            let width = ui.available_width() - 84.0;
            let field = text_field(ui, &mut self.places.name, width, "Name for this place");
            let entered =
                field.lost_focus() && ui.input(|input| input.key_pressed(egui::Key::Enter));
            let save = btn("Save")
                .icon(icons::PLUS)
                .primary()
                .tip("Save this place (F4)");
            if save.enabled(self.world_ready()).clicked(ui) || entered {
                self.save_place();
            }
        });
        if self.places.list.is_empty() {
            empty_state(
                ui,
                icons::MAP_PIN,
                "Saved places keep the camera, the time and the zoom.",
            );
            return;
        }
        let mut open = None;
        let mut remove = None;
        for (here, title) in [(true, "In this world"), (false, "In other worlds")] {
            let group: Vec<usize> = (0..self.places.list.len())
                .filter(|index| {
                    let place = &self.places.list[*index];
                    place.seed.eq_ignore_ascii_case(&self.loaded_seed) == here
                })
                .collect();
            if group.is_empty() {
                continue;
            }
            section(ui, title);
            for index in group {
                if let Some((editing, name)) = &mut self.places.renaming
                    && *editing == index
                {
                    let field = text_field(ui, name, f32::INFINITY, "Name");
                    if field.lost_focus() {
                        let name = name.trim().to_string();
                        self.places.renaming = None;
                        if !name.is_empty() {
                            self.places.list[index].name = name;
                            self.write_places();
                        }
                    } else {
                        field.request_focus();
                    }
                    continue;
                }
                let place = &self.places.list[index];
                let spot = format!("{:.0} {:.0} {:.0}", place.x, place.y, place.z);
                let detail = if here {
                    format!("{spot}  ·  {}", place.dimension.label())
                } else {
                    format!("{}  ·  {}  ·  {spot}", place.seed, place.version)
                };
                let line = Row {
                    icon: icons::MAP_PIN.into(),
                    title: &place.name,
                    detail: &detail,
                    on: false,
                };
                let mut rename = None;
                let (response, _) = line.show(ui, |ui| {
                    if icon_btn(icons::TRASH, "Remove").small().clicked(ui) {
                        remove = Some(index);
                    }
                    if icon_btn(icons::PENCIL_SIMPLE, "Rename").small().clicked(ui) {
                        rename = Some((index, place.name.clone()));
                    }
                });
                if response.clicked() {
                    open = Some(place.clone());
                }
                if rename.is_some() {
                    self.places.renaming = rename;
                }
            }
        }
        if let Some(index) = remove {
            self.places.list.remove(index);
            self.places.renaming = None;
            self.write_places();
        }
        if let Some(place) = open {
            self.open_place(&place, ctx);
        }
    }

    pub(super) fn goto_panel(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        let width = (ui.available_width() - 16.0) / 3.0;
        ui.horizontal(|ui| {
            let [x, y, z] = &mut self.places.target;
            number_field(ui, "X", x, -30_000_000..=30_000_000, width);
            number_field(ui, "Y", y, -64..=320, width);
            number_field(ui, "Z", z, -30_000_000..=30_000_000, width);
        });
        let [x, y, z] = self.places.target;
        let full = ui.available_width();
        let go = btn("Go there")
            .icon(icons::NAVIGATION_ARROW)
            .primary()
            .width(full);
        if go.enabled(self.world_ready()).clicked(ui) {
            let [x, y, z] = [x, y, z].map(|value| value as f64);
            self.go_to(self.dimension, x + 0.5, Some(y), z + 0.5, ctx);
        }
        let [cx, cz] = [x, z].map(|value| value.div_euclid(16));
        note(
            ui,
            format!(
                "Chunk {cx}, {cz}  ·  region {}, {}",
                cx.div_euclid(32),
                cz.div_euclid(32)
            ),
        );
        let other = match self.dimension {
            Dimension::Overworld => Some((Dimension::Nether, [x.div_euclid(8), z.div_euclid(8)])),
            Dimension::Nether => Some((Dimension::Overworld, [x * 8, z * 8])),
            Dimension::End => None,
        };
        if let Some((dimension, [x, z])) = other {
            let title = format!("Same spot in the {}", dimension.label());
            if row(
                ui,
                dimension_icon(dimension),
                &title,
                &format!("X {x}  Z {z}"),
            )
            .clicked()
            {
                self.go_to(dimension, x as f64 + 0.5, None, z as f64 + 0.5, ctx);
            }
        }
        let detail = if self.places.spawn.busy() {
            "Working it out"
        } else {
            "Where new players start"
        };
        if row(ui, icons::COMPASS, "World spawn", detail).clicked() && !self.places.spawn.busy() {
            self.find_spawn(ctx);
        }
        if row(ui, icons::HOUSE, "World centre", "X 0  Z 0").clicked() {
            self.go_to(self.dimension, 0.5, None, 0.5, ctx);
        }
        if self.places.history.is_empty() {
            return;
        }
        section(ui, "Last places");
        let mut again = None;
        for visit in &self.places.history {
            let [x, y, z] = visit.at;
            let title = RichText::new(format!("{x}  {y}  {z}"));
            let line = row(
                ui,
                dimension_icon(visit.dimension),
                title.text(),
                visit.dimension.label(),
            );
            if line.clicked() {
                again = Some(visit.clone());
            }
        }
        if let Some(Visit { dimension, at }) = again {
            let [x, y, z] = at.map(|value| value as f64);
            self.go_to(dimension, x + 0.5, Some(y), z + 0.5, ctx);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn visits_are_kept_once_and_capped() {
        let visit = |x| Visit {
            dimension: Dimension::Overworld,
            at: [x, 80, 0],
        };
        let mut history = Vec::new();
        for x in 0..12 {
            remember(&mut history, visit(x));
        }
        assert_eq!(history.len(), HISTORY_LIMIT);
        assert_eq!(history[0], visit(11));
        remember(&mut history, visit(5));
        assert_eq!(history[0], visit(5));
        assert_eq!(history.len(), HISTORY_LIMIT);
        assert_eq!(history.iter().filter(|old| **old == visit(5)).count(), 1);
    }

    #[test]
    fn places_keep_the_view_they_were_saved_with() {
        for mode in CameraMode::ALL {
            let (yaw, pitch) = Pin::stored_angles(mode, 40.0, -12.0);
            assert_eq!(Pin::stored_angles(mode, yaw, pitch), (40.0, -12.0));
        }
    }
}
