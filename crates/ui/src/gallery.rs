use super::*;
use egui::{Align2, Color32, CornerRadius, FontId, Rect, Sense, pos2, vec2};
use mcseedr_core::DYE_COLORS;
use mcseedr_java::{MobTraits, Motion, jar_words, read_look};
use mcseedr_renderer::render_mob_sheet;
use std::collections::BTreeMap;
use studio::{Home, Subject};

const COLUMNS: usize = 3;
const NAME: f32 = 20.0;
const FACE: usize = 128;
const SHEET_COLUMNS: usize = 12;
const DOCK_WIDTH: f32 = 760.0;
const FEW: usize = 5;
const FIRST: &str = "fox";
const DYES: [&str; 16] = [
    "white",
    "orange",
    "magenta",
    "light_blue",
    "yellow",
    "lime",
    "pink",
    "gray",
    "light_gray",
    "cyan",
    "purple",
    "blue",
    "brown",
    "green",
    "red",
    "black",
];
const PIECES: [(&str, &str); 4] = [
    ("head", "helmet"),
    ("chest", "chestplate"),
    ("legs", "leggings"),
    ("feet", "boots"),
];
const USUAL: [&str; 17] = [
    "skeleton[mainhand=bow]",
    "stray[mainhand=bow]",
    "bogged[mainhand=bow]",
    "parched[mainhand=bow]",
    "illusioner[mainhand=bow,aggressive=true]",
    "wither_skeleton[mainhand=stone_sword]",
    "zombified_piglin[mainhand=golden_sword]",
    "piglin[mainhand=golden_sword]",
    "piglin_brute[mainhand=golden_axe]",
    "pillager[mainhand=crossbow]",
    "vindicator[mainhand=iron_axe,aggressive=true]",
    "vex[mainhand=iron_sword]",
    "drowned[mainhand=trident]",
    "horse[color=chestnut,saddle=true]",
    "tropical_fish[color=orange,pattern=stripey,stripes=light_gray]",
    "item_frame[item=compass]",
    "glow_item_frame[item=spyglass]",
];
const HOMES: [(Home, &[&str]); 6] = [
    (
        Home::Desert,
        &[
            "husk",
            "camel",
            "camel_husk",
            "parched",
            "armadillo",
            "rabbit",
        ],
    ),
    (
        Home::Snow,
        &[
            "polar_bear",
            "snow_golem",
            "stray",
            "goat",
            "frostbite",
            "snowball",
            "ice_ball",
        ],
    ),
    (
        Home::Cave,
        &[
            "zombie",
            "skeleton",
            "creeper",
            "spider",
            "cave_spider",
            "bat",
            "silverfish",
            "warden",
            "zombie_villager",
            "bogged",
            "breeze",
            "breeze_wind_charge",
            "wind_charge",
            "slime",
            "giant",
            "sulfur_cube",
            "minecart",
            "witch",
            "vex",
            "allay",
        ],
    ),
    (
        Home::Shore,
        &[
            "squid",
            "glow_squid",
            "guardian",
            "elder_guardian",
            "dolphin",
            "turtle",
            "cod",
            "salmon",
            "tropical_fish",
            "pufferfish",
            "tadpole",
            "axolotl",
            "drowned",
            "nautilus",
            "zombie_nautilus",
            "trident",
            "fishing_bobber",
        ],
    ),
    (
        Home::Nether,
        &[
            "blaze",
            "ghast",
            "wither_skeleton",
            "piglin",
            "piglin_brute",
            "hoglin",
            "strider",
            "zoglin",
            "zombified_piglin",
            "magma_cube",
            "wither",
            "wither_skull",
            "fireball",
            "small_fireball",
        ],
    ),
    (
        Home::End,
        &[
            "enderman",
            "endermite",
            "shulker",
            "shulker_bullet",
            "ender_dragon",
            "dragon_fireball",
            "end_crystal",
            "ender_pearl",
            "eye_of_ender",
        ],
    ),
];

