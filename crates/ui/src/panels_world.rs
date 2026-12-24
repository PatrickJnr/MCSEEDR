use super::*;

impl McseedrApp {
    fn top_bar_brand(ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 8.0;
            ui.label(
                egui::RichText::new("MCSEEDR")
                    .size(17.0)
                    .strong()
                    .color(c_accent()),
            );
            ui.label(
                egui::RichText::new("World Explorer")
                    .size(11.5)
                    .color(c_muted()),
            );
        });
    }

    pub(super) fn top_bar(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        let width = ui.available_width();
        let wide = width >= 1240.0;
        let compact = width < 900.0;
        if wide {
            ui.horizontal(|ui| {
                Self::top_bar_brand(ui);
                toolbar_divider(ui);
                let field_w = if width >= 1500.0 { 240.0 } else { 190.0 };
                self.seed_controls(ui, ctx, field_w);
                toolbar_divider(ui);
                self.edition_version_controls(ui, ctx, 190.0);
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    self.menu_controls(ui, ctx);
                });
            });
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                self.dimension_controls(ui, ctx);
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    self.capability_controls(ui, true);
                });
            });
        } else if !compact {
            ui.horizontal(|ui| {
                Self::top_bar_brand(ui);
                toolbar_divider(ui);
                self.edition_version_controls(ui, ctx, 184.0);
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    self.menu_controls(ui, ctx);
                });
            });
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                let field_w = (width - 520.0).clamp(170.0, 300.0);
                self.seed_controls(ui, ctx, field_w);
                let gap = (ui.available_width() - 196.0).max(8.0);
                ui.add_space(gap);
                self.dimension_controls(ui, ctx);
            });
            ui.add_space(5.0);
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing.x = 6.0;
                self.capability_controls(ui, false);
            });
        } else {
            ui.horizontal(|ui| {
                Self::top_bar_brand(ui);
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    self.menu_controls(ui, ctx);
                });
            });
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                let field_w = (width - 308.0).clamp(150.0, 420.0);
                self.seed_controls(ui, ctx, field_w);
            });
            ui.add_space(6.0);
            ui.horizontal_wrapped(|ui| {
                self.edition_version_controls(ui, ctx, 176.0);
                ui.add_space(4.0);
                self.dimension_controls(ui, ctx);
            });
            ui.add_space(5.0);
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing.x = 6.0;
                self.capability_controls(ui, false);
            });
        }
    }

    fn seed_controls(&mut self, ui: &mut egui::Ui, ctx: &egui::Context, field_width: f32) {
        ui.label(egui::RichText::new("Seed").size(11.5).color(c_muted()));
        let seed_response = text_field(ui, &mut self.seed_text, field_width, "Seed number or text");
        self.seed_focused = seed_response.has_focus();
        let enter_pressed =
            seed_response.lost_focus() && ui.input(|input| input.key_pressed(egui::Key::Enter));
        if enter_pressed {
            self.start_load(ctx, true);
        }
        let busy = self.downloading || self.textures_loading();
        let load_label = if busy { "Loading..." } else { "Load" };
        if primary_button_sized(ui, load_label, !busy, 84.0)
            .on_hover_text("Load this seed with the selected version and dimension. Enter in the seed box does the same.")
            .clicked()
        {
            self.start_load(ctx, true);
        }
        if secondary_button(ui, "Copy")
            .on_hover_text("Copy the seed text to the clipboard.")
            .clicked()
        {
            ui.ctx().copy_text(self.seed_text.clone());
            self.copy_message = "Seed copied".to_string();
        }
        if secondary_button(ui, "Save seed")
            .on_hover_text("Save this seed with its version, dimension and position to the saved seeds list in the World panel.")
            .clicked()
        {
            self.save_current_seed();
        }
    }

    fn edition_version_controls(
        &mut self,
        ui: &mut egui::Ui,
        ctx: &egui::Context,
        combo_width: f32,
    ) {
        let previous_edition = self.edition;
        segmented(ui, |ui| {
            if choice_button(ui, self.edition == Edition::Java, "Java", 50.0)
                .on_hover_text(format!(
                    "Java Edition. Cubiomes maps for supported versions and real Java {} terrain.",
                    terrain_versions_text()
                ))
                .clicked()
            {
                self.edition = Edition::Java;
            }
            if choice_button(ui, self.edition == Edition::Bedrock, "Bedrock", 62.0)
                .on_hover_text("Bedrock Edition. Overworld biome maps for Bedrock 1.18 to 1.21 use the shared Java biome model from 1.18.30, and slime chunks use the fixed seed-independent Bedrock pattern; terrain, structures and features stay Unsupported.")
                .clicked()
            {
                self.edition = Edition::Bedrock;
            }
        });
        if self.edition != previous_edition {
            self.version_key = match self.edition {
                Edition::Java => "26.3".to_string(),
                Edition::Bedrock => "1.21".to_string(),
            };
            self.apply_world_change(ctx, false);
        }
        ui.add_space(4.0);
        let edition = self.edition;
        let selected_label = for_edition(edition)
            .find(|entry| entry.id == self.version_key)
            .map(|entry| format!("{}  ·  {}", entry.id, entry.backend))
            .unwrap_or_else(|| self.version_key.clone());
        let mut new_version: Option<String> = None;
        let combo = egui::ComboBox::from_id_salt("version-combo")
            .selected_text(selected_label)
            .width(combo_width)
            .show_ui(ui, |ui| {
                let mut groups: Vec<(&'static str, Vec<&'static VersionEntry>)> = Vec::new();
                for entry in for_edition(edition) {
                    let group = version_group(entry);
                    if let Some((_, entries)) = groups.iter_mut().find(|(name, _)| *name == group) {
                        entries.push(entry);
                    } else {
                        groups.push((group, vec![entry]));
                    }
                }
                groups.sort_by_key(|(group, _)| match *group {
                    "Real terrain" => 0,
                    "Biome and relief maps" => 1,
                    "Biome maps" => 2,
                    _ => 3,
                });
                for (index, (group, entries)) in groups.into_iter().enumerate() {
                    if index > 0 {
                        ui.separator();
                    }
                    ui.label(
                        egui::RichText::new(group)
                            .strong()
                            .color(c_muted())
                            .size(11.0),
                    );
                    for entry in entries {
                        let label = format!("{}  ·  {}", entry.id, entry.backend);
                        let selected = entry.id == self.version_key;
                        let response = ui.selectable_label(selected, label).on_hover_text(format!(
                            "Biomes: {} | Terrain: {} | Structures: {} | Features: {}\n{}",
                            entry.capability(Aspect::Biomes).label(),
                            entry.capability(Aspect::Terrain).label(),
                            entry.capability(Aspect::Structures).label(),
                            entry.capability(Aspect::Features).label(),
                            entry.notes
                        ));
                        if response.clicked() {
                            new_version = Some(entry.id.to_string());
                        }
                    }
                }
            });
        with_focus_ring(combo.response, RADIUS_SMALL);
        if let Some(version) = new_version
            && version != self.version_key
        {
            let was_terrain = self.is_terrain_version();
            self.version_key = version;
            let now_terrain = self.is_terrain_version();
            self.apply_world_change(ctx, !was_terrain || !now_terrain);
        }
    }

    fn menu_controls(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        let mut picked_theme: Option<Theme> = None;
        let menu = ui.menu_button(egui::RichText::new("Menu").strong(), |ui| {
            ui.set_min_width(188.0);
            if ui
                .button("Share coordinates")
                .on_hover_text("Copy the seed, dimension and hovered or focused block coordinates.")
                .clicked()
            {
                let (x, y, z) = if let Some(hover) = &self.hover {
                    (hover.x, hover.y, hover.z)
                } else {
                    let focus = self.focus_block();
                    (
                        focus[0].floor() as i64,
                        focus[1].floor() as i64,
                        focus[2].floor() as i64,
                    )
                };
                let text = format!(
                    "MCSEEDR seed {} at X {} Y {} Z {} ({}) · https://github.com/PatrickJnr/MCSEEDR",
                    self.seed_text.trim(),
                    x,
                    y,
                    z,
                    self.dimension.label()
                );
                ui.ctx().copy_text(text);
                self.copy_message = "Coordinates copied".to_string();
                ui.close();
            }
            if ui
                .button("About")
                .on_hover_text("App version, credits, links and update check.")
                .clicked()
            {
                self.about_open = true;
                ui.close();
            }
            if ui
                .button("Keys")
                .on_hover_text("Keyboard shortcut help (F1).")
                .clicked()
            {
                self.shortcuts_open = true;
                ui.close();
            }
            ui.separator();
            ui.menu_button("Theme", |ui| {
                for theme in Theme::ALL {
                    if ui
                        .selectable_label(self.theme == theme, theme.label())
                        .on_hover_text(theme.description())
                        .clicked()
                    {
                        picked_theme = Some(theme);
                        ui.close();
                    }
                }
            });
        });
        let response = menu
            .response
            .on_hover_text("Share coordinates, About, Keys and Theme");
        with_focus_ring(response, RADIUS_SMALL);
        if let Some(theme) = picked_theme {
            self.select_theme(theme, ctx);
        }
    }

    fn dimension_controls(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        let previous_dimension = self.dimension;
        segmented(ui, |ui| {
            for dimension in [Dimension::Overworld, Dimension::Nether, Dimension::End] {
                let cap_aspect = match dimension {
                    Dimension::Overworld => Aspect::Overworld,
                    Dimension::Nether => Aspect::Nether,
                    Dimension::End => Aspect::End,
                };
                let level = self
                    .current_entry()
                    .map(|entry| entry.capability(cap_aspect))
                    .unwrap_or(CapabilityLevel::Unsupported);
                let selected = self.dimension == dimension;
                if choice_button(ui, selected, dimension.label(), 64.0)
                    .on_hover_text(format!(
                        "{}: {}. {}",
                        dimension.label(),
                        level.label(),
                        level_explanation(level)
                    ))
                    .clicked()
                {
                    self.dimension = dimension;
                }
            }
        });
        if self.dimension != previous_dimension {
            self.apply_world_change(ctx, true);
        }
    }

    fn capability_controls(&self, ui: &mut egui::Ui, reverse: bool) {
        let Some(entry) = self.current_entry() else {
            return;
        };
        let items = [
            ("Biomes", Aspect::Biomes),
            ("Terrain", Aspect::Terrain),
            ("Structures", Aspect::Structures),
            ("Features", Aspect::Features),
            ("Blocks", Aspect::BlockRendering),
        ];
        if reverse {
            ui.spacing_mut().item_spacing.x = 6.0;
            for (label, aspect) in items.iter().rev() {
                capability_chip(ui, label, entry.capability(*aspect));
            }
        } else {
            for (label, aspect) in items {
                capability_chip(ui, label, entry.capability(aspect));
            }
        }
    }

    pub(super) fn status_bar(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 8.0;
            if let Some(error) = &self.load_error {
                ui.label(
                    egui::RichText::new("Error")
                        .color(c_error())
                        .strong()
                        .size(11.5),
                );
                ui.add(
                    egui::Label::new(egui::RichText::new(error).color(c_error()).size(11.5))
                        .truncate(),
                )
                .on_hover_text(error);
            } else if self.textures_loading() {
                ui.add(egui::Spinner::new().size(12.0).color(c_accent()));
                ui.label(
                    egui::RichText::new("Loading block textures and models...")
                        .color(c_accent())
                        .size(11.5),
                );
            } else if let Some(message) = &self.download_message {
                ui.label(egui::RichText::new(message).color(c_warn()).size(11.5));
            } else if self.map.loading {
                ui.add(egui::Spinner::new().size(12.0).color(c_accent()));
                ui.label(
                    egui::RichText::new("Generating biome map...")
                        .color(c_accent())
                        .size(11.5),
                );
            } else if self.search_loading {
                ui.add(egui::Spinner::new().size(12.0).color(c_accent()));
                ui.label(
                    egui::RichText::new("Searching structures...")
                        .color(c_accent())
                        .size(11.5),
                );
            } else if self.export_running {
                ui.label(
                    egui::RichText::new(format!("Exporting: {}", self.export_stage))
                        .color(c_accent())
                        .size(11.5),
                );
            } else if self.jars_downloading {
                ui.add(egui::Spinner::new().size(12.0).color(c_accent()));
                ui.label(
                    egui::RichText::new("Downloading official jars...")
                        .color(c_accent())
                        .size(11.5),
                );
            }
            if self.world_active {
                if self.stream_status.busy {
                    ui.add(egui::Spinner::new().size(12.0).color(c_accent()));
                    progress_bar(ui, self.load_progress_fraction(), 112.0, 8.0, false)
                        .on_hover_text("Near chunks stream first, then far LOD chunks.");
                }
                ui.label(
                    egui::RichText::new(format!(
                        "Near {}/{}  ·  LOD {}/{}",
                        self.stream_status.near_loaded,
                        self.stream_status.near_total,
                        self.stream_status.lod_loaded,
                        self.stream_status.lod_total
                    ))
                    .color(c_muted())
                    .size(11.5),
                );
            }
            if !self.copy_message.is_empty() {
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.label(
                        egui::RichText::new(&self.copy_message)
                            .color(c_accent())
                            .size(11.5),
                    );
                });
            }
        });
    }

    pub(super) fn icon_rail(&mut self, ui: &mut egui::Ui) {
        let available_h = ui.available_height();
        let item_h = ((available_h - 12.0) / PANELS.len() as f32 - 4.0).clamp(28.0, 46.0);
        let show_labels = item_h >= 38.0;
        ui.vertical_centered(|ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            ui.add_space(6.0);
            let item_w = (ui.available_width() - 2.0).max(46.0);
            for (index, (panel, label)) in PANELS.iter().enumerate() {
                if matches!(index, 5 | 9 | 12) {
                    ui.add_space(2.0);
                    let (divider, _) =
                        ui.allocate_exact_size(egui::vec2(26.0, 1.0), egui::Sense::hover());
                    ui.painter()
                        .rect_filled(divider, egui::CornerRadius::ZERO, c_border());
                    ui.add_space(3.0);
                }
                let selected = self.panel == *panel && self.panel_open;
                let (rect, response) =
                    ui.allocate_exact_size(egui::vec2(item_w, item_h), egui::Sense::click());
                let focused = response.has_focus();
                let hovered = response.hovered();
                let fill = if selected {
                    c_accent_dim()
                } else if hovered || focused {
                    c_hover()
                } else {
                    egui::Color32::TRANSPARENT
                };
                ui.painter()
                    .rect_filled(rect, egui::CornerRadius::same(RADIUS), fill);
                if selected {
                    ui.painter().rect_stroke(
                        rect,
                        egui::CornerRadius::same(RADIUS),
                        egui::Stroke::new(1.0, c_accent().gamma_multiply(0.75)),
                        egui::StrokeKind::Inside,
                    );
                    ui.painter().rect_filled(
                        egui::Rect::from_min_size(
                            rect.min + egui::vec2(2.0, 9.0),
                            egui::vec2(3.0, (rect.height() - 18.0).max(8.0)),
                        ),
                        egui::CornerRadius::same(2),
                        c_accent(),
                    );
                }
                if focused {
                    focus_ring(ui, rect.shrink(2.0), RADIUS);
                }
                let color = if selected {
                    c_accent()
                } else if hovered || focused {
                    c_text()
                } else {
                    c_muted()
                };
                let icon_center = if show_labels {
                    egui::pos2(rect.center().x, rect.top() + 15.0)
                } else {
                    rect.center()
                };
                let icon_rect = egui::Rect::from_center_size(icon_center, egui::vec2(22.0, 22.0));
                draw_panel_icon(ui.painter(), icon_rect, *panel, color);
                if show_labels {
                    let label_size = if item_h >= 44.0 { 8.8 } else { 8.2 };
                    ui.painter().text(
                        egui::pos2(rect.center().x, rect.bottom() - 7.5),
                        egui::Align2::CENTER_CENTER,
                        *label,
                        egui::FontId::proportional(label_size),
                        color,
                    );
                }
                if hovered {
                    ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                }
                response.widget_info(|| {
                    egui::WidgetInfo::selected(
                        egui::Role::Button,
                        true,
                        selected,
                        format!("{label} panel"),
                    )
                });
                if response.on_hover_text(format!("{label} panel")).clicked() {
                    self.toggle_panel(*panel);
                }
                ui.add_space(3.0);
            }
        });
    }

    pub(super) fn side_panel(
        &mut self,
        ui: &mut egui::Ui,
        ctx: &egui::Context,
        max_height: Option<f32>,
    ) {
        let (title, subtitle) = match self.panel {
            PanelKind::World => ("World", "Version, saved seeds and live data sources"),
            PanelKind::Player => ("Player", "Skin viewer, pose and transparent PNG export"),
            PanelKind::Gallery => (
                "Gallery",
                "Every drawable mob with variants and jar details",
            ),
            PanelKind::Biomes => ("Biomes", "Biome map, shading and slime chunks"),
            PanelKind::Structures => ("Structures", "Search and jump to structures"),
            PanelKind::Find => ("Find", "Search for a structure type near origin"),
            PanelKind::Compare => ("Compare", "Compare structures for two seeds"),
            PanelKind::SeedHunt => (
                "Seed hunt",
                "Hunt structures on a worker thread and view famous Java seeds",
            ),
            PanelKind::Pins => ("Spots", "Save and jump to camera spots"),
            PanelKind::Nearby => ("Nearby", "Biomes and structures around the camera"),
            PanelKind::Display => ("Display", "Theme, terrain, sky, camera and rendering"),
            PanelKind::Export => ("Export", "Top-down maps and current view"),
            PanelKind::Cache => ("Cached data", "Disk use and safe cleanup"),
            PanelKind::Help => ("Help", "Controls, labels and data notes"),
            PanelKind::GoTo => ("Go to", "Jump to coordinates"),
        };
        let header = egui::Frame::new()
            .inner_margin(egui::Margin {
                left: 0,
                right: 0,
                top: 0,
                bottom: 10,
            })
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.vertical(|ui| {
                        ui.set_max_width((ui.available_width() - 36.0).max(120.0));
                        ui.label(
                            egui::RichText::new(title)
                                .size(16.0)
                                .strong()
                                .color(c_text()),
                        );
                        ui.add(
                            egui::Label::new(
                                egui::RichText::new(subtitle).size(11.5).color(c_muted()),
                            )
                            .wrap(),
                        );
                    });
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::TOP), |ui| {
                        if icon_button(ui, "×", "Close panel", 28.0).clicked() {
                            if self.panel == PanelKind::Player {
                                self.save_ui_settings();
                            }
                            self.panel_open = false;
                        }
                    });
                });
            })
            .response;
        ui.separator();
        ui.add_space(4.0);
        if self.panel == PanelKind::Gallery {
            self.gallery_panel(ui, ctx);
            return;
        }
        let remaining = max_height.map(|height| (height - header.rect.height() - 20.0).max(120.0));
        let mut scroll = egui::ScrollArea::vertical().auto_shrink([false, false]);
        if let Some(height) = remaining {
            scroll = scroll.max_height(height);
        }
        scroll.show(ui, |ui| match self.panel {
            PanelKind::World => self.world_panel(ui, ctx),
            PanelKind::Player => self.player_panel(ui, ctx),
            PanelKind::Gallery => {}
            PanelKind::Biomes => self.biomes_panel(ui, ctx),
            PanelKind::Structures => self.structures_panel(ui, ctx, false),
            PanelKind::Find => self.structures_panel(ui, ctx, true),
            PanelKind::Compare => self.compare_panel(ui, ctx),
            PanelKind::SeedHunt => self.seed_hunt_panel(ui, ctx),
            PanelKind::Pins => self.pins_panel(ui, ctx),
            PanelKind::Nearby => self.nearby_panel(ui, ctx),
            PanelKind::Display => self.display_panel(ui, ctx),
            PanelKind::GoTo => {}
            PanelKind::Export => self.export_panel(ui, ctx),
            PanelKind::Cache => self.cache_panel(ui),
            PanelKind::Help => self.help_panel(ui),
        });
    }

    pub(super) fn world_panel(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        if let Some(entry) = self.current_entry() {
            section_label(ui, "Current version");
            card(ui, |ui| {
                ui.label(
                    egui::RichText::new(format!("{} {}", entry.edition.label(), entry.label))
                        .strong(),
                );
                ui.label(
                    egui::RichText::new(format!("Backend: {}", entry.backend)).color(c_muted()),
                );
                ui.label(egui::RichText::new(entry.notes).color(c_muted()).size(12.0));
            });
            section_label(ui, "Saved seeds");
            if self.saved_seeds.entries.is_empty() {
                card(ui, |ui| {
                    hint(
                        ui,
                        "No saved seeds yet. Press Save seed in the top bar to keep this seed, version, dimension and camera position here.",
                    );
                });
            }
            let mut edit = self.saved_seed_edit.take();
            let entries = self.saved_seeds.entries.clone();
            let mut load_seed: Option<usize> = None;
            let mut remove_seed: Option<usize> = None;
            let mut start_rename: Option<usize> = None;
            let mut finish_rename: Option<usize> = None;
            let mut cancel_rename = false;
            for (index, entry) in entries.iter().enumerate() {
                ui.add_space(3.0);
                card(ui, |ui| {
                    if let Some((edit_index, edit_text)) = edit.as_mut()
                        && *edit_index == index
                    {
                        ui.horizontal(|ui| {
                            let response = text_field(
                                ui,
                                edit_text,
                                (ui.available_width() - 124.0).clamp(80.0, 150.0),
                                "Name",
                            );
                            if response.lost_focus()
                                && ui.input(|input| input.key_pressed(egui::Key::Enter))
                            {
                                finish_rename = Some(index);
                            }
                            if compact_button(ui, "Save").clicked() {
                                finish_rename = Some(index);
                            }
                            if compact_button(ui, "Cancel").clicked() {
                                cancel_rename = true;
                            }
                        });
                    } else {
                        ui.add(
                            egui::Label::new(egui::RichText::new(&entry.name).strong().size(12.5))
                                .truncate(),
                        );
                        ui.label(
                            egui::RichText::new(format!(
                                "Seed {} · {} {} · {}",
                                entry.seed,
                                edition_short(entry.edition),
                                entry.version,
                                entry.dimension.label()
                            ))
                            .color(c_muted())
                            .size(11.5),
                        );
                        if let Some(position) = entry.position {
                            ui.label(
                                egui::RichText::new(format!(
                                    "Position X {:.1} Y {:.1} Z {:.1}",
                                    position[0], position[1], position[2]
                                ))
                                .color(c_muted())
                                .size(11.5),
                            );
                        }
                        ui.add_space(4.0);
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 6.0;
                            if compact_primary_button(ui, "Load", 48.0)
                                .on_hover_text(
                                    "Load this saved seed, version, dimension and camera position.",
                                )
                                .clicked()
                            {
                                load_seed = Some(index);
                            }
                            if compact_button(ui, "Rename").clicked() {
                                start_rename = Some(index);
                            }
                            if compact_button(ui, "Remove").clicked() {
                                remove_seed = Some(index);
                            }
                        });
                    }
                });
            }
            if cancel_rename {
                edit = None;
            }
            if let Some(index) = finish_rename
                && let Some((edit_index, text)) = edit.take()
            {
                if edit_index == index && self.saved_seeds.rename(index, &text) {
                    self.persist_saved_seeds();
                } else if edit_index == index {
                    self.saved_seeds_message = "Saved seed name cannot be empty".to_string();
                    edit = Some((edit_index, text));
                }
            }
            if let Some(index) = start_rename
                && let Some(entry) = self.saved_seeds.get(index)
            {
                edit = Some((index, entry.name.clone()));
            }
            if let Some(index) = remove_seed
                && let Some(removed) = self.saved_seeds.remove(index)
            {
                self.persist_saved_seeds();
                self.saved_seeds_message = format!(
                    "Removed {} · saved seeds file: {}",
                    removed.name,
                    self.saved_seeds.path.display()
                );
                if edit
                    .as_ref()
                    .is_some_and(|(edit_index, _)| *edit_index == index)
                {
                    edit = None;
                }
            }
            self.saved_seed_edit = edit;
            if let Some(index) = load_seed {
                self.load_saved_seed(index, ctx);
            }
            if !self.saved_seeds_message.is_empty() {
                ui.label(
                    egui::RichText::new(&self.saved_seeds_message)
                        .color(c_muted())
                        .size(11.5),
                );
            }
            ui.add_space(4.0);
            section_label(ui, "Export / import JSON");
            let mut io_path = self.saved_seeds_io_path.clone();
            let mut export_clicked = false;
            let mut import_clicked = false;
            ui.horizontal(|ui| {
                text_field(ui, &mut io_path, 165.0, "saved-seeds.json path");
            });
            ui.horizontal(|ui| {
                if compact_button(ui, "Export JSON")
                    .on_hover_text("Write the saved seeds list to the JSON file above.")
                    .clicked()
                {
                    export_clicked = true;
                }
                if compact_button(ui, "Import JSON")
                    .on_hover_text("Merge saved seeds from the JSON file above into this list.")
                    .clicked()
                {
                    import_clicked = true;
                }
            });
            self.saved_seeds_io_path = io_path;
            if export_clicked {
                let path = PathBuf::from(self.saved_seeds_io_path.trim());
                self.saved_seeds_message = match self.saved_seeds.export_to(&path) {
                    Ok(()) => format!(
                        "Exported {} saved seeds to {}",
                        self.saved_seeds.entries.len(),
                        path.display()
                    ),
                    Err(err) => format!("Could not export saved seeds: {err}"),
                };
            }
            if import_clicked {
                let path = PathBuf::from(self.saved_seeds_io_path.trim());
                self.saved_seeds_message = match self.saved_seeds.import_from(&path) {
                    Ok((added, updated)) => {
                        self.persist_saved_seeds();
                        format!(
                            "Imported saved seeds: {added} added, {updated} updated · file: {}",
                            self.saved_seeds.path.display()
                        )
                    }
                    Err(err) => format!("Could not import saved seeds: {err}"),
                };
            }
            ui.add_space(6.0);
            section_label(ui, "Batch export");
            let mut batch_out = self.saved_export_out.clone();
            ui.horizontal(|ui| {
                text_field(ui, &mut batch_out, 165.0, "PNG + structure output folder")
                    .on_hover_text("Folder for the batch PNGs, per-seed structure JSON files and batch-manifest.json. Empty uses the default export folder.");
            });
            self.saved_export_out = batch_out;
            let batch_label = if self.saved_export_running {
                "Exporting..."
            } else {
                "Export all PNGs"
            };
            let batch_clicked = secondary_button_enabled(ui, batch_label, !self.saved_export_running)
                .on_hover_text("Export a PNG and a structure list for every Java saved seed using its stored seed, version, dimension and position. Bedrock entries are skipped.")
                .clicked();
            if batch_clicked {
                self.start_saved_batch_export(ctx);
            }
            if !self.saved_export_message.is_empty() {
                let color = if self.saved_export_running {
                    c_muted()
                } else if self.saved_export_message.contains("failed")
                    || self.saved_export_message.contains("Could not")
                    || self.saved_export_message.contains("No saved")
                {
                    c_error()
                } else {
                    c_text()
                };
                ui.label(
                    egui::RichText::new(&self.saved_export_message)
                        .color(color)
                        .size(11.5),
                );
            }
            ui.add_space(8.0);
            ui.label(egui::RichText::new("Capability labels").strong());
            ui.label(
                egui::RichText::new("Hover a label to see what it means.")
                    .color(c_muted())
                    .size(12.0),
            );
            ui.add_space(4.0);
            for aspect in ALL_ASPECTS {
                let level = entry.capability(aspect);
                ui.horizontal(|ui| {
                    ui.allocate_ui_with_layout(
                        egui::vec2(112.0, 20.0),
                        egui::Layout::left_to_right(egui::Align::Center),
                        |ui| {
                            ui.label(egui::RichText::new(aspect.label()).size(12.5));
                        },
                    );
                    capability_chip(ui, aspect.label(), level);
                });
            }
            ui.add_space(8.0);
            ui.label(egui::RichText::new("Recent seeds").strong());
            if self.recent_seeds.is_empty() {
                ui.label(
                    egui::RichText::new("Loaded seeds appear here automatically.")
                        .color(c_muted())
                        .size(12.0),
                );
            }
            let mut load_recent: Option<String> = None;
            let mut remove_recent: Option<usize> = None;
            for (index, seed) in self.recent_seeds.iter().enumerate() {
                ui.add_space(3.0);
                card(ui, |ui| {
                    ui.horizontal(|ui| {
                        let label_width = (ui.available_width() - 112.0).max(60.0);
                        ui.add_sized(
                            [label_width, 20.0],
                            egui::Label::new(egui::RichText::new(seed).strong().size(12.5))
                                .truncate(),
                        );
                        if compact_button(ui, "Remove").clicked() {
                            remove_recent = Some(index);
                        }
                        if compact_button(ui, "Load").clicked() {
                            load_recent = Some(seed.clone());
                        }
                    });
                });
            }
            if let Some(index) = remove_recent {
                self.recent_seeds.remove(index);
            }
            if let Some(seed) = load_recent {
                self.seed_text = seed;
                self.start_load(ctx, true);
            }
            ui.add_space(8.0);
            ui.add_space(8.0);
            ui.label(egui::RichText::new("Accuracy notes").strong());
            ui.label(
                egui::RichText::new(format!("Java {} run real terrain, features and jar-derived structures with structure starts, templates and the beardifier from official data. Spawn uses the selected version's spawn search and surface rules, lighting propagates 15-level sky and block light with a toggle, and block entity positions plus entities are captured and render with vanilla entity models and client-jar textures for common mobs, with idle and walk animation, or coloured stand-ins when assets are missing. Viewer block textures load from local Minecraft assets at runtime; registry map colours are used when no assets are found.", terrain_versions_text()))
                    .color(c_muted())
                    .size(12.0),
            );
            ui.add_space(8.0);
            ui.label(egui::RichText::new("Official jars").strong());
            ui.label(
                egui::RichText::new(format!(
                    "Jars are stored in {} as <version>/server-<version>.jar and <version>/client-<version>.jar using the version selector id (for example 1.20 stores jars for Minecraft 1.20.6). Files download from Mojang and are never bundled with MCSEEDR.",
                    default_jars_dir().display()
                ))
                .color(c_muted())
                .size(12.0),
            );
            let jars_clicked = ui
                .add_enabled(
                    !self.jars_downloading,
                    egui::Button::new(
                        egui::RichText::new(if self.jars_downloading {
                            "Downloading official jars..."
                        } else {
                            "Download official jars"
                        })
                        .strong(),
                    )
                    .fill(c_accent_dim()),
                )
                .on_hover_text(
                    "Fetches every supported official Java server jar that Mojang publishes and every client jar into the local jars folder. Existing valid jars are kept; broken files are replaced.",
                )
                .clicked();
            if jars_clicked && !self.jars_downloading {
                self.jars_downloading = true;
                self.jars_progress = 0.0;
                self.jars_summary = None;
                self.jars_message = "Preparing jar download...".to_string();
                let (tx, rx) = mpsc::channel();
                self.jars_rx = Some(rx);
                thread::spawn(move || {
                    let mut sink = |progress: JarDownloadProgress| {
                        let _ = tx.send(JarsMessage::Progress(progress));
                    };
                    let result =
                        download_all_java_jars(None, &mut sink).map_err(|err| format!("{err:#}"));
                    let _ = tx.send(JarsMessage::Done(result));
                });
            }
            if self.jars_downloading {
                progress_bar(ui, self.jars_progress, 0.0, CONTROL_HEIGHT, true);
            }
            if !self.jars_message.is_empty() {
                ui.label(
                    egui::RichText::new(&self.jars_message)
                        .color(c_muted())
                        .size(11.5),
                );
            }
            if let Some(summary) = &self.jars_summary {
                ui.label(
                    egui::RichText::new(summary)
                        .color(if summary.starts_with("All") {
                            c_accent()
                        } else {
                            c_warn()
                        })
                        .size(11.5),
                );
            }
            ui.label(
                egui::RichText::new(format!(
                    "Texture source: {}",
                    self.texture_source
                        .as_deref()
                        .unwrap_or("none found, using registry map colours")
                ))
                .color(c_muted())
                .size(12.0),
            );
            if let Some(entry) = self.current_entry()
                && entry.edition == Edition::Java
            {
                let jar_state = if client_jar_candidates(entry.id)
                    .iter()
                    .any(|path| path.is_file())
                {
                    "cached"
                } else {
                    "not cached"
                };
                ui.label(
                    egui::RichText::new(format!(
                        "Java {} client textures: {}",
                        entry.id, jar_state
                    ))
                    .color(c_muted())
                    .size(12.0),
                );
            }
            ui.label(
                egui::RichText::new("Map-only versions never invent block terrain. They show real Cubiomes biome cells, version-appropriate structure finder entries and optional Approximate relief shading from Cubiomes surface-height estimates.")
                    .color(c_muted())
                    .size(12.0),
            );
        }
        ui.add_space(8.0);
        section_label(ui, "Streaming and GPU");
        let gpu = self
            .gpu_stats
            .lock()
            .map(|stats| stats.clone())
            .unwrap_or_default();
        card(ui, |ui| {
            ui.label(format!(
                "GPU chunks: {} · visible: {}",
                gpu.gpu_chunks, gpu.visible_chunks
            ));
            ui.label(format!(
                "Upload queue: {} · uploaded this frame: {}",
                gpu.queued_uploads, gpu.uploaded_this_frame
            ));
            ui.label(format!(
                "Worker threads: {} · avg generate {:.1} ms · avg mesh {:.1} ms",
                self.stream_status.workers,
                self.stream_status.avg_gen_ms,
                self.stream_status.avg_mesh_ms
            ));
            ui.label(format!(
                "Generated: {} · meshed: {}",
                self.stream_status.generated, self.stream_status.meshed
            ));
        });
        ui.add_space(8.0);
        section_label(ui, "Chunk cache");
        card(ui, |ui| {
            let stats = &self.chunk_cache_stats;
            let mib = 1024.0 * 1024.0;
            ui.label(format!(
                "Disk cache: {} files · {:.1} MiB used · {:.0} MiB limit",
                stats.files,
                stats.bytes as f64 / mib,
                DEFAULT_CHUNK_CACHE_BYTES as f64 / mib
            ));
            ui.label(
                egui::RichText::new("Includes chunk data and cached near chunk meshes.")
                    .color(c_muted())
                    .size(11.5),
            );
            ui.horizontal(|ui| {
                if secondary_button(ui, "Clear chunk cache")
                    .on_hover_text("Delete cached chunks, meshes and structure results. Saved seeds, waypoints and jars are not touched.")
                    .clicked()
                {
                    let cache = ChunkDiskCache::new(&default_cache_dir(), DEFAULT_CHUNK_CACHE_BYTES);
                    self.copy_message = match cache.clear() {
                        Ok(()) => "Chunk cache cleared".to_string(),
                        Err(error) => format!("Cache clear failed: {error}"),
                    };
                    self.chunk_cache_stats = cache.stats();
                    self.chunk_cache_checked = Some(Instant::now());
                }
                if secondary_button(ui, "Trim to limit")
                    .on_hover_text("Remove the oldest cached chunks until the cache is under its size limit.")
                    .clicked()
                {
                    let cache = ChunkDiskCache::new(&default_cache_dir(), DEFAULT_CHUNK_CACHE_BYTES);
                    let _ = cache.prune_stale();
                    let trimmed = cache.trim();
                    self.copy_message = format!(
                        "Chunk cache trimmed to {} files · {:.1} MiB",
                        trimmed.files,
                        trimmed.bytes as f64 / mib
                    );
                    self.chunk_cache_stats = cache.stats();
                    self.chunk_cache_checked = Some(Instant::now());
                }
            });
            ui.label(
                egui::RichText::new("Chunks, structures and features are cached on disk per version, seed, dimension and jar fingerprint, and invalidated when generator changes. Cache files stay outside the repository.")
                    .color(c_muted())
                    .size(11.5),
            );
        });
        if let Some(origin) = &self.data_origin {
            ui.add_space(6.0);
            section_label(ui, "Worldgen data source");
            ui.label(egui::RichText::new(origin).color(c_muted()).size(11.5));
            ui.label(
                egui::RichText::new("The official selected-version jar is read at runtime from the local cache. No game assets are stored in the repository.")
                    .color(c_muted())
                    .size(11.5),
            );
        }
    }

    pub(super) fn biomes_panel(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        let entry = self.current_entry();
        let level = entry
            .map(|entry| entry.capability(Aspect::Biomes))
            .unwrap_or(CapabilityLevel::Unsupported);
        ui.horizontal(|ui| {
            ui.label(
                egui::RichText::new("Capability")
                    .strong()
                    .size(11.5)
                    .color(c_muted()),
            );
            capability_chip(ui, "Biomes", level);
        });
        if level == CapabilityLevel::Unsupported {
            unsupported_card(ui, "Biome maps are not available for this selection.");
            return;
        }
        if let Some((entry_index, place_index)) = self.famous_active
            && let (Some(seed), Some(place)) = (
                famous::FAMOUS_SEEDS.get(entry_index),
                famous::FAMOUS_SEEDS
                    .get(entry_index)
                    .and_then(|seed| seed.places.get(place_index)),
            )
        {
            card(ui, |ui| {
                ui.label(
                    egui::RichText::new(format!("Famous seed · {}", seed.name))
                        .strong()
                        .size(12.5),
                );
                ui.label(
                    egui::RichText::new(format!(
                        "Seed {} · famous for {} · driven version {}",
                        seed.seed, seed.famous_version, seed.version_label
                    ))
                    .color(c_muted())
                    .size(11.5),
                );
                ui.label(
                    egui::RichText::new(seed.approximate)
                        .color(c_muted())
                        .size(11.5),
                );
                ui.label(
                    egui::RichText::new(format!(
                        "Place: {} · {} · X {:.0} Z {:.0}",
                        place.name,
                        place.dimension.label(),
                        place.x,
                        place.z
                    ))
                    .color(c_muted())
                    .size(11.5),
                );
            });
            ui.add_space(4.0);
        }
        ui.add_space(6.0);
        let size = ui.available_width().clamp(180.0, 300.0);
        let (rect, response) = ui.allocate_exact_size(egui::vec2(size, size), egui::Sense::hover());
        let painter = ui.painter_at(rect);
        painter.rect_filled(rect, egui::CornerRadius::same(4), c_placeholder());
        if let Some(texture) = &self.map.texture {
            painter.image(
                texture.id(),
                rect.shrink(1.0),
                egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)),
                egui::Color32::WHITE,
            );
        } else {
            painter.text(
                rect.center(),
                egui::Align2::CENTER_CENTER,
                if self.map.loading {
                    "Computing biome map..."
                } else {
                    "No biome map yet"
                },
                egui::FontId::proportional(13.0),
                c_muted(),
            );
        }
        painter.rect_stroke(
            rect,
            egui::CornerRadius::same(4),
            egui::Stroke::new(1.0, c_border()),
            egui::StrokeKind::Inside,
        );
        if self.map.texture.is_some() {
            let center = rect.center();
            let cross = egui::Stroke::new(1.5, c_text());
            painter.line_segment(
                [
                    egui::pos2(center.x - 7.0, center.y),
                    egui::pos2(center.x + 7.0, center.y),
                ],
                cross,
            );
            painter.line_segment(
                [
                    egui::pos2(center.x, center.y - 7.0),
                    egui::pos2(center.x, center.y + 7.0),
                ],
                cross,
            );
        }
        if self.map_markers && self.map.texture_size[0] > 0 {
            let span_x = self.map.texture_size[0] as f64 * self.map.blocks_per_pixel;
            let span_z = self.map.texture_size[1] as f64 * self.map.blocks_per_pixel;
            for (x, z, _) in &self.map.markers {
                let fx = ((*x - self.map.center_world[0]) / span_x + 0.5) as f32;
                let fz = ((*z - self.map.center_world[1]) / span_z + 0.5) as f32;
                if !(0.0..=1.0).contains(&fx) || !(0.0..=1.0).contains(&fz) {
                    continue;
                }
                let pos = egui::pos2(
                    rect.left() + fx * rect.width(),
                    rect.top() + fz * rect.height(),
                );
                let r = 3.0;
                let diamond = vec![
                    pos + egui::vec2(0.0, -r),
                    pos + egui::vec2(r, 0.0),
                    pos + egui::vec2(0.0, r),
                    pos + egui::vec2(-r, 0.0),
                ];
                painter.add(egui::Shape::convex_polygon(
                    diamond,
                    egui::Color32::from_rgb(255, 214, 102),
                    egui::Stroke::new(1.0, egui::Color32::from_rgb(18, 18, 22)),
                ));
            }
        }
        if let Some(hover) = &self.hover
            && self.map.texture_size[0] > 0
        {
            let span_x = self.map.texture_size[0] as f64 * self.map.blocks_per_pixel;
            let span_z = self.map.texture_size[1] as f64 * self.map.blocks_per_pixel;
            let fx = ((hover.x as f64 + 0.5 - self.map.center_world[0]) / span_x + 0.5) as f32;
            let fz = ((hover.z as f64 + 0.5 - self.map.center_world[1]) / span_z + 0.5) as f32;
            let px = rect.left() + fx * rect.width();
            let py = rect.top() + fz * rect.height();
            if rect.contains(egui::pos2(px, py)) {
                painter.circle_filled(egui::pos2(px, py), 3.5, egui::Color32::WHITE);
            }
        }
        let _ = response;
        ui.add_space(6.0);
        if let Some(error) = &self.map.error {
            ui.colored_label(c_error(), error);
        }
        ui.label(
            egui::RichText::new(&self.map.note)
                .color(c_muted())
                .size(12.0),
        );
        if entry.is_some_and(|entry| entry.backend == "cubiomes") {
            let changed = check_box(ui, &mut self.map_relief, "Approximate relief shading")
                .on_hover_text(
                    "Shades Cubiomes biome colours by an approximate surface-height estimate. This is not block terrain and it omits caves, features and structures.",
                )
                .changed();
            let contours_changed = check_box(ui, &mut self.map_contours, "Contour lines")
                .on_hover_text(
                    "Darkens pixels where the approximate surface height crosses an 8-block step.",
                )
                .changed();
            let markers_changed = check_box(ui, &mut self.map_markers, "Structure markers")
                .on_hover_text("Draws gold diamonds at Cubiomes structure positions that fall inside the map area and pass the generator viability check.")
                .changed();
            if changed || contours_changed || markers_changed {
                self.refresh_map_key(ctx);
            }
        }
        let slime_changed = check_box(ui, &mut self.map_slime, "Slime chunk overlay")
            .on_hover_text(if self.edition == Edition::Bedrock {
                "Marks the fixed seed-independent Bedrock slime chunks in green. Bedrock does not mix the world seed into slime chunk placement."
            } else {
                "Marks Java slime chunks in green using the world seed and the Java slime chunk rule."
            })
            .changed();
        if slime_changed {
            self.refresh_map_key(ctx);
        }
        ui.add_space(4.0);
        let total: usize = self
            .map
            .legend
            .iter()
            .map(|(_, _, count)| *count)
            .sum::<usize>()
            .max(1);
        for (name, color, count) in &self.map.legend {
            ui.horizontal(|ui| {
                let (swatch, _) =
                    ui.allocate_exact_size(egui::vec2(12.0, 12.0), egui::Sense::hover());
                ui.painter().rect_filled(
                    swatch,
                    egui::CornerRadius::same(3),
                    egui::Color32::from_rgb(color[0], color[1], color[2]),
                );
                ui.label(egui::RichText::new(pretty(name)).size(12.5));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.label(
                        egui::RichText::new(format!(
                            "{:.1}%",
                            *count as f64 * 100.0 / total as f64
                        ))
                        .color(c_muted())
                        .size(12.0),
                    );
                });
            });
        }
    }

    pub(super) fn structures_panel(
        &mut self,
        ui: &mut egui::Ui,
        ctx: &egui::Context,
        find_mode: bool,
    ) {
        let entry = self.current_entry();
        let level = entry
            .map(|entry| entry.capability(Aspect::Structures))
            .unwrap_or(CapabilityLevel::Unsupported);
        ui.horizontal(|ui| {
            ui.label(
                egui::RichText::new("Capability")
                    .strong()
                    .size(11.5)
                    .color(c_muted()),
            );
            capability_chip(ui, "Structures", level);
        });
        if level == CapabilityLevel::Unsupported {
            unsupported_card(
                ui,
                if self.is_terrain_version() {
                    "Structures are Unsupported for this version in this build. Terrain generates without structures; structures are not placed or guessed."
                } else {
                    "Structures are not available for this selection."
                },
            );
            return;
        }
        if self.edition != Edition::Java {
            unsupported_card(ui, "Structure search uses Cubiomes on Java versions.");
            return;
        }
        let (available, inventory_note) = self.available_structures(entry);
        if available.is_empty() {
            unsupported_card(
                ui,
                inventory_note
                    .as_deref()
                    .unwrap_or("No structure finder entries are available for this selection."),
            );
            return;
        }
        let kind_ref = if find_mode {
            &mut self.find_kind
        } else {
            &mut self.struct_kind
        };
        if !available.contains(kind_ref) {
            *kind_ref = available[0];
        }
        ui.add_space(4.0);
        section_label(ui, "Search");
        ui.label(egui::RichText::new("Structure").color(c_muted()));
        egui::ComboBox::from_id_salt(if find_mode {
            "find-kind"
        } else {
            "structure-kind"
        })
        .selected_text(kind_ref.label())
        .width(190.0)
        .show_ui(ui, |ui| {
            for kind in &available {
                ui.selectable_value(kind_ref, *kind, kind.label());
            }
        });
        let structure_note = inventory_note.unwrap_or_else(|| {
            "This list only includes structure finder entries supported by this Java version."
                .to_string()
        });
        ui.label(
            egui::RichText::new(structure_note)
                .color(c_muted())
                .size(11.5),
        );
        if kind_ref.is_world_spawn() {
            ui.label(
                egui::RichText::new("World Spawn is the world spawn point, not a structure.")
                    .color(c_muted())
                    .size(11.0),
            );
        }
        let radius_ref = if find_mode {
            &mut self.find_radius
        } else {
            &mut self.struct_radius
        };
        ui.add_space(4.0);
        with_focus_ring(
            ui.add(egui::Slider::new(radius_ref, 256.0..=8192.0).text("radius")),
            RADIUS_SMALL,
        );
        let min_ref = if find_mode {
            &mut self.find_min_distance
        } else {
            &mut self.struct_min_distance
        };
        with_focus_ring(
            ui.add(egui::Slider::new(min_ref, 0.0..=8192.0).text("min distance")),
            RADIUS_SMALL,
        );
        let limit_ref = if find_mode {
            &mut self.find_limit
        } else {
            &mut self.struct_limit
        };
        with_focus_ring(
            ui.add(egui::Slider::new(limit_ref, 1..=200).text("max results")),
            RADIUS_SMALL,
        );
        let sort_ref = if find_mode {
            &mut self.find_sort
        } else {
            &mut self.struct_sort
        };
        ui.horizontal_wrapped(|ui| {
            ui.label(egui::RichText::new("Sort").color(c_muted()));
            segmented(ui, |ui| {
                for mode in [
                    SortMode::Nearest,
                    SortMode::Farthest,
                    SortMode::X,
                    SortMode::Z,
                ] {
                    if choice_button(ui, *sort_ref == mode, mode.label(), 0.0).clicked() {
                        *sort_ref = mode;
                    }
                }
            });
        });
        if find_mode {
            ui.label(
                egui::RichText::new("Finds the nearest matches around world origin (0, 0).")
                    .color(c_muted())
                    .size(12.0),
            );
        } else {
            ui.label(
                egui::RichText::new("Finds matches around the current camera focus.")
                    .color(c_muted())
                    .size(12.0),
            );
        }
        let button_label = if find_mode {
            "Find nearest to origin"
        } else {
            "Find near camera"
        };
        let clicked = primary_button(ui, button_label, !self.search_loading).clicked();
        if clicked {
            self.execute_structure_search(find_mode);
        }
        if self.search_loading {
            ui.horizontal(|ui| {
                ui.spinner();
                ui.label(
                    egui::RichText::new("Searching in background...")
                        .color(c_muted())
                        .size(12.0),
                );
            });
        }
        let error = if find_mode {
            &self.find_error
        } else {
            &self.struct_error
        };
        if let Some(error) = error {
            ui.add_space(4.0);
            ui.colored_label(c_error(), error);
        }
        let sort_mode = if find_mode {
            self.find_sort
        } else {
            self.struct_sort
        };
        let min_distance = if find_mode {
            self.find_min_distance
        } else {
            self.struct_min_distance
        };
        let rows = if find_mode {
            &mut self.find_results
        } else {
            &mut self.struct_results
        };
        rows.sort_by(|a, b| sort_mode.compare(a, b));
        let shown = rows
            .iter()
            .filter(|row| row.distance >= min_distance)
            .count();
        let total_rows = rows.len();
        let note = if find_mode {
            &self.find_note
        } else {
            &self.struct_note
        };
        if !note.is_empty() {
            ui.add_space(4.0);
            ui.label(egui::RichText::new(note).color(c_muted()).size(12.0));
        }
        if total_rows > 0 {
            ui.add_space(4.0);
            section_label(ui, "Results");
            ui.label(
                egui::RichText::new(format!(
                    "Showing {shown} of {total_rows} results · sorted by {}",
                    sort_mode.label()
                ))
                .color(c_muted())
                .size(11.5),
            );
        } else if !self.search_loading {
            ui.add_space(4.0);
            section_label(ui, "Results");
            card(ui, |ui| {
                hint(
                    ui,
                    if find_mode {
                        "No results yet. Pick a structure and press Find nearest to origin."
                    } else {
                        "No results yet. Pick a structure and press Find near camera."
                    },
                );
            });
        }
        let export_rows: Vec<StructureRow> = rows
            .iter()
            .filter(|row| row.distance >= min_distance)
            .cloned()
            .collect();
        let mut export_message = None;
        if !export_rows.is_empty() {
            ui.horizontal(|ui| {
                for format in ["CSV", "JSON"] {
                    if compact_button(ui, &format!("Export {format}"))
                        .on_hover_text(
                            "Save the visible structure list to the structures export folder.",
                        )
                        .clicked()
                    {
                        export_message = Some(
                            match export_structure_rows(
                                &export_rows,
                                self.seed_text.trim(),
                                &self.version_key,
                                self.dimension,
                                format,
                            ) {
                                Ok(path) => format!("Structure list saved: {}", path.display()),
                                Err(err) => format!("Structure export failed: {err}"),
                            },
                        );
                    }
                }
            });
        }
        if let Some(message) = &self.structure_export_message {
            ui.label(egui::RichText::new(message).color(c_muted()).size(11.5));
        }
        let mut jump: Option<StructureRow> = None;
        let mut pin: Option<StructureRow> = None;
        for (index, row) in rows
            .iter()
            .filter(|row| row.distance >= min_distance)
            .enumerate()
        {
            ui.add_space(3.0);
            card(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.label(
                        egui::RichText::new(format!("{}. {}", index + 1, row.kind.label()))
                            .strong()
                            .size(13.0),
                    );
                    ui.label(
                        egui::RichText::new(format!("{}, {}", row.x, row.z))
                            .color(c_muted())
                            .size(12.0),
                    );
                });
                ui.label(
                    egui::RichText::new(format!(
                        "{} blocks · {} · {}",
                        row.distance.round(),
                        row.status,
                        row.dimension.label()
                    ))
                    .color(c_muted())
                    .size(11.5),
                );
                ui.add_space(4.0);
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 6.0;
                    if compact_primary_button(ui, "Jump", 48.0)
                        .on_hover_text(
                            "Move the camera to this position and switch to its dimension.",
                        )
                        .clicked()
                    {
                        jump = Some(row.clone());
                    }
                    if compact_button(ui, "Waypoint")
                        .on_hover_text("Save this structure as a labelled waypoint.")
                        .clicked()
                    {
                        pin = Some(row.clone());
                    }
                });
            });
        }
        if let Some(row) = pin {
            let y = self.focus_block()[1].floor() as i64;
            let spot = self.spot_from_location(
                format!("{} ({}, {})", row.kind.label(), row.x, row.z),
                row.dimension,
                row.x,
                y,
                row.z,
            );
            self.pins.push(spot);
            self.write_saved_spots();
        }
        if let Some(row) = jump {
            self.jump_to_structure(
                row.dimension,
                row.x as f64 + 0.5,
                row.z as f64 + 0.5,
                row.y,
                ctx,
            );
        }
        if let Some(message) = export_message {
            self.structure_export_message = Some(message);
        }
        if find_mode {
            self.seed_range_section(ui, ctx);
        }
    }

    fn seed_range_section(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        ui.add_space(10.0);
        section_label(ui, "Seed range");
        ui.label(
            egui::RichText::new(format!(
                "Search every seed in a range for the nearest {} near origin on {} threads. Cubiomes Java versions only.",
                self.find_kind.label(),
                ui_seed_search_threads()
            ))
            .color(c_muted())
            .size(11.5),
        );
        ui.horizontal_wrapped(|ui| {
            ui.label(egui::RichText::new("Start seed").color(c_muted()));
            text_field(ui, &mut self.seed_search_start, 120.0, "0");
            ui.label(egui::RichText::new("Count").color(c_muted()));
            with_focus_ring(
                ui.add(
                    egui::DragValue::new(&mut self.seed_search_count)
                        .range(1..=100_000)
                        .speed(1.0),
                ),
                RADIUS_SMALL,
            );
        });
        check_box(ui, &mut self.seed_search_ordered, "Seed order")
            .on_hover_text("Show matches in seed order instead of completion order.");
        if self.seed_search_running {
            ui.add_space(4.0);
            let (done, total) = self.seed_search_progress;
            ui.horizontal(|ui| {
                ui.spinner();
                ui.label(
                    egui::RichText::new(format!("Searched {done}/{total} seeds"))
                        .color(c_muted())
                        .size(12.0),
                );
                if secondary_button(ui, "Cancel").clicked() {
                    self.cancel_seed_search();
                }
            });
            let fraction = if total > 0 {
                done as f32 / total as f32
            } else {
                0.0
            };
            progress_bar(ui, fraction, 0.0, 6.0, true);
        } else {
            ui.add_space(4.0);
            if primary_button(ui, "Search seed range", true).clicked() {
                self.execute_seed_search();
            }
        }
        if !self.seed_search_note.is_empty() {
            ui.add_space(4.0);
            ui.label(
                egui::RichText::new(&self.seed_search_note)
                    .color(c_muted())
                    .size(12.0),
            );
        }
        if let Some(error) = &self.seed_search_error {
            ui.colored_label(c_error(), error);
        }
        if self.seed_search_rows.is_empty() {
            if !self.seed_search_running && self.seed_search_note.is_empty() {
                card(ui, |ui| {
                    hint(
                        ui,
                        "No seed matches yet. Set a start seed and count, then press Search seed range.",
                    );
                });
            }
            return;
        }
        ui.add_space(4.0);
        section_label(ui, "Seed matches");
        let mut jump = None;
        for (index, row) in self.seed_search_rows.iter().enumerate() {
            ui.add_space(3.0);
            card(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.label(
                        egui::RichText::new(format!("{}. seed {}", index + 1, row.seed))
                            .strong()
                            .size(13.0),
                    );
                    ui.label(
                        egui::RichText::new(format!("{}, {}", row.x, row.z))
                            .color(c_muted())
                            .size(12.0),
                    );
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if compact_primary_button(ui, "Jump", 50.0)
                            .on_hover_text(
                                "Move the camera to this position and switch to its dimension.",
                            )
                            .clicked()
                        {
                            jump = Some(*row);
                        }
                    });
                });
                ui.label(
                    egui::RichText::new(format!(
                        "{} blocks · {} · {}",
                        row.distance.round(),
                        row.status,
                        row.dimension.label()
                    ))
                    .color(c_muted())
                    .size(11.5),
                );
            });
        }
        if let Some(row) = jump {
            self.jump_to_structure(
                row.dimension,
                row.x as f64 + 0.5,
                row.z as f64 + 0.5,
                None,
                ctx,
            );
        }
    }

    pub(super) fn seed_hunt_panel(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        let entry = self.current_entry();
        if self.edition != Edition::Java {
            unsupported_card(
                ui,
                "Seed hunting and the famous seed catalogue are Java only. Bedrock is deferred and not offered.",
            );
            return;
        }
        let level = entry
            .map(|entry| entry.capability(Aspect::Structures))
            .unwrap_or(CapabilityLevel::Unsupported);
        ui.horizontal(|ui| {
            ui.label(
                egui::RichText::new("Capability")
                    .strong()
                    .size(11.5)
                    .color(c_muted()),
            );
            capability_chip(ui, "Structures", level);
        });
        if level == CapabilityLevel::Unsupported {
            unsupported_card(
                ui,
                "Structures are Unsupported for this version in this build. Seed hunting needs a version with structure data.",
            );
            return;
        }
        if let Some((entry_index, place_index)) = self.famous_active
            && let (Some(seed), Some(place)) = (
                famous::FAMOUS_SEEDS.get(entry_index),
                famous::FAMOUS_SEEDS
                    .get(entry_index)
                    .and_then(|seed| seed.places.get(place_index)),
            )
        {
            card(ui, |ui| {
                ui.label(
                    egui::RichText::new(format!("Famous seed · {}", seed.name))
                        .strong()
                        .size(12.5),
                );
                ui.label(
                    egui::RichText::new(format!(
                        "Seed {} · famous for {} · driven version {}",
                        seed.seed, seed.famous_version, seed.version_label
                    ))
                    .color(c_muted())
                    .size(11.5),
                );
                ui.label(
                    egui::RichText::new(seed.version_note)
                        .color(c_muted())
                        .size(11.5),
                );
                ui.label(
                    egui::RichText::new(format!(
                        "Place: {} · {} · X {:.0} Z {:.0}",
                        place.name,
                        place.dimension.label(),
                        place.x,
                        place.z
                    ))
                    .color(c_muted())
                    .size(11.5),
                );
            });
            ui.add_space(4.0);
        }
        let (available, inventory_note) = self.available_structures(entry);
        let offered: Vec<StructureKind> = available
            .into_iter()
            .filter(|kind| !kind.is_world_spawn())
            .collect();
        if offered.is_empty() {
            unsupported_card(
                ui,
                inventory_note
                    .as_deref()
                    .unwrap_or("No structure types are available for this selection."),
            );
            return;
        }
        if !offered.contains(&self.hunt_kind) {
            self.hunt_kind = offered[0];
        }
        section_label(ui, "Hunt structures");
        ui.label(
            egui::RichText::new("Pick a structure type from the current version, a seed and a radius. The search runs on a worker thread while the viewer stays usable; results are listed newest search first and each row jumps like Spots and Nearby.")
                .color(c_muted())
                .size(11.5),
        );
        ui.add_space(4.0);
        ui.label(egui::RichText::new("Structure").color(c_muted()));
        egui::ComboBox::from_id_salt("hunt-kind")
            .selected_text(self.hunt_kind.label())
            .width(190.0)
            .show_ui(ui, |ui| {
                for kind in &offered {
                    ui.selectable_value(&mut self.hunt_kind, *kind, kind.label());
                }
            });
        let version_id = entry.map(|entry| entry.id).unwrap_or("?");
        let backend_is_jar = entry.is_some_and(|entry| entry.backend == "chunker-worldgen");
        let source_note = if backend_is_jar {
            format!(
                "Java {version_id}: the offered types come from the official jar structure data for this version. Found starts use those jar placement rules through the chunker generator and are labelled jar structure start, not Cubiomes biome guesses."
            )
        } else {
            format!(
                "Java {version_id}: no jar placement list is used here. The offered types and found positions come from Cubiomes generation tables; results are biome-viable approximations, not jar-confirmed starts."
            )
        };
        ui.label(egui::RichText::new(source_note).color(c_muted()).size(11.0));
        ui.add_space(4.0);
        ui.label(egui::RichText::new("Seed").color(c_muted()));
        ui.horizontal(|ui| {
            text_field(ui, &mut self.hunt_seed, 150.0, "Seed value or text");
            if compact_button(ui, "Use current").clicked() {
                self.hunt_seed = self.seed_text.trim().to_string();
            }
        });
        with_focus_ring(
            ui.add(egui::Slider::new(&mut self.hunt_radius, 256.0..=8192.0).text("radius")),
            RADIUS_SMALL,
        );
        let can_hunt = !self.hunt_running && !self.hunt_seed.trim().is_empty();
        if primary_button(ui, "Search seed", can_hunt)
            .on_hover_text(
                "Search the selected structure around world origin on a background worker thread.",
            )
            .clicked()
        {
            self.execute_hunt_search();
        }
        if self.hunt_running {
            ui.horizontal(|ui| {
                ui.spinner();
                ui.label(
                    egui::RichText::new("Searching in background...")
                        .color(c_muted())
                        .size(12.0),
                );
            });
        }
        if let Some(error) = &self.hunt_error {
            ui.add_space(4.0);
            ui.colored_label(c_error(), error);
        }
        if !self.hunt_note.is_empty() {
            ui.add_space(4.0);
            ui.label(
                egui::RichText::new(&self.hunt_note)
                    .color(c_muted())
                    .size(12.0),
            );
        }
        if !self.hunt_history.is_empty() {
            ui.add_space(4.0);
            section_label(ui, "Searches and results");
            let mut clear = false;
            if compact_button(ui, "Clear history").clicked() {
                clear = true;
            }
            if clear {
                self.hunt_history.clear();
                self.hunt_note.clear();
            }
        }
        if !self.hunt_history.is_empty() {
            let mut jump = None;
            for result in &self.hunt_history {
                ui.add_space(4.0);
                ui.label(
                    egui::RichText::new(format!(
                        "Search #{} · seed {} · {} · {} · {:.0} ms · radius {:.0}",
                        result.id,
                        result.seed,
                        result.kind.label(),
                        result.version_label,
                        result.elapsed_ms,
                        result.radius
                    ))
                    .strong()
                    .size(11.5),
                );
                if result.rows.is_empty() {
                    card(ui, |ui| {
                        hint(
                            ui,
                            "No matches inside that radius for this seed and structure.",
                        );
                    });
                    continue;
                }
                for (index, row) in result.rows.iter().enumerate() {
                    ui.add_space(3.0);
                    card(ui, |ui| {
                        ui.horizontal(|ui| {
                            ui.label(
                                egui::RichText::new(format!("{}. {}", index + 1, row.kind.label()))
                                    .strong()
                                    .size(12.5),
                            );
                            ui.label(
                                egui::RichText::new(format!("X {} Z {}", row.x, row.z))
                                    .color(c_muted())
                                    .size(11.5),
                            );
                        });
                        ui.label(
                            egui::RichText::new(format!(
                                "{} blocks from origin · Java {} · {} · {}",
                                row.distance.round(),
                                result.version_id,
                                row.dimension.label(),
                                row.status
                            ))
                            .color(c_muted())
                            .size(11.5),
                        );
                        ui.add_space(4.0);
                        if compact_primary_button(ui, "Jump", 48.0)
                            .on_hover_text(
                                "Move the camera to this position and switch to its dimension.",
                            )
                            .clicked()
                        {
                            jump = Some(row.clone());
                        }
                    });
                }
            }
            if let Some(row) = jump {
                self.jump_to_structure(
                    row.dimension,
                    row.x as f64 + 0.5,
                    row.z as f64 + 0.5,
                    None,
                    ctx,
                );
            }
        } else if !self.hunt_running {
            ui.add_space(4.0);
            card(ui, |ui| {
                hint(
                    ui,
                    "No searches yet. Pick a structure type, seed and radius, then press Search seed. The viewer stays usable while the worker runs.",
                );
            });
        }
        ui.add_space(10.0);
        section_label(ui, "Famous Java seeds");
        ui.label(
            egui::RichText::new("Built-in catalogue of real Java seeds. Each jump switches to the version the entry drives and shows what is approximate there.")
                .color(c_muted())
                .size(11.5),
        );
        let mut famous_jump = None;
        for (entry_index, seed) in famous::FAMOUS_SEEDS.iter().enumerate() {
            ui.add_space(4.0);
            card(ui, |ui| {
                ui.label(egui::RichText::new(seed.name).strong().size(12.5));
                ui.label(
                    egui::RichText::new(format!(
                        "Java seed {} · famous for {}",
                        seed.seed, seed.famous_version
                    ))
                    .color(c_muted())
                    .size(11.5),
                );
                ui.label(
                    egui::RichText::new(format!("Driven version: {}", seed.version_label))
                        .color(c_muted())
                        .size(11.5),
                );
                ui.label(
                    egui::RichText::new(seed.version_note)
                        .color(c_muted())
                        .size(11.5),
                );
                ui.label(egui::RichText::new(seed.note).color(c_muted()).size(11.5));
                ui.label(
                    egui::RichText::new(seed.approximate)
                        .color(c_muted())
                        .size(11.0),
                );
                ui.add_space(4.0);
                ui.horizontal_wrapped(|ui| {
                    for (place_index, place) in seed.places.iter().enumerate() {
                        if compact_primary_button(ui, &format!("Jump to {}", place.name), 86.0)
                            .on_hover_text(format!(
                                "Switch to {} and jump to X {:.0} Z {:.0} in {}.",
                                seed.version_label,
                                place.x,
                                place.z,
                                place.dimension.label()
                            ))
                            .clicked()
                        {
                            famous_jump = Some((entry_index, place_index));
                        }
                    }
                });
            });
        }
        if let Some((entry_index, place_index)) = famous_jump {
            self.jump_to_famous(entry_index, place_index, ctx);
        }
    }

    pub(super) fn compare_panel(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        let entry = self.current_entry();
        let level = entry
            .map(|entry| entry.capability(Aspect::Structures))
            .unwrap_or(CapabilityLevel::Unsupported);
        ui.horizontal(|ui| {
            ui.label(
                egui::RichText::new("Capability")
                    .strong()
                    .size(11.5)
                    .color(c_muted()),
            );
            capability_chip(ui, "Structures", level);
        });
        if level == CapabilityLevel::Unsupported {
            unsupported_card(
                ui,
                if self.is_terrain_version() {
                    "Structures are Unsupported for this version in this build. Terrain generates without structures; structures are not placed or guessed."
                } else {
                    "Structures are not available for this selection."
                },
            );
            return;
        }
        if self.edition != Edition::Java {
            unsupported_card(ui, "Seed comparison uses Cubiomes on Java versions.");
            return;
        }
        let (available, inventory_note) = self.available_structures(entry);
        if available.is_empty() {
            unsupported_card(
                ui,
                inventory_note
                    .as_deref()
                    .unwrap_or("No structure finder entries are available for this selection."),
            );
            return;
        }
        if let Some(note) = &inventory_note {
            ui.label(egui::RichText::new(note).color(c_muted()).size(11.0));
        }
        if !available.contains(&self.compare_kind) {
            self.compare_kind = available[0];
        }
        ui.label(
            egui::RichText::new("Search the same structure around 0,0 for two seeds and compare the results side by side.")
                .color(c_muted())
                .size(12.0),
        );
        ui.add_space(4.0);
        section_label(ui, "Seeds");
        let current_seed = self.seed_text.trim().to_string();
        ui.label(egui::RichText::new("Seed A").color(c_muted()));
        ui.horizontal(|ui| {
            text_field(ui, &mut self.compare_seed_a, 140.0, "First seed");
            if compact_button(ui, "Use current").clicked() {
                self.compare_seed_a = current_seed.clone();
            }
        });
        ui.label(egui::RichText::new("Seed B").color(c_muted()));
        ui.horizontal(|ui| {
            text_field(ui, &mut self.compare_seed_b, 140.0, "Second seed");
            if compact_button(ui, "Use current").clicked() {
                self.compare_seed_b = current_seed.clone();
            }
        });
        ui.add_space(4.0);
        section_label(ui, "Filters");
        ui.label(egui::RichText::new("Structure").color(c_muted()));
        egui::ComboBox::from_id_salt("compare-kind")
            .selected_text(self.compare_kind.label())
            .width(190.0)
            .show_ui(ui, |ui| {
                for kind in &available {
                    ui.selectable_value(&mut self.compare_kind, *kind, kind.label());
                }
            });
        ui.add_space(4.0);
        with_focus_ring(
            ui.add(egui::Slider::new(&mut self.compare_radius, 256.0..=8192.0).text("radius")),
            RADIUS_SMALL,
        );
        with_focus_ring(
            ui.add(egui::Slider::new(&mut self.compare_limit, 1..=50).text("max results")),
            RADIUS_SMALL,
        );
        let can_compare = !self.compare_loading
            && !self.compare_seed_a.trim().is_empty()
            && !self.compare_seed_b.trim().is_empty();
        if primary_button(ui, "Compare seeds", can_compare)
            .on_hover_text(
                "Run the same structure search for both seeds around world origin (0, 0).",
            )
            .clicked()
        {
            self.execute_compare();
        }
        ui.horizontal(|ui| {
            if secondary_button_enabled(
                ui,
                "Swap sides",
                !self.compare_loading && (self.compare_a.is_some() || self.compare_b.is_some()),
            )
            .clicked()
            {
                std::mem::swap(&mut self.compare_seed_a, &mut self.compare_seed_b);
                std::mem::swap(&mut self.compare_a, &mut self.compare_b);
            }
            if secondary_button_enabled(
                ui,
                "Clear",
                !self.compare_loading
                    && (self.compare_a.is_some()
                        || self.compare_b.is_some()
                        || !self.compare_seed_a.is_empty()
                        || !self.compare_seed_b.is_empty()),
            )
            .clicked()
            {
                self.compare_a = None;
                self.compare_b = None;
                self.compare_note.clear();
            }
        });
        if self.compare_loading {
            ui.horizontal(|ui| {
                ui.add(egui::Spinner::new().size(15.0).color(c_accent()));
                ui.label(
                    egui::RichText::new("Comparing both seeds in background...")
                        .color(c_muted())
                        .size(12.0),
                );
            });
        }
        if !self.compare_note.is_empty() {
            ui.label(
                egui::RichText::new(&self.compare_note)
                    .color(c_muted())
                    .size(11.5),
            );
        }
        if self.compare_loading || (self.compare_a.is_none() && self.compare_b.is_none()) {
            return;
        }
        let result_a = self.compare_a.clone();
        let result_b = self.compare_b.clone();
        let seed_a_label = self.compare_seed_a.trim().to_string();
        let seed_b_label = self.compare_seed_b.trim().to_string();
        let sorted =
            |result: &Option<Result<Vec<StructureRow>, String>>| -> Option<Vec<StructureRow>> {
                let rows = result.as_ref()?.as_ref().ok()?;
                let mut rows = rows.clone();
                rows.sort_by(|a, b| SortMode::Nearest.compare(a, b));
                Some(rows)
            };
        let rows_a = sorted(&result_a);
        let rows_b = sorted(&result_b);
        let mut jump: Option<(Dimension, i64, i64)> = None;
        ui.add_space(6.0);
        egui::Grid::new("compare-grid")
            .num_columns(3)
            .striped(true)
            .show(ui, |ui| {
                ui.label(egui::RichText::new("").strong());
                ui.label(
                    egui::RichText::new(format!("A · {seed_a_label}"))
                        .strong()
                        .size(12.0),
                );
                ui.label(
                    egui::RichText::new(format!("B · {seed_b_label}"))
                        .strong()
                        .size(12.0),
                );
                ui.end_row();
                ui.label(egui::RichText::new("Results").color(c_muted()).size(11.5));
                ui.label(
                    egui::RichText::new(compare_summary(&result_a))
                        .color(if matches!(result_a, Some(Err(_))) {
                            c_error()
                        } else {
                            c_text()
                        })
                        .size(11.5),
                );
                ui.label(
                    egui::RichText::new(compare_summary(&result_b))
                        .color(if matches!(result_b, Some(Err(_))) {
                            c_error()
                        } else {
                            c_text()
                        })
                        .size(11.5),
                );
                ui.end_row();
                let max_rows = rows_a
                    .as_ref()
                    .map(Vec::len)
                    .unwrap_or(0)
                    .max(rows_b.as_ref().map(Vec::len).unwrap_or(0));
                for index in 0..max_rows {
                    ui.label(
                        egui::RichText::new(format!("{}", index + 1))
                            .color(c_muted())
                            .size(11.0),
                    );
                    for rows in [rows_a.as_ref(), rows_b.as_ref()] {
                        if let Some(row) = rows.and_then(|rows| rows.get(index)) {
                            ui.horizontal(|ui| {
                                ui.label(
                                    egui::RichText::new(format!(
                                        "{}, {} · {:.0}b",
                                        row.x, row.z, row.distance
                                    ))
                                    .size(11.0),
                                );
                                if compact_button(ui, "Go").clicked() {
                                    jump = Some((row.dimension, row.x, row.z));
                                }
                            });
                        } else {
                            ui.label(egui::RichText::new("—").color(c_muted()).size(11.0));
                        }
                    }
                    ui.end_row();
                }
            });
        if let Some((dimension, x, z)) = jump {
            self.jump_to_structure(dimension, x as f64 + 0.5, z as f64 + 0.5, None, ctx);
        }
    }
}
