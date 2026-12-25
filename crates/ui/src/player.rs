use super::*;
use mcseedr_renderer::{
    OrbitCamera, PlayerCape, PlayerPose, PlayerSkin, render_player, write_png_rgba,
};
use std::io::Read;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum PlayerFileMode {
    Skin,
    Cape,
}

#[derive(Clone)]
pub(super) enum PlayerLookupResult {
    Ok {
        name: String,
        skin: PlayerSkin,
        cape: Option<PlayerCape>,
        cape_url: Option<String>,
        cape_error: Option<String>,
        cape_checked: bool,
        slim: bool,
        cached: bool,
    },
    Unknown,
    RateLimited,
    Error(String),
}

fn decode_base64(input: &str) -> Option<Vec<u8>> {
    let mut values = Vec::with_capacity(input.len());
    for byte in input.bytes() {
        let value = match byte {
            b'A'..=b'Z' => byte - b'A',
            b'a'..=b'z' => byte - b'a' + 26,
            b'0'..=b'9' => byte - b'0' + 52,
            b'+' => 62,
            b'/' => 63,
            b'=' => 64,
            b' ' | b'\n' | b'\r' | b'\t' => continue,
            _ => return None,
        };
        values.push(value);
    }
    let mut out = Vec::with_capacity(values.len() * 3 / 4);
    let mut index = 0;
    while index < values.len() {
        let a = values[index];
        if a == 64 {
            break;
        }
        let b = *values.get(index + 1)?;
        if b == 64 {
            break;
        }
        let c = values.get(index + 2).copied().unwrap_or(64);
        let d = values.get(index + 3).copied().unwrap_or(64);
        out.push((a << 2) | (b >> 4));
        if c != 64 {
            out.push(((b & 0x0f) << 4) | (c >> 2));
            if d != 64 {
                out.push(((c & 0x03) << 6) | d);
            }
        }
        index += 4;
    }
    Some(out)
}

fn player_cache_key(username: &str) -> String {
    username
        .chars()
        .map(|ch| {
            if ch.is_ascii_alphanumeric() || ch == '_' {
                ch.to_ascii_lowercase()
            } else {
                '_'
            }
        })
        .collect()
}

fn player_cache_dir(username: &str) -> PathBuf {
    default_cache_dir()
        .join("player-skins")
        .join(player_cache_key(username))
}

fn read_cached_player(username: &str) -> Option<PlayerLookupResult> {
    let dir = player_cache_dir(username);
    let skin_bytes = std::fs::read(dir.join("skin.png")).ok()?;
    let skin = PlayerSkin::from_png(&skin_bytes).ok()?;
    let cape = std::fs::read(dir.join("cape.png"))
        .ok()
        .and_then(|bytes| PlayerCape::from_png(&bytes).ok());
    let mut name = username.trim().to_string();
    let mut slim = false;
    let mut cape_url = None;
    let mut cape_checked = false;
    if let Ok(text) = std::fs::read_to_string(dir.join("profile.json"))
        && let Ok(value) = serde_json::from_str::<serde_json::Value>(&text)
    {
        if let Some(cached_name) = value.get("name").and_then(|value| value.as_str()) {
            name = cached_name.to_string();
        }
        slim = value
            .get("slim")
            .and_then(|value| value.as_bool())
            .unwrap_or(false);
        cape_url = value
            .get("cape_url")
            .and_then(|value| value.as_str())
            .map(str::to_string);
        cape_checked = value
            .get("cape_checked")
            .and_then(|value| value.as_bool())
            .unwrap_or(cape.is_some() || cape_url.is_some());
    }
    let cape_error = if cape_url.is_some() && cape.is_none() {
        Some("the cached cape PNG is missing or invalid".to_string())
    } else {
        None
    };
    Some(PlayerLookupResult::Ok {
        name,
        skin,
        cape,
        cape_url,
        cape_error,
        cape_checked,
        slim,
        cached: true,
    })
}

fn status_error(error: ureq::Error, agent_name: &str) -> PlayerLookupResult {
    match error {
        ureq::Error::StatusCode(404) => PlayerLookupResult::Unknown,
        ureq::Error::StatusCode(429) => PlayerLookupResult::RateLimited,
        ureq::Error::StatusCode(code) => {
            PlayerLookupResult::Error(format!("Mojang returned HTTP {code} for {agent_name}."))
        }
        err => PlayerLookupResult::Error(format!("Could not reach Mojang for {agent_name}: {err}")),
    }
}

fn download_png(agent: &ureq::Agent, url: &str) -> Result<Vec<u8>, String> {
    let response = agent
        .get(url)
        .call()
        .map_err(|err| format!("texture download failed: {err}"))?;
    let mut bytes = Vec::new();
    response
        .into_body()
        .into_reader()
        .take(4 * 1024 * 1024)
        .read_to_end(&mut bytes)
        .map_err(|err| format!("texture download failed: {err}"))?;
    if bytes.is_empty() {
        return Err("texture download was empty".to_string());
    }
    Ok(bytes)
}

fn lookup_player(username: &str) -> PlayerLookupResult {
    let cached = read_cached_player(username);
    let result = lookup_player_network(username);
    match result {
        PlayerLookupResult::Ok { .. } => result,
        _ => cached.unwrap_or(result),
    }
}