#[derive(Clone, Copy, PartialEq)]
enum Realm {
    All,
    In(Dimension),
    Things,
}

fn afloat(kind: &str) -> bool {
    kind.ends_with("boat") || kind.ends_with("raft")
}

fn home(kind: &str) -> Home {
    let found = HOMES.iter().find(|(_, kinds)| kinds.contains(&kind));
    match found {
        Some((home, _)) => *home,
        None if afloat(kind) => Home::Shore,
        None if kind.ends_with("minecart") => Home::Cave,
        None => Home::Meadow,
    }
}

fn lives_in(kind: &str, dimension: Dimension) -> bool {
    let own = match home(kind) {
        Home::Nether => Dimension::Nether,
        Home::End => Dimension::End,
        _ => Dimension::Overworld,
    };
    own == dimension || kind == "enderman"
}

fn lift(kind: &str, alive: bool) -> f32 {
    match kind {
        "ender_dragon" => 3.5,
        "ghast" | "happy_ghast" | "phantom" => 1.6,
        "wither" | "blaze" | "vex" | "allay" | "bee" | "bat" => 0.5,
        "elder_guardian" => -0.9,
        "guardian" | "nautilus" | "zombie_nautilus" => -0.45,
        "squid" | "glow_squid" => 0.1,
        "cod" | "salmon" | "tropical_fish" | "pufferfish" | "tadpole" | "axolotl" | "dolphin" => {
            -0.2
        }
        "turtle" => -0.35,
        "drowned" => -1.0,
        "painting" | "item_frame" | "glow_item_frame" => 1.2,
        "end_crystal" => 1.0,
        "armor_stand" | "evoker_fangs" | "tnt" | "cushion" => 0.0,
        _ if afloat(kind) => -0.35,
        _ if alive || kind.ends_with("minecart") => 0.0,
        _ => 0.9,
    }
}

fn usual(kind: &str) -> &str {
    let known = USUAL.iter().find(|look| read_look(look).0 == kind);
    known.map_or(kind, |look| look)
}

fn flag_name(flag: &str) -> String {
    match flag {
        "walking" => "Walk".to_string(),
        "chested" => "Chest".to_string(),
        "egg" => "With egg".to_string(),
        "cold" => "Shivering".to_string(),
        "aggressive" => "Attack".to_string(),
        _ => sentence(flag),
    }
}

fn sentence(name: &str) -> String {
    let mut text = name.replace('_', " ").replace("color", "colour");
    if let Some(first) = text.get_mut(..1) {
        first.make_ascii_uppercase();
    }
    text
}

struct Known {
    kind: String,
    name: String,
    alive: bool,
}

struct Learned {
    known: Vec<Known>,
    words: HashMap<String, String>,
    faces: egui::ColorImage,
}

fn learn(
    textures: &BlockTextures,
    kinds: Vec<String>,
    report: &dyn Fn(f32),
) -> Result<Learned, String> {
    let words = jar_words(Path::new(&textures.source));
    let count = kinds.len().max(1) as f32;
    let mut found = Vec::new();
    for (index, kind) in kinds.into_iter().enumerate() {
        report(index as f32 / count);
        thread::sleep(Duration::from_millis(1));
        let clip = textures.mob_clip(usual(&kind), Motion::Still);
        let Some(clip) = clip.filter(|clip| !clip.layers.is_empty()) else {
            continue;
        };
        let name = words.get(&format!("entity.minecraft.{kind}"));
        let known = Known {
            name: name.cloned().unwrap_or_else(|| pretty(&kind)),
            alive: textures.mob_lives(&kind),
            kind,
        };
        found.push((known, Some(clip)));
    }
    if found.is_empty() {
        return Err("This version's mobs cannot be read.".to_string());
    }
    found.sort_by(|(a, _), (b, _)| (!a.alive, &a.name).cmp(&(!b.alive, &b.name)));
    let (known, clips): (Vec<_>, Vec<_>) = found.into_iter().unzip();
    let sheet = render_mob_sheet(&textures.atlas, &clips, SHEET_COLUMNS, FACE);
    let size = [sheet.width, sheet.height];
    Ok(Learned {
        known,
        words,
        faces: egui::ColorImage::from_rgba_unmultiplied(size, &sheet.rgba),
    })
}

