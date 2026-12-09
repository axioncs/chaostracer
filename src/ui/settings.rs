use std::path::PathBuf;

use egui::Ui;

use crate::app::App;
use crate::config::Density;
use crate::model::Category;
use crate::theme;

#[derive(Clone, Debug)]
pub struct CategoryDraft {
    pub id: i64,
    pub name: String,
    pub color: String,
    pub icon: String,
    pub weight: f64,
    pub cap: f64,
    pub has_cap: bool,
}

#[derive(Default)]
pub struct SettingsUi {
    pub drafts: Vec<CategoryDraft>,
    pub new_name: String,
    pub rename: Option<(i64, String)>,
    pub confirm_delete: Option<(i64, i64)>,
    pub export_path: String,
    pub import_path: String,
    pub import_mode: crate::db::ImportMode,
    pub import_file: Option<crate::export::ExportFile>,
    pub import_dry: Option<crate::export::DryRun>,
    pub reset_text: String,
}

pub fn resync(app: &mut App) {
    app.settings.drafts = app
        .all_categories
        .iter()
        .map(|c| CategoryDraft {
            id: c.id,
            name: c.name.clone(),
            color: c.color.clone(),
            icon: c.icon.clone(),
            weight: c.weight,
            cap: c.daily_cap_h.unwrap_or(2.0),
            has_cap: c.daily_cap_h.is_some(),
        })
        .collect();
}

fn after_db_change(app: &mut App) {
    if let Err(e) = app.refresh() {
        app.push_error(format!("Refresh failed: {e}"));
    }
    app.recompute_mood(false);
}

pub fn commit_config(app: &mut App, ctx: &egui::Context, recompute: bool) {
    app.save_config();
    app.apply_theme(ctx);
    if recompute {
        after_db_change(app);
    }
}

pub fn write_draft(app: &mut App, draft: &CategoryDraft) {
    let Ok(Some(mut c)) = app.db.category(draft.id) else {
        app.push_toast("Category no longer exists");
        return;
    };
    c.color = draft.color.clone();
    c.icon = draft.icon.clone();
    c.weight = draft.weight;
    c.daily_cap_h = if draft.has_cap { Some(draft.cap) } else { None };
    if let Err(e) = app.db.update_category(&c) {
        app.push_error(format!("Category update failed: {e}"));
        return;
    }
    after_db_change(app);
}

fn rename_category(app: &mut App, id: i64, name: &str) {
    let name = name.trim();
    if name.is_empty() {
        app.push_toast("Enter a category name");
        return;
    }
    if let Ok(Some(other)) = app.db.category_by_name(name) {
        if other.id != id {
            app.push_toast(format!("'{name}' already exists"));
            return;
        }
    }
    let Ok(Some(mut c)) = app.db.category(id) else {
        return;
    };
    c.name = name.to_string();
    if let Err(e) = app.db.update_category(&c) {
        app.push_error(format!("Rename failed: {e}"));
        return;
    }
    app.settings.rename = None;
    after_db_change(app);
    resync(app);
}

fn add_category(app: &mut App) {
    let name = app.settings.new_name.trim().to_string();
    if name.is_empty() {
        app.push_toast("Enter a category name");
        return;
    }
    if matches!(app.db.category_by_name(&name), Ok(Some(_))) {
        app.push_toast(format!("'{name}' already exists"));
        return;
    }
    let order = app.db.categories().map_or(0, |cats| {
        cats.iter().map(|c| c.sort_order).max().unwrap_or(-1) + 1
    });
    let c = Category {
        name,
        color: "#A78BFA".to_string(),
        icon: "•".to_string(),
        sort_order: order,
        ..Category::default()
    };
    if let Err(e) = app.db.insert_category(c) {
        app.push_error(format!("Add failed: {e}"));
        return;
    }
    app.settings.new_name.clear();
    after_db_change(app);
    resync(app);
}

fn move_category(app: &mut App, idx: usize, delta: isize) {
    let ids: Vec<i64> = app.all_categories.iter().map(|c| c.id).collect();
    let target = idx as isize + delta;
    if target < 0 || target as usize >= ids.len() {
        return;
    }
    if let Err(e) = app.db.swap_category_order(ids[idx], ids[target as usize]) {
        app.push_error(format!("Reorder failed: {e}"));
        return;
    }
    after_db_change(app);
    resync(app);
}

fn delete_category(app: &mut App, id: i64) {
    if let Err(e) = app.db.delete_category(id) {
        app.push_error(format!("Delete failed: {e}"));
        return;
    }
    app.settings.confirm_delete = None;
    after_db_change(app);
    resync(app);
    app.push_toast("Category deleted");
}

