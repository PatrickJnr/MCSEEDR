use super::*;
use crate::map::{Atlas, BiomeTone, MapStatus, MapStyle, MapView, Paint};
use crate::saves::spot_icon;
use egui::{Align2, Area, Color32, CornerRadius, FontId, Id, Margin, Order, Painter, Pos2, Rect};
use egui::{RichText, Sense, Stroke, Vec2, pos2, vec2};

const CLOSEST: f64 = 0.25;
const FARTHEST_OUT: f64 = 256.0;
const SITE_SCALE: f64 = 8.0;
const NEAR_SITES: f64 = 640.0;
const GRAB: f32 = 13.0;
const PAN_SPEED: f64 = 900.0;
const NO_MAP: &str = "This Overworld has no map here, only the places in its save";

#[derive(Clone, Copy, PartialEq)]
pub(super) enum Look {
    Kind(StructureKind),
    Biome(Color32),
    Place,
    Point,
    Spot(SpotKind),
}

#[derive(Clone)]
pub(super) struct Mark {
    pub(super) look: Look,
    pub(super) name: String,
    pub(super) x: f64,
    pub(super) y: Option<f64>,
    pub(super) z: f64,
    pub(super) found: bool,
    pub(super) guess: bool,
}

impl Mark {
    fn label(&self) -> String {
        match self.guess {
            true => format!("{}  ·  candidate", self.name),
            false => self.name.clone(),
        }
    }
}

pub(super) struct Here {
    pub(super) title: String,
    pub(super) x: i64,
    pub(super) y: Option<i64>,
    pub(super) z: i64,
    pub(super) detail: String,
}

pub(super) struct Chart {
    pub(super) atlas: Atlas,
    pub(super) view: MapView,
    pub(super) goal: MapView,
    hold: Option<([f64; 2], Pos2)>,
    pub(super) status: MapStatus,
    only: Option<String>,
    pub(super) pictures: HashMap<StructureKind, egui::TextureHandle>,
    menu: Option<Mark>,
    under: Option<[f64; 2]>,
    seen: Option<(Rect, MapView)>,
    legend: Vec<(BiomeTone, f32)>,
    legend_at: Option<Instant>,
    small_scale: f64,
}

pub(super) const PICTURES: [(StructureKind, &[&str]); 28] = {
    use StructureKind as Kind;
    [
        (
            Kind::Village,
            &["map/decorations/plains_village", "item/bell", "items/bell"],
        ),
        (Kind::Stronghold, &["item/ender_eye", "items/ender_eye"]),
        (
            Kind::DesertPyramid,
            &[
                "map/decorations/desert_pyramid",
                "block/chiseled_sandstone",
                "blocks/sandstone_carved",
            ],
        ),
        (
            Kind::JungleTemple,
            &[
                "map/decorations/jungle_temple",
                "block/mossy_cobblestone",
                "blocks/cobblestone_mossy",
            ],
        ),
        (
            Kind::SwampHut,
            &[
                "map/decorations/swamp_hut",
                "item/cauldron",
                "items/cauldron",
            ],
        ),
        (Kind::Igloo, &["item/snowball", "items/snowball"]),
        (
            Kind::OceanRuin,
            &["map/decorations/warm_ocean_ruins", "item/nautilus_shell"],
        ),
        (Kind::Shipwreck, &["item/oak_boat", "items/oak_boat"]),
        (
            Kind::Monument,
            &[
                "map/decorations/ocean_monument",
                "item/prismarine_shard",
                "items/prismarine_shard",
            ],
        ),
        (
            Kind::Mansion,
            &[
                "map/decorations/woodland_mansion",
                "item/totem_of_undying",
                "items/totem",
            ],
        ),
        (Kind::Outpost, &["item/crossbow_standby", "item/crossbow"]),
        (
            Kind::RuinedPortal,
            &["block/nether_portal", "blocks/portal"],
        ),
        (
            Kind::RuinedPortalNether,
            &["block/nether_portal", "blocks/portal"],
        ),
        (
            Kind::AncientCity,
            &["map/decorations/ancient_city", "item/echo_shard"],
        ),
        (
            Kind::BuriedTreasure,
            &["map/decorations/red_x", "item/heart_of_the_sea"],
        ),
        (
            Kind::Mineshaft,
            &[
                "map/decorations/mineshaft",
                "item/minecart",
                "items/minecart_normal",
            ],
        ),
        (
            Kind::DesertWell,
            &["item/brush", "block/sandstone_top", "blocks/sandstone_top"],
        ),
        (Kind::Geode, &["item/amethyst_shard"]),
        (Kind::Fortress, &["item/blaze_rod", "items/blaze_rod"]),
        (Kind::Bastion, &["item/gold_ingot", "items/gold_ingot"]),
        (Kind::EndCity, &["item/elytra", "items/elytra"]),
        (Kind::EndGateway, &["item/ender_pearl", "items/ender_pearl"]),
        (
            Kind::EndIsland,
            &["item/chorus_fruit", "items/chorus_fruit"],
        ),
        (Kind::TrailRuins, &["item/brush"]),
        (
            Kind::TrialChambers,
            &["map/decorations/trial_chambers", "item/trial_key"],
        ),
        (
            Kind::AbandonedCamp,
            &["map/decorations/abandoned_camp", "item/campfire"],
        ),
        (
            Kind::WorldSpawn,
            &["item/compass_00", "item/compass", "items/compass"],
        ),
        (Kind::Dungeon, &["block/spawner", "blocks/mob_spawner"]),
    ]
};