pub(super) struct Gallery {
    pub(super) kind: String,
    chosen: BTreeMap<String, String>,
    walk: bool,
    search: String,
    realm: Realm,
    learning: Job<f32, Learned>,
    learned: Option<u64>,
    known: Vec<Known>,
    words: HashMap<String, String>,
    sheet: Option<egui::TextureHandle>,
    probe: Job<(), (String, MobTraits)>,
    traits: HashMap<String, MobTraits>,
    listed: Vec<usize>,
    reveal: bool,
}

impl Default for Gallery {
    fn default() -> Self {
        Self {
            kind: FIRST.to_string(),
            chosen: BTreeMap::new(),
            walk: false,
            search: String::new(),
            realm: Realm::All,
            learning: Job::default(),
            learned: None,
            known: Vec::new(),
            words: HashMap::new(),
            sheet: None,
            probe: Job::default(),
            traits: HashMap::new(),
            listed: Vec::new(),
            reveal: true,
        }
    }
}

impl Gallery {
    pub(super) fn choose(&mut self, look: &str) {
        let look = if look.contains('[') {
            look
        } else {
            usual(look)
        };
        let (kind, traits) = read_look(look);
        if !self.known.is_empty() && self.about(kind).is_none() {
            return;
        }
        let mut chosen: BTreeMap<String, String> = traits
            .into_iter()
            .map(|(name, choice)| (name.to_string(), choice.to_string()))
            .collect();
        self.walk |= chosen.remove("walking").is_some();
        self.kind = kind.to_string();
        self.chosen = chosen;
        self.reveal = true;
    }

    pub(super) fn busy(&self) -> bool {
        self.learning.busy() || self.probe.busy()
    }

    pub(super) fn names(&self) -> impl Iterator<Item = (&str, &str, bool)> {
        let known = self.known.iter();
        known.map(|known| (known.kind.as_str(), known.name.as_str(), known.alive))
    }

    fn about(&self, kind: &str) -> Option<&Known> {
        self.known.iter().find(|known| known.kind == kind)
    }

    fn step(&mut self, by: isize) {
        let kinds = self.listed.iter().map(|at| &self.known[*at].kind);
        let at = kinds.into_iter().position(|kind| *kind == self.kind);
        let count = self.listed.len() as isize;
        if count > 0 {
            let next = at.map_or(0, |at| (at as isize + by).rem_euclid(count));
            let kind = self.known[self.listed[next as usize]].kind.clone();
            self.choose(&kind);
        }
    }

    fn look(&self) -> Arc<str> {
        let chosen = self.chosen.iter();
        let mut traits: Vec<String> = chosen.map(|(name, way)| format!("{name}={way}")).collect();
        if self.walk {
            traits.push("walking=true".to_string());
        }
        if traits.is_empty() {
            return self.kind.as_str().into();
        }
        format!("{}[{}]", self.kind, traits.join(",")).into()
    }

    fn pick(&mut self, name: &str, choice: Option<&str>) {
        match choice {
            Some(choice) => self.chosen.insert(name.to_string(), choice.to_string()),
            None => self.chosen.remove(name),
        };
        if name == "mainhand" && matches!(&*self.kind, "vindicator" | "illusioner") {
            self.pick("aggressive", choice.map(|_| "true"));
        }
    }

    fn matches(&self, known: &Known) -> bool {
        let wanted = self.search.trim().to_lowercase();
        let named = known.name.to_lowercase().contains(&wanted) || known.kind.contains(&wanted);
        named
            && match self.realm {
                Realm::All => true,
                Realm::In(realm) => known.alive && lives_in(&known.kind, realm),
                Realm::Things => !known.alive,
            }
    }

