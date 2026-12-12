use std::collections::{HashMap, HashSet};

use egui::Ui;

use crate::app::App;
use crate::db::Db;
use crate::model::{Category, Entry, TitleStatus, TitleWithStats};
use crate::theme;
use crate::ui::widgets;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum LibrarySort {
    #[default]
    Recent,
    Hours,
    Name,
}

#[derive(Debug, Default)]
pub struct LibraryUi {
    pub groups: Vec<(Category, Vec<TitleWithStats>)>,
    pub detail: Option<i64>,
    pub detail_entries: Vec<Entry>,
    pub search: String,
    pub sort: LibrarySort,
    pub collapsed: HashSet<i64>,
    pub rename: Option<(i64, String)>,
    pub merge: Option<(i64, i64)>,
    pub delete: Option<(i64, i64)>,
}

impl LibraryUi {
    pub fn refresh_from(&mut self, db: &Db) {
        self.groups = db
            .categories()
            .unwrap_or_default()
            .into_iter()
            .map(|c| {
                let titles = db.titles_with_stats(c.id).unwrap_or_default();
                (c, titles)
            })
            .collect();
        if let Some(id) = self.detail {
            if self
                .groups
                .iter()
                .any(|(_, rows)| rows.iter().any(|r| r.title.id == id))
            {
                self.detail_entries = db.entries_for_title(id).unwrap_or_default();
            } else {
                self.detail = None;
                self.detail_entries.clear();
            }
        }
    }

    pub fn title(&self, id: i64) -> Option<&TitleWithStats> {
        self.groups
            .iter()
            .flat_map(|(_, rows)| rows.iter())
            .find(|r| r.title.id == id)
    }

    pub fn category_name(&self, id: i64) -> String {
        self.groups
            .iter()
            .find(|(_, rows)| rows.iter().any(|r| r.title.id == id))
            .map(|(c, _)| c.name.clone())
            .unwrap_or_default()
    }
}

fn sorted_rows(rows: &[TitleWithStats], sort: LibrarySort) -> Vec<TitleWithStats> {
    let mut out = rows.to_vec();
    match sort {
        LibrarySort::Recent => out.sort_by(|a, b| {
            b.last_logged.cmp(&a.last_logged).then_with(|| {
                a.title
                    .name
                    .to_lowercase()
                    .cmp(&b.title.name.to_lowercase())
            })
        }),
        LibrarySort::Hours => out.sort_by(|a, b| {
            b.total_hours.total_cmp(&a.total_hours).then_with(|| {
                a.title
                    .name
                    .to_lowercase()
                    .cmp(&b.title.name.to_lowercase())
            })
        }),
        LibrarySort::Name => out.sort_by(|a, b| {
            a.title
                .name
                .to_lowercase()
                .cmp(&b.title.name.to_lowercase())
        }),
    }
    out
}

fn status_color(status: TitleStatus, pal: &theme::Palette) -> egui::Color32 {
    match status {
        TitleStatus::Ongoing => pal.accent,
        TitleStatus::Finished => pal.success,
        TitleStatus::Dropped => pal.text_dim,
    }
}

pub fn select_title(app: &mut App, id: i64) {
    app.library.detail = Some(id);
    app.library.detail_entries = app.db.entries_for_title(id).unwrap_or_default();
}

pub fn cycle_status(app: &mut App, id: i64) {
    let Some(title) = app.db.title(id).ok().flatten() else {
        return;
    };
    if let Err(e) = app.db.set_title_status(id, title.status.next()) {
        app.push_error(format!("Status update failed: {e}"));
        return;
    }
    if let Err(e) = app.refresh() {
        app.push_error(format!("Refresh failed: {e}"));
    }
}

