use super::*;
use egui::{Align2, Id, Key, Modal, Modifiers, vec2};

const MOST: usize = 60;
const WIDTH: f32 = 580.0;

type Run = Box<dyn FnOnce(&mut McseedrApp, &egui::Context)>;
type Command = fn(&mut McseedrApp, &egui::Context);
type Switch = fn(&mut UiSettings) -> &mut bool;

struct Entry {
    icon: Glyph<'static>,
    title: String,
    side: String,
    words: &'static str,
    run: Run,
}

#[derive(Default)]
pub(super) struct Palette {
    open: bool,
    typed: String,
    at: usize,
}

const COMMANDS: [(&str, &str, &str, &str, Command); 18] = [
    (
        icons::HOUSE,
        "Back to the start",
        "Home",
        "reset origin centre camera",
        |app, _| app.go_home(),
    ),
    (
        icons::DICE_FIVE,
        "Random world",
        "",
        "seed dice new",
        |app, ctx| app.random_world(ctx),
    ),
    (
        icons::FOLDER_OPEN,
        "Open a Minecraft world",
        "",
        "save folder level.dat seed my own",
        |app, ctx| {
            app.shell.open(Tool::World, SAVES_TAB);
            app.pick(Picked::Save, ctx);
        },
    ),
    (
        icons::MAGNIFYING_GLASS,
        "Find my Minecraft worlds",
        "",
        "save folder scan launcher prism curseforge modrinth",
        |app, ctx| app.find_saves(ctx),
    ),
    (
        icons::STAR,
        "Save or forget this world",
        "",
        "star bookmark favourite seed",
        |app, _| app.toggle_saved(),
    ),
    (
        icons::MAP_PIN,
        "Save this place",
        "F4",
        "bookmark pin camera",
        |app, _| app.save_place(),
    ),
    (icons::FLAG, "Next saved place", "V", "visit", |app, ctx| {
        app.next_place(ctx)
    }),
    (icons::COMPASS, "World spawn", "", "go start", |app, ctx| {
        app.find_spawn(ctx)
    }),
    (
        icons::COPY,
        "Copy the seed",
        "",
        "number clipboard",
        |app, ctx| {
            if let Some(seed) = app.seed() {
                app.copy(ctx, seed.signed().to_string());
            }
        },
    ),
    (
        icons::LINK_SIMPLE,
        "Copy a link to this world",
        "",
        "share url mcseedr clipboard",
        |app, ctx| {
            let link = app.link_here();
            app.copy_link(link, ctx);
        },
    ),
    (
        icons::COPY,
        "Copy the coordinates",
        "",
        "position xyz clipboard",
        |app, ctx| {
            let [x, y, z] = app.rig.goal().at.map(|at| at.floor() as i64);
            app.copy(ctx, format!("{x} {y} {z}"));
        },
    ),
    (
        icons::CAMERA,
        "Take a picture",
        "F2",
        "screenshot photo",
        |app, ctx| app.take_picture(ctx),
    ),
    (
        icons::MAP_TRIFOLD,
        "Switch between 3D and map",
        "M",
        "view stage",
        |app, _| app.flip_stage(),
    ),
    (
        icons::STACK,
        "Cut the world open",
        "",
        "slice section cave underground",
        |app, _| app.set_slice(app.applied_cut.is_none()),
    ),
    (
        icons::ARROWS_OUT,
        "Full screen",
        "F11",
        "window fullscreen",
        |_, ctx| full_screen(ctx),
    ),
    (
        icons::EYE_SLASH,
        "Hide the interface",
        "H",
        "clean",
        |app, _| app.shell.hide(true),
    ),
    (
        icons::KEYBOARD,
        "Keyboard shortcuts",
        "F1",
        "help keys mouse",
        |app, _| app.shell.keys_open = true,
    ),
    (
        icons::ARROW_CLOCKWISE,
        "Check for updates",
        "",
        "look new version release",
        |app, ctx| app.check_updates(false, ctx),
    ),
];

