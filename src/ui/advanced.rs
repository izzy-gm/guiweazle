//! Advanced mode: every gw command with every option, laid out as a workbench.
use super::theme::{semi, Palette};
use super::widgets::{dim, disk_side, format_picker, legend, primary, segments, strong, track_strip};
use super::{App, Confirmed, Dialog, Outcome, ToolState};
use crate::detect::FormatReport;
use crate::plan::{self, Action, Group, Kind, Opt, ACTIONS};
use crate::scp::Scp;
use crate::settings::Settings;
use crate::task::shell_line;
use egui::{pos2, vec2, Align2, FontId, Margin, Rect, RichText, Sense, Stroke, Ui};
use std::path::{Path, PathBuf};

#[derive(Clone, Copy, PartialEq)]
enum Tab {
    Console,
    Image,
    Flux,
}

pub struct State {
    cmd: &'static str,
    typed: String,
    tab: Tab,
    image: Option<(PathBuf, Vec<u8>)>,
    flux: Option<(PathBuf, Scp)>,
    at: (u32, u32),
    note: String,
}

impl Default for State {
    fn default() -> Self {
        State { cmd: "read", typed: String::new(), tab: Tab::Console, image: None, flux: None, at: (0, 0), note: String::new() }
    }
}

const TYPED: &str = "custom";
const VIEW_LIMIT: u64 = 256 * 1024 * 1024;

fn action(cmd: &str) -> Option<&'static Action> {
    ACTIONS.iter().find(|a| a.cmd == cmd)
}

impl State {
    /// Fills the disk commands with what detection found.
    pub fn apply(&mut self, s: &mut Settings, r: &FormatReport) {
        let Some(l) = r.layout() else { return };
        for c in ["read", "write"] {
            s.values.insert(format!("{c} --format"), r.id.into());
            s.values.insert(format!("{c} --tracks"), l.tracks());
        }
        s.values.insert("convert --format".into(), r.id.into());
    }
}

fn read_limited(f: &Path) -> Result<Vec<u8>, String> {
    let n = std::fs::metadata(f).map_err(|e| e.to_string())?.len();
    if n > VIEW_LIMIT {
        return Err("That file is too large to view here.".into());
    }
    std::fs::read(f).map_err(|e| e.to_string())
}

