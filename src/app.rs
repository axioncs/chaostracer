use std::collections::HashMap;
use std::time::{Duration, Instant};

use chrono::{Local, NaiveDate};
use egui::{CornerRadius, Id, Rect, Ui};

use crate::config::Config;
use crate::db::Db;
use crate::model::{Category, DayScore, Entry};
use crate::theme::{self, Palette};
use crate::ui::widgets::{Toast, Undo};
use crate::ui::{self, Screen};

#[derive(Debug, Clone)]
pub struct QuickAdd {
    pub category_idx: usize,
    pub title: String,
    pub hours: f64,
    pub date: NaiveDate,
    pub validation: Option<String>,
}

impl Default for QuickAdd {
    fn default() -> Self {
        Self {
            category_idx: 0,
            title: String::new(),
            hours: 1.0,
            date: Local::now().date_naive(),
            validation: None,
        }
    }
}

#[derive(Debug, Clone)]
pub struct EditState {
    pub id: i64,
    pub title_id: i64,
    pub title: String,
    pub hours: f64,
    pub date: NaiveDate,
    pub note: String,
    pub validation: Option<String>,
}

pub struct App {
    pub db: Db,
    pub config: Config,
    pub palette: Palette,
    pub screen: Screen,
    pub categories: Vec<Category>,
    pub entry_count: i64,
    pub day_scores: Vec<DayScore>,
    pub today_score: f64,
    pub quick_add: QuickAdd,
    pub editing: Option<EditState>,
    pub toasts: Vec<Toast>,
    slide_ins: HashMap<i64, Instant>,
}

impl App {
    pub fn new(db_path: &std::path::Path) -> anyhow::Result<Self> {
        let (config, _config_path) = Config::load_default()?;
        let palette = Palette::default().with_accent(theme::hex(&config.accent));
        let db = Db::open(db_path)?;
        let mut app = Self {
            db,
            config,
            palette,
            screen: Screen::Today,
            categories: Vec::new(),
            entry_count: 0,
            day_scores: Vec::new(),
            today_score: 0.0,
            quick_add: QuickAdd::default(),
            editing: None,
            toasts: Vec::new(),
            slide_ins: HashMap::new(),
        };
        app.refresh()?;
        Ok(app)
    }

    pub fn refresh(&mut self) -> anyhow::Result<()> {
        self.categories = self.db.active_categories()?;
        self.entry_count = self.db.entry_count()?;
        let today = self.today();
        let from = today - chrono::Duration::days(29);
        self.day_scores = self
            .db
            .day_scores(from, today, self.config.daily_target_hours)?;
        self.today_score = self
            .day_scores
            .iter()
            .find(|d| d.date == today)
            .map(|d| d.score)
            .unwrap_or(0.0);
        Ok(())
    }

    pub fn today(&self) -> NaiveDate {
        Local::now().date_naive()
    }

    pub fn push_toast(&mut self, message: impl Into<String>) {
        self.toasts.push(Toast::new(message));
    }

    pub fn quick_add_titles(&self) -> Vec<String> {
        let Some(cat) = self.categories.get(self.quick_add.category_idx) else {
            return Vec::new();
        };
        match self.db.titles(cat.id) {
            Ok(t) => t.into_iter().map(|t| t.name).collect(),
            Err(_) => Vec::new(),
        }
    }

    pub fn submit_quick_add(&mut self) -> bool {
        let title = self.quick_add.title.trim().to_string();
        let Some(cat) = self.categories.get(self.quick_add.category_idx) else {
            self.quick_add.validation = Some("Select a category first.".to_string());
            return false;
        };
        if title.is_empty() {
            self.quick_add.validation = Some("Enter a title.".to_string());
            return false;
        }
        if !(0.0..=24.0).contains(&self.quick_add.hours) || !self.quick_add.hours.is_finite() {
            self.quick_add.validation = Some("Hours must be between 0 and 24.".to_string());
            return false;
        }
        let date = self.quick_add.date;
        let category_id = cat.id;
        let category_name = cat.name.clone();
        let hours = self.quick_add.hours;
        let result = (|| -> anyhow::Result<i64> {
            let title_id = self.db.ensure_title(category_id, &title)?;
            self.db.insert_entry(date, title_id, hours, None)
        })();

        match result {
            Ok(id) => {
                self.slide_ins.insert(id, Instant::now());
                self.quick_add.title.clear();
                self.quick_add.hours = 1.0;
                self.quick_add.validation = None;
                self.push_toast(format!("Added {title} to {category_name}"));
                if let Err(e) = self.refresh() {
                    self.push_toast(format!("Refresh failed: {e}"));
                }
                true
            }
            Err(e) => {
                self.quick_add.validation = Some(e.to_string());
                false
            }
        }
    }

    pub fn clear_quick_add(&mut self) {
        self.quick_add.title.clear();
        self.quick_add.hours = 1.0;
        self.quick_add.date = self.today();
        self.quick_add.validation = None;
    }

