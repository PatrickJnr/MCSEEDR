use super::*;

impl McseedrApp {
    pub(super) fn spot_from_location(
        &self,
        name: String,
        dimension: Dimension,
        x: i64,
        y: i64,
        z: i64,
    ) -> Pin {
        Pin {
            name,
            seed: self.seed_text.trim().to_string(),
            version: self.version_key.clone(),
            dimension,
            x: x as f64,
            y: y as f64,
            z: z as f64,
            yaw: 35.0,
            pitch: 25.0,
            distance: 42.0,
            fov: self.fov,
            time_of_day: self.time_of_day,
            raymarch: self.raymarch,
            ray_query: self.ray_query,
            underground: self.view_mode == ViewMode::Underground,
            camera_mode: "Orbit".to_string(),
        }
    }

    pub(super) fn start_spot_export(&mut self, ctx: &egui::Context) {
        if self.photo.is_some() {
            return;
        }
        let Some(spot) = self.pins.get(self.export_spot_index).cloned() else {
            self.export_photo_message = "Pick a saved spot to export".to_string();
            return;
        };
        if !spot.seed.eq_ignore_ascii_case(self.seed_text.trim())
            || !spot.version.eq_ignore_ascii_case(&self.version_key)
        {
            self.export_photo_message = format!(
                "{} belongs to seed {} {} and does not belong to the current world {} {}",
                spot.name,
                spot.seed,
                spot.version,
                self.seed_text.trim(),
                self.version_key
            );
            return;
        }
        let (target_w, target_h) = PHOTO_SIZES[self.export_res_index.min(PHOTO_SIZES.len() - 1)];
        let internal_w = target_w * 2;
        let internal_h = target_h * 2;
        if internal_w > 8192 || internal_h > 8192 || internal_w * internal_h > 40_000_000 {
            self.export_photo_message = format!(
                "{}x{} does not fit in memory with 2x supersampling ({}x{} internal). The largest size that fits is 3840x2160.",
                target_w, target_h, internal_w, internal_h
            );
            return;
        }
        self.export_photo_message = String::new();
        self.panel_open = true;
        self.photo = Some(PhotoExport {
            spot,
            target_w,
            target_h,
            internal_w,
            internal_h,
            phase: 0,
            phase_start: Instant::now(),
            previous_size: [ctx.content_rect().width(), ctx.content_rect().height()],
        });
        ctx.request_repaint();
    }

    pub(super) fn poll_spot_export(&mut self, ctx: &egui::Context) {
        if let Some(rx) = &self.photo_rx {
            match rx.try_recv() {
                Ok(Ok(path)) => {
                    self.photo_rx = None;
                    let (w, h) = self
                        .photo
                        .as_ref()
                        .map(|p| (p.target_w, p.target_h))
                        .unwrap_or((0, 0));
                    self.export_photo_message = format!("Saved {w}x{h} wallpaper: {path}");
                    if let Some(photo) = self.photo.take() {
                        ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(egui::vec2(
                            photo.previous_size[0],
                            photo.previous_size[1],
                        )));
                    }
                    self.export_clean = false;
                    eprintln!("PHOTO saved {path}");
                    ctx.request_repaint();
                    return;
                }
                Ok(Err(message)) => {
                    self.photo_rx = None;
                    self.export_photo_message = format!("Wallpaper export failed: {message}");
                    if let Some(photo) = self.photo.take() {
                        ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(egui::vec2(
                            photo.previous_size[0],
                            photo.previous_size[1],
                        )));
                    }
                    self.export_clean = false;
                    ctx.request_repaint();
                    return;
                }
                Err(mpsc::TryRecvError::Empty) => {}
                Err(mpsc::TryRecvError::Disconnected) => {
                    self.photo_rx = None;
                    self.export_photo_message = "Wallpaper export stopped unexpectedly".to_string();
                    self.photo = None;
                    self.export_clean = false;
                }
            }
        }
        let Some(photo) = self.photo.as_ref() else {
            return;
        };
        let phase = photo.phase;
        let elapsed = photo.phase_start.elapsed().as_secs_f32();
        match phase {
            0 => {
                if elapsed > 1.2 {
                    let spot = photo.spot.clone();
                    let size = [photo.internal_w as f32, photo.internal_h as f32];
                    self.jump_to_spot(spot, ctx);
                    self.export_clean = true;
                    self.panel_open = false;
                    ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(egui::vec2(
                        size[0], size[1],
                    )));
                    eprintln!(
                        "PHOTO phase1 internal={}x{}",
                        self.photo.as_ref().map(|p| p.internal_w).unwrap_or(0),
                        self.photo.as_ref().map(|p| p.internal_h).unwrap_or(0)
                    );
                    if let Some(photo) = &mut self.photo {
                        photo.phase = 1;
                        photo.phase_start = Instant::now();
                    }
                }
            }
            1 => {
                let screen = [ctx.content_rect().width(), ctx.content_rect().height()];
                let sized = (screen[0] - photo.internal_w as f32).abs() <= 2.0
                    && (screen[1] - photo.internal_h as f32).abs() <= 2.0;
                let settled = !self.stream_status.busy
                    && self.stream_status.near_total == 324
                    && self.stream_status.lod_total == 1021
                    && self.stream_status.near_loaded == self.stream_status.near_total
                    && self.stream_status.lod_loaded == self.stream_status.lod_total
                    && self.stream_status.queued_jobs == 0;
                if (sized && settled && elapsed > 0.5) || elapsed > 40.0 {
                    eprintln!(
                        "PHOTO capture screen={screen:?} sized={sized} settled={settled} elapsed={elapsed}"
                    );
                    let target_w = photo.target_w;
                    let target_h = photo.target_h;
                    let slug = export_file_slug(&photo.spot.name);
                    let path = default_export_dir().join("screenshots").join(format!(
                        "mcseedr-wallpaper-{slug}-{target_w}x{target_h}.png"
                    ));
                    let (tx, rx) = mpsc::channel();
                    let repaint = ctx.clone();
                    ctx.request_screenshot(move |image| {
                        let result = save_downscaled_photo(&image, target_w, target_h, &path);
                        let _ = tx.send(result);
                        repaint.request_repaint();
                    });
                    self.photo_rx = Some(rx);
                    if let Some(photo) = &mut self.photo {
                        photo.phase = 2;
                        photo.phase_start = Instant::now();
                    }
                    ctx.request_repaint();
                }
            }
            _ => {}
        }
    }

    pub(super) fn spot_export_progress(&self) -> Option<String> {
        let photo = self.photo.as_ref()?;
        let stage = match photo.phase {
            0 => "Preparing spot and window".to_string(),
            1 => format!(
                "Rendering {}x{} from {}x{} supersampled frame; chunks near {}/{} lod {}/{}",
                photo.target_w,
                photo.target_h,
                photo.internal_w,
                photo.internal_h,
                self.stream_status.near_loaded,
                self.stream_status.near_total,
                self.stream_status.lod_loaded,
                self.stream_status.lod_total
            ),
            _ => format!(
                "Downscaling to {}x{} and saving PNG",
                photo.target_w, photo.target_h
            ),
        };
        Some(format!("Exporting {}: {stage}", photo.spot.name))
    }
}