fn lookup_player_network(username: &str) -> PlayerLookupResult {
    let username = username.trim();
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(15)))
        .user_agent(concat!("MCSEEDR/", env!("CARGO_PKG_VERSION")))
        .build()
        .into();
    let uuid_url = format!("https://api.mojang.com/users/profiles/minecraft/{username}");
    let uuid_response = match agent.get(&uuid_url).call() {
        Ok(response) => response,
        Err(err) => return status_error(err, "the username lookup"),
    };
    if uuid_response.status() == 204 {
        return PlayerLookupResult::Unknown;
    }
    let uuid_text = match uuid_response.into_body().read_to_string() {
        Ok(text) => text,
        Err(err) => {
            return PlayerLookupResult::Error(format!("Could not read Mojang response: {err}"));
        }
    };
    if uuid_text.trim().is_empty() {
        return PlayerLookupResult::Unknown;
    }
    let uuid_value: serde_json::Value = match serde_json::from_str(&uuid_text) {
        Ok(value) => value,
        Err(err) => {
            return PlayerLookupResult::Error(format!("Mojang returned invalid JSON: {err}"));
        }
    };
    let Some(uuid) = uuid_value.get("id").and_then(|value| value.as_str()) else {
        return PlayerLookupResult::Error(
            "Mojang response did not include an account id.".to_string(),
        );
    };
    let name = uuid_value
        .get("name")
        .and_then(|value| value.as_str())
        .unwrap_or(username)
        .to_string();
    let profile_url = format!("https://sessionserver.mojang.com/session/minecraft/profile/{uuid}");
    let profile_response = match agent.get(&profile_url).call() {
        Ok(response) => response,
        Err(err) => return status_error(err, "the profile lookup"),
    };
    if profile_response.status() == 204 {
        return PlayerLookupResult::Unknown;
    }
    let profile_text = match profile_response.into_body().read_to_string() {
        Ok(text) => text,
        Err(err) => {
            return PlayerLookupResult::Error(format!(
                "Could not read Mojang profile response: {err}"
            ));
        }
    };
    let profile_value: serde_json::Value = match serde_json::from_str(&profile_text) {
        Ok(value) => value,
        Err(err) => {
            return PlayerLookupResult::Error(format!("Mojang profile JSON was invalid: {err}"));
        }
    };
    let encoded = profile_value
        .get("properties")
        .and_then(|value| value.as_array())
        .and_then(|properties| {
            properties.iter().find_map(|property| {
                let is_textures = property
                    .get("name")
                    .and_then(|value| value.as_str())
                    .is_some_and(|name| name == "textures");
                if is_textures {
                    property.get("value").and_then(|value| value.as_str())
                } else {
                    None
                }
            })
        });
    let Some(encoded) = encoded else {
        return PlayerLookupResult::Error(
            "Mojang profile did not include skin textures.".to_string(),
        );
    };
    let Some(decoded) = decode_base64(encoded) else {
        return PlayerLookupResult::Error("Mojang skin textures could not be decoded.".to_string());
    };
    let textures_text = match String::from_utf8(decoded) {
        Ok(text) => text,
        Err(_) => {
            return PlayerLookupResult::Error("Mojang skin textures were not UTF-8.".to_string());
        }
    };
    let textures_value: serde_json::Value = match serde_json::from_str(&textures_text) {
        Ok(value) => value,
        Err(err) => {
            return PlayerLookupResult::Error(format!("Mojang texture JSON was invalid: {err}"));
        }
    };
    let Some(textures) = textures_value.get("textures") else {
        return PlayerLookupResult::Error("Mojang texture JSON had no textures.".to_string());
    };
    let Some(skin_info) = textures.get("SKIN") else {
        return PlayerLookupResult::Error("This account has no skin texture.".to_string());
    };
    let Some(skin_url) = skin_info.get("url").and_then(|value| value.as_str()) else {
        return PlayerLookupResult::Error("Mojang skin texture had no URL.".to_string());
    };
    let slim = skin_info
        .get("metadata")
        .and_then(|value| value.get("model"))
        .and_then(|value| value.as_str())
        .is_some_and(|model| model == "slim");
    let skin_bytes = match download_png(&agent, skin_url) {
        Ok(bytes) => bytes,
        Err(err) => return PlayerLookupResult::Error(err),
    };
    let skin = match PlayerSkin::from_png(&skin_bytes) {
        Ok(skin) => skin,
        Err(err) => return PlayerLookupResult::Error(format!("Mojang skin was invalid: {err}")),
    };
    let cape_url = textures
        .get("CAPE")
        .and_then(|value| value.get("url"))
        .and_then(|value| value.as_str())
        .map(str::to_string);
    let mut cape_bytes = None;
    let mut cape = None;
    let mut cape_error = None;
    if let Some(url) = &cape_url {
        match download_png(&agent, url) {
            Ok(bytes) => match PlayerCape::from_png(&bytes) {
                Ok(parsed) => {
                    cape = Some(parsed);
                    cape_bytes = Some(bytes);
                }
                Err(err) => cape_error = Some(format!("Mojang cape texture was invalid: {err}")),
            },
            Err(err) => cape_error = Some(err),
        }
    }
    let dir = player_cache_dir(username);
    if std::fs::create_dir_all(&dir).is_ok() {
        let _ = std::fs::write(dir.join("skin.png"), &skin_bytes);
        match &cape_bytes {
            Some(bytes) => {
                let _ = std::fs::write(dir.join("cape.png"), bytes);
            }
            None => {
                let _ = std::fs::remove_file(dir.join("cape.png"));
            }
        }
        let profile = serde_json::json!({
            "id": uuid,
            "name": name,
            "slim": slim,
            "cape_url": cape_url,
            "cape_cached": cape.is_some(),
            "cape_checked": true,
        });
        if let Ok(text) = serde_json::to_string_pretty(&profile) {
            let _ = std::fs::write(dir.join("profile.json"), text);
        }
    }
    PlayerLookupResult::Ok {
        name,
        skin,
        cape,
        cape_url,
        cape_error,
        cape_checked: true,
        slim,
        cached: false,
    }
}