const SWITCHES: [(&str, &str, &str, &str, Switch); 12] = [
    (icons::SUN, "Let time pass", "", "day night", |prefs| {
        &mut prefs.time_cycle
    }),
    (icons::CLOUD_RAIN, "Rain and snow", "", "weather", |prefs| {
        &mut prefs.weather
    }),
    (icons::EYE, "Night vision", "L", "light dark", |prefs| {
        &mut prefs.night_vision
    }),
    (
        icons::SPARKLE,
        "Shader effects",
        "",
        "graphics plain",
        |prefs| &mut prefs.visual_effects,
    ),
    (icons::SUN_HORIZON, "Shadows", "", "graphics", |prefs| {
        &mut prefs.shadows
    }),
    (
        icons::MOUNTAINS,
        "Far terrain",
        "",
        "horizon distance lod",
        |prefs| &mut prefs.lod_enabled,
    ),
    (
        icons::CUBE,
        "Smooth lighting",
        "",
        "graphics blocks",
        |prefs| &mut prefs.smooth_lighting,
    ),
    (icons::DROP, "Fog", "", "distance haze", |prefs| {
        &mut prefs.fog_enabled
    }),
    (
        icons::FIRE,
        "Particles",
        "",
        "smoke flames leaves sparks",
        |prefs| &mut prefs.particles,
    ),
    (icons::MAP_TRIFOLD, "Small map", "N", "minimap", |prefs| {
        &mut prefs.minimap
    }),
    (icons::HOUSE, "Structure markers", "", "icons", |prefs| {
        &mut prefs.markers
    }),
    (icons::GAUGE, "Frame rate", "F3", "fps speed", |prefs| {
        &mut prefs.show_fps
    }),
];

fn rank(title: &str, words: &str, wanted: &[String]) -> Option<usize> {
    let title = title.to_lowercase();
    let of_word = |(index, word): (usize, &String)| {
        let word = word.as_str();
        let mut parts = title.split_whitespace();
        if parts.clone().any(|part| part == word) {
            Some(0)
        } else if index == 0 && title.starts_with(word) {
            Some(1)
        } else if parts.any(|part| part.starts_with(word)) {
            Some(2)
        } else if title.contains(word) {
            Some(3)
        } else {
            words.contains(word).then_some(4)
        }
    };
    wanted.iter().enumerate().map(of_word).sum()
}

fn spot(typed: &str) -> Option<(Option<Dimension>, [f64; 2], Option<f64>)> {
    let text = typed.to_lowercase();
    let command = text.starts_with('/');
    let words = text.split(|c: char| c.is_whitespace() || matches!(c, ',' | ';' | '='));
    let mut numbers = Vec::new();
    let mut dimension = None;
    for word in words {
        match word.trim_start_matches("minecraft:") {
            "overworld" => dimension = Some(Dimension::Overworld),
            "the_nether" | "nether" => dimension = Some(Dimension::Nether),
            "the_end" | "end" => dimension = Some(Dimension::End),
            "" | "x" | "y" | "z" => {}
            word => match word.parse::<f64>() {
                Ok(number) if number.abs() <= EDGE => numbers.push(number),
                _ if command => {}
                _ => return None,
            },
        }
    }
    match numbers[..] {
        [x, z] => Some((dimension, [x, z], None)),
        [x, y, z] => Some((dimension, [x, z], Some(y))),
        [x, y, z, ..] if command => Some((dimension, [x, z], Some(y))),
        _ => None,
    }
}

pub(super) fn full_screen(ctx: &egui::Context) {
    let on = ctx.input(|input| input.viewport().fullscreen.unwrap_or(false));
    ctx.send_viewport_cmd(egui::ViewportCommand::Fullscreen(!on));
}

fn entry(
    icon: impl Into<Glyph<'static>>,
    title: impl Into<String>,
    side: impl Into<String>,
    words: &'static str,
    run: impl FnOnce(&mut McseedrApp, &egui::Context) + 'static,
) -> Entry {
    Entry {
        icon: icon.into(),
        title: title.into(),
        side: side.into(),
        words,
        run: Box::new(run),
    }
}

impl McseedrApp {
    pub(super) fn open_palette(&mut self) {
        self.palette = Palette {
            open: true,
            ..Palette::default()
        };
        self.shell.keys_open = false;
        self.release_mouse = true;
    }

    pub(super) fn palette_open(&self) -> bool {
        self.palette.open
    }

