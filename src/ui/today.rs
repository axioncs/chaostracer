use egui::{CornerRadius, Id, RichText, Stroke, Ui, Vec2};

use crate::app::App;
use crate::scoring::rolling_avg;
use crate::theme;
use crate::ui::widgets;

fn summary_row(app: &mut App, ui: &mut Ui) {
    let today = app.today();
    let avg = rolling_avg(&app.day_scores, today, 7, app.config.skip_empty_days);
    let streak = crate::scoring::streak(&app.day_scores, today, app.config.streak_threshold);
    let pal = app.palette;
    ui.horizontal(|ui| {
        theme::card_frame(&pal, ui, |ui| {
            ui.label(RichText::new("7d avg").color(pal.text_dim));
            ui.label(
                RichText::new(format!("{avg:.1}"))
                    .size(20.0)
                    .color(pal.accent),
            );
        });
        theme::card_frame(&pal, ui, |ui| {
            ui.label(RichText::new("🔥").size(18.0));
            ui.label(
                RichText::new(streak.current.to_string())
                    .size(20.0)
                    .color(pal.gold),
            );
        });
    });
}

fn entry_card(app: &mut App, ui: &mut Ui, row: &crate::model::EntryRow) {
    let pal = app.palette;
    let offset = app.slide_offset(row.id, ui.ctx());
    if offset > 0.0 {
        ui.add_space(offset);
    }

    let height = 52.0;
    let (rect, _) = ui.allocate_exact_size(
        Vec2::new(ui.available_width(), height),
        egui::Sense::hover(),
    );
    let hovered = widgets::card_hit(ui, rect, &pal, true);

    let bar = egui::Rect::from_min_size(rect.min, Vec2::new(5.0, rect.height()));
    ui.painter()
        .rect_filled(bar, CornerRadius::same(3), theme::hex(&row.category_color));

    ui.scope_builder(egui::UiBuilder::new().max_rect(rect), |ui| {
        ui.horizontal(|ui| {
            ui.add_space(10.0);
            ui.label(RichText::new(&row.category_icon).size(18.0));
            ui.vertical(|ui| {
                ui.label(RichText::new(&row.title_name).strong());
                ui.label(
                    RichText::new(format!(
                        "{} · {}",
                        row.date.format("%b %-d"),
                        row.category_name
                    ))
                    .size(11.0)
                    .color(pal.text_dim),
                );
            });
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let pts = crate::scoring::contribution(&crate::scoring::CategoryUsage {
                    hours: row.hours,
                    weight: row.category_weight,
                    cap_h: row.category_cap_h,
                }) / app.config.daily_target_hours.max(f64::EPSILON)
                    * 100.0;
                let label = format!("+{:.0} pts", pts.clamp(0.0, 100.0));
                ui.label(RichText::new(label).color(pal.success));
                ui.label(RichText::new(format!("{:.2} h", row.hours)).color(pal.text_dim));
                if hovered {
                    if ui.button("✎").clicked() {
                        app.begin_edit(row.id);
                    }
                    if ui.button("✕").clicked() {
                        app.delete_entry(row.id);
                    }
                }
            });
        });
    });
    ui.add_space(6.0);
}

fn quick_add(app: &mut App, ui: &mut Ui) {
    let pal = app.palette;
    let cat_count = app.categories.len();
    if cat_count == 0 {
        ui.label(RichText::new("Add a category in Settings first.").color(pal.text_dim));
        return;
    }
    app.quick_add.category_idx = app.quick_add.category_idx.min(cat_count - 1);

    theme::card_frame(&pal, ui, |ui| {
        ui.label(RichText::new("Quick add").strong());
        ui.horizontal_wrapped(|ui| {
            for (i, cat) in app.categories.clone().iter().enumerate() {
                let color = theme::hex(&cat.color);
                let resp = widgets::category_chip(
                    ui,
                    &cat.name,
                    &cat.icon,
                    color,
                    i == app.quick_add.category_idx,
                    &pal,
                );
                if resp.clicked() {
                    app.quick_add.category_idx = i;
                }
            }
        });
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            ui.label("Title");
            let suggestions = app.quick_add_titles();
            let resp = widgets::autocomplete_text(
                ui,
                Id::new("quick-add-title"),
                &mut app.quick_add.title,
                &suggestions,
                "type to search or enter a new title",
                &pal,
            );
            let enter = ui.input(|i| i.key_pressed(egui::Key::Enter));
            let focused = resp.has_focus();
            if focused && enter {
                app.submit_quick_add();
            }
        });
        ui.horizontal(|ui| {
            ui.label("Hours");
            widgets::hours_stepper(ui, &mut app.quick_add.hours, &pal);
        });
        ui.horizontal(|ui| {
            ui.label("Date");
            ui.add(
                egui_extras::DatePickerButton::new(&mut app.quick_add.date)
                    .id_salt("quick-add-date"),
            );
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui.button("Clear").clicked() {
                    app.clear_quick_add();
                }
                if ui.button("Add entry").clicked() {
                    app.submit_quick_add();
                }
            });
        });
        if let Some(v) = &app.quick_add.validation {
            ui.label(RichText::new(v).color(pal.danger));
        }
        ui.label(
            RichText::new("Enter submits · Esc clears")
                .size(11.0)
                .color(pal.text_dim),
        );
    });

    if ui.input(|i| i.key_pressed(egui::Key::Escape)) {
        app.clear_quick_add();
    }
}

pub fn show(app: &mut App, ui: &mut Ui) {
    let pal = app.palette;
    ui.heading("Today");
    ui.add_space(8.0);

    let entries = app
        .db
        .entries_in_range(app.today(), app.today())
        .unwrap_or_default();
    ui.columns(2, |cols| {
        let left = &mut cols[0];
        left.vertical(|ui| {
            theme::card_frame(&pal, ui, |ui| {
                ui.horizontal(|ui| {
                    ui.add(egui::Separator::default().spacing(0.0));
                    widgets::score_ring(ui, 200.0, app.today_score, &pal);
                    ui.vertical(|ui| {
                        ui.label(RichText::new("Daily score").strong().size(18.0));
                        ui.label(
                            RichText::new(format!(
                                "{:.1} h logged",
                                app.db.hours_on(app.today()).unwrap_or(0.0)
                            ))
                            .color(pal.text_dim),
                        );
                        summary_row(app, ui);
                    });
                });
            });
            ui.add_space(10.0);

            if entries.is_empty() {
                ui.label(RichText::new("Nothing logged yet today.").color(pal.text_dim));
            }
            for row in &entries {
                entry_card(app, ui, row);
            }

            let remaining = ui.available_height();
            if remaining > 220.0 {
                ui.add_space(remaining - 220.0);
            }
            quick_add(app, ui);
        });

        let right = &mut cols[1];
        right.vertical(|ui| {
            widgets::mascot_placeholder(ui, &pal);
        });
    });

    ui.painter().rect_stroke(
        ui.max_rect(),
        CornerRadius::same(12),
        Stroke::new(0.5_f32, pal.border),
        egui::StrokeKind::Inside,
    );
}
