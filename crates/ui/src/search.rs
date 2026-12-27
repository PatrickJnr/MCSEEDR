use super::*;
use crate::map::{BiomeTone, Source};
use crate::stream::World;
use egui::RichText;
use mcseedr_java::ChunkArea;
use rayon::prelude::*;

const MARKED: usize = 24;
const REACHES: [f64; 5] = [1024.0, 2048.0, 4096.0, 8192.0, 16_384.0];
const KEPT: usize = 48;
const SEEDS_KEPT: usize = 200;
const BIOME_SIDE: i32 = 64;
const BIOME_STEP: i32 = 32;
const BIOME_RINGS: i32 = 9;
const BIOME_HITS: usize = 10;
const BIOME_APART: f64 = 700.0;

pub(super) struct BiomeHit {
    x: i64,
    z: i64,
    distance: f64,
}

type Pair = [Result<Vec<StructureRow>, String>; 2];

pub(super) struct Search {
    kind: Option<StructureKind>,
    from_origin: bool,
    pub(super) around: Option<[f64; 2]>,
    radius: f64,
    job: Job<(), Vec<StructureRow>>,
    rows: Vec<StructureRow>,
    searched: bool,
    error: Option<String>,
    fly: bool,

    biome: Option<BiomeTone>,
    biome_text: String,
    tones: Vec<BiomeTone>,
    tones_for: Option<(String, Dimension)>,
    tones_job: Job<(), Vec<BiomeTone>>,
    hits: Vec<BiomeHit>,
    hits_done: bool,
    hits_job: Job<(), Vec<BiomeHit>>,

    first_seed: String,
    seed_count: u64,
    seed_radius: f64,
    seed_kind: StructureKind,
    scan: Option<SeedSearchHandle>,
    scanned: (u64, u64),
    seeds: Vec<SeedSearchRow>,
    seed_note: String,

    rival: String,
    versus: Job<(), Pair>,
    compared: Option<Pair>,
}

impl Default for Search {
    fn default() -> Self {
        Self {
            kind: Some(StructureKind::Village),
            from_origin: false,
            around: None,
            radius: 2048.0,
            job: Job::default(),
            rows: Vec::new(),
            searched: false,
            error: None,
            fly: false,
            biome: None,
            biome_text: String::new(),
            tones: Vec::new(),
            tones_for: None,
            tones_job: Job::default(),
            hits: Vec::new(),
            hits_done: false,
            hits_job: Job::default(),
            first_seed: "1".to_string(),
            seed_count: 10_000,
            seed_radius: 256.0,
            seed_kind: StructureKind::Village,
            scan: None,
            scanned: (0, 0),
            seeds: Vec::new(),
            seed_note: String::new(),
            rival: String::new(),
            versus: Job::default(),
            compared: None,
        }
    }
}

fn blocks_text(blocks: f64) -> String {
    if blocks < 1000.0 {
        format!("{blocks:.0} blocks")
    } else {
        format!("{:.1} km", blocks / 1000.0)
    }
}

pub(super) fn near_sites(
    world: &World,
    kind: Option<StructureKind>,
    center: [f64; 2],
    radius: f64,
) -> Result<Vec<StructureRow>, String> {
    let generator = world.generator()?;
    let dimension = world.dimension();
    let status = STRUCTURE_START;
    if let Some(kind) = kind {
        let sites = generator.find_structures(kind, center[0], center[1], radius, 0.0, KEPT);
        let sites = sites.map_err(|err| format!("{err:#}"))?.into_iter();
        let rows = sites.map(|site| StructureRow {
            dimension,
            kind,
            x: site.x,
            y: Some(site.y),
            z: site.z,
            distance: site.distance,
            status,
        });
        return Ok(rows.collect());
    }
    let [low, high] =
        [-radius, radius].map(|off| center.map(|at| ((at + off) / 16.0).floor() as i32));
    let rows = low[1]..=high[1];
    let found: Vec<_> = rows
        .step_by(32)
        .collect::<Vec<_>>()
        .into_par_iter()
        .map(|z| {
            generator.structures_in(ChunkArea {
                min: [low[0], z],
                max: [high[0], (z + 31).min(high[1])],
            })
        })
        .collect::<Result<Vec<_>, _>>()
        .map_err(|err| format!("{err:#}"))?;
    let rows = found.into_iter().flatten().map(|site| StructureRow {
        dimension,
        kind: site.kind,
        x: site.x,
        y: Some(site.y),
        z: site.z,
        distance: (site.x as f64 - center[0]).hypot(site.z as f64 - center[1]),
        status,
    });
    Ok(rows.filter(|row| row.distance <= radius).collect())
}

