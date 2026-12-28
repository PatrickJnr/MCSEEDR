use super::*;
use egui::{Align2, CornerRadius, FontId, Rect, Sense, Stroke, vec2};

const CREDITS: [(&str, &str, &str, &str); 4] = [
    (
        icons::GAME_CONTROLLER,
        "Game files",
        "Belong to Mojang",
        "Textures, models and sounds belong to Mojang and are not part of MCSEEDR. They are read from the official jars or your own Minecraft folder and stay on this computer.",
    ),
    (
        icons::MOUNTAINS,
        "World generation",
        "chunker-worldgen and Cubiomes",
        "chunker-worldgen builds the real terrain. Cubiomes draws the biome maps and searches for seeds.",
    ),
    (
        icons::PACKAGE,
        "Libraries",
        "Rust, egui, wgpu and more",
        "Rust, egui and eframe, wgpu, serde, ureq, zip, png, rayon, lz4_flex, rustc-hash, rfd, rodio, Velopack and the DirectX shader compiler. The file THIRD_PARTY_NOTICES.md in the program folder has the full list with the licences.",
    ),
    (
        icons::TEXT_AA,
        "Icons and fonts",
        "Phosphor, Ubuntu Light and more",
        "Phosphor Icons, Ubuntu Light, Hack, Noto Emoji and emoji-icon-font.",
    ),
];

const FORGET: &str = "statistics";

pub(super) struct Quality {
    pub(super) name: &'static str,
    tip: &'static str,
    view_distance: i32,
    lod_range: i32,
    shadows: bool,
    occlusion: bool,
    shafts: bool,
    bloom: bool,
    reflections: bool,
    water: &'static str,
}

pub(super) const QUALITIES: [Quality; 4] = [
    Quality {
        name: "Low",
        tip: "For laptops and older graphics cards",
        view_distance: 6,
        lod_range: 4096,
        shadows: false,
        occlusion: false,
        shafts: false,
        bloom: false,
        reflections: false,
        water: "low",
    },
    Quality {
        name: "Medium",
        tip: "Shadows and soft corners",
        view_distance: 8,
        lod_range: 8192,
        shadows: true,
        occlusion: true,
        shafts: false,
        bloom: true,
        reflections: false,
        water: "medium",
    },
    Quality {
        name: "High",
        tip: "Every effect, water adapts to this computer",
        view_distance: 12,
        lod_range: 16_384,
        shadows: true,
        occlusion: true,
        shafts: true,
        bloom: true,
        reflections: true,
        water: "auto",
    },
    Quality {
        name: "Ultra",
        tip: "Farthest view and the best water",
        view_distance: 18,
        lod_range: 32_768,
        shadows: true,
        occlusion: true,
        shafts: true,
        bloom: true,
        reflections: true,
        water: "cinematic",
    },
];

#[derive(Default)]
pub(super) struct DataPage {
    jars: Job<JarDownloadProgress, JarDownloadSummary>,
    summary: String,
    report: Option<Vec<cache_data::CacheEntry>>,
    asked: Option<&'static str>,
}

impl Quality {
    pub(super) fn apply(&self, prefs: &mut UiSettings) {
        prefs.view_distance = self.view_distance;
        prefs.lod_enabled = true;
        prefs.lod_range = self.lod_range;
        prefs.visual_effects = true;
        prefs.shadows = self.shadows;
        prefs.ambient_occlusion = self.occlusion;
        prefs.light_shafts = self.shafts;
        prefs.visual_effects_bloom = self.bloom;
        prefs.reflections = self.reflections;
        prefs.water_preset = self.water.to_string();
    }

    fn matches(&self, prefs: &UiSettings) -> bool {
        let mut wanted = prefs.clone();
        self.apply(&mut wanted);
        wanted == *prefs
    }
}

pub(super) fn size_text(bytes: u64) -> String {
    let megabytes = bytes as f64 / 1_048_576.0;
    if megabytes >= 1000.0 {
        format!("{:.1} GB", megabytes / 1024.0)
    } else if megabytes >= 1.0 {
        format!("{megabytes:.0} MB")
    } else {
        format!("{} KB", bytes.div_ceil(1024))
    }
}

