use egui::Ui;

use crate::app::App;

pub fn show(app: &mut App, ui: &mut Ui) {
    ui.heading("Stats");
    ui.label("M4 stub: range toggle, charts, heatmap, stat cards.");
    ui.separator();
    ui.label(format!("entries in db: {}", app.entry_count));
}
