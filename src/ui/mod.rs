mod advanced;
mod standard;
pub mod theme;
mod widgets;

use crate::combine::Combined;
use crate::detect::FormatReport;
use crate::flow::{self, Backup, Written};
use crate::gw::{self, Info, Tool};
use crate::install;
use crate::settings::{Drive, Look, Settings};
use crate::task::{Ctx, Event, Res, Stop, Task};
use crate::update::{self, Updater};
use egui::{Align, Layout, RichText, Ui};
use std::path::PathBuf;
use theme::Palette;
use widgets::{primary, segments, strong, DiskMap};

pub enum Done {
    Tool(Option<Tool>, Info),
    Installed(Tool, Info),
    Info(Info),
    Drive(Drive),
    Format(Drive, FormatReport),
    Backup(Backup),
    Written(Written),
    Combined(Box<Combined>),
    Command(String),
}

/// What the last job came to, shown until the next one starts.
pub enum Outcome {
    None,
    Backup(Box<Backup>),
    Written(Written),
    Combined(Box<Combined>),
    Ok(String),
    Error(String),
}

pub enum Confirmed {
    Write,
    Backup,
    Combine,
    Command(Vec<String>),
}

pub struct Dialog {
    title: String,
    body: String,
    /// The user must tick this sentence before continuing.
    tick: Option<String>,
    ticked: bool,
    ok: String,
    then: Confirmed,
}

pub enum ToolState {
    Looking,
    Missing,
    Ready(Tool),
}

pub struct App {
    s: Settings,
    saved: String,
    tool: ToolState,
    info: Info,
    task: Option<Task<Done>>,
    job: String,
    stage: String,
    console: Vec<String>,
    map: DiskMap,
    outcome: Outcome,
    dialog: Option<Dialog>,
    about: bool,
    updater: Option<Updater>,
    std: standard::State,
    adv: advanced::State,
}

fn device_info(c: &Ctx) -> Res<Info> {
    // "Not found" is an answer here, not an error.
    match c.gw_raw(&["info".into()]) {
        Ok((t, _)) => Ok(gw::parse_info(&t)),
        Err(e) => Err(e),
    }
}

impl App {
    pub fn new(cc: &eframe::CreationContext) -> Self {
        egui_extras::install_image_loaders(&cc.egui_ctx);
        theme::install(&cc.egui_ctx);
        let s = Settings::load();
        let mut app = App {
            saved: String::new(),
            tool: ToolState::Looking,
            info: Info::default(),
            task: None,
            job: String::new(),
            stage: String::new(),
            console: vec![],
            map: DiskMap::default(),
            outcome: Outcome::None,
            dialog: None,
            about: false,
            updater: Updater::start(),
            std: standard::State::new(&s),
            adv: advanced::State::default(),
            s,
        };
        app.saved = serde_json::to_string(&app.s).unwrap_or_default();
        app.map.reset(80, 2);
        app.look_for_tool(&cc.egui_ctx);
        app
    }

    fn busy(&self) -> bool {
        self.task.is_some()
    }

    fn start(&mut self, ctx: &egui::Context, job: &str, f: impl FnOnce(&Ctx) -> Res<Done> + Send + 'static) {
        if self.busy() {
            return;
        }
        let path = if let ToolState::Ready(t) = &self.tool { t.path.clone() } else { PathBuf::new() };
        let c = ctx.clone();
        self.job = job.into();
        self.stage = job.into();
        self.outcome = Outcome::None;
        self.task = Some(Task::spawn(path, self.s.device.clone(), move || c.request_repaint(), f));
    }

    fn look_for_tool(&mut self, ctx: &egui::Context) {
        self.tool = ToolState::Looking;
        let custom = self.s.gw_path.clone();
        self.start(ctx, "Looking for the Greaseweazle tools", move |c| {
            let Some(t) = gw::locate(custom.as_deref()) else { return Ok(Done::Tool(None, Info::default())) };
            let c = c.with_gw(&t.path);
            c.stage("Checking for a Greaseweazle");
            let i = device_info(&c)?;
            Ok(Done::Tool(Some(t), i))
        });
    }

    fn refresh_device(&mut self, ctx: &egui::Context) {
        self.start(ctx, "Checking for a Greaseweazle", |c| Ok(Done::Info(device_info(c)?)));
    }

    fn install_tool(&mut self, ctx: &egui::Context) {
        self.start(ctx, "Installing the Greaseweazle tools", |c| {
            let t = install::install(c)?;
            let c = c.with_gw(&t.path);
            Ok(Done::Installed(t, device_info(&c)?))
        });
    }