fn contents_text(size: cache_data::CacheSize) -> String {
    match size.files {
        0 => "Empty".to_string(),
        1 => format!("{}  ·  1 file", size_text(size.bytes)),
        files => format!("{}  ·  {files} files", size_text(size.bytes)),
    }
}

fn theme_card(ui: &mut egui::Ui, theme: Theme, on: bool, width: f32) -> egui::Response {
    let colors = palette(theme);
    let (rect, response) = ui.allocate_exact_size(vec2(width, 56.0), Sense::click());
    response.widget_info(|| {
        egui::WidgetInfo::selected(egui::Role::RadioButton, true, on, theme.label())
    });
    let stroke = match (on, response.hovered()) {
        (true, _) => Stroke::new(2.0, colors.accent),
        (_, true) => Stroke::new(1.0, colors.border_soft),
        _ => Stroke::new(1.0, colors.border),
    };
    let painter = ui.painter();
    let radius = CornerRadius::same(RADIUS);
    painter.rect(rect, radius, colors.card, stroke, egui::StrokeKind::Inside);
    for (index, color) in colors.swatches.iter().enumerate() {
        let at = rect.left_bottom() + vec2(12.0 + index as f32 * 16.0, -20.0);
        let spot = Rect::from_min_size(at, vec2(13.0, 10.0));
        painter.rect_filled(spot, CornerRadius::same(2), *color);
    }
    painter.text(
        rect.left_top() + vec2(12.0, 10.0),
        Align2::LEFT_TOP,
        theme.label(),
        FontId::proportional(13.0),
        colors.text,
    );
    with_focus_ring(response, RADIUS).on_hover_text(theme.description())
}

fn facts(ui: &mut egui::Ui, facts: &[&str]) {
    for fact in facts {
        ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = 8.0;
            passage(ui, "•");
            passage(ui, *fact);
        });
    }
}

fn link(ui: &mut egui::Ui, icon: &str, title: &str, detail: &str, address: String) {
    if row(ui, icon, title, detail).clicked() {
        ui.ctx().open_url(egui::OpenUrl::new_tab(address));
    }
}

pub(super) fn feel_controls(ui: &mut egui::Ui, prefs: &mut UiSettings) {
    let percent = |part: f64| format!("{:.0}%", part * 100.0);
    toggle(
        ui,
        &mut prefs.sound,
        "Sound",
        "Steps, wind, water, rain and animals while you walk or fly",
    );
    let volume = &mut prefs.sound_volume;
    slider(ui, "Volume", volume, 0.0..=1.0, 0.01, percent);
    if expedition::OFFERED {
        let volume = &mut prefs.music_volume;
        slider(ui, "Expedition music", volume, 0.0..=1.0, 0.01, percent);
    }
    slider(
        ui,
        "Mouse speed",
        &mut prefs.mouse_speed,
        0.2..=3.0,
        0.05,
        percent,
    );
    toggle(
        ui,
        &mut prefs.mouse_flip,
        "Invert up and down",
        "Pushing the mouse forward looks down when you walk or fly",
    );
    toggle(
        ui,
        &mut prefs.bobbing,
        "View bobbing",
        "Moves the view with steps, landings and turns in the air",
    );
}

pub(super) fn light_controls(ui: &mut egui::Ui, prefs: &mut UiSettings) {
    toggle(
        ui,
        &mut prefs.night_vision,
        "Night vision",
        "See in caves and in the dark (L)",
    );
    slider(
        ui,
        "Brightness",
        &mut prefs.brightness,
        0.0..=1.0,
        0.01,
        |part| match (part * 100.0).round() as i32 {
            0 => "Moody".to_string(),
            100 => "Bright".to_string(),
            part => format!("{part}%"),
        },
    );
}

