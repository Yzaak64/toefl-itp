use egui::{Color32, CornerRadius, FontFamily, FontId, Frame, Margin, RichText, Stroke, TextStyle, Ui, Visuals};

pub struct Pal {
    pub bg: Color32,
    pub card: Color32,
    pub soft: Color32,
    pub fg: Color32,
    pub dim: Color32,
    pub line: Color32,
    pub accent: Color32,
    pub ok: Color32,
    pub err: Color32,
    pub warn: Color32,
}

const DARK: Pal = Pal {
    bg: Color32::from_rgb(0x24, 0x26, 0x2b), card: Color32::from_rgb(0x2e, 0x31, 0x38),
    soft: Color32::from_rgb(0x3d, 0x41, 0x4a), fg: Color32::from_rgb(0xf0, 0xf1, 0xf3),
    dim: Color32::from_rgb(0xb2, 0xb6, 0xbf), line: Color32::from_rgb(0x4d, 0x52, 0x5d),
    accent: Color32::from_rgb(0x5a, 0xa7, 0xff), ok: Color32::from_rgb(0x5f, 0xc4, 0x6b),
    err: Color32::from_rgb(0xff, 0x7b, 0x78), warn: Color32::from_rgb(0xf5, 0xb0, 0x41),
};
const LIGHT: Pal = Pal {
    bg: Color32::from_rgb(0xf3, 0xf4, 0xf6), card: Color32::WHITE,
    soft: Color32::from_rgb(0xe3, 0xe6, 0xea), fg: Color32::from_rgb(0x1a, 0x1c, 0x20),
    dim: Color32::from_rgb(0x55, 0x5b, 0x66), line: Color32::from_rgb(0xc3, 0xc8, 0xd0),
    accent: Color32::from_rgb(0x0b, 0x62, 0xc4), ok: Color32::from_rgb(0x1f, 0x7a, 0x2e),
    err: Color32::from_rgb(0xc0, 0x25, 0x25), warn: Color32::from_rgb(0x9a, 0x5b, 0x00),
};

pub fn pal(ui: &Ui) -> &'static Pal {
    if ui.visuals().dark_mode { &DARK } else { &LIGHT }
}

pub fn apply(ctx: &egui::Context, dark: bool, size: f32) {
    let p = if dark { &DARK } else { &LIGHT };
    let mut v = if dark { Visuals::dark() } else { Visuals::light() };
    v.panel_fill = p.bg;
    v.window_fill = p.card;
    v.window_stroke = Stroke::new(1.0, p.line);
    v.extreme_bg_color = if dark { Color32::from_rgb(0x1b, 0x1d, 0x21) } else { Color32::WHITE };
    v.hyperlink_color = p.accent;
    v.selection.bg_fill = p.accent.gamma_multiply(if dark { 0.45 } else { 0.3 });
    v.selection.stroke = Stroke::new(1.0, p.fg);
    v.window_shadow = egui::Shadow::NONE;
    v.popup_shadow = egui::Shadow::NONE;
    let r = CornerRadius::same(5);
    let w = &mut v.widgets;
    for (s, fill, line) in [
        (&mut w.noninteractive, p.card, p.line),
        (&mut w.inactive, p.soft, p.line),
        (&mut w.hovered, if dark { Color32::from_rgb(0x4b, 0x50, 0x5b) } else { Color32::from_rgb(0xd3, 0xd9, 0xe1) }, p.accent),
        (&mut w.active, p.accent.gamma_multiply(0.5), p.accent),
        (&mut w.open, p.soft, p.accent),
    ] {
        s.bg_fill = fill;
        s.weak_bg_fill = fill;
        s.bg_stroke = Stroke::new(1.0, line);
        s.fg_stroke = Stroke::new(1.5, p.fg);
        s.corner_radius = r;
        s.expansion = 0.0;
    }
    ctx.set_theme(if dark { egui::Theme::Dark } else { egui::Theme::Light });
    ctx.all_styles_mut(|st| {
        st.visuals = v.clone();
        st.animation_time = 0.0;
        st.spacing.item_spacing = egui::vec2(8.0, 8.0);
        st.spacing.button_padding = egui::vec2(12.0, 6.0);
        st.spacing.menu_margin = Margin::same(10);
        st.spacing.window_margin = Margin::same(18);
        st.spacing.interact_size.y = size * 1.7;
        st.spacing.icon_width = size * 1.15;
        st.spacing.scroll = egui::style::ScrollStyle::solid();
        for (k, f, fam) in [
            (TextStyle::Small, 0.87, FontFamily::Proportional),
            (TextStyle::Body, 1.0, FontFamily::Proportional),
            (TextStyle::Button, 1.0, FontFamily::Proportional),
            (TextStyle::Heading, 1.4, FontFamily::Proportional),
            (TextStyle::Monospace, 0.95, FontFamily::Monospace),
        ] {
            st.text_styles.insert(k, FontId::new((size * f).round(), fam));
        }
    });
}

/// Añade la fuente monoespaciada como respaldo: tiene flechas y símbolos fonéticos.
pub fn fonts(ctx: &egui::Context) {
    let mut f = egui::FontDefinitions::default();
    f.families.entry(FontFamily::Proportional).or_default().push("Hack".into());
    ctx.set_fonts(f);
}

pub fn card<R>(ui: &mut Ui, add: impl FnOnce(&mut Ui) -> R) -> R {
    card_with(ui, None, add)
}

pub fn card_with<R>(ui: &mut Ui, line: Option<Color32>, add: impl FnOnce(&mut Ui) -> R) -> R {
    let p = pal(ui);
    Frame::NONE
        .fill(p.card)
        .stroke(Stroke::new(if line.is_some() { 2.0 } else { 1.0 }, line.unwrap_or(p.line)))
        .corner_radius(8.0)
        .inner_margin(Margin::same(16))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            add(ui)
        })
        .inner
}

pub fn dim(ui: &Ui, s: impl Into<String>) -> RichText {
    RichText::new(s).color(pal(ui).dim)
}
pub fn big(ui: &Ui, s: impl Into<String>, k: f32) -> RichText {
    RichText::new(s).size((TextStyle::Body.resolve(ui.style()).size * k).round())
}

/// Botón principal de la pantalla.
pub fn primary(ui: &mut Ui, s: &str) -> egui::Response {
    let dark = ui.visuals().dark_mode;
    let fg = if dark { Color32::from_rgb(0x10, 0x18, 0x24) } else { Color32::WHITE };
    ui.add(egui::Button::new(RichText::new(s).color(fg)).fill(pal(ui).accent))
}

pub fn mmss(s: u64) -> String {
    format!("{:02}:{:02}", s / 60, s % 60)
}

/// Columna centrada con desplazamiento vertical.
pub fn page<R>(ui: &mut Ui, id: impl std::hash::Hash + std::fmt::Debug, max: f32, add: impl FnOnce(&mut Ui) -> R) -> R {
    egui::ScrollArea::vertical()
        .id_salt(id)
        .auto_shrink([false, false])
        .show(ui, |ui| {
            let side = ((ui.available_width() - max) / 2.0).max(18.0);
            ui.add_space(16.0);
            let w = (ui.available_width() - 36.0).min(max);
            ui.horizontal_top(|ui| {
                ui.spacing_mut().item_spacing.x = 0.0;
                ui.add_space(side);
                ui.vertical(|ui| {
                    ui.spacing_mut().item_spacing.x = 8.0;
                    ui.set_width(w);
                    let r = add(ui);
                    ui.add_space(24.0);
                    r
                })
                .inner
            })
            .inner
        })
        .inner
}