pub(super) fn structure_pictures(jar: &Path) -> Vec<(StructureKind, egui::ColorImage)> {
    let wanted: Vec<&[&str]> = PICTURES.iter().map(|(_, paths)| *paths).collect();
    let found = mcseedr_java::jar_pictures(jar, &wanted);
    let named = PICTURES.iter().zip(found);
    named
        .filter_map(|((kind, _), picture)| {
            let picture = picture?;
            let size = [picture.width, picture.height];
            let image = egui::ColorImage::from_rgba_unmultiplied(size, &picture.rgba);
            Some((*kind, image))
        })
        .collect()
}

fn glyph(kind: StructureKind) -> &'static str {
    match kind.default_dimension() {
        _ if kind.is_world_spawn() => icons::COMPASS,
        Dimension::Overworld => icons::HOUSE,
        Dimension::Nether => icons::FIRE,
        Dimension::End => icons::SPARKLE,
    }
}

fn whole() -> Rect {
    Rect::from_min_max(Pos2::ZERO, pos2(1.0, 1.0))
}

impl Chart {
    pub(super) fn new(threads: usize, wake: impl Fn() + Clone + Send + 'static) -> Self {
        let view = MapView {
            center: [0.0, 0.0],
            scale: 4.0,
        };
        Self {
            atlas: Atlas::new(threads, wake),
            view,
            goal: view,
            hold: None,
            status: MapStatus::default(),
            only: None,
            pictures: HashMap::new(),
            menu: None,
            under: None,
            seen: None,
            legend: Vec::new(),
            legend_at: None,
            small_scale: 3.0,
        }
    }

    pub(super) fn set_pictures(
        &mut self,
        pictures: Vec<(StructureKind, egui::ColorImage)>,
        ctx: &egui::Context,
    ) {
        for (kind, image) in pictures {
            let texture = ctx.load_texture(kind.id(), image, egui::TextureOptions::NEAREST);
            self.pictures.insert(kind, texture);
        }
    }

    pub(super) fn center_on(&mut self, at: [f64; 2]) {
        self.goal.center = at;
        self.hold = None;
        self.menu = None;
    }

    pub(super) fn look_at(&mut self, center: [f64; 2], scale: f64) {
        self.goal = MapView { center, scale };
        self.view = self.goal;
        self.hold = None;
    }

    pub(super) fn ready(&self) -> bool {
        self.status.wanted > 0 && self.status.ready == self.status.wanted && self.atlas.idle()
    }

    fn zoom(&mut self, scroll: f64, rect: Rect, at: Pos2) {
        let scale = self.goal.scale * (-scroll * 0.0045).exp();
        self.goal.scale = scale.clamp(CLOSEST, FARTHEST_OUT);
        self.hold = Some((self.view.to_world(rect, at), at));
    }

    fn ease(&mut self, rect: Rect, dt: f64) -> bool {
        let part = 1.0 - (-dt * 15.0).exp();
        let ratio = self.goal.scale / self.view.scale;
        let scale = if (ratio - 1.0).abs() < 0.002 {
            self.goal.scale
        } else {
            self.view.scale * ratio.powf(part)
        };
        self.view.scale = scale;
        if let Some((world, at)) = self.hold {
            let off = at - rect.center();
            self.view.center = [
                world[0] - f64::from(off.x) * scale,
                world[1] - f64::from(off.y) * scale,
            ];
            self.goal.center = self.view.center;
            if scale == self.goal.scale {
                self.hold = None;
            }
            return true;
        }
        let away = [0, 1].map(|axis| self.goal.center[axis] - self.view.center[axis]);
        let pixels = away[0].hypot(away[1]) / scale;
        if !(0.05..4000.0).contains(&pixels) {
            self.view.center = self.goal.center;
            return scale != self.goal.scale;
        }
        for (center, away) in self.view.center.iter_mut().zip(away) {
            *center += away * part;
        }
        true
    }

    fn legend(&mut self) -> Vec<(BiomeTone, f32)> {
        let old = self
            .legend_at
            .is_none_or(|at| at.elapsed().as_secs_f32() > 0.25);
        if old && let Some((rect, view)) = self.seen {
            self.legend = self.atlas.legend(rect, view);
            self.legend_at = Some(Instant::now());
        }
        self.legend.clone()
    }