impl McseedrApp {
    pub(super) fn graphics_panel(&mut self, ui: &mut egui::Ui) {
        let width = ui.available_width();
        let prefs = &mut self.prefs;
        let mut level = QUALITIES
            .iter()
            .position(|quality| quality.matches(prefs))
            .unwrap_or(QUALITIES.len());
        let options: Vec<(usize, &str, &str)> = QUALITIES
            .iter()
            .enumerate()
            .map(|(index, quality)| (index, quality.name, quality.tip))
            .collect();
        if segments(ui, &options, &mut level, Some(width)) {
            QUALITIES[level].apply(prefs);
        }
        section(ui, "Distance");
        let range = 2..=VIEW_DISTANCE_MAX;
        slider(
            ui,
            "Full detail",
            &mut prefs.view_distance,
            range,
            1.0,
            |chunks| format!("{chunks:.0} chunks"),
        );
        toggle(
            ui,
            &mut prefs.lod_enabled,
            "Far terrain",
            "Shows the real landscape of this seed up to the horizon. In the Nether it ends after 768 blocks, where the haze hides it.",
        );
        if prefs.lod_enabled {
            let range = stream::LOD_RANGE_MIN..=LOD_RANGE_MAX;
            slider(
                ui,
                "Horizon",
                &mut prefs.lod_range,
                range,
                256.0,
                |blocks| format!("{:.1} km", blocks / 1000.0),
            );
        }
        section(ui, "Light");
        ui.spacing_mut().item_spacing.y = 3.0;
        toggle(
            ui,
            &mut prefs.visual_effects,
            "Shader effects",
            "Turn this off for the plain look of the game.",
        );
        ui.add_enabled_ui(prefs.visual_effects, |ui| {
            let effects = [
                (
                    &mut prefs.shadows,
                    "Shadows",
                    "Soft shadows from the sun and the moon",
                ),
                (
                    &mut prefs.ambient_occlusion,
                    "Dark corners",
                    "Shade in corners and under trees",
                ),
                (
                    &mut prefs.light_shafts,
                    "Light shafts",
                    "Sunlight streaks through leaves",
                ),
                (
                    &mut prefs.visual_effects_bloom,
                    "Glow",
                    "Lava, lamps and the sun glow",
                ),
                (
                    &mut prefs.reflections,
                    "Reflections",
                    "Water mirrors the sky and the shore",
                ),
            ];
            for (value, label, tip) in effects {
                toggle(ui, value, label, tip);
            }
        });
        light_controls(ui, prefs);
        toggle(
            ui,
            &mut prefs.smooth_lighting,
            "Smooth lighting",
            "Blends light between blocks, like the setting in the game.",
        );
        toggle(
            ui,
            &mut prefs.fog_enabled,
            "Fog",
            "Fades the distance into the sky.",
        );
        section(ui, "Movement");
        toggle(
            ui,
            &mut prefs.animations,
            "Moving plants and water",
            "Leaves sway, water ripples and mobs move a little.",
        );
        toggle(
            ui,
            &mut prefs.particles,
            "Particles",
            "Flames, smoke, portals, falling leaves, drips, bubbles and spores up to 32 blocks away, as in the game.",
        );
        toggle(
            ui,
            &mut prefs.chunk_animation,
            "Chunks rise into place",
            "New terrain slides in instead of popping up.",
        );
        ui.spacing_mut().item_spacing.y = 7.0;
        section(ui, "Water");
        let preset = prefs.water_preset.clone();
        let shown = match WaterQuality::from_label(&preset) {
            Some(quality) => quality.display_label().to_string(),
            None if preset == "auto" => format!("Automatic ({})", prefs.water_resolved),
            None => "Own settings".to_string(),
        };
        let mut chosen: Option<Option<WaterQuality>> = None;
        let size = egui::vec2(width, CONTROL);
        select(ui, "water-quality", &shown, size, |ui| {
            if ui.selectable_label(preset == "auto", "Automatic").clicked() {
                chosen = Some(None);
            }
            for quality in WaterQuality::ALL {
                let on = preset == quality.label();
                if ui.selectable_label(on, quality.display_label()).clicked() {
                    chosen = Some(Some(quality));
                }
            }
        });
        match chosen {
            Some(Some(quality)) => {
                let params = quality.params();
                prefs.water_preset = quality.label().to_string();
                prefs.water_resolved = quality.label().to_string();
                prefs.water_reflections = params.reflections;
                prefs.water_wave_intensity = params.wave_intensity;
                prefs.water_surface_detail = params.surface_detail;
                prefs.water_foam = params.foam;
            }
            Some(None) => {
                prefs.water_preset = "auto".to_string();
                prefs.water_resolved = WaterQuality::Cinematic.label().to_string();
                self.water_auto_samples.clear();
            }
            None => {}
        }
        let mut own = false;
        for (value, most, label) in [
            (&mut prefs.water_reflections, 1.0, "Mirror"),
            (&mut prefs.water_wave_intensity, 1.5, "Waves"),
            (&mut prefs.water_surface_detail, 1.5, "Ripples"),
            (&mut prefs.water_foam, 1.5, "Foam"),
        ] {
            let slide = slider(ui, label, value, 0.0..=most, 0.05, |part| {
                format!("{:.0}%", part * 100.0)
            });
            own |= slide.changed();
        }
        if own {
            prefs.water_preset = "custom".to_string();
        }
    }