fn categories_section(app: &mut App, ui: &mut Ui) {
    let pal = app.palette;
    ui.heading("Categories");
    ui.label(
        egui::RichText::new("Archived categories keep their history but leave quick-add.")
            .small()
            .color(pal.text_dim),
    );
    ui.add_space(6.0);

    let len = app.settings.drafts.len();
    for i in 0..len {
        let mut d = app.settings.drafts[i].clone();
        let mut commit = false;
        egui::Frame::group(ui.style())
            .fill(pal.surface)
            .stroke(egui::Stroke::new(1.0_f32, pal.border))
            .corner_radius(theme::card_rounding(&pal))
            .inner_margin(egui::Margin::same(8))
            .show(ui, |ui| {
                ui.vertical(|ui| {
                    ui.horizontal(|ui| {
                        let mut color = theme::hex(&d.color);
                        let color_resp = ui.color_edit_button_srgba(&mut color);
                        if color_resp.changed() {
                            d.color = theme::color_to_hex(color);
                        }
                        if color_resp.drag_stopped() || color_resp.lost_focus() {
                            commit = true;
                        }
                        let icon_resp = ui.add(
                            egui::TextEdit::singleline(&mut d.icon)
                                .desired_width(30.0)
                                .char_limit(4),
                        );
                        let icon_resp = icon_resp.on_hover_text("Icon");
                        if icon_resp.lost_focus() {
                            commit = true;
                        }
                        ui.label(egui::RichText::new(&d.name).strong());
                        if ui.button("Rename").clicked() {
                            app.settings.rename = Some((d.id, d.name.clone()));
                        }
                        if ui.button("▲").on_hover_text("Move up").clicked() {
                            move_category(app, i, -1);
                        }
                        if ui.button("▼").on_hover_text("Move down").clicked() {
                            move_category(app, i, 1);
                        }
                        let archived = app
                            .all_categories
                            .iter()
                            .find(|c| c.id == d.id)
                            .is_some_and(|c| c.archived);
                        if ui
                            .button(if archived { "Unarchive" } else { "Archive" })
                            .clicked()
                        {
                            if let Ok(Some(mut c)) = app.db.category(d.id) {
                                c.archived = !archived;
                                if let Err(e) = app.db.update_category(&c) {
                                    app.push_error(format!("Archive failed: {e}"));
                                } else {
                                    after_db_change(app);
                                }
                            }
                        }
                        if ui.button("Delete").clicked() {
                            let count = app.db.category_entry_count(d.id).unwrap_or(0);
                            app.settings.confirm_delete = Some((d.id, count));
                        }
                    });
                    ui.horizontal(|ui| {
                        ui.label("Weight");
                        let resp = ui.add(egui::Slider::new(&mut d.weight, 0.0..=2.0));
                        if resp.drag_stopped() || resp.lost_focus() {
                            commit = true;
                        }
                    });
                    ui.horizontal(|ui| {
                        if ui.checkbox(&mut d.has_cap, "Daily cap").changed() {
                            commit = true;
                        }
                        if d.has_cap {
                            let resp = ui.add(
                                egui::DragValue::new(&mut d.cap)
                                    .speed(0.1)
                                    .range(0.0..=24.0)
                                    .suffix(" h"),
                            );
                            if resp.drag_stopped() || resp.lost_focus() {
                                commit = true;
                            }
                        }
                    });
                });
            });
        if commit {
            write_draft(app, &d);
            app.settings.drafts[i] = d;
        }
        ui.add_space(4.0);
    }

    ui.horizontal(|ui| {
        ui.add(
            egui::TextEdit::singleline(&mut app.settings.new_name)
                .hint_text("new category name")
                .desired_width(180.0),
        );
        if ui.button("Add category").clicked() {
            add_category(app);
        }
    });
}