impl McseedrApp {
    pub(super) fn apply_default_player_skin(&mut self) {
        if !self.player_skin_default {
            return;
        }
        let layout = if self.player_slim { "slim" } else { "wide" };
        if self.textures.is_none() {
            self.player_skin = None;
            self.player_skin_name = "No default player skin".to_string();
            self.player_message = if self.textures_failed {
                format!(
                    "No Minecraft {} client jar with player skins was found. Add the client jar or load a skin PNG.",
                    self.version_key
                )
            } else {
                "Waiting for the Minecraft client jar to load the default player skin..."
                    .to_string()
            };
            self.player_message_error = self.textures_failed;
            self.player_dirty = true;
            return;
        }
        let bytes = self.textures.as_ref().and_then(|textures| {
            if self.player_slim {
                textures.player_default_slim.clone()
            } else {
                textures.player_default_wide.clone()
            }
        });
        let Some(bytes) = bytes else {
            self.player_skin = None;
            self.player_skin_name = "No default player skin".to_string();
            self.player_message = format!(
                "The Minecraft {} client jar has no {layout} default player skin. Load a skin PNG instead.",
                self.version_key
            );
            self.player_message_error = true;
            self.player_dirty = true;
            return;
        };
        let cache_dir = default_cache_dir()
            .join("player-skins")
            .join(format!("default-{layout}"));
        if std::fs::create_dir_all(&cache_dir).is_ok() {
            let _ = std::fs::write(cache_dir.join("skin.png"), &bytes);
        }
        match PlayerSkin::from_png(&bytes) {
            Ok(skin) => {
                self.player_skin = Some(skin);
                self.player_skin_name =
                    format!("Default {layout} skin (Minecraft {})", self.version_key);
                self.player_message = format!(
                    "Loaded the default {layout} player skin from the client jar and cached it locally."
                );
                self.player_message_error = false;
                self.player_dirty = true;
            }
            Err(err) => {
                self.player_skin = None;
                self.player_skin_name = "No default player skin".to_string();
                self.player_message = format!(
                    "The {layout} default player skin in the client jar was invalid: {err}"
                );
                self.player_message_error = true;
                self.player_dirty = true;
            }
        }
    }

    pub(super) fn init_player(&mut self) {
        let mut startup_path = String::new();
        if !self.player_skin_path.is_empty() {
            startup_path = self.player_skin_path.clone();
        }
        if let Ok(value) = std::env::var("MCSEEDR_PLAYER_SKIN")
            && !value.trim().is_empty()
        {
            startup_path = value;
        }
        if let Ok(value) = std::env::var("MCSEEDR_PLAYER_SLIM") {
            self.player_slim = value != "0";
        }
        if let Ok(value) = std::env::var("MCSEEDR_PLAYER_TURNTABLE") {
            self.player_turntable = value != "0";
        }
        if let Ok(value) = std::env::var("MCSEEDR_PLAYER_IDLE") {
            self.player_idle = value != "0";
        }
        if let Ok(value) = std::env::var("MCSEEDR_PLAYER_WALK") {
            self.player_walk = value != "0";
        }
        if let Ok(value) = std::env::var("MCSEEDR_PLAYER_CAPE_VISIBLE") {
            self.player_cape_visible = value != "0";
        }
        if let Ok(value) = std::env::var("MCSEEDR_PLAYER_DELAY")
            && let Ok(seconds) = value.trim().parse::<f32>()
        {
            self.player_auto_delay = seconds.clamp(0.0, 30.0);
        }
        if let Ok(value) = std::env::var("MCSEEDR_PLAYER_SHOT") {
            self.player_auto_shot = value != "0";
        }
        if let Ok(value) = std::env::var("MCSEEDR_PLAYER_EXPORT")
            && !value.trim().is_empty()
        {
            let size = std::env::var("MCSEEDR_PLAYER_EXPORT_SIZE")
                .ok()
                .and_then(|text| {
                    let (width, height) = text.split_once('x')?;
                    Some((
                        width.trim().parse::<usize>().ok()?.clamp(1, 8192),
                        height.trim().parse::<usize>().ok()?.clamp(1, 8192),
                    ))
                })
                .unwrap_or((1024, 1024));
            self.player_auto_export = Some((PathBuf::from(value.trim()), size.0, size.1));
        }
        self.player_skin_default = startup_path.is_empty();
        if !startup_path.is_empty() {
            self.load_player_path(Path::new(&startup_path), PlayerFileMode::Skin, false);
            if self.player_message_error {
                self.player_skin_default = true;
            }
        }
        if let Ok(name) = std::env::var("MCSEEDR_PLAYER_LOOKUP")
            && !name.trim().is_empty()
        {
            self.player_username = name;
            self.start_player_lookup();
        }
        self.apply_default_player_skin();
        if let Ok(value) = std::env::var("MCSEEDR_PLAYER_CAPE")
            && !value.trim().is_empty()
        {
            self.load_player_path(Path::new(value.trim()), PlayerFileMode::Cape, false);
        }
        self.player_dirty = true;
    }