    pub(super) fn draw_mark(&self, painter: &Painter, mark: &Mark, at: Pos2, size: f32) {
        let back = Rect::from_center_size(at, Vec2::splat(size + 6.0));
        let radius = CornerRadius::same(RADIUS_SMALL);
        painter.rect_filled(back, radius, c_overlay_soft());
        if mark.found {
            let ring = Stroke::new(1.5, c_accent());
            painter.rect_stroke(back, radius, ring, egui::StrokeKind::Outside);
        }
        if mark.guess {
            let edge = back.expand(1.0);
            let mut path = vec![edge.left_top(), edge.right_top()];
            path.extend([edge.right_bottom(), edge.left_bottom(), edge.left_top()]);
            let stroke = Stroke::new(1.0, Color32::from_white_alpha(190));
            painter.extend(egui::Shape::dashed_line(&path, stroke, 3.0, 2.5));
        }
        let sign = |icon: &str, color: Color32| {
            let font = FontId::proportional(size);
            painter.text(at, Align2::CENTER_CENTER, icon, font, color);
        };
        match mark.look {
            Look::Kind(kind) => match self.pictures.get(&kind) {
                Some(picture) => {
                    let spot = Rect::from_center_size(at, Vec2::splat(size));
                    painter.image(picture.id(), spot, whole(), Color32::WHITE);
                }
                None => sign(glyph(kind), c_text()),
            },
            Look::Biome(color) => {
                let spot = Rect::from_center_size(at, Vec2::splat(size - 3.0));
                painter.rect_filled(spot, radius, color);
            }
            Look::Place => sign(icons::MAP_PIN, c_accent()),
            Look::Point => sign(icons::CROSSHAIR, c_accent()),
            Look::Spot(kind) => sign(spot_icon(kind), c_text()),
        }
    }
}

fn draw_label(painter: &Painter, at: Pos2, text: &str) {
    draw_pill(
        painter,
        at + vec2(0.0, -16.0),
        Align2::CENTER_BOTTOM,
        text,
        c_text(),
    );
}

pub(super) fn thin(marks: Vec<Mark>, flat: bool, apart: impl Fn(&Mark) -> f64) -> Vec<Mark> {
    let mut taken = HashSet::new();
    let mut kept: Vec<Mark> = marks
        .into_iter()
        .rev()
        .filter(|mark| {
            let level = apart(mark).max(1.0).log2().ceil();
            let cell = |at: f64| (at / level.exp2()).floor() as i64;
            let place = [mark.x, mark.y.filter(|_| !flat).unwrap_or(0.0), mark.z].map(cell);
            !matches!(mark.look, Look::Spot(_)) || taken.insert((level as i64, place))
        })
        .collect();
    kept.reverse();
    kept
}

fn draw_camera(painter: &Painter, at: Pos2, ahead: [f64; 3]) {
    let flat = vec2(ahead[0] as f32, ahead[2] as f32);
    let dir = if flat.length() < 0.01 {
        vec2(0.0, -1.0)
    } else {
        flat.normalized()
    };
    let side = dir.rot90();
    let far = at + dir * 40.0;
    let cone = vec![at, far + side * 22.0, far - side * 22.0];
    let glow = Color32::WHITE.gamma_multiply(0.22);
    painter.add(egui::Shape::convex_polygon(cone, glow, Stroke::NONE));
    let back = at - dir * 6.0;
    let arrow = vec![
        at + dir * 9.0,
        back + side * 6.5,
        at - dir * 2.5,
        back - side * 6.5,
    ];
    painter.add(egui::Shape::Path(egui::epaint::PathShape {
        points: arrow.clone(),
        closed: true,
        fill: Color32::TRANSPARENT,
        stroke: egui::epaint::PathStroke::new(3.0, Color32::from_black_alpha(190)),
    }));
    let half = |other: Pos2| vec![arrow[0], other, arrow[2]];
    for wing in [arrow[1], arrow[3]] {
        painter.add(egui::Shape::convex_polygon(
            half(wing),
            Color32::WHITE,
            Stroke::NONE,
        ));
    }
}

fn draw_grid(painter: &Painter, rect: Rect, view: MapView, taken: &[Rect]) {
    let mut step = 16.0;
    while step / view.scale < 80.0 {
        step *= 4.0;
    }
    let [low, high] = [rect.min, rect.max].map(|corner| view.to_world(rect, corner));
    let lines = |axis: usize| {
        let first = (low[axis] / step).ceil() as i64;
        let last = (high[axis] / step).floor() as i64;
        (first..=last).map(move |index| index as f64 * step)
    };
    let stroke = |at: f64| {
        let alpha = if at == 0.0 { 90 } else { 30 };
        Stroke::new(1.0, Color32::from_white_alpha(alpha))
    };
    let label = |at: Pos2, align: Align2, value: f64| {
        let font = FontId::monospace(10.0);
        let shade = Color32::from_black_alpha(200);
        let text = format!("{value}");
        let size = vec2(6.0 * text.len() as f32, 12.0);
        let place = align.anchor_size(at, size);
        if taken.iter().any(|other| other.intersects(place)) {
            return;
        }
        painter.text(at + vec2(1.0, 1.0), align, &text, font.clone(), shade);
        painter.text(at, align, &text, font, Color32::from_white_alpha(200));
    };
    for x in lines(0) {
        let at = view.to_screen(rect, x, 0.0).x.round() + 0.5;
        painter.vline(at, rect.y_range(), stroke(x));
        if at < rect.right() - 170.0 {
            label(pos2(at + 4.0, rect.bottom() - 4.0), Align2::LEFT_BOTTOM, x);
        }
    }
    for z in lines(1) {
        let at = view.to_screen(rect, 0.0, z).y.round() + 0.5;
        painter.hline(rect.x_range(), at, stroke(z));
        if (rect.top() + 84.0..rect.bottom() - 60.0).contains(&at) {
            label(pos2(rect.right() - 6.0, at - 2.0), Align2::RIGHT_BOTTOM, z);
        }
    }
}

