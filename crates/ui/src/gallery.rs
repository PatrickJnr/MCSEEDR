use super::*;
use egui::{Align2, Color32, CornerRadius, FontId, Rect, Sense, pos2, vec2};
use mcseedr_core::{
    AtlasImage, DYE_COLORS, ENTITY_FLAG_BABY, ENTITY_FLAG_CHEST, ENTITY_FLAG_SADDLE,
    ENTITY_FLAG_TAME, ENTITY_FLAG_WALKING, ENTITY_KINDS, SimpleEntity, entity_slot,
    item_model_code,
};
use mcseedr_renderer::{
    gallery_baby_model, gallery_keyframed, gallery_mob_mesh, render_gallery_mesh,
};
use rayon::prelude::*;
use studio::{Home, Subject};

const COLUMNS: usize = 3;
const NAME: f32 = 20.0;
const FACE: usize = 128;
const SHEET_COLUMNS: usize = 12;
const FACE_ANGLE: f64 = -35.0;
const DOCK_WIDTH: f32 = 720.0;
const POSES_PER_SECOND: f32 = 30.0;
const RED: u8 = 15;
const DYES: [&str; 16] = [
    "White",
    "Orange",
    "Magenta",
    "Light blue",
    "Yellow",
    "Lime",
    "Pink",
    "Gray",
    "Light gray",
    "Cyan",
    "Purple",
    "Blue",
    "Brown",
    "Green",
    "Red",
    "Black",
];
const JOBS: [&str; 15] = [
    "None",
    "Armorer",
    "Butcher",
    "Cartographer",
    "Cleric",
    "Farmer",
    "Fisherman",
    "Fletcher",
    "Leatherworker",
    "Librarian",
    "Mason",
    "Nitwit",
    "Shepherd",
    "Toolsmith",
    "Weaponsmith",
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
    (Home::Snow, &["polar_bear", "snow_golem", "stray", "goat"]),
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
            "boat",
        ],
    ),
    (
        Home::Nether,
        &[
            "blaze",
            "ghast",
            "wither_skeleton",
            "piglin",
            "hoglin",
            "strider",
            "zoglin",
            "zombified_piglin",
            "magma_cube",
            "wither",
        ],
    ),
    (
        Home::End,
        &["enderman", "endermite", "shulker", "ender_dragon"],
    ),
];

#[derive(Clone, Copy)]
enum Choices {
    None,
    Dyes { bare: bool },
    Names(&'static [&'static str]),
}

fn choices(kind: &str) -> (Choices, u8) {
    match kind {
        "sheep" => (Choices::Dyes { bare: false }, 0),
        "wolf" | "cat" | "llama" => (Choices::Dyes { bare: true }, RED),
        "horse" => {
            const MARKS: &[&str] = &["Plain", "White", "White dots", "White field", "Black dots"];
            (Choices::Names(MARKS), 0)
        }
        "mooshroom" => (Choices::Names(&["Red", "Brown"]), 0),
        "panda" => {
            const GENES: &[&str] = &[
                "Normal",
                "Lazy",
                "Worried",
                "Playful",
                "Aggressive",
                "Weak",
                "Brown",
            ];
            (Choices::Names(GENES), 0)
        }
        "villager" => (Choices::Names(&JOBS), 0),
        _ => (Choices::None, 0),
    }
}

fn home(kind: &str) -> Home {
    let found = HOMES.iter().find(|(_, kinds)| kinds.contains(&kind));
    found.map_or(Home::Meadow, |(home, _)| *home)
}

fn lives_in(kind: &str, dimension: Dimension) -> bool {
    let own = match home(kind) {
        Home::Nether => Dimension::Nether,
        Home::End => Dimension::End,
        _ => Dimension::Overworld,
    };
    own == dimension || kind == "enderman"
}

