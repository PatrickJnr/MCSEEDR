use super::*;
use egui::{Align2, Margin, Rect, pos2};
use semver::Version;
use std::fs::{self, File};
use std::io::{Read, Write};
use std::sync::atomic::AtomicU64;
use velopack::bundle::Manifest;
use velopack::locator::{LocationContext, VelopackLocator, auto_locate_app_manifest};
use velopack::sources::UpdateSource;
use velopack::{UpdateCheck, UpdateInfo, UpdateManager, VelopackAsset, VelopackAssetFeed};

const PACKAGE: &str = "GrimTech.MCSEEDR";
const TEST_FEED: Option<&str> = option_env!("MCSEEDR_TEST_FEED");
const RELEASES: &str = match TEST_FEED {
    Some(feed) => feed,
    None => "https://github.com/PatrickJnr/MCSEEDR/releases",
};
const LARGEST_FEED: u64 = 4 << 20;
const LARGEST_PACKAGE: u64 = 500 << 20;
const STALLED: Duration = Duration::from_secs(30);
const WIDE: f32 = 336.0;

const UNREACHABLE: &str = "GitHub cannot be reached. Check your connection and try again.";
const MISSING: &str = "This file is not on GitHub.";
const NOTHING_THERE: &str = "There is no release of MCSEEDR on GitHub yet.";
const STRANGE_HOST: &str = "GitHub pointed to an address that is not its own. MCSEEDR stopped.";
const STOPPED: &str = "The download stopped before it was complete. Try again.";
const CANCELLED: &str = "The download was cancelled.";
const BUSY: &str = "Another window of MCSEEDR is updating it already.";
const DAMAGED: &str =
    "The downloaded file is damaged or was changed on the way. MCSEEDR threw it away.";

fn official(url: &str) -> bool {
    let Ok(uri) = url.parse::<ureq::http::Uri>() else {
        return false;
    };
    let host = uri.host().unwrap_or_default();
    let github = host == "github.com" || host.ends_with(".githubusercontent.com");
    github && uri.scheme_str() == Some("https") && uri.port().is_none()
        || TEST_FEED.is_some_and(|feed| url.starts_with(feed))
}

fn open(url: &str, longest: Duration) -> Result<ureq::Body, String> {
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .user_agent("MCSEEDR")
        .max_redirects(0)
        .max_redirects_will_error(false)
        .timeout_connect(Some(Duration::from_secs(10)))
        .timeout_global(Some(longest))
        .build()
        .into();
    let mut at = url.to_string();
    for _ in 0..5 {
        if !official(&at) {
            return Err(STRANGE_HOST.to_string());
        }
        let response = agent.get(&at).call().map_err(|error| match error {
            ureq::Error::StatusCode(404) => MISSING,
            _ => UNREACHABLE,
        })?;
        if !response.status().is_redirection() {
            return Ok(response.into_body());
        }
        let next = response.headers().get("location");
        at = next
            .and_then(|next| next.to_str().ok())
            .ok_or(UNREACHABLE)?
            .to_string();
    }
    Err(UNREACHABLE.to_string())
}

fn sound(asset: &VelopackAsset) -> bool {
    let plain = |byte: u8| byte.is_ascii_alphanumeric() || b".-_+".contains(&byte);
    asset.PackageId == PACKAGE
        && Version::parse(&asset.Version).is_ok()
        && asset.FileName.starts_with(PACKAGE)
        && asset.FileName.ends_with(".nupkg")
        && asset.FileName.bytes().all(plain)
        && asset.SHA256.len() == 64
        && asset.SHA256.bytes().all(|byte| byte.is_ascii_hexdigit())
        && (1..=LARGEST_PACKAGE).contains(&asset.Size)
}

fn newer(feed: &VelopackAssetFeed, current: &Version) -> Vec<(Version, VelopackAsset)> {
    let mut found: Vec<_> = feed
        .Assets
        .iter()
        .filter(|asset| asset.Type.eq_ignore_ascii_case("Full"))
        .filter_map(|asset| Some((Version::parse(&asset.Version).ok()?, asset.clone())))
        .filter(|(version, _)| version > current)
        .collect();
    found.sort_by(|a, b| b.0.cmp(&a.0));
    found
}