fn find_biome(source: &Source, name: &str, center: [f64; 2]) -> Result<Vec<BiomeHit>, String> {
    let span = BIOME_SIDE * BIOME_STEP;
    let middle = center.map(|at| at.floor() as i32 - span / 2);
    let mut hits: Vec<BiomeHit> = Vec::new();
    for ring in 0..BIOME_RINGS {
        let tiles: Vec<[i32; 2]> = (-ring..=ring)
            .flat_map(|z| (-ring..=ring).map(move |x| [x, z]))
            .filter(|[x, z]| x.abs().max(z.abs()) == ring)
            .collect();
        let found: Vec<Option<BiomeHit>> = tiles
            .into_par_iter()
            .map(|tile| {
                let min = [0, 1].map(|axis| middle[axis] + tile[axis] * span);
                let names = source.biomes(min, BIOME_SIDE, BIOME_STEP)?;
                let hits = names.iter().enumerate().filter(|(_, found)| *found == name);
                let hits = hits.map(|(index, _)| {
                    let index = index as i32;
                    let x = min[0] + index % BIOME_SIDE * BIOME_STEP;
                    let z = min[1] + index / BIOME_SIDE * BIOME_STEP;
                    BiomeHit {
                        x: i64::from(x),
                        z: i64::from(z),
                        distance: (f64::from(x) - center[0]).hypot(f64::from(z) - center[1]),
                    }
                });
                Ok(hits.min_by(|a, b| a.distance.total_cmp(&b.distance)))
            })
            .collect::<Result<_, String>>()?;
        let mut found: Vec<BiomeHit> = found.into_iter().flatten().collect();
        found.sort_by(|a, b| a.distance.total_cmp(&b.distance));
        for hit in found {
            let apart = |old: &BiomeHit| ((old.x - hit.x) as f64).hypot((old.z - hit.z) as f64);
            if hits.iter().all(|old| apart(old) > BIOME_APART) {
                hits.push(hit);
            }
        }
        if hits.len() >= BIOME_HITS {
            break;
        }
    }
    hits.sort_by(|a, b| a.distance.total_cmp(&b.distance));
    hits.truncate(BIOME_HITS);
    Ok(hits)
}

fn row_mark(row: &StructureRow) -> Mark {
    Mark {
        look: Look::Kind(row.kind),
        name: row.kind.label().to_string(),
        x: row.x as f64 + 0.5,
        y: row.y.map(|y| y as f64),
        z: row.z as f64 + 0.5,
        found: true,
        guess: row.status == CANDIDATE,
    }
}

impl Search {
    pub(super) fn flying(&self) -> bool {
        self.fly && (self.job.busy() || self.hits_job.busy())
    }

    pub(super) fn tones(&self) -> &[BiomeTone] {
        &self.tones
    }

    pub(super) fn clear(&mut self) {
        self.job.stop();
        self.hits_job.stop();
        self.versus.stop();
        self.rows.clear();
        self.hits.clear();
        self.searched = false;
        self.hits_done = false;
        self.error = None;
        self.compared = None;
        self.around = None;
        self.fly = false;
        self.stop_scan();
    }

    fn stop_scan(&mut self) {
        if let Some(scan) = self.scan.take() {
            scan.cancel();
        }
    }

    pub(super) fn marks(&self, dimension: Dimension) -> impl Iterator<Item = Mark> {
        let rows = self
            .rows
            .iter()
            .filter(move |row| row.dimension == dimension);
        let rows = rows.take(MARKED).map(row_mark);
        let tone = self.biome.as_ref();
        let hits = self.hits.iter().filter_map(move |hit| {
            let tone = tone?;
            let [r, g, b] = tone.color;
            Some(Mark {
                look: Look::Biome(egui::Color32::from_rgb(r, g, b)),
                name: pretty(&tone.name),
                x: hit.x as f64 + 0.5,
                y: None,
                z: hit.z as f64 + 0.5,
                found: true,
                guess: false,
            })
        });
        hits.chain(rows)
    }
}