pub fn rename_title(app: &mut App, id: i64, name: &str) -> Result<(), String> {
    let title = app
        .db
        .title(id)
        .map_err(|e| e.to_string())?
        .ok_or_else(|| "title no longer exists".to_string())?;
    let new = name.trim();
    if new.is_empty() {
        return Err("Enter a name.".to_string());
    }
    if let Some(other) = app
        .db
        .title_by_name_in_category(title.category_id, new)
        .map_err(|e| e.to_string())?
    {
        if other.id != id {
            app.library.merge = Some((id, other.id));
            app.push_toast("Name already exists — merge instead?");
            return Err(format!("'{new}' already exists in this category"));
        }
    }
    app.db.rename_title(id, new).map_err(|e| e.to_string())?;
    app.library.rename = None;
    app.refresh().map_err(|e| e.to_string())?;
    Ok(())
}

pub fn merge_into(app: &mut App, from: i64, to: i64) {
    let (a, b) = match (app.db.title(from), app.db.title(to)) {
        (Ok(Some(a)), Ok(Some(b))) => (a, b),
        _ => {
            app.push_toast("One of the titles no longer exists");
            return;
        }
    };
    if a.category_id != b.category_id {
        app.push_toast("Can only merge titles in the same category");
        return;
    }
    if let Err(e) = app.db.merge_titles(from, to) {
        app.push_error(format!("Merge failed: {e}"));
        return;
    }
    app.library.merge = None;
    if app.library.detail == Some(from) {
        app.library.detail = None;
    }
    if let Err(e) = app.refresh() {
        app.push_error(format!("Refresh failed: {e}"));
    }
    app.push_toast(format!("Merged into {}", b.name));
}

pub fn delete_title(app: &mut App, id: i64) {
    let count = app
        .db
        .entries_for_title(id)
        .map(|v| v.len() as i64)
        .unwrap_or(0);
    if let Err(e) = app.db.delete_title(id) {
        app.push_error(format!("Delete failed: {e}"));
        return;
    }
    app.library.delete = None;
    if app.library.detail == Some(id) {
        app.library.detail = None;
    }
    if let Err(e) = app.refresh() {
        app.push_error(format!("Refresh failed: {e}"));
    }
    app.push_toast(format!("Title deleted · {count} entries removed"));
}

fn title_row(app: &mut App, ui: &mut Ui, title: &TitleWithStats, show_category: bool) {
    let pal = app.palette;
    let id = title.title.id;
    ui.horizontal(|ui| {
        let color = status_color(title.title.status, &pal);
        let pill = egui::Button::new(
            egui::RichText::new(title.title.status.as_str())
                .small()
                .color(color),
        )
        .fill(egui::Color32::from_rgba_unmultiplied(
            color.r(),
            color.g(),
            color.b(),
            40,
        ))
        .corner_radius(theme::control_rounding(&pal));
        if ui
            .add(pill)
            .on_hover_text("Click to cycle status")
            .clicked()
        {
            cycle_status(app, id);
        }
        let label = if show_category {
            format!("{} · {}", app.library.category_name(id), title.title.name)
        } else {
            title.title.name.clone()
        };
        if ui
            .selectable_label(app.library.detail == Some(id), label)
            .clicked()
        {
            select_title(app, id);
        }
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            ui.label(
                egui::RichText::new(format!("{:.1} h", title.total_hours)).color(pal.text_dim),
            );
            let last = title
                .last_logged
                .map(|d| d.format("%b %-d").to_string())
                .unwrap_or_else(|| "—".to_string());
            ui.label(egui::RichText::new(last).small().color(pal.text_dim));
        });
    });
}