fn wanted(quiet: bool, version: &str, skipped: &str) -> bool {
    !quiet || version != skipped
}

fn intact(file: &Path, asset: &VelopackAsset) -> bool {
    velopack::misc::calculate_sha1_sha256(file)
        .is_ok_and(|(_, sha256)| sha256.eq_ignore_ascii_case(&asset.SHA256))
}

#[derive(Default)]
struct Transfer {
    done: AtomicU64,
    total: AtomicU64,
    stop: AtomicBool,
}

impl Transfer {
    fn begin(&self, total: u64) {
        self.done.store(0, Ordering::Relaxed);
        self.total.store(total, Ordering::Relaxed);
    }

    fn complete(&self) -> bool {
        self.done.load(Ordering::Relaxed) >= self.total.load(Ordering::Relaxed)
    }

    fn stopped(&self) -> bool {
        self.stop.load(Ordering::Relaxed)
    }

    fn copy(&self, asset: &VelopackAsset, to: &Path) -> Result<(), String> {
        if self.stopped() {
            return Err(CANCELLED.to_string());
        }
        if asset.Type.eq_ignore_ascii_case("Full") {
            self.begin(asset.Size);
        }
        let url = format!("{RELEASES}/download/v{}/{}", asset.Version, asset.FileName);
        let (tx, rx) = mpsc::sync_channel::<Result<Vec<u8>, String>>(4);
        thread::spawn(move || {
            let mut body = match open(&url, Duration::from_secs(3600)) {
                Ok(body) => body.into_reader(),
                Err(error) => {
                    let _ = tx.send(Err(error));
                    return;
                }
            };
            loop {
                let mut block = vec![0; 1 << 16];
                let read = body.read(&mut block).map_err(|_| STOPPED.to_string());
                let block = read.map(|length| {
                    block.truncate(length);
                    block
                });
                let over = !block.as_ref().is_ok_and(|block| !block.is_empty());
                if tx.send(block).is_err() || over {
                    return;
                }
            }
        });
        let mut file = File::create(to).map_err(|error| error.to_string())?;
        let mut left = asset.Size;
        let mut heard = Instant::now();
        while left > 0 {
            if self.stopped() {
                return Err(CANCELLED.to_string());
            }
            match rx.recv_timeout(Duration::from_millis(100)) {
                Ok(block) => {
                    let block = block?;
                    if block.is_empty() {
                        return Err(STOPPED.to_string());
                    }
                    file.write_all(&block).map_err(|error| error.to_string())?;
                    let length = block.len() as u64;
                    left = left.saturating_sub(length);
                    self.done.fetch_add(length, Ordering::Relaxed);
                    heard = Instant::now();
                }
                Err(mpsc::RecvTimeoutError::Timeout) if heard.elapsed() < STALLED => {}
                Err(_) => return Err(STOPPED.to_string()),
            }
        }
        Ok(())
    }
}

struct Official {
    feed: VelopackAssetFeed,
    transfer: Arc<Transfer>,
}

impl UpdateSource for Official {
    fn get_release_feed(
        &self,
        _channel: &str,
        _app: &Manifest,
        _staged_user_id: &str,
    ) -> Result<VelopackAssetFeed, velopack::Error> {
        Ok(self.feed.clone())
    }

    fn download_release_entry(
        &self,
        asset: &VelopackAsset,
        local_file: &Path,
        _progress_sender: Option<mpsc::Sender<i16>>,
    ) -> Result<(), velopack::Error> {
        let copied = self.transfer.copy(asset, local_file);
        copied.map_err(velopack::Error::Other)
    }
}

#[derive(Clone)]
struct Plan {
    manager: UpdateManager,
    info: UpdateInfo,
    place: VelopackLocator,
    transfer: Arc<Transfer>,
}

