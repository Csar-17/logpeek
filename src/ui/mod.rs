pub mod search_bar;
pub mod status_bar;
pub mod tab_bar;
pub mod virtual_view;

use eframe::egui::{self, Color32, Stroke, vec2};

pub const BG: Color32 = Color32::from_rgb(14, 19, 25);
pub const PANEL: Color32 = Color32::from_rgb(22, 29, 37);
pub const BORDER: Color32 = Color32::from_rgb(42, 54, 65);
pub const ACCENT: Color32 = Color32::from_rgb(76, 230, 195);
pub const MUTED: Color32 = Color32::from_rgb(142, 163, 181);
pub const TEXT: Color32 = Color32::from_rgb(215, 226, 236);
pub const SELECTED: Color32 = Color32::from_rgb(23, 62, 63);
pub const WARNING: Color32 = Color32::from_rgb(255, 190, 102);

pub fn style(ctx: &egui::Context) {
    ctx.set_theme(egui::Theme::Dark);
    let mut visuals = egui::Visuals::dark();
    visuals.panel_fill = BG;
    visuals.window_fill = PANEL;
    visuals.window_stroke = Stroke::new(1.0, BORDER);
    visuals.faint_bg_color = PANEL;
    visuals.extreme_bg_color = BG;
    visuals.selection.bg_fill = SELECTED;
    visuals.selection.stroke = Stroke::new(1.0, ACCENT);
    visuals.widgets.noninteractive.bg_stroke = Stroke::new(1.0, BORDER);
    visuals.widgets.noninteractive.fg_stroke.color = TEXT;
    visuals.widgets.inactive.weak_bg_fill = BORDER;
    visuals.widgets.inactive.fg_stroke.color = TEXT;
    visuals.widgets.hovered.weak_bg_fill = SELECTED;
    visuals.widgets.hovered.fg_stroke.color = ACCENT;
    visuals.widgets.hovered.bg_stroke = Stroke::new(1.0, ACCENT);
    visuals.text_cursor.blink = false;
    ctx.set_visuals(visuals);
    ctx.global_style_mut(|s| {
        s.spacing.interact_size.y = 25.0;
        s.spacing.button_padding = vec2(9.0, 4.0);
        s.spacing.item_spacing = vec2(6.0, 5.0);
        s.animation_time = 0.08;
    });
}

pub fn frame() -> egui::Frame {
    egui::Frame::new()
        .fill(PANEL)
        .inner_margin(egui::Margin::symmetric(10, 6))
}
