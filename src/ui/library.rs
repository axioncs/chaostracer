use egui::Ui;

use crate::app::App;

pub fn show(app: &mut App, ui: &mut Ui) {
    ui.heading("Library");
    ui.label("M5 stub: grouped titles, status pills, search and detail panel.");
    ui.separator();
    ui.label(format!("categories: {}", app.categories.len()));
}