    fn load_player_path(&mut self, path: &Path, mode: PlayerFileMode, save: bool) {
        let bytes = match std::fs::read(path) {
            Ok(bytes) => bytes,
            Err(err) => {
                self.player_message = format!("Could not read {}: {err}", path.display());
                self.player_message_error = true;
                return;
            }
        };
        match mode {
            PlayerFileMode::Skin => match PlayerSkin::from_png(&bytes) {
                Ok(skin) => {
                    let file_name = path
                        .file_name()
                        .map(|name| name.to_string_lossy().to_string())
                        .unwrap_or_else(|| path.display().to_string());
                    let layout = if skin.legacy {
                        "64x32 legacy"
                    } else {
                        "64x64 modern"
                    };
                    self.player_skin = Some(skin);
                    self.player_skin_default = false;
                    self.player_skin_name = file_name.clone();
                    self.player_skin_path = path.display().to_string();
                    self.player_message = format!("Loaded {file_name} ({layout} layout).",);
                    self.player_message_error = false;
                    self.player_dirty = true;
                    if save {
                        self.save_ui_settings();
                    }
                }
                Err(err) => {
                    self.player_message = format!("Could not load skin {}: {err}", path.display());
                    self.player_message_error = true;
                }
            },
            PlayerFileMode::Cape => match PlayerCape::from_png(&bytes) {
                Ok(cape) => {
                    let file_name = path
                        .file_name()
                        .map(|name| name.to_string_lossy().to_string())
                        .unwrap_or_else(|| path.display().to_string());
                    self.player_loaded_cape = Some(cape);
                    self.player_message = if self.player_profile_cape.is_some() {
                        format!("Loaded cape {file_name}; it overrides the profile cape.")
                    } else {
                        format!("Loaded cape {file_name}.")
                    };
                    self.player_message_error = false;
                    self.player_dirty = true;
                }
                Err(err) => {
                    self.player_message = format!("Could not load cape {}: {err}", path.display());
                    self.player_message_error = true;
                }
            },
        }
    }

    pub(super) fn start_player_lookup(&mut self) {
        if self.player_lookup_busy {
            return;
        }
        let username = self.player_username.trim().to_string();
        let valid = !username.is_empty()
            && username.len() <= 16
            && username
                .chars()
                .all(|ch| ch.is_ascii_alphanumeric() || ch == '_');
        if !valid {
            self.player_message =
                "Enter a Minecraft username with 1 to 16 letters, digits or underscores."
                    .to_string();
            self.player_message_error = true;
            return;
        }
        self.player_lookup_busy = true;
        self.player_message = format!("Looking up {username} on Mojang...");
        self.player_message_error = false;
        let (tx, rx) = mpsc::channel();
        self.player_lookup_rx = Some(rx);
        std::thread::spawn(move || {
            let result = lookup_player(&username);
            let _ = tx.send(result);
        });
    }

    pub(super) fn poll_player_lookup(&mut self, ctx: &egui::Context) {
        let Some(rx) = self.player_lookup_rx.take() else {
            return;
        };
        match rx.try_recv() {
            Ok(result) => {
                self.player_lookup_busy = false;
                match result {
                    PlayerLookupResult::Ok {
                        name,
                        skin,
                        cape,
                        cape_url,
                        cape_error,
                        cape_checked,
                        slim,
                        cached,
                    } => {
                        self.player_skin = Some(skin);
                        self.player_skin_default = false;
                        let has_cape = cape.is_some();
                        self.player_profile_cape = cape;
                        self.player_slim = slim;
                        self.player_skin_name = format!("{name} (Mojang)");
                        self.player_username = name.clone();
                        let cached_path = player_cache_dir(&name).join("skin.png");
                        if cached_path.is_file() {
                            self.player_skin_path = cached_path.display().to_string();
                        }
                        let mut message = if cached {
                            if has_cape {
                                format!("Loaded cached skin and cape for {name}.")
                            } else if let Some(err) = &cape_error {
                                format!(
                                    "Loaded cached skin for {name}; the profile cape could not be loaded: {err}."
                                )
                            } else if cape_url.is_some() {
                                format!(
                                    "Loaded cached skin for {name}; the profile lists a cape but no cape PNG is cached."
                                )
                            } else if cape_checked {
                                format!("Loaded cached skin for {name}; this profile has no cape.")
                            } else {
                                format!(
                                    "Loaded cached skin for {name}; no cape is cached for this profile."
                                )
                            }
                        } else if has_cape {
                            format!(
                                "Downloaded skin and cape for {name} from Mojang and cached them locally."
                            )
                        } else if let Some(err) = &cape_error {
                            format!(
                                "Downloaded skin for {name} from Mojang; the profile cape could not be loaded: {err}."
                            )
                        } else if cape_url.is_some() {
                            format!(
                                "Downloaded skin for {name} from Mojang; the profile lists a cape URL but no usable cape PNG was returned."
                            )
                        } else {
                            format!(
                                "Downloaded skin for {name} from Mojang; this profile has no cape."
                            )
                        };
                        if self.player_loaded_cape.is_some() && has_cape {
                            message.push_str(" The loaded cape PNG overrides the profile cape.");
                        }
                        self.player_message = message;
                        self.player_message_error = false;
                        if (has_cape || self.player_loaded_cape.is_some())
                            && self.player_cape_visible
                        {
                            self.player_goal_yaw = 330.0;
                            self.player_goal_pitch = 10.0;
                        }
                        self.player_dirty = true;
                        self.save_ui_settings();
                    }
                    PlayerLookupResult::Unknown => {
                        self.player_message =
                            "No Minecraft account was found with that username.".to_string();
                        self.player_message_error = true;
                    }
                    PlayerLookupResult::RateLimited => {
                        self.player_message =
                            "Mojang rate limit reached. Wait a minute and try the lookup again."
                                .to_string();
                        self.player_message_error = true;
                    }
                    PlayerLookupResult::Error(message) => {
                        self.player_message = message;
                        self.player_message_error = true;
                    }
                }
                ctx.request_repaint();
            }
            Err(mpsc::TryRecvError::Empty) => {
                self.player_lookup_rx = Some(rx);
            }
            Err(mpsc::TryRecvError::Disconnected) => {
                self.player_lookup_busy = false;
                self.player_message = "The username lookup stopped unexpectedly.".to_string();
                self.player_message_error = true;
            }
        }
    }