fn detail_panel(app: &mut App, ui: &mut Ui) {
    let Some(id) = app.library.detail else {
        return;
    };
    let Some(row) = app.library.title(id).cloned() else {
        return;
    };
    let pal = app.palette;
    ui.add_space(10.0);
    ui.separator();
    ui.horizontal(|ui| {
        ui.heading(&row.title.name);
        ui.label(
            egui::RichText::new(app.library.category_name(id))
                .color(pal.text_dim)
                .small(),
        );
    });
    let by_day: HashMap<chrono::NaiveDate, f64> =
        app.library
            .detail_entries
            .iter()
            .fold(HashMap::new(), |mut acc, e| {
                *acc.entry(e.date).or_insert(0.0) += e.hours;
                acc
            });
    let values: Vec<(chrono::NaiveDate, f64)> = by_day.into_iter().collect();
    widgets::sparkline(ui, &values, &pal, 70.0);
    ui.add_space(6.0);
    ui.label(
        egui::RichText::new(format!(
            "{} entries · {:.1} h",
            row.entry_count, row.total_hours
        ))
        .color(pal.text_dim),
    );
    for e in app.library.detail_entries.clone() {
        ui.horizontal(|ui| {
            ui.label(e.date.format("%b %-d, %Y").to_string());
            ui.label(format!("{:.2} h", e.hours));
            if let Some(note) = e.note.as_deref() {
                if !note.is_empty() {
                    ui.label(egui::RichText::new(note).small().color(pal.text_dim));
                }
            }
        });
    }
    ui.horizontal_wrapped(|ui| {
        if ui.button("Rename").clicked() {
            app.library.rename = Some((id, row.title.name.clone()));
        }
        if ui.button("Merge").clicked() {
            app.library.merge = Some((id, 0));
        }
        if ui.button("Delete").clicked() {
            let count = app.library.detail_entries.len() as i64;
            app.library.delete = Some((id, count));
        }
    });
}

fn dialogs(app: &mut App, ctx: &egui::Context) {
    if let Some((id, buffer)) = app.library.rename.clone() {
        let mut open = true;
        let mut text = buffer;
        let mut save = false;
        egui::Window::new("Rename title")
            .open(&mut open)
            .resizable(false)
            .collapsible(false)
            .show(ctx, |ui| {
                ui.label("New title name");
                ui.text_edit_singleline(&mut text);
                ui.horizontal(|ui| {
                    if ui.button("Rename").clicked() {
                        save = true;
                    }
                    if ui.button("Cancel").clicked() {
                        app.library.rename = None;
                    }
                });
            });
        // Keep the typed text for the next frame unless Cancel cleared it.
        if app.library.rename.is_some() {
            app.library.rename = Some((id, text.clone()));
        }
        if save {
            if let Err(e) = rename_title(app, id, &text) {
                app.push_toast(e);
            }
        }
        if !open {
            app.library.rename = None;
        }
    }

    if let Some((from, _)) = app.library.merge {
        let mut open = true;
        let targets: Vec<(i64, String)> = app
            .library
            .groups
            .iter()
            .find(|(_, rows)| rows.iter().any(|r| r.title.id == from))
            .map(|(_, rows)| {
                rows.iter()
                    .filter(|r| r.title.id != from)
                    .map(|r| (r.title.id, r.title.name.clone()))
                    .collect()
            })
            .unwrap_or_default();
        egui::Window::new("Merge into")
            .open(&mut open)
            .resizable(false)
            .collapsible(false)
            .show(ctx, |ui| {
                ui.label(
                    egui::RichText::new("Same-category titles only").color(app.palette.text_dim),
                );
                if targets.is_empty() {
                    ui.label("No other title in this category.");
                }
                for (tid, name) in &targets {
                    if ui.button(name).clicked() {
                        merge_into(app, from, *tid);
                    }
                }
                if ui.button("Cancel").clicked() {
                    app.library.merge = None;
                }
            });
        if !open {
            app.library.merge = None;
        }
    }

    if let Some((id, count)) = app.library.delete {
        let mut open = true;
        let mut confirm = false;
        egui::Window::new("Delete title")
            .open(&mut open)
            .resizable(false)
            .collapsible(false)
            .show(ctx, |ui| {
                ui.label(format!("Delete this title and its {count} entries?"));
                ui.label(egui::RichText::new("This cannot be undone.").color(app.palette.danger));
                ui.horizontal(|ui| {
                    if ui.button("Delete").clicked() {
                        confirm = true;
                    }
                    if ui.button("Cancel").clicked() {
                        app.library.delete = None;
                    }
                });
            });
        if confirm {
            delete_title(app, id);
        }
        if !open {
            app.library.delete = None;
        }
    }
}