    pub fn delete_entry(&mut self, id: i64) {
        let entry = match self.db.entry(id) {
            Ok(Some(e)) => e,
            Ok(None) => return,
            Err(e) => {
                self.push_toast(format!("Delete failed: {e}"));
                return;
            }
        };
        if let Err(e) = self.db.delete_entry(id) {
            self.push_toast(format!("Delete failed: {e}"));
            return;
        }
        self.slide_ins.remove(&id);
        self.toasts
            .push(Toast::new("Entry deleted").with_undo(Undo::RestoreEntry(entry)));
        if let Err(e) = self.refresh() {
            self.push_toast(format!("Refresh failed: {e}"));
        }
    }

    pub fn begin_edit(&mut self, id: i64) {
        match self.db.entry(id) {
            Ok(Some(e)) => {
                let title_name = self
                    .db
                    .title(e.title_id)
                    .ok()
                    .flatten()
                    .map(|t| t.name)
                    .unwrap_or_default();
                self.editing = Some(EditState {
                    id,
                    title_id: e.title_id,
                    title: title_name,
                    hours: e.hours,
                    date: e.date,
                    note: e.note.unwrap_or_default(),
                    validation: None,
                });
            }
            Ok(None) => {}
            Err(e) => self.push_toast(format!("Could not open entry: {e}")),
        }
    }

    pub fn save_edit(&mut self, edit: EditState) {
        if !(0.0..=24.0).contains(&edit.hours) || !edit.hours.is_finite() {
            self.push_toast("Hours must be between 0 and 24.");
            return;
        }
        let entry = Entry {
            id: edit.id,
            date: edit.date,
            title_id: edit.title_id,
            hours: edit.hours,
            note: if edit.note.trim().is_empty() {
                None
            } else {
                Some(edit.note.trim().to_string())
            },
            created_at: self
                .db
                .entry(edit.id)
                .ok()
                .flatten()
                .map(|e| e.created_at)
                .unwrap_or_default(),
        };
        match self.db.update_entry(&entry) {
            Ok(()) => {
                self.editing = None;
                self.push_toast("Entry updated");
                if let Err(e) = self.refresh() {
                    self.push_toast(format!("Refresh failed: {e}"));
                }
            }
            Err(e) => self.push_toast(format!("Update failed: {e}")),
        }
    }

    fn apply_undo(&mut self, undo: Undo) {
        match undo {
            Undo::RestoreEntry(e) => match self.db.restore_entry(&e) {
                Ok(()) => {
                    self.push_toast("Entry restored");
                    if let Err(e) = self.refresh() {
                        self.push_toast(format!("Refresh failed: {e}"));
                    }
                }
                Err(e) => self.push_toast(format!("Undo failed: {e}")),
            },
        }
    }

    pub fn slide_offset(&mut self, id: i64, ctx: &egui::Context) -> f32 {
        let Some(start) = self.slide_ins.get(&id).copied() else {
            return 0.0;
        };
        let t = (start.elapsed().as_secs_f32() / 0.15).clamp(0.0, 1.0);
        if t < 1.0 {
            ctx.request_repaint_after(Duration::from_millis(16));
            40.0 * (1.0 - t)
        } else {
            self.slide_ins.remove(&id);
            0.0
        }
    }

    fn sidebar(&mut self, ctx: &egui::Context) {
        let pal = self.palette;
        let mut tab_rects: Vec<Rect> = Vec::new();
        let mut changed = false;
        let mut next = self.screen;
        egui::TopBottomPanel::top("sidebar").show(ctx, |ui| {
            ui.horizontal(|ui| {
                for s in Screen::ALL {
                    let resp = ui.selectable_label(self.screen == s, s.label());
                    if resp.clicked() {
                        next = s;
                        changed = true;
                    }
                    tab_rects.push(resp.rect);
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.label(
                        egui::RichText::new(if self.entry_count == 1 {
                            "1 entry".to_string()
                        } else {
                            format!("{} entries", self.entry_count)
                        })
                        .color(pal.text_dim),
                    );
                });
            });
            let target = Screen::ALL.iter().position(|s| *s == next).unwrap_or(0) as f32;
            let animated = ctx.animate_value_with_time(Id::new("sidebar-indicator"), target, 0.2);
            let lo = (animated.floor() as usize).min(tab_rects.len().saturating_sub(1));
            let hi = (lo + 1).min(tab_rects.len().saturating_sub(1));
            if let (Some(a), Some(b)) = (tab_rects.get(lo), tab_rects.get(hi)) {
                let frac = animated - lo as f32;
                let x = a.center().x + (b.center().x - a.center().x) * frac;
                let w = a.width().max(b.width()) * 0.6;
                let indicator = Rect::from_center_size(
                    egui::pos2(x, ui.max_rect().bottom() - 2.0),
                    egui::vec2(w, 3.0),
                );
                ui.painter()
                    .rect_filled(indicator, CornerRadius::same(2), pal.accent);
            }
        });
        if changed {
            self.screen = next;
        }
    }

    fn edit_modal(&mut self, ctx: &egui::Context) {
        let Some(edit) = self.editing.clone() else {
            return;
        };
        let title = edit.title;
        let mut hours = edit.hours;
        let mut date = edit.date;
        let mut note = edit.note;
        let validation = edit.validation;
        let mut save = false;
        let mut cancel = false;
        let mut open = true;
        let pal = self.palette;
        egui::Window::new("Edit entry")
            .open(&mut open)
            .resizable(false)
            .collapsible(false)
            .show(ctx, |ui| {
                ui.label(egui::RichText::new("Title (rename in Library)").color(pal.text_dim));
                ui.label(&title);
                ui.label("Hours");
                ui.horizontal(|ui| {
                    if ui.button("−").clicked() {
                        hours = (hours - 0.25).max(0.25);
                    }
                    ui.add(
                        egui::DragValue::new(&mut hours)
                            .speed(0.05)
                            .range(0.25..=24.0)
                            .fixed_decimals(2)
                            .suffix(" h"),
                    );
                    if ui.button("+").clicked() {
                        hours = (hours + 0.25).min(24.0);
                    }
                });
                ui.label("Date");
                ui.add(egui_extras::DatePickerButton::new(&mut date).id_salt("edit-date"));
                ui.label("Note");
                ui.text_edit_singleline(&mut note);
                if let Some(v) = &validation {
                    ui.label(egui::RichText::new(v).color(pal.danger));
                }
                ui.horizontal(|ui| {
                    if ui.button("Save").clicked() {
                        save = true;
                    }
                    if ui.button("Cancel").clicked() {
                        cancel = true;
                    }
                });
            });
        if !open {
            cancel = true;
        }
        if save {
            self.save_edit(EditState {
                id: edit.id,
                title_id: edit.title_id,
                title,
                hours,
                date,
                note,
                validation,
            });
        } else if cancel {
            self.editing = None;
        }
    }
}

