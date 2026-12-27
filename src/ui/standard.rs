//! Standard mode: three questions and one button.
use super::theme::{semi, Palette};
use super::widgets::{card, dim, disk_side, format_picker, legend, primary, segments, size, strong};
use super::{App, Confirmed, Dialog, Done, Outcome, ToolState};
use crate::detect::{Confidence, FormatReport};
use crate::flow::{self, BackupJob, Unfinished};
use crate::formats::{self, Media};
use crate::plan::Layout;
use crate::settings::{Save, Settings};
use egui::{vec2, RichText, Ui};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

pub struct State {
    writing: bool,
    pub format: String,
    pub report: Option<FormatReport>,
    unknown_ok: bool,
    name: String,
    folder: PathBuf,
    input: Option<PathBuf>,
    input_format: String,
    /// A damaged disk that can still get another round.
    pub(super) unfinished: Option<Arc<Unfinished>>,
    /// The recovery time the current job was started with.
    minutes: u32,
}

impl State {
    pub fn new(s: &Settings) -> Self {
        let home = std::env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" }).map_or_else(std::env::temp_dir, PathBuf::from);
        State {
            writing: false,
            format: String::new(),
            report: None,
            unknown_ok: false,
            name: String::new(),
            folder: s.folder.clone().unwrap_or_else(|| home.join("Documents").join("Floppy Backups")),
            input: None,
            input_format: String::new(),
            unfinished: None,
            minutes: 0,
        }
    }

    fn layout(&self, s: &Settings) -> Option<Layout> {
        match self.report.as_ref().filter(|r| r.id == self.format) {
            Some(r) => r.layout(),
            None => formats::find(&self.format).map(|f| Layout::new(f, &s.drive)),
        }
    }
}

impl App {
    fn known_formats(&self) -> Vec<String> {
        if let ToolState::Ready(t) = &self.tool { t.formats.clone() } else { vec![] }
    }