fn draw_scale(painter: &Painter, rect: Rect, view: MapView) {
    let most = view.scale * 130.0;
    let unit = 10f64.powf(most.log10().floor());
    let blocks = [5.0, 2.0, 1.0]
        .into_iter()
        .map(|part| part * unit)
        .find(|blocks| *blocks <= most)
        .unwrap_or(unit);
    let width = (blocks / view.scale) as f32;
    let right = pos2(rect.right() - 18.0, rect.bottom() - 20.0);
    let left = right - vec2(width, 0.0);
    for (color, thick) in [(Color32::from_black_alpha(170), 4.0), (Color32::WHITE, 1.5)] {
        let stroke = Stroke::new(thick, color);
        painter.line_segment([left, right], stroke);
        for end in [left, right] {
            painter.line_segment([end - vec2(0.0, 4.0), end + vec2(0.0, 4.0)], stroke);
        }
    }
    let text = if blocks < 1.0 {
        format!("{blocks} block")
    } else {
        format!("{blocks:.0} blocks")
    };
    let at = left.lerp(right, 0.5) - vec2(0.0, 8.0);
    draw_pill(painter, at, Align2::CENTER_BOTTOM, &text, c_text());
}

impl McseedrApp {
    pub(super) fn set_stage(&mut self, stage: Stage) {
        if self.shell.stage != stage && stage == Stage::Map {
            let [x, _, z] = self.rig.goal().at;
            self.chart.center_on([x, z]);
        }
        self.shell.stage = stage;
    }

    fn map_paint(&self) -> Paint {
        Paint {
            style: self.prefs.map_style,
            slime: self.prefs.map_slime,
            contours: self.prefs.map_contours,
            only: self.chart.only.clone(),
        }
    }

    pub(super) fn own_places(&self) -> impl Iterator<Item = &Pin> {
        self.places.list.iter().filter(|place| {
            place.dimension == self.dimension && place.seed.eq_ignore_ascii_case(&self.loaded_seed)
        })
    }

    pub(super) fn marks(&self, sites: Vec<&map::Site>) -> Vec<Mark> {
        let guess = !self.has_terrain();
        let shown = |kind: StructureKind| !self.prefs.map_hidden.contains(&kind);
        let sites = sites
            .into_iter()
            .filter(|site| shown(site.kind))
            .map(|site| Mark {
                look: Look::Kind(site.kind),
                name: site.kind.label().to_string(),
                x: site.x as f64 + 0.5,
                y: site.y.map(|y| y as f64),
                z: site.z as f64 + 0.5,
                found: false,
                guess,
            });
        let places = self.own_places().map(|place| Mark {
            look: Look::Place,
            name: place.name.clone(),
            x: place.x,
            y: Some(place.y),
            z: place.z,
            found: false,
            guess: false,
        });
        let mut marks: Vec<Mark> = Vec::new();
        if self.prefs.map_places {
            marks.extend(self.saves.marks(self.dimension));
        }
        if !self.only_saved_land() {
            marks.extend(sites);
        }
        marks.extend(self.search.marks(self.dimension));
        if self.prefs.map_places {
            marks.extend(places);
        }
        marks
    }

    fn move_map(&mut self, ui: &egui::Ui, rect: Rect, response: &egui::Response) {
        let (dt, scroll, pinch) = ui.input(|input| {
            (
                f64::from(input.stable_dt.min(0.1)),
                f64::from(input.smooth_scroll_delta.y),
                input.zoom_delta(),
            )
        });
        let chart = &mut self.chart;
        if response.dragged() {
            let pull = response.drag_delta();
            chart.hold = None;
            chart.view.center[0] -= f64::from(pull.x) * chart.view.scale;
            chart.view.center[1] -= f64::from(pull.y) * chart.view.scale;
            chart.goal.center = chart.view.center;
        }
        if let Some(pointer) = response.hover_pos() {
            if pinch != 1.0 {
                chart.zoom(f64::from(pinch.ln()) / 0.0045, rect, pointer);
            } else if scroll != 0.0 {
                chart.zoom(scroll, rect, pointer);
            }
        }
        if !ui.ctx().egui_wants_keyboard_input() {
            let keys = Keys::read(ui.ctx());
            if keys.ahead != 0.0 || keys.right != 0.0 {
                let speed = if keys.fast { 3.0 } else { 1.0 };
                let reach = PAN_SPEED * speed * dt * chart.view.scale;
                chart.hold = None;
                chart.goal.center[0] += keys.right * reach;
                chart.goal.center[1] -= keys.ahead * reach;
            }
            let zoom = ui.input(|input| {
                f64::from(input.key_down(egui::Key::PageUp) as u8)
                    - f64::from(input.key_down(egui::Key::PageDown) as u8)
            });
            if zoom != 0.0 {
                chart.zoom(zoom * 700.0 * dt, rect, rect.center());
            }
            if ui.input(|input| input.key_pressed(egui::Key::Home)) {
                chart.center_on([0.0, 0.0]);
            }
        }
        if chart.ease(rect, dt) {
            ui.ctx().request_repaint();
        }
    }