impl Plan {
    fn new(
        manager: UpdateManager,
        feed: &VelopackAssetFeed,
        transfer: Arc<Transfer>,
    ) -> Result<Self, velopack::Error> {
        let UpdateCheck::UpdateAvailable(info) = manager.check_for_updates()? else {
            return Err(velopack::Error::Other(NOTHING_THERE.to_string()));
        };
        let mut plan = Self {
            manager,
            info: *info,
            place: auto_locate_app_manifest(LocationContext::FromCurrentExe)?,
            transfer,
        };
        let published = plan.info.BaseRelease.as_ref().is_some_and(|base| {
            let file = plan.place.get_packages_dir().join(&base.FileName);
            let mut assets = feed.Assets.iter();
            assets.any(|asset| asset.Version == base.Version && intact(&file, asset))
        });
        if !published || plan.size() > plan.info.TargetFullRelease.Size {
            plan.info.DeltasToTarget.clear();
        }
        Ok(plan)
    }

    fn size(&self) -> u64 {
        let deltas = &self.info.DeltasToTarget;
        if deltas.is_empty() {
            self.info.TargetFullRelease.Size
        } else {
            deltas.iter().map(|delta| delta.Size).sum()
        }
    }

    fn fetch(&self) -> Result<(), String> {
        let target = &self.info.TargetFullRelease;
        let packages = self.place.get_packages_dir();
        let file = packages.join(&target.FileName);
        let alone = self.place.try_get_exclusive_lock().map_err(|_| BUSY)?;
        if file.exists() && !intact(&file, target) {
            fs::remove_file(&file).map_err(|error| error.to_string())?;
        }
        drop(alone);
        let result = self.manager.download_updates(&self.info, None);
        if let Ok(_alone) = self.place.try_get_exclusive_lock() {
            let entries = fs::read_dir(packages).into_iter().flatten().flatten();
            for path in entries.map(|entry| entry.path()) {
                if path.extension().is_some_and(|kind| kind == "partial") {
                    let _ = fs::remove_file(path);
                }
            }
        }
        result.map_err(|error| match error {
            velopack::Error::ChecksumInvalid(..) | velopack::Error::SizeInvalid(..) => {
                DAMAGED.to_string()
            }
            error => error.to_string(),
        })
    }

    fn install(&self) -> Result<(), String> {
        let nothing: [&str; 0] = [];
        self.manager
            .wait_exit_then_apply_updates(&self.info, false, true, nothing)
            .map_err(|error| error.to_string())
    }
}

struct Offer {
    version: String,
    current: String,
    size: u64,
    notes: String,
    plan: Option<Plan>,
}

fn look() -> Result<Option<Offer>, String> {
    let page = format!("{RELEASES}/latest/download/releases.win.json");
    let body = open(&page, Duration::from_secs(20)).map_err(|error| match error.as_str() {
        MISSING => NOTHING_THERE.to_string(),
        _ => error,
    })?;
    let bytes = body
        .into_with_config()
        .limit(LARGEST_FEED)
        .read_to_vec()
        .map_err(|_| UNREACHABLE)?;
    let mut feed: VelopackAssetFeed =
        serde_json::from_slice(&bytes).map_err(|_| "The answer from GitHub cannot be read.")?;
    feed.Assets.retain(sound);
    let transfer = Arc::new(Transfer::default());
    let source = Official {
        feed: feed.clone(),
        transfer: transfer.clone(),
    };
    let manager = UpdateManager::new(source, None, None).ok();
    let current = match &manager {
        Some(manager) => manager.get_current_version(),
        None => Version::parse(env!("CARGO_PKG_VERSION")).map_err(|error| error.to_string())?,
    };
    let newer = newer(&feed, &current);
    let Some((version, target)) = newer.first() else {
        return Ok(None);
    };
    let plan = manager
        .map(|manager| Plan::new(manager, &feed, transfer))
        .transpose()
        .map_err(|error| error.to_string())?;
    let notes = newer.iter().map(|(_, asset)| asset.NotesMarkdown.trim());
    Ok(Some(Offer {
        version: version.to_string(),
        current: current.to_string(),
        size: plan.as_ref().map_or(target.Size, Plan::size),
        notes: notes.collect::<Vec<_>>().join("\n"),
        plan,
    }))
}