    pub(super) fn view_panel(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        section(ui, "Colours");
        let width = (ui.available_width() - 8.0) * 0.5;
        for pair in Theme::ALL.chunks(2) {
            ui.horizontal(|ui| {
                for theme in pair {
                    if theme_card(ui, *theme, self.prefs.theme == *theme, width).clicked() {
                        self.prefs.theme = *theme;
                        apply_theme(ctx, *theme);
                    }
                }
            });
        }
        section(ui, "On screen");
        ui.spacing_mut().item_spacing.y = 3.0;
        let prefs = &mut self.prefs;
        let choices = [
            (
                &mut prefs.minimap,
                "Small map",
                "The map in the bottom right corner (N)",
            ),
            (
                &mut prefs.markers,
                "Structure markers",
                "Icons for structures near the camera",
            ),
            (
                &mut prefs.map_places,
                "Saved places",
                "Icons for your saved places",
            ),
            (
                &mut prefs.show_player_marker,
                "Centre marker",
                "Shows what the camera turns around",
            ),
            (
                &mut prefs.show_fps,
                "Frame rate",
                "Speed and triangles in the location card (F3)",
            ),
        ];
        for (value, label, tip) in choices {
            toggle(ui, value, label, tip);
        }
        section(ui, "Sound and controls");
        feel_controls(ui, prefs);
        section(ui, "Application");
        toggle(
            ui,
            &mut prefs.continuous,
            "Draw all the time",
            "Keeps water and leaves moving. Turn this off to save power.",
        );
        #[cfg(windows)]
        self.link_setting(ui);
    }

    pub(super) fn poll_data(&mut self, ctx: &egui::Context) {
        let Some(result) = self.data.jars.poll() else {
            return;
        };
        self.data.report = None;
        match result {
            Ok(done) => {
                self.data.summary = format!(
                    "{} files downloaded, {} were already here, {} are not published by Mojang",
                    done.downloaded,
                    done.existing,
                    done.skipped.len()
                );
                for (version, error) in &done.failed {
                    self.data.summary.push_str(&format!("\n{version}: {error}"));
                }
                self.kinds_for = "";
                if !self.world_ready() {
                    self.load(ctx, false);
                }
            }
            Err(error) => self.shell.warn(error),
        }
    }

