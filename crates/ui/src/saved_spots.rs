use super::*;

impl McseedrApp {
    pub(super) fn spots_path() -> PathBuf {
        default_cache_dir().join("spots.json")
    }

    pub(super) fn default_spots() -> Vec<Pin> {
        let spot = |name: &str, x: f64, y: f64, z: f64, time: f32, underground: bool| Pin {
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
            spot("Fire", 2073.0, 65.0, -2045.0, 0.25, false),
            spot("Taiga Lake", 2056.0, 65.0, -2041.0, 0.5, false),
            spot("Desert Village", 35.0, 66.0, 159.0, 0.5, false),
            spot("Stronghold Portal Room", 825.0, -48.0, -1714.0, 0.5, true),
        ]
    }

    pub(super) fn write_saved_spots(&self) {
        let path = Self::spots_path();
        if let Some(dir) = path.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        if let Ok(text) = serde_json::to_string_pretty(&self.pins) {
            let _ = std::fs::write(path, text);
        }
    }

    pub(super) fn save_current_spot(&mut self) {
        let name = if self.pin_name.trim().is_empty() {
            format!("Spot {}", self.pins.len() + 1)
        } else {
            self.pin_name.trim().to_string()
        };
        self.pin_name.clear();
        let pose = self.rig.goal();
        let mode = self.rig.mode();
        let (yaw, pitch) = Pin::stored_angles(mode, pose.yaw, pose.pitch);
        self.pins.push(Pin {
            name,
            seed: self.seed_text.trim().to_string(),
            version: self.version_key.clone(),
            dimension: self.dimension,
            x: pose.at[0],
            y: pose.at[1] - Pin::eye_height(mode),
            z: pose.at[2],
            yaw,
            pitch,
            distance: pose.away,
            fov: self.rig.fov,
            time_of_day: self.time_of_day,
            underground: self.view_mode == ViewMode::Underground,
            camera_mode: mode,
        });
        self.pin_message = "Spot saved".to_string();
        self.write_saved_spots();
    }

    pub(super) fn jump_to_spot(&mut self, spot: Pin, ctx: &egui::Context) {
        if !spot.seed.eq_ignore_ascii_case(self.seed_text.trim())
            || !spot.version.eq_ignore_ascii_case(&self.version_key)
        {
            self.pin_message = format!(
                "{} belongs to seed {} {} and does not belong to the current world {} {}",
                spot.name,
                spot.seed,
                spot.version,
                self.seed_text.trim(),
                self.version_key
            );
            return;
        }
        self.pin_message.clear();
        let dimension_changed = self.dimension != spot.dimension;
        self.dimension = spot.dimension;
        if dimension_changed && self.is_terrain_version() {
            self.apply_world_change(ctx, false);
        }
        self.rig.fov = spot.fov.clamp(30.0, 100.0);
        self.time_of_day = spot.time_of_day;
        self.time_cycle = false;
        self.view_mode = if spot.underground {
            ViewMode::Underground
        } else {
            ViewMode::Surface
        };
        self.applied_cut = spot.underground.then(|| spot.y.round() as i32);
        self.rig.place(spot.camera_mode, spot.pose());
        self.pending_auto_y = false;
        self.refresh_map_key(ctx);
        ctx.request_repaint();
    }