fn numbers_section(app: &mut App, ui: &mut Ui, ctx: &egui::Context) {
    let pal = app.palette;
    ui.add_space(10.0);
    ui.separator();
    ui.heading("Scoring");
    ui.horizontal(|ui| {
        ui.label("Daily target");
        let resp = ui.add(
            egui::DragValue::new(&mut app.config.daily_target_hours)
                .speed(0.1)
                .range(0.25..=24.0)
                .fixed_decimals(2)
                .suffix(" h"),
        );
        if resp.drag_stopped() || resp.lost_focus() {
            commit_config(app, ctx, true);
        }
    });
    ui.horizontal(|ui| {
        ui.label("Streak threshold");
        if ui
            .add(
                egui::DragValue::new(&mut app.config.streak_threshold)
                    .speed(1.0)
                    .range(0.0..=100.0),
            )
            .changed()
        {
            commit_config(app, ctx, false);
        }
    });
    if ui
        .checkbox(
            &mut app.config.skip_empty_days,
            "Skip empty days in averages",
        )
        .changed()
    {
        commit_config(app, ctx, false);
    }
    ui.horizontal(|ui| {
        ui.label("EMA alpha");
        if ui
            .add(
                egui::DragValue::new(&mut app.config.ema_alpha)
                    .speed(0.01)
                    .range(0.0..=1.0)
                    .fixed_decimals(2),
            )
            .changed()
        {
            commit_config(app, ctx, false);
        }
    });
    ui.label(
        egui::RichText::new(format!("Current score {:.1} / 100", app.today_score))
            .color(pal.text_dim),
    );
}

fn commit_on_release(resp: &egui::Response, app: &mut App, ctx: &egui::Context) {
    if resp.changed() {
        app.apply_theme(ctx);
    }
    if resp.drag_stopped() || resp.lost_focus() {
        commit_config(app, ctx, false);
    }
}

fn percent(v: f64, _range: std::ops::RangeInclusive<usize>) -> String {
    format!("{:.0}%", v * 100.0)
}

fn appearance_section(app: &mut App, ui: &mut Ui, ctx: &egui::Context) {
    let pal = app.palette;
    ui.add_space(10.0);
    ui.separator();
    ui.heading("Appearance");
    ui.horizontal(|ui| {
        ui.label("UI scale");
        let resp = ui.add(
            egui::Slider::new(&mut app.config.ui_scale, 0.8..=2.0)
                .step_by(0.1)
                .custom_formatter(percent),
        );
        commit_on_release(&resp, app, ctx);
        if ui.button("Reset").clicked() {
            app.config.ui_scale = 1.0;
            commit_config(app, ctx, false);
        }
    });
    ui.horizontal(|ui| {
        ui.label("Text size");
        let resp = ui.add(
            egui::Slider::new(&mut app.config.text_scale, 0.85..=1.3)
                .step_by(0.05)
                .custom_formatter(percent),
        );
        commit_on_release(&resp, app, ctx);
        if ui.button("Reset").clicked() {
            app.config.text_scale = 1.0;
            commit_config(app, ctx, false);
        }
    });
    ui.horizontal(|ui| {
        ui.label("Density");
        for density in [Density::Compact, Density::Comfortable, Density::Spacious] {
            if ui
                .radio_value(&mut app.config.density, density, density.label())
                .changed()
            {
                commit_config(app, ctx, false);
            }
        }
    });
    ui.horizontal_wrapped(|ui| {
        for swatch in [
            "#A78BFA", "#F472B6", "#4ADE80", "#FBBF24", "#F87171", "#38BDF8",
        ] {
            let color = theme::hex(swatch);
            let selected = app.config.accent.eq_ignore_ascii_case(swatch);
            let btn = egui::Button::new("    ")
                .fill(color)
                .stroke(egui::Stroke::new(
                    if selected { 2.0_f32 } else { 1.0_f32 },
                    if selected {
                        app.palette.text
                    } else {
                        app.palette.border
                    },
                ))
                .corner_radius(theme::control_rounding(&pal));
            if ui.add(btn).on_hover_text(swatch).clicked() {
                app.config.accent = swatch.to_string();
                commit_config(app, ctx, false);
            }
        }
    });
    ui.horizontal(|ui| {
        ui.label("Custom accent");
        let mut color = theme::hex(&app.config.accent);
        let resp = ui.color_edit_button_srgba(&mut color);
        if resp.changed() {
            app.config.accent = theme::color_to_hex(color);
            app.apply_theme(ctx);
        }
        if resp.drag_stopped() || resp.lost_focus() {
            commit_config(app, ctx, false);
        }
    });
    ui.horizontal(|ui| {
        ui.label("Card roundness");
        let resp = ui.add(
            egui::Slider::new(&mut app.config.card_radius, 0.0..=40.0)
                .custom_formatter(|v, _| format!("{:.0} px", v)),
        );
        commit_on_release(&resp, app, ctx);
    });
    if ui
        .checkbox(
            &mut app.config.reduce_motion,
            "Reduce motion (no blink, bob, breathing or confetti)",
        )
        .changed()
    {
        commit_config(app, ctx, false);
    }
    ui.add_space(8.0);
    let pal = app.palette;
    theme::card_frame(&pal, ui, |ui| {
        ui.set_width(ui.available_width());
        ui.label(
            theme::heavy("Preview")
                .size(theme::fs(17.0))
                .color(pal.text),
        );
        ui.label(
            egui::RichText::new("Body text at the current text size.")
                .size(theme::fs(14.0))
                .color(pal.text),
        );
        ui.label(
            egui::RichText::new("Small dim text for secondary details.")
                .size(theme::fs(12.0))
                .color(pal.text_dim),
        );
        ui.horizontal(|ui| {
            crate::ui::widgets::pill(ui, "+12 pts", pal.success);
            ui.label(theme::bold("2.00 h").color(pal.text_dim));
        });
        ui.label(
            egui::RichText::new(format!(
                "UI scale {:.0}% · text size {:.0}% · {}",
                app.config.ui_scale * 100.0,
                app.config.text_scale * 100.0,
                app.config.density.label()
            ))
            .size(theme::fs(12.0))
            .color(pal.text_dim),
        );
    });
}