fn lift(kind: &str) -> f32 {
    match kind {
        "ender_dragon" => 3.5,
        "ghast" | "happy_ghast" | "phantom" => 1.6,
        "wither" | "blaze" | "vex" | "allay" | "bee" | "bat" => 0.5,
        "squid" | "glow_squid" | "guardian" | "elder_guardian" | "dolphin" | "nautilus"
        | "zombie_nautilus" => 0.9,
        "cod" | "salmon" | "tropical_fish" | "pufferfish" | "tadpole" | "axolotl" => 0.4,
        "boat" | "turtle" => -0.35,
        "drowned" => -1.0,
        _ => 0.0,
    }
}

fn held_item(kind: &str) -> Option<&'static str> {
    Some(match kind {
        "skeleton" | "stray" | "bogged" | "parched" | "illusioner" => "bow",
        "wither_skeleton" => "stone_sword",
        "zombified_piglin" | "piglin" => "golden_sword",
        "pillager" => "crossbow",
        "vindicator" => "iron_axe",
        "vex" => "iron_sword",
        "zombie" | "husk" | "zombie_villager" => "iron_shovel",
        "drowned" => "trident",
        "witch" => "potion",
        _ => return None,
    })
}

fn armour(kind: &str) -> u8 {
    match kind {
        "skeleton" | "stray" | "bogged" | "parched" | "wither_skeleton" => 4,
        "piglin" => 2,
        "zombie" | "husk" | "drowned" | "zombie_villager" => 1,
        "copper_golem" => 6,
        _ => 0,
    }
}

fn gear(kind: &str) -> Option<&'static str> {
    Some(match kind {
        "horse" => "Saddle and armour",
        "skeleton_horse" | "zombie_horse" | "camel" | "camel_husk" | "pig" | "strider"
        | "nautilus" => "Saddle",
        "donkey" | "mule" => "Saddle and chest",
        "llama" | "trader_llama" => "Chest",
        _ => return None,
    })
}

fn shown_kind(kind: &str) -> bool {
    !kind.starts_with("villager_") && !matches!(kind, "player" | "item" | "falling_block")
}

pub(super) struct Gallery {
    kind: &'static str,
    search: String,
    realm: Option<Dimension>,
    choice: u8,
    baby: bool,
    held: bool,
    armour: bool,
    gear: bool,
    walk: bool,
    faces: Job<(), egui::ColorImage>,
    faces_of: Option<u64>,
    sheet: Option<egui::TextureHandle>,
    known: Vec<&'static str>,
    listed: Vec<&'static str>,
    reveal: bool,
}

impl Default for Gallery {
    fn default() -> Self {
        Self {
            kind: "fox",
            search: String::new(),
            realm: None,
            choice: 0,
            baby: false,
            held: true,
            armour: false,
            gear: true,
            walk: false,
            faces: Job::default(),
            faces_of: None,
            sheet: None,
            known: Vec::new(),
            listed: Vec::new(),
            reveal: true,
        }
    }
}

impl Gallery {
    pub(super) fn choose(&mut self, name: &str) {
        let known = ENTITY_KINDS.iter().find(|kind| **kind == name);
        let Some(kind) = known.filter(|kind| shown_kind(kind)) else {
            return;
        };
        self.kind = kind;
        self.choice = choices(kind).1;
        self.baby = false;
        self.reveal = true;
    }

    fn step(&mut self, by: isize) {
        let at = self.listed.iter().position(|kind| *kind == self.kind);
        let count = self.listed.len() as isize;
        if count > 0 {
            let next = at.map_or(0, |at| (at as isize + by).rem_euclid(count));
            self.choose(self.listed[next as usize]);
        }
    }