    fn poll(&mut self) {
        let Some(t) = &self.task else { return };
        let result = t.finished();
        for e in t.rx.try_iter() {
            match e {
                Event::Stage(s) => self.stage = s,
                Event::Map(c, h) => self.map.reset(c, h),
                Event::MapUnder(c, first) => {
                    self.map.reset(c, 1);
                    self.map.under = Some(first);
                }
                Event::Command(c) => self.console.push(format!("$ {c}")),
                Event::Line(l) => self.console.push(l),
                Event::Track(t) => self.map.set(t),
            }
        }
        if self.console.len() > 20_000 {
            self.console.drain(..5_000);
        }
        let Some(r) = result else { return };
        self.task = None;
        self.map.current = None;
        match r {
            Ok(Done::Tool(None, _)) => self.tool = ToolState::Missing,
            Ok(Done::Tool(Some(t), i) | Done::Installed(t, i)) => {
                self.tool = ToolState::Ready(t);
                self.info = i;
            }
            Ok(Done::Info(i)) => self.info = i,
            Ok(Done::Drive(d)) => self.set_drive(d),
            Ok(Done::Format(d, r)) => {
                self.set_drive(d);
                self.set_format(r);
            }
            Ok(Done::Backup(mut b)) => {
                self.set_drive(b.drive.clone());
                if let Some(r) = b.report.take() {
                    self.set_format(r);
                }
                self.std.unfinished = b.unfinished.clone();
                self.outcome = Outcome::Backup(Box::new(b));
            }
            Ok(Done::Written(w)) => {
                self.set_drive(w.drive.clone());
                self.outcome = Outcome::Written(w);
            }
            Ok(Done::Combined(c)) => self.outcome = Outcome::Combined(c),
            Ok(Done::Command(m)) => self.outcome = Outcome::Ok(m),
            Err(Stop::Cancelled) => {
                self.outcome = Outcome::Ok("Stopped.".into());
                if matches!(self.tool, ToolState::Looking) {
                    self.tool = ToolState::Missing;
                }
            }
            Err(Stop::Failed(m)) => {
                if matches!(self.tool, ToolState::Looking) {
                    self.tool = ToolState::Missing;
                }
                self.outcome = Outcome::Error(m);
            }
        }
    }

    fn set_drive(&mut self, d: Drive) {
        self.s.values.insert("drive".into(), d.unit.clone());
        self.s.drive = d;
    }

    fn set_format(&mut self, r: FormatReport) {
        self.adv.apply(&mut self.s, &r);
        self.std.format = r.id.into();
        self.std.under &= r.under.is_some();
        self.std.report = Some(r);
    }

    fn detect_drive(&mut self, ctx: &egui::Context) {
        let m = self.s.drive.media;
        self.start(ctx, "Checking your drive", move |c| Ok(Done::Drive(crate::detect::drive(c, m)?)));
    }

    fn detect_format(&mut self, ctx: &egui::Context) {
        let d = self.s.drive.clone();
        self.start(ctx, "Recognising the disk", move |c| {
            let (d, r) = flow::detect_all(c, d)?;
            Ok(Done::Format(d, r))
        });
    }

    fn run_command(&mut self, ctx: &egui::Context, args: Vec<String>) {
        if matches!(args.first().map(String::as_str), Some("read" | "write" | "erase" | "convert")) {
            self.map.reset(self.s.drive.tracks, 2);
        }
        self.start(ctx, "Running gw", move |c| {
            let t = c.gw(&args)?;
            let last = t.lines().map(str::trim).rfind(|l| !l.is_empty()).unwrap_or("Done.").to_string();
            Ok(Done::Command(last))
        });
    }