    fn plain_entries(&mut self) -> Vec<Entry> {
        let mut all: Vec<Entry> = COMMANDS
            .into_iter()
            .map(|(icon, title, keys, words, run)| entry(icon, title, keys, words, run))
            .collect();
        if expedition::OFFERED {
            let words = "game play walk explore landmarks glider adventure";
            all.push(entry(
                icons::COMPASS,
                "Start an expedition",
                "",
                words,
                |app, ctx| app.start_expedition(ctx),
            ));
        }
        for dimension in self.dimensions() {
            let title = match dimension {
                Dimension::Overworld => "Go to the Overworld",
                Dimension::Nether => "Go to the Nether",
                Dimension::End => "Go to the End",
            };
            let icon = dimension_icon(dimension);
            all.push(entry(icon, title, "", "dimension", move |app, ctx| {
                app.switch_dimension(dimension, ctx)
            }));
        }
        for mode in CameraMode::ALL {
            let title = format!("{} camera", mode.label());
            let words = "mode view";
            all.push(entry(
                mode_icon(mode),
                title,
                mode_key(mode),
                words,
                move |app, _| app.set_camera_mode(mode),
            ));
        }
        for (icon, name, time) in DAY_PARTS {
            all.push(entry(icon, name, "", "time day clock", move |app, _| {
                app.prefs.time_of_day = time
            }));
        }
        for (icon, title, keys, words, switch) in SWITCHES {
            let state = if *switch(&mut self.prefs) {
                "on"
            } else {
                "off"
            };
            let side = match keys {
                "" => state.to_string(),
                keys => format!("{state}  {keys}"),
            };
            all.push(entry(icon, title, side, words, move |app, _| {
                let value = switch(&mut app.prefs);
                *value = !*value;
            }));
        }
        all
    }

    fn place_entries(&self) -> Vec<Entry> {
        let mut all = Vec::new();
        for place in &self.places.list {
            let side = if place.seed.eq_ignore_ascii_case(&self.loaded_seed) {
                format!("X {:.0}  Z {:.0}", place.x, place.z)
            } else {
                place.seed.clone()
            };
            let words = "place saved";
            let target = place.clone();
            all.push(entry(
                icons::MAP_PIN,
                &place.name,
                side,
                words,
                move |app, ctx| app.open_place(&target, ctx),
            ));
        }
        for (name, version, path) in self.recent_saves() {
            let words = "minecraft world save folder recent";
            let open =
                move |app: &mut McseedrApp, ctx: &egui::Context| app.open_save(path.clone(), ctx);
            all.push(entry(icons::FOLDER_OPEN, name, version, words, open));
        }
        let saved = self.saved_seeds.entries.iter();
        let famous = famous::FAMOUS_SEEDS
            .iter()
            .map(|world| world.open_at(&world.places[0]));
        let worlds = saved
            .chain(&self.recent)
            .cloned()
            .map(|world| (icons::GLOBE_HEMISPHERE_WEST, world))
            .chain(famous.map(|world| (icons::STAR, world)));
        for (icon, world) in worlds {
            let side = describe(&world);
            let words = "world seed famous recent";
            let title = world.name.clone();
            all.push(entry(icon, title, side, words, move |app, ctx| {
                app.open_world(&world, ctx)
            }));
        }
        all
    }

    fn found_entries(&self) -> Vec<Entry> {
        let mut all = Vec::new();
        let seeded = !self.only_saved_land();
        for kind in self.kinds.iter().copied().filter(|_| seeded) {
            let picture = self.chart.pictures.get(&kind);
            let icon = picture.map_or(icons::HOUSE.into(), |picture| Glyph::Image(picture.id()));
            let words = "nearest find locate structure";
            all.push(entry(
                icon,
                kind.label(),
                "nearest structure",
                words,
                move |app, ctx| app.fly_to_structure(kind, ctx),
            ));
        }
        for tone in self.search.tones().iter().filter(|_| seeded) {
            let [r, g, b] = tone.color;
            let icon = Glyph::Swatch(egui::Color32::from_rgb(r, g, b));
            let title = pretty(&tone.name);
            let words = "nearest find locate biome";
            let tone = tone.clone();
            all.push(entry(
                icon,
                title,
                "nearest biome",
                words,
                move |app, ctx| app.fly_to_biome(tone, ctx),
            ));
        }
        for (kind, name, alive) in self.gallery.names() {
            let kind = kind.to_string();
            all.push(entry(
                icons::PAW_PRINT,
                name,
                if alive { "mob" } else { "thing" },
                "show model entity",
                move |app, _| {
                    app.shell.open(Tool::Mobs, 0);
                    app.gallery.choose(&kind);
                },
            ));
        }
        all
    }