    fn word(&self, choice: &str) -> String {
        let homes = [
            ("painting.minecraft.", ".title"),
            ("entity.minecraft.villager.", ""),
            ("color.minecraft.", ""),
            ("item.minecraft.", ""),
            ("block.minecraft.", ""),
        ];
        let found = homes.iter().find_map(|(before, after)| {
            let word = self.words.get(&format!("{before}{choice}{after}"));
            word.filter(|_| choice != "none")
        });
        found.cloned().unwrap_or_else(|| sentence(choice))
    }

    fn shown_choice<'a>(&'a self, name: &str, choices: &'a [String]) -> Option<&'a str> {
        if let Some(chosen) = self.chosen.get(name) {
            return Some(chosen);
        }
        let default = ["none", "plains"];
        let default = choices.iter().find(|way| default.contains(&way.as_str()));
        default
            .or(choices.first())
            .filter(|_| !self.may_lack(name))
            .map(|way| way.as_str())
    }

    fn may_lack(&self, name: &str) -> bool {
        match name {
            "mainhand" | "body" | "carried" | "collar" => true,
            "item" => self.kind.ends_with("item_frame"),
            "color" => self.kind == "shulker",
            _ => false,
        }
    }

    fn armour(&self) -> Option<&str> {
        let worn = PIECES.iter().find_map(|(slot, _)| self.chosen.get(*slot));
        worn.and_then(|item| item.rsplit_once('_'))
            .map(|(material, _)| material)
    }

    fn put_on(&mut self, traits: &MobTraits, material: Option<&str>) {
        for (slot, piece) in PIECES {
            let item = material.map(|material| format!("{material}_{piece}"));
            let fits = traits.iter().find(|(name, _)| *name == slot);
            let item = item.filter(|item| fits.is_some_and(|(_, items)| items.contains(item)));
            self.pick(slot, item.as_deref());
        }
    }
}

impl McseedrApp {
    pub(super) fn mob_subject(&mut self, textures: &Arc<BlockTextures>) -> Subject {
        let gallery = &mut self.gallery;
        if !gallery.known.is_empty() && gallery.about(&gallery.kind).is_none() {
            let kind = gallery.known[0].kind.clone();
            gallery.choose(&kind);
        }
        let kind = &gallery.kind;
        let alive = gallery.about(kind).is_none_or(|known| known.alive);
        let look = gallery.look();
        Subject {
            home: home(kind),
            lift: match gallery.chosen.get("hangs_on").map(String::as_str) {
                Some("floor") => 0.04,
                _ => lift(kind, alive),
            },
            clip: textures.clip(&look),
            look,
        }
    }

    pub(super) fn poll_mobs(&mut self, ctx: &egui::Context) {
        let gallery = &mut self.gallery;
        match gallery.learning.poll() {
            Some(Ok(learned)) => {
                let smooth = egui::TextureOptions::LINEAR;
                gallery.sheet = Some(ctx.load_texture("mob faces", learned.faces, smooth));
                (gallery.known, gallery.words) = (learned.known, learned.words);
                gallery.reveal = true;
            }
            Some(Err(error)) => self.shell.warn(error),
            None => {}
        }
        if let Some(Ok((kind, traits))) = gallery.probe.poll() {
            if kind == gallery.kind {
                let known = |name: &str, way: &String| {
                    let choices = traits.iter().find(|(trait_name, _)| *trait_name == name);
                    choices.is_some_and(|(_, choices)| choices.contains(way))
                };
                gallery.chosen.retain(|name, way| known(name, way));
            }
            gallery.traits.insert(kind, traits);
        }
    }

    pub(super) fn learn_mobs(&mut self, ctx: &egui::Context) {
        let gallery = &mut self.gallery;
        let Some(textures) = &self.textures else {
            return;
        };
        if gallery.learned != Some(textures.atlas.id) {
            gallery.learned = Some(textures.atlas.id);
            gallery.traits.clear();
            gallery.probe.stop();
            gallery.known.clear();
            let textures = textures.clone();
            gallery.learning.run(ctx, move |report| {
                learn(&textures, textures.mob_kinds(), report)
            });
        }
        if !gallery.traits.contains_key(&gallery.kind) && !gallery.probe.busy() {
            let (textures, kind) = (textures.clone(), gallery.kind.clone());
            gallery.probe.run(ctx, move |_| {
                let traits = textures.mob_traits(&kind);
                Ok((kind, traits))
            });
        }
    }