    fn header(&mut self, ui: &mut Ui) {
        let p = Palette::of(ui.ctx());
        ui.allocate_ui_with_layout(egui::vec2(ui.available_width(), 36.0), Layout::left_to_right(Align::Center), |ui| {
            ui.label(RichText::new("GUIWeazle").family(theme::semi()).size(18.0));
            ui.add_space(10.0);
            let mut adv = self.s.advanced;
            if segments(ui, &mut adv, &[(false, "Standard"), (true, "Advanced")]) {
                self.s.advanced = adv;
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if self.updater.as_ref().is_some_and(Updater::waiting) {
                    widgets::dim(ui, "Update will install when this job ends");
                }
                ui.menu_button("Settings", |ui| self.settings_menu(ui));
                if matches!(self.tool, ToolState::Ready(_)) {
                    if ui.add_enabled(!self.busy(), egui::Button::new("Check again")).on_hover_text("Look for the Greaseweazle again after plugging it in").clicked() {
                        let c = ui.ctx().clone();
                        self.refresh_device(&c);
                    }
                    let (col, t) = if self.info.connected { (p.good, format!("{} connected", self.info.model)) } else { (p.bad, "Greaseweazle not connected".to_string()) };
                    let r = ui.label(t);
                    if self.info.connected {
                        r.on_hover_text(format!("Firmware {}\nPort {}\ngw {}", self.info.firmware, self.info.port, self.info.host_tools));
                    }
                    let (dot, _) = ui.allocate_exact_size(egui::vec2(10.0, 10.0), egui::Sense::hover());
                    ui.painter().circle_filled(dot.center(), 4.5, col);
                }
            });
        });
    }

    fn settings_menu(&mut self, ui: &mut Ui) {
        ui.set_min_width(300.0);
        ui.spacing_mut().button_padding = egui::vec2(10.0, 5.0);
        ui.spacing_mut().item_spacing.y = 8.0;
        ui.label(strong("Appearance"));
        segments(ui, &mut self.s.look, &[(Look::System, "Automatic"), (Look::Light, "Light"), (Look::Dark, "Dark")]);
        ui.separator();
        ui.label(strong("Greaseweazle tools"));
        if let ToolState::Ready(t) = &self.tool {
            widgets::dim(ui, format!("Version {}\n{}", self.info.host_tools, t.path.display()));
        }
        if ui.button("Use a different gw…").clicked() {
            if let Some(f) = rfd::FileDialog::new().set_title("Choose the gw program").pick_file() {
                self.s.gw_path = Some(f);
                let c = ui.ctx().clone();
                self.look_for_tool(&c);
            }
            ui.close();
        }
        if self.s.gw_path.is_some() && ui.button("Find gw automatically").clicked() {
            self.s.gw_path = None;
            let c = ui.ctx().clone();
            self.look_for_tool(&c);
            ui.close();
        }
        ui.separator();
        ui.label(strong("Device port"));
        widgets::text_field(ui, &mut self.s.device, 1, |e| e.hint_text("Automatic").desired_width(280.0)).on_hover_text("Only needed with more than one Greaseweazle connected");
        ui.separator();
        ui.label(strong("Updates"));
        if let Some(u) = &self.updater {
            let mut on = u.automatic();
            if ui.checkbox(&mut on, "Check for updates every day").changed() {
                u.set_automatic(on);
            }
            if ui.button("Check for updates").clicked() {
                u.check();
                ui.close();
            }
        } else {
            ui.hyperlink_to("See the latest version", update::RELEASES);
        }
        ui.separator();
        if ui.button("About GUIWeazle").clicked() {
            self.about = true;
            ui.close();
        }
    }

    fn setup_screen(&mut self, ui: &mut Ui) {
        let ctx = ui.ctx().clone();
        ui.add_space(70.0);
        ui.vertical_centered(|ui| {
            ui.set_max_width(560.0);
            widgets::card(ui, |ui| ui.with_layout(Layout::top_down(Align::Min), |ui| {
                ui.spacing_mut().item_spacing.y = 12.0;
                if self.busy() {
                    ui.heading(&self.job);
                    ui.horizontal(|ui| {
                        ui.spinner();
                        ui.label(&self.stage);
                    });
                    if self.job.starts_with("Installing") {
                        widgets::dim(ui, "This takes about a minute.");
                        if ui.button("Stop").clicked() {
                            self.task.iter().for_each(Task::cancel);
                        }
                    }
                    return;
                }
                ui.heading("Set up the Greaseweazle tools");
                ui.label("GUIWeazle uses \"gw\", the free program made for the Greaseweazle, to talk to your drive. It isn't on this computer yet.");
                if let Outcome::Error(e) = &self.outcome {
                    ui.colored_label(Palette::of(&ctx).bad, e);
                }
                let compiler = install::have_compiler();
                if !compiler {
                    ui.label("First, your Mac needs Apple's free command line tools. When Apple's installer has finished, come back here.");
                    if primary(ui, "Get Apple's tools", 14.0, true).clicked() {
                        if let Err(e) = install::open_compiler_installer() {
                            self.outcome = Outcome::Error(e);
                        }
                    }
                }
                ui.horizontal(|ui| {
                    if compiler && primary(ui, "Install the tools", 14.0, true).clicked() {
                        self.install_tool(&ctx);
                    }
                    if ui.button("Look again").clicked() {
                        self.look_for_tool(&ctx);
                    }
                    if ui.button("I already have gw…").clicked() {
                        if let Some(f) = rfd::FileDialog::new().set_title("Choose the gw program").pick_file() {
                            self.s.gw_path = Some(f);
                            self.look_for_tool(&ctx);
                        }
                    }
                });
                widgets::dim(ui, format!("Installing downloads version {} from the official Greaseweazle project into GUIWeazle's own folder. Nothing else on your computer changes.", install::VERSION));
            }));
        });
    }

    fn about(&mut self, ctx: &egui::Context) {
        if !self.about {
            return;
        }
        let frame = egui::Frame::window(&ctx.global_style()).inner_margin(egui::Margin::same(24));
        let r = egui::Modal::new(egui::Id::unique("about")).frame(frame).show(ctx, |ui| {
            ui.set_width(360.0);
            ui.vertical_centered(|ui| {
                ui.add(egui::Image::new(egui::include_image!("../../assets/icon-256.png")).fit_to_exact_size(egui::vec2(96.0, 96.0)));
                ui.label(strong("GUIWeazle").size(22.0));
                widgets::dim(ui, format!("Version {}", env!("CARGO_PKG_VERSION")));
                ui.add_space(6.0);
                ui.label("Made by Beta Design");
                ui.hyperlink_to("www.betagrafico.com", "https://www.betagrafico.com");
                ui.add_space(6.0);
                widgets::dim(ui, "Uses the Greaseweazle tools by Keir Fraser. GUIWeazle is an independent project.");
                widgets::dim(ui, "© 2026 Beta Design. Apache License 2.0.");
                ui.add_space(8.0);
                ui.button("Close").clicked()
            })
            .inner
        });
        if r.inner || r.should_close() {
            self.about = false;
        }
    }

    fn dialogs(&mut self, ctx: &egui::Context) {
        let Some(d) = &mut self.dialog else { return };
        let (mut yes, mut no) = (false, false);
        let r = egui::Modal::new(egui::Id::unique("confirm")).frame(egui::Frame::window(&ctx.global_style()).inner_margin(egui::Margin::same(20))).show(ctx, |ui| {
            ui.set_width(430.0);
            ui.heading(&d.title);
            ui.add_space(4.0);
            ui.label(&d.body);
            ui.add_space(4.0);
            if let Some(t) = &d.tick {
                ui.checkbox(&mut d.ticked, t.as_str());
                ui.add_space(4.0);
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                yes = primary(ui, &d.ok, 14.0, d.tick.is_none() || d.ticked).clicked();
                no = ui.button("Cancel").clicked();
            });
        });
        if no || r.should_close() {
            self.dialog = None;
        } else if yes {
            match self.dialog.take().map(|d| d.then) {
                Some(Confirmed::Write) => self.start_write(ctx),
                Some(Confirmed::Backup) => self.start_backup(ctx, true),
                Some(Confirmed::Combine) => self.start_combine(ctx, true),
                Some(Confirmed::Command(a)) => self.run_command(ctx, a),
                None => {}
            }
        }
    }
}