    pub(super) fn data_panel(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        section(ui, "Game files");
        note(
            ui,
            "Get the official jars for every version at once, so that all of them open without a connection. This takes several gigabytes.",
        );
        let width = ui.available_width();
        let busy = self.data.jars.busy();
        let text = if busy {
            "Downloading"
        } else {
            "Download all versions"
        };
        let get = btn(text).icon(icons::DOWNLOAD_SIMPLE).width(width);
        if get.enabled(!busy).clicked(ui) {
            self.data.summary.clear();
            self.data.jars.run(ctx, |report| {
                download_all_java_jars(None, report).map_err(|err| format!("{err:#}"))
            });
        }
        if let Some(progress) = &self.data.jars.progress {
            progress_bar(
                ui,
                Some(progress.done as f32 / progress.total.max(1) as f32),
                6.0,
            );
            note(ui, &progress.message);
        }
        if !self.data.summary.is_empty() {
            note(ui, &self.data.summary);
        }
        let report = self
            .data
            .report
            .get_or_insert_with(|| cache_data::report(&default_cache_dir()));
        section(ui, "Stored on this computer");
        let mut clear = None;
        ui.spacing_mut().item_spacing.y = 4.0;
        for entry in report.iter() {
            let asked = self.data.asked == Some(entry.id);
            let detail = contents_text(entry.size);
            let line = Row {
                icon: icons::DATABASE.into(),
                title: entry.label,
                detail: if asked {
                    "Really delete this?"
                } else {
                    &detail
                },
                on: false,
            };
            let (response, _) = line.show(ui, |ui| {
                if !entry.clearable || entry.size.files == 0 {
                    return;
                }
                if !asked {
                    if icon_btn(icons::TRASH, "Delete").small().clicked(ui) {
                        self.data.asked = Some(entry.id);
                    }
                    return;
                }
                if icon_btn(icons::X, "Keep").small().clicked(ui) {
                    self.data.asked = None;
                }
                if btn("Delete").small().danger().clicked(ui) {
                    clear = Some(entry.id);
                }
            });
            let response =
                response.on_hover_text(format!("{}\n{}", entry.note, entry.path.display()));
            if response.clicked() {
                open_folder(&entry.path);
            }
        }
        if let Some(id) = clear {
            self.data.asked = None;
            self.data.report = None;
            match cache_data::clear(id, None) {
                Ok(size) => self.shell.say(format!("{} freed", size_text(size.bytes))),
                Err(error) => self.shell.warn(error),
            }
        }
        if btn("Measure again").small().clicked(ui) {
            self.data.report = None;
        }
    }

    pub(super) fn privacy_panel(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        section(ui, "Usage statistics");
        let busy = self.forgetting();
        ui.add_enabled_ui(!busy, |ui| {
            toggle(
                ui,
                &mut self.prefs.telemetry,
                "Send usage statistics",
                "Shows the maker of MCSEEDR what is used and what needs care.",
            );
        });
        if !self.prefs.telemetry {
            self.prefs.telemetry_seeds = false;
        }
        ui.add_enabled_ui(self.prefs.telemetry && !busy, |ui| {
            toggle(
                ui,
                &mut self.prefs.telemetry_seeds,
                "Also send the numbers of the seeds I open",
                "Shows which worlds people look at most.",
            );
        });
        note(
            ui,
            format!("Both are off until you switch them on. {}", YOUNG),
        );
        ui.spacing_mut().item_spacing.y = 4.0;
        fold(
            ui,
            icons::PAPER_PLANE_TILT,
            "What is sent",
            "And what never is",
            !self.prefs.telemetry,
            |ui| {
                facts(ui, &SENT);
                ui.add(egui::Label::new(bold(NEVER_SENT, 12.5)).wrap());
            },
        );
        fold(
            ui,
            icons::HARD_DRIVES,
            "What the server keeps",
            "Single entries for 90 days",
            false,
            |ui| {
                facts(ui, &STORED);
                passage(ui, STOPPING);
            },
        );
        if !self.prefs.install_id.is_empty() {
            self.install_id_rows(ui, ctx, busy);
        }

        section(ui, "Discord status");
        let width = ui.available_width();
        segments(ui, &DISCORD, &mut self.prefs.discord, Some(width));
        note(ui, self.prefs.discord.promise());
        if let Some(answer) = self.presence.answer() {
            passage(ui, &answer);
            ui.ctx().request_repaint_after(Duration::from_secs(1));
        }
        fold(
            ui,
            icons::EYE_SLASH,
            "What is never shown",
            "Your position, names and files",
            false,
            |ui| {
                passage(ui, NEVER_SHOWN);
                passage(
                    ui,
                    "With several windows open, Discord shows the one that was first.",
                );
            },
        );

        section(ui, "This computer");
        fold(
            ui,
            icons::FOLDER_OPEN,
            "Your Minecraft worlds",
            "Read only when you ask, never sent",
            false,
            |ui| passage(ui, WORLDS_STAY),
        );
        fold(
            ui,
            icons::GLOBE,
            "Connections",
            "Mojang for game files and skins",
            false,
            |ui| {
                passage(
                    ui,
                    "MCSEEDR gets game files from Mojang, and the skin of a player when you enter a name. It contacts nobody else by itself.",
                );
            },
        );
        toggle(
            ui,
            &mut self.prefs.update_on_launch,
            "Check for updates at the start",
            "Asks GitHub for the newest version. Nothing is downloaded until you choose it.",
        );
        link(
            ui,
            icons::ARROW_SQUARE_OUT,
            "Privacy page",
            "The same facts on the website",
            format!("{WEBSITE}/privacy/"),
        );
    }