impl eframe::App for App {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        ui::widgets::background_gradient(ctx, &self.palette);

        self.sidebar(ctx);

        let screen = self.screen;
        egui::CentralPanel::default().show(ctx, |ui: &mut Ui| match screen {
            Screen::Today => ui::today::show(self, ui),
            Screen::Stats => ui::stats::show(self, ui),
            Screen::Library => ui::library::show(self, ui),
            Screen::Settings => ui::settings::show(self, ui),
        });

        self.edit_modal(ctx);

        let mut toasts = std::mem::take(&mut self.toasts);
        let pal = self.palette;
        ui::widgets::toast_stack(ctx, &mut toasts, &pal, |undo| self.apply_undo(undo));
        self.toasts = toasts;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::widgets::Undo;

    fn test_app(name: &str) -> App {
        let path =
            std::env::temp_dir().join(format!("ct-app-{}-{name}.sqlite", std::process::id()));
        let _ = std::fs::remove_file(&path);
        App::new(&path).expect("app with temp db")
    }

    #[test]
    fn quick_add_creates_entry_and_updates_score() {
        let mut app = test_app("add");
        assert_eq!(app.entry_count, 0);
        app.quick_add.title = "Unit Test Title".into();
        app.quick_add.hours = 2.0;
        app.quick_add.date = app.today();
        assert!(app.submit_quick_add());
        assert_eq!(app.entry_count, 1);
        assert!(
            (app.today_score - 50.0).abs() < 1e-9,
            "score {}",
            app.today_score
        );
        assert!(app.quick_add.title.is_empty());
        assert!(!app.submit_quick_add());
        assert!(app.quick_add.validation.is_some());
    }

    #[test]
    fn delete_then_undo_restores_exact_entry() {
        let mut app = test_app("undo");
        app.quick_add.title = "Undo Me".into();
        app.quick_add.hours = 3.0;
        app.quick_add.date = app.today();
        assert!(app.submit_quick_add());
        let entry = app.db.entries_for_date(app.today()).unwrap()[0].clone();
        let original_id = entry.id;
        let original_created = entry.created_at.clone();

        app.delete_entry(entry.id);
        assert_eq!(app.entry_count, 0);
        let Undo::RestoreEntry(restored) = app
            .toasts
            .iter()
            .rev()
            .find_map(|t| t.undo.clone())
            .expect("delete must offer Undo");

        app.apply_undo(Undo::RestoreEntry(restored));
        assert_eq!(app.entry_count, 1);
        let again = app.db.entries_for_date(app.today()).unwrap()[0].clone();
        assert_eq!(again.id, original_id);
        assert_eq!(again.created_at, original_created);
        assert!((again.hours - 3.0).abs() < 1e-9);
    }

    #[test]
    fn editing_an_entry_persists() {
        let mut app = test_app("edit");
        app.quick_add.title = "Edit Me".into();
        app.quick_add.hours = 1.0;
        app.quick_add.date = app.today();
        assert!(app.submit_quick_add());
        let id = app.db.entries_for_date(app.today()).unwrap()[0].id;
        app.begin_edit(id);
        let mut edit = app.editing.clone().expect("edit state");
        edit.hours = 4.0;
        app.save_edit(edit);
        assert!(app.editing.is_none());
        let e = app.db.entry(id).unwrap().unwrap();
        assert!((e.hours - 4.0).abs() < 1e-9);
        assert!(
            (app.today_score - 100.0).abs() < 1e-9,
            "score {}",
            app.today_score
        );
    }
}
