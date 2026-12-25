use super::*;
use base64::Engine;
use base64::engine::general_purpose::STANDARD as BASE64;
use mcseedr_core::{ATLAS_SIZE, ActorClip};
use mcseedr_renderer::{
    AtlasPatch, OrbitCamera, PlayerCape, PlayerPose, PlayerSkin, player_clip, render_player,
    write_png_rgba,
};
use std::io::Read;
use std::time::Duration;
use studio::{FACING, Home, START, Subject};

const SHEET: [u32; 2] = [64, 96];
const CORNER: [u32; 2] = [ATLAS_SIZE - SHEET[0], ATLAS_SIZE - SHEET[1]];
const LARGEST_DOWNLOAD: u64 = 4 << 20;
const NO_ACCOUNT: &str = "No Minecraft account has that name.";

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum PlayerFileMode {
    Skin,
    Cape,
}

struct Found {
    name: String,
    skin: PlayerSkin,
    cape: Option<PlayerCape>,
    slim: bool,
    cached: bool,
}

type Shape = (bool, bool, PlayerPose);

#[derive(Default)]
pub(super) struct Player {
    skin: Option<PlayerSkin>,
    own: bool,
    title: String,
    detail: String,
    file_cape: Option<PlayerCape>,
    account_cape: Option<PlayerCape>,
    lookup: Job<(), Found>,
    saving: Job<(), PathBuf>,
    patch: Option<Arc<AtlasPatch>>,
    figure: Option<(Shape, Arc<ActorClip>)>,
    large: bool,
}

fn cache_folder(name: &str) -> PathBuf {
    let plain = |ch: char| {
        if ch.is_ascii_alphanumeric() {
            ch.to_ascii_lowercase()
        } else {
            '_'
        }
    };
    let name: String = name.trim().chars().map(plain).collect();
    default_cache_dir().join("player-skins").join(name)
}

fn cached(name: &str) -> Option<Found> {
    let folder = cache_folder(name);
    let read = |file: &str| std::fs::read(folder.join(file)).ok();
    let profile: serde_json::Value =
        serde_json::from_slice(&read("profile.json").unwrap_or_default()).unwrap_or_default();
    Some(Found {
        name: profile["name"].as_str().unwrap_or(name.trim()).to_string(),
        skin: PlayerSkin::from_png(&read("skin.png")?).ok()?,
        cape: read("cape.png").and_then(|bytes| PlayerCape::from_png(&bytes).ok()),
        slim: profile["slim"].as_bool().unwrap_or(false),
        cached: true,
    })
}

fn fetch(agent: &ureq::Agent, url: &str) -> Result<Vec<u8>, String> {
    let response = agent.get(url).call().map_err(|err| match err {
        ureq::Error::StatusCode(404) => NO_ACCOUNT.to_string(),
        ureq::Error::StatusCode(429) => {
            "Mojang asks for a short break. Try again in a minute.".to_string()
        }
        err => format!("Mojang cannot be reached: {err}"),
    })?;
    let mut bytes = Vec::new();
    response
        .into_body()
        .into_reader()
        .take(LARGEST_DOWNLOAD)
        .read_to_end(&mut bytes)
        .map_err(|err| format!("The download stopped: {err}"))?;
    if bytes.is_empty() {
        return Err(NO_ACCOUNT.to_string());
    }
    Ok(bytes)
}

fn skin_links(profile: &serde_json::Value) -> Option<serde_json::Value> {
    let properties = profile["properties"].as_array()?;
    let textures = properties.iter().find(|item| item["name"] == "textures")?;
    let text = BASE64.decode(textures["value"].as_str()?).ok()?;
    let value: serde_json::Value = serde_json::from_slice(&text).ok()?;
    value["textures"]["SKIN"]["url"]
        .is_string()
        .then(|| value["textures"].clone())
}

