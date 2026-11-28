use egui::Ui;

use crate::app::App;

pub fn show(app: &mut App, ui: &mut Ui) {
    ui.heading("Settings");
    ui.label("M5 stub: categories editor, numeric settings, theme, data tools.");
    ui.separator();
    ui.label(format!("daily target: {}", app.config.daily_target_hours));
    ui.label(format!("streak threshold: {}", app.config.streak_threshold));
    ui.label(format!("accent: {}", app.config.accent));
}