    pub(super) fn map_stage(&mut self, ui: &mut egui::Ui, rect: Rect, response: &egui::Response) {
        self.move_map(ui, rect, response);
        let painter = ui.painter_at(rect);
        painter.rect_filled(rect, CornerRadius::ZERO, c_placeholder());
        let view = self.chart.view;
        let paint = self.map_paint();
        let near = view.scale <= SITE_SCALE;
        let sites = self.prefs.map_sites && near;
        self.chart.status = self.chart.atlas.draw(&painter, rect, view, &paint, sites);
        self.chart.seen = Some((rect, view));
        let sites = if sites {
            self.chart.atlas.sites(rect, view)
        } else {
            Vec::new()
        };
        let marks: Vec<(Mark, Pos2)> = thin(self.marks(sites), true, |_| view.scale * 18.0)
            .into_iter()
            .map(|mark| {
                let at = view.to_screen(rect, mark.x, mark.z);
                (mark, at)
            })
            .filter(|(_, at)| rect.expand(16.0).contains(*at))
            .collect();
        let pointer = response.hover_pos();
        let hovered = pointer.and_then(|pointer| {
            marks
                .iter()
                .rev()
                .find(|(_, at)| (*at - pointer).abs().max_elem() < GRAB)
        });
        let size = if marks.len() > 160 { 12.0 } else { 16.0 };
        if self.prefs.map_grid {
            let mut taken: Vec<Rect> = marks
                .iter()
                .map(|(_, at)| Rect::from_center_size(*at, Vec2::splat(size + 6.0)))
                .collect();
            if !self.shell.hidden() {
                let panel = pos2(self.free_rect(rect).left(), rect.bottom());
                taken.push(Rect::from_two_pos(rect.left_top(), panel));
                taken.extend(
                    ui.ctx()
                        .memory(|memory| memory.area_rect(Id::unique("location"))),
                );
            }
            draw_grid(&painter, rect, view, &taken);
        }
        for (mark, at) in &marks {
            self.chart.draw_mark(&painter, mark, *at, size);
        }
        if self.only_saved_land() && !self.shell.hidden() {
            let at = pos2(rect.center().x, rect.top() + 96.0);
            draw_pill(&painter, at, Align2::CENTER_TOP, NO_MAP, c_text());
        }
        if self.world_active {
            let pose = self.rig.now();
            let at = view.to_screen(rect, pose.at[0], pose.at[2]);
            draw_camera(&painter, at, pose.ahead());
        }
        if let Some((mark, at)) = hovered {
            self.chart.draw_mark(&painter, mark, *at, 21.0);
            draw_label(&painter, *at, &mark.label());
        }
        let corner = pos2(rect.right() - 18.0, rect.bottom() - 56.0);
        let told = !self.shell.hidden() || self.shell.exposed();
        if told && marks.iter().any(|(mark, _)| mark.guess) {
            let text = "Dashed icons are candidates, not confirmed";
            draw_pill(&painter, corner, Align2::RIGHT_BOTTOM, text, c_text());
        }
        if !self.shell.hidden() {
            draw_scale(&painter, rect, view);
            if self.prefs.map_sites && !near {
                let text = "Zoom in to see structures";
                draw_pill(&painter, corner, Align2::RIGHT_BOTTOM, text, c_muted());
            }
        }
        self.chart.under = pointer.map(|pointer| view.to_world(rect, pointer));
        if response.double_clicked() && self.has_terrain() {
            let [x, z] = view.to_world(rect, pointer.unwrap_or(rect.center()));
            self.chart.menu = None;
            self.set_stage(Stage::World);
            self.go_to(self.dimension, x, None, z, ui.ctx());
        } else if response.clicked() {
            self.chart.menu = hovered.map(|(mark, _)| mark.clone());
        } else if response.secondary_clicked()
            && let Some(pointer) = pointer
        {
            let [x, z] = view.to_world(rect, pointer).map(f64::floor);
            self.chart.menu = Some(hovered.map_or_else(
                || Mark {
                    look: Look::Point,
                    name: "This spot".to_string(),
                    x,
                    y: None,
                    z,
                    found: false,
                    guess: false,
                },
                |(mark, _)| mark.clone(),
            ));
        }
        self.map_menu(ui.ctx(), rect);
        if let Some(error) = &self.chart.atlas.error {
            self.trouble.report(error);
        }
    }