impl App {
    pub(super) fn advanced(&mut self, ui: &mut Ui) {
        let p = Palette::of(ui.ctx());
        let pad = |m| egui::Frame::new().fill(p.panel).inner_margin(Margin::same(m));
        egui::Panel::top("commands").frame(pad(8)).show(ui, |ui| self.command_bar(ui));
        egui::Panel::bottom("summary").resizable(false).frame(pad(12)).show(ui, |ui| self.summary(ui));
        egui::Panel::left("config").resizable(true).default_size(330.0).size_range(290.0..=460.0).frame(pad(12)).show(ui, |ui| {
            egui::ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
                let busy = self.busy();
                ui.add_enabled_ui(!busy, |ui| self.form(ui));
            });
        });
        egui::Panel::right("visual").resizable(false).exact_size(222.0).frame(pad(12)).show(ui, |ui| {
            egui::ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
                let busy = self.busy();
                for h in 0..2 {
                    disk_side(ui, &self.map, h, 194.0, busy);
                }
                legend(ui);
            });
        });
        egui::CentralPanel::default().frame(egui::Frame::new().fill(p.bg).inner_margin(Margin::same(12))).show(ui, |ui| self.tabs(ui));
    }

    fn command_bar(&mut self, ui: &mut Ui) {
        let have = |c: &str| match &self.tool {
            ToolState::Ready(t) => t.actions.iter().any(|a| Some(a.as_str()) == c.split(' ').next()),
            _ => true,
        };
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing.x = 4.0;
            for group in [&["read", "write", "convert", "erase"][..], &["rpm", "align", "clean", "seek"], &["info", "bandwidth", "delays", "pin get", "pin set", "reset", "update"]] {
                for c in group {
                    let Some(a) = action(c) else { continue };
                    let r = ui.add_enabled(have(c), egui::Button::selectable(self.adv.cmd == *c, a.label));
                    if r.on_hover_text(a.help).on_disabled_hover_text("Your version of gw doesn't have this command yet").clicked() {
                        self.adv.cmd = c;
                    }
                }
                ui.separator();
            }
            if ui.selectable_label(self.adv.cmd == TYPED, "Type a command").clicked() {
                self.adv.cmd = TYPED;
            }
        });
    }

    fn command(&self) -> Result<Vec<String>, String> {
        match action(self.adv.cmd) {
            Some(a) => plan::compose(a, &self.s.values),
            None => plan::split_line(&self.adv.typed),
        }
    }

    fn form(&mut self, ui: &mut Ui) {
        let ctx = ui.ctx().clone();
        let Some(a) = action(self.adv.cmd) else {
            ui.heading("Type a command");
            dim(ui, "Runs gw exactly as you type it. Useful for brand-new options.");
            ui.add(egui::TextEdit::multiline(&mut self.adv.typed).font(egui::TextStyle::Monospace).hint_text("gw rpm --nr 5").desired_rows(4).desired_width(f32::INFINITY));
            return;
        };
        ui.heading(a.label);
        dim(ui, a.help);
        if ["read", "write"].contains(&a.cmd) {
            ui.horizontal(|ui| {
                if ui.add_enabled(self.info.connected, egui::Button::new("Detect drive")).clicked() {
                    self.detect_drive(&ctx);
                }
                if ui.add_enabled(self.info.connected, egui::Button::new("Detect format")).on_hover_text("Fills in the format and tracks below").clicked() {
                    self.detect_format(&ctx);
                }
            });
            ui.horizontal(|ui| {
                dim(ui, "Disk size");
                let mut m = self.s.drive.media;
                use crate::formats::Media;
                if segments(ui, &mut m, &[(Media::Three, "3.5\""), (Media::Five, "5.25\""), (Media::Eight, "8\"")]) {
                    self.s.drive = crate::settings::Drive { media: m, tracks: if m == Media::Eight { 77 } else { 80 }, unit: self.s.drive.unit.clone(), ..Default::default() };
                }
            });
        }
        let known = if let ToolState::Ready(t) = &self.tool { t.formats.clone() } else { vec![] };
        for g in [Group::Disk, Group::Drive, Group::Reading, Group::Signal, Group::Timing, Group::Other] {
            let opts: Vec<&Opt> = a.opts.iter().filter(|o| o.group == g).collect();
            if opts.is_empty() {
                continue;
            }
            ui.add_space(6.0);
            ui.label(strong(g.title()));
            ui.separator();
            for o in opts {
                let k = plan::key(a, o);
                let mut v = self.s.values.get(&k).cloned().unwrap_or_default();
                field(ui, &k, o, &mut v, &known);
                if o.kind == Kind::Format && v != self.s.values.get(&k).cloned().unwrap_or_default() {
                    // Keep the track list in step with the newly chosen format.
                    let t = format!("{} --tracks", a.cmd);
                    match crate::formats::find(&v) {
                        Some(f) if a.cmd == "read" || a.cmd == "write" => {
                            self.s.values.insert(t, plan::Layout::new(f, &self.s.drive).tracks());
                        }
                        _ => {
                            self.s.values.remove(&t);
                        }
                    }
                }
                if v.is_empty() {
                    self.s.values.remove(&k);
                } else {
                    self.s.values.insert(k, v);
                }
            }
        }
        ui.add_space(8.0);
        if ui.button("Clear these options").clicked() {
            for o in a.opts {
                self.s.values.remove(&plan::key(a, o));
            }
        }
    }

    fn summary(&mut self, ui: &mut Ui) {
        let p = Palette::of(ui.ctx());
        let ctx = ui.ctx().clone();
        track_strip(ui, &self.map);
        let cmd = self.command();
        ui.horizontal(|ui| {
            if self.busy() {
                let stopping = self.task.as_ref().is_some_and(|t| t.cancelling());
                if ui.add_enabled(!stopping, egui::Button::new(if stopping { "Stopping…" } else { "Stop" }).min_size(vec2(90.0, 34.0))).clicked() {
                    self.task.iter().for_each(crate::task::Task::cancel);
                }
                ui.spinner();
                ui.label(&self.stage);
                return;
            }
            let hardware = !matches!(self.adv.cmd, "convert" | "info" | TYPED);
            let ready = cmd.is_ok() && (!hardware || self.info.connected);
            let label = action(self.adv.cmd).map_or("Run", |a| a.label);
            let why = cmd.as_ref().err().cloned().unwrap_or_else(|| "Connect the Greaseweazle first".into());
            if primary(ui, label, 14.0, ready).on_disabled_hover_text(why).clicked() {
                if let Ok(c) = &cmd {
                    self.ask_command(&ctx, c.clone());
                }
            }
            match &cmd {
                Ok(c) => {
                    let line = shell_line("gw", c);
                    if ui.button("Copy").on_hover_text("Copy the command for use in a terminal").clicked() {
                        ctx.copy_text(line.clone());
                    }
                    ui.add(egui::Label::new(RichText::new(line).monospace().color(p.dim)).truncate());
                }
                Err(e) => {
                    dim(ui, e);
                }
            }
        });
        let (c, t) = match &self.outcome {
            Outcome::Error(e) => (p.bad, e.lines().next().unwrap_or("").to_string()),
            Outcome::Ok(m) => (p.good, m.clone()),
            Outcome::Backup(b) => (p.good, format!("Saved {} file(s)", b.files.len())),
            Outcome::Combined(c) => (p.good, format!("Saved {} file(s)", c.files.len())),
            Outcome::Written(_) => (p.good, "Disk written".into()),
            Outcome::None => (p.dim, " ".into()),
        };
        ui.add(egui::Label::new(RichText::new(t).color(c)).truncate());
    }

    fn ask_command(&mut self, ctx: &egui::Context, mut args: Vec<String>) {
        // Typed commands get the same safety net as the buttons.
        let cmd = args.first().cloned().unwrap_or_default();
        let cmd = cmd.as_str();
        let mut danger = ACTIONS.iter().find(|a| a.cmd == cmd).and_then(|a| a.danger).map(str::to_string);
        let mut title = format!("{}?", ACTIONS.iter().find(|a| a.cmd == cmd).map_or(cmd, |a| a.label));
        if cmd == "seek" && !args.iter().any(|a| a == "--force") && args.last().and_then(|c| c.parse::<u32>().ok()).is_some_and(|c| c > 83) {
            danger = Some("Most drives stop at cylinder 83. Going further pushes the head against its end stop.".into());
            args.insert(1, "--force".into());
        }
        if matches!(cmd, "read" | "convert") && !args.iter().any(|a| a == "-n" || a == "--no-clobber") {
            if let Some(f) = args.last().map(|f| f.split("::").next().unwrap_or(f).to_string()).filter(|f| Path::new(f).is_file()) {
                title = "Replace the existing file?".into();
                danger = Some(format!("{f} already exists."));
            }
        }
        match danger {
            Some(body) => {
                let erases = matches!(cmd, "write" | "erase");
                self.dialog = Some(Dialog {
                    title,
                    body,
                    tick: erases.then(|| "The right floppy is in the drive, and I don't need what's on it".into()),
                    ticked: false,
                    ok: "Continue".into(),
                    then: Confirmed::Command(args),
                });
            }
            None => self.run_command(ctx, args),
        }
    }

    fn tabs(&mut self, ui: &mut Ui) {
        ui.horizontal(|ui| {
            segments(ui, &mut self.adv.tab, &[(Tab::Console, "Console"), (Tab::Image, "Image"), (Tab::Flux, "Flux")]);
            match self.adv.tab {
                Tab::Console => {
                    if ui.button("Copy all").clicked() {
                        ui.ctx().copy_text(self.console.join("\n"));
                    }
                    if ui.button("Clear").clicked() {
                        self.console.clear();
                    }
                }
                Tab::Image => {
                    if ui.button("Open an image…").clicked() {
                        if let Some(f) = rfd::FileDialog::new().add_filter("Disk images", crate::formats::IMAGE_EXTS).add_filter("All files", &["*"]).pick_file() {
                            match read_limited(&f) {
                                Ok(d) => {
                                    self.adv.image = Some((f, d));
                                    self.adv.note.clear();
                                }
                                Err(e) => self.adv.note = e,
                            }
                        }
                    }
                }
                Tab::Flux => {
                    if ui.button("Open a flux file…").clicked() {
                        if let Some(f) = rfd::FileDialog::new().add_filter("SCP flux", &["scp"]).pick_file() {
                            match read_limited(&f).and_then(|d| Scp::parse(&d)) {
                                Ok(d) => {
                                    self.adv.at = d.tracks.keys().next().copied().unwrap_or_default();
                                    self.adv.flux = Some((f, d));
                                    self.adv.note.clear();
                                }
                                Err(e) => self.adv.note = e,
                            }
                        }
                    }
                }
            }
        });
        ui.add_space(4.0);
        if !self.adv.note.is_empty() && self.adv.tab != Tab::Console {
            ui.colored_label(Palette::of(ui.ctx()).bad, &self.adv.note);
        }
        match self.adv.tab {
            Tab::Console => self.console_view(ui),
            Tab::Image => self.image_view(ui),
            Tab::Flux => self.flux_view(ui),
        }
    }

    fn console_view(&self, ui: &mut Ui) {
        let p = Palette::of(ui.ctx());
        egui::Frame::new().fill(p.field).stroke(Stroke::new(1.0, p.line)).corner_radius(8).inner_margin(Margin::same(10)).show(ui, |ui| {
            let h = ui.text_style_height(&egui::TextStyle::Monospace);
            ui.spacing_mut().item_spacing.y = 2.0;
            egui::ScrollArea::both().auto_shrink(false).stick_to_bottom(true).show_rows(ui, h, self.console.len(), |ui, r| {
                for l in &self.console[r] {
                    let c = if l.starts_with("$ ") {
                        p.accent
                    } else if l.contains("Failed") || l.contains("ERROR") || l.contains("Giving up") {
                        p.bad
                    } else {
                        p.text
                    };
                    ui.add(egui::Label::new(RichText::new(l).monospace().color(c)).extend());
                }
            });
        });
    }

    fn image_view(&self, ui: &mut Ui) {
        let p = Palette::of(ui.ctx());
        let Some((f, d)) = &self.adv.image else {
            dim(ui, "Open a disk image to look at its bytes.");
            return;
        };
        dim(ui, format!("{} ({} bytes)", f.file_name().unwrap_or_default().to_string_lossy(), d.len()));
        egui::Frame::new().fill(p.field).stroke(Stroke::new(1.0, p.line)).corner_radius(8).inner_margin(Margin::same(10)).show(ui, |ui| {
            let h = ui.text_style_height(&egui::TextStyle::Monospace);
            ui.spacing_mut().item_spacing.y = 1.0;
            egui::ScrollArea::both().auto_shrink(false).show_rows(ui, h, d.len().div_ceil(16), |ui, r| {
                for i in r {
                    let row = &d[i * 16..(i * 16 + 16).min(d.len())];
                    let hex: String = row.iter().map(|b| format!("{b:02x} ")).collect();
                    let txt: String = row.iter().map(|&b| if (0x20..0x7f).contains(&b) { b as char } else { '.' }).collect();
                    ui.add(egui::Label::new(RichText::new(format!("{:06x}  {hex:<48} {txt}", i * 16)).monospace()).extend());
                }
            });
        });
    }

    fn flux_view(&mut self, ui: &mut Ui) {
        let p = Palette::of(ui.ctx());
        let Some((f, scp)) = &self.adv.flux else {
            dim(ui, "Open an .scp file to see how its pulses are spaced. Clean disks show two to four sharp peaks; worn ones blur together.");
            return;
        };
        dim(ui, format!("{} ({} tracks, {} revolutions)", f.file_name().unwrap_or_default().to_string_lossy(), scp.tracks.len(), scp.revs));
        let last = scp.tracks.keys().map(|k| k.0).max().unwrap_or(0);
        ui.horizontal(|ui| {
            ui.label("Track");
            ui.add(egui::Slider::new(&mut self.adv.at.0, 0..=last));
            segments(ui, &mut self.adv.at.1, &[(0, "Side 0"), (1, "Side 1")]);
        });
        let Some(t) = scp.tracks.get(&self.adv.at) else {
            dim(ui, "This track isn't in the file.");
            return;
        };
        let h = t.histogram();
        let top = h.iter().copied().max().unwrap_or(1).max(1) as f32;
        let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), (ui.available_height() - 40.0).clamp(120.0, 360.0)), Sense::hover());
        let paint = ui.painter_at(rect);
        paint.rect_filled(rect, 8.0, p.field);
        let plot = Rect::from_min_max(rect.min + vec2(12.0, 12.0), rect.max - vec2(12.0, 26.0));
        let w = plot.width() / h.len() as f32;
        for (i, n) in h.iter().enumerate() {
            let y = plot.bottom() - *n as f32 / top * plot.height();
            paint.rect_filled(Rect::from_min_max(pos2(plot.left() + i as f32 * w, y), pos2(plot.left() + (i + 1) as f32 * w - 1.0, plot.bottom())), 0.0, p.accent);
        }
        for us in (0..=12).step_by(2) {
            let x = plot.left() + us as f32 * 10.0 * w;
            let a = if us == 12 { Align2::RIGHT_TOP } else { Align2::CENTER_TOP };
            paint.text(pos2(x, plot.bottom() + 5.0), a, format!("{us} µs"), FontId::new(11.0, semi()), p.dim);
        }
        if let Some(at) = resp.hover_pos().filter(|a| plot.contains(*a)) {
            let i = (((at.x - plot.left()) / w) as usize).min(h.len() - 1);
            resp.on_hover_text(format!("{:.1} to {:.1} µs: {} pulses", i as f32 / 10.0, (i + 1) as f32 / 10.0, h[i]));
        }
        let rpm = t.rpm().map(|r| format!("{r:.1} rpm, ")).unwrap_or_default();
        dim(ui, format!("{rpm}{} pulses{}", t.intervals.len(), if t.looks_blank() { ". This track looks unrecorded." } else { "" }));
    }
}

