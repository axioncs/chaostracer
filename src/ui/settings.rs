use std::path::PathBuf;

use egui::Ui;
use egui_extras::{Size, StripBuilder};

use crate::app::App;
use crate::config::{Config, Density};
use crate::mascot;
use crate::model::Category;
use crate::theme;
use crate::ui::widgets;

#[derive(Clone, Copy, PartialEq, Eq, Default)]
pub enum SettingsTab {
    #[default]
    Appearance,
    Categories,
    Scoring,
    Mascot,
    Data,
    About,
}

impl SettingsTab {
    pub const ALL: [Self; 6] = [
        Self::Appearance,
        Self::Categories,
        Self::Scoring,
        Self::Mascot,
        Self::Data,
        Self::About,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::Appearance => "Appearance",
            Self::Categories => "Categories",
            Self::Scoring => "Scoring",
            Self::Mascot => "Mascot",
            Self::Data => "Data",
            Self::About => "About",
        }
    }
}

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

#[derive(Clone, Debug, PartialEq)]
pub struct AppearanceDraft {
    pub ui_scale: f64,
    pub text_scale: f64,
    pub density: Density,
    pub accent: String,
    pub card_radius: f64,
    pub reduce_motion: bool,
}

impl AppearanceDraft {
    pub fn from_config(config: &Config) -> Self {
        Self {
            ui_scale: config.ui_scale,
            text_scale: config.text_scale,
            density: config.density,
            accent: config.accent.clone(),
            card_radius: config.card_radius,
            reduce_motion: config.reduce_motion,
        }
    }

    pub fn apply_to(&self, config: &mut Config) {
        config.ui_scale = self.ui_scale;
        config.text_scale = self.text_scale;
        config.density = self.density;
        config.accent = self.accent.clone();
        config.card_radius = self.card_radius;
        config.reduce_motion = self.reduce_motion;
    }
}