    fn map_menu(&mut self, ctx: &egui::Context, rect: Rect) {
        let Some(mark) = self.chart.menu.clone() else {
            return;
        };
        let at = self.chart.view.to_screen(rect, mark.x, mark.z);
        if !rect.contains(at) {
            self.chart.menu = None;
            return;
        }
        if mark.look == Look::Point {
            let painter = ctx
                .layer_painter(egui::LayerId::background())
                .with_clip_rect(rect);
            self.chart.draw_mark(&painter, &mark, at, 16.0);
        }
        let mut done = false;
        Area::new(Id::unique("map-menu"))
            .order(Order::Middle)
            .pivot(Align2::CENTER_TOP)
            .fixed_pos(at + vec2(0.0, 18.0))
            .constrain_to(rect.shrink(8.0))
            .show(ctx, |ui| {
                float_frame(10).show(ui, |ui| {
                    ui.set_width(206.0);
                    ui.spacing_mut().item_spacing.y = 2.0;
                    done = self.mark_menu(ui, &mark, ctx);
                })
            });
        if done {
            self.chart.menu = None;
        }
    }

    fn mark_menu(&mut self, ui: &mut egui::Ui, mark: &Mark, ctx: &egui::Context) -> bool {
        let [x, z] = [mark.x, mark.z].map(|value| value.floor() as i64);
        let y = mark.y.map(|y| y.floor() as i64);
        let place = match y {
            Some(y) => format!("{x} {y} {z}"),
            None => format!("{x} {z}"),
        };
        ui.add(egui::Label::new(bold(&mark.name, 13.5)).truncate());
        ui.label(
            RichText::new(&place)
                .monospace()
                .size(12.0)
                .color(c_accent()),
        );
        if mark.guess {
            note(ui, CANDIDATE);
        }
        ui.add_space(4.0);
        let mut done = false;
        if self.has_terrain() && menu_item(ui, icons::CUBE, "Go there in 3D", "", false) {
            self.set_stage(Stage::World);
            self.visit(mark, self.dimension, ctx);
            done = true;
        }
        if menu_item(ui, icons::COPY, "Copy the coordinates", "", false) {
            self.copy(ctx, place);
            done = true;
        }
        if mark.look != Look::Place && menu_item(ui, icons::MAP_PIN, "Save as a place", "", false) {
            self.save_mark(mark, self.dimension);
            done = true;
        }
        if menu_item(ui, icons::MAGNIFYING_GLASS, "Search around here", "", false) {
            self.search.around = Some([mark.x, mark.z]);
            self.shell.open(Tool::Search, 0);
            done = true;
        }
        done
    }

    pub(super) fn minimap(&mut self, ctx: &egui::Context, window: Rect) {
        let [x, _, z] = self.rig.now().at;
        let view = MapView {
            center: [x, z],
            scale: self.chart.small_scale,
        };
        if !self.prefs.minimap {
            let reach = Vec2::splat((NEAR_SITES / view.scale) as f32 * 2.0);
            let rect = Rect::from_center_size(Pos2::ZERO, reach);
            if self.prefs.markers {
                self.chart.atlas.scout(rect, view);
            } else {
                self.chart.atlas.rest();
            }
            return;
        }
        let side = if window.width() < 900.0 { 140.0 } else { 196.0 };
        Area::new(Id::unique("minimap"))
            .order(Order::Middle)
            .pivot(Align2::RIGHT_BOTTOM)
            .fixed_pos(window.max - Vec2::splat(MARGIN))
            .show(ctx, |ui| {
                float_frame(Margin::same(3)).show(ui, |ui| self.draw_minimap(ui, view, side))
            });
    }