pub fn show(app: &mut App, ui: &mut Ui) {
    ui.heading("Library");
    ui.horizontal(|ui| {
        ui.label("Search");
        ui.add(
            egui::TextEdit::singleline(&mut app.library.search)
                .hint_text("filter titles")
                .desired_width(180.0),
        );
        egui::ComboBox::from_label("Sort")
            .selected_text(match app.library.sort {
                LibrarySort::Recent => "recent",
                LibrarySort::Hours => "hours",
                LibrarySort::Name => "name",
            })
            .show_ui(ui, |ui| {
                ui.selectable_value(&mut app.library.sort, LibrarySort::Recent, "recent");
                ui.selectable_value(&mut app.library.sort, LibrarySort::Hours, "hours");
                ui.selectable_value(&mut app.library.sort, LibrarySort::Name, "name");
            });
    });
    ui.add_space(8.0);

    let query = app.library.search.trim().to_lowercase();
    let sort = app.library.sort;
    let groups = app.library.groups.clone();
    let collapsed = app.library.collapsed.clone();
    let mut toggle: Option<i64> = None;
    let mut archived_toggle = false;
    let archived_open = !collapsed.contains(&-1);

    egui::ScrollArea::vertical().show(ui, |ui| {
        if groups.iter().all(|(_, rows)| rows.is_empty()) {
            ui.label(
                egui::RichText::new("No titles yet. Log an entry on Today to create one.")
                    .color(app.palette.text_dim),
            );
        }
        for (cat, rows) in &groups {
            if cat.archived {
                continue;
            }
            let is_open = !collapsed.contains(&cat.id);
            ui.horizontal(|ui| {
                if ui.button(if is_open { "▾" } else { "▸" }).clicked() {
                    toggle = Some(cat.id);
                }
                let cat_color = theme::hex(&cat.color);
                if !widgets::category_icon_widget(ui, &cat.icon, cat_color, 16.0, app.palette.bg) {
                    ui.label(egui::RichText::new(&cat.icon).strong().color(cat_color));
                }
                ui.label(egui::RichText::new(&cat.name).strong().color(cat_color));
                ui.label(
                    egui::RichText::new(format!("{} titles", rows.len()))
                        .color(app.palette.text_dim),
                );
            });
            if is_open {
                for row in sorted_rows(rows, sort) {
                    if !query.is_empty() && !row.title.name.to_lowercase().contains(&query) {
                        continue;
                    }
                    title_row(app, ui, &row, false);
                }
            }
            ui.add_space(4.0);
        }

        let archived_rows: Vec<TitleWithStats> = groups
            .iter()
            .filter(|(c, _)| c.archived)
            .flat_map(|(_, rows)| rows.clone())
            .collect();
        ui.horizontal(|ui| {
            if ui.button(if archived_open { "▾" } else { "▸" }).clicked() {
                archived_toggle = true;
            }
            ui.add_space(24.0);
            ui.label(
                egui::RichText::new("Archived")
                    .strong()
                    .color(app.palette.text_dim),
            );
            ui.label(
                egui::RichText::new(format!("{} titles", archived_rows.len()))
                    .small()
                    .color(app.palette.text_dim),
            );
        });
        if archived_open {
            for row in sorted_rows(&archived_rows, sort) {
                if !query.is_empty() && !row.title.name.to_lowercase().contains(&query) {
                    continue;
                }
                title_row(app, ui, &row, true);
            }
        }

        detail_panel(app, ui);
    });

    if let Some(id) = toggle {
        if !app.library.collapsed.remove(&id) {
            app.library.collapsed.insert(id);
        }
    }
    if archived_toggle && !app.library.collapsed.remove(&-1) {
        app.library.collapsed.insert(-1);
    }

    dialogs(app, ui.ctx());
}