fn download(name: &str) -> Result<Found, String> {
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(15)))
        .user_agent(concat!("MCSEEDR/", env!("CARGO_PKG_VERSION")))
        .build()
        .into();
    let json = |url: String| -> Result<serde_json::Value, String> {
        serde_json::from_slice(&fetch(&agent, &url)?)
            .map_err(|err| format!("Mojang sent an answer that cannot be read: {err}"))
    };
    let account = json(format!(
        "https://api.mojang.com/users/profiles/minecraft/{name}"
    ))?;
    let id = account["id"].as_str().ok_or(NO_ACCOUNT)?;
    let profile = json(format!(
        "https://sessionserver.mojang.com/session/minecraft/profile/{id}"
    ))?;
    let links = skin_links(&profile).ok_or("This account has no skin of its own.")?;
    let link = |part: &str| links[part]["url"].as_str().map(str::to_string);
    let skin = fetch(&agent, &link("SKIN").unwrap_or_default())?;
    let cape = link("CAPE").and_then(|url| fetch(&agent, &url).ok());
    let found = Found {
        name: account["name"].as_str().unwrap_or(name).to_string(),
        cape: cape
            .as_deref()
            .and_then(|bytes| PlayerCape::from_png(bytes).ok()),
        slim: links["SKIN"]["metadata"]["model"] == "slim",
        skin: PlayerSkin::from_png(&skin)?,
        cached: false,
    };
    let folder = cache_folder(name);
    if std::fs::create_dir_all(&folder).is_ok() {
        let profile = serde_json::json!({ "id": id, "name": found.name, "slim": found.slim });
        let _ = std::fs::write(folder.join("profile.json"), profile.to_string());
        let _ = std::fs::write(folder.join("skin.png"), &skin);
        let _ = match cape {
            Some(cape) => std::fs::write(folder.join("cape.png"), cape),
            None => std::fs::remove_file(folder.join("cape.png")),
        };
    }
    Ok(found)
}

fn valid_name(name: &str) -> bool {
    let letter = |ch: char| ch.is_ascii_alphanumeric() || ch == '_';
    (1..=16).contains(&name.len()) && name.chars().all(letter)
}

impl Player {
    fn cape(&self) -> Option<&PlayerCape> {
        self.file_cape.as_ref().or(self.account_cape.as_ref())
    }
}

impl McseedrApp {
    fn worn_cape(&self) -> Option<&PlayerCape> {
        self.player
            .cape()
            .filter(|_| self.prefs.player_cape_visible)
    }

    fn player_pose(&self) -> PlayerPose {
        PlayerPose {
            slim: self.prefs.player_slim,
            idle: self.prefs.player_idle,
            walk: self.prefs.player_walk,
        }
    }

    pub(super) fn player_subject(&mut self) -> (Subject, Option<Arc<AtlasPatch>>) {
        if self.player.skin.is_none() {
            self.apply_default_player_skin();
        }
        let (cape, pose) = (self.worn_cape().is_some(), self.player_pose());
        let shape = self.player.skin.as_ref();
        let shape = shape.map(|skin| (skin.legacy, cape, pose));
        if self.player.figure.as_ref().map(|(shape, _)| *shape) != shape {
            self.player.figure = shape.map(|shape| {
                let (legacy, cape, pose) = shape;
                (shape, Arc::new(player_clip(legacy, cape, pose, CORNER)))
            });
        }
        if self.player.patch.is_none()
            && let Some(skin) = &self.player.skin
        {
            let mut rgba = skin.rgba.clone();
            rgba.extend_from_slice(self.player.cape().map_or(&[][..], |cape| &cape.rgba));
            rgba.resize((SHEET[0] * SHEET[1] * 4) as usize, 0);
            self.player.patch = Some(Arc::new(AtlasPatch {
                at: CORNER,
                size: SHEET,
                rgba,
            }));
        }
        let figure = self.player.figure.as_ref();
        let subject = Subject {
            home: Home::Meadow,
            look: "player".into(),
            clip: figure.map(|(_, clip)| clip.clone()),
            lift: 0.0,
        };
        (subject, self.player.patch.clone())
    }

    fn wear(&mut self, skin: PlayerSkin, title: String, detail: &str) {
        self.player.skin = Some(skin);
        self.player.own = true;
        self.player.title = title;
        self.player.detail = detail.to_string();
        self.player.patch = None;
    }

