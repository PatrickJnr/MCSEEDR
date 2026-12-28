use super::*;
use egui::{Align2, Area, CornerRadius, FontId, Id, Margin, Order, Rect, RichText, Sense};
use egui::{Popup, pos2, vec2};

pub(super) const MARGIN: f32 = 12.0;
pub(super) const GAP: f32 = 8.0;
const BAR: f32 = 44.0;
const RAIL: f32 = 60.0;
const PANEL: f32 = 344.0;
pub(super) const TOP: f32 = MARGIN + BAR + GAP;
const PANEL_LEFT: f32 = MARGIN + RAIL + GAP;
const CARD: f32 = 228.0;
const HINT_SECONDS: f32 = 6.0;
pub(super) const DAY_PARTS: [(&str, &str, f32); 4] = [
    (icons::SUN_HORIZON, "Sunrise", 0.0),
    (icons::SUN, "Noon", 0.25),
    (icons::SUN_HORIZON, "Sunset", 0.5),
    (icons::MOON, "Midnight", 0.75),
];
const KEYS: [(&str, &[(&str, &str)]); 3] = [
    (
        "Camera",
        &[
            ("Drag", "Turn the view"),
            ("Right-drag", "Move along the ground"),
            ("Wheel", "Zoom, or change the fly speed"),
            ("Double-click", "Go to that place"),
            ("O", "Isometric view"),
            ("F", "Fly"),
            ("G", "Walk"),
            ("Home", "Back to the start"),
        ],
    ),
    (
        "Move",
        &[
            ("W A S D", "Move"),
            ("Q E", "Turn"),
            ("Space", "Up, or jump"),
            ("C Ctrl", "Down"),
            ("Shift", "Faster"),
            ("PgUp PgDn", "Up or down 8 blocks"),
            ("Arrows", "Choose a mob"),
        ],
    ),
    (
        "Application",
        &[
            ("Ctrl+K /", "Find anything"),
            ("M", "Switch between 3D and map"),
            ("1 - 8", "Open a tool"),
            ("F2", "Take a picture"),
            ("F4 B", "Save this place"),
            ("V", "Next saved place"),
            ("N", "Show or hide the small map"),
            ("L", "Night vision"),
            ("H", "Hide the interface"),
            ("F11", "Full screen"),
            ("F3", "Show frame times"),
            ("Esc", "Close or let go"),
        ],
    ),
];

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub(super) enum Tool {
    World,
    Map,
    Search,
    Places,
    Mobs,
    Player,
    Export,
    Settings,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub(super) enum Stage {
    #[default]
    World,
    Map,
}

pub(super) struct ToolInfo {
    pub(super) tool: Tool,
    pub(super) icon: &'static str,
    pub(super) label: &'static str,
    pub(super) tabs: &'static [&'static str],
}

const fn tool(
    tool: Tool,
    icon: &'static str,
    label: &'static str,
    tabs: &'static [&'static str],
) -> ToolInfo {
    ToolInfo {
        tool,
        icon,
        label,
        tabs,
    }
}

pub(super) const TOOLS: [ToolInfo; 8] = [
    tool(
        Tool::World,
        icons::GLOBE_HEMISPHERE_WEST,
        "World",
        &["Worlds", "Version", "Minecraft saves"],
    ),
    tool(Tool::Map, icons::MAP_TRIFOLD, "Map", &[]),
    tool(
        Tool::Search,
        icons::MAGNIFYING_GLASS,
        "Search",
        &["Structures", "Biomes", "Seeds", "Compare"],
    ),
    tool(Tool::Places, icons::MAP_PIN, "Places", &["Saved", "Go to"]),
    tool(Tool::Mobs, icons::PAW_PRINT, "Mobs", &[]),
    tool(Tool::Player, icons::USER, "Player", &[]),
    tool(Tool::Export, icons::EXPORT, "Export", &["Picture", "Map"]),
    tool(
        Tool::Settings,
        icons::GEAR_SIX,
        "Settings",
        &["Graphics", "View", "Data", "Privacy", "About"],
    ),
];

enum Then {
    Nothing,
    Folder(PathBuf),
    Link(String),
}

#[derive(Default)]
pub(super) struct Trouble {
    pub(super) shown: Option<String>,
    dismissed: Vec<String>,
}

pub(super) fn key_rows(ui: &mut egui::Ui, keys: &[(&str, &str)]) {
    for (key, action) in keys {
        ui.horizontal(|ui| {
            let left = ui.cursor().left();
            key_cap(ui, key);
            ui.add_space((left + 102.0 - ui.cursor().left()).max(2.0));
            ui.label(*action);
        });
    }
}

impl Trouble {
    pub(super) fn report(&mut self, text: &str) {
        if !self.dismissed.iter().any(|old| old == text) {
            self.shown = Some(text.to_string());
        }
    }

    pub(super) fn dismiss(&mut self) {
        self.dismissed.extend(self.shown.take());
    }
}

struct Toast {
    text: String,
    born: Instant,
    error: bool,
    then: Then,
}

impl Toast {
    fn left(&self) -> f32 {
        let life = match (self.error, &self.then) {
            (false, Then::Nothing) => 4.0,
            _ => 9.0,
        };
        life - self.born.elapsed().as_secs_f32()
    }
}

#[derive(Default)]
pub(super) struct Shell {
    pub(super) tool: Option<Tool>,
    pub(super) tabs: [u8; TOOLS.len()],
    pub(super) files: usize,
    pub(super) stage: Stage,
    bare: Option<Instant>,
    pub(super) clean: bool,
    shutter: bool,
    exposed: bool,
    pub(super) keys_open: bool,
    toasts: Vec<Toast>,
    hint: Option<Instant>,
    marks: [Option<egui::TextureHandle>; MARKS.len()],
    lockup: Option<egui::TextureHandle>,
}