    fn setting_entries(&self) -> Vec<Entry> {
        let mut all = Vec::new();
        for info in &TOOLS {
            let key = (info.tool as usize + 1).to_string();
            for tab in 0..info.tabs.len().max(1) {
                let title = match info.tabs.get(tab) {
                    Some(name) => format!("{}: {name}", info.label),
                    None => info.label.to_string(),
                };
                let key = if tab == 0 { key.as_str() } else { "" };
                all.push(entry(info.icon, title, key, "open panel", move |app, _| {
                    app.shell.open(info.tool, tab as u8)
                }));
            }
        }
        for quality in &QUALITIES {
            let title = format!("Graphics: {}", quality.name);
            all.push(entry(
                icons::SPARKLE,
                title,
                "",
                "quality",
                move |app, _| quality.apply(&mut app.prefs),
            ));
        }
        for theme in Theme::ALL {
            let title = format!("Colours: {}", theme.label());
            all.push(entry(
                icons::PALETTE,
                title,
                "",
                "theme",
                move |app, ctx| {
                    app.prefs.theme = theme;
                    apply_theme(ctx, theme);
                },
            ));
        }
        let snapshots = self.prefs.snapshots.iter();
        let snapshots = snapshots.filter_map(|id| find(Edition::Java, id));
        let releases = [Edition::Java, Edition::Bedrock].map(for_edition);
        let releases = releases.into_iter().flatten();
        for version in releases.chain(snapshots) {
            if version.backend == "none" {
                continue;
            }
            let title = game_name(version.edition, version.id);
            let side = if is_terrain(version) {
                "3D"
            } else {
                "map only"
            };
            let words = "minecraft version";
            all.push(entry(icons::CUBE, title, side, words, move |app, ctx| {
                app.choose_version(version.edition, version.id, ctx)
            }));
        }
        all
    }

    fn entries(&mut self, typed: &str) -> Vec<Entry> {
        if typed.is_empty() {
            return self.plain_entries();
        }
        let wanted: Vec<String> = typed
            .to_lowercase()
            .split_whitespace()
            .map(str::to_string)
            .collect();
        let mut all = self.plain_entries();
        all.extend(self.place_entries());
        all.extend(self.found_entries());
        all.extend(self.setting_entries());
        let mut ranked: Vec<(usize, Entry)> = all
            .into_iter()
            .filter_map(|entry| Some((rank(&entry.title, entry.words, &wanted)?, entry)))
            .collect();
        let starts = |title: &str| title.to_lowercase().starts_with(&wanted[0]);
        ranked.sort_by_key(|(rank, entry)| (*rank, !starts(&entry.title)));
        ranked.truncate(MOST);
        let mut found: Vec<Entry> = ranked.into_iter().map(|(_, entry)| entry).collect();
        if let Some((dimension, [x, z], y)) = spot(typed) {
            let dimension = dimension.unwrap_or(self.dimension);
            let title = match y {
                Some(y) => format!("Go to X {x:.0}  Y {y:.0}  Z {z:.0}"),
                None => format!("Go to X {x:.0}  Z {z:.0}"),
            };
            let there = entry(
                icons::NAVIGATION_ARROW,
                title,
                dimension.label(),
                "",
                move |app, ctx| app.go_to(dimension, x, y, z, ctx),
            );
            found.insert(0, there);
        }
        if Seed::parse(self.edition, typed).is_ok() && !typed.starts_with('/') {
            let seed = typed.to_string();
            let title = format!("Open the world \u{201c}{seed}\u{201d}");
            let side = game_name(self.edition, &self.version_key);
            found.push(entry(
                icons::GLOBE_HEMISPHERE_WEST,
                title,
                side,
                "",
                move |app, ctx| {
                    app.seed_text = seed;
                    app.go_home();
                    app.load(ctx, true);
                },
            ));
        }
        found
    }