    pub(super) fn standard(&mut self, ui: &mut Ui) {
        let p = Palette::of(ui.ctx());
        egui::Panel::right("disk").resizable(false).exact_size(330.0).frame(egui::Frame::new().fill(p.panel).inner_margin(egui::Margin::same(16))).show(ui, |ui| self.progress_side(ui));
        egui::CentralPanel::default().frame(egui::Frame::new().fill(p.bg).inner_margin(egui::Margin::symmetric(20, 14))).show(ui, |ui| {
            egui::ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 7.0;
                ui.set_width(ui.available_width() - 4.0);
                let busy = self.busy();
                ui.add_enabled_ui(!busy, |ui| {
                    segments(ui, &mut self.std.writing, &[(false, "Back up a disk"), (true, "Write a disk")]);
                    self.drive_card(ui);
                    if self.std.writing {
                        self.write_cards(ui);
                    } else {
                        self.format_card(ui);
                        self.save_card(ui);
                    }
                });
            });
        });
    }

    fn drive_card(&mut self, ui: &mut Ui) {
        let ctx = ui.ctx().clone();
        card(ui, |ui| {
            ui.label(strong("1. What size is the disk?").size(16.0));
            ui.horizontal(|ui| {
                let mut m = self.s.drive.media;
                if segments(ui, &mut m, &[(Media::Three, "3.5\" hard case"), (Media::Five, "5.25\" bendy"), (Media::Eight, "8\" large")]) {
                    self.s.drive.media = m;
                    self.s.drive.tracks = if m == Media::Eight { 77 } else { 80 };
                    self.s.drive.known = false;
                    self.s.drive.rpm = None;
                    self.std.report = None;
                    if formats::find(&self.std.format).is_some_and(|f| !f.fits(m)) {
                        self.std.format.clear();
                    }
                }
                if ui.add_enabled(self.info.connected, egui::Button::new("Detect my drive")).on_hover_text("Put any disk in the drive first").clicked() {
                    self.detect_drive(&ctx);
                }
            });
            let d = &self.s.drive;
            if d.known {
                let rpm = d.rpm.map(|r| format!(", {r:.0} rpm")).unwrap_or_default();
                dim(ui, format!("Using the {} drive at position {}: {} tracks{rpm}.", d.media.label(), d.unit, d.tracks));
            } else {
                dim(ui, "GUIWeazle checks the drive by itself the first time. Just put a disk in.");
            }
            egui::CollapsingHeader::new("Set the drive myself").id_salt("manual").show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.label("Position");
                    egui::ComboBox::from_id_salt("unit").width(60.0).selected_text(&self.s.drive.unit).show_ui(ui, |ui| {
                        for u in ["A", "B", "0", "1", "2", "3"] {
                            if ui.selectable_value(&mut self.s.drive.unit, u.into(), u).clicked() {
                                self.s.drive.known = true;
                                self.s.values.insert("drive".into(), u.into());
                            }
                        }
                    })
                    .response
                    .on_hover_text("A or B on a PC cable, 0 to 3 on a Shugart cable");
                    if self.s.drive.media == Media::Five {
                        ui.label("Tracks");
                        let mut t = self.s.drive.tracks;
                        if segments(ui, &mut t, &[(40, "40 (360K drive)"), (80, "80 (1.2M drive)")]) {
                            self.s.drive.tracks = t;
                            self.s.drive.known = true;
                            self.std.report = None;
                        }
                    }
                });
            });
        });
    }

    fn format_card(&mut self, ui: &mut Ui) {
        let ctx = ui.ctx().clone();
        let known = self.known_formats();
        card(ui, |ui| {
            ui.label(strong("2. What kind of disk is it?").size(16.0));
            ui.horizontal(|ui| {
                if ui.add_enabled(self.info.connected, egui::Button::new("Detect format")).on_hover_text("Reads a few tracks and works out what the disk is").clicked() {
                    self.detect_format(&ctx);
                }
                ui.label("or");
                let media = self.s.drive.media;
                if format_picker(ui, "std-format", &mut self.std.format, media, "Detect automatically", &known) {
                    self.std.report = None;
                    self.std.unknown_ok = false;
                }
            });
            let p = Palette::of(ui.ctx());
            let mut pick = None;
            if let Some(r) = self.std.report.as_ref().filter(|r| r.id == self.std.format) {
                let (c, t) = match r.confidence {
                    Confidence::High => (p.good, "Recognised"),
                    Confidence::Medium => (p.partial, "Most likely"),
                    Confidence::Low => (p.bad, "Not sure, but closest to"),
                };
                ui.label(RichText::new(format!("{t}: {}", formats::label(r.id))).family(semi()).color(c));
                dim(ui, &r.why);
                if !r.alternatives.is_empty() {
                    ui.horizontal_wrapped(|ui| {
                        dim(ui, "These look the same on disk:");
                        for a in &r.alternatives {
                            if ui.small_button(formats::label(a)).clicked() {
                                pick = Some(a.to_string());
                            }
                        }
                    });
                }
            } else if self.std.format.is_empty() {
                dim(ui, "Not sure? Leave it. GUIWeazle works it out when you start.");
            }
            if let Some(a) = pick {
                if let Some(f) = formats::find(&a) {
                    self.std.report = None;
                    self.std.format = f.id.into();
                }
            }
        });
    }

    fn save_card(&mut self, ui: &mut Ui) {
        let ctx = ui.ctx().clone();
        card(ui, |ui| {
            ui.label(strong("3. Name it and save").size(16.0));
            egui::Grid::new("save").num_columns(2).spacing(vec2(12.0, 7.0)).show(ui, |ui| {
                ui.label("Name");
                ui.add(egui::TextEdit::singleline(&mut self.std.name).hint_text("What's written on the label, e.g. Disk 1 of 4").desired_width(ui.available_width()));
                ui.end_row();
                ui.label("Folder");
                ui.horizontal(|ui| {
                    if ui.button("Choose…").clicked() {
                        let mut d = rfd::FileDialog::new().set_title("Where should backups go?");
                        if self.std.folder.is_dir() {
                            d = d.set_directory(&self.std.folder);
                        }
                        if let Some(f) = d.pick_folder() {
                            self.s.folder = Some(f.clone());
                            self.std.folder = f;
                        }
                    }
                    ui.add(egui::Label::new(self.std.folder.display().to_string()).truncate());
                });
                ui.end_row();
                ui.label("Save");
                segments(ui, &mut self.s.save, &[(Save::Both, "Both (best)"), (Save::Flux, "Flux only"), (Save::Image, "Image only")]);
                ui.end_row();
            });
            dim(ui, match self.s.save {
                Save::Both => "Flux keeps an exact copy of the disk's signal. The image is the everyday file for emulators.",
                Save::Flux => "An exact copy of the disk's signal (.scp). You can make an image from it later.",
                Save::Image => "Just the files and sectors, for emulators. Copy protection and damaged areas aren't kept.",
            });
            ui.horizontal(|ui| {
                let m = &mut self.s.recovery_minutes;
                ui.label("If some sectors can't be read, keep trying for up to");
                if ui.add_enabled(*m > 0, egui::Button::new("−")).clicked() {
                    *m -= 1;
                }
                ui.add(egui::DragValue::new(m).range(0..=u32::MAX).speed(0.1)).on_hover_text("Click to type a number");
                if ui.button("+").clicked() {
                    *m = m.saturating_add(1);
                }
                ui.label(if *m == 1 { "minute" } else { "minutes" });
                dim(ui, "0 skips recovery");
            })
            .response
            .on_hover_text("More time can recover more, but it also wears a fragile disk. GUIWeazle stops early once everything is recovered, or if half of this time passes with nothing new.");
            ui.horizontal(|ui| {
                let ready = self.info.connected && !flow::clean_name(&self.std.name).is_empty();
                let b = primary(ui, "Back up this disk", 17.0, ready);
                let b = if !self.info.connected { b.on_disabled_hover_text("Connect the Greaseweazle first") } else { b.on_disabled_hover_text("Give the backup a name first") };
                if b.clicked() {
                    self.ask_backup(&ctx);
                }
                if !self.info.connected {
                    dim(ui, "Connect the Greaseweazle, then click Check again.");
                } else if !ready {
                    dim(ui, "Give it a name to start.");
                }
            });
        });
    }

    fn ask_backup(&mut self, ctx: &egui::Context) {
        let name = flow::clean_name(&self.std.name);
        let clash = flow::output_files(&self.std.folder, &name, self.s.save, formats::find(&self.std.format)).into_iter().find(|f| f.exists());
        match clash {
            Some(f) => {
                self.dialog = Some(Dialog {
                    title: "Replace the existing backup?".into(),
                    body: format!("\"{}\" is already in that folder. If this is a different disk, cancel and change the name.", f.file_name().unwrap_or_default().to_string_lossy()),
                    tick: None,
                    ticked: false,
                    ok: "Replace it".into(),
                    then: Confirmed::Backup,
                });
            }
            None => self.start_backup(ctx, false),
        }
    }

    pub(super) fn start_backup(&mut self, ctx: &egui::Context, overwrite: bool) {
        let patience = self.patience(self.s.recovery_minutes);
        let job = BackupJob {
            drive: self.s.drive.clone(),
            layout: self.std.layout(&self.s),
            unknown_ok: self.std.unknown_ok,
            save: if self.std.unknown_ok { Save::Flux } else { self.s.save },
            revs: self.s.revs.clamp(1, 20),
            folder: self.std.folder.clone(),
            name: flow::clean_name(&self.std.name),
            overwrite,
            patience,
        };
        self.std.unfinished = None;
        self.std.unknown_ok = false;
        self.start(ctx, "Backing up the disk", move |c| Ok(Done::Backup(flow::backup(c, job)?)));
    }

    fn patience(&mut self, minutes: u32) -> Duration {
        self.std.minutes = minutes;
        Duration::from_secs(u64::from(minutes) * 60)
    }

    fn resume(&mut self, ctx: &egui::Context) {
        let Some(u) = self.std.unfinished.clone() else { return };
        // Asking for another round means recovery is wanted, even when it's normally skipped.
        let m = self.s.recovery_minutes;
        let patience = self.patience(if m == 0 { 5 } else { m });
        self.start(ctx, "Recovering the disk", move |c| Ok(Done::Backup(flow::resume(c, &u, patience)?)));
    }

    fn write_cards(&mut self, ui: &mut Ui) {
        let known = self.known_formats();
        card(ui, |ui| {
            ui.label(strong("2. Which file goes on the disk?").size(16.0));
            ui.horizontal(|ui| {
                if ui.button("Choose a disk image…").clicked() {
                    let d = rfd::FileDialog::new().add_filter("Disk images", formats::IMAGE_EXTS).add_filter("All files", &["*"]);
                    if let Some(f) = d.pick_file() {
                        let ext = f.extension().unwrap_or_default().to_string_lossy().into_owned();
                        let bytes = std::fs::metadata(&f).map_or(0, |m| m.len());
                        self.std.input_format = formats::guess_for_image(&ext, bytes).map_or(String::new(), |f| f.id.into());
                        self.std.input = Some(f);
                    }
                }
                if let Some(f) = &self.std.input {
                    ui.add(egui::Label::new(f.file_name().unwrap_or_default().to_string_lossy()).truncate());
                }
            });
            let Some(f) = self.std.input.clone() else { return };
            let own = formats::is_self_describing(&f.extension().unwrap_or_default().to_string_lossy());
            ui.horizontal(|ui| {
                ui.label("Format");
                format_picker(ui, "write-format", &mut self.std.input_format, self.s.drive.media, if own { "Taken from the file" } else { "Choose the format" }, &known);
            });
            if self.std.input_format.is_empty() && !own {
                dim(ui, "This file doesn't say what kind of disk it is. Choose the format to continue.");
            }
            if let Some(x) = formats::find(&self.std.input_format) {
                if crate::plan::step_for(x, &self.s.drive) == 2 {
                    dim(ui, "Your drive writes narrower tracks than a 40-track drive. The disk may not read reliably in an original 360K drive, especially if it has been used before.");
                }
            }
        });
        card(ui, |ui| {
            ui.label(strong("3. Write it").size(16.0));
            let own = self.std.input.as_ref().is_some_and(|f| formats::is_self_describing(&f.extension().unwrap_or_default().to_string_lossy()));
            let ready = self.info.connected && self.std.input.is_some() && (own || !self.std.input_format.is_empty());
            ui.label("This replaces everything on the floppy in the drive.");
            if primary(ui, "Write to the disk…", 17.0, ready).clicked() {
                let file = self.std.input.as_ref().and_then(|f| f.file_name()).unwrap_or_default().to_string_lossy().into_owned();
                self.dialog = Some(Dialog {
                    title: "Erase this floppy and write the file?".into(),
                    body: format!("Everything on the floppy now in the drive will be replaced with \"{file}\". This can't be undone."),
                    tick: Some("The right floppy is in the drive, and I don't need what's on it".into()),
                    ticked: false,
                    ok: "Erase and write".into(),
                    then: Confirmed::Write,
                });
            }
        });
    }

    pub(super) fn start_write(&mut self, ctx: &egui::Context) {
        let Some(input) = self.std.input.clone() else { return };
        let (d, f) = (self.s.drive.clone(), formats::find(&self.std.input_format));
        self.start(ctx, "Writing the disk", move |c| Ok(Done::Written(flow::write(c, d, f, &input)?)));
    }

    fn progress_side(&mut self, ui: &mut Ui) {
        let p = Palette::of(ui.ctx());
        let ctx = ui.ctx().clone();
        let busy = self.busy();
        ui.vertical_centered(|ui| {
            ui.spacing_mut().item_spacing.y = 8.0;
            for h in 0..2 {
                disk_side(ui, &self.map, h, 178.0, busy);
            }
        });
        legend(ui);
        ui.separator();
        if busy {
            ui.label(strong(&self.job).size(16.0));
            ui.horizontal(|ui| {
                ui.spinner();
                ui.label(&self.stage);
            });
            if self.map.count() > 0 && self.map.progress() < 1.0 {
                ui.add(egui::ProgressBar::new(self.map.progress()).show_percentage().fill(p.accent));
            }
            let Some(t) = &self.task else { return };
            let (stopping, finishing) = (t.cancelling(), t.finishing());
            if t.can_finish() {
                let m = self.std.minutes;
                let s = if m == 1 { "" } else { "s" };
                ui.label(format!("Some of this disk is hard to read. GUIWeazle is reading those tracks again and keeping every good piece. This takes up to {m} minute{s}."));
            }
            ui.horizontal(|ui| {
                if t.can_finish() {
                    let b = egui::Button::new(if finishing { "Finishing…" } else { "Finish now" });
                    if ui.add_enabled(!stopping && !finishing, b).on_hover_text("Save what has been recovered so far").clicked() {
                        t.finish();
                    }
                }
                let b = egui::Button::new(if stopping { "Stopping…" } else { "Stop" });
                if ui.add_enabled(!stopping, b).on_hover_text("Stop without saving").clicked() {
                    t.cancel();
                }
            });
            return;
        }
        let (mut next, mut reveal, mut flux_only, mut again) = (false, None, false, false);
        let more = self.std.unfinished.as_ref().map(|u| format!("Recover more of \"{}\"", u.name));
        egui::ScrollArea::vertical().id_salt("result").show(ui, |ui| match &self.outcome {
            Outcome::None => {
                dim(ui, "Each ring is one track. They fill in as the disk is read.");
            }
            Outcome::Backup(b) => {
                let (c, title, text) = match b.found {
                    Some((g, t)) if g == t && b.recovered > 0 => {
                        (p.good, "Fully recovered", format!("{} at first. More reads recovered everything, and the files have all {t} sectors.", unreadable(b.recovered)))
                    }
                    Some((g, t)) if g == t => (p.good, "Perfect copy", format!("All {t} sectors read correctly.")),
                    Some((g, t)) => {
                        let extra = if b.recovered > 0 { format!(" More reads recovered {} of them.", b.recovered) } else { String::new() };
                        let first = unreadable(t - g + b.recovered);
                        let when = if b.recovered > 0 { " at first" } else { "" };
                        (p.partial, "Saved, with gaps", format!("{first}{when}.{extra} The files have {g} of {t} sectors."))
                    }
                    None => (p.done, "Flux saved", "The signal was copied. Without a format, GUIWeazle can't check it for errors.".to_string()),
                };
                ui.label(strong(title).size(17.0).color(c));
                ui.label(text);
                if !b.gaps.is_empty() {
                    let list: Vec<_> = b.gaps.iter().take(8).map(|(c, h, n)| format!("track {c} side {h} ({n})")).collect();
                    let rest = b.gaps.len().saturating_sub(8);
                    let rest = if rest > 0 { format!(" and {rest} more") } else { String::new() };
                    ui.label(format!("Still missing: {}{rest}.", list.join(", ")));
                }
                if let Some(e) = &b.note {
                    ui.label(format!("Recovery ended early: {e}"));
                }
                ui.horizontal_wrapped(|ui| {
                    again = b.unfinished.is_some() && primary(ui, "Try to recover more", 14.0, true).clicked();
                    let done = b.unfinished.is_none();
                    next = if done { primary(ui, "Next disk", 14.0, true).clicked() } else { ui.button("Next disk").clicked() };
                    if ui.button("Show files").clicked() {
                        reveal = b.files.first().map(|f| f.0.clone());
                    }
                });
                if !b.gaps.is_empty() {
                    ui.label("Cleaning the disk or the drive heads often helps. Put the same disk back in, and new reads add to this copy.");
                }
                for (f, n) in &b.files {
                    dim(ui, format!("{} ({})", f.file_name().unwrap_or_default().to_string_lossy(), size(*n)));
                }
            }
            Outcome::Written(w) => {
                ui.label(strong("Disk written").size(17.0).color(if w.verified { p.good } else { p.done }));
                ui.label(if w.verified { "Every track was read back and matches the file." } else { "gw couldn't check this kind of file after writing. Back the disk up again to be sure it reads." });
            }
            Outcome::Ok(m) => {
                ui.label(m);
            }
            Outcome::Error(e) => {
                ui.label(strong("That didn't work").size(17.0).color(p.bad));
                ui.label(e);
                if e.contains("flux copy") {
                    flux_only = ui.button("Save flux anyway").clicked();
                }
            }
        });
        if let Some(t) = more.filter(|_| !matches!(self.outcome, Outcome::Backup(_))) {
            again = ui.button(t).clicked();
        }
        if next {
            self.std.name = flow::next_name(&self.std.name);
            // A detected format belongs to the last disk; one picked by hand is kept.
            if self.std.report.take().is_some() {
                self.std.format.clear();
            }
            self.outcome = Outcome::None;
            self.std.unfinished = None;
            self.map.reset(self.s.drive.tracks, 2);
        }
        if let Some(f) = reveal {
            show_in_files(&f);
        }
        if again {
            self.resume(&ctx);
        }
        if flux_only {
            if flow::clean_name(&self.std.name).is_empty() {
                self.outcome = Outcome::Error("Give the backup a name first. You can still save a flux copy.".into());
            } else {
                self.std.unknown_ok = true;
                self.ask_backup(&ctx);
            }
        }
    }
}

fn unreadable(n: u32) -> String {
    if n == 1 { "1 sector couldn't be read".into() } else { format!("{n} sectors couldn't be read") }
}

fn show_in_files(f: &std::path::Path) {
    let mut c = if cfg!(target_os = "macos") {
        let mut c = std::process::Command::new("/usr/bin/open");
        c.arg("-R").arg(f);
        c
    } else if cfg!(windows) {
        let mut c = std::process::Command::new("explorer");
        c.arg("/select,").arg(f);
        c
    } else {
        let mut c = std::process::Command::new("xdg-open");
        c.arg(f.parent().unwrap_or(f));
        c
    };
    let _ = c.spawn();
}