    pub(super) fn mob_keys(&mut self, ctx: &egui::Context) {
        let pressed = |key| ctx.input(|input| input.key_pressed(key) && !input.modifiers.any());
        for (key, by) in [
            (egui::Key::ArrowLeft, -1),
            (egui::Key::ArrowRight, 1),
            (egui::Key::ArrowUp, -(COLUMNS as isize)),
            (egui::Key::ArrowDown, COLUMNS as isize),
        ] {
            if pressed(key) {
                self.gallery.step(by);
            }
        }
    }

    pub(super) fn gallery_filter(&mut self, ui: &mut egui::Ui) {
        let wide = ui.available_width();
        text_field(ui, &mut self.gallery.search, wide, "Search mobs");
        let realms = [
            (Realm::All, "All", ""),
            (Realm::In(Dimension::Overworld), "Overworld", ""),
            (Realm::In(Dimension::Nether), "Nether", ""),
            (Realm::In(Dimension::End), "End", ""),
            (Realm::Things, "Things", "Boats, frames, arrows and more"),
        ];
        segments(ui, &realms, &mut self.gallery.realm, Some(wide));
    }

    pub(super) fn gallery_panel(&mut self, ui: &mut egui::Ui) {
        let gallery = &mut self.gallery;
        let shown = gallery.known.iter().enumerate();
        gallery.listed = shown
            .filter(|(_, known)| gallery.matches(known))
            .map(|(at, _)| at)
            .collect();
        if !gallery.listed.is_empty() {
            self.mob_grid(ui);
            return;
        }
        if gallery.learning.busy() {
            let text = format!("Reading the mobs of Minecraft {}…", self.textures_version);
            empty_state(ui, icons::PAW_PRINT, &text);
            progress_bar(ui, self.gallery.learning.progress, 4.0);
            return;
        }
        let text = if gallery.known.is_empty() {
            "Mobs appear here once the game files are ready."
        } else {
            "Nothing matches."
        };
        empty_state(ui, icons::PAW_PRINT, text);
    }

    fn mob_grid(&mut self, ui: &mut egui::Ui) {
        const GAP: f32 = 6.0;
        let side = (ui.available_width() - GAP * (COLUMNS as f32 - 1.0)) / COLUMNS as f32;
        let step = vec2(side + GAP, side + NAME + GAP);
        let gallery = &mut self.gallery;
        let rows = gallery.listed.len().div_ceil(COLUMNS) as f32;
        let size = vec2(ui.available_width(), rows * step.y - GAP);
        let (area, _) = ui.allocate_exact_size(size, Sense::hover());
        let mut chosen = None;
        for (index, at) in gallery.listed.iter().copied().enumerate() {
            let Known { kind, name, .. } = &gallery.known[at];
            let cell = vec2((index % COLUMNS) as f32, (index / COLUMNS) as f32);
            let rect = Rect::from_min_size(area.min + cell * step, vec2(side, side + NAME));
            let on = *kind == gallery.kind;
            if on && std::mem::take(&mut gallery.reveal) {
                ui.scroll_to_rect(rect.expand(GAP), None);
            }
            if !ui.is_rect_visible(rect) {
                continue;
            }
            let response = ui.interact(rect, ui.scope_id().with(kind), Sense::click());
            response.widget_info(|| {
                egui::WidgetInfo::selected(egui::Role::Button, true, on, name.as_str())
            });
            let hover = ui.ctx().animate_bool(response.id, response.hovered());
            let fill = if on {
                c_accent_dim()
            } else {
                mix_color(c_card(), c_hover(), hover)
            };
            let painter = ui.painter();
            painter.rect_filled(rect, CornerRadius::same(RADIUS), fill);
            if on {
                let line = egui::Stroke::new(1.5, c_accent());
                let inside = egui::StrokeKind::Inside;
                painter.rect_stroke(rect, CornerRadius::same(RADIUS), line, inside);
            }
            if let Some(sheet) = &gallery.sheet {
                let whole = sheet.resolution_vec2() / FACE as f32;
                let cell = vec2((at % SHEET_COLUMNS) as f32, (at / SHEET_COLUMNS) as f32);
                let uv = Rect::from_min_size((cell / whole).to_pos2(), vec2(1.0, 1.0) / whole);
                let grow = 3.0 * hover - 5.0;
                let spot = Rect::from_min_size(rect.min, vec2(side, side)).expand(grow);
                painter.image(sheet.id(), spot, uv, Color32::WHITE);
            }
            let color = if on {
                c_accent()
            } else {
                mix_color(c_muted(), c_text(), hover)
            };
            let galley = elided(ui, name, FontId::proportional(11.5), color, side - 8.0);
            let at = pos2(rect.center().x, rect.bottom() - 11.0);
            let label = Align2::CENTER_CENTER.anchor_size(at, galley.size());
            painter.galley(label.min, galley, color);
            if with_focus_ring(response, RADIUS).clicked() {
                chosen = Some(kind.clone());
            }
        }
        if let Some(kind) = chosen {
            gallery.choose(&kind);
            gallery.reveal = false;
        }
    }