    pub(super) fn show_palette(&mut self, ctx: &egui::Context) {
        if !self.palette.open {
            return;
        }
        self.learn_mobs(ctx);
        self.learn_biomes(ctx);
        let typed = self.palette.typed.trim().to_string();
        let mut found = self.entries(&typed);
        let count = found.len().max(1);
        let pressed = |key| ctx.input_mut(|input| input.consume_key(Modifiers::NONE, key));
        let step =
            usize::from(pressed(Key::ArrowDown)) + (count - 1) * usize::from(pressed(Key::ArrowUp));
        self.palette.at = (self.palette.at.min(count - 1) + step) % count;
        let at = self.palette.at;
        let mut chosen = pressed(Key::Enter).then_some(at);
        let window = ctx.content_rect();
        let id = Id::unique("palette");
        let area = Modal::default_area(id).anchor(Align2::CENTER_TOP, vec2(0.0, TOP + 20.0));
        let modal = Modal::new(id)
            .area(area)
            .backdrop_color(egui::Color32::from_black_alpha(96))
            .frame(float_frame(10))
            .show(ctx, |ui| {
                ui.set_width(WIDTH.min(window.width() - 60.0));
                let hint = "Command, place, structure, biome, mob, seed or coordinates";
                let field = text_field(ui, &mut self.palette.typed, f32::INFINITY, hint);
                field.request_focus();
                if field.changed() {
                    self.palette.at = 0;
                }
                ui.add_space(2.0);
                ui.spacing_mut().item_spacing.y = 2.0;
                let tallest = (window.height() - 300.0).clamp(150.0, 420.0);
                egui::ScrollArea::vertical()
                    .max_height(tallest)
                    .min_scrolled_height(tallest)
                    .auto_shrink([false, true])
                    .show(ui, |ui| {
                        for (index, entry) in found.iter().enumerate() {
                            let on = index == at;
                            let shown = line(ui, entry.icon, &entry.title, &entry.side, on);
                            if on && step > 0 {
                                shown.scroll_to_me(None);
                            }
                            if shown.clicked() {
                                chosen = Some(index);
                            }
                        }
                    });
                if found.is_empty() {
                    note(ui, "Nothing matches.");
                }
            });
        if modal.should_close() {
            self.palette.open = false;
        }
        if let Some(index) = chosen.filter(|index| *index < found.len()) {
            self.palette.open = false;
            (found.swap_remove(index).run)(self, ctx);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ranked(title: &str, words: &str, typed: &str) -> Option<usize> {
        let wanted: Vec<String> = typed.split_whitespace().map(str::to_string).collect();
        rank(title, words, &wanted)
    }

    #[test]
    fn close_matches_come_first() {
        assert_eq!(ranked("Village", "nearest", "village"), Some(0));
        assert_eq!(ranked("Village", "nearest", "nearest vill"), Some(6));
        assert_eq!(ranked("Villager", "", "village"), Some(1));
        assert_eq!(ranked("Zombie Villager", "", "village"), Some(2));
        assert_eq!(ranked("Night vision", "light dark", "ision"), Some(3));
        assert_eq!(ranked("Night vision", "light dark", "dark"), Some(4));
        assert_eq!(ranked("Village", "nearest", "nearest mansion"), None);
    }

    #[test]
    fn coordinates_are_read_in_every_common_form() {
        assert_eq!(spot("100 -200"), Some((None, [100.0, -200.0], None)));
        assert_eq!(
            spot("100, 64, -200"),
            Some((None, [100.0, -200.0], Some(64.0)))
        );
        assert_eq!(spot("x=1 z=2"), Some((None, [1.0, 2.0], None)));
        let copied = "/execute in minecraft:the_nether run tp @s 8.50 68.00 -5.50 90.0 12.5";
        let nether = Some(Dimension::Nether);
        assert_eq!(spot(copied), Some((nether, [8.5, -5.5], Some(68.0))));
        assert_eq!(spot("nether 10 20"), Some((nether, [10.0, 20.0], None)));
        for seed in ["dasboot", "1442317192", "my world 2", "1 2 3 4", "9e99 1"] {
            assert_eq!(spot(seed), None, "{seed}");
        }
    }
}