    fn entity(&self) -> SimpleEntity {
        let kind = match (self.kind, self.choice) {
            ("villager", 1..) => {
                let job = JOBS[usize::from(self.choice).min(JOBS.len() - 1)];
                format!("villager_{}", job.to_lowercase())
            }
            (kind, _) => kind.to_string(),
        };
        let mut entity = SimpleEntity::new(kind, 0.0, 0.0, 0.0, 0.0);
        let choice = self.choice;
        match self.kind {
            "sheep" => entity.color = choice,
            "horse" => (entity.variant, entity.marking) = (4, choice),
            "mooshroom" | "panda" => entity.variant = choice,
            "llama" if choice > 0 => entity.equipment[6] = 15 + choice,
            "wolf" | "cat" if choice > 0 => {
                entity.collar = choice - 1;
                entity.flags |= ENTITY_FLAG_TAME;
            }
            _ => {}
        }
        if self.walk {
            entity.flags |= ENTITY_FLAG_WALKING;
        }
        if self.baby && gallery_baby_model(self.kind).is_some() {
            entity.flags |= ENTITY_FLAG_BABY;
            return entity;
        }
        if let Some(item) = held_item(self.kind).filter(|_| self.held) {
            entity.held_items[0] = item_model_code(item);
        }
        if self.armour {
            entity.equipment[..4].fill(armour(self.kind));
        }
        if self.gear {
            match self.kind {
                "llama" | "trader_llama" => entity.flags |= ENTITY_FLAG_CHEST,
                "donkey" | "mule" => entity.flags |= ENTITY_FLAG_SADDLE | ENTITY_FLAG_CHEST,
                "horse" => {
                    entity.flags |= ENTITY_FLAG_SADDLE;
                    entity.equipment[6] = 84;
                }
                kind if gear(kind).is_some() => entity.flags |= ENTITY_FLAG_SADDLE,
                _ => {}
            }
        }
        entity
    }

    fn matches(&self, kind: &str) -> bool {
        let wanted = self.search.trim().to_lowercase();
        let name = pretty(kind).to_lowercase();
        (name.contains(&wanted) || kind.contains(&wanted))
            && self.realm.is_none_or(|realm| lives_in(kind, realm))
    }
}