    pub(super) fn load_player_path(&mut self, path: PathBuf, mode: PlayerFileMode) {
        let name = path.file_name().unwrap_or_default().to_string_lossy();
        let bytes = std::fs::read(&path).map_err(|err| err.to_string());
        let result = bytes.and_then(|bytes| match mode {
            PlayerFileMode::Skin => PlayerSkin::from_png(&bytes).map(|skin| {
                self.wear(skin, name.to_string(), "From a file");
                self.prefs.player_skin_path = path.display().to_string();
            }),
            PlayerFileMode::Cape => PlayerCape::from_png(&bytes).map(|cape| {
                self.player.file_cape = Some(cape);
                self.player.patch = None;
                self.prefs.player_cape_visible = true;
            }),
        });
        if let Err(error) = result {
            self.shell.warn(format!("{name}: {error}"));
        }
    }

    pub(super) fn apply_default_player_skin(&mut self) {
        let kept = PathBuf::from(&self.prefs.player_skin_path);
        if !self.player.own && kept.is_file() {
            self.load_player_path(kept, PlayerFileMode::Skin);
        }
        if self.player.own {
            return;
        }
        let bytes = self.textures.as_ref().and_then(|textures| {
            if self.prefs.player_slim {
                textures.player_default_slim.as_deref()
            } else {
                textures.player_default_wide.as_deref()
            }
        });
        self.player.skin = bytes.and_then(|bytes| PlayerSkin::from_png(bytes).ok());
        self.player.title = "Default skin".to_string();
        self.player.detail = format!("From Minecraft {}", self.textures_version);
        self.player.patch = None;
    }

    fn find_player(&mut self, ctx: &egui::Context) {
        let name = self.prefs.player_username.trim().to_string();
        if self.player.lookup.busy() || !valid_name(&name) {
            return;
        }
        self.player.lookup.run(ctx, move |_| {
            download(&name).or_else(|error| cached(&name).ok_or(error))
        });
    }

    fn poll_player(&mut self) {
        match self.player.lookup.poll() {
            Some(Ok(found)) => {
                let source = match (found.cached, found.cape.is_some()) {
                    (true, _) => "Saved copy, Mojang did not answer",
                    (false, true) => "From Mojang, with a cape",
                    (false, false) => "From Mojang",
                };
                let file = cache_folder(&self.prefs.player_username).join("skin.png");
                self.prefs.player_skin_path = file.display().to_string();
                self.prefs.player_slim = found.slim;
                self.player.account_cape = found.cape;
                self.wear(found.skin, found.name, source);
            }
            Some(Err(error)) => self.shell.warn(error),
            None => {}
        }
        match self.player.saving.poll() {
            Some(Ok(path)) => self.shell.say_file("Player picture saved", path),
            Some(Err(error)) => self.shell.warn(error),
            None => {}
        }
    }