impl eframe::App for App {
    fn logic(&mut self, ctx: &egui::Context, _: &mut eframe::Frame) {
        self.poll();
        if let Some(u) = &self.updater {
            u.set_busy(self.task.is_some());
        }
        ctx.set_theme(match self.s.look {
            Look::System => egui::ThemePreference::System,
            Look::Light => egui::ThemePreference::Light,
            Look::Dark => egui::ThemePreference::Dark,
        });
        let now = serde_json::to_string(&self.s).unwrap_or_default();
        if now != self.saved && !ctx.input(|i| i.pointer.any_down()) {
            self.s.save();
            self.saved = now;
        }
    }

    fn ui(&mut self, ui: &mut Ui, _: &mut eframe::Frame) {
        let p = Palette::of(ui.ctx());
        let bar = egui::Frame::new().fill(p.panel).inner_margin(egui::Margin::symmetric(16, 10));
        egui::Panel::top("header").frame(bar).show(ui, |ui| self.header(ui));
        if !matches!(self.tool, ToolState::Ready(_)) {
            egui::CentralPanel::default().show(ui, |ui| self.setup_screen(ui));
        } else if self.s.advanced {
            self.advanced(ui);
        } else {
            self.standard(ui);
        }
        let ctx = ui.ctx().clone();
        self.dialogs(&ctx);
        self.about(&ctx);
    }

    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        // Let gw switch the motor off before the window goes away.
        if let Some(t) = &self.task {
            t.cancel();
            let start = std::time::Instant::now();
            while t.finished().is_none() && start.elapsed().as_secs() < 10 {
                std::thread::sleep(std::time::Duration::from_millis(50));
            }
        }
        self.s.save();
    }
}