const LOCKUP: &[u8] = include_bytes!("../../../assets/branding/app/about-480.png");
const MARKS: [(f32, &[u8]); 5] = [
    (
        24.0,
        include_bytes!("../../../assets/branding/icon/mcseedr-icon-24.png"),
    ),
    (
        32.0,
        include_bytes!("../../../assets/branding/icon/mcseedr-icon-32.png"),
    ),
    (
        48.0,
        include_bytes!("../../../assets/branding/icon/mcseedr-icon-48.png"),
    ),
    (
        64.0,
        include_bytes!("../../../assets/branding/icon/mcseedr-icon-64.png"),
    ),
    (
        128.0,
        include_bytes!("../../../assets/branding/icon/mcseedr-icon-128.png"),
    ),
];

fn brand_picture(ctx: &egui::Context, bytes: &[u8]) -> egui::TextureHandle {
    let image = decode_picture(bytes).unwrap_or_else(egui::ColorImage::example);
    ctx.load_texture("brand", image, egui::TextureOptions::LINEAR)
}

impl Shell {
    pub(super) fn mark(&mut self, ui: &mut egui::Ui, side: f32) {
        let pixels = (side * ui.ctx().pixels_per_point()).round();
        let fitting = MARKS.iter().position(|(size, _)| *size >= pixels);
        let index = fitting.unwrap_or(MARKS.len() - 1);
        let mark = self.marks[index].get_or_insert_with(|| brand_picture(ui.ctx(), MARKS[index].1));
        ui.add(egui::Image::new((mark.id(), egui::Vec2::splat(side))));
    }

    pub(super) fn lockup(&mut self, ui: &mut egui::Ui) {
        let lockup = self
            .lockup
            .get_or_insert_with(|| brand_picture(ui.ctx(), LOCKUP));
        ui.add(egui::Image::new((lockup.id(), vec2(240.0, 73.0))).alt_text("MCSEEDR"));
    }

    pub(super) fn hint(&mut self) {
        self.hint = Some(Instant::now());
    }

    pub(super) fn open(&mut self, tool: Tool, tab: u8) {
        self.tool = Some(tool);
        self.tabs[tool as usize] = tab;
        if tool == Tool::Map {
            self.stage = Stage::Map;
        }
    }

    pub(super) fn hide(&mut self, hidden: bool) {
        self.bare = hidden.then(Instant::now);
    }

    pub(super) fn press_shutter(&mut self) {
        self.shutter = true;
    }

    pub(super) fn open_shutter(&mut self) {
        self.exposed = std::mem::take(&mut self.shutter);
    }

    pub(super) fn exposed(&self) -> bool {
        self.exposed
    }

    fn silent(&self) -> bool {
        self.clean || self.exposed
    }

    pub(super) fn hidden(&self) -> bool {
        self.silent() || self.bare.is_some()
    }

    fn toast(&mut self, text: String, error: bool, then: Then) {
        self.toasts.retain(|toast| toast.text != text);
        if self.toasts.len() > 3 {
            self.toasts.remove(0);
        }
        self.toasts.push(Toast {
            text,
            born: Instant::now(),
            error,
            then,
        });
    }

    pub(super) fn answer(&mut self, text: impl Into<String>) {
        self.toasts
            .retain(|toast| toast.error || !matches!(toast.then, Then::Nothing));
        self.say(text);
    }

    pub(super) fn say(&mut self, text: impl Into<String>) {
        self.toast(text.into(), false, Then::Nothing);
    }

    pub(super) fn warn(&mut self, text: impl Into<String>) {
        self.toast(text.into(), true, Then::Nothing);
    }

    pub(super) fn say_file(&mut self, text: impl Into<String>, path: PathBuf) {
        self.files += 1;
        self.toast(text.into(), false, Then::Folder(path));
    }

    pub(super) fn say_link(&mut self, text: impl Into<String>, link: String) {
        self.toast(text.into(), false, Then::Link(link));
    }
}

pub(super) fn clock(time_of_day: f32) -> String {
    let minutes = ((time_of_day * 24.0 + 6.0) * 60.0).round() as u32 % 1440;
    format!("{:02}:{:02}", minutes / 60, minutes % 60)
}

pub(super) fn mode_key(mode: CameraMode) -> &'static str {
    match mode {
        CameraMode::Orbit => "",
        CameraMode::Map => "O",
        CameraMode::Fly => "F",
        CameraMode::Walk => "G",
    }
}

pub(super) fn mode_icon(mode: CameraMode) -> &'static str {
    match mode {
        CameraMode::Orbit => icons::CAMERA_ROTATE,
        CameraMode::Map => icons::CUBE_FOCUS,
        CameraMode::Fly => icons::AIRPLANE_TILT,
        CameraMode::Walk => icons::PERSON_SIMPLE_WALK,
    }
}

pub(super) fn dimension_icon(dimension: Dimension) -> &'static str {
    match dimension {
        Dimension::Overworld => icons::TREE,
        Dimension::Nether => icons::FIRE,
        Dimension::End => icons::PLANET,
    }
}