    pub(super) fn mob_dock(&mut self, ctx: &egui::Context, window: Rect) {
        self.learn_mobs(ctx);
        if self.textures.is_none() {
            self.studio.dock = 0.0;
            return;
        }
        let free = self.free_rect(window);
        let width = (free.width() - 26.0).min(DOCK_WIDTH);
        let at = pos2(free.center().x, window.bottom() - MARGIN);
        let margin = egui::Margin::symmetric(13, 10);
        let rect = float(ctx, "mob-dock", Align2::CENTER_BOTTOM, at, margin, |ui| {
            ui.set_width(width);
            ui.horizontal(|ui| self.mob_title(ui, ctx, width));
            self.mob_choices(ui, width);
        });
        self.studio.dock = rect.height() + GAP;
    }

    fn mob_title(&mut self, ui: &mut egui::Ui, ctx: &egui::Context, width: f32) {
        ui.spacing_mut().item_spacing.x = 4.0;
        let back = icon_btn(icons::CARET_LEFT, "Previous mob").small();
        if back.clicked(ui) {
            self.gallery.step(-1);
        }
        if icon_btn(icons::CARET_RIGHT, "Next mob").small().clicked(ui) {
            self.gallery.step(1);
        }
        ui.add_space(4.0);
        let kind = self.gallery.kind.clone();
        let name = self.gallery.about(&kind);
        let name = name.map_or_else(|| pretty(&kind), |known| known.name.clone());
        ui.label(bold(name, 15.0));
        if width > 460.0 {
            let id = format!("minecraft:{kind}");
            let text = egui::RichText::new(&id)
                .monospace()
                .size(11.5)
                .color(c_muted());
            let label = ui.add(egui::Label::new(text).sense(Sense::click()));
            if label.on_hover_text("Copy the name for commands").clicked() {
                self.copy(ctx, id);
            }
        }
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            let turning = &mut self.prefs.turntable;
            let turn = icon_btn(icons::ARROW_CLOCKWISE, "Turn slowly").small();
            if turn.on(*turning).clicked(ui) {
                *turning = !*turning;
            }
        });
    }

    fn mob_choices(&mut self, ui: &mut egui::Ui, width: f32) {
        let gallery = &mut self.gallery;
        let Some(traits) = gallery.traits.get(&gallery.kind).cloned() else {
            return;
        };
        if traits.is_empty() {
            return;
        }
        let dyed = |choices: &[String]| choices.iter().eq(DYES.iter());
        let flag = |choices: &[String]| choices[0] == "false";
        let worn = |name: &str| PIECES.iter().any(|(slot, _)| *slot == name);
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = vec2(4.0, 5.0);
            for (name, _) in traits.iter().filter(|(_, choices)| flag(choices)) {
                let on = match *name {
                    "walking" => gallery.walk,
                    _ => gallery.chosen.contains_key(*name),
                };
                if btn(&flag_name(name)).small().on(on).clicked(ui) {
                    match *name {
                        "walking" => gallery.walk = !on,
                        _ => gallery.pick(name, (!on).then_some("true")),
                    }
                }
            }
            for (name, choices) in &traits {
                let jobless = gallery.chosen.get("job").is_none_or(|job| job == "none");
                if flag(choices) || dyed(choices) || worn(name) || *name == "level" && jobless {
                    continue;
                }
                let shown = gallery.shown_choice(name, choices).map(str::to_string);
                let bare = gallery.may_lack(name);
                if choices.len() <= FEW && !bare && *name != "level" {
                    ui.add_space(6.0);
                    for choice in choices {
                        let on = shown.as_ref() == Some(choice);
                        if btn(&gallery.word(choice)).small().on(on).clicked(ui) {
                            gallery.pick(name, Some(choice));
                        }
                    }
                    continue;
                }
                let caption = match *name {
                    "mainhand" => "Item".to_string(),
                    "body" => "Wears".to_string(),
                    name => sentence(name),
                };
                let mut options: Vec<(Option<&str>, String)> = Vec::new();
                options.extend(bare.then(|| (None, "None".to_string())));
                options.extend(choices.iter().map(|way| (Some(&**way), gallery.word(way))));
                if let Some(choice) = choice_list(ui, &caption, &options, shown.as_deref()) {
                    gallery.pick(name, choice);
                }
            }
            if let Some((_, helmets)) = traits.iter().find(|(name, _)| *name == "head") {
                let sets = helmets
                    .iter()
                    .filter_map(|item| item.strip_suffix("_helmet"));
                let mut options = vec![(None, "None".to_string())];
                options.extend(sets.map(|set| (Some(set), sentence(set))));
                let shown = gallery.armour().map(str::to_string);
                if let Some(set) = choice_list(ui, "Armour", &options, shown.as_deref()) {
                    gallery.put_on(&traits, set);
                }
            }
        });
        for (name, choices) in traits.iter().filter(|(_, choices)| dyed(choices)) {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 3.0;
                let shown = gallery.shown_choice(name, choices).map(str::to_string);
                if width > 560.0 {
                    let label = egui::Label::new(egui::RichText::new(sentence(name)).size(12.0));
                    ui.add_sized(vec2(58.0, 26.0), label);
                }
                if gallery.may_lack(name) && swatch(ui, None, "None", shown.is_none()) {
                    gallery.pick(name, None);
                }
                for (choice, [r, g, b]) in choices.iter().zip(DYE_COLORS) {
                    let color = Some(Color32::from_rgb(r, g, b));
                    let on = shown.as_ref() == Some(choice);
                    if swatch(ui, color, &gallery.word(choice), on) {
                        gallery.pick(name, Some(choice));
                    }
                }
            });
        }
    }
}

