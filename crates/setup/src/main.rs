#![cfg_attr(not(test), windows_subsystem = "windows")]

#[allow(dead_code)]
#[path = "../../ui/src/consent.rs"]
mod consent;
mod install;
#[allow(dead_code)]
#[path = "../../ui/src/theme.rs"]
mod theme;
#[cfg(windows)]
#[path = "../../ui/src/uninstall.rs"]
mod uninstall;
#[allow(dead_code)]
#[path = "../../ui/src/widgets.rs"]
mod widgets;

use consent::*;
use eframe::{egui, egui_wgpu};
use egui_phosphor::regular as icons;
use install::*;
use mcseedr_core::CapabilityLevel;
use mcseedr_core::paths::{default_user_dir, write_text};
use semver::Version;
use serde::de::DeserializeOwned;
use serde_json::{Map, Value};
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::{Arc, mpsc};
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use theme::*;
use widgets::*;

const SIZE: [f32; 2] = [800.0, 540.0];
const SIDE: f32 = 292.0;
const MARGIN: f32 = 26.0;
const LOGO: &[u8] = include_bytes!("../../../assets/branding/app/about-480.png");
const ISLAND: &[u8] = include_bytes!("../../../assets/branding/app/island-600.png");

enum Stage {
    Asking,
    Reading,
    Leaving,
    Working(mpsc::Receiver<Result<Option<String>, Trouble>>),
    Ready(Option<String>),
    Gone,
    Failed(Trouble),
}

struct Setup {
    stage: Stage,
    removing: bool,
    folder: PathBuf,
    before: Option<Version>,
    open: bool,
    looked: f64,
    choices: Choices,
    logo: egui::TextureHandle,
    island: egui::TextureHandle,
}

fn picture(ctx: &egui::Context, name: &str, bytes: &[u8]) -> egui::TextureHandle {
    let image = decode_picture(bytes).unwrap_or_else(egui::ColorImage::example);
    let smooth = egui::TextureOptions::LINEAR.with_mipmap_mode(Some(egui::TextureFilter::Linear));
    ctx.load_texture(name, image, smooth)
}

fn fact(ui: &mut egui::Ui, icon: &str, text: &str) {
    ui.horizontal_top(|ui| {
        ui.label(egui::RichText::new(icon).size(14.0).color(c_accent()));
        note(ui, text);
    });
}

fn muted(ui: &mut egui::Ui, text: impl Into<String>) {
    let text = egui::RichText::new(text).color(c_muted());
    ui.add(egui::Label::new(text).wrap());
}

impl Setup {
    fn new(ctx: &egui::Context, folder: PathBuf, choices: Choices) -> Self {
        Self {
            stage: match only_uninstalls() {
                true => Stage::Leaving,
                false => Stage::Asking,
            },
            removing: only_uninstalls(),
            before: installed(&folder),
            open: is_open(&folder),
            looked: 0.0,
            folder,
            choices,
            logo: picture(ctx, "logo", LOGO),
            island: picture(ctx, "island", ISLAND),
        }
    }

    fn start(&mut self, ctx: &egui::Context) {
        let (tell, hear) = mpsc::channel();
        let (ctx, folder, choices) = (ctx.clone(), self.folder.clone(), self.choices);
        std::thread::spawn(move || {
            let ended = install::install(&folder).map(|()| {
                let kept = keep(&settings_path(), choices);
                kept.err().map(|error| {
                    format!("Your two choices could not be saved ({error}). You can make them in the settings of MCSEEDR.")
                })
            });
            let _ = tell.send(ended);
            ctx.request_repaint();
        });
        self.removing = false;
        self.stage = Stage::Working(hear);
    }

    fn remove(&mut self, ctx: &egui::Context) {
        let (tell, hear) = mpsc::channel();
        let (ctx, folder) = (ctx.clone(), self.folder.clone());
        std::thread::spawn(move || {
            let _ = tell.send(install::uninstall(&folder).map(|()| None));
            ctx.request_repaint();
        });
        self.removing = true;
        self.stage = Stage::Working(hear);
    }