    fn draw_minimap(&mut self, ui: &mut egui::Ui, view: MapView, side: f32) {
        let (rect, response) = ui.allocate_exact_size(Vec2::splat(side), Sense::click());
        let painter = ui.painter_at(rect);
        painter.rect_filled(rect, CornerRadius::ZERO, c_placeholder());
        let paint = Paint {
            contours: false,
            ..self.map_paint()
        };
        let sites = self.prefs.map_sites && view.scale <= SITE_SCALE;
        self.chart.status = self.chart.atlas.draw(&painter, rect, view, &paint, sites);
        self.chart.seen = Some((rect, view));
        let found = if sites {
            self.chart.atlas.sites(rect, view)
        } else {
            Vec::new()
        };
        let mut label = None;
        for mark in thin(self.marks(found), true, |_| view.scale * 14.0) {
            let at = view.to_screen(rect, mark.x, mark.z);
            if rect.contains(at) {
                self.chart.draw_mark(&painter, &mark, at, 11.0);
                let near = response.hover_pos();
                if near.is_some_and(|pointer| (at - pointer).abs().max_elem() < 9.0) {
                    label = Some((at, mark.name));
                }
            }
        }
        draw_camera(&painter, rect.center(), self.rig.now().ahead());
        if let Some((at, name)) = label {
            let at = pos2(
                at.x.clamp(rect.left() + 50.0, rect.right() - 50.0),
                at.y + 34.0,
            );
            draw_label(&painter, at, &name);
        }
        let scroll = ui.input(|input| f64::from(input.smooth_scroll_delta.y));
        if response.hovered() && scroll != 0.0 {
            let scale = self.chart.small_scale * (-scroll * 0.0045).exp();
            self.chart.small_scale = scale.clamp(CLOSEST, 64.0);
        }
        let corner = Rect::from_min_size(rect.right_top() + vec2(-26.0, 2.0), Vec2::splat(24.0));
        let expand = ui.scope_builder(egui::UiBuilder::new().max_rect(corner), |ui| {
            ui.painter()
                .rect_filled(corner, CornerRadius::same(RADIUS_SMALL), c_overlay_soft());
            icon_btn(icons::ARROWS_OUT, "Open the map (M)")
                .small()
                .clicked(ui)
        });
        if expand.inner {
            self.set_stage(Stage::Map);
        } else if response.clicked()
            && let Some(pointer) = response.interact_pointer_pos()
        {
            let [x, z] = view.to_world(rect, pointer);
            self.go_to(self.dimension, x, None, z, ui.ctx());
        }
    }

    pub(super) fn here(&self) -> Option<Here> {
        if self.stage() == Stage::Map {
            self.chart.atlas.source()?;
            let at = self.chart.under.unwrap_or(self.chart.view.center);
            let [x, z] = at.map(|value| value.floor() as i64);
            let sample = self.chart.atlas.sample(self.chart.view, at);
            let [cx, cz] = [x, z].map(|value| value.div_euclid(16));
            let slime = self.chart.atlas.slime(cx as i32, cz as i32);
            let slime = if slime { "  ·  slime chunk" } else { "" };
            return Some(Here {
                title: sample
                    .map_or_else(|| "Drawing the map".to_string(), |(name, _)| pretty(name)),
                x,
                y: sample.and_then(|(_, height)| height).map(i64::from),
                z,
                detail: format!("Chunk {cx}, {cz}{slime}"),
            });
        }
        if !self.world_active {
            return None;
        }
        let focus = self.rig.now().at.map(|value| value.floor() as i32);
        let biome = |name: &str| pretty(strip_ns(name));
        let mut here = Here {
            title: self
                .streamer
                .biome_at(focus[0], focus[1], focus[2])
                .map_or_else(
                    || self.dimension.label().to_string(),
                    |found| biome(&found.name),
                ),
            x: i64::from(focus[0]),
            y: Some(i64::from(focus[1])),
            z: i64::from(focus[2]),
            detail: format!(
                "{}  ·  {}",
                clock(self.prefs.time_of_day),
                self.rig.mode().label()
            ),
        };
        if let Some(hit) = &self.hover {
            (here.x, here.y, here.z) = (hit.x, Some(hit.y), hit.z);
            if hit.block.is_empty() {
                here.title = "Far away".to_string();
                here.detail = "Double-click to go there".to_string();
            } else {
                here.title = biome(&hit.biome);
                here.detail = biome(&hit.block);
            }
        }
        Some(here)
    }

    pub(super) fn near_sites(&self) -> Vec<&map::Site> {
        let [x, _, z] = self.rig.now().at;
        let view = MapView {
            center: [x, z],
            scale: 1.0,
        };
        let rect = Rect::from_center_size(Pos2::ZERO, Vec2::splat(NEAR_SITES as f32 * 2.0));
        let mut sites = self.chart.atlas.sites(rect, view);
        sites.retain(|site| (site.x as f64 - x).hypot(site.z as f64 - z) < NEAR_SITES);
        sites
    }