    fn install_id_rows(&mut self, ui: &mut egui::Ui, ctx: &egui::Context, busy: bool) {
        let id = self.prefs.install_id.clone();
        let line = Row {
            icon: icons::FINGERPRINT.into(),
            title: "Your ID",
            detail: &id,
            on: false,
        };
        let (response, _) = line.show(ui, |ui| {
            let new = icon_btn(
                icons::ARROWS_CLOCKWISE,
                "New ID. What was sent before stays under the old ID",
            );
            if new.small().enabled(!busy).clicked(ui) {
                self.renew_install_id();
            }
            if icon_btn(icons::COPY, "Copy").small().clicked(ui) {
                self.copy(ctx, id.clone());
            }
        });
        response.on_hover_text(&id);
        let asked = self.data.asked == Some(FORGET);
        let line = Row {
            icon: icons::TRASH.into(),
            title: "Delete my data",
            detail: match (busy, asked) {
                (true, _) => "Deleting",
                (_, true) => "Really delete it?",
                _ => "Also switches the statistics off",
            },
            on: false,
        };
        let (response, _) = line.show(ui, |ui| {
            if busy || !asked {
                return;
            }
            if icon_btn(icons::X, "Keep").small().clicked(ui) {
                self.data.asked = None;
            }
            if btn("Delete").small().danger().clicked(ui) {
                self.data.asked = None;
                self.forget_me(ctx);
            }
        });
        if response.clicked() && !busy {
            self.data.asked = Some(FORGET);
        }
    }

    pub(super) fn about_panel(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        ui.add_space(8.0);
        ui.vertical_centered(|ui| {
            self.shell.lockup(ui);
            ui.add_space(4.0);
            ui.label(bold(format!("Version {}", env!("CARGO_PKG_VERSION")), 13.0));
            note(ui, "Created by Patrick Jr.  ·  MIT licence");
        });
        ui.add_space(6.0);
        let busy = self.updates.looking();
        let look = btn(if busy {
            "Checking"
        } else {
            "Check for updates"
        });
        let look = look
            .icon(icons::ARROWS_CLOCKWISE)
            .width(ui.available_width());
        if look.enabled(!busy).clicked(ui) {
            self.check_updates(false, ctx);
        }
        ui.spacing_mut().item_spacing.y = 4.0;
        link(
            ui,
            icons::GLOBE,
            "Website",
            WEBSITE.trim_start_matches("https://"),
            WEBSITE.to_string(),
        );
        link(
            ui,
            icons::GITHUB_LOGO,
            "GitHub",
            "Source code and problem reports",
            HOME_PAGE.to_string(),
        );

        section(ui, "Minecraft versions");
        for group in version_groups() {
            fold(ui, group.icon, &group.title, &group.range, false, |ui| {
                passage(ui, group.names.join(", "));
            });
        }
        note(ui, "Java snapshots since 26.1 open as well.");

        section(ui, "Made with");
        for (icon, title, detail, text) in CREDITS {
            fold(ui, icon, title, detail, false, |ui| passage(ui, text));
        }
        ui.add_space(8.0);
        note(
            ui,
            "Not an official Minecraft product. Not approved by or associated with Mojang or Microsoft.",
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_quality_is_recognised_after_it_was_chosen() {
        let mut prefs = UiSettings::default();
        for (index, quality) in QUALITIES.iter().enumerate() {
            quality.apply(&mut prefs);
            let found = QUALITIES.iter().position(|quality| quality.matches(&prefs));
            assert_eq!(found, Some(index));
        }
        assert!(QUALITIES[2].matches(&UiSettings::default()));
    }

    #[test]
    fn sizes_read_well() {
        assert_eq!(size_text(1), "1 KB");
        assert_eq!(size_text(5 * 1_048_576), "5 MB");
        assert_eq!(size_text(3 * 1_073_741_824), "3.0 GB");
    }
}