    fn plan(&self) -> (&'static str, String, &'static str) {
        let new = version();
        match &self.before {
            None => (
                "Install MCSEEDR",
                "For your Windows account only, without administrator rights. You get an entry in the Start menu and one on the desktop.".into(),
                "Install",
            ),
            Some(old) if *old < new => (
                "Update MCSEEDR",
                format!("Version {old} is installed. This setup puts {new} in its place. Your settings and saved seeds stay."),
                "Update",
            ),
            Some(old) if *old > new => (
                "Go back to an older version",
                format!("Version {old} is installed, which is newer. This setup puts {new} back in its place. Your settings and saved seeds stay."),
                "Go back",
            ),
            Some(_) => (
                "Repair MCSEEDR",
                format!("Version {new} is already installed. This setup puts its files in place again. Your settings and saved seeds stay."),
                "Repair",
            ),
        }
    }

    fn side(&self, ui: &mut egui::Ui) {
        ui.vertical_centered(|ui| {
            ui.add_space(MARGIN);
            ui.add(egui::Image::new((self.logo.id(), egui::vec2(200.0, 60.5))).alt_text("MCSEEDR"));
            ui.add_space(6.0);
            ui.label(
                egui::RichText::new("World Explorer")
                    .size(13.0)
                    .color(c_muted()),
            );
        });
        let middle = ui.max_rect().center() + egui::vec2(0.0, 34.0);
        let size = egui::vec2(SIDE - 24.0, (SIDE - 24.0) * 441.0 / 600.0);
        egui::Image::new((self.island.id(), size))
            .paint_at(ui, egui::Rect::from_center_size(middle, size));
        ui.painter().text(
            ui.max_rect().center_bottom() - egui::vec2(0.0, MARGIN),
            egui::Align2::CENTER_BOTTOM,
            format!("Version {}", version()),
            egui::FontId::proportional(12.0),
            c_muted(),
        );
    }

    fn ask(&mut self, ui: &mut egui::Ui) {
        let (title, text, _) = self.plan();
        ui.label(bold(title, 21.0));
        ui.add_space(2.0);
        muted(ui, text);
        ui.add_space(16.0);
        ui.label(bold("Two things you decide", 14.0));
        let whose = match self.before {
            Some(_) => "This is what you chose so far.",
            None => "Both are off unless you switch them on.",
        };
        note(
            ui,
            format!("{whose} You can change it later in the settings."),
        );
        ui.add_space(6.0);
        let card = egui::Frame::new()
            .fill(c_card())
            .stroke(egui::Stroke::new(1.0, c_border()))
            .corner_radius(egui::CornerRadius::same(RADIUS))
            .inner_margin(egui::Margin::same(12));
        card.show(ui, |ui| {
            toggle(
                ui,
                &mut self.choices.telemetry,
                "Send usage statistics",
                "",
            );
            note(
                ui,
                format!("When MCSEEDR is started and which features are used, with its version and a random ID. No names, files or seeds. {YOUNG}"),
            );
            ui.add_space(4.0);
            if btn("What is sent").icon(icons::INFO).small().clicked(ui) {
                self.stage = Stage::Reading;
            }
        });
        ui.add_space(8.0);
        card.show(ui, |ui| {
            ui.label("Discord status");
            ui.add_space(4.0);
            let width = ui.available_width();
            segments(ui, &DISCORD, &mut self.choices.discord, Some(width));
            ui.add_space(2.0);
            note(ui, self.choices.discord.promise());
        });
    }