pub(super) fn float(
    ctx: &egui::Context,
    name: &str,
    align: Align2,
    at: egui::Pos2,
    margin: Margin,
    contents: impl FnOnce(&mut egui::Ui),
) -> Rect {
    Area::new(Id::unique(name))
        .order(Order::Middle)
        .pivot(align)
        .fixed_pos(at)
        .show(ctx, |ui| float_frame(margin).show(ui, contents))
        .response
        .rect
}

impl McseedrApp {
    pub(super) fn copy(&mut self, ctx: &egui::Context, text: impl Into<String>) {
        let text = text.into();
        ctx.copy_text(text.clone());
        self.shell.say(format!("Copied {text}"));
    }

    pub(super) fn stage(&self) -> Stage {
        if self.has_terrain() {
            self.shell.stage
        } else {
            Stage::Map
        }
    }

    pub(super) fn dock_height(&self) -> f32 {
        if self.shell.hidden() {
            0.0
        } else {
            self.studio.dock
        }
    }

    pub(super) fn free_rect(&self, window: Rect) -> Rect {
        if self.shell.hidden() {
            return window;
        }
        let left = if self.shell.tool.is_some() {
            PANEL_LEFT + PANEL + GAP
        } else {
            PANEL_LEFT
        };
        Rect::from_min_max(pos2(left, TOP), window.max - egui::Vec2::splat(MARGIN))
    }

    fn middle(&self, window: Rect) -> f32 {
        if self.shell.tool.is_some() {
            self.free_rect(window).center().x
        } else {
            window.center().x
        }
    }

    pub(super) fn toggle_tool(&mut self, tool: Tool) {
        if self.shell.tool == Some(tool) {
            self.shell.tool = None;
        } else {
            let tab = self.shell.tabs[tool as usize];
            self.shell.open(tool, tab);
        }
    }

    pub(super) fn global_keys(&mut self, ctx: &egui::Context) {
        use egui::Key;
        if ctx.input_mut(|input| input.consume_key(egui::Modifiers::COMMAND, Key::K)) {
            self.open_palette();
        }
        if self.palette_open() {
            return;
        }
        let pressed =
            |key: Key| ctx.input(|input| input.key_pressed(key) && !input.modifiers.any());
        if pressed(Key::F1) {
            self.shell.keys_open = !self.shell.keys_open;
        }
        if pressed(Key::F2) {
            self.take_picture(ctx);
        }
        if pressed(Key::F3) {
            self.prefs.show_fps = !self.prefs.show_fps;
        }
        if pressed(Key::F4) {
            self.save_place();
        }
        if pressed(Key::F11) {
            full_screen(ctx);
        }
        if pressed(Key::Escape) {
            if self.shell.keys_open {
                self.shell.keys_open = false;
            } else if self.mouse_look {
                self.release_mouse = true;
            } else if self.shell.bare.is_some() {
                self.shell.hide(false);
            } else if !ctx.egui_wants_keyboard_input() && !Popup::is_any_open(ctx) {
                self.shell.tool = None;
            }
        }
        if ctx.egui_wants_keyboard_input() {
            return;
        }
        if self.shell.tool == Some(Tool::Mobs) {
            self.mob_keys(ctx);
        }
        if pressed(Key::Slash) {
            self.open_palette();
        }
        if pressed(Key::H) {
            self.shell.hide(self.shell.bare.is_none());
        }
        if pressed(Key::M) {
            self.flip_stage();
        }
        if pressed(Key::N) {
            self.prefs.minimap = !self.prefs.minimap;
        }
        if pressed(Key::L) {
            self.prefs.night_vision = !self.prefs.night_vision;
        }
        if pressed(Key::B) {
            self.save_place();
        }
        if pressed(Key::V) {
            self.next_place(ctx);
        }
        let digits = [
            Key::Num1,
            Key::Num2,
            Key::Num3,
            Key::Num4,
            Key::Num5,
            Key::Num6,
            Key::Num7,
            Key::Num8,
        ];
        for (key, info) in digits.into_iter().zip(&TOOLS) {
            if pressed(key) {
                self.toggle_tool(info.tool);
            }
        }
    }

    pub(super) fn flip_stage(&mut self) {
        if self.has_terrain() {
            self.set_stage(match self.shell.stage {
                Stage::World => Stage::Map,
                Stage::Map => Stage::World,
            });
        }
    }

    pub(super) fn show_shell(&mut self, ctx: &egui::Context) {
        let window = ctx.content_rect();
        self.world_bar(ctx, window);
        self.scene_bar(ctx, window);
        self.rail(ctx);
        self.panel(ctx, window);
        self.error_chip(ctx, window);
        if self.shell.tool == Some(Tool::Mobs) {
            self.mob_dock(ctx, window);
        } else {
            self.studio.dock = 0.0;
        }
        if !self.in_studio() {
            self.location_card(ctx, window);
            if self.stage() == Stage::World && self.world_active {
                self.slice_control(ctx, window);
                self.minimap(ctx, window);
            }
        }
        self.update_notice(ctx, window);
        self.keys_overlay(ctx);
    }

    pub(super) fn show_notices(&mut self, ctx: &egui::Context) {
        if self.shell.silent() {
            return;
        }
        let window = ctx.content_rect();
        if let Some(since) = self.shell.bare {
            let left = 3.0 - since.elapsed().as_secs_f32();
            if left > 0.0 {
                self.pill(ctx, window, "Press H or Esc to show the interface", left);
            }
        } else if let Some(since) = self.shell.hint
            && self.world_active
            && self.stage() == Stage::World
            && !self.in_studio()
        {
            let left = HINT_SECONDS - since.elapsed().as_secs_f32();
            if left > 0.0 {
                let text = match self.rig.mode() {
                    CameraMode::Orbit | CameraMode::Map => {
                        "Drag to turn  ·  right-drag to move  ·  wheel to zoom"
                    }
                    CameraMode::Fly => {
                        "Click to look around  ·  W A S D to fly  ·  Space up, C down  ·  Esc frees the mouse"
                    }
                    CameraMode::Walk => {
                        "Click to look around  ·  W A S D to walk  ·  Space jumps  ·  Esc frees the mouse"
                    }
                };
                self.pill(ctx, window, text, left);
            } else {
                self.shell.hint = None;
            }
        }
        self.toasts(ctx, window);
    }