impl McseedrApp {
    fn search_center(&self) -> [f64; 2] {
        if self.search.from_origin {
            return [0.0, 0.0];
        }
        if let Some(around) = self.search.around {
            return around;
        }
        if self.stage() == Stage::Map {
            return self.chart.view.center;
        }
        let [x, _, z] = self.rig.goal().at;
        [x, z]
    }

    fn center_choice(&mut self, ui: &mut egui::Ui) {
        let here = if self.search.around.is_some() {
            "Around the spot"
        } else {
            "Around here"
        };
        let options = [
            (false, here, "Start at the place in view"),
            (true, "Around 0, 0", "Start at the centre of the world"),
        ];
        let width = Some(ui.available_width());
        if segments(ui, &options, &mut self.search.from_origin, width) {
            self.search.around = None;
        }
    }

    fn kind_name(kind: Option<StructureKind>) -> &'static str {
        kind.map_or("Any structure", StructureKind::label)
    }

    fn kind_option(&self, ui: &mut egui::Ui, kind: Option<StructureKind>, on: bool) -> bool {
        let picture = kind.and_then(|kind| self.chart.pictures.get(&kind));
        let name = Self::kind_name(kind);
        let button = match picture {
            Some(picture) => {
                let picture = egui::Image::new((picture.id(), egui::vec2(16.0, 16.0)));
                egui::Button::selectable(on, (picture, name))
            }
            None => egui::Button::selectable(on, (RichText::new(icons::HOUSE).size(16.0), name)),
        };
        let size = egui::vec2(ui.available_width(), 26.0);
        ui.add(button.min_size(size)).clicked()
    }

    fn kind_select(
        &self,
        ui: &mut egui::Ui,
        id: &str,
        any: bool,
        mut chosen: Option<StructureKind>,
    ) -> Option<StructureKind> {
        let width = ui.available_width();
        let size = egui::vec2(width, CONTROL);
        select(ui, id, Self::kind_name(chosen), size, |ui| {
            let mut offer = |ui: &mut egui::Ui, kind| {
                if self.kind_option(ui, kind, chosen == kind) {
                    chosen = kind;
                    ui.close();
                }
            };
            if any {
                offer(ui, None);
            }
            for dimension in Dimension::ALL {
                let kinds = self.kinds.iter().copied();
                let kinds: Vec<_> = kinds
                    .filter(|kind| kind.default_dimension() == dimension)
                    .collect();
                if !kinds.is_empty() {
                    ui.label(RichText::new(dimension.label()).size(11.0).color(c_muted()));
                }
                for kind in kinds {
                    offer(ui, Some(kind));
                }
            }
        });
        chosen
    }

    pub(super) fn search_for(&mut self, kind: Option<StructureKind>, ctx: &egui::Context) {
        let (Some(entry), Some(seed)) = (self.entry(), self.seed()) else {
            return;
        };
        let center = self.search_center();
        let radius = [self.search.radius];
        let reaches = if self.search.fly {
            REACHES.to_vec()
        } else {
            radius.to_vec()
        };
        let world = self.streamer.world().filter(|_| self.world_active).cloned();
        let kinds: Vec<StructureKind> = match kind {
            Some(kind) => vec![kind],
            None => {
                let kinds = self.kinds.iter().copied();
                kinds
                    .filter(|kind| kind.default_dimension() == self.dimension)
                    .collect()
            }
        };
        self.search.kind = kind;
        self.search.error = None;
        self.search.job.run(ctx, move |_| {
            let own = |world: &Arc<World>| {
                kind.is_none_or(|kind| kind.default_dimension() == world.dimension())
            };
            let world = world.filter(own);
            let mut rows = Vec::new();
            for radius in reaches {
                if let Some(world) = &world {
                    rows = near_sites(world, kind, center, radius)?;
                } else {
                    for &kind in &kinds {
                        let found = search_structures(entry, seed, kind, center, radius, 0.0, KEPT);
                        rows.extend(found?.1);
                    }
                }
                if !rows.is_empty() {
                    break;
                }
            }
            rows.sort_by(|a, b| a.distance.total_cmp(&b.distance));
            if kind.is_none() {
                rows.retain(|row| row.kind != StructureKind::Mineshaft);
            }
            rows.truncate(KEPT);
            Ok(rows)
        });
    }

    pub(super) fn fly_to_structure(&mut self, kind: StructureKind, ctx: &egui::Context) {
        self.fly_out(kind.label());
        self.search_for(Some(kind), ctx);
    }

    pub(super) fn fly_to_biome(&mut self, tone: BiomeTone, ctx: &egui::Context) {
        self.fly_out(&pretty(&tone.name));
        self.search.biome = Some(tone);
        self.search_biome(ctx);
    }

    fn fly_out(&mut self, name: &str) {
        self.search.from_origin = false;
        self.search.around = None;
        self.search.rows.clear();
        self.search.hits.clear();
        self.search.fly = true;
        self.shell.say(format!("Looking for the nearest {name}"));
    }

    fn arrive(&mut self, ctx: &egui::Context) {
        let search = &mut self.search;
        if !search.fly || search.job.busy() || search.hits_job.busy() {
            return;
        }
        search.fly = false;
        if let Some(row) = search.rows.first().cloned() {
            let away = blocks_text(row.distance);
            self.visit(&row_mark(&row), row.dimension, ctx);
            self.shell
                .answer(format!("{}, {away} away", row.kind.label()));
        } else if let (Some(hit), Some(tone)) = (search.hits.first(), &search.biome) {
            let [x, z] = [hit.x, hit.z].map(|at| at as f64 + 0.5);
            let text = format!("{}, {} away", pretty(&tone.name), blocks_text(hit.distance));
            self.go_to(self.dimension, x, None, z, ctx);
            self.shell.answer(text);
        } else {
            let error = search.error.clone();
            self.shell
                .warn(error.unwrap_or_else(|| "There is none within 16 km".to_string()));
        }
    }

    pub(super) fn poll_search(&mut self, ctx: &egui::Context) {
        let search = &mut self.search;
        if let Some(result) = search.job.poll() {
            search.searched = true;
            match result {
                Ok(rows) => search.rows = rows,
                Err(error) => {
                    search.rows.clear();
                    search.error = Some(error);
                }
            }
        }
        if let Some(result) = search.tones_job.poll() {
            match result {
                Ok(tones) => search.tones = tones,
                Err(error) => search.error = Some(error),
            }
        }
        if let Some(result) = search.hits_job.poll() {
            search.hits_done = true;
            match result {
                Ok(hits) => search.hits = hits,
                Err(error) => search.error = Some(error),
            }
        }
        if let Some(result) = search.versus.poll() {
            match result {
                Ok(pair) => search.compared = Some(pair),
                Err(error) => search.error = Some(error),
            }
        }
        self.poll_scan();
        self.arrive(ctx);
    }

    fn poll_scan(&mut self) {
        let search = &mut self.search;
        let Some(scan) = &search.scan else {
            return;
        };
        let mut over = false;
        loop {
            match scan.receiver().try_recv() {
                Ok(SeedSearchEvent::Progress { completed, total }) => {
                    search.scanned = (completed, total);
                }
                Ok(SeedSearchEvent::Match(row)) => {
                    if search.seeds.len() < SEEDS_KEPT {
                        search.seeds.push(row);
                    }
                }
                Ok(SeedSearchEvent::Failed(error)) => search.error = Some(error),
                Ok(SeedSearchEvent::Finished(done)) => {
                    search.seed_note = format!(
                        "{} of {} seeds match, checked in {:.1} s",
                        done.matches,
                        done.searched,
                        done.elapsed_ms / 1000.0
                    );
                    over = true;
                }
                Err(crossbeam_channel::TryRecvError::Empty) => break,
                Err(crossbeam_channel::TryRecvError::Disconnected) => {
                    over = true;
                    break;
                }
            }
        }
        if over {
            search.scan = None;
        }
    }

    pub(super) fn structure_panel(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        if self.only_saved_land() {
            let text = "The seed does not say where structures are in this Overworld.";
            empty_state(ui, icons::MAGNIFYING_GLASS, text);
            return;
        }
        if self.kinds.is_empty() && !self.kinds_job.busy() {
            let text = "This version has no structure positions.";
            empty_state(ui, icons::MAGNIFYING_GLASS, text);
            return;
        }
        let before = self.search.kind;
        let chosen = self.kind_select(ui, "structure-kind", true, before);
        self.center_choice(ui);
        let range = 256.0..=16_384.0;
        slider(
            ui,
            "Within",
            &mut self.search.radius,
            range,
            256.0,
            blocks_text,
        );
        let busy = self.search.job.busy();
        let text = if busy { "Searching" } else { "Search" };
        let button = btn(text).icon(icons::MAGNIFYING_GLASS).primary();
        let width = ui.available_width();
        let ready = !busy && self.world_ready() && !self.kinds.is_empty();
        let pressed = button.enabled(ready).width(width).clicked(ui);
        if pressed || chosen != before {
            self.search_for(chosen, ctx);
        }
        if busy {
            progress_bar(ui, None, 4.0);
        }
        self.search_error(ui);
        if self.search.rows.is_empty() {
            if self.search.searched && !busy && self.search.error.is_none() {
                let text = format!("Nothing within {}.", blocks_text(self.search.radius));
                empty_state(ui, icons::BINOCULARS, &text);
            }
            return;
        }
        ui.horizontal(|ui| {
            ui.label(bold(format!("{} found", self.search.rows.len()), 13.0));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.spacing_mut().item_spacing.x = 4.0;
                for format in ["JSON", "CSV"] {
                    if btn(format)
                        .small()
                        .tip("Write the list to a file")
                        .clicked(ui)
                    {
                        self.write_rows(format);
                    }
                }
            });
        });
        if self.search.rows.iter().any(|row| row.status == CANDIDATE) {
            note(ui, CANDIDATE_NOTE);
        }
        let mut go = None;
        let mut save = None;
        ui.spacing_mut().item_spacing.y = 4.0;
        for row in &self.search.rows {
            let picture = self.chart.pictures.get(&row.kind);
            let detail = format!("{}  ·  X {}  Z {}", blocks_text(row.distance), row.x, row.z);
            let line = Row {
                icon: picture.map_or(icons::HOUSE.into(), |picture| Glyph::Image(picture.id())),
                title: row.kind.label(),
                detail: &detail,
                on: false,
            };
            let (response, _) = line.show(ui, |ui| {
                if icon_btn(icons::MAP_PIN, "Save as a place")
                    .small()
                    .clicked(ui)
                {
                    save = Some((row_mark(row), row.dimension));
                }
                if icon_btn(icons::COPY, "Copy the coordinates")
                    .small()
                    .clicked(ui)
                {
                    let y = row.y.map_or(String::new(), |y| format!("{y} "));
                    let text = format!("{} {y}{}", row.x, row.z);
                    ui.ctx().copy_text(text);
                }
            });
            if response.clicked() {
                go = Some((row_mark(row), row.dimension));
            }
        }
        if let Some((mark, dimension)) = save {
            self.save_mark(&mark, dimension);
        }
        if let Some((mark, dimension)) = go {
            self.visit(&mark, dimension, ctx);
        }
    }

    fn write_rows(&mut self, format: &str) {
        let written = export_structure_rows(
            &self.search.rows,
            &self.loaded_seed,
            &self.version_key,
            self.search.rows[0].dimension,
            format,
        );
        match written {
            Ok(path) => self.shell.say_file("List written", path),
            Err(error) => self.shell.warn(error),
        }
    }

    fn search_error(&mut self, ui: &mut egui::Ui) {
        if let Some(error) = &self.search.error {
            problem(ui, error);
        }
    }

    pub(super) fn learn_biomes(&mut self, ctx: &egui::Context) {
        let Some(source) = self.chart.atlas.source().cloned() else {
            return;
        };
        let key = (self.version_key.clone(), self.dimension);
        if self.search.tones_for.as_ref() == Some(&key) {
            return;
        }
        self.search.tones_for = Some(key);
        self.search.tones.clear();
        self.search.biome = None;
        self.search.hits.clear();
        self.search.hits_done = false;
        self.search.tones_job.run(ctx, move |_| {
            let mut tones = source.biome_names()?;
            tones.sort_by_key(|tone| pretty(&tone.name));
            Ok(tones)
        });
    }

    fn search_biome(&mut self, ctx: &egui::Context) {
        let source = self.chart.atlas.source().cloned();
        let (Some(source), Some(tone)) = (source, self.search.biome.clone()) else {
            return;
        };
        let center = self.search_center();
        self.search.error = None;
        self.search.hits_done = false;
        self.search
            .hits_job
            .run(ctx, move |_| find_biome(&source, &tone.name, center));
    }

    pub(super) fn biome_panel(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        let missing = match self.chart.atlas.source() {
            _ if self.only_saved_land() => {
                Some("The seed does not say where biomes are in this Overworld.")
            }
            None => Some("Open a world first."),
            Some(source) if source.only_slime() => {
                Some("The biomes of this version are not known.")
            }
            Some(_) => None,
        };
        if let Some(missing) = missing {
            empty_state(ui, icons::TREE, missing);
            return;
        }
        self.learn_biomes(ctx);
        let mut start = false;
        if let Some(tone) = self.search.biome.clone() {
            let [r, g, b] = tone.color;
            let line = Row {
                icon: Glyph::Swatch(egui::Color32::from_rgb(r, g, b)),
                title: &pretty(&tone.name),
                detail: "",
                on: true,
            };
            let (_, other) = line.show(ui, |ui| {
                icon_btn(icons::X, "Choose another biome")
                    .small()
                    .clicked(ui)
            });
            self.center_choice(ui);
            let busy = self.search.hits_job.busy();
            let text = if busy { "Searching" } else { "Search" };
            let button = btn(text).icon(icons::MAGNIFYING_GLASS).primary();
            let width = ui.available_width();
            start = button.enabled(!busy).width(width).clicked(ui);
            if busy {
                progress_bar(ui, None, 4.0);
            }
            if other {
                self.search.biome = None;
                self.search.hits.clear();
                self.search.hits_job.stop();
            }
        } else {
            let width = ui.available_width();
            text_field(ui, &mut self.search.biome_text, width, "Find a biome");
            if self.search.tones_job.busy() {
                progress_bar(ui, None, 4.0);
            }
            let wanted = self.search.biome_text.trim().to_lowercase();
            ui.spacing_mut().item_spacing.y = 2.0;
            for tone in &self.search.tones {
                let name = pretty(&tone.name);
                if !name.to_lowercase().contains(&wanted) {
                    continue;
                }
                let [r, g, b] = tone.color;
                let color = Glyph::Swatch(egui::Color32::from_rgb(r, g, b));
                if line(ui, color, &name, "", false).clicked() {
                    self.search.biome = Some(tone.clone());
                    start = true;
                }
            }
        }
        if start {
            self.search_biome(ctx);
        }
        self.search_error(ui);
        if self.search.hits_done && self.search.hits.is_empty() {
            let reach = f64::from(BIOME_RINGS * BIOME_SIDE * BIOME_STEP);
            let text = format!("Not found within {}.", blocks_text(reach));
            empty_state(ui, icons::BINOCULARS, &text);
        }
        let mut go = None;
        ui.spacing_mut().item_spacing.y = 4.0;
        for hit in &self.search.hits {
            let title = format!("X {}  Z {}", hit.x, hit.z);
            let line = Row {
                icon: icons::MAP_PIN.into(),
                title: &title,
                detail: &blocks_text(hit.distance),
                on: false,
            };
            let (response, copy) = line.show(ui, |ui| {
                icon_btn(icons::COPY, "Copy the coordinates")
                    .small()
                    .clicked(ui)
            });
            if copy {
                ctx.copy_text(format!("{} {}", hit.x, hit.z));
            } else if response.clicked() {
                go = Some([hit.x as f64 + 0.5, hit.z as f64 + 0.5]);
            }
        }
        if let Some([x, z]) = go {
            self.go_to(self.dimension, x, None, z, ctx);
        }
    }

    fn start_scan(&mut self) {
        let Some(version) = self.entry() else {
            return;
        };
        self.search.error = None;
        let first = match Seed::parse(Edition::Java, self.search.first_seed.trim()) {
            Ok(seed) => seed.signed(),
            Err(error) => {
                self.search.error = Some(error.to_string());
                return;
            }
        };
        let request = SeedSearchRequest {
            version,
            kind: self.search.seed_kind,
            first_seed: first,
            count: self.search.seed_count,
            center: [0.0, 0.0],
            radius: self.search.seed_radius,
            min_distance: 0.0,
            limit_per_seed: 1,
            ordered: true,
            threads: ui_seed_search_threads(),
        };
        self.search.seeds.clear();
        self.search.seed_note.clear();
        self.search.scanned = (0, request.count);
        match start_seed_search(request) {
            Ok(scan) => self.search.scan = Some(scan),
            Err(error) => self.search.error = Some(error),
        }
    }

    pub(super) fn seeds_panel(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        let version = self.entry().filter(|entry| entry.edition == Edition::Java);
        let kinds: Vec<StructureKind> = version.map_or_else(Vec::new, |entry| {
            supported_structures(entry)
                .into_iter()
                .filter(|kind| *kind != StructureKind::Stronghold)
                .collect()
        });
        if kinds.is_empty() {
            let text = "Seeds cannot be searched for this version.";
            empty_state(ui, icons::DICE_FIVE, text);
            return;
        }
        note(ui, "Finds worlds that have a structure close to 0, 0.");
        if !self.has_terrain() {
            note(ui, CANDIDATE_NOTE);
        }
        if !kinds.contains(&self.search.seed_kind) {
            self.search.seed_kind = kinds[0];
        }
        let width = ui.available_width();
        let mut kind = self.search.seed_kind;
        let size = egui::vec2(width, CONTROL);
        select(ui, "seed-kind", kind.label(), size, |ui| {
            for offered in kinds {
                if self.kind_option(ui, Some(offered), kind == offered) {
                    kind = offered;
                    ui.close();
                }
            }
        });
        self.search.seed_kind = kind;
        let range = 64.0..=2048.0;
        slider(
            ui,
            "Within",
            &mut self.search.seed_radius,
            range,
            32.0,
            blocks_text,
        );
        ui.horizontal(|ui| {
            ui.label("Start at seed");
            text_field(
                ui,
                &mut self.search.first_seed,
                f32::INFINITY,
                "Number or text",
            );
        });
        ui.horizontal(|ui| {
            ui.label("Seeds to check");
            let rest = ui.available_width();
            let count = &mut self.search.seed_count;
            number_field(ui, "", count, 1..=100_000_000, rest);
        });
        if self.search.scan.is_some() {
            let (done, total) = self.search.scanned;
            progress_bar(ui, Some(done as f32 / total.max(1) as f32), 6.0);
            if btn("Stop").icon(icons::X).width(width).clicked(ui) {
                self.search.stop_scan();
            }
        } else {
            let start = btn("Search seeds").icon(icons::MAGNIFYING_GLASS).primary();
            if start.width(width).clicked(ui) {
                self.start_scan();
            }
        }
        self.search_error(ui);
        if !self.search.seed_note.is_empty() {
            note(ui, &self.search.seed_note);
        }
        let mut open = None;
        let mut copy = None;
        ui.spacing_mut().item_spacing.y = 4.0;
        for found in &self.search.seeds {
            let title = found.seed.to_string();
            let detail = format!(
                "{} at X {}  Z {}  ·  {}",
                found.kind.label(),
                found.x,
                found.z,
                blocks_text(found.distance)
            );
            let line = Row {
                icon: icons::GLOBE_HEMISPHERE_WEST.into(),
                title: &title,
                detail: &detail,
                on: false,
            };
            let world = SavedSeed {
                name: title.clone(),
                seed: title.clone(),
                edition: Edition::Java,
                version: self.version_key.clone(),
                dimension: found.dimension,
                position: Some([found.x as f64, 80.0, found.z as f64]),
            };
            let link = link_to(&world);
            let (response, (seed, share)) = line.show(ui, |ui| {
                (
                    icon_btn(icons::COPY, "Copy the seed").small().clicked(ui),
                    link_btn(&link).small().clicked(ui),
                )
            });
            if seed || share {
                copy = if share { link } else { Some(title) };
            } else if response.on_hover_text("Open this world").clicked() {
                open = Some(world);
            }
        }
        if let Some(text) = copy {
            self.copy(ctx, text);
        } else if let Some(world) = open {
            self.open_world(&world, ctx);
        }
    }

    pub(super) fn compare_panel(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        if self.kinds.is_empty() {
            let text = "This version has no structures to compare.";
            empty_state(ui, icons::ARROWS_LEFT_RIGHT, text);
            return;
        }
        note(
            ui,
            "Counts a structure around 0, 0 in this world and in a second one.",
        );
        let width = ui.available_width();
        text_field(ui, &mut self.search.rival, width, "Second seed");
        let kind = self.search.kind.unwrap_or(self.kinds[0]);
        let kind = self.kind_select(ui, "compare-kind", false, Some(kind));
        self.search.kind = kind;
        let range = 256.0..=16_384.0;
        slider(
            ui,
            "Within",
            &mut self.search.radius,
            range,
            256.0,
            blocks_text,
        );
        let busy = self.search.versus.busy();
        let ready = !busy && !self.search.rival.trim().is_empty() && self.seed().is_some();
        let text = if busy { "Comparing" } else { "Compare" };
        let button = btn(text).icon(icons::ARROWS_LEFT_RIGHT).primary();
        if button.enabled(ready).width(width).clicked(ui)
            && let (Some(entry), Some(seed), Some(kind)) = (self.entry(), self.seed(), kind)
        {
            let rival = self.search.rival.trim().to_string();
            let radius = self.search.radius;
            self.search.error = None;
            self.search.versus.run(ctx, move |_| {
                let rival = Seed::parse(Edition::Java, &rival).map_err(|err| err.to_string())?;
                let find = |seed| {
                    search_structures(entry, seed, kind, [0.0, 0.0], radius, 0.0, KEPT)
                        .map(|(_, rows)| rows)
                };
                let (mine, other) = rayon::join(|| find(seed), || find(rival));
                Ok([mine, other])
            });
        }
        if busy {
            progress_bar(ui, None, 4.0);
        }
        self.search_error(ui);
        let Some(pair) = &self.search.compared else {
            return;
        };
        ui.add_space(4.0);
        let titles = [self.loaded_seed.as_str(), self.search.rival.trim()];
        ui.columns(2, |sides| {
            for ((ui, title), rows) in sides.iter_mut().zip(titles).zip(pair) {
                ui.add(egui::Label::new(bold(title, 13.0)).truncate());
                note(ui, compare_summary(rows));
                for row in rows.iter().flatten().take(12) {
                    let text = format!("{:>6.0}  {} {}", row.distance, row.x, row.z);
                    let text = RichText::new(text).monospace().size(11.0);
                    let line = egui::Label::new(text)
                        .sense(egui::Sense::click())
                        .truncate();
                    if ui.add(line).on_hover_text("Copy the coordinates").clicked() {
                        ui.ctx().copy_text(format!("{} {}", row.x, row.z));
                    }
                }
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn distances_read_well() {
        assert_eq!(blocks_text(256.0), "256 blocks");
        assert_eq!(blocks_text(2048.0), "2.0 km");
    }

    #[test]
    fn biome_search_returns_the_nearest_first() {
        let version = find(Edition::Java, "1.18").expect("version");
        let seed = Seed::parse(Edition::Java, "dasboot").expect("seed");
        let source = Source::classic(version, seed, Dimension::Overworld);
        let hits = find_biome(&source, "desert", [0.0, 0.0]).expect("search");
        assert!(!hits.is_empty());
        assert!(
            hits.windows(2)
                .all(|pair| pair[0].distance <= pair[1].distance)
        );
        let first = &hits[0];
        let around = source
            .biomes([first.x as i32, first.z as i32], 1, 4)
            .expect("biome");
        assert_eq!(around, ["desert"]);
    }
}