    fn leave(&self, ui: &mut egui::Ui) {
        let Some(version) = &self.before else {
            ui.label(bold("MCSEEDR is not installed", 21.0));
            ui.add_space(2.0);
            muted(
                ui,
                "There is nothing to uninstall for your Windows account. To remove a portable copy, delete its folder.",
            );
            return;
        };
        ui.label(bold("Uninstall MCSEEDR", 21.0));
        ui.add_space(2.0);
        muted(
            ui,
            format!("Version {version} is installed. This removes it from your Windows account."),
        );
        ui.add_space(16.0);
        ui.label(bold("What is removed", 14.0));
        ui.add_space(4.0);
        fact(ui, icons::TRASH, "The program and its updates");
        fact(
            ui,
            icons::TRASH,
            "The entries in the Start menu and on the desktop",
        );
        fact(
            ui,
            icons::TRASH,
            "The entry that opens seed links in MCSEEDR",
        );
        ui.add_space(16.0);
        ui.label(bold("What stays", 14.0));
        ui.add_space(4.0);
        fact(
            ui,
            icons::CHECK,
            "Your Minecraft worlds. They are never touched.",
        );
        let user = default_user_dir();
        if user.is_dir() {
            fact(
                ui,
                icons::CHECK,
                "Your settings and saved seeds, in case you come back. Delete this folder yourself if you want nothing left:",
            );
            ui.add_space(6.0);
            ui.add(
                egui::Label::new(
                    egui::RichText::new(user.display().to_string())
                        .size(12.0)
                        .monospace(),
                )
                .wrap(),
            );
            ui.add_space(6.0);
            let show = btn("Show the folder").icon(icons::FOLDER_OPEN).small();
            if show.clicked(ui) {
                let _ = Command::new("explorer.exe").arg(user).spawn();
            }
        }
    }

    fn read(&self, ui: &mut egui::Ui) {
        ui.label(bold("Usage statistics", 21.0));
        ui.add_space(4.0);
        ui.label("This is sent while they are on:");
        ui.add_space(4.0);
        for text in &SENT[..3] {
            fact(ui, icons::CHECK, text);
            ui.add_space(2.0);
        }
        ui.add_space(6.0);
        fact(ui, icons::PROHIBIT, NEVER_SENT);
        ui.add_space(6.0);
        note(ui, STORED[0]);
        ui.add_space(6.0);
        note(
            ui,
            "The numbers of the seeds you open are a separate switch in the settings of MCSEEDR. This setup leaves it off.",
        );
        ui.add_space(6.0);
        note(ui, STOPPING);
    }

    fn body(&mut self, ui: &mut egui::Ui) {
        match &self.stage {
            Stage::Asking => self.ask(ui),
            Stage::Reading => self.read(ui),
            Stage::Leaving => self.leave(ui),
            Stage::Working(_) => {
                ui.add_space(150.0);
                let title = match self.removing {
                    true => "Removing MCSEEDR",
                    false => "Putting MCSEEDR in place",
                };
                ui.label(bold(title, 21.0));
                ui.add_space(4.0);
                ui.label(egui::RichText::new("This takes a few seconds.").color(c_muted()));
                ui.add_space(14.0);
                progress_bar(ui, None, 8.0);
            }
            Stage::Ready(trouble) => {
                ui.add_space(130.0);
                ui.label(
                    egui::RichText::new(icons::CHECK_CIRCLE)
                        .size(40.0)
                        .color(c_accent()),
                );
                ui.add_space(4.0);
                ui.label(bold("MCSEEDR is ready", 21.0));
                ui.add_space(4.0);
                let text = "You find it in the Start menu and on the desktop. This setup file is no longer needed.";
                muted(ui, text);
                if let Some(trouble) = trouble {
                    ui.add_space(10.0);
                    problem(ui, trouble);
                }
            }
            Stage::Gone => {
                ui.add_space(130.0);
                ui.label(
                    egui::RichText::new(icons::CHECK_CIRCLE)
                        .size(40.0)
                        .color(c_accent()),
                );
                ui.add_space(4.0);
                ui.label(bold("MCSEEDR is removed", 21.0));
                ui.add_space(4.0);
                muted(
                    ui,
                    "Thank you for trying it. Your Minecraft worlds, settings and saved seeds are still there.",
                );
            }
            Stage::Failed(trouble) => {
                ui.add_space(130.0);
                ui.label(
                    egui::RichText::new(icons::WARNING_CIRCLE)
                        .size(40.0)
                        .color(c_error()),
                );
                ui.add_space(4.0);
                ui.label(bold("That did not work", 21.0));
                ui.add_space(4.0);
                ui.add(egui::Label::new(&trouble.text).wrap());
                if trouble.log.is_some() {
                    ui.add_space(4.0);
                    note(
                        ui,
                        "The log says why. A virus scanner that holds the files and a full disk are the most common reasons.",
                    );
                }
            }
        }
    }

