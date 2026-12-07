use egui::Ui;

use crate::app::App;
use crate::mascot::Mood;

pub fn show(app: &mut App, ui: &mut Ui) {
    ui.heading("Settings");
    ui.checkbox(&mut app.config.mascot_enabled, "Mascot enabled");
    ui.horizontal(|ui| {
        ui.label("Mascot size");
        ui.add(
            egui::DragValue::new(&mut app.config.mascot_size)
                .speed(0.05)
                .range(0.25..=4.0)
                .fixed_decimals(2),
        );
    });
    ui.horizontal(|ui| {
        ui.label("Bubble interval (s)");
        ui.add(egui::DragValue::new(&mut app.config.bubble_interval_secs).range(10..=3600));
    });
    if ui.button("Save settings").clicked() {
        app.save_config();
    }
    ui.separator();
    ui.label(egui::RichText::new("Mascot dev").strong());
    ui.checkbox(&mut app.config.mascot_dev, "Show mood label on sprite");
    ui.horizontal_wrapped(|ui| {
        for m in [
            Mood::Sleepy,
            Mood::Angry,
            Mood::Nudging,
            Mood::Happy,
            Mood::Ecstatic,
        ] {
            if ui.button(format!("Force {}", m.key())).clicked() {
                app.force_mood(m);
            }
        }
    });
    ui.horizontal(|ui| {
        if ui.button("Auto mood").clicked() {
            app.clear_forced_mood();
        }
        if ui.button("Reload dialogues").clicked() {
            app.reload_dialogues();
        }
    });
}
