use super::theme::{semi, Palette};
use crate::gw::TrackLine;
use egui::{pos2, vec2, Align2, Button, Color32, CornerRadius, FontId, Frame, Rect, Response, RichText, Sense, Stroke, Ui};

/// Track results for both sides of the disk.
#[derive(Default)]
pub struct DiskMap {
    pub cyls: u32,
    pub heads: u32,
    cells: Vec<Option<TrackLine>>,
    pub current: Option<(u32, u32)>,
    /// Set for a disk on the flip side: its first track within reach. It shows as the lower side.
    pub under: Option<u32>,
}

impl DiskMap {
    pub fn reset(&mut self, cyls: u32, heads: u32) {
        *self = DiskMap { cyls: cyls.clamp(1, 100), heads: heads.clamp(1, 2), cells: vec![None; 200], current: None, under: None };
    }
    pub fn set(&mut self, mut t: TrackLine) {
        if self.under.is_some() {
            t.head = 1;
        }
        if self.cells.is_empty() {
            self.reset(80, 2);
        }
        if t.cyl >= 100 || t.head > 1 {
            return;
        }
        self.cyls = self.cyls.max(t.cyl + 1);
        self.current = Some((t.cyl, t.head));
        let i = (t.cyl * 2 + t.head) as usize;
        self.cells[i] = Some(t);
    }
    pub fn get(&self, c: u32, h: u32) -> Option<&TrackLine> {
        self.cells.get((c * 2 + h) as usize)?.as_ref()
    }
    pub fn count(&self) -> u32 {
        self.cells.iter().flatten().count() as u32
    }
    pub fn progress(&self) -> f32 {
        (self.count() as f32 / (self.cyls.saturating_sub(self.under.unwrap_or(0)).max(1) * self.heads.max(1)) as f32).min(1.0)
    }
    fn unused(&self, head: u32) -> bool {
        if self.under.is_some() { head == 0 } else { head >= self.heads.max(1) }
    }
}

fn describe(m: &DiskMap, c: u32, h: u32, letters: bool) -> String {
    let what = match m.get(c, h) {
        None if h == 1 && m.under.is_some_and(|f| c < f) => "out of the drive's reach".to_string(),
        None => "not read yet".to_string(),
        Some(t) if t.total > 0 => format!("{} of {} sectors good", t.good, t.total),
        Some(_) => "copied".to_string(),
    };
    // Disks with a letter for each side count their tracks from 1.
    if letters { format!("Track {}, side {}: {what}", c + 1, if h == 0 { "A" } else { "B" }) } else { format!("Track {c}, side {h}: {what}") }
}

/// One side of the disk drawn as the disk itself, outer track first.
pub fn disk_side(ui: &mut Ui, m: &DiskMap, head: u32, size: f32, busy: bool, letters: bool) {
    let letters = letters || m.under.is_some();
    let p = Palette::of(ui.ctx());
    let (rect, resp) = ui.allocate_exact_size(vec2(size, size), Sense::hover());
    let paint = ui.painter_at(rect);
    let (mid, outer, hub) = (rect.center(), size / 2.0 - 3.0, size * 0.17);
    let n = m.cyls.max(1);
    let w = (outer - hub) / n as f32;
    let unused = m.unused(head);
    paint.circle_filled(mid, outer + 2.0, p.field);
    for c in 0..n {
        let r = outer - (c as f32 + 0.5) * w;
        let col = p.state(m.get(c, head).map(|t| t.state));
        let col = if unused { col.gamma_multiply(0.35) } else { col };
        paint.circle_stroke(mid, r, Stroke::new((w - 0.5).max(0.8), col));
    }
    if let Some((c, _)) = m.current.filter(|x| busy && x.1 == head) {
        let r = outer - (c as f32 + 0.5) * w;
        let a = ui.input(|i| i.time) as f32 * 5.0;
        let pts: Vec<_> = (0..=14).map(|k| mid + egui::Vec2::angled(a - k as f32 * 0.05) * r).collect();
        paint.add(egui::Shape::line(pts, Stroke::new(w.max(3.0), p.accent)));
        ui.ctx().request_repaint_after(std::time::Duration::from_millis(33));
    }
    paint.circle_filled(mid, hub, p.card);
    paint.circle_stroke(mid, hub, Stroke::new(1.0, p.line));
    paint.text(mid, Align2::CENTER_CENTER, if letters { format!("Side {}", if head == 0 { "A" } else { "B" }) } else { format!("Side {head}") }, FontId::new(12.0, semi()), if unused { p.dim } else { p.text });
    if let Some(at) = resp.hover_pos() {
        let d = at.distance(mid);
        if d < outer && d > hub {
            resp.on_hover_text(describe(m, (((outer - d) / w) as u32).min(n - 1), head, letters));
        }
    }
}