    fn pill(&self, ctx: &egui::Context, window: Rect, text: &str, left: f32) {
        let layer = egui::LayerId::new(Order::Foreground, Id::unique("hint-pill"));
        let painter = ctx.layer_painter(layer).with_clip_rect(window);
        let shown = (left * 3.0).min(1.0);
        let galley = painter.layout_no_wrap(text.to_string(), FontId::proportional(12.5), c_text());
        let free = self.free_rect(window);
        let size = galley.size() + vec2(24.0, 14.0);
        if size.x > free.width() {
            return;
        }
        let lift = if free.width() < 1100.0 { 112.0 } else { 58.0 };
        let at = pos2(self.middle(window), window.bottom() - lift);
        let rect = Align2::CENTER_BOTTOM.anchor_size(at, size);
        painter.rect_filled(
            rect,
            CornerRadius::same(RADIUS),
            c_overlay().gamma_multiply(shown),
        );
        let color = c_text().gamma_multiply(shown);
        painter.galley_with_override_text_color(rect.min + vec2(12.0, 7.0), galley, color);
        ctx.request_repaint();
    }

    fn world_bar(&mut self, ctx: &egui::Context, window: Rect) {
        let width = window.width();
        let at = pos2(MARGIN, MARGIN);
        let bar = float(
            ctx,
            "world-bar",
            Align2::LEFT_TOP,
            at,
            Margin::symmetric(8, 7),
            |ui| {
                ui.spacing_mut().interact_size.y = CONTROL;
                ui.horizontal(|ui| {
                    ui.spacing_mut().interact_size.y = CONTROL_SMALL;
                    ui.spacing_mut().item_spacing.x = 6.0;
                    if width >= 1310.0 {
                        self.brand(ui);
                    }
                    let field = ((width - 760.0) * 0.22 + 104.0).clamp(104.0, 212.0);
                    let edit = text_field(ui, &mut self.seed_text, field, "Seed");
                    let entered =
                        edit.lost_focus() && ui.input(|input| input.key_pressed(egui::Key::Enter));
                    if width >= 860.0 && icon_btn(icons::DICE_FIVE, "Random seed").clicked(ui) {
                        self.random_world(ctx);
                    }
                    let fresh = self.seed_text.trim() != self.loaded_seed || !self.world_ready();
                    let load = btn("Load").enabled(!self.seed_text.trim().is_empty());
                    let load = if fresh { load.primary() } else { load };
                    if load.clicked(ui) || entered {
                        self.go_home();
                        self.load(ctx, true);
                    }
                    let game = icon_btn(icons::COMPASS, "Start an expedition: find five landmarks");
                    if expedition::OFFERED
                        && width >= 800.0
                        && game.enabled(self.world_ready()).clicked(ui)
                    {
                        self.start_expedition(ctx);
                    }
                    self.version_button(ui, ctx, width >= 900.0);
                    self.dimension_switch(ui, ctx, width >= 1150.0);
                    let saved = self.is_saved();
                    let tip = if saved {
                        "This world is saved. Click to forget it."
                    } else {
                        "Save this world"
                    };
                    if icon_btn(icons::STAR, tip).on(saved).clicked(ui) {
                        self.toggle_saved();
                    }
                    if width >= 800.0 {
                        let link = self.link_here();
                        if link_btn(&link).clicked(ui) {
                            self.copy_link(link, ctx);
                        }
                    }
                });
            },
        );
        let part = self.streaming();
        if let Some(part) = part {
            let layer = egui::LayerId::new(Order::Middle, Id::unique("world-bar"));
            let line = Rect::from_min_max(
                pos2(bar.left() + 4.0, bar.bottom() - 3.0),
                pos2(bar.right() - 4.0, bar.bottom() - 1.0),
            );
            let time = ctx.input(|input| input.time);
            paint_progress(&ctx.layer_painter(layer), time, line, part);
            ctx.request_repaint();
        }
    }

    fn brand(&mut self, ui: &mut egui::Ui) {
        self.shell.mark(ui, 24.0);
        ui.label(bold("MCSEEDR", 14.0));
        ui.add_space(4.0);
    }

    fn version_button(&mut self, ui: &mut egui::Ui, ctx: &egui::Context, long: bool) {
        let label = match (long, self.edition) {
            (true, edition) => game_name(edition, &self.version_key),
            (false, edition) => version_name(edition, &self.version_key),
        };
        let label = format!("{label}  {}", icons::CARET_DOWN);
        let button = btn(&label).tip("Game version").show(ui);
        Popup::from_toggle_button_response(&button)
            .frame(float_frame(12))
            .gap(8.0)
            .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
            .show(|ui| {
                ui.set_width(408.0);
                if self.version_chips(ui, ctx) {
                    ui.close();
                }
            });
    }