    pub(super) fn structure_toggles(&mut self, ui: &mut egui::Ui) {
        let kinds: Vec<StructureKind> = self
            .kinds
            .iter()
            .copied()
            .filter(|kind| kind.default_dimension() == self.dimension)
            .collect();
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = vec2(4.0, 4.0);
            for kind in &kinds {
                let shown = !self.prefs.map_hidden.contains(kind);
                let (rect, response) = ui.allocate_exact_size(Vec2::splat(32.0), Sense::click());
                response.widget_info(|| {
                    egui::WidgetInfo::selected(egui::Role::CheckBox, true, shown, kind.label())
                });
                let fill = match (shown, response.hovered()) {
                    (_, true) => c_hover(),
                    (true, _) => c_accent_dim(),
                    _ => c_card(),
                };
                let painter = ui.painter();
                painter.rect_filled(rect, CornerRadius::same(RADIUS_SMALL), fill);
                let tint = if shown {
                    Color32::WHITE
                } else {
                    Color32::from_gray(90).gamma_multiply(0.7)
                };
                match self.chart.pictures.get(kind) {
                    Some(picture) => {
                        let spot = Rect::from_center_size(rect.center(), Vec2::splat(20.0));
                        painter.image(picture.id(), spot, whole(), tint);
                    }
                    None => {
                        let font = FontId::proportional(20.0);
                        painter.text(
                            rect.center(),
                            Align2::CENTER_CENTER,
                            glyph(*kind),
                            font,
                            tint,
                        );
                    }
                }
                let response = with_focus_ring(response, RADIUS_SMALL);
                if response.on_hover_text(kind.label()).clicked() {
                    if shown {
                        self.prefs.map_hidden.push(*kind);
                    } else {
                        self.prefs.map_hidden.retain(|hidden| hidden != kind);
                    }
                }
            }
        });
        if kinds.is_empty() {
            let text = if self.kinds_job.busy() {
                "Reading the list from the game files"
            } else {
                "This version has no structure positions."
            };
            note(ui, text);
            return;
        }
        if !self.has_terrain() {
            note(ui, CANDIDATE_NOTE);
        }
        ui.horizontal(|ui| {
            if btn("Show all").small().clicked(ui) {
                self.prefs.map_hidden.retain(|kind| !kinds.contains(kind));
            }
            if btn("Hide all").small().clicked(ui) {
                self.prefs.map_hidden.extend(&kinds);
                self.prefs.map_hidden.sort_by_key(|kind| kind.id());
                self.prefs.map_hidden.dedup();
            }
        });
    }

    pub(super) fn map_panel(&mut self, ui: &mut egui::Ui) {
        let width = Some(ui.available_width());
        let styles = [
            (
                MapStyle::Terrain,
                "Terrain",
                "Real block colours, like a map item",
            ),
            (MapStyle::Biomes, "Biomes", "One colour for each biome"),
        ];
        segments(ui, &styles, &mut self.prefs.map_style, width);
        ui.add_space(4.0);
        ui.spacing_mut().item_spacing.y = 3.0;
        toggle(
            ui,
            &mut self.prefs.map_sites,
            "Structures",
            "Villages, temples, cities and more",
        );
        if self.prefs.map_sites {
            ui.spacing_mut().item_spacing.y = 7.0;
            self.structure_toggles(ui);
            ui.spacing_mut().item_spacing.y = 3.0;
        }
        toggle(ui, &mut self.prefs.map_places, "Saved places", "");
        toggle(ui, &mut self.prefs.map_grid, "Grid with coordinates", "");
        if self.dimension != Dimension::Nether {
            let tip = "A line for every 8 blocks of height";
            toggle(ui, &mut self.prefs.map_contours, "Height lines", tip);
        }
        let source = self.chart.atlas.source();
        let always = source.is_some_and(|source| source.only_slime());
        if self.dimension == Dimension::Overworld && !always {
            let tip = "Chunks where slimes appear underground. Zoom in to see them.";
            toggle(ui, &mut self.prefs.map_slime, "Slime chunks", tip);
        }
        ui.spacing_mut().item_spacing.y = 2.0;
        section(ui, "Biomes in view");
        let legend = self.chart.legend();
        for (tone, share) in &legend {
            let on = self.chart.only.as_ref() == Some(&tone.name);
            if self.legend_row(ui, tone, *share, on) {
                self.chart.only = (!on).then(|| tone.name.clone());
            }
        }
        if let Some(only) = &self.chart.only
            && !legend.iter().any(|(tone, _)| tone.name == *only)
        {
            ui.add_space(4.0);
            let text = format!("Only {} is coloured", pretty(only));
            if btn(&text).icon(icons::X).small().clicked(ui) {
                self.chart.only = None;
            }
        }
    }

    fn legend_row(&self, ui: &mut egui::Ui, tone: &BiomeTone, share: f32, on: bool) -> bool {
        let size = vec2(ui.available_width(), 24.0);
        let (rect, response) = ui.allocate_exact_size(size, Sense::click());
        let name = pretty(&tone.name);
        response.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, on, &name));
        let painter = ui.painter();
        if on || response.hovered() {
            let fill = if on { c_accent_dim() } else { c_hover() };
            painter.rect_filled(rect, CornerRadius::same(RADIUS_SMALL), fill);
        }
        let [r, g, b] = tone.color;
        let swatch =
            Rect::from_center_size(rect.left_center() + vec2(14.0, 0.0), Vec2::splat(14.0));
        painter.rect_filled(
            swatch,
            CornerRadius::same(RADIUS_SMALL),
            Color32::from_rgb(r, g, b),
        );
        let text = elided(
            ui,
            &name,
            FontId::proportional(13.0),
            c_text(),
            rect.width() - 90.0,
        );
        let at = pos2(rect.left() + 30.0, rect.center().y - text.size().y * 0.5);
        painter.galley(at, text, c_text());
        let part = if share < 0.01 {
            "< 1%".to_string()
        } else {
            format!("{:.0}%", share * 100.0)
        };
        let at = rect.right_center() - vec2(8.0, 0.0);
        let font = FontId::monospace(11.5);
        painter.text(at, Align2::RIGHT_CENTER, part, font, c_muted());
        with_focus_ring(response, RADIUS_SMALL)
            .on_hover_text("Colour only this biome")
            .clicked()
    }
}