/// Both sides as a compact strip, one box per track.
pub fn track_strip(ui: &mut Ui, m: &DiskMap) {
    let p = Palette::of(ui.ctx());
    let n = m.cyls.max(1);
    let (label, row) = (44.0, 18.0);
    let w = ((ui.available_width() - label) / n as f32).max(3.0);
    let (rect, resp) = ui.allocate_exact_size(vec2(label + w * n as f32, row * 2.0 + 18.0), Sense::hover());
    let paint = ui.painter_at(rect);
    let small = FontId::proportional(11.0);
    for h in 0..2 {
        let y = rect.top() + h as f32 * row;
        paint.text(pos2(rect.left(), y + row / 2.0), Align2::LEFT_CENTER, format!("Side {h}"), small.clone(), p.dim);
        for c in 0..n {
            let x = rect.left() + label + c as f32 * w;
            let cell = Rect::from_min_size(pos2(x, y + 1.0), vec2((w - 1.0).max(1.0), row - 3.0));
            let col = p.state(m.get(c, h).map(|t| t.state));
            paint.rect_filled(cell, 1.5, if m.unused(h) { col.gamma_multiply(0.4) } else { col });
        }
    }
    let every = if w * 5.0 > 26.0 { 5 } else { 10 };
    for c in (0..n).step_by(every) {
        paint.text(pos2(rect.left() + label + (c as f32 + 0.5) * w, rect.bottom()), Align2::CENTER_BOTTOM, c.to_string(), small.clone(), p.dim);
    }
    if let Some(at) = resp.hover_pos() {
        let c = ((at.x - rect.left() - label) / w).floor();
        let h = ((at.y - rect.top()) / row).floor();
        if c >= 0.0 && (0.0..2.0).contains(&h) {
            resp.on_hover_text(describe(m, (c as u32).min(n - 1), h as u32, false));
        }
    }
}

pub fn legend(ui: &mut Ui) {
    let p = Palette::of(ui.ctx());
    let item = |ui: &mut Ui, c: Color32, t: &str| {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 6.0;
            ui.spacing_mut().interact_size.y = 16.0;
            let (r, _) = ui.allocate_exact_size(vec2(10.0, 10.0), Sense::hover());
            ui.painter().rect_filled(r, 2.0, c);
            ui.label(RichText::new(t).small().color(p.dim));
        });
    };
    let items = [(p.good, "Good"), (p.partial, "Some sectors missing"), (p.bad, "Unreadable"), (p.done, "Copied, not checked")];
    let columns = if ui.available_width() > 280.0 { 2 } else { 1 };
    egui::Grid::new("legend").num_columns(columns).spacing(vec2(18.0, 4.0)).min_row_height(16.0).show(ui, |ui| {
        for (i, (c, t)) in items.into_iter().enumerate() {
            item(ui, c, t);
            if (i + 1) % columns == 0 {
                ui.end_row();
            }
        }
    });
}

pub fn card<R>(ui: &mut Ui, add: impl FnOnce(&mut Ui) -> R) -> R {
    let p = Palette::of(ui.ctx());
    Frame::new()
        .fill(p.card)
        .stroke(Stroke::new(1.0, p.line))
        .corner_radius(CornerRadius::same(10))
        .inner_margin(egui::Margin::same(16))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            add(ui)
        })
        .inner
}

pub fn strong(t: impl Into<String>) -> RichText {
    RichText::new(t).family(semi())
}