fn mascot_section(app: &mut App, ui: &mut Ui, ctx: &egui::Context) {
    ui.add_space(10.0);
    ui.separator();
    ui.heading("Mascot");
    if ui
        .checkbox(&mut app.config.mascot_enabled, "Mascot enabled")
        .changed()
    {
        commit_config(app, ctx, false);
    }
    ui.horizontal(|ui| {
        ui.label("Size");
        if ui
            .add(
                egui::DragValue::new(&mut app.config.mascot_size)
                    .speed(0.05)
                    .range(0.25..=4.0)
                    .fixed_decimals(2),
            )
            .changed()
        {
            commit_config(app, ctx, false);
        }
    });
    ui.horizontal(|ui| {
        ui.label("Bubble interval (s)");
        if ui
            .add(egui::DragValue::new(&mut app.config.bubble_interval_secs).range(10..=3600))
            .changed()
        {
            commit_config(app, ctx, false);
        }
    });
    if ui.button("Reload dialogues").clicked() {
        app.reload_dialogues();
    }
    if ui
        .checkbox(
            &mut app.config.mascot_dev,
            "Mascot dev — mood label and mood chips on Today",
        )
        .changed()
    {
        commit_config(app, ctx, false);
    }
}

fn data_section(app: &mut App, ui: &mut Ui) {
    ui.add_space(10.0);
    ui.separator();
    ui.heading("Data");
    ui.label("Export path");
    ui.add(egui::TextEdit::singleline(&mut app.settings.export_path).desired_width(420.0));
    ui.horizontal(|ui| {
        if ui.button("Export JSON").clicked() {
            let path = PathBuf::from(&app.settings.export_path);
            match crate::export::write_json(&app.db, &app.config, &path) {
                Ok(n) => app.push_toast(format!("Exported {n} entries to {}", path.display())),
                Err(e) => app.push_error(format!("Export failed: {e}")),
            }
        }
        if ui.button("Export CSV").clicked() {
            let path = crate::export::csv_path_for(&PathBuf::from(&app.settings.export_path));
            match crate::export::write_csv(&app.db, &path) {
                Ok(n) => app.push_toast(format!("Exported {n} entries to {}", path.display())),
                Err(e) => app.push_error(format!("Export failed: {e}")),
            }
        }
    });
    ui.label("Import path");
    ui.add(egui::TextEdit::singleline(&mut app.settings.import_path).desired_width(420.0));
    ui.horizontal(|ui| {
        ui.radio_value(
            &mut app.settings.import_mode,
            crate::db::ImportMode::Merge,
            "Merge",
        );
        ui.radio_value(
            &mut app.settings.import_mode,
            crate::db::ImportMode::Replace,
            "Replace",
        );
        if ui.button("Import").clicked() {
            let path = PathBuf::from(&app.settings.import_path);
            match crate::export::load(&path) {
                Ok(file) => {
                    match crate::export::dry_run(
                        &app.db,
                        &app.config,
                        &file,
                        app.settings.import_mode,
                    ) {
                        Ok(run) => {
                            app.settings.import_file = Some(file);
                            app.settings.import_dry = Some(run);
                        }
                        Err(e) => app.push_error(format!("Import preview failed: {e}")),
                    }
                }
                Err(e) => app.push_toast(format!("Import file invalid: {e}")),
            }
        }
    });
    ui.horizontal(|ui| {
        if ui.button("Open data folder").clicked() {
            let dir = crate::export::app_data_dir(app);
            if let Err(e) = std::process::Command::new("xdg-open").arg(&dir).spawn() {
                app.push_error(format!("xdg-open failed ({e}); folder: {}", dir.display()));
            }
        }
    });
    ui.horizontal(|ui| {
        ui.label("Type RESET to wipe data");
        ui.add(egui::TextEdit::singleline(&mut app.settings.reset_text).desired_width(90.0));
        if ui.button("Reset data").clicked() {
            if app.settings.reset_text.trim() == "RESET" {
                match crate::export::reset_with_backup(app) {
                    Ok(backup) => {
                        app.push_toast(format!("Data reset; backup at {}", backup.display()))
                    }
                    Err(e) => app.push_error(format!("Reset failed: {e}")),
                }
                app.settings.reset_text.clear();
            } else {
                app.push_toast("Type RESET exactly to wipe data");
            }
        }
    });
}