fn release_page(version: &str) -> String {
    format!("{RELEASES}/tag/v{version}")
}

#[derive(Default)]
pub(super) struct Updates {
    look: Job<(), Option<Offer>>,
    quiet: bool,
    offer: Option<Offer>,
    fetch: Job<(), ()>,
    trouble: String,
    notes: bool,
}

impl Updates {
    pub(super) fn looking(&self) -> bool {
        self.look.busy()
    }
}

fn show_notes(ui: &mut egui::Ui, notes: &str) {
    for line in notes.lines().map(str::trim).filter(|line| !line.is_empty()) {
        let line = line.replace('`', "");
        if let Some(title) = line.strip_prefix('#') {
            section(ui, title.trim_start_matches('#').trim());
        } else if let Some(item) = line.strip_prefix("- ") {
            ui.horizontal_top(|ui| {
                note(ui, "·");
                note(ui, item);
            });
        } else {
            note(ui, line);
        }
    }
}

impl McseedrApp {
    pub(super) fn welcome_new_version(&mut self) {
        let version = env!("CARGO_PKG_VERSION");
        self.shell.say_link(
            format!("MCSEEDR is now version {version}."),
            release_page(version),
        );
    }

    pub(super) fn check_updates(&mut self, quiet: bool, ctx: &egui::Context) {
        if self.updates.look.busy() || self.updates.fetch.busy() {
            return;
        }
        self.updates.quiet = quiet;
        self.updates.look.run(ctx, |_| look());
    }

    pub(super) fn poll_updates(&mut self, ctx: &egui::Context) {
        let quiet = self.updates.quiet;
        let loading = self.updates.fetch.busy();
        match self.updates.look.poll() {
            Some(Ok(Some(offer)))
                if !loading && wanted(quiet, &offer.version, &self.prefs.skipped_update) =>
            {
                self.updates.trouble.clear();
                self.updates.offer = Some(offer);
            }
            Some(Ok(None)) if !quiet => {
                let current = env!("CARGO_PKG_VERSION");
                self.shell
                    .say(format!("{current} is the newest version of MCSEEDR."));
            }
            Some(Err(error)) if !quiet => self.shell.warn(error),
            _ => {}
        }
        let offer = self.updates.offer.as_ref();
        let Some(plan) = offer.and_then(|offer| offer.plan.as_ref()) else {
            return;
        };
        let waiting = plan.transfer.complete() && self.exports.running();
        if waiting && !plan.transfer.stopped() {
            return;
        }
        let Some(result) = self.updates.fetch.poll() else {
            return;
        };
        if plan.transfer.stopped() {
            return;
        }
        match result.and_then(|()| plan.install()) {
            Ok(()) => ctx.send_viewport_cmd(egui::ViewportCommand::Close),
            Err(error) => self.updates.trouble = error,
        }
    }

    pub(super) fn update_notice(&mut self, ctx: &egui::Context, window: Rect) {
        let Some(offer) = self.updates.offer.take() else {
            return;
        };
        let mut keep = true;
        let beside = if self.applied_cut.is_some() {
            72.0
        } else {
            0.0
        };
        let at = pos2(window.right() - MARGIN - beside, TOP);
        let margin = Margin::symmetric(14, 12);
        let room = self.free_rect(window).width() - beside - 28.0;
        float(ctx, "update", Align2::RIGHT_TOP, at, margin, |ui| {
            ui.set_width(WIDE.min(room));
            ui.label(bold(format!("MCSEEDR {} is out", offer.version), 15.0));
            match &offer.plan {
                Some(plan) if self.updates.fetch.busy() => self.update_progress(ui, plan),
                _ => keep = self.update_choices(ui, ctx, &offer, window),
            }
        });
        if keep {
            self.updates.offer = Some(offer);
        }
    }

