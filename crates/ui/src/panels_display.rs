use super::*;

fn credit_line(ui: &mut egui::Ui, heading: &str, text: &str) {
    ui.label(
        egui::RichText::new(heading)
            .size(11.5)
            .strong()
            .color(c_text()),
    );
    ui.add(egui::Label::new(egui::RichText::new(text).color(c_muted()).size(12.0)).wrap());
    ui.add_space(4.0);
}

impl McseedrApp {
    pub(super) fn cache_panel(&mut self, ui: &mut egui::Ui) {
        ui.add_space(4.0);
        if self.cache_report.is_none() {
            self.cache_report = Some(cache_data::report(&default_cache_dir()));
        }
        let rows = self.cache_report.clone().unwrap_or_default();
        let clearable_bytes: u64 = rows
            .iter()
            .filter(|row| row.clearable)
            .map(|row| row.size.bytes)
            .sum();
        let clearable_files: u64 = rows
            .iter()
            .filter(|row| row.clearable)
            .map(|row| row.size.files)
            .sum();
        card(ui, |ui| {
            ui.label(
                egui::RichText::new(format!(
                    "{:.2} MB in {} file(s) across {} clearable caches",
                    clearable_bytes as f64 / 1_048_576.0,
                    clearable_files,
                    rows.iter().filter(|row| row.clearable).count()
                ))
                .strong(),
            );
        });
        if !self.cache_message.is_empty() {
            ui.label(
                egui::RichText::new(&self.cache_message)
                    .color(c_accent())
                    .size(12.0),
            );
        }
        ui.add_space(6.0);
        if self.cache_confirm {
            let confirmation = match self.cache_clear_category {
                Some(id) => rows
                    .iter()
                    .find(|item| item.id == id)
                    .map(|item| {
                        format!(
                            "Clear {} at {}? This removes {:.2} MB and cannot be undone.",
                            item.label,
                            item.path.display(),
                            item.size.bytes as f64 / 1_048_576.0
                        )
                    })
                    .unwrap_or_else(|| "Clear this cache?".to_string()),
                None => format!(
                    "Clear all caches? This removes {:.2} MB of generated worlds, skins, version data and downloads. Exported pictures, saved seeds and your Minecraft install stay.",
                    clearable_bytes as f64 / 1_048_576.0
                ),
            };
            ui.label(egui::RichText::new(confirmation).color(c_warn()).size(12.0));
            ui.horizontal(|ui| {
                if danger_button(ui, "Confirm clear", true).clicked() {
                    let cleared =
                        cache_data::clear(self.cache_clear_category.unwrap_or("all"), None);
                    match cleared {
                        Ok(cleaned) => {
                            self.cache_message = format!(
                                "Cleared {} file(s), {:.2} MB.",
                                cleaned.files,
                                cleaned.bytes as f64 / 1_048_576.0
                            );
                            self.cache_report = None;
                        }
                        Err(err) => self.cache_message = err,
                    }
                    self.cache_confirm = false;
                    self.cache_clear_category = None;
                }
                if secondary_button(ui, "Cancel").clicked() {
                    self.cache_confirm = false;
                    self.cache_clear_category = None;
                }
            });
        } else {
            ui.horizontal(|ui| {
                if secondary_button(ui, "Clear all").clicked() {
                    self.cache_clear_category = None;
                    self.cache_confirm = true;
                }
                if secondary_button(ui, "Refresh sizes").clicked() {
                    self.cache_report = None;
                }
            });
        }
        section_label(ui, "Caches on disk");
        let age_text = |age: Option<u64>| -> String {
            match age {
                None => "empty".to_string(),
                Some(secs) if secs < 60 => "just now".to_string(),
                Some(secs) if secs < 3600 => format!("{} min ago", secs / 60),
                Some(secs) if secs < 86_400 => format!("{} h ago", secs / 3600),
                Some(secs) => format!("{} d ago", secs / 86_400),
            }
        };
        card(ui, |ui| {
            for (index, item) in rows.iter().enumerate() {
                if index > 0 {
                    ui.separator();
                }
                ui.horizontal(|ui| {
                    ui.label(egui::RichText::new(item.label).strong())
                        .on_hover_text(format!(
                            "{}
{}",
                            item.path.display(),
                            item.note
                        ));
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if item.clearable {
                            if compact_button(ui, "Clear").clicked() {
                                self.cache_clear_category = Some(item.id);
                                self.cache_confirm = true;
                            }
                        } else {
                            ui.label(egui::RichText::new("Protected").color(c_exact()).size(11.0));
                        }
                    });
                });
                ui.label(
                    egui::RichText::new(format!(
                        "{:.2} MB in {} file(s) · updated {}",
                        item.size.bytes as f64 / 1_048_576.0,
                        item.size.files,
                        age_text(item.age_secs)
                    ))
                    .color(c_muted())
                    .size(11.0),
                )
                .on_hover_text(format!(
                    "{}
{}",
                    item.path.display(),
                    item.note
                ));
            }
        });
    }

    pub(super) fn display_panel(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        let mut changed = false;
        let mut picked_theme: Option<Theme> = None;
        section_label(ui, "Theme");
        card(ui, |ui| {
            let col_w = ((ui.available_width() - 8.0) / 2.0).max(108.0);
            for pair in Theme::ALL.chunks(2) {
                ui.horizontal(|ui| {
                    for theme in pair {
                        if theme_card(ui, *theme, self.theme == *theme, col_w).clicked() {
                            picked_theme = Some(*theme);
                        }
                    }
                });
            }
            hint(
                ui,
                "Theme changes every panel, dialog and control. The 3D world keeps its real game textures and sky.",
            );
        });
        if let Some(theme) = picked_theme {
            self.select_theme(theme, ctx);
        }
        section_label(ui, "Terrain");
        card(ui, |ui| {
            changed |= with_focus_ring(
                ui.add(
                    egui::Slider::new(&mut self.view_distance, 2..=VIEW_DISTANCE_MAX)
                        .text("view distance"),
                ),
                RADIUS_SMALL,
            )
            .on_hover_text("Radius of real chunks around the camera, in chunks.")
            .changed();
            changed |= check_box(ui, &mut self.lod_enabled, "Far terrain")
                .on_hover_text("Draws the true terrain, forests and structures of this seed beyond the view distance, up to the horizon.")
                .changed();
            changed |= with_focus_ring(
                ui.add(
                    egui::Slider::new(
                        &mut self.lod_range,
                        crate::stream::LOD_RANGE_MIN..=crate::stream::LOD_RANGE_MAX,
                    )
                    .step_by(256.0)
                    .text("far terrain range"),
                ),
                RADIUS_SMALL,
            )
            .on_hover_text("How far the far terrain reaches, in blocks.")
            .changed();
            changed |= check_box(ui, &mut self.fog_enabled, "Atmospheric fog")
                .on_hover_text("Fades far terrain into the sky colour like Minecraft distance fog.")
                .changed();
            changed |= check_box(ui, &mut self.animations, "Animated plants, fluids and entities")
                .on_hover_text("Sways cross plants, ripples water and lava, and adds idle bob, head bob and leg swing to shaped entities in the shader. PNG export stays static.")
                .changed();
            changed |= check_box(ui, &mut self.chunk_animation, "Chunk load-in animation")
                .on_hover_text("New chunks settle into place with a smooth rise and a soft highlight. Near chunks rise and glint more, far chunks fade in gently, and chunks that stream out fade softly. Turn off for instant chunk placement. PNG export and autoplay reference checks stay static.")
                .changed();
        });
        section_label(ui, "Sky and weather");
        card(ui, |ui| {
            changed |= with_focus_ring(ui.add(
                    egui::Slider::new(&mut self.time_of_day, 0.0..=1.0)
                        .text("time of day"),
                ),
                RADIUS_SMALL,
            )
            .on_hover_text("Moves the jar sun and moon, stars, sky gradient and sunrise glow from the jar day.json timeline and dimension attributes.")
            .changed();
            hint(ui, "0 sunrise · 0.25 noon · 0.5 sunset · 0.75 midnight");
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing.x = 6.0;
                for (label, value) in [
                    ("Dawn", 0.0),
                    ("Noon", 0.25),
                    ("Sunset", 0.5),
                    ("Night", 0.75),
                ] {
                    if compact_button(ui, label).clicked() {
                        self.time_of_day = value;
                        changed = true;
                    }
                }
            });
            changed |= check_box(ui, &mut self.time_cycle, "Run day/night cycle")
                .on_hover_text("Advances the jar timeline at 24000 ticks per 1200 seconds, the vanilla day length.")
                .changed();
            changed |= check_box(ui, &mut self.weather, "Rain or snow particles")
                .on_hover_text("Draws the jar rain or snow texture over the sky, picks snow from jar biome temperature and precipitation, and darkens the sky. No weather simulation is invented.")
                .changed();
            hint(ui, &format!("Sky data: {}", self.environment.source));
        });
        section_label(ui, "Lighting and motion");
        card(ui, |ui| {
            changed |= check_box(ui, &mut self.smooth_lighting, "Smooth lighting")
                .on_hover_text("Blends light and corner shading between blocks like the game setting. Turn off for flat light per face.")
                .changed();
            changed |= check_box(ui, &mut self.continuous, "Continuous rendering")
                .on_hover_text("Renders every frame for a steady frame rate. Turn off to save power while idle.")
                .changed();
            changed |= check_box(ui, &mut self.show_fps, "Frame rate overlay")
                .on_hover_text(
                    "Shows FPS, frame time, loaded chunks and triangles in the viewport.",
                )
                .changed();
            changed |= check_box(ui, &mut self.show_player_marker, "Player position marker")
                .on_hover_text(
                    "Draws a marker at the current camera or player position in the viewport.",
                )
                .changed();
        });
        section_label(ui, "Visual effects");
        card(ui, |ui| {
            changed |= check_box(ui, &mut self.visual_effects, "Shader effects")
                .on_hover_text("Turn off for the plain look of the unmodified game.")
                .changed();
            ui.add_enabled_ui(self.visual_effects, |ui| {
                for (value, label, about) in [
                    (
                        &mut self.shadows,
                        "Sun and moon shadows",
                        "Soft shadows that follow the sun and the moon.",
                    ),
                    (
                        &mut self.ambient_occlusion,
                        "Ambient occlusion",
                        "Darkens corners, caves and the ground under trees.",
                    ),
                    (
                        &mut self.light_shafts,
                        "Light shafts",
                        "Sunlight streaks through leaves, clouds and fog.",
                    ),
                    (
                        &mut self.visual_effects_bloom,
                        "Bloom",
                        "Lets lava, lamps and the sun glow.",
                    ),
                    (
                        &mut self.reflections,
                        "Water reflections",
                        "Mirrors the sky, shores and trees on water.",
                    ),
                ] {
                    changed |= check_box(ui, value, label).on_hover_text(about).changed();
                }
            });
        });
        section_label(ui, "Water");
        card(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing.x = 6.0;
                if choice_button(ui, self.water_preset == "auto", "Auto", 0.0)
                    .on_hover_text(
                        "Measures the graphics card and picks the best preset that stays smooth.",
                    )
                    .clicked()
                {
                    self.water_preset = "auto".to_string();
                    self.water_auto_samples.clear();
                    changed = true;
                }
                for quality in mcseedr_renderer::WaterQuality::ALL {
                    let label = quality.display_label();
                    if choice_button(ui, self.water_preset == quality.label(), label, 0.0).clicked()
                    {
                        let params = quality.params();
                        self.water_preset = quality.label().to_string();
                        self.water_resolved = quality;
                        self.water_reflections = params.reflections;
                        self.water_wave_intensity = params.wave_intensity;
                        self.water_surface_detail = params.surface_detail;
                        self.water_foam = params.foam;
                        changed = true;
                    }
                }
            });
            let mut custom = false;
            for (value, most, label) in [
                (&mut self.water_reflections, 1.0, "reflections"),
                (&mut self.water_wave_intensity, 1.5, "wave height"),
                (&mut self.water_surface_detail, 1.5, "ripples"),
                (&mut self.water_foam, 1.5, "foam"),
            ] {
                custom |= ui
                    .add(egui::Slider::new(value, 0.0..=most).text(label))
                    .changed();
            }
            if custom {
                self.water_preset = "custom".to_string();
                changed = true;
            }
            if self.water_preset == "auto" && compact_button(ui, "Rerun auto choice").clicked() {
                self.water_auto_samples.clear();
                self.water_resolved = mcseedr_renderer::WaterQuality::Cinematic;
                changed = true;
            }
        });
        section_label(ui, "Camera");
        card(ui, |ui| {
            changed |= with_focus_ring(
                ui.add(egui::Slider::new(&mut self.rig.fov, 30.0..=100.0).text("field of view")),
                RADIUS_SMALL,
            )
            .changed();
            segmented(ui, |ui| {
                for mode in CameraMode::ALL {
                    if choice_button(ui, self.rig.mode() == mode, mode.label(), 0.0).clicked() {
                        self.set_camera_mode(mode);
                        changed = true;
                    }
                }
            });
            changed |= check_box(ui, &mut self.rig.no_clip, "Fly through blocks").changed();
            with_focus_ring(
                ui.add(
                    egui::Slider::new(&mut self.rig.speed, SPEED_RANGE)
                        .logarithmic(true)
                        .text("fly speed"),
                ),
                RADIUS_SMALL,
            );
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                if secondary_button(ui, "Reset camera").clicked() {
                    self.reset_camera_home();
                }
            });
            hint(ui, "Save a view from Export or with F2.");
        });
        if changed {
            self.save_ui_settings();
        }
        if !self.settings_message.is_empty() {
            hint(ui, &self.settings_message);
        }
        ui.add_space(6.0);
        egui::CollapsingHeader::new("Rendering details")
            .default_open(false)
            .show(ui, |ui| {
                hint(ui, "Blocks, models, textures, mob models, colours, sky and biome data are read at runtime from the official jars of the selected version and are never bundled.");
                hint(ui, "Settings are saved to ui-settings.json in your user data folder and restored on launch.");
            });
    }

    pub(super) fn about_dialog(&mut self, ctx: &egui::Context) {
        let mut open = self.about_open;
        egui::Window::new("About MCSEEDR")
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
            .frame(
                egui::Frame::new()
                    .fill(c_card())
                    .stroke(egui::Stroke::new(1.0, c_border_soft()))
                    .corner_radius(egui::CornerRadius::same(RADIUS))
                    .inner_margin(egui::Margin::same(16)),
            )
            .show(ctx, |ui| {
                let width = 500.0_f32.min(ctx.content_rect().width() - 48.0);
                let max_scroll = (ctx.content_rect().height() - 190.0).max(180.0);
                ui.set_width(width);
                egui::ScrollArea::vertical()
                    .max_height(max_scroll)
                    .auto_shrink([false, true])
                    .show(ui, |ui| {
                        ui.set_width(width);
                ui.label(
                    egui::RichText::new("MCSEEDR")
                        .size(22.0)
                        .strong()
                        .color(c_accent()),
                );
                ui.label(
                    egui::RichText::new(format!(
                        "World Explorer · version {}",
                        env!("CARGO_PKG_VERSION")
                    ))
                    .color(c_muted()),
                );
                ui.hyperlink_to(
                    "github.com/PatrickJnr/MCSEEDR",
                    "https://github.com/PatrickJnr/MCSEEDR",
                );
                ui.add_space(10.0);
                ui.label(egui::RichText::new("Created by Patrick Jr.").strong().size(13.0));
                ui.add_space(4.0);
                credit_line(
                    ui,
                    "Game assets",
                    "Minecraft textures, models and game data are not bundled. They load at runtime from your own Minecraft install or the official jars downloaded from Mojang, and stay on your computer.",
                );
                credit_line(
                    ui,
                    "Shader compiler",
                    "DirectXShaderCompiler (dxcompiler.dll), used in the Windows build, under the University of Illinois/NCSA Open Source License.",
                );
                credit_line(
                    ui,
                    "Crates and libraries",
                    "Cubiomes, chunker-worldgen, Rust, egui and eframe, wgpu, bytemuck, serde_json, ureq, zip, sha1 and png.",
                );
                credit_line(
                    ui,
                    "Fonts",
                    "Ubuntu Light, Hack, Noto Emoji, egui-icons and emoji-icon-font, as bundled with egui.",
                );
                ui.label(
                    egui::RichText::new(format!("Version list - {}", all_versions_text()))
                        .color(c_muted())
                        .size(11.5),
                );
                ui.label(
                    egui::RichText::new(format!(
                        "License: MIT. Java {} terrain comes from the official server jar on your computer.",
                        terrain_versions_text()
                    ))
                    .color(c_muted())
                    .size(11.5),
                );
                ui.add_space(8.0);
                ui.separator();
                section_label(ui, "Updates");
                let launch = check_box(
                    ui,
                    &mut self.update_on_launch,
                    "Check for updates on launch",
                );
                if launch.changed()
                    && self.update_on_launch
                    && self.update_result.is_none()
                    && !self.update_checking
                {
                    self.start_update_check(false, ctx);
                }
                hint(
                    ui,
                    "Asks GitHub for the latest release. It sends no personal data and does nothing when you are offline.",
                );
                ui.horizontal(|ui| {
                    if secondary_button_enabled(ui, "Check for updates", !self.update_checking)
                        .clicked()
                    {
                        self.start_update_check(false, ctx);
                    }
                    if self.update_checking {
                        ui.spinner();
                    }
                });
                if let Some(result) = &self.update_result {
                    let color = if self.update_available {
                        c_accent()
                    } else {
                        c_muted()
                    };
                    ui.add(
                        egui::Label::new(
                            egui::RichText::new(result).color(color).size(12.0),
                        )
                        .wrap(),
                    );
                }
                if self.update_available && !self.update_checking {
                    ui.hyperlink_to("Open update page", &self.update_url);
                }
                    });
                ui.add_space(8.0);
                ui.separator();
                ui.horizontal(|ui| {
                    if secondary_button(ui, "Close").clicked() {
                        self.about_open = false;
                    }
                });
            });
        self.about_open = open;
    }

    pub(super) fn shortcuts_dialog(&mut self, ctx: &egui::Context) {
        let mut open = self.shortcuts_open;
        egui::Window::new("Keyboard shortcuts")
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
            .frame(
                egui::Frame::new()
                    .fill(c_card())
                    .stroke(egui::Stroke::new(1.0, c_border_soft()))
                    .corner_radius(egui::CornerRadius::same(RADIUS))
                    .inner_margin(egui::Margin::same(16)),
            )
            .show(ctx, |ui| {
                ui.set_width(360.0_f32.min(ctx.content_rect().width() - 48.0));
                let rows = [
                    ("F", "Fly camera on or off"),
                    ("G", "Walk on the ground, on or off"),
                    ("O", "Isometric view on or off"),
                    ("Q E", "Turn the camera"),
                    ("Home", "Go back to the start view"),
                    ("F2", "Save the current view as a PNG screenshot"),
                    ("F3", "Toggle the frame rate overlay"),
                    ("W A S D", "Move in every camera mode"),
                    ("Space", "Up, or jump while walking"),
                    ("C, Ctrl", "Down"),
                    ("Shift", "Move faster"),
                    ("Wheel", "Zoom toward the pointer, or change the fly speed"),
                    ("Double-click", "Go to the clicked place"),
                    ("B", "Save the current camera position as a bookmark"),
                    ("V", "Jump to the next camera bookmark"),
                    ("Page keys", "Move the camera or focus up or down"),
                    ("F1", "Open or close this shortcut help"),
                    ("Esc", "Close dialogs"),
                ];
                egui::Grid::new("shortcut-grid")
                    .num_columns(2)
                    .spacing([14.0, 7.0])
                    .show(ui, |ui| {
                        for (key, action) in rows {
                            ui.add(
                                egui::Button::new(
                                    egui::RichText::new(key)
                                        .strong()
                                        .color(c_accent())
                                        .size(11.5),
                                )
                                .fill(c_tab())
                                .min_size(egui::vec2(92.0, 24.0)),
                            );
                            ui.label(egui::RichText::new(action).size(12.0));
                            ui.end_row();
                        }
                    });
            });
        self.shortcuts_open = open;
    }

    pub(super) fn goto_dialog(&mut self, ctx: &egui::Context) {
        let mut open = true;
        egui::Window::new("Go to coordinates")
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
            .frame(
                egui::Frame::new()
                    .fill(c_card())
                    .stroke(egui::Stroke::new(1.0, c_border_soft()))
                    .corner_radius(egui::CornerRadius::same(RADIUS))
                    .inner_margin(egui::Margin::same(16)),
            )
            .show(ctx, |ui| {
                ui.set_width(360.0_f32.min(ctx.content_rect().width() - 48.0));
                egui::ScrollArea::vertical()
                    .max_height((ctx.content_rect().height() - 110.0).max(180.0))
                    .show(ui, |ui| self.goto_panel(ui, ctx));
            });
        if !open {
            self.panel_open = false;
        }
    }

    pub(super) fn goto_panel(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        ui.label(
            egui::RichText::new("Jump the camera to a block or chunk.")
                .color(c_muted())
                .size(12.0),
        );
        ui.add_space(6.0);
        section_label(ui, "Block position");
        ui.horizontal(|ui| {
            ui.label("X");
            with_focus_ring(
                ui.add(
                    egui::DragValue::new(&mut self.goto_x)
                        .speed(1.0)
                        .range(-30_000_000.0..=30_000_000.0),
                ),
                RADIUS_SMALL,
            );
            ui.label("Y");
            with_focus_ring(
                ui.add(
                    egui::DragValue::new(&mut self.goto_y)
                        .speed(1.0)
                        .range(-64.0..=320.0),
                ),
                RADIUS_SMALL,
            );
            ui.label("Z");
            with_focus_ring(
                ui.add(
                    egui::DragValue::new(&mut self.goto_z)
                        .speed(1.0)
                        .range(-30_000_000.0..=30_000_000.0),
                ),
                RADIUS_SMALL,
            );
        });
        if primary_button(ui, "Go to position", true).clicked() {
            self.jump_to_history(
                GotoHistoryEntry {
                    dimension: self.dimension,
                    x: self.goto_x,
                    y: self.goto_y,
                    z: self.goto_z,
                },
                ctx,
            );
        }
        ui.add_space(8.0);
        section_label(ui, "Chunk position");
        ui.horizontal(|ui| {
            ui.label("Chunk X");
            with_focus_ring(
                ui.add(egui::DragValue::new(&mut self.goto_cx).range(-100_000_000..=100_000_000)),
                RADIUS_SMALL,
            );
            ui.label("Chunk Z");
            with_focus_ring(
                ui.add(egui::DragValue::new(&mut self.goto_cz).range(-100_000_000..=100_000_000)),
                RADIUS_SMALL,
            );
        });
        if secondary_button(ui, "Go to chunk").clicked() {
            self.goto_x = self.goto_cx as f64 * 16.0 + 8.5;
            self.goto_z = self.goto_cz as f64 * 16.0 + 8.5;
            self.jump_to_history(
                GotoHistoryEntry {
                    dimension: self.dimension,
                    x: self.goto_x,
                    y: self.goto_y,
                    z: self.goto_z,
                },
                ctx,
            );
        }
        ui.add_space(8.0);
        let focus = self.focus_block();
        ui.label(
            egui::RichText::new(format!(
                "Camera focus: X {:.1} · Y {:.1} · Z {:.1}",
                focus[0], focus[1], focus[2]
            ))
            .color(c_muted())
            .size(12.0),
        );
        ui.separator();
        if !self.goto_history.is_empty() {
            section_label(ui, "Recent jumps");
            let history = self.goto_history.clone();
            let mut jump = None;
            let mut clear = false;
            for entry in history {
                ui.horizontal(|ui| {
                    if compact_button(ui, "Jump")
                        .on_hover_text("Jump back to this position.")
                        .clicked()
                    {
                        jump = Some(entry.clone());
                    }
                    ui.label(
                        egui::RichText::new(format!(
                            "{} · X {:.0} · Y {:.0} · Z {:.0}",
                            entry.dimension.label(),
                            entry.x,
                            entry.y,
                            entry.z
                        ))
                        .size(11.5),
                    );
                });
            }
            if secondary_button(ui, "Clear history").clicked() {
                clear = true;
            }
            if let Some(entry) = jump {
                self.jump_to_history(entry, ctx);
            }
            if clear {
                self.goto_history.clear();
            }
            ui.separator();
        }
        if secondary_button(ui, "Go to origin (0, 0)").clicked() {
            self.jump_to_history(
                GotoHistoryEntry {
                    dimension: self.dimension,
                    x: 0.5,
                    y: focus[1] - 2.0,
                    z: 0.5,
                },
                ctx,
            );
        }
        let spawn_supported = self
            .current_entry()
            .map(|entry| entry.capability(Aspect::Spawn).is_supported())
            .unwrap_or(false)
            && self.edition == Edition::Java;
        let real_spawn = self.is_terrain_version() && self.jar_path().is_file();
        let computing = self.spawn_rx.is_some();
        let spawn_button = primary_button(
            ui,
            if real_spawn {
                "Go to world spawn"
            } else {
                "Go to world spawn estimate"
            },
            spawn_supported && !computing,
        );
        let hover = if real_spawn {
            "Runs the jar spawn search and surface rules in the background. Compatible with vanilla world spawn."
        } else {
            "Uses the Cubiomes spawn estimate for map-capable Java versions. Approximate, not block-confirmed."
        };
        if spawn_button.on_hover_text(hover).clicked() {
            if real_spawn {
                if let Ok(seed) = Seed::parse(Edition::Java, self.seed_text.trim()) {
                    let cache = default_cache_dir();
                    let jar = self.jar_path();
                    let version_id = self.version_key.clone();
                    let (tx, rx) = mpsc::channel();
                    self.spawn_rx = Some(rx);
                    self.spawn_error = None;
                    thread::spawn(move || {
                        let result = McVersion::parse(&version_id)
                            .ok_or_else(|| {
                                anyhow::anyhow!("unsupported chunker version {version_id}")
                            })
                            .and_then(|version| {
                                Java263Data::open_version(&cache, version, Some(&jar), false, None)
                            })
                            .and_then(|data| data.generator(seed, Dimension::Overworld))
                            .and_then(|generator| generator.world_spawn())
                            .map(|spawn| (spawn.x, spawn.y, spawn.z))
                            .map_err(|err| format!("{err:#}"));
                        let _ = tx.send(result);
                    });
                    ctx.request_repaint();
                }
            } else if let Ok(seed) = Seed::parse(Edition::Java, self.seed_text.trim())
                && let Some(entry) = self.current_entry()
                && let Ok(mut generator) =
                    CubiomesGenerator::new(entry, Dimension::Overworld, seed, GenFlags::NONE)
                && let Ok(spawn) = generator.spawn()
            {
                let [x, z] = [spawn.x, spawn.z].map(|value| value as f64 + 0.5);
                self.jump_to(Dimension::Overworld, x, z, ctx);
            }
        }
        if computing {
            ui.label(
                egui::RichText::new("Finding the real world spawn in the background...")
                    .color(c_muted())
                    .size(12.0),
            );
        }
        if let Some(error) = &self.spawn_error {
            ui.colored_label(c_error(), error);
        }
        if !spawn_supported {
            ui.label(
                egui::RichText::new("World spawn is Unsupported for this selection.")
                    .color(c_muted())
                    .size(12.0),
            );
        }
    }

    pub(super) fn export_panel(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        ui.label(
            egui::RichText::new(
                "Top-down textured world map of the Overworld, Nether or End using the same runtime Minecraft textures, tints, water translucency and cross plants as the viewer. Nether tiles sample below the bedrock roof. Position is in block coordinates; N×N chunks are centred on the chunk that contains the position.",
            )
            .color(c_muted())
            .size(12.0),
        );
        section_label(ui, "Current view");
        card(ui, |ui| {
            let shot_label = if self.screenshot_busy {
                "Saving screenshot..."
            } else {
                "Save current view PNG"
            };
            if secondary_button_enabled(ui, shot_label, self.world_active && !self.screenshot_busy)
                .on_hover_text("Saves the whole window as a PNG in the screenshots folder (F2).")
                .clicked()
            {
                self.request_view_screenshot(ctx);
            }
            if let Some(message) = &self.screenshot_message {
                ui.label(egui::RichText::new(message).color(c_muted()).size(11.5));
            }
        });
        ui.add_space(6.0);
        section_label(ui, "Seed");
        let export_field_w = (ui.available_width() - 8.0).clamp(120.0, 190.0);
        text_field(
            ui,
            &mut self.export_seed,
            export_field_w,
            "Seed number or text",
        );
        ui.add_space(4.0);
        section_label(ui, "Version");
        let export_label_for = |id: &str| -> String {
            if id.eq_ignore_ascii_case("all") {
                return "All versions".to_string();
            }
            let version = find(Edition::Java, id);
            match version.map(|entry| entry.backend) {
                Some("chunker-worldgen") => format!("{id} (textured terrain)"),
                Some("cubiomes") => {
                    format!("{id} (Cubiomes biome + approximate relief map)")
                }
                _ => format!("{id} (Unsupported)"),
            }
        };
        let export_combo = egui::ComboBox::from_id_salt("export-version")
            .selected_text(export_label_for(&self.export_version))
            .width((ui.available_width() - 8.0).clamp(160.0, 340.0))
            .show_ui(ui, |ui| {
                for entry in for_edition(Edition::Java) {
                    if entry.backend == "chunker-worldgen" {
                        ui.selectable_value(
                            &mut self.export_version,
                            entry.id.to_string(),
                            format!("{} (textured terrain)", entry.id),
                        );
                    }
                }
                for entry in for_edition(Edition::Java) {
                    if entry.backend == "cubiomes"
                        && entry.capability(Aspect::Biomes).is_supported()
                    {
                        ui.selectable_value(
                            &mut self.export_version,
                            entry.id.to_string(),
                            format!("{} (Cubiomes biome + approximate relief map)", entry.id),
                        );
                    }
                }
                ui.selectable_value(&mut self.export_version, "all".to_string(), "All versions");
            });
        with_focus_ring(export_combo.response, RADIUS_SMALL);
        ui.label(
            egui::RichText::new(
                format!("All versions exports {} textured Overworld terrain from the official server jars, plus a Cubiomes biome + approximate relief PNG for every other Java version, and skips Bedrock and unsupported selections in the summary. Approximate relief is a Cubiomes height estimate, not block terrain.", terrain_versions_text()),
            )
            .color(c_muted())
            .size(11.5),
        );
        ui.add_space(4.0);
        section_label(ui, "Dimension");
        segmented(ui, |ui| {
            for dimension in [Dimension::Overworld, Dimension::Nether, Dimension::End] {
                if choice_button(
                    ui,
                    self.export_dimension == dimension,
                    dimension.label(),
                    0.0,
                )
                .clicked()
                {
                    self.export_dimension = dimension;
                }
            }
        });
        ui.add_space(4.0);
        section_label(ui, "Chunk size (N×N chunks)");
        with_focus_ring(
            ui.add(
                egui::DragValue::new(&mut self.export_chunksize)
                    .range(1..=512)
                    .speed(1.0)
                    .suffix(" chunks"),
            ),
            RADIUS_SMALL,
        );
        ui.add_space(4.0);
        section_label(ui, "Position x,z (block coordinates)");
        text_field(ui, &mut self.export_pos, export_field_w, "0,0");
        ui.add_space(4.0);
        section_label(ui, "Output folder");
        text_field(
            ui,
            &mut self.export_out,
            export_field_w,
            "Default export folder",
        );
        ui.add_space(4.0);
        let chunksize = self.export_chunksize.max(1);
        let blocks = chunksize * 16;
        let scale = auto_scale(chunksize);
        let width = blocks * scale;
        card(ui, |ui| {
            ui.label(format!(
                "Image: {width}x{width} px · {scale} px/block · {chunksize}x{chunksize} chunks · {blocks}x{blocks} blocks"
            ));
            ui.label(
                egui::RichText::new(format!(
                    "Default file name: mcseedr-<seed>-<version>{}.png",
                    if self.export_dimension == Dimension::Overworld {
                        String::new()
                    } else {
                        format!("-{}", self.export_dimension.id())
                    }
                ))
                .color(c_muted())
                .size(11.5),
            );
        });
        ui.add_space(6.0);
        let mut start_clicked = false;
        let export_label = if self.export_running {
            "Exporting..."
        } else {
            "Export PNG"
        };
        if primary_button(ui, export_label, !self.export_running).clicked() {
            start_clicked = true;
        }
        if start_clicked {
            self.start_export(ctx);
        }
        if self.export_running {
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                ui.spinner();
                ui.label(
                    egui::RichText::new(if self.export_stage.is_empty() {
                        "Exporting"
                    } else {
                        self.export_stage.as_str()
                    })
                    .color(c_accent())
                    .strong(),
                );
            });
            progress_bar(ui, self.export_progress, 0.0, CONTROL_HEIGHT, true);
            if !self.export_message.is_empty() {
                ui.label(
                    egui::RichText::new(&self.export_message)
                        .color(c_muted())
                        .size(12.0),
                );
            }
            if let Some(started) = self.export_started {
                ui.label(
                    egui::RichText::new(format!("Elapsed {:.1}s", started.elapsed().as_secs_f32()))
                        .color(c_muted())
                        .size(11.5),
                );
            }
            ui.label(
                egui::RichText::new(
                    "Export runs on a worker thread; the viewport stays interactive.",
                )
                .color(c_muted())
                .size(11.5),
            );
        }
        let mut open_path: Option<PathBuf> = None;
        if let Some(result) = &self.export_result {
            ui.add_space(6.0);
            match result {
                Ok(summary) => {
                    card(ui, |ui| {
                        ui.label(
                            egui::RichText::new(format!(
                                "Export complete: {} exported, {} skipped, {} failed in {:.1}s",
                                summary.exported.len(),
                                summary.skipped.len(),
                                summary.failed.len(),
                                summary.elapsed_ms as f64 / 1000.0
                            ))
                            .strong()
                            .color(c_exact()),
                        );
                        for file in &summary.exported {
                            ui.label(
                                egui::RichText::new(format!(
                                    "{} · {} · {}x{} · {} px/block · {:.1}s · {:.1} MB",
                                    file.version,
                                    file.kind,
                                    file.width,
                                    file.height,
                                    file.scale,
                                    file.elapsed_ms as f64 / 1000.0,
                                    file.bytes as f64 / 1_000_000.0
                                ))
                                .size(12.0),
                            );
                            ui.label(
                                egui::RichText::new(file.path.display().to_string())
                                    .color(c_muted())
                                    .size(11.5),
                            );
                            if compact_button(ui, "Open folder").clicked() {
                                open_path = Some(file.path.clone());
                            }
                        }
                        if !summary.skipped.is_empty() {
                            let ids: Vec<&str> = summary
                                .skipped
                                .iter()
                                .map(|skip| skip.version.as_str())
                                .collect();
                            ui.label(
                                egui::RichText::new(format!(
                                    "Skipped {} unsupported versions: {}",
                                    summary.skipped.len(),
                                    ids.join(", ")
                                ))
                                .color(c_muted())
                                .size(11.5),
                            );
                        }
                        for failure in &summary.failed {
                            ui.label(
                                egui::RichText::new(format!(
                                    "Failed {}: {}",
                                    failure.version, failure.error
                                ))
                                .color(c_error())
                                .size(11.5),
                            );
                        }
                    });
                }
                Err(error) => {
                    ui.colored_label(c_error(), format!("Export failed: {error}"));
                }
            }
        }
        if let Some(path) = open_path {
            open_folder(&path);
        }
    }

    pub(super) fn help_panel(&mut self, ui: &mut egui::Ui) {
        section_label(ui, "Camera controls");
        card(ui, |ui| {
            ui.label("Orbit: drag to orbit, right-drag or Shift-drag to pan, scroll to zoom, double-click to reset.");
            ui.label("Isometric (O, or Perspective / Isometric in Display): orthographic camera with adjustable yaw, pitch and ortho scale. Drag rotates, right-drag or Shift-drag pans, and the wheel zooms toward the cursor.");
            ui.label("Fly (F): look with the mouse and move with W A S D, Space, Ctrl and Shift; Fly stops at terrain unless Fly no-clip is on.");
            ui.label("Walk (G): first-person movement with gravity, collision, jump, sprint and half-block step-up.");
            ui.label("B saves a camera bookmark, V cycles bookmarks, and PageUp or PageDown moves the camera or focus vertically. Display has a player position marker option.");
            ui.label("Hover terrain for block coordinates, biome and block name. F2 saves a screenshot, F3 toggles frame stats, and F1 or Menu > Keys opens the full shortcut list.");
            ui.label("Player: load a 64x64 or 64x32 skin or cape PNG, or look up a Minecraft username through Mojang; drag orbits, right-drag pans, the wheel zooms and the panel exports transparent PNGs at 1024x1024 or the window size.");
        });
        ui.add_space(8.0);
        section_label(ui, "Capability labels");
        for level in [
            CapabilityLevel::Exact,
            CapabilityLevel::Compatible,
            CapabilityLevel::Approximate,
            CapabilityLevel::Unsupported,
        ] {
            ui.horizontal(|ui| {
                capability_chip(ui, "Biomes", level);
            });
            ui.label(
                egui::RichText::new(level_explanation(level))
                    .size(12.0)
                    .color(c_muted()),
            );
            ui.add_space(2.0);
        }
        ui.add_space(8.0);
        section_label(ui, "Data and accuracy");
        card(ui, |ui| {
            ui.label(egui::RichText::new(format!("Java {} runs real terrain, features and jar-derived structures from the official server jar in the local cache. Classic Java versions use Cubiomes for biome maps, structure finder entries and Approximate relief shading; they never draw block terrain. Menu > About lists the full version set, credits, links and update check.", terrain_versions_text())).size(12.0).color(c_muted()));
            ui.label(egui::RichText::new("Chunks generate and mesh on worker threads, cache to disk per version and seed, and upload to the GPU with a per-frame cap so the camera stays smooth.").size(12.0).color(c_muted()));
        });
        ui.add_space(8.0);
        section_label(ui, "First load");
        card(ui, |ui| {
            ui.label(format!("1. Pick Java and {}. 2. Type a seed and press Enter or Load. 3. The first load downloads the official server jar for that version into the local cache if it is missing; use Download official jars in the World panel to cache server and client jars for every supported version. 4. Use the dimension tabs and the Y level slider to explore.", terrain_versions_text()));
        });
    }
}