    fn save_player(&mut self, ctx: &egui::Context) {
        let Some(skin) = self.player.skin.clone() else {
            return;
        };
        let cape = self.worn_cape().cloned();
        let (pose, clock) = (self.player_pose(), self.studio.clock());
        let (yaw_deg, pitch_deg) = self.studio.angles();
        let camera = OrbitCamera {
            target: [0.0, 0.95, 0.0],
            yaw_deg,
            pitch_deg,
            distance: 6.6,
            fov_y_deg: 20.0,
        };
        let side = if self.player.large { 4096 } else { 1024 };
        let seconds = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |since| since.as_secs());
        let name = sanitize_file_part(&self.player.title);
        let path = default_export_dir().join(format!("player-{name}-{seconds}.png"));
        self.player.saving.run(ctx, move |_| {
            let camera = camera.camera();
            let size = [side as usize; 2];
            let image = render_player(&skin, cape.as_ref(), pose, clock, FACING, &camera, size);
            let folder = path.parent().unwrap_or(Path::new("."));
            std::fs::create_dir_all(folder).map_err(|err| err.to_string())?;
            write_png_rgba(&path, side, side, &image.rgba).map_err(|err| err.to_string())?;
            Ok(path)
        });
    }

    pub(super) fn player_panel(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        self.poll_player();
        let wide = ui.available_width();
        ui.horizontal(|ui| {
            let field = wide - 78.0;
            let edit = text_field(ui, &mut self.prefs.player_username, field, "Minecraft name");
            let entered =
                edit.lost_focus() && ui.input(|input| input.key_pressed(egui::Key::Enter));
            let ready = valid_name(self.prefs.player_username.trim());
            let find = btn("Find")
                .primary()
                .width(70.0)
                .enabled(ready && !self.player.lookup.busy());
            if find.clicked(ui) || entered && ready {
                self.find_player(ctx);
            }
        });
        if self.player.lookup.busy() {
            progress_bar(ui, None, 3.0);
        }
        let card = Row {
            icon: icons::USER.into(),
            title: &self.player.title,
            detail: &self.player.detail,
            on: false,
        };
        let own = self.player.own;
        let back = |ui: &mut egui::Ui| {
            own && icon_btn(icons::X, "Use the default skin")
                .small()
                .clicked(ui)
        };
        if self.player.skin.is_some() && card.show(ui, back).1 {
            self.player = Player::default();
            self.prefs.player_skin_path.clear();
            self.apply_default_player_skin();
        }
        let half = (wide - 8.0) * 0.5;
        ui.horizontal(|ui| {
            let skin = btn("Open skin").icon(icons::FOLDER_OPEN).width(half);
            if skin.tip("A 64x64 or 64x32 PNG").clicked(ui) {
                self.pick(Picked::Skin, ctx);
            }
            let cape = btn("Open cape").icon(icons::FOLDER_OPEN).width(half);
            if cape.tip("A 64x32 PNG").clicked(ui) {
                self.pick(Picked::Cape, ctx);
            }
        });

        section(ui, "Look");
        let arms = [
            (false, "Wide arms", "Arms are four pixels wide"),
            (true, "Slim arms", "Arms are three pixels wide"),
        ];
        if segments(ui, &arms, &mut self.prefs.player_slim, Some(wide)) {
            self.apply_default_player_skin();
        }
        ui.add_enabled_ui(self.player.cape().is_some(), |ui| {
            toggle(ui, &mut self.prefs.player_cape_visible, "Cape", "");
        });
        toggle(
            ui,
            &mut self.prefs.player_idle,
            "Breathe and look around",
            "",
        );
        toggle(ui, &mut self.prefs.player_walk, "Walk", "");
        toggle(ui, &mut self.prefs.turntable, "Turn slowly", "");
        ui.horizontal(|ui| {
            for (label, turn) in [("Front", 0.0), ("Side", 90.0), ("Back", 205.0)] {
                if btn(label).width((wide - 16.0) / 3.0).clicked(ui) {
                    self.prefs.turntable = false;
                    self.studio.aim(START.0 + turn, START.1);
                }
            }
        });

        section(ui, "Picture without background");
        let sizes = [
            (false, "1024 x 1024", "Good for avatars and chat"),
            (true, "4096 x 4096", "Good for prints"),
        ];
        segments(ui, &sizes, &mut self.player.large, Some(wide));
        let save = btn("Save picture").icon(icons::IMAGE).width(wide);
        let ready = self.player.skin.is_some() && !self.player.saving.busy();
        if save.enabled(ready).clicked(ui) {
            self.save_player(ctx);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn skin_links_are_read_from_a_profile() {
        let inner = r#"{"textures":{"SKIN":{"url":"http://a/b","metadata":{"model":"slim"}}}}"#;
        let property = serde_json::json!({ "name": "textures", "value": BASE64.encode(inner) });
        let profile = serde_json::json!({ "id": "1", "properties": [property] });
        let links = skin_links(&profile).expect("the profile has a skin");
        assert_eq!(links["SKIN"]["url"], "http://a/b");
        assert_eq!(links["SKIN"]["metadata"]["model"], "slim");
        assert!(skin_links(&serde_json::json!({ "properties": [] })).is_none());
    }

    #[test]
    fn only_real_names_are_looked_up() {
        assert!(valid_name("Notch_1"));
        for name in ["", "with space", "../../x", "seventeen_letters"] {
            assert!(!valid_name(name), "{name}");
        }
    }

    #[test]
    fn the_player_stays_inside_the_atlas_corner() {
        let pose = PlayerPose {
            slim: false,
            idle: true,
            walk: true,
        };
        let clip = player_clip(false, true, pose, CORNER);
        for layer in &clip.layers {
            let [left, top, width, height] = layer.sheet;
            assert!(left >= CORNER[0] && top >= CORNER[1]);
            assert!(left + width <= ATLAS_SIZE && top + height <= ATLAS_SIZE);
        }
    }
}