fn dialogs(app: &mut App, ctx: &egui::Context) {
    if let Some((id, buffer)) = app.settings.rename.clone() {
        let mut open = true;
        let mut text = buffer;
        let mut save = false;
        egui::Window::new("Rename category")
            .open(&mut open)
            .resizable(false)
            .collapsible(false)
            .show(ctx, |ui| {
                ui.text_edit_singleline(&mut text);
                if ui.button("Rename").clicked() {
                    save = true;
                }
                if ui.button("Cancel").clicked() {
                    app.settings.rename = None;
                }
            });
        if save {
            rename_category(app, id, &text);
        }
        if !open {
            app.settings.rename = None;
        }
    }
    if let Some((id, count)) = app.settings.confirm_delete {
        let mut open = true;
        let mut confirm = false;
        egui::Window::new("Delete category")
            .open(&mut open)
            .resizable(false)
            .collapsible(false)
            .show(ctx, |ui| {
                ui.label(format!("Delete this category and its {count} entries?"));
                ui.label(egui::RichText::new("This cannot be undone.").color(app.palette.danger));
                if ui.button("Delete").clicked() {
                    confirm = true;
                }
                if ui.button("Cancel").clicked() {
                    app.settings.confirm_delete = None;
                }
            });
        if confirm {
            delete_category(app, id);
        }
        if !open {
            app.settings.confirm_delete = None;
        }
    }

    if let (Some(file), Some(run)) = (
        app.settings.import_file.clone(),
        app.settings.import_dry.clone(),
    ) {
        let mut open = true;
        let mut confirm = false;
        egui::Window::new("Import preview")
            .open(&mut open)
            .resizable(false)
            .collapsible(false)
            .show(ctx, |ui| {
                ui.label(egui::RichText::new(format!("Mode: {:?}", run.mode)).strong());
                ui.label(format!(
                    "Categories: add {} · replace {}",
                    run.counts.categories, run.replace_categories
                ));
                ui.label(format!(
                    "Titles: add {} · replace {}",
                    run.counts.titles, run.replace_titles
                ));
                ui.label(format!(
                    "Entries: add {} · skip {} · replace {}",
                    run.counts.entries, run.counts.skipped_entries, run.replace_entries
                ));
                for change in &run.config_changes {
                    ui.label(egui::RichText::new(change).color(app.palette.warn));
                }
                ui.add_space(6.0);
                if ui.button("Confirm import").clicked() {
                    confirm = true;
                }
                if ui.button("Cancel").clicked() {
                    app.settings.import_file = None;
                    app.settings.import_dry = None;
                }
            });
        if confirm {
            match crate::export::apply(app, &file, &run) {
                Ok(counts) => app.push_toast(format!(
                    "Imported {} categories, {} titles, {} entries ({} skipped)",
                    counts.categories, counts.titles, counts.entries, counts.skipped_entries
                )),
                Err(e) => app.push_error(format!("Import failed: {e}")),
            }
            app.settings.import_file = None;
            app.settings.import_dry = None;
        }
        if !open {
            app.settings.import_file = None;
            app.settings.import_dry = None;
        }
    }
}

pub fn show(app: &mut App, ui: &mut Ui) {
    if app.settings.drafts.len() != app.all_categories.len() {
        resync(app);
    }
    if app.settings.export_path.is_empty() {
        app.settings.export_path = crate::export::default_export_path()
            .map(|p| p.to_string_lossy().to_string())
            .unwrap_or_else(|_| "exports/chaostracer.json".to_string());
        app.settings.import_path = app.settings.export_path.clone();
    }
    let ctx = ui.ctx().clone();
    ui.heading("Settings");
    ui.add_space(8.0);
    egui::ScrollArea::vertical().show(ui, |ui| {
        categories_section(app, ui);
        numbers_section(app, ui, &ctx);
        appearance_section(app, ui, &ctx);
        mascot_section(app, ui, &ctx);
        data_section(app, ui);
    });
    dialogs(app, &ctx);
}