fn field(ui: &mut Ui, id: &str, o: &Opt, v: &mut String, known: &[String]) {
    if o.kind == Kind::Flag {
        let mut on = !v.is_empty();
        if ui.checkbox(&mut on, o.label).on_hover_text(format!("{}\n{}", o.help, o.flag)).changed() {
            *v = if on { "1".into() } else { String::new() };
        }
        return;
    }
    ui.horizontal(|ui| {
        let tip = if o.positional() { o.help.to_string() } else { format!("{}\n{}", o.help, o.flag) };
        let (r, _) = ui.allocate_exact_size(vec2(112.0, 28.0), Sense::hover());
        let mut cell = ui.new_child(egui::UiBuilder::new().max_rect(r).layout(egui::Layout::left_to_right(egui::Align::Center)));
        cell.add(egui::Label::new(o.label).truncate()).on_hover_text(&tip);
        let edit = |ui: &mut Ui, v: &mut String, hint: &str, w: f32| {
            ui.add(egui::TextEdit::singleline(v).hint_text(hint).desired_width(w)).on_hover_text(&tip);
        };
        match o.kind {
            Kind::Flag => {}
            Kind::Text(h) => edit(ui, v, h, ui.available_width() - 12.0),
            Kind::Tracks => edit(ui, v, "all, or c=0-79:h=0-1", ui.available_width() - 12.0),
            Kind::Number(h) => {
                edit(ui, v, h, 80.0);
                v.retain(|c| c.is_ascii_digit());
            }
            Kind::Choice(list) => choice(ui, id, v, list, "Default"),
            Kind::DriveUnit => choice(ui, id, v, &["A", "B", "0", "1", "2", "3"], "A"),
            Kind::Format => {
                format_picker(ui, id, v, crate::formats::Media::Any, "None (raw flux)", known);
            }
            Kind::Open(ext) => {
                edit(ui, v, "", (ui.available_width() - 90.0).max(60.0));
                if ui.button("Open…").clicked() {
                    let d = rfd::FileDialog::new();
                    let d = if ext.is_empty() { d.add_filter("Disk images", crate::formats::IMAGE_EXTS) } else { d.add_filter(ext, &[ext]) };
                    if let Some(f) = d.add_filter("All files", &["*"]).pick_file() {
                        *v = f.to_string_lossy().into_owned();
                    }
                }
            }
            Kind::Save => {
                edit(ui, v, "", (ui.available_width() - 90.0).max(60.0));
                if ui.button("Save…").clicked() {
                    if let Some(f) = rfd::FileDialog::new().set_file_name("disk.scp").save_file() {
                        *v = f.to_string_lossy().into_owned();
                    }
                }
            }
        }
    });
}

fn choice(ui: &mut Ui, id: &str, v: &mut String, list: &[&str], empty: &str) {
    egui::ComboBox::from_id_salt(id).width(90.0).selected_text(if v.is_empty() { empty } else { v.as_str() }).show_ui(ui, |ui| {
        ui.selectable_value(v, String::new(), format!("Default ({empty})").replace("Default (Default)", "Default"));
        for x in list {
            ui.selectable_value(v, x.to_string(), *x);
        }
    });
}