#[derive(Default)]
pub struct SettingsUi {
    pub tab: SettingsTab,
    pub appearance: Option<AppearanceDraft>,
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

fn save_on_release(resp: &egui::Response, app: &mut App, ctx: &egui::Context, recompute: bool) {
    if resp.drag_stopped() || resp.lost_focus() {
        commit_config(app, ctx, recompute);
    }
}

fn percent(v: f64, _range: std::ops::RangeInclusive<usize>) -> String {
    format!("{:.0}%", v * 100.0)
}

const MIN_CAP_H: f64 = 0.25;

pub fn write_draft(app: &mut App, draft: &CategoryDraft) {
    let Ok(Some(mut c)) = app.db.category(draft.id) else {
        app.push_toast("Category no longer exists");
        return;
    };
    c.color = draft.color.clone();
    // Import rejects an empty icon or a zero cap, so never store either.
    c.icon = match draft.icon.trim() {
        "" => "•".to_string(),
        icon => icon.to_string(),
    };
    c.weight = draft.weight;
    c.daily_cap_h = draft.has_cap.then(|| draft.cap.clamp(MIN_CAP_H, 24.0));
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

fn toggle_archive(app: &mut App, id: i64, archived: bool) {
    if let Ok(Some(mut c)) = app.db.category(id) {
        c.archived = !archived;
        if let Err(e) = app.db.update_category(&c) {
            app.push_error(format!("Archive failed: {e}"));
        } else {
            after_db_change(app);
            resync(app);
        }
    }
}

fn categories_tab(app: &mut App, ui: &mut Ui) {
    let pal = app.palette;
    theme::section_card(&pal, ui, "Categories", |ui| {
        ui.label(
            egui::RichText::new(
                "Archived categories keep their history but leave quick-add. \
                 Double-click a name to rename it.",
            )
            .small()
            .color(pal.text_dim),
        );
        ui.add_space(8.0);

        let len = app.settings.drafts.len();
        for i in 0..len {
            let mut d = app.settings.drafts[i].clone();
            let mut commit = false;
            let mut rename_commit: Option<(i64, String)> = None;
            egui::Frame::group(ui.style())
                .fill(pal.surface)
                .stroke(egui::Stroke::new(1.0_f32, pal.border))
                .corner_radius(theme::control_rounding(&pal))
                .inner_margin(egui::Margin::same(10))
                .show(ui, |ui| {
                    ui.vertical(|ui| {
                        ui.horizontal(|ui| {
                            let mut color = theme::hex(&d.color);
                            let color_resp = ui.color_edit_button_srgba(&mut color);
                            if color_resp.changed() {
                                d.color = theme::color_to_hex(color);
                            }
                            // The picker is a popup, so the button never reports
                            // a drag: commit once the pointer is up.
                            let recoloured = app
                                .all_categories
                                .iter()
                                .any(|c| c.id == d.id && c.color != d.color);
                            if recoloured && !ui.input(|i| i.pointer.any_down()) {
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
                            let editing = app
                                .settings
                                .rename
                                .as_ref()
                                .is_some_and(|(id, _)| *id == d.id);
                            if editing {
                                let mut text = app
                                    .settings
                                    .rename
                                    .clone()
                                    .map(|(_, t)| t)
                                    .unwrap_or_default();
                                let resp = ui.add(
                                    egui::TextEdit::singleline(&mut text).desired_width(160.0),
                                );
                                if resp.changed() {
                                    app.settings.rename = Some((d.id, text.clone()));
                                }
                                // Escape drops focus before this runs, so test the
                                // key alone or it would commit through lost_focus.
                                if ui.input(|inp| inp.key_pressed(egui::Key::Escape)) {
                                    app.settings.rename = None;
                                } else if (resp.has_focus()
                                    && ui.input(|inp| inp.key_pressed(egui::Key::Enter)))
                                    || resp.lost_focus()
                                {
                                    rename_commit = Some((d.id, text));
                                }
                            } else {
                                let resp = ui.add(
                                    egui::Label::new(egui::RichText::new(&d.name).strong())
                                        .sense(egui::Sense::click()),
                                );
                                if resp.double_clicked() {
                                    app.settings.rename = Some((d.id, d.name.clone()));
                                }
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
                            ui.menu_button("⋯", |ui| {
                                if ui
                                    .button(if archived { "Unarchive" } else { "Archive" })
                                    .clicked()
                                {
                                    toggle_archive(app, d.id, archived);
                                    ui.close();
                                }
                                if ui.button("Delete").clicked() {
                                    let count = app.db.category_entry_count(d.id).unwrap_or(0);
                                    app.settings.confirm_delete = Some((d.id, count));
                                    ui.close();
                                }
                            });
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
                                        .range(MIN_CAP_H..=24.0)
                                        .suffix(" h"),
                                );
                                if resp.drag_stopped() || resp.lost_focus() {
                                    commit = true;
                                }
                            }
                        });
                    });
                });
            // Keep in-progress edits; skip if a move or archive resynced the list.
            if app.settings.drafts.get(i).is_some_and(|x| x.id == d.id) {
                app.settings.drafts[i] = d.clone();
            }
            if let Some((rid, text)) = rename_commit {
                rename_category(app, rid, &text);
            } else if commit {
                if d.icon.trim().is_empty()
                    && app.settings.drafts.get(i).is_some_and(|x| x.id == d.id)
                {
                    app.settings.drafts[i].icon = "•".to_string();
                }
                write_draft(app, &d);
            }
            ui.add_space(6.0);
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
    });
}

fn scoring_tab(app: &mut App, ui: &mut Ui, ctx: &egui::Context) {
    let pal = app.palette;
    theme::section_card(&pal, ui, "Scoring", |ui| {
        widgets::setting_row(ui, &pal, "Daily target", "Hours for a full score.", |ui| {
            let resp = ui.add(
                egui::DragValue::new(&mut app.config.daily_target_hours)
                    .speed(0.1)
                    .range(0.25..=24.0)
                    .fixed_decimals(2)
                    .suffix(" h"),
            );
            save_on_release(&resp, app, ctx, true);
        });
        widgets::setting_row(
            ui,
            &pal,
            "Streak threshold",
            "Minimum daily score (%) to keep a streak.",
            |ui| {
                let resp = ui.add(
                    egui::DragValue::new(&mut app.config.streak_threshold)
                        .speed(1.0)
                        .range(0.0..=100.0),
                );
                save_on_release(&resp, app, ctx, false);
            },
        );
        widgets::setting_row(
            ui,
            &pal,
            "Skip empty days",
            "Exclude days with no entries from averages.",
            |ui| {
                if widgets::toggle_switch(ui, &mut app.config.skip_empty_days, &pal).clicked() {
                    commit_config(app, ctx, false);
                }
            },
        );
        widgets::setting_row(
            ui,
            &pal,
            "EMA alpha",
            "Smoothing factor for the exponential average (0–1).",
            |ui| {
                let resp = ui.add(
                    egui::DragValue::new(&mut app.config.ema_alpha)
                        .speed(0.01)
                        .range(0.0..=1.0)
                        .fixed_decimals(2),
                );
                save_on_release(&resp, app, ctx, false);
            },
        );
        ui.label(
            egui::RichText::new(format!("Current score {:.1} / 100", app.today_score))
                .color(pal.text_dim),
        );
    });
}

fn appearance_tab(app: &mut App, ui: &mut Ui, ctx: &egui::Context) {
    let pal = app.palette;
    if app.settings.appearance.is_none() {
        app.settings.appearance = Some(AppearanceDraft::from_config(&app.config));
    }
    let mut draft = app.settings.appearance.clone().unwrap();
    let dirty = draft != AppearanceDraft::from_config(&app.config);
    let mut apply = false;
    let mut revert = false;
    theme::section_card(&pal, ui, "Appearance", |ui| {
        widgets::setting_row(ui, &pal, "UI scale", "Scales the whole interface.", |ui| {
            ui.add(
                egui::Slider::new(&mut draft.ui_scale, 0.8..=2.0)
                    .step_by(0.1)
                    .custom_formatter(percent),
            );
            if ui.button("Reset").clicked() {
                draft.ui_scale = 1.0;
            }
        });
        widgets::setting_row(ui, &pal, "Text size", "Scales text only.", |ui| {
            ui.add(
                egui::Slider::new(&mut draft.text_scale, 0.85..=1.3)
                    .step_by(0.05)
                    .custom_formatter(percent),
            );
            if ui.button("Reset").clicked() {
                draft.text_scale = 1.0;
            }
        });
        widgets::setting_row(ui, &pal, "Density", "Spacing between controls.", |ui| {
            let densities = [Density::Compact, Density::Comfortable, Density::Spacious];
            let labels = ["Compact", "Comfortable", "Spacious"];
            let selected = densities
                .iter()
                .position(|d| *d == draft.density)
                .unwrap_or(1);
            if let Some(i) = widgets::segmented(ui, &labels, selected, &pal) {
                draft.density = densities[i];
            }
        });
        widgets::setting_row(ui, &pal, "Accent", "Preset colours.", |ui| {
            ui.horizontal_wrapped(|ui| {
                for swatch in [
                    "#A78BFA", "#F472B6", "#F87171", "#FB923C", "#FBBF24", "#A3E635", "#4ADE80",
                    "#2DD4BF", "#38BDF8", "#60A5FA", "#818CF8", "#E879F9",
                ] {
                    let color = theme::hex(swatch);
                    let selected = draft.accent.eq_ignore_ascii_case(swatch);
                    let btn = egui::Button::new("    ")
                        .fill(color)
                        .stroke(egui::Stroke::new(
                            if selected { 2.0_f32 } else { 1.0_f32 },
                            if selected { pal.text } else { pal.border },
                        ))
                        .corner_radius(theme::control_rounding(&pal));
                    if ui.add(btn).on_hover_text(swatch).clicked() {
                        draft.accent = swatch.to_string();
                    }
                }
            });
        });
        widgets::setting_row(ui, &pal, "Custom accent", "", |ui| {
            let mut color = theme::hex(&draft.accent);
            if ui.color_edit_button_srgba(&mut color).changed() {
                draft.accent = theme::color_to_hex(color);
            }
        });
        widgets::setting_row(
            ui,
            &pal,
            "Card roundness",
            "Corner radius of cards and panels.",
            |ui| {
                ui.add(
                    egui::Slider::new(&mut draft.card_radius, 0.0..=40.0)
                        .custom_formatter(|v, _| format!("{:.0} px", v)),
                );
            },
        );
        widgets::setting_row(
            ui,
            &pal,
            "Turn on animations",
            "Blink, bob, breathing and confetti. Off by default.",
            |ui| {
                let mut animations_on = !draft.reduce_motion;
                widgets::toggle_switch(ui, &mut animations_on, &pal);
                draft.reduce_motion = !animations_on;
            },
        );
        ui.horizontal(|ui| {
            if ui.add_enabled(dirty, egui::Button::new("Apply")).clicked() {
                apply = true;
            }
            if ui.add_enabled(dirty, egui::Button::new("Cancel")).clicked() {
                revert = true;
            }
            if dirty {
                ui.label(egui::RichText::new("Unsaved changes").color(pal.warn));
            }
        });
    });
    if apply {
        draft.apply_to(&mut app.config);
        app.config.sanitize();
        app.settings.appearance = None;
        commit_config(app, ctx, false);
        app.push_toast("Appearance applied");
    } else if revert {
        app.settings.appearance = None;
    } else {
        app.settings.appearance = Some(draft.clone());
    }
    ui.add_space(12.0);
    let pal = app.palette;
    theme::section_card(&pal, ui, "Preview", |ui| {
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
            widgets::pill(ui, "+12 pts", pal.success);
            ui.label(theme::bold("2.00 h").color(pal.text_dim));
        });
        ui.label(
            egui::RichText::new(format!(
                "UI scale {:.0}% · text size {:.0}% · {}",
                draft.ui_scale * 100.0,
                draft.text_scale * 100.0,
                draft.density.label()
            ))
            .size(theme::fs(12.0))
            .color(pal.text_dim),
        );
    });
}

fn mascot_tab(app: &mut App, ui: &mut Ui, ctx: &egui::Context) {
    let pal = app.palette;
    theme::section_card(&pal, ui, "Mascot", |ui| {
        widgets::setting_row(ui, &pal, "Character", "Sprite pack shown on Today.", |ui| {
            ui.horizontal_wrapped(|ui| {
                for (id, label) in mascot::MASCOTS {
                    let selected = app.config.mascot == id;
                    let resp = widgets::pill_button(
                        ui,
                        label,
                        if selected {
                            theme::readable_on(pal.accent)
                        } else {
                            pal.text_dim
                        },
                        if selected {
                            pal.accent
                        } else {
                            pal.surface_alt
                        },
                        if selected {
                            theme::brighten(pal.accent, 0.1)
                        } else {
                            pal.surface_hover
                        },
                        if selected { pal.accent } else { pal.border },
                    );
                    if resp.clicked() {
                        app.set_mascot(id);
                    }
                }
            });
        });
        widgets::setting_row(ui, &pal, "Mascot enabled", "", |ui| {
            if widgets::toggle_switch(ui, &mut app.config.mascot_enabled, &pal).clicked() {
                commit_config(app, ctx, false);
            }
        });
        widgets::setting_row(ui, &pal, "Size", "Sprite size multiplier.", |ui| {
            let resp = ui.add(
                egui::DragValue::new(&mut app.config.mascot_size)
                    .speed(0.05)
                    .range(0.25..=4.0)
                    .fixed_decimals(2),
            );
            save_on_release(&resp, app, ctx, false);
        });
        widgets::setting_row(
            ui,
            &pal,
            "Bubble interval (s)",
            "How often the mascot's mood line changes.",
            |ui| {
                let resp = ui.add(
                    egui::DragValue::new(&mut app.config.bubble_interval_secs).range(10..=3600),
                );
                save_on_release(&resp, app, ctx, false);
            },
        );
        widgets::setting_row(ui, &pal, "Dialogues", "Reload lines from disk.", |ui| {
            if ui.button("Reload dialogues").clicked() {
                app.reload_dialogues();
            }
        });
    });
}

fn data_tab(app: &mut App, ui: &mut Ui) {
    let pal = app.palette;
    theme::section_card(&pal, ui, "Export", |ui| {
        let folder = crate::export::default_export_path()
            .ok()
            .and_then(|p| p.parent().map(|f| f.to_path_buf()));
        let folder_text = folder
            .as_ref()
            .map(|f| f.display().to_string())
            .unwrap_or_else(|| "exports/".to_string());
        ui.label(
            egui::RichText::new(format!("Default export folder: {folder_text}"))
                .small()
                .color(pal.text_dim),
        );
        ui.add_space(8.0);
        widgets::setting_row(ui, &pal, "Export path", "", |ui| {
            ui.add(egui::TextEdit::singleline(&mut app.settings.export_path).desired_width(320.0));
        });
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
            if ui.button("Open data folder").clicked() {
                let dir = crate::export::app_data_dir(app);
                if let Err(e) = std::process::Command::new("xdg-open").arg(&dir).spawn() {
                    app.push_error(format!("xdg-open failed ({e}); folder: {}", dir.display()));
                }
            }
        });
    });
    ui.add_space(12.0);
    theme::section_card(&pal, ui, "Import", |ui| {
        widgets::setting_row(ui, &pal, "Import path", "", |ui| {
            ui.add(egui::TextEdit::singleline(&mut app.settings.import_path).desired_width(320.0));
        });
        widgets::setting_row(ui, &pal, "Mode", "", |ui| {
            let selected = match app.settings.import_mode {
                crate::db::ImportMode::Merge => 0,
                crate::db::ImportMode::Replace => 1,
            };
            if let Some(i) = widgets::segmented(ui, &["Merge", "Replace"], selected, &pal) {
                app.settings.import_mode = match i {
                    0 => crate::db::ImportMode::Merge,
                    _ => crate::db::ImportMode::Replace,
                };
            }
        });
        if ui.button("Import").clicked() {
            let path = PathBuf::from(&app.settings.import_path);
            match crate::export::load(&path) {
                Ok(file) => match crate::export::dry_run(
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
                },
                Err(e) => app.push_toast(format!("Import file invalid: {e}")),
            }
        }
    });
    ui.add_space(12.0);
    theme::section_card(&pal, ui, "Danger zone", |ui| {
        ui.label(
            egui::RichText::new(
                "Resetting wipes all entries, titles and categories. \
                 A timestamped backup is written first.",
            )
            .small()
            .color(pal.danger),
        );
        ui.add_space(8.0);
        ui.horizontal(|ui| {
            ui.label("Type RESET to wipe data");
            ui.add(egui::TextEdit::singleline(&mut app.settings.reset_text).desired_width(110.0));
            if ui
                .button(egui::RichText::new("Reset data").color(pal.danger))
                .clicked()
            {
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
    });
}

fn about_tab(app: &mut App, ui: &mut Ui, ctx: &egui::Context) {
    let pal = app.palette;
    theme::section_card(&pal, ui, "About", |ui| {
        widgets::setting_row(ui, &pal, "Version", "", |ui| {
            ui.label(egui::RichText::new(env!("CARGO_PKG_VERSION")).color(pal.text));
        });
        widgets::setting_row(ui, &pal, "Data folder", "", |ui| {
            ui.label(
                egui::RichText::new(crate::export::app_data_dir(app).display().to_string())
                    .color(pal.text_dim),
            );
        });
        widgets::setting_row(ui, &pal, "Database file", "", |ui| {
            ui.label(egui::RichText::new(app.db_path.display().to_string()).color(pal.text_dim));
        });
        widgets::setting_row(ui, &pal, "Config file", "", |ui| {
            ui.label(
                egui::RichText::new(app.config_path.display().to_string()).color(pal.text_dim),
            );
        });
        widgets::setting_row(ui, &pal, "Dialogues file", "", |ui| {
            ui.label(
                egui::RichText::new(app.dialogues_path.display().to_string()).color(pal.text_dim),
            );
        });
    });
    ui.add_space(12.0);
    theme::section_card(&pal, ui, "Advanced", |ui| {
        widgets::setting_row(
            ui,
            &pal,
            "Mascot dev",
            "Mood label and mood chips on Today.",
            |ui| {
                if widgets::toggle_switch(ui, &mut app.config.mascot_dev, &pal).clicked() {
                    commit_config(app, ctx, false);
                }
            },
        );
    });
}

fn modal_frame(ctx: &egui::Context, title: &str, open: &mut bool, add: impl FnOnce(&mut Ui)) {
    egui::Window::new(title)
        .open(open)
        .resizable(false)
        .collapsible(false)
        .show(ctx, add);
}

fn dialogs(app: &mut App, ctx: &egui::Context) {
    if let Some((id, count)) = app.settings.confirm_delete {
        let mut open = true;
        let mut confirm = false;
        modal_frame(ctx, "Delete category", &mut open, |ui| {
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
        modal_frame(ctx, "Import preview", &mut open, |ui| {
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
            if run.mode == crate::db::ImportMode::Replace {
                ui.label("Current data is backed up to the data folder first.");
            }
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
    let pal = app.palette;
    ui.heading("Settings");
    ui.add_space(10.0);
    let tab = app.settings.tab;
    StripBuilder::new(ui)
        .size(Size::exact(176.0))
        .size(Size::exact(16.0))
        .size(Size::remainder())
        .horizontal(|mut strip| {
            strip.cell(|ui| {
                ui.vertical(|ui| {
                    for t in SettingsTab::ALL {
                        let selected = t == tab;
                        let resp = widgets::pill_button_wide(
                            ui,
                            t.label(),
                            if selected {
                                theme::readable_on(pal.accent)
                            } else {
                                pal.text_dim
                            },
                            if selected {
                                pal.accent
                            } else {
                                pal.surface_alt
                            },
                            if selected {
                                theme::brighten(pal.accent, 0.1)
                            } else {
                                pal.surface_hover
                            },
                            if selected { pal.accent } else { pal.border },
                            ui.available_width(),
                        );
                        if resp.clicked() {
                            app.settings.tab = t;
                        }
                    }
                });
            });
            strip.empty();
            strip.cell(|ui| {
                egui::ScrollArea::vertical()
                    .auto_shrink([false, true])
                    .show(ui, |ui| {
                        ui.set_max_width(760.0);
                        match app.settings.tab {
                            SettingsTab::Appearance => appearance_tab(app, ui, &ctx),
                            SettingsTab::Categories => categories_tab(app, ui),
                            SettingsTab::Scoring => scoring_tab(app, ui, &ctx),
                            SettingsTab::Mascot => mascot_tab(app, ui, &ctx),
                            SettingsTab::Data => data_tab(app, ui),
                            SettingsTab::About => about_tab(app, ui, &ctx),
                        }
                        ui.add_space(16.0);
                    });
            });
        });
    dialogs(app, &ctx);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn appearance_draft_round_trip() {
        let mut config = Config {
            ui_scale: 1.4,
            accent: "#38BDF8".to_string(),
            reduce_motion: true,
            ..Config::default()
        };
        let mut draft = AppearanceDraft::from_config(&config);
        assert_eq!(draft, AppearanceDraft::from_config(&config));
        draft.ui_scale = 1.1;
        draft.density = Density::Compact;
        draft.card_radius = 12.0;
        assert_ne!(draft, AppearanceDraft::from_config(&config));
        draft.apply_to(&mut config);
        assert_eq!(config.ui_scale, 1.1);
        assert_eq!(config.density, Density::Compact);
        assert_eq!(config.card_radius, 12.0);
        assert_eq!(config.accent, "#38BDF8");
        assert!(config.reduce_motion);
    }
}