    fn open_player_browser(&mut self, mode: PlayerFileMode) {
        self.player_browse_mode = mode;
        self.player_browse_open = true;
        if let Some(parent) = Path::new(&self.player_browse_path).parent()
            && parent.is_dir()
        {
            self.player_browse_dir = parent.to_path_buf();
        }
    }

    fn player_orbit(&self) -> OrbitCamera {
        OrbitCamera {
            target: self.player_target,
            yaw_deg: self.player_yaw,
            pitch_deg: self.player_pitch,
            distance: self.player_distance,
            fov_y_deg: 20.0,
        }
    }

    fn active_player_cape(&self) -> Option<&PlayerCape> {
        if !self.player_cape_visible {
            return None;
        }
        self.player_loaded_cape
            .as_ref()
            .or(self.player_profile_cape.as_ref())
    }

    fn player_pose(&self) -> PlayerPose {
        PlayerPose {
            slim: self.player_slim,
            idle: self.player_idle,
            walk: self.player_walk,
            time: self.player_time,
            yaw_deg: self.player_yaw_angle,
        }
    }

    fn reset_player_camera(&mut self) {
        self.player_goal_yaw = 160.0;
        self.player_goal_pitch = 10.0;
        self.player_goal_distance = 7.2;
        self.player_goal_target = [0.0, 1.0, 0.0];
    }

    fn export_player_png_to(&mut self, path: &Path, width: usize, height: usize) {
        let Some(skin) = self.player_skin.clone() else {
            self.player_export_message =
                "Load a skin before exporting a transparent PNG.".to_string();
            return;
        };
        let camera = self.player_orbit().camera();
        let width = width.max(1);
        let height = height.max(1);
        let image = render_player(
            &skin,
            self.active_player_cape(),
            self.player_pose(),
            &camera,
            width,
            height,
        );
        match write_png_rgba(path, width as u32, height as u32, &image.rgba) {
            Ok(()) => {
                self.player_export_message = format!(
                    "Saved transparent PNG: {} ({width}x{height})",
                    path.display()
                );
            }
            Err(err) => {
                self.player_export_message = format!("Could not save transparent PNG: {err}");
            }
        }
    }