/// A text field with the usual right-click menu.
pub fn text_field(ui: &mut Ui, text: &mut String, lines: usize, style: impl FnOnce(egui::TextEdit<'_>) -> egui::TextEdit<'_>) -> Response {
    use egui::text::{CCursor, CCursorRange};
    let edit = if lines > 1 { egui::TextEdit::multiline(text).desired_rows(lines) } else { egui::TextEdit::singleline(text) };
    let mut r = ui.add(style(edit));
    let ctx = ui.ctx().clone();
    let (id, key) = (r.id, r.id.with("selection"));
    let selection = || -> Option<(usize, usize)> {
        let c = egui::TextEdit::load_state(&ctx, id)?.cursor.char_range()?;
        let (a, b): (usize, usize) = (c.primary.index.into(), c.secondary.index.into());
        Some((a.min(b), a.max(b)))
    };
    let select = |a: usize, b: usize| {
        if let Some(mut s) = egui::TextEdit::load_state(&ctx, id) {
            s.cursor.set_char_range(Some(CCursorRange::two(CCursor::new(a), CCursor::new(b))));
            s.store(&ctx, id);
        }
    };
    // A right-click moves the cursor, which would drop the selection it is meant for.
    if r.secondary_clicked() {
        if let Some((a, b)) = ctx.data(|d| d.get_temp::<(usize, usize)>(key)) {
            select(a, b);
        }
    } else if r.has_focus() && !ctx.input(|i| i.pointer.secondary_down()) {
        if let Some(c) = selection() {
            ctx.data_mut(|d| d.insert_temp(key, c));
        }
    }
    let mut cut = false;
    r.context_menu(|ui| {
        // Pressing a menu item already clears the field's own selection.
        let (a, b) = ctx.data(|d| d.get_temp::<(usize, usize)>(key)).unwrap_or((0, 0));
        let part = || text.chars().skip(a).take(b - a).collect::<String>();
        let mut done = false;
        if ui.add_enabled(a < b, Button::new("Cut")).clicked() {
            ctx.copy_text(part());
            *text = text.chars().take(a).chain(text.chars().skip(b)).collect();
            select(a, a);
            (cut, done) = (true, true);
        } else if ui.add_enabled(a < b, Button::new("Copy")).clicked() {
            ctx.copy_text(part());
            select(a, b);
            done = true;
        } else if ui.button("Paste").clicked() {
            select(a, b);
            ctx.send_viewport_cmd(egui::ViewportCommand::RequestPaste);
            done = true;
        } else if ui.button("Select all").clicked() {
            select(0, text.chars().count());
            done = true;
        }
        if done {
            // The menu took the keyboard, so give it back.
            ctx.memory_mut(|m| m.request_focus(id));
            ui.close();
        }
    });
    if cut {
        r.mark_changed();
    }
    r
}

pub fn dim(ui: &mut Ui, t: impl Into<String>) -> Response {
    let c = Palette::of(ui.ctx()).dim;
    ui.label(RichText::new(t).color(c))
}

pub fn primary(ui: &mut Ui, t: &str, size: f32, enabled: bool) -> Response {
    let p = Palette::of(ui.ctx());
    let b = Button::new(RichText::new(t).family(semi()).size(size).color(p.on_accent)).fill(p.accent).stroke(Stroke::NONE).min_size(vec2(0.0, size * 2.4));
    ui.add_enabled(enabled, b)
}

/// A row of choices where exactly one is active.
pub fn segments<T: PartialEq + Copy>(ui: &mut Ui, value: &mut T, items: &[(T, &str)]) -> bool {
    let p = Palette::of(ui.ctx());
    let mut changed = false;
    Frame::new().fill(p.field).stroke(Stroke::new(1.0, p.line)).corner_radius(CornerRadius::same(8)).inner_margin(egui::Margin::same(3)).show(ui, |ui| {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 2.0;
            for (v, t) in items {
                let on = value == v;
                let text = RichText::new(*t).family(if on { semi() } else { egui::FontFamily::Proportional }).color(if on { p.on_accent } else { p.text });
                let b = Button::new(text).fill(if on { p.accent } else { Color32::TRANSPARENT }).stroke(Stroke::NONE);
                let r = ui.add(b);
                r.widget_info(|| egui::WidgetInfo::selected(egui::Role::RadioButton, true, on, *t));
                if r.clicked() && !on {
                    *value = *v;
                    changed = true;
                }
            }
        });
    });
    changed
}

/// Searchable list of disk formats. Returns true when the choice changed.
pub fn format_picker(ui: &mut Ui, id: &str, value: &mut String, media: crate::formats::Media, empty: &str, known: &[String]) -> bool {
    let before = value.clone();
    let shown = if value.is_empty() { empty.to_string() } else { crate::formats::label(value) };
    let key = ui.scope_id().with((id, "search"));
    egui::ComboBox::from_id_salt(id).selected_text(shown).width(ui.available_width().min(340.0)).height(360.0).close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside).show_ui(ui, |ui| {
        let mut q = ui.data_mut(|d| d.get_temp::<String>(key)).unwrap_or_default();
        text_field(ui, &mut q, 1, |e| e.hint_text("Search, e.g. Amiga or 360").desired_width(f32::INFINITY));
        ui.data_mut(|d| d.insert_temp(key, q.clone()));
        let words: Vec<String> = q.to_ascii_lowercase().split_whitespace().map(str::to_string).collect();
        let hit = |s: &str| words.iter().all(|w| s.to_ascii_lowercase().contains(w));
        if words.is_empty() && ui.selectable_label(value.is_empty(), empty).clicked() {
            value.clear();
            ui.close();
        }
        let mut list: Vec<_> = crate::formats::FORMATS.iter().filter(|f| f.fits(media) && hit(&format!("{} {}", f.label, f.id))).filter(|f| known.is_empty() || known.iter().any(|k| k == f.id)).collect();
        list.sort_by_key(|f| (std::cmp::Reverse(f.weight >= 7), f.label));
        for f in list {
            if ui.selectable_label(value == f.id, f.label).on_hover_text(f.id).clicked() {
                *value = f.id.into();
                ui.close();
            }
        }
        // Formats from a newer gw that this app has no name for.
        for k in known.iter().filter(|k| crate::formats::find(k).is_none() && hit(k)) {
            if ui.selectable_label(value == k, k).clicked() {
                *value = k.clone();
                ui.close();
            }
        }
    });
    *value != before
}

pub fn size(b: u64) -> String {
    if b >= 1_000_000 { format!("{:.1} MB", b as f64 / 1e6) } else { format!("{} KB", b.div_ceil(1000)) }
}
