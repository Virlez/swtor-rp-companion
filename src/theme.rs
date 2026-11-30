//! Palette native et transparence des surfaces. Le texte garde une opacité complète.
use eframe::egui::{self, Color32, CornerRadius, FontId, Frame, RichText, Stroke, TextStyle};
use serde::{Deserialize, Serialize};

pub const TEXT: Color32 = Color32::from_rgb(235, 241, 247);
pub const MUTED: Color32 = Color32::from_rgb(151, 171, 188);
pub const GOLD: Color32 = Color32::from_rgb(231, 191, 124);
pub const TEAL: Color32 = Color32::from_rgb(112, 214, 200);
pub const LINE: Color32 = Color32::from_rgba_premultiplied(16, 20, 23, 36);

#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Appearance {
    pub opacity_percent: u8,
    pub windows_compatibility: bool,
}

impl Default for Appearance {
    fn default() -> Self {
        Self {
            opacity_percent: 78,
            windows_compatibility: cfg!(windows),
        }
    }
}

impl Appearance {
    pub fn normalize(&mut self) {
        self.opacity_percent = self.opacity_percent.clamp(45, 100);
    }
    pub fn background(self) -> Color32 {
        Color32::from_rgba_unmultiplied(10, 18, 27, self.opacity_alpha())
    }
    pub fn overlay_background(self) -> Color32 {
        if self.windows_opacity().is_some() {
            Color32::from_rgb(10, 18, 27)
        } else {
            self.background()
        }
    }
    pub fn windows_opacity(self) -> Option<u8> {
        (cfg!(windows) && self.windows_compatibility).then(|| self.opacity_alpha())
    }
    fn opacity_alpha(self) -> u8 {
        ((u16::from(self.opacity_percent.clamp(45, 100)) * 255 + 50) / 100) as u8
    }
}

pub fn apply(ctx: &egui::Context, appearance: Appearance) {
    let mut v = egui::Visuals::dark();
    v.override_text_color = Some(TEXT);
    v.panel_fill = appearance.overlay_background();
    // Les menus et formulaires sont plus opaques pour garder les champs lisibles.
    v.window_fill = Color32::from_rgba_unmultiplied(17, 27, 39, 247);
    v.extreme_bg_color = Color32::from_rgb(12, 22, 33);
    v.faint_bg_color = Color32::from_rgba_unmultiplied(102, 146, 174, 16);
    v.window_stroke = Stroke::new(1_f32, LINE);
    v.window_corner_radius = CornerRadius::same(14);
    v.menu_corner_radius = CornerRadius::same(10);
    v.selection.bg_fill = Color32::from_rgb(44, 74, 87);
    v.selection.stroke = Stroke::new(1_f32, TEAL);
    v.hyperlink_color = TEAL;
    for widget in [
        &mut v.widgets.inactive,
        &mut v.widgets.hovered,
        &mut v.widgets.active,
        &mut v.widgets.noninteractive,
        &mut v.widgets.open,
    ] {
        widget.corner_radius = CornerRadius::same(8);
        widget.bg_stroke = Stroke::new(1_f32, LINE);
        widget.fg_stroke = Stroke::new(1_f32, TEXT);
    }
    v.widgets.noninteractive.fg_stroke = Stroke::new(1_f32, MUTED);
    v.widgets.inactive.bg_fill = Color32::from_rgb(28, 43, 57);
    v.widgets.inactive.weak_bg_fill = Color32::from_rgba_unmultiplied(100, 145, 173, 20);
    v.widgets.hovered.bg_fill = Color32::from_rgb(40, 61, 77);
    v.widgets.hovered.weak_bg_fill = Color32::from_rgba_unmultiplied(100, 161, 180, 42);
    v.widgets.hovered.bg_stroke = Stroke::new(1_f32, TEAL.gamma_multiply(0.65));
    v.widgets.active.bg_fill = Color32::from_rgb(43, 75, 85);
    v.widgets.active.weak_bg_fill = v.widgets.active.bg_fill;
    ctx.set_visuals(v);
    let mut style = (*ctx.style()).clone();
    style
        .text_styles
        .insert(TextStyle::Body, FontId::proportional(15.));
    style
        .text_styles
        .insert(TextStyle::Button, FontId::proportional(14.));
    style
        .text_styles
        .insert(TextStyle::Small, FontId::proportional(11.));
    style
        .text_styles
        .insert(TextStyle::Heading, FontId::proportional(23.));
    style.spacing.item_spacing = egui::vec2(10., 10.);
    style.spacing.button_padding = egui::vec2(13., 8.);
    style.spacing.window_margin = egui::Margin::same(18);
    ctx.set_style(style);
}

pub fn card() -> Frame {
    Frame::NONE
        .fill(Color32::from_rgba_unmultiplied(88, 131, 158, 14))
        .stroke(Stroke::new(1_f32, LINE))
        .corner_radius(12)
        .inner_margin(16)
}

pub fn caption(ui: &mut egui::Ui, text: &str) {
    ui.label(RichText::new(text).size(11.).color(MUTED).strong());
}

pub fn badge(ui: &mut egui::Ui, text: &str, color: Color32) {
    Frame::NONE
        .fill(color.gamma_multiply(0.12))
        .corner_radius(5)
        .inner_margin(egui::Margin::symmetric(8, 4))
        .show(ui, |ui| {
            ui.label(RichText::new(text).size(10.).color(color).strong());
        });
}

pub fn avatar(ui: &mut egui::Ui, name: &str, color: Color32, size: f32) {
    let initials = name
        .split_whitespace()
        .take(2)
        .filter_map(|s| s.chars().next())
        .collect::<String>()
        .to_uppercase();
    let (rect, _) = ui.allocate_exact_size(egui::vec2(size, size), egui::Sense::hover());
    ui.painter()
        .rect_filled(rect, 9, color.gamma_multiply(0.10));
    ui.painter().rect_stroke(
        rect,
        9,
        Stroke::new(1_f32, color.gamma_multiply(0.3)),
        egui::StrokeKind::Inside,
    );
    ui.painter().text(
        rect.center(),
        egui::Align2::CENTER_CENTER,
        initials,
        FontId::proportional(size * 0.34),
        color,
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn old_settings_get_a_readable_translucent_default() {
        let appearance: Appearance = serde_json::from_str("{}").unwrap();
        assert_eq!(appearance.opacity_percent, 78);
        assert!(appearance.background().a() < 255);
    }
    #[test]
    fn opacity_stays_within_usable_bounds() {
        let mut a = Appearance {
            opacity_percent: 0,
            ..Appearance::default()
        };
        a.normalize();
        assert_eq!(a.opacity_percent, 45);
        a.opacity_percent = 255;
        a.normalize();
        assert_eq!(a.background().a(), 255);
    }
}