    fn export_player_png(&mut self, width: usize, height: usize) {
        let stamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|duration| duration.as_millis())
            .unwrap_or(0);
        let path = default_export_dir().join(format!("player-export-{stamp}.png"));
        self.export_player_png_to(&path, width, height);
    }

    pub(super) fn player_viewport(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        let available = ui.available_size();
        let (rect, response) = ui.allocate_exact_size(available, egui::Sense::click_and_drag());
        let scroll = ui.input(|input| input.smooth_scroll_delta.y);
        let shift = ui.input(|input| input.modifiers.shift);
        let dt = ui.input(|input| input.stable_dt).clamp(0.0005, 0.1) as f64;
        if response.dragged_by(egui::PointerButton::Primary) && !shift {
            let delta = response.drag_delta();
            self.player_goal_yaw -= delta.x as f64 * 0.28;
            self.player_goal_pitch =
                (self.player_goal_pitch - delta.y as f64 * 0.24).clamp(-89.0, 89.0);
        }
        if response.dragged_by(egui::PointerButton::Secondary)
            || response.dragged_by(egui::PointerButton::Middle)
            || (shift && response.dragged_by(egui::PointerButton::Primary))
        {
            let delta = response.drag_delta();
            let orbit = self.player_orbit();
            if let Some(basis) = orbit.camera().basis() {
                let scale = self.player_distance * 0.00098;
                for axis in 0..3 {
                    self.player_goal_target[axis] += (-basis.right[axis] * delta.x as f64
                        + basis.up[axis] * delta.y as f64)
                        * scale;
                }
            }
        }
        if response.hovered() && scroll.abs() > 0.0 {
            let factor = (-scroll as f64 * 0.0016).exp();
            self.player_goal_distance = (self.player_goal_distance * factor).clamp(1.3, 20.0);
        }
        if response.double_clicked() {
            self.reset_player_camera();
        }
        let blend = 1.0 - (-dt * 16.0).exp();
        let target_yaw = ((self.player_goal_yaw - self.player_yaw + 540.0) % 360.0) - 180.0;
        self.player_yaw = (self.player_yaw + target_yaw * blend).rem_euclid(360.0);
        self.player_pitch += (self.player_goal_pitch - self.player_pitch) * blend;
        self.player_distance += (self.player_goal_distance - self.player_distance) * blend;
        for axis in 0..3 {
            self.player_target[axis] +=
                (self.player_goal_target[axis] - self.player_target[axis]) * blend;
        }
        let moving = target_yaw.abs() > 0.05
            || (self.player_goal_pitch - self.player_pitch).abs() > 0.05
            || (self.player_goal_distance - self.player_distance).abs() > 0.002
            || (0..3).any(|axis| {
                (self.player_goal_target[axis] - self.player_target[axis]).abs() > 0.001
            });
        if self.player_idle || self.player_walk || self.player_turntable {
            self.player_time += dt as f32;
        }
        self.player_auto_timer += dt as f32;
        if self.player_turntable {
            self.player_yaw_angle = (self.player_yaw_angle + dt * 42.0).rem_euclid(360.0);
        }
        if response.drag_stopped() {
            self.player_yaw = self.player_goal_yaw.rem_euclid(360.0);
            self.player_pitch = self.player_goal_pitch;
            self.player_distance = self.player_goal_distance;
            self.player_target = self.player_goal_target;
            self.save_ui_settings();
        }
        let ppp = ctx.pixels_per_point().max(1.0);
        let mut width = (rect.width() * ppp).round().max(64.0) as usize;
        let mut height = (rect.height() * ppp).round().max(64.0) as usize;
        let max_dim = 900usize;
        if width.max(height) > max_dim {
            let scale = max_dim as f32 / width.max(height) as f32;
            width = ((width as f32 * scale).round() as usize).max(1);
            height = ((height as f32 * scale).round() as usize).max(1);
        }
        let animating = self.player_idle || self.player_walk || self.player_turntable;
        let size_changed = self.player_preview_size != [width, height];
        let due = self.player_dirty
            || size_changed
            || moving
            || response.dragged()
            || self.player_texture.is_none()
            || (animating && self.player_time - self.player_last_render >= 0.033);
        if self.player_skin.is_none() {
            self.player_texture = None;
        } else if due {
            let skin = self.player_skin.clone();
            if let Some(skin) = skin {
                let camera = self.player_orbit().camera();
                let image = render_player(
                    &skin,
                    self.active_player_cape(),
                    self.player_pose(),
                    &camera,
                    width,
                    height,
                );
                let color = egui::ColorImage::from_rgba_unmultiplied([width, height], &image.rgba);
                match &mut self.player_texture {
                    Some(texture) => texture.set(color, egui::TextureOptions::NEAREST),
                    None => {
                        self.player_texture = Some(ctx.load_texture(
                            "player-preview",
                            color,
                            egui::TextureOptions::NEAREST,
                        ));
                    }
                }
                self.player_preview_size = [width, height];
                self.player_last_render = self.player_time;
                self.player_dirty = false;
            }
        }
        let painter = ui.painter_at(rect);
        painter.rect_filled(rect, egui::CornerRadius::ZERO, c_panel());
        let tile = 18.0;
        let light = c_card();
        let dark = c_hover();
        let cols = (rect.width() / tile).ceil() as i32;
        let rows = (rect.height() / tile).ceil() as i32;
        for row in 0..rows {
            for col in 0..cols {
                let min = rect.min + egui::vec2(col as f32 * tile, row as f32 * tile);
                let cell = egui::Rect::from_min_size(min, egui::vec2(tile, tile)).intersect(rect);
                if (row + col) % 2 == 0 {
                    painter.rect_filled(cell, egui::CornerRadius::ZERO, light);
                } else {
                    painter.rect_filled(cell, egui::CornerRadius::ZERO, dark);
                }
            }
        }
        if let Some(texture) = &self.player_texture {
            painter.image(
                texture.id(),
                rect,
                egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)),
                egui::Color32::WHITE,
            );
        } else {
            painter.text(
                rect.center() - egui::vec2(0.0, 10.0),
                egui::Align2::CENTER_CENTER,
                "No player skin loaded",
                egui::FontId::proportional(18.0),
                c_text(),
            );
            painter.text(
                rect.center() + egui::vec2(0.0, 16.0),
                egui::Align2::CENTER_CENTER,
                "Load a skin PNG or add the Minecraft client jar for the default skin.",
                egui::FontId::proportional(12.0),
                c_muted(),
            );
        }
        painter.text(
            egui::pos2(rect.left() + 14.0, rect.bottom() - 14.0),
            egui::Align2::LEFT_BOTTOM,
            "Drag orbit · right-drag pan · scroll zoom · double-click reset",
            egui::FontId::proportional(11.5),
            c_muted(),
        );
        if self.player_auto_timer >= self.player_auto_delay
            && !self.player_lookup_busy
            && self.player_skin.is_some()
            && self.player_texture.is_some()
        {
            if let Some((path, width, height)) = self.player_auto_export.clone()
                && !self.player_auto_export_done
            {
                self.export_player_png_to(&path, width, height);
                self.player_auto_export_done = true;
                self.player_dirty = true;
            }
            let export_ready = self.player_auto_export.is_none() || self.player_auto_export_done;
            if self.player_auto_shot && export_ready {
                self.player_auto_shot = false;
                self.request_view_screenshot(ctx);
            }
        }
        if moving || animating || self.player_lookup_busy || self.player_auto_shot {
            ctx.request_repaint();
        }
    }

    pub(super) fn player_browser_window(&mut self, ctx: &egui::Context) {
        if !self.player_browse_open {
            return;
        }
        let mut open = true;
        let mode = self.player_browse_mode;
        let title = match mode {
            PlayerFileMode::Skin => "Load skin PNG",
            PlayerFileMode::Cape => "Load cape PNG",
        };
        let dir = self.player_browse_dir.clone();
        let mut next_dir: Option<PathBuf> = None;
        let mut load_path: Option<PathBuf> = None;
        egui::Window::new(title)
            .open(&mut open)
            .collapsible(false)
            .resizable(true)
            .default_size([440.0, 380.0])
            .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
            .frame(
                egui::Frame::new()
                    .fill(c_panel())
                    .stroke(egui::Stroke::new(1.0, c_border_soft()))
                    .corner_radius(egui::CornerRadius::same(RADIUS))
                    .inner_margin(egui::Margin::same(14)),
            )
            .show(ctx, |ui| {
                hint(
                    ui,
                    "Skins: 64x64 modern or 64x32 legacy PNG. Capes: 64x32 PNG.",
                );
                ui.horizontal(|ui| {
                    if compact_button(ui, "Up").clicked()
                        && let Some(parent) = dir.parent()
                    {
                        next_dir = Some(parent.to_path_buf());
                    }
                    if compact_button(ui, "Home").clicked() {
                        let home = std::env::var_os("USERPROFILE")
                            .or_else(|| std::env::var_os("HOME"))
                            .map(PathBuf::from);
                        if let Some(home) = home {
                            next_dir = Some(home);
                        }
                    }
                    if compact_button(ui, "Export folder").clicked() {
                        next_dir = Some(default_export_dir());
                    }
                });
                ui.label(
                    egui::RichText::new(dir.display().to_string())
                        .size(11.5)
                        .color(c_muted()),
                );
                ui.horizontal(|ui| {
                    let field_w = (ui.available_width() - 92.0).clamp(120.0, 280.0);
                    let response = text_field(
                        ui,
                        &mut self.player_browse_path,
                        field_w,
                        "Full path to PNG",
                    );
                    let enter = response.lost_focus()
                        && ui.input(|input| input.key_pressed(egui::Key::Enter));
                    if (primary_button_sized(
                        ui,
                        "Load path",
                        !self.player_browse_path.trim().is_empty(),
                        84.0,
                    )
                    .clicked()
                        || enter)
                        && !self.player_browse_path.trim().is_empty()
                    {
                        load_path = Some(PathBuf::from(self.player_browse_path.trim()));
                    }
                });
                ui.separator();
                let mut entries: Vec<(bool, String, PathBuf)> = Vec::new();
                if let Ok(read_dir) = std::fs::read_dir(&dir) {
                    for entry in read_dir.flatten() {
                        let path = entry.path();
                        let name = entry.file_name().to_string_lossy().to_string();
                        if path.is_dir() {
                            entries.push((true, name, path));
                        } else if path
                            .extension()
                            .is_some_and(|extension| extension.eq_ignore_ascii_case("png"))
                        {
                            entries.push((false, name, path));
                        }
                    }
                }
                entries.sort_by(|left, right| {
                    right
                        .0
                        .cmp(&left.0)
                        .then_with(|| left.1.to_lowercase().cmp(&right.1.to_lowercase()))
                });
                egui::ScrollArea::vertical()
                    .max_height(230.0)
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        if entries.is_empty() {
                            hint(ui, "No PNG files or folders here.");
                        }
                        for (is_dir, name, path) in entries {
                            let label = if is_dir {
                                format!("[folder] {name}")
                            } else {
                                name.clone()
                            };
                            if ui.selectable_label(false, label).clicked() {
                                if is_dir {
                                    next_dir = Some(path);
                                } else {
                                    self.player_browse_path = path.display().to_string();
                                    load_path = Some(path);
                                }
                            }
                        }
                    });
            });
        self.player_browse_open = open;
        if let Some(dir) = next_dir {
            self.player_browse_dir = dir;
        }
        if let Some(path) = load_path {
            self.load_player_path(&path, mode, true);
            if !self.player_message_error {
                self.player_browse_open = false;
            }
        }
    }

    pub(super) fn player_panel(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        if self.player_skin_default && self.textures.is_none() && !self.textures_tried {
            self.begin_texture_load(ctx);
        }
        let mut changed = false;
        if !self.player_message.is_empty() {
            let color = if self.player_message_error {
                c_error()
            } else {
                c_muted()
            };
            ui.add(
                egui::Label::new(
                    egui::RichText::new(&self.player_message)
                        .size(11.5)
                        .color(color),
                )
                .wrap(),
            );
            ui.add_space(4.0);
        }
        section_label(ui, "Skin");
        card(ui, |ui| {
            ui.label(
                egui::RichText::new(&self.player_skin_name)
                    .strong()
                    .size(12.5),
            );
            let layout = match &self.player_skin {
                Some(skin) if skin.legacy => "64x32 legacy layout",
                Some(_) => "64x64 modern layout",
                None => "No skin loaded",
            };
            hint(
                ui,
                &format!(
                    "{layout} · {}",
                    if self.player_slim {
                        "slim 3-pixel arms"
                    } else {
                        "classic 4-pixel arms"
                    }
                ),
            );
            ui.add_space(4.0);
            ui.horizontal_wrapped(|ui| {
                if secondary_button(ui, "Load skin PNG...")
                    .on_hover_text("Pick a local 64x64 modern or 64x32 legacy skin PNG.")
                    .clicked()
                {
                    self.open_player_browser(PlayerFileMode::Skin);
                }
                if secondary_button(ui, "Load cape PNG...")
                    .on_hover_text("Pick a 64x32 cape PNG to show behind the body.")
                    .clicked()
                {
                    self.open_player_browser(PlayerFileMode::Cape);
                }
            });
            let has_profile_cape = self.player_profile_cape.is_some();
            let has_loaded_cape = self.player_loaded_cape.is_some();
            if has_profile_cape || has_loaded_cape {
                let source = if has_loaded_cape && has_profile_cape {
                    "Loaded cape PNG (overrides the profile cape)."
                } else if has_loaded_cape {
                    "Loaded cape PNG."
                } else {
                    "Profile cape loaded."
                };
                ui.horizontal_wrapped(|ui| {
                    hint(ui, source);
                    if compact_button(ui, "Clear cape").clicked() {
                        if has_loaded_cape {
                            self.player_loaded_cape = None;
                            self.player_message = if has_profile_cape {
                                "Cleared the loaded cape PNG; the profile cape shows again."
                                    .to_string()
                            } else {
                                "Cape cleared.".to_string()
                            };
                        } else {
                            self.player_profile_cape = None;
                            self.player_message =
                                "Profile cape cleared. Look up the name again to reload it."
                                    .to_string();
                        }
                        self.player_message_error = false;
                        self.player_dirty = true;
                    }
                });
                let cape_shown = check_box(ui, &mut self.player_cape_visible, "Show cape")
                    .on_hover_text("Show the cape in the viewer and in exported PNGs.")
                    .changed();
                if cape_shown {
                    changed = true;
                    self.player_dirty = true;
                }
            }
            ui.add_space(4.0);
            segmented(ui, |ui| {
                if choice_button(ui, !self.player_slim, "Classic arms", 0.0)
                    .on_hover_text("4-pixel-wide arms from the 64x64 skin layout.")
                    .clicked()
                    && self.player_slim
                {
                    self.player_slim = false;
                    self.player_dirty = true;
                    changed = true;
                }
                if choice_button(ui, self.player_slim, "Slim arms", 0.0)
                    .on_hover_text("3-pixel-wide arms, as used by slim skins.")
                    .clicked()
                    && !self.player_slim
                {
                    self.player_slim = true;
                    self.player_dirty = true;
                    changed = true;
                }
            });
            if changed && self.player_skin_default {
                self.apply_default_player_skin();
            }
            if self.player_skin.as_ref().is_some_and(|skin| skin.legacy) {
                hint(
                    ui,
                    "Legacy 64x32 skins mirror the left arm and leg from the right side and only include the hat overlay.",
                );
            }
        });
        section_label(ui, "Username lookup");
        card(ui, |ui| {
            ui.horizontal(|ui| {
                let field_w = (ui.available_width() - 100.0).clamp(100.0, 190.0);
                let response =
                    text_field(ui, &mut self.player_username, field_w, "Minecraft username");
                let enter =
                    response.lost_focus() && ui.input(|input| input.key_pressed(egui::Key::Enter));
                let label = if self.player_lookup_busy {
                    "Looking up..."
                } else {
                    "Look up"
                };
                if (primary_button_sized(ui, label, !self.player_lookup_busy, 88.0).clicked()
                    || enter)
                    && !self.player_lookup_busy
                {
                    self.start_player_lookup();
                }
            });
            hint(
                ui,
                "Asks the Mojang profile APIs for the skin and cape of that name, then caches the downloaded PNGs in the app cache folder. Skins are never bundled with MCSEEDR.",
            );
        });
        section_label(ui, "Pose");
        card(ui, |ui| {
            let idle = check_box(ui, &mut self.player_idle, "Idle animation")
                .on_hover_text(
                    "Slow head look that uses the jar head pitch and yaw formula. Arms and legs stay in the jar zero swing idle pose.",
                )
                .changed();
            if idle {
                changed = true;
                self.player_dirty = true;
            }
            let walk = check_box(ui, &mut self.player_walk, "Walk")
                .on_hover_text(
                    "Walk in place with the jar arm and leg swing, and let the cape lift and sway from the jar cape rotation.",
                )
                .changed();
            if walk {
                changed = true;
                self.player_dirty = true;
            }
            let turntable = check_box(ui, &mut self.player_turntable, "Turntable")
                .on_hover_text("Rotate the player slowly on the spot.")
                .changed();
            if turntable {
                changed = true;
                self.player_dirty = true;
            }
            ui.horizontal_wrapped(|ui| {
                if compact_button(ui, "Front view").clicked() {
                    self.reset_player_camera();
                    self.player_goal_yaw = 180.0;
                    self.player_dirty = true;
                }
                if compact_button(ui, "Reset pose").clicked() {
                    self.player_yaw_angle = 0.0;
                    self.player_time = 0.0;
                    self.player_dirty = true;
                }
                if compact_button(ui, "Reset view").clicked() {
                    self.reset_player_camera();
                    self.player_dirty = true;
                }
            });
            hint(
                ui,
                "Drag orbit · right-drag or Shift-drag pan · scroll zoom · double-click reset",
            );
        });
        section_label(ui, "Export");
        let has_skin = self.player_skin.is_some();
        card(ui, |ui| {
            if secondary_button_enabled(
                ui,
                "Export 1024 x 1024 transparent PNG",
                has_skin,
            )
                .on_hover_text("Renders the current view at 1024x1024 with a transparent background into the MCSEEDR export folder.")
                .clicked()
            {
                self.export_player_png(1024, 1024);
            }
            let ppp = ctx.pixels_per_point().max(1.0);
            let window_size = ctx.content_rect().size();
            let ww = (window_size.x * ppp).round().max(1.0) as usize;
            let wh = (window_size.y * ppp).round().max(1.0) as usize;
            if secondary_button_enabled(
                ui,
                &format!("Export window PNG {ww} x {wh}"),
                has_skin,
            )
            .on_hover_text("Renders the current view at the current window size with a transparent background into the MCSEEDR export folder.")
            .clicked()
            {
                self.export_player_png(ww, wh);
            }
            if !self.player_export_message.is_empty() {
                hint(ui, &self.player_export_message);
            }
            hint(
                ui,
                "Exports use the current skin, cape, pose, turntable angle, orbit, zoom and pan with no background.",
            );
        });
        if changed || self.player_dirty {
            self.save_ui_settings();
        }
    }
}