pub(super) fn export_file_slug(name: &str) -> String {
    let mut slug = String::new();
    let mut dash = false;
    for ch in name.chars() {
        if ch.is_ascii_alphanumeric() {
            slug.push(ch.to_ascii_lowercase());
            dash = false;
        } else if !dash && !slug.is_empty() {
            slug.push('-');
            dash = true;
        }
    }
    while slug.ends_with('-') {
        slug.pop();
    }
    if slug.is_empty() {
        "spot".to_string()
    } else {
        slug
    }
}

fn save_downscaled_photo(
    image: &egui::ColorImage,
    target_w: u32,
    target_h: u32,
    path: &std::path::Path,
) -> Result<String, String> {
    let size = image.resolution();
    let (src_w, src_h) = (size[0] as u32, size[1] as u32);
    if src_w == 0 || src_h == 0 || target_w == 0 || target_h == 0 {
        return Err("empty image size".to_string());
    }
    let src = image.as_raw();
    let mut out = vec![0u8; target_w as usize * target_h as usize * 4];
    for y in 0..target_h {
        let y0 = (y as u64 * src_h as u64 / target_h as u64) as usize;
        let y1 = (((y as u64 + 1) * src_h as u64 / target_h as u64) as usize).max(y0 + 1);
        for x in 0..target_w {
            let x0 = (x as u64 * src_w as u64 / target_w as u64) as usize;
            let x1 = (((x as u64 + 1) * src_w as u64 / target_w as u64) as usize).max(x0 + 1);
            let mut sum = [0u64; 4];
            let mut count = 0u64;
            for sy in y0.min(src_h as usize - 1)..y1.min(src_h as usize) {
                for sx in x0.min(src_w as usize - 1)..x1.min(src_w as usize) {
                    let idx = (sy * src_w as usize + sx) * 4;
                    if idx + 3 < src.len() {
                        for c in 0..4 {
                            sum[c] += src[idx + c] as u64;
                        }
                        count += 1;
                    }
                }
            }
            let o = ((y as usize) * target_w as usize + (x as usize)) * 4;
            for c in 0..4 {
                out[o + c] = (sum[c] / count.max(1)) as u8;
            }
            out[o + 3] = 255;
        }
    }
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).map_err(|err| format!("creating {}: {err}", dir.display()))?;
    }
    let file =
        std::fs::File::create(path).map_err(|err| format!("creating {}: {err}", path.display()))?;
    let mut encoder = png::Encoder::new(std::io::BufWriter::new(file), target_w, target_h);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    let mut writer = encoder
        .write_header()
        .map_err(|err| format!("writing PNG header: {err}"))?;
    writer
        .write_image_data(&out)
        .map_err(|err| format!("writing PNG data: {err}"))?;
    Ok(path.display().to_string())
}