fn draw_faces(atlas: &AtlasImage, kinds: &[&'static str]) -> egui::ColorImage {
    let rows = kinds.len().div_ceil(SHEET_COLUMNS).max(1);
    let size = [SHEET_COLUMNS * FACE, rows * FACE];
    let mut sheet = vec![0u8; size[0] * size[1] * 4];
    let faces: Vec<_> = kinds
        .par_iter()
        .map(|kind| {
            let mob = Gallery {
                kind,
                choice: choices(kind).1,
                ..Gallery::default()
            };
            let mesh = gallery_mob_mesh(atlas, &mob.entity(), 0.0)?;
            render_gallery_mesh(atlas, &mesh, FACE_ANGLE, 0.0, FACE, FACE, None)
        })
        .collect();
    for (index, face) in faces.iter().enumerate() {
        let Some(face) = face else {
            continue;
        };
        let left = index % SHEET_COLUMNS * FACE;
        let top = index / SHEET_COLUMNS * FACE;
        for row in 0..FACE {
            let start = ((top + row) * size[0] + left) * 4;
            let line = &face.rgba[row * FACE * 4..][..FACE * 4];
            sheet[start..start + FACE * 4].copy_from_slice(line);
        }
    }
    egui::ColorImage::from_rgba_unmultiplied(size, &sheet)
}

impl McseedrApp {
    pub(super) fn mob_subject(&mut self) -> Subject {
        let gallery = &mut self.gallery;
        if !gallery.known.is_empty() && !gallery.known.contains(&gallery.kind) {
            gallery.choose(gallery.known[0]);
        }
        let kind = gallery.kind;
        let entity = gallery.entity();
        let keyframed = gallery_keyframed(kind, entity.baby()) && self.prefs.animations;
        let clock = self.studio.clock();
        Subject {
            name: format!("{kind} {} {}", entity.baby(), entity.saddle()),
            home: home(kind),
            lift: lift(kind),
            entity: Some(entity),
            quads: Vec::new(),
            moment: keyframed.then(|| (clock * POSES_PER_SECOND).floor() / POSES_PER_SECOND),
        }
    }

    fn learn_mobs(&mut self, ctx: &egui::Context) {
        let gallery = &mut self.gallery;
        if let Some(Ok(image)) = gallery.faces.poll() {
            let sheet = ctx.load_texture("mob faces", image, egui::TextureOptions::LINEAR);
            gallery.sheet = Some(sheet);
        }
        let Some(textures) = &self.textures else {
            return;
        };
        if gallery.faces_of == Some(textures.atlas.id) {
            return;
        }
        gallery.faces_of = Some(textures.atlas.id);
        gallery.sheet = None;
        let map = textures.atlas.mapping();
        let drawn = |kind: &str| entity_slot(kind).is_some_and(|slot| map.has_entity(slot));
        let boxes = |kind: &str| matches!(kind, "boat" | "minecart" | "arrow");
        gallery.known = ENTITY_KINDS
            .into_iter()
            .filter(|kind| shown_kind(kind) && (drawn(kind) || boxes(kind)))
            .collect();
        gallery.known.sort_unstable();
        let (textures, kinds) = (textures.clone(), gallery.known.clone());
        gallery
            .faces
            .run(ctx, move |_| Ok(draw_faces(&textures.atlas, &kinds)));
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
            (None, "All", ""),
            (Some(Dimension::Overworld), "Overworld", ""),
            (Some(Dimension::Nether), "Nether", ""),
            (Some(Dimension::End), "End", ""),
        ];
        segments(ui, &realms, &mut self.gallery.realm, Some(wide));
    }

    pub(super) fn gallery_panel(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        self.learn_mobs(ctx);
        let gallery = &mut self.gallery;
        let known = gallery.known.iter().copied();
        gallery.listed = known.filter(|kind| gallery.matches(kind)).collect();
        if gallery.listed.is_empty() {
            let text = if gallery.known.is_empty() {
                "Mobs appear here once the game files are ready."
            } else {
                "No mob matches."
            };
            empty_state(ui, icons::PAW_PRINT, text);
            return;
        }
        self.mob_grid(ui);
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
        for (index, kind) in gallery.listed.iter().copied().enumerate() {
            let cell = vec2((index % COLUMNS) as f32, (index / COLUMNS) as f32);
            let rect = Rect::from_min_size(area.min + cell * step, vec2(side, side + NAME));
            let on = kind == gallery.kind;
            if on && std::mem::take(&mut gallery.reveal) {
                ui.scroll_to_rect(rect.expand(GAP), None);
            }
            if !ui.is_rect_visible(rect) {
                continue;
            }
            let name = pretty(kind);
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
            let at = gallery.known.iter().position(|known| *known == kind);
            if let (Some(sheet), Some(at)) = (&gallery.sheet, at) {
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
            let galley = elided(ui, &name, FontId::proportional(11.5), color, side - 8.0);
            let at = pos2(rect.center().x, rect.bottom() - 11.0);
            let label = Align2::CENTER_CENTER.anchor_size(at, galley.size());
            painter.galley(label.min, galley, color);
            if with_focus_ring(response, RADIUS).clicked() {
                chosen = Some(kind);
            }
        }
        if let Some(kind) = chosen {
            gallery.choose(kind);
            gallery.reveal = false;
        }
    }

    pub(super) fn mob_dock(&mut self, ctx: &egui::Context, window: Rect) {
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
            self.mob_choices(ui);
        });
        self.studio.dock = rect.height() + GAP;
    }

    fn mob_title(&mut self, ui: &mut egui::Ui, ctx: &egui::Context, width: f32) {
        let kind = self.gallery.kind;
        ui.spacing_mut().item_spacing.x = 4.0;
        if icon_btn(icons::CARET_LEFT, "Previous mob")
            .small()
            .clicked(ui)
        {
            self.gallery.step(-1);
        }
        if icon_btn(icons::CARET_RIGHT, "Next mob").small().clicked(ui) {
            self.gallery.step(1);
        }
        ui.add_space(4.0);
        ui.label(bold(pretty(kind), 15.0));
        if width > 560.0 {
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
            ui.spacing_mut().item_spacing.x = 4.0;
            let turning = &mut self.prefs.turntable;
            if icon_btn(icons::ARROW_CLOCKWISE, "Turn slowly")
                .small()
                .on(*turning)
                .clicked(ui)
            {
                *turning = !*turning;
            }
            let gallery = &mut self.gallery;
            let young = gallery_baby_model(kind).is_some();
            let grown = !(young && gallery.baby);
            let gear_name = gear(kind).filter(|_| grown);
            let options = [
                (young, "Baby", "Show the young one", &mut gallery.baby),
                (true, "Walk", "Move the legs", &mut gallery.walk),
                (
                    grown && held_item(kind).is_some(),
                    "Item",
                    "Hold its usual item",
                    &mut gallery.held,
                ),
                (
                    grown && armour(kind) != 0,
                    "Armour",
                    "Wear a full set of armour",
                    &mut gallery.armour,
                ),
                (
                    gear_name.is_some(),
                    gear_name.unwrap_or_default(),
                    "Ready for a ride",
                    &mut gallery.gear,
                ),
            ];
            for (shown, label, tip, value) in options {
                if shown && btn(label).small().tip(tip).on(*value).clicked(ui) {
                    *value = !*value;
                }
            }
        });
    }

    fn mob_choices(&mut self, ui: &mut egui::Ui) {
        let gallery = &mut self.gallery;
        let choices = choices(gallery.kind).0;
        if matches!(choices, Choices::None) {
            return;
        }
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = vec2(4.0, 4.0);
            match choices {
                Choices::None => {}
                Choices::Names(names) => {
                    for (index, name) in names.iter().enumerate() {
                        let on = usize::from(gallery.choice) == index;
                        if btn(name).small().on(on).clicked(ui) {
                            gallery.choice = index as u8;
                        }
                    }
                }
                Choices::Dyes { bare } => {
                    if bare && swatch(ui, None, "None", gallery.choice == 0) {
                        gallery.choice = 0;
                    }
                    for (index, name) in DYES.into_iter().enumerate() {
                        let [r, g, b] = DYE_COLORS[index];
                        let value = index as u8 + u8::from(bare);
                        let color = Some(Color32::from_rgb(r, g, b));
                        if swatch(ui, color, name, gallery.choice == value) {
                            gallery.choice = value;
                        }
                    }
                }
            }
        });
    }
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

    #[test]
    fn every_listed_home_and_job_names_a_real_mob() {
        for kind in HOMES.iter().flat_map(|(_, kinds)| *kinds) {
            assert!(ENTITY_KINDS.contains(kind), "{kind} is not a mob");
        }
        let mut gallery = Gallery::default();
        gallery.choose("villager");
        for job in 0..JOBS.len() as u8 {
            gallery.choice = job;
            let kind = gallery.entity().kind;
            assert!(ENTITY_KINDS.contains(&kind.as_str()), "{kind} is not a mob");
        }
    }

    #[test]
    fn stepping_walks_through_the_shown_list() {
        let mut gallery = Gallery {
            listed: vec!["cow", "fox", "wolf"],
            ..Gallery::default()
        };
        gallery.step(1);
        assert_eq!((gallery.kind, gallery.choice), ("wolf", RED));
        gallery.step(1);
        assert_eq!((gallery.kind, gallery.choice), ("cow", 0));
        gallery.step(-1);
        assert_eq!(gallery.kind, "wolf");
        assert!(gallery.entity().tame());
        gallery.search = "olar b".to_string();
        assert!(gallery.matches("polar_bear") && !gallery.matches("cow"));
        gallery.realm = Some(Dimension::End);
        gallery.search.clear();
        assert!(gallery.matches("enderman") && !gallery.matches("fox"));
    }
}