    pub(super) fn pins_panel(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        ui.label(
            egui::RichText::new(
                "Save camera position, view direction, field of view and time of day.",
            )
            .color(c_muted())
            .size(12.0),
        );
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            let field_w = (ui.available_width() - 150.0).clamp(90.0, 140.0);
            text_field(ui, &mut self.pin_name, field_w, "Spot name");
            if primary_button(ui, "Save spot", true).clicked() {
                self.save_current_spot();
            }
        });
        ui.label(
            egui::RichText::new(
                "Shortcut F4 saves the camera as a spot. File: spots.json in the app data folder.",
            )
            .color(c_muted())
            .size(11.5),
        );
        if !self.pin_message.is_empty() {
            ui.add_space(4.0);
            ui.colored_label(c_text(), &self.pin_message);
        }
        if let Some(progress) = self.spot_export_progress() {
            ui.add_space(4.0);
            ui.label(egui::RichText::new(progress).color(c_text()).size(11.5));
            ui.add(
                egui::ProgressBar::new(0.5)
                    .animate(true)
                    .desired_width(180.0),
            );
        }
        if !self.export_photo_message.is_empty() {
            ui.label(
                egui::RichText::new(&self.export_photo_message)
                    .color(c_text())
                    .size(11.5),
            );
        }
        ui.add_space(6.0);
        if self.pins.is_empty() {
            card(ui, |ui| {
                ui.label(egui::RichText::new("No saved spots yet.").color(c_muted()));
            });
            return;
        }
        let mut remove: Option<usize> = None;
        let mut go: Option<Pin> = None;
        let mut rename_commit: Option<usize> = None;
        let mut changes = false;
        for (index, pin) in self.pins.clone().iter().enumerate() {
            ui.add_space(4.0);
            card(ui, |ui| {
                if self.pin_rename_index == Some(index) {
                    ui.horizontal(|ui| {
                        text_field(ui, &mut self.pin_rename_text, 120.0, "New name");
                        if compact_primary_button(ui, "OK", 38.0).clicked() {
                            rename_commit = Some(index);
                        }
                    });
                } else {
                    ui.add(
                        egui::Label::new(egui::RichText::new(&pin.name).strong().size(13.0))
                            .truncate(),
                    );
                }
                ui.add_space(3.0);
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 6.0;
                    if compact_primary_button(ui, "Jump", 48.0)
                        .on_hover_text("Move the camera to this saved spot exactly as saved.")
                        .clicked()
                    {
                        go = Some(pin.clone());
                    }
                    if compact_button(ui, "Rename").clicked() {
                        self.pin_rename_index = Some(index);
                        self.pin_rename_text = pin.name.clone();
                    }
                    if compact_button(ui, "Delete").clicked() {
                        remove = Some(index);
                    }
                });
                ui.label(
                    egui::RichText::new(format!(
                        "{} {} · {} · {:.1} / {:.1} / {:.1} · time {:.2} · {} · FOV {:.0}",
                        pin.seed,
                        pin.version,
                        pin.dimension.label(),
                        pin.x,
                        pin.y,
                        pin.z,
                        pin.time_of_day,
                        pin.camera_mode.label(),
                        pin.fov
                    ))
                    .color(c_muted())
                    .size(11.5),
                );
            });
        }
        if let Some(index) = rename_commit
            && let Some(pin) = self.pins.get_mut(index)
            && !self.pin_rename_text.trim().is_empty()
        {
            pin.name = self.pin_rename_text.trim().to_string();
            self.pin_rename_index = None;
            changes = true;
        }
        if let Some(index) = remove {
            self.pins.remove(index);
            self.pin_rename_index = None;
            changes = true;
        }
        if changes {
            self.write_saved_spots();
        }
        if let Some(spot) = go {
            self.jump_to_spot(spot, ctx);
        }
        ui.add_space(8.0);
        section_label(ui, "Wallpaper export");
        ui.label(
            egui::RichText::new("Render the chosen spot to a PNG with 2x supersampling. Output goes to the exported screenshots folder.")
                .color(c_muted())
                .size(11.5),
        );
        ui.add_space(4.0);
        let spot_label = self
            .pins
            .get(self.export_spot_index)
            .map(|pin| pin.name.clone())
            .unwrap_or_else(|| "No spot".to_string());
        egui::ComboBox::from_id_salt("spot-export-pick")
            .selected_text(spot_label)
            .width((ui.available_width() - 8.0).clamp(120.0, 240.0))
            .show_ui(ui, |ui| {
                for (index, pin) in self.pins.iter().enumerate() {
                    ui.selectable_value(&mut self.export_spot_index, index, &pin.name);
                }
            });
        ui.add_space(4.0);
        let size_label = {
            let (w, h) = PHOTO_SIZES[self.export_res_index.min(PHOTO_SIZES.len() - 1)];
            format!("{w} x {h}")
        };
        egui::ComboBox::from_id_salt("spot-export-size")
            .selected_text(size_label)
            .width((ui.available_width() - 8.0).clamp(120.0, 240.0))
            .show_ui(ui, |ui| {
                for (index, (w, h)) in PHOTO_SIZES.iter().enumerate() {
                    ui.selectable_value(&mut self.export_res_index, index, format!("{w} x {h}"));
                }
            });
        ui.add_space(4.0);
        let busy = self.photo.is_some();
        if secondary_button_enabled(ui, "Export spot PNG", !busy && !self.pins.is_empty()).clicked()
        {
            self.start_spot_export(ctx);
        }
        if let Some(progress) = self.spot_export_progress() {
            ui.label(egui::RichText::new(progress).color(c_text()).size(11.5));
            ui.add(
                egui::ProgressBar::new(0.5)
                    .animate(true)
                    .desired_width(180.0),
            );
        }
        if !self.export_photo_message.is_empty() {
            ui.label(
                egui::RichText::new(&self.export_photo_message)
                    .color(c_muted())
                    .size(11.5),
            );
        }
    }

    pub(super) fn poll_nearby_scan(&mut self) {
        let Some(rx) = &self.nearby_rx else {
            return;
        };
        match rx.try_recv() {
            Ok(Ok((biome, rows, kinds))) => {
                self.nearby_biome = biome;
                self.nearby_rows = rows;
                self.nearby_note = if self.nearby_rows.is_empty() {
                    format!("Not found within 2048 blocks for {kinds} structure types.")
                } else {
                    format!(
                        "{} structure(s) found within 2048 blocks.",
                        self.nearby_rows.len()
                    )
                };
                self.nearby_loading = false;
                self.nearby_rx = None;
            }
            Ok(Err(message)) => {
                self.nearby_biome = "Not available".to_string();
                self.nearby_note = message;
                self.nearby_loading = false;
                self.nearby_rx = None;
            }
            Err(mpsc::TryRecvError::Empty) => {}
            Err(mpsc::TryRecvError::Disconnected) => {
                self.nearby_note = "Scan stopped before it finished".to_string();
                self.nearby_loading = false;
                self.nearby_rx = None;
            }
        }
    }

    pub(super) fn start_nearby_scan(&mut self) {
        if self.nearby_loading {
            return;
        }
        let seed = match Seed::parse(Edition::Java, self.seed_text.trim()) {
            Ok(seed) => seed,
            Err(err) => {
                self.nearby_note = format!("Seed error: {err}");
                return;
            }
        };
        let Some(version) = self.current_entry() else {
            self.nearby_note = "No version selected".to_string();
            return;
        };
        let (mut kinds, _) = self.available_structures(Some(version));
        if kinds.is_empty() {
            kinds = supported_structures(version);
        }
        let kinds: Vec<StructureKind> = kinds
            .into_iter()
            .filter(|kind| !kind.is_world_spawn() && kind.non_structure_note().is_none())
            .collect();
        let count = kinds.len();
        let focus = self.focus_block();
        let center = [focus[0], focus[2]];
        let sample_y = (focus[1].round() as i32).clamp(-64, 320);
        let dimension = self.dimension;
        self.nearby_loading = true;
        self.nearby_biome = "Pending".to_string();
        self.nearby_rows.clear();
        self.nearby_note = format!("Scanning {count} structure types...");
        let (tx, rx) = mpsc::channel();
        self.nearby_rx = Some(rx);
        std::thread::spawn(move || {
            let result: NearbyResult = {
                let biome = CubiomesGenerator::new(version, dimension, seed, GenFlags::NONE)
                    .ok()
                    .and_then(|generator| {
                        generator
                            .biome_at(
                                4,
                                center[0].floor() as i32,
                                sample_y,
                                center[1].floor() as i32,
                            )
                            .ok()
                    })
                    .map(|biome| biome_name(version, biome))
                    .unwrap_or_else(|| "Not available".to_string());
                let mut rows = Vec::new();
                for kind in kinds {
                    if let Ok((_, mut found)) =
                        search_structures(version, seed, kind, center, 2048.0, 0.0, 8)
                    {
                        rows.append(&mut found);
                    }
                }
                rows.sort_by(|a, b| {
                    a.distance
                        .partial_cmp(&b.distance)
                        .unwrap_or(std::cmp::Ordering::Equal)
                });
                rows.truncate(64);
                Ok((biome, rows, count))
            };
            let _ = tx.send(result);
        });
    }

    pub(super) fn nearby_panel(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        self.poll_nearby_scan();
        ui.label(
            egui::RichText::new("Biome and structures near the camera from jar and Cubiomes data.")
                .color(c_muted())
                .size(12.0),
        );
        ui.add_space(4.0);
        if compact_primary_button(ui, "Scan nearby", 110.0).clicked() && !self.nearby_loading {
            self.start_nearby_scan();
        }
        ui.add_space(4.0);
        ui.label(
            egui::RichText::new(if self.nearby_loading {
                format!("Biome: {} · {}", self.nearby_biome, self.nearby_note)
            } else if self.nearby_biome.is_empty() {
                "Biome: not scanned yet".to_string()
            } else {
                format!("Biome: {}", self.nearby_biome)
            })
            .strong()
            .size(12.5),
        );
        if !self.nearby_note.is_empty() && !self.nearby_loading {
            ui.label(
                egui::RichText::new(&self.nearby_note)
                    .color(c_muted())
                    .size(11.5),
            );
        }
        let mut go: Option<StructureRow> = None;
        for row in self.nearby_rows.clone().iter() {
            ui.add_space(4.0);
            card(ui, |ui| {
                ui.label(
                    egui::RichText::new(format!(
                        "{} · {:.0} blocks",
                        row.kind.label(),
                        row.distance
                    ))
                    .strong()
                    .size(12.5),
                );
                ui.label(
                    egui::RichText::new(format!(
                        "X {} Y {} Z {} · {}",
                        row.x,
                        row.y
                            .map(|v| v.to_string())
                            .unwrap_or_else(|| "pending".to_string()),
                        row.z,
                        row.status
                    ))
                    .color(c_muted())
                    .size(11.5),
                );
                if compact_primary_button(ui, "Jump", 48.0).clicked() {
                    go = Some(row.clone());
                }
            });
        }
        if let Some(row) = go {
            self.jump_to_structure(
                row.dimension,
                row.x as f64 + 0.5,
                row.z as f64 + 0.5,
                row.y,
                ctx,
            );
        }
    }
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

pub(super) fn load_saved_spots() -> Vec<Pin> {
    let path = McseedrApp::spots_path();
    if let Ok(text) = std::fs::read_to_string(&path)
        && let Ok(spots) = serde_json::from_str::<Vec<Pin>>(&text)
    {
        return spots;
    }
    let defaults = McseedrApp::default_spots();
    if let Some(dir) = path.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    if let Ok(text) = serde_json::to_string_pretty(&defaults) {
        let _ = std::fs::write(path, text);
    }
    defaults
}