    fn buttons(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx().clone();
        let wide = 118.0;
        let mut leave = false;
        match &self.stage {
            Stage::Asking => {
                let (_, _, word) = self.plan();
                if btn(word).primary().width(wide).clicked(ui) {
                    self.start(&ctx);
                }
                leave = btn("Cancel").clicked(ui);
                if self.before.is_some() {
                    ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                        if btn("Uninstall").icon(icons::TRASH).clicked(ui) {
                            self.stage = Stage::Leaving;
                        }
                    });
                }
            }
            Stage::Leaving => {
                if self.before.is_some() && btn("Uninstall").danger().width(wide).clicked(ui) {
                    self.remove(&ctx);
                }
                if only_uninstalls() {
                    let word = match self.before {
                        Some(_) => "Cancel",
                        None => "Close",
                    };
                    leave = btn(word).clicked(ui);
                } else if btn("Back").clicked(ui) {
                    self.stage = Stage::Asking;
                }
            }
            Stage::Reading => {
                if btn("Back").primary().width(wide).clicked(ui) {
                    self.stage = Stage::Asking;
                }
                let page = btn("Privacy page").icon(icons::ARROW_SQUARE_OUT);
                if page.clicked(ui) {
                    ctx.open_url(egui::OpenUrl::new_tab(format!("{WEBSITE}/privacy/")));
                }
            }
            Stage::Working(_) => {}
            Stage::Ready(_) => {
                if btn("Open MCSEEDR").primary().width(wide).clicked(ui) {
                    match open_app(&self.folder) {
                        Ok(()) => leave = true,
                        Err(error) => {
                            let text = format!("Windows did not start MCSEEDR: {error}");
                            self.stage = Stage::Ready(Some(text));
                        }
                    }
                }
                leave |= btn("Close").clicked(ui);
            }
            Stage::Gone => leave = btn("Close").primary().width(wide).clicked(ui),
            Stage::Failed(trouble) => {
                let log = trouble.log.clone();
                if btn("Try again").primary().width(wide).clicked(ui) {
                    self.stage = match self.removing {
                        true => Stage::Leaving,
                        false => Stage::Asking,
                    };
                }
                leave = btn("Close").clicked(ui);
                if let Some(log) = log
                    && btn("Show the log").clicked(ui)
                {
                    let _ = Command::new("notepad.exe").arg(log).spawn();
                }
            }
        }
        if leave {
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        }
    }
}