    fn update_progress(&mut self, ui: &mut egui::Ui, plan: &Plan) {
        let read = |count: &AtomicU64| count.load(Ordering::Relaxed);
        let done = read(&plan.transfer.done).min(read(&plan.transfer.total));
        let total = read(&plan.transfer.total).max(1);
        let size = |bytes: u64| bytes as f64 / 1_048_576.0;
        let loading = !plan.transfer.complete();
        let waiting = self.exports.running();
        if loading {
            let [done, total] = [done, total].map(size);
            note(ui, format!("Downloading {done:.1} of {total:.1} MB"));
        } else if waiting {
            note(ui, "MCSEEDR restarts when the export is finished.");
        } else {
            note(ui, "Checking the download. MCSEEDR restarts in a moment.");
        }
        let part = loading.then(|| (size(done) / size(total)) as f32);
        progress_bar(ui, part, 6.0);
        ui.add_space(2.0);
        let text = if plan.transfer.stopped() {
            "Cancelling"
        } else {
            "Cancel"
        };
        if btn(text)
            .enabled((loading || waiting) && !plan.transfer.stopped())
            .clicked(ui)
        {
            plan.transfer.stop.store(true, Ordering::Relaxed);
        }
    }

    fn update_choices(
        &mut self,
        ui: &mut egui::Ui,
        ctx: &egui::Context,
        offer: &Offer,
        window: Rect,
    ) -> bool {
        let mut keep = true;
        note(
            ui,
            format!(
                "You have {}. The download is {}.",
                offer.current,
                size_text(offer.size)
            ),
        );
        if !self.updates.trouble.is_empty() {
            problem(ui, &self.updates.trouble);
            note(ui, format!("{} is still in place.", offer.current));
        }
        if offer.plan.is_none() {
            note(
                ui,
                "This copy cannot update itself. Get the new version from the download page.",
            );
        }
        ui.horizontal(|ui| {
            let open = self.updates.notes;
            let icon = if open {
                icons::CARET_DOWN
            } else {
                icons::CARET_RIGHT
            };
            if !offer.notes.is_empty() && btn("What is new").icon(icon).small().clicked(ui) {
                self.updates.notes = !open;
            }
            if btn("On GitHub")
                .icon(icons::ARROW_SQUARE_OUT)
                .small()
                .clicked(ui)
            {
                ctx.open_url(egui::OpenUrl::new_tab(release_page(&offer.version)));
            }
        });
        if self.updates.notes && !offer.notes.is_empty() {
            egui::ScrollArea::vertical()
                .max_height((window.height() - 420.0).clamp(90.0, 320.0))
                .show(ui, |ui| show_notes(ui, &offer.notes));
        }
        ui.add_space(4.0);
        ui.horizontal_wrapped(|ui| {
            match &offer.plan {
                Some(plan)
                    if btn("Update and restart")
                        .primary()
                        .tip("Closes every open window of MCSEEDR and opens the new version")
                        .clicked(ui) =>
                {
                    self.updates.trouble.clear();
                    plan.transfer.stop.store(false, Ordering::Relaxed);
                    plan.transfer.begin(offer.size);
                    let plan = plan.clone();
                    self.updates.fetch.run(ctx, move |_| plan.fetch());
                }
                None if btn("Download page").primary().clicked(ui) => {
                    let page = format!("{}/download/", telemetry::WEBSITE);
                    ctx.open_url(egui::OpenUrl::new_tab(page));
                }
                _ => {}
            }
            if btn("Later").clicked(ui) {
                keep = false;
            }
            if btn("Skip this version")
                .tip("Shows no notice until the version after this one")
                .clicked(ui)
            {
                self.prefs.skipped_update.clone_from(&offer.version);
                keep = false;
            }
        });
        keep
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn asset(kind: &str, version: &str) -> VelopackAsset {
        VelopackAsset {
            PackageId: PACKAGE.to_string(),
            Version: version.to_string(),
            Type: kind.to_string(),
            FileName: format!("{PACKAGE}-{version}-{}.nupkg", kind.to_lowercase()),
            SHA256: "a1".repeat(32),
            Size: 1000,
            ..VelopackAsset::default()
        }
    }

    fn feed(assets: &[(&str, &str)]) -> VelopackAssetFeed {
        let mut feed = VelopackAssetFeed::default();
        for (kind, version) in assets {
            feed.Assets.push(asset(kind, version));
        }
        feed
    }

    #[test]
    fn only_a_higher_full_version_is_offered() {
        let current = Version::new(0, 9, 0);
        let offered = |assets: &[(&str, &str)]| {
            let found = newer(&feed(assets), &current);
            found
                .iter()
                .map(|(version, _)| version.to_string())
                .collect::<Vec<_>>()
        };
        let mixed = [("Full", "0.9.1"), ("Full", "0.10.0"), ("Full", "0.8.0")];
        assert_eq!(offered(&mixed), ["0.10.0", "0.9.1"]);
        assert!(offered(&[]).is_empty());
        assert!(offered(&[("Full", "0.9.0"), ("Full", "0.8.9")]).is_empty());
        assert!(offered(&[("Delta", "1.0.0")]).is_empty());
        assert!(offered(&[("Full", "0.9.0-beta.1")]).is_empty());
        assert!(offered(&[("Full", "newest")]).is_empty());
    }

    #[test]
    fn feed_entries_that_look_wrong_are_ignored() {
        assert!(sound(&asset("Full", "1.0.0")));
        assert!(sound(&asset("Delta", "1.0.0")));
        let spoilt: [fn(&mut VelopackAsset); 9] = [
            |asset| asset.PackageId = "Another.App".to_string(),
            |asset| asset.Version = "1.0".to_string(),
            |asset| asset.Version = "1.0.0/../../other".to_string(),
            |asset| asset.FileName = format!("{PACKAGE}/../../run.nupkg"),
            |asset| asset.FileName = format!("..\\{PACKAGE}.nupkg"),
            |asset| asset.FileName = format!("{PACKAGE}-1.0.0.exe"),
            |asset| asset.SHA256 = String::new(),
            |asset| asset.SHA256 = "zz".repeat(32),
            |asset| asset.Size = LARGEST_PACKAGE + 1,
        ];
        for spoil in spoilt {
            let mut asset = asset("Full", "1.0.0");
            spoil(&mut asset);
            assert!(!sound(&asset), "{asset:?}");
        }
    }

    #[test]
    fn only_github_over_https_is_contacted() {
        assert!(official(RELEASES));
        assert!(official(
            "https://release-assets.githubusercontent.com/file?sig=a"
        ));
        for url in [
            "http://github.com/PatrickJnr/MCSEEDR/releases",
            "https://github.com.example.org/file",
            "https://github.com@example.org/file",
            "https://github.com:8443/file",
            "https://example.org/github.com",
            "https://evilgithubusercontent.com/file",
            "ftp://github.com/file",
            "//github.com/file",
            "/PatrickJnr/MCSEEDR",
            "",
        ] {
            assert!(!official(url), "{url}");
        }
    }

    #[test]
    fn a_skipped_version_stays_quiet_until_the_next_one() {
        assert!(wanted(true, "0.2.0", ""));
        assert!(!wanted(true, "0.2.0", "0.2.0"));
        assert!(wanted(true, "0.3.0", "0.2.0"));
        assert!(wanted(false, "0.2.0", "0.2.0"));
    }

    #[test]
    fn a_changed_or_missing_file_is_not_intact() {
        let file = std::env::temp_dir().join(format!("mcseedr-intact-{}", std::process::id()));
        fs::write(&file, b"MCSEEDR").unwrap();
        let mut asset = asset("Full", "1.0.0");
        assert!(!intact(&file, &asset));
        asset.SHA256 = velopack::misc::calculate_sha1_sha256(&file).unwrap().1;
        assert!(sound(&asset) && intact(&file, &asset));
        fs::write(&file, b"MCSEEDR.").unwrap();
        assert!(!intact(&file, &asset));
        fs::remove_file(&file).unwrap();
        assert!(!intact(&file, &asset));
    }

    #[test]
    fn the_installer_stays_away_from_the_user_data() {
        let user = saved_seeds::default_user_dir();
        assert!(!user.ends_with(PACKAGE));
        let script = include_str!("../../../tools/package-windows.ps1");
        assert!(script.contains(&format!("'{PACKAGE}'")));
    }
}