fn choice_list<'a>(
    ui: &mut egui::Ui,
    caption: &str,
    options: &[(Option<&'a str>, String)],
    shown: Option<&str>,
) -> Option<Option<&'a str>> {
    let size = vec2(176.0, CONTROL_SMALL);
    if ui.available_size_before_wrap().x < size.x {
        ui.end_row();
    }
    let current = options.iter().find(|(value, _)| *value == shown);
    let current = current.map_or("", |(_, label)| label.as_str());
    let mut picked = None;
    let title = format!("{caption}: {current}");
    select(ui, caption, &title, size, |ui| {
        for (value, label) in options {
            if ui.selectable_label(*value == shown, label).clicked() {
                picked = Some(*value);
            }
        }
    });
    picked
}

fn swatch(ui: &mut egui::Ui, color: Option<Color32>, name: &str, on: bool) -> bool {
    let (rect, response) = ui.allocate_exact_size(vec2(26.0, 26.0), Sense::click());
    response.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, on, name));
    let hover = ui.ctx().animate_bool(response.id, response.hovered() || on);
    let line = if on { c_accent() } else { c_border_soft() };
    let painter = ui.painter();
    painter.rect(
        rect.shrink(3.0 - 1.5 * hover),
        CornerRadius::same(RADIUS_SMALL),
        color.unwrap_or(c_placeholder()),
        egui::Stroke::new(1.0 + hover, line),
        egui::StrokeKind::Inside,
    );
    if color.is_none() {
        let font = FontId::proportional(13.0);
        painter.text(
            rect.center(),
            Align2::CENTER_CENTER,
            icons::X,
            font,
            c_muted(),
        );
    }
    let response = with_focus_ring(response, RADIUS_SMALL);
    response.on_hover_text(name).clicked()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn known(kinds: &[&str]) -> Vec<Known> {
        let known = kinds.iter().map(|kind| Known {
            kind: kind.to_string(),
            name: pretty(kind),
            alive: !afloat(kind),
        });
        known.collect()
    }

    #[test]
    fn stepping_walks_through_the_shown_list() {
        let mut gallery = Gallery {
            known: known(&["cow", "fox", "oak_boat", "skeleton"]),
            listed: vec![0, 1, 3],
            ..Gallery::default()
        };
        gallery.step(1);
        assert_eq!(&*gallery.look(), "skeleton[mainhand=bow]");
        gallery.walk = true;
        gallery.step(1);
        assert_eq!(&*gallery.look(), "cow[walking=true]");
        gallery.step(-1);
        assert_eq!(gallery.kind, "skeleton");
        gallery.choose("wolf");
        assert_eq!(gallery.kind, "skeleton");
        gallery.search = "olar b".to_string();
        let bear = &known(&["polar_bear"])[0];
        let enderman = &known(&["enderman"])[0];
        let boat = &known(&["oak_boat"])[0];
        assert!(gallery.matches(bear) && !gallery.matches(enderman));
        gallery.search.clear();
        gallery.realm = Realm::In(Dimension::End);
        assert!(gallery.matches(enderman) && !gallery.matches(bear));
        gallery.realm = Realm::Things;
        assert!(gallery.matches(boat) && !gallery.matches(bear));
    }

    #[test]
    fn a_set_of_armour_only_takes_pieces_the_mob_can_wear() {
        let list = |items: &[&str]| items.iter().map(|item| item.to_string()).collect();
        let traits: MobTraits = vec![
            ("head", list(&["iron_helmet", "turtle_helmet"])),
            ("chest", list(&["iron_chestplate"])),
        ];
        let mut gallery = Gallery::default();
        gallery.choose("zombie");
        gallery.put_on(&traits, Some("iron"));
        let whole = "zombie[chest=iron_chestplate,head=iron_helmet]";
        assert_eq!(&*gallery.look(), whole);
        assert_eq!(gallery.armour(), Some("iron"));
        gallery.put_on(&traits, Some("turtle"));
        assert_eq!(&*gallery.look(), "zombie[head=turtle_helmet]");
        gallery.put_on(&traits, None);
        assert_eq!(&*gallery.look(), "zombie");
    }

    #[test]
    fn the_games_own_mobs_fill_the_gallery() {
        let Some(textures) = BlockTextures::load() else {
            return;
        };
        let kinds = ["chest_minecart", "marker", "wither_skeleton", "cow"];
        let learned = learn(&textures, kinds.map(String::from).to_vec(), &|_| {});
        let learned = learned.expect("the client jar has mobs");
        let known = learned.known.iter();
        let known: Vec<_> = known.map(|known| (&*known.name, known.alive)).collect();
        let expected = [
            ("Cow", true),
            ("Wither Skeleton", true),
            ("Minecart with Chest", false),
        ];
        assert_eq!(known, expected);
        let faces = [learned.faces.width(), learned.faces.height()];
        assert_eq!(faces, [SHEET_COLUMNS * FACE, FACE]);
    }
}