    fn dimension_switch(&mut self, ui: &mut egui::Ui, ctx: &egui::Context, long: bool) {
        let choices = self.dimensions();
        if choices.len() < 2 {
            return;
        }
        let options: Vec<(Dimension, &str, &str)> = choices
            .iter()
            .map(|dimension| {
                let label = if long {
                    dimension.label()
                } else {
                    dimension_icon(*dimension)
                };
                (*dimension, label, dimension.label())
            })
            .collect();
        let mut chosen = self.dimension;
        if segments(ui, &options, &mut chosen, None) {
            self.switch_dimension(chosen, ctx);
        }
    }

    fn scene_bar(&mut self, ctx: &egui::Context, window: Rect) {
        let width = window.width();
        let at = pos2(window.right() - MARGIN, MARGIN);
        float(
            ctx,
            "scene-bar",
            Align2::RIGHT_TOP,
            at,
            Margin::symmetric(8, 7),
            |ui| {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 6.0;
                    let subject = self.in_studio();
                    if width >= 900.0 {
                        let long = if width >= 1360.0 { "Find anything" } else { "" };
                        let find = btn(long).icon(icons::MAGNIFYING_GLASS);
                        let tip = "Commands, places, structures, biomes, mobs, seeds and coordinates (Ctrl+K)";
                        if find.tip(tip).clicked(ui) {
                            self.open_palette();
                        }
                    }
                    if self.has_terrain() && !subject {
                        let mut stage = self.shell.stage;
                        let options = [
                            (Stage::World, "3D", "Explore the world in 3D (M)"),
                            (Stage::Map, "Map", "Look at the map (M)"),
                        ];
                        if segments(ui, &options, &mut stage, None) {
                            self.set_stage(stage);
                            if stage == Stage::World && self.shell.tool == Some(Tool::Map) {
                                self.shell.tool = None;
                            }
                        }
                    }
                    if self.stage() == Stage::World && !subject {
                        self.time_button(ui, width >= 1000.0);
                        self.camera_button(ui, width >= 1000.0);
                        let sliced = self.applied_cut.is_some();
                        let tip = "Cut the world open at a height";
                        if icon_btn(icons::STACK, tip).on(sliced).clicked(ui) {
                            self.set_slice(!sliced);
                        }
                    }
                    if icon_btn(icons::CAMERA, "Take a picture (F2)").clicked(ui) {
                        self.take_picture(ctx);
                    }
                    if icon_btn(icons::KEYBOARD, "Keyboard shortcuts (F1)").clicked(ui) {
                        self.shell.keys_open = true;
                    }
                    if icon_btn(icons::EYE_SLASH, "Hide the interface (H)").clicked(ui) {
                        self.shell.hide(true);
                    }
                });
            },
        );
    }

    fn time_button(&mut self, ui: &mut egui::Ui, long: bool) {
        let time = self.prefs.time_of_day;
        let icon = match (self.prefs.weather, (time * 24.0) as u32) {
            (true, _) => icons::CLOUD_RAIN,
            (_, 0 | 11 | 12 | 23) => icons::SUN_HORIZON,
            (_, 1..=10) => icons::SUN,
            _ => icons::MOON,
        };
        let text = if long { clock(time) } else { String::new() };
        let button = btn(&text)
            .icon(icon)
            .tip("Time, weather and light")
            .show(ui);
        Popup::from_toggle_button_response(&button)
            .frame(float_frame(12))
            .gap(8.0)
            .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
            .show(|ui| {
                ui.set_width(268.0);
                self.time_menu(ui);
                light_controls(ui, &mut self.prefs);
            });
    }

    fn time_menu(&mut self, ui: &mut egui::Ui) {
        if self.dimension != Dimension::Overworld {
            let text = format!(
                "The {} has no day, night or weather.",
                self.dimension.label()
            );
            note(ui, text);
            return;
        }
        ui.horizontal(|ui| {
            ui.label(bold(clock(self.prefs.time_of_day), 16.0));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.spacing_mut().item_spacing.x = 2.0;
                for (icon, name, time) in DAY_PARTS.into_iter().rev() {
                    let on = (self.prefs.time_of_day - time).abs() < 0.01;
                    if icon_btn(icon, name).small().on(on).clicked(ui) {
                        self.prefs.time_of_day = time;
                    }
                }
            });
        });
        self.sky_strip(ui);
        ui.add_space(2.0);
        toggle(
            ui,
            &mut self.prefs.time_cycle,
            "Let time pass",
            "A full day takes 20 minutes, like in the game.",
        );
        toggle(
            ui,
            &mut self.prefs.weather,
            "Rain and snow",
            "Cold biomes get snow and deserts stay dry.",
        );
    }

    fn sky_strip(&mut self, ui: &mut egui::Ui) {
        const PARTS: u32 = 48;
        let size = vec2(ui.available_width(), 30.0);
        let (rect, response) = ui.allocate_exact_size(size, Sense::click_and_drag());
        let color = |[r, g, b]: [f32; 3]| {
            let byte = |value: f32| (value.clamp(0.0, 1.0) * 255.0) as u8;
            egui::Color32::from_rgb(byte(r), byte(g), byte(b))
        };
        let mut mesh = egui::Mesh::default();
        for part in 0..=PARTS {
            let time = part as f32 / PARTS as f32;
            let sky = self.environment.sky_state(
                Dimension::Overworld,
                "minecraft:plains",
                time.min(0.9999),
                0.0,
            );
            let x = egui::lerp(rect.x_range(), time);
            let glow = egui::Color32::from_rgb(
                (sky.sunrise_color[0] * 255.0) as u8,
                (sky.sunrise_color[1] * 255.0) as u8,
                (sky.sunrise_color[2] * 255.0) as u8,
            );
            let low = mix_color(color(sky.fog_color), glow, sky.sunrise_color[3]);
            mesh.colored_vertex(pos2(x, rect.top()), color(sky.sky_color));
            mesh.colored_vertex(pos2(x, rect.bottom()), low);
            if part > 0 {
                let last = part * 2;
                mesh.add_triangle(last - 2, last - 1, last);
                mesh.add_triangle(last - 1, last, last + 1);
            }
        }
        let painter = ui.painter();
        painter.add(mesh);
        if let Some(pointer) = response.interact_pointer_pos() {
            let part = (pointer.x - rect.left()) / rect.width();
            self.prefs.time_of_day = part.clamp(0.0, 0.9999);
        }
        let x = egui::lerp(rect.x_range(), self.prefs.time_of_day);
        let hand = Rect::from_center_size(pos2(x, rect.center().y), vec2(5.0, rect.height() + 4.0));
        painter.rect(
            hand,
            CornerRadius::same(2),
            egui::Color32::WHITE,
            egui::Stroke::new(1.0, egui::Color32::BLACK),
            egui::StrokeKind::Outside,
        );
        response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Slider, true, "Time of day"));
    }

    fn camera_button(&mut self, ui: &mut egui::Ui, long: bool) {
        let mode = self.rig.mode();
        let text = if long { mode.label() } else { "" };
        let button = btn(text).icon(mode_icon(mode)).tip("Camera").show(ui);
        Popup::from_toggle_button_response(&button)
            .frame(float_frame(12))
            .gap(8.0)
            .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
            .show(|ui| {
                ui.set_width(248.0);
                ui.spacing_mut().item_spacing.y = 2.0;
                for mode in CameraMode::ALL {
                    let on = self.rig.mode() == mode;
                    if menu_item(ui, mode_icon(mode), mode.label(), mode_key(mode), on) {
                        self.set_camera_mode(mode);
                    }
                }
                if menu_item(
                    ui,
                    icons::ARROW_CLOCKWISE,
                    "Back to the start",
                    "Home",
                    false,
                ) {
                    self.go_home();
                }
                ui.add_space(6.0);
                ui.spacing_mut().item_spacing.y = 6.0;
                slider(
                    ui,
                    "Field of view",
                    &mut self.rig.fov,
                    30.0..=100.0,
                    1.0,
                    |fov| format!("{fov:.0}°"),
                );
                if self.rig.mode().at_eye() {
                    slider(
                        ui,
                        "Fly speed",
                        &mut self.rig.speed,
                        SPEED_RANGE,
                        1.0,
                        |speed| format!("{speed:.0} blocks/s"),
                    );
                    toggle(
                        ui,
                        &mut self.rig.no_clip,
                        "Fly through blocks",
                        "Move through the ground and into caves.",
                    );
                }
            });
    }

    fn rail(&mut self, ctx: &egui::Context) {
        let at = pos2(MARGIN, TOP);
        float(ctx, "rail", Align2::LEFT_TOP, at, Margin::same(4), |ui| {
            ui.spacing_mut().item_spacing.y = 2.0;
            for info in &TOOLS {
                let on = self.shell.tool == Some(info.tool);
                let size = vec2(RAIL - 10.0, 46.0);
                let (rect, response) = ui.allocate_exact_size(size, Sense::click());
                response.widget_info(|| {
                    egui::WidgetInfo::selected(egui::Role::Button, true, on, info.label)
                });
                let hover = ui.ctx().animate_bool(response.id, response.hovered() || on);
                let fill = if on { c_accent_dim() } else { c_hover() };
                let color = if on {
                    c_accent()
                } else {
                    mix_color(c_muted(), c_text(), hover)
                };
                let painter = ui.painter();
                painter.rect_filled(
                    rect,
                    CornerRadius::same(RADIUS_SMALL),
                    fill.gamma_multiply(hover),
                );
                painter.text(
                    rect.center_top() + vec2(0.0, 17.0),
                    Align2::CENTER_CENTER,
                    info.icon,
                    FontId::proportional(21.0),
                    color,
                );
                painter.text(
                    rect.center_bottom() - vec2(0.0, 9.0),
                    Align2::CENTER_CENTER,
                    info.label,
                    FontId::proportional(10.5),
                    color,
                );
                if with_focus_ring(response, RADIUS_SMALL).clicked() {
                    self.toggle_tool(info.tool);
                }
            }
        });
    }

    fn panel(&mut self, ctx: &egui::Context, window: Rect) {
        let Some(tool) = self.shell.tool else {
            return;
        };
        let info = &TOOLS[tool as usize];
        let width = PANEL.min(window.width() - PANEL_LEFT - MARGIN) - 28.0;
        let tallest = window.height() - TOP - MARGIN;
        let at = pos2(PANEL_LEFT, TOP);
        float(
            ctx,
            info.label,
            Align2::LEFT_TOP,
            at,
            Margin::same(13),
            |ui| {
                ui.set_width(width);
                ui.set_max_height(tallest - 28.0);
                ui.horizontal(|ui| {
                    ui.label(bold(info.label, 16.0));
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if icon_btn(icons::X, "Close (Esc)").small().clicked(ui) {
                            self.shell.tool = None;
                        }
                    });
                });
                let mut tab = self.shell.tabs[tool as usize];
                if !info.tabs.is_empty() {
                    tabs(ui, info.tabs, &mut tab);
                    self.shell.tabs[tool as usize] = tab;
                    ui.add_space(2.0);
                }
                if tool == Tool::Mobs {
                    self.gallery_filter(ui);
                    ui.add_space(2.0);
                }
                let used = ui.cursor().top() - at.y;
                egui::ScrollArea::vertical()
                    .id_salt((info.label, tab))
                    .max_height(tallest - used - 14.0)
                    .auto_shrink([false, true])
                    .show(ui, |ui| match (tool, tab) {
                        (Tool::World, 0) => self.worlds_panel(ui, ctx),
                        (Tool::World, 1) => self.version_panel(ui, ctx),
                        (Tool::World, _) => self.saves_panel(ui, ctx),
                        (Tool::Map, _) => self.map_panel(ui),
                        (Tool::Search, 0) => self.structure_panel(ui, ctx),
                        (Tool::Search, 1) => self.biome_panel(ui, ctx),
                        (Tool::Search, 2) => self.seeds_panel(ui, ctx),
                        (Tool::Search, _) => self.compare_panel(ui, ctx),
                        (Tool::Places, 0) => self.places_panel(ui, ctx),
                        (Tool::Places, _) => self.goto_panel(ui, ctx),
                        (Tool::Mobs, _) => self.gallery_panel(ui),
                        (Tool::Player, _) => self.player_panel(ui, ctx),
                        (Tool::Export, 0) => self.picture_panel(ui, ctx),
                        (Tool::Export, _) => self.map_export_panel(ui, ctx),
                        (Tool::Settings, 0) => self.graphics_panel(ui),
                        (Tool::Settings, 1) => self.view_panel(ui, ctx),
                        (Tool::Settings, 2) => self.data_panel(ui, ctx),
                        (Tool::Settings, 3) => self.privacy_panel(ui, ctx),
                        (Tool::Settings, _) => self.about_panel(ui, ctx),
                    });
            },
        );
    }

    fn error_chip(&mut self, ctx: &egui::Context, window: Rect) {
        let Some(error) = self.trouble.shown.clone().filter(|_| self.world_ready()) else {
            return;
        };
        let free = self.free_rect(window);
        let at = pos2(free.center().x, TOP);
        let width = (free.width() - 80.0).clamp(160.0, 520.0);
        float(
            ctx,
            "error-chip",
            Align2::CENTER_TOP,
            at,
            Margin::symmetric(12, 8),
            |ui| {
                ui.horizontal(|ui| {
                    ui.label(RichText::new(icons::WARNING).size(17.0).color(c_error()));
                    ui.scope(|ui| {
                        ui.set_max_width(width);
                        ui.add(egui::Label::new(RichText::new(error).color(c_text())).wrap());
                    });
                    if icon_btn(icons::X, "Dismiss").small().clicked(ui) {
                        self.trouble.dismiss();
                    }
                });
            },
        );
    }

    fn location_card(&mut self, ctx: &egui::Context, window: Rect) {
        let Some(here) = self.here() else {
            return;
        };
        if self.shell.tool.is_some() && window.width() < 960.0 {
            return;
        }
        let target = if self.shell.tool.is_some() {
            PANEL_LEFT + PANEL + GAP
        } else {
            MARGIN
        };
        let left = ctx.animate_value_with_time(Id::unique("card-left"), target, 0.12);
        let at = pos2(left, window.bottom() - MARGIN);
        let stats = self.prefs.show_fps.then(|| self.frame_text());
        float(
            ctx,
            "location",
            Align2::LEFT_BOTTOM,
            at,
            Margin::symmetric(12, 9),
            |ui| {
                ui.set_width(CARD);
                ui.spacing_mut().item_spacing.y = 3.0;
                ui.add(egui::Label::new(bold(&here.title, 14.0)).truncate());
                let [x, z] = [here.x, here.z];
                let (shown, copied) = match here.y {
                    Some(y) => (format!("X {x}  Y {y}  Z {z}"), format!("{x} {y} {z}")),
                    None => (format!("X {x}  Z {z}"), format!("{x} {z}")),
                };
                let line = RichText::new(shown)
                    .monospace()
                    .size(12.5)
                    .color(c_accent());
                let line = ui.add(egui::Label::new(line).sense(Sense::click()));
                if line.on_hover_text("Copy these coordinates").clicked() {
                    self.copy(ctx, copied);
                }
                let detail = if here.detail.is_empty() {
                    " "
                } else {
                    &here.detail
                };
                let detail = RichText::new(detail).size(11.5).color(c_muted());
                ui.add(egui::Label::new(detail).truncate());
                if let Some(stats) = stats {
                    let stats = RichText::new(stats).monospace().size(10.5).color(c_muted());
                    ui.add(egui::Label::new(stats).truncate());
                }
            },
        );
    }

    fn frame_text(&self) -> String {
        let gpu = self.gpu_stats.read();
        let millis: f32 = gpu.passes.iter().map(|(_, millis)| millis).sum();
        format!(
            "{:.0} FPS  GPU {millis:.1} ms  {:.1}M tris",
            self.fps,
            gpu.triangles as f64 / 1.0e6
        )
    }

    fn slice_control(&mut self, ctx: &egui::Context, window: Rect) {
        if self.applied_cut.is_none() {
            return;
        }
        let range = match self.dimension {
            Dimension::Overworld => -64..=320,
            Dimension::Nether => 0..=128,
            Dimension::End => 0..=256,
        };
        let at = pos2(window.right() - MARGIN, TOP);
        let tall = (window.height() - TOP - 330.0).clamp(120.0, 320.0);
        float(ctx, "slice", Align2::RIGHT_TOP, at, Margin::same(8), |ui| {
            ui.set_width(44.0);
            ui.vertical_centered(|ui| {
                ui.label(RichText::new("Cut at").size(10.5).color(c_muted()));
                let before = self.y_slider;
                let typed = ui.add(egui::DragValue::new(&mut self.y_slider).range(range.clone()));
                rail_style(ui);
                ui.spacing_mut().slider_width = tall;
                let slide = egui::Slider::new(&mut self.y_slider, range)
                    .vertical()
                    .show_value(false)
                    .trailing_fill(true);
                let slide = ui
                    .add(slide)
                    .on_hover_text("Everything above this height is hidden.");
                let held = typed.dragged() || slide.is_pointer_button_down_on();
                if slide.drag_stopped() || typed.drag_stopped() || before != self.y_slider && !held
                {
                    self.set_slice(true);
                }
                if icon_btn(icons::X, "Show everything again")
                    .small()
                    .clicked(ui)
                {
                    self.set_slice(false);
                }
            });
        });
    }

    fn keys_overlay(&mut self, ctx: &egui::Context) {
        if !self.shell.keys_open {
            return;
        }
        let wide = ctx.content_rect().width() > 900.0;
        let modal = egui::Modal::new(Id::unique("keys"))
            .backdrop_color(egui::Color32::from_black_alpha(140))
            .frame(float_frame(20))
            .show(ctx, |ui| {
                ui.label(bold("Keyboard and mouse", 17.0));
                ui.add_space(6.0);
                let columns = |ui: &mut egui::Ui| {
                    for (title, keys) in KEYS {
                        ui.vertical(|ui| {
                            ui.set_width(268.0);
                            section(ui, title);
                            key_rows(ui, keys);
                        });
                    }
                };
                if wide {
                    ui.horizontal_top(columns);
                } else {
                    let tall = ui.ctx().content_rect().height() - 140.0;
                    egui::ScrollArea::vertical()
                        .max_height(tall)
                        .show(ui, columns);
                }
            });
        if modal.should_close() {
            self.shell.keys_open = false;
        }
    }

    fn toasts(&mut self, ctx: &egui::Context, window: Rect) {
        self.shell.toasts.retain(|toast| toast.left() > 0.0);
        if self.shell.toasts.is_empty() {
            return;
        }
        let mut close = None;
        Area::new(Id::unique("toasts"))
            .order(Order::Foreground)
            .pivot(Align2::CENTER_BOTTOM)
            .fixed_pos(pos2(
                self.middle(window),
                window.bottom() - MARGIN - self.dock_height(),
            ))
            .show(ctx, |ui| {
                ui.vertical_centered(|ui| {
                    ui.spacing_mut().item_spacing.y = 6.0;
                    for (index, toast) in self.shell.toasts.iter().enumerate() {
                        ui.set_opacity((toast.left() * 4.0).min(1.0));
                        float_frame(Margin::symmetric(12, 7)).show(ui, |ui| {
                            ui.horizontal(|ui| {
                                let (icon, color) = if toast.error {
                                    (icons::WARNING, c_error())
                                } else {
                                    (icons::CHECK, c_accent())
                                };
                                ui.label(RichText::new(icon).size(16.0).color(color));
                                let text = egui::Label::new(toast.text.as_str());
                                let most = (window.width() - 260.0).min(560.0);
                                let wide = ui.painter().layout_no_wrap(
                                    toast.text.clone(),
                                    FontId::proportional(13.0),
                                    c_text(),
                                );
                                let said = if wide.size().x > most {
                                    let wrapped = ui.scope(|ui| {
                                        ui.set_max_width(most);
                                        ui.add(text.wrap())
                                    });
                                    wrapped.inner
                                } else {
                                    ui.add(text.extend())
                                };
                                ctx.accesskit_node_builder(said.id, |node| {
                                    node.set_live(egui::accesskit::Live::Polite);
                                });
                                match &toast.then {
                                    Then::Nothing => {}
                                    Then::Folder(path) => {
                                        if btn("Show in folder").small().clicked(ui) {
                                            open_folder(path);
                                            close = Some(index);
                                        }
                                    }
                                    Then::Link(link) => {
                                        if btn("What is new").small().clicked(ui) {
                                            ui.ctx().open_url(egui::OpenUrl::new_tab(link));
                                            close = Some(index);
                                        }
                                    }
                                }
                                if icon_btn(icons::X, "Dismiss").small().clicked(ui) {
                                    close = Some(index);
                                }
                            });
                        });
                    }
                });
            });
        if let Some(index) = close {
            self.shell.toasts.remove(index);
        }
        let next = self.shell.toasts.iter().map(Toast::left);
        let next = next.fold(f32::INFINITY, f32::min) - 0.3;
        if next.is_finite() {
            ctx.request_repaint_after(Duration::from_secs_f32(next.max(0.0)));
        }
    }
}

pub(super) fn random_seed() -> i64 {
    use std::hash::{BuildHasher, Hasher};
    let hasher = std::collections::hash_map::RandomState::new().build_hasher();
    hasher.finish() as i64
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tools_are_listed_in_the_order_of_their_names() {
        for (index, info) in TOOLS.iter().enumerate() {
            assert_eq!(info.tool as usize, index);
        }
    }

    #[test]
    fn the_clock_starts_at_six_in_the_morning() {
        assert_eq!(clock(0.0), "06:00");
        assert_eq!(clock(0.25), "12:00");
        assert_eq!(clock(0.75), "00:00");
        assert_eq!(clock(0.9999), "06:00");
    }

    #[test]
    fn random_seeds_differ() {
        assert_ne!(random_seed(), random_seed());
    }
}