impl eframe::App for Setup {
    fn ui(&mut self, ui: &mut egui::Ui, _: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        if let Stage::Working(hear) = &self.stage {
            if let Ok(ended) = hear.try_recv() {
                self.stage = match ended {
                    Ok(_) if self.removing => Stage::Gone,
                    Ok(trouble) => Stage::Ready(trouble),
                    Err(trouble) => Stage::Failed(trouble),
                };
                self.before = installed(&self.folder);
            } else if ctx.input(|input| input.viewport().close_requested()) {
                ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            }
        }
        let now = ctx.input(|input| input.time);
        if now - self.looked > 1.0 {
            self.looked = now;
            self.open = is_open(&self.folder);
        }
        ctx.request_repaint_after(Duration::from_secs(1));
        egui::Panel::left("side")
            .exact_size(SIDE)
            .resizable(false)
            .show_separator_line(false)
            .frame(egui::Frame::new().fill(c_bg()))
            .show(ui, |ui| self.side(ui));
        let frame = egui::Frame::new()
            .fill(ui.visuals().panel_fill)
            .inner_margin(egui::Margin::same(MARGIN as i8));
        egui::CentralPanel::default().frame(frame).show(ui, |ui| {
            egui::Panel::bottom("buttons")
                .show_separator_line(false)
                .frame(egui::Frame::new())
                .show(ui, |ui| {
                    if self.open && matches!(self.stage, Stage::Asking | Stage::Leaving) {
                        let text = "MCSEEDR is open. It will be closed.";
                        ui.label(egui::RichText::new(text).size(12.0).color(c_approx()));
                        ui.add_space(6.0);
                    }
                    let row = egui::Layout::right_to_left(egui::Align::Center);
                    ui.allocate_ui_with_layout(
                        egui::vec2(ui.available_width(), CONTROL),
                        row,
                        |ui| self.buttons(ui),
                    );
                });
            egui::CentralPanel::default()
                .frame(egui::Frame::new())
                .show(ui, |ui| self.body(ui));
        });
    }
}

#[cfg(windows)]
fn only_system_libraries() {
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn SetDefaultDllDirectories(flags: u32) -> i32;
    }
    const LOAD_LIBRARY_SEARCH_SYSTEM32: u32 = 0x800;
    unsafe { SetDefaultDllDirectories(LOAD_LIBRARY_SEARCH_SYSTEM32) };
}

fn main() {
    #[cfg(windows)]
    only_system_libraries();
    let mut words = std::env::args_os().skip(1).peekable();
    if !only_uninstalls() {
        if words.peek().is_some() {
            std::process::exit(hand_over(words));
        }
        let Some(folder) = folder() else {
            std::process::exit(hand_over(std::iter::empty()));
        };
        if !show("MCSEEDR Setup", folder) {
            std::process::exit(hand_over(std::iter::empty()));
        }
        return;
    }
    let program = std::env::current_exe().unwrap_or_default();
    let root = words.next().map(PathBuf::from);
    if root.is_none()
        && let Some(root) = around(&program)
        && step_aside(&program, &root).is_ok()
    {
        return;
    }
    let Some(root) = root.or_else(|| around(&program)).or_else(folder) else {
        std::process::exit(1);
    };
    let plainly = !show("MCSEEDR Uninstall", root.clone());
    let code = if plainly { uninstall_plainly(&root) } else { 0 };
    #[cfg(windows)]
    tidy(&program);
    std::process::exit(code);
}

fn show(title: &str, folder: PathBuf) -> bool {
    let mut viewport = egui::ViewportBuilder::default()
        .with_title(title)
        .with_inner_size(SIZE)
        .with_resizable(false)
        .with_maximize_button(false);
    if let Some(icon) = load_icon() {
        viewport = viewport.with_icon(icon);
    }
    let mut wgpu_options = egui_wgpu::WgpuConfiguration::default();
    if let egui_wgpu::WgpuSetup::CreateNew(setup) = &mut wgpu_options.wgpu_setup {
        setup
            .instance_descriptor
            .backend_options
            .dx12
            .shader_compiler = wgpu::Dx12Compiler::Fxc;
    }
    let options = eframe::NativeOptions {
        viewport,
        centered: true,
        renderer: eframe::Renderer::Wgpu,
        wgpu_options,
        ..Default::default()
    };
    let saved = settings(&settings_path());
    let ended = eframe::run_native(
        title,
        options,
        Box::new(move |cc| {
            install_fonts(&cc.egui_ctx);
            apply_theme(&cc.egui_ctx, setting(&saved, "theme"));
            Ok(Box::new(Setup::new(&cc.egui_ctx, folder, choices(&saved))))
        }),
    );
    ended.is_ok()
}
