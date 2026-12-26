use crate::gw::State;
use egui::{Color32, CornerRadius, FontData, FontDefinitions, FontFamily, FontId, Stroke, TextStyle, Theme, Visuals};
use std::sync::Arc;

pub struct Palette {
    pub bg: Color32,
    pub panel: Color32,
    pub card: Color32,
    pub field: Color32,
    pub line: Color32,
    pub text: Color32,
    pub dim: Color32,
    pub accent: Color32,
    pub on_accent: Color32,
    pub good: Color32,
    pub partial: Color32,
    pub bad: Color32,
    pub done: Color32,
    pub empty: Color32,
}

const fn c(v: u32) -> Color32 {
    Color32::from_rgb((v >> 16) as u8, (v >> 8) as u8, v as u8)
}

pub static DARK: Palette = Palette {
    bg: c(0x16191d),
    panel: c(0x1d2126),
    card: c(0x23282e),
    field: c(0x14171a),
    line: c(0x363d45),
    text: c(0xe6e9ec),
    dim: c(0x9aa4ae),
    accent: c(0xf0a04b),
    on_accent: c(0x1d1408),
    good: c(0x4cb782),
    partial: c(0xe3c04f),
    bad: c(0xe8645a),
    done: c(0x5c9bd6),
    empty: c(0x30363d),
};

pub static LIGHT: Palette = Palette {
    bg: c(0xe9ecef),
    panel: c(0xf4f6f7),
    card: c(0xffffff),
    field: c(0xf4f6f7),
    line: c(0xcdd3d9),
    text: c(0x1c2126),
    dim: c(0x59636d),
    accent: c(0xb4560f),
    on_accent: c(0xffffff),
    good: c(0x23885a),
    partial: c(0xb58a0a),
    bad: c(0xc43c33),
    done: c(0x2f73b5),
    empty: c(0xd9dee3),
};

impl Palette {
    pub fn of(ctx: &egui::Context) -> &'static Palette {
        if ctx.theme() == Theme::Dark { &DARK } else { &LIGHT }
    }
    pub fn state(&self, s: Option<State>) -> Color32 {
        match s {
            None => self.empty,
            Some(State::Good) => self.good,
            Some(State::Partial) => self.partial,
            Some(State::Bad) => self.bad,
            Some(State::Done) => self.done,
        }
    }
}

pub fn semi() -> FontFamily {
    FontFamily::Name("semi".into())
}

pub fn install(ctx: &egui::Context) {
    let mut f = FontDefinitions::default();
    for (n, d) in [
        ("inter", &include_bytes!("../../assets/fonts/Inter-Regular.ttf")[..]),
        ("inter-semi", &include_bytes!("../../assets/fonts/Inter-SemiBold.ttf")[..]),
        ("jb", &include_bytes!("../../assets/fonts/JetBrainsMono-Regular.ttf")[..]),
    ] {
        f.font_data.insert(n.into(), Arc::new(FontData::from_static(d)));
    }
    let base = f.families[&FontFamily::Proportional].clone();
    f.families.entry(FontFamily::Proportional).or_default().insert(0, "inter".into());
    f.families.entry(FontFamily::Monospace).or_default().insert(0, "jb".into());
    f.families.insert(semi(), std::iter::once("inter-semi".to_string()).chain(base).collect());
    ctx.set_fonts(f);

    for (theme, p) in [(Theme::Dark, &DARK), (Theme::Light, &LIGHT)] {
        let mut v = if theme == Theme::Dark { Visuals::dark() } else { Visuals::light() };
        v.override_text_color = Some(p.text);
        v.weak_text_color = Some(p.dim);
        v.panel_fill = p.bg;
        v.window_fill = p.card;
        v.window_stroke = Stroke::new(1.0, p.line);
        v.window_corner_radius = CornerRadius::same(10);
        v.extreme_bg_color = p.field;
        v.text_edit_bg_color = Some(p.field);
        v.faint_bg_color = p.panel;
        v.hyperlink_color = p.accent;
        v.selection.bg_fill = p.accent.gamma_multiply(0.35);
        v.selection.stroke = Stroke::new(1.0, p.text);
        let r = CornerRadius::same(6);
        let w = &mut v.widgets;
        for (s, fill, edge) in [
            (&mut w.noninteractive, p.card, p.line),
            (&mut w.inactive, p.panel, p.line),
            (&mut w.hovered, p.empty, p.dim),
            (&mut w.active, p.empty, p.accent),
            (&mut w.open, p.empty, p.accent),
        ] {
            s.corner_radius = r;
            s.bg_fill = fill;
            s.weak_bg_fill = fill;
            s.bg_stroke = Stroke::new(1.0, edge);
            s.fg_stroke = Stroke::new(1.2, p.text);
            s.expansion = 0.0;
        }
        ctx.style_mut_of(theme, |s| {
            s.visuals = v;
            s.spacing.item_spacing = egui::vec2(8.0, 8.0);
            s.spacing.button_padding = egui::vec2(12.0, 6.0);
            s.spacing.interact_size.y = 28.0;
            s.spacing.combo_width = 120.0;
            s.text_styles = [
                (TextStyle::Heading, FontId::new(19.0, semi())),
                (TextStyle::Body, FontId::proportional(14.0)),
                (TextStyle::Button, FontId::proportional(14.0)),
                (TextStyle::Small, FontId::proportional(12.0)),
                (TextStyle::Monospace, FontId::monospace(12.5)),
            ]
            .into();
        });
    }
}
