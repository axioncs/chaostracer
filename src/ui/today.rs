use egui::{Color32, CornerRadius, Id, Rect, RichText, Ui, Vec2};

use crate::app::App;
use crate::mascot::{Frame, Mood};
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
                    app.refresh_title_suggestions();
                }
            }
        });
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            ui.label("Title");
            let suggestions = app.quick_add_titles().to_vec();
            let resp = widgets::autocomplete_text(
                ui,
                Id::new("quick-add-title"),
                &mut app.quick_add.title,
                &suggestions,
                "type to search or enter a new title",
                &pal,
            );
            if resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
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
            if app.quick_add.date != app.today() {
                ui.label(
                    RichText::new(format!(
                        "logging for {}",
                        app.quick_add.date.format("%b %-d")
                    ))
                    .color(pal.warn),
                );
            }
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
    let compact = ui.available_width() < 1100.0;
    ui.heading("Today");
    ui.add_space(8.0);

    let entries = app.today_entries.clone();
    ui.columns(2, |cols| {
        let left = &mut cols[0];
        left.vertical(|ui| {
            theme::card_frame(&pal, ui, |ui| {
                ui.horizontal(|ui| {
                    widgets::score_ring(ui, 200.0, app.today_score, &pal);
                    ui.vertical(|ui| {
                        ui.label(RichText::new("Daily score").strong().size(18.0));
                        ui.label(
                            RichText::new(format!("{:.1} h logged", app.today_hours,))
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
            mascot_panel(app, ui, compact);
        });
    });
}

pub fn mascot_panel(app: &mut App, ui: &mut Ui, compact: bool) {
    if !app.config.mascot_enabled {
        ui.label(egui::RichText::new("Mascot off").color(app.palette.text_dim));
        return;
    }
    let pal = app.palette;
    let mood = app.mood;
    let prev_mood = app.prev_mood;
    let fade = app.anim.crossfade();
    let bob = app.anim.bob();
    let shake = app.anim.shake_offset();
    let (sx, sy) = app.anim.scale();
    let mut bubble = app.bubble.take();
    let typing = bubble.as_ref().is_some_and(|b| !b.skipped);
    let blink_tex = app.sprites.get_frame(ui.ctx(), mood, Frame::Blink);
    let talk_tex = app.sprites.get_frame(ui.ctx(), mood, Frame::Talk);
    let frame = crate::mascot::select_frame(
        blink_tex.is_some(),
        talk_tex.is_some(),
        app.anim.blink,
        typing,
        app.anim.time,
    );
    let tex = match frame {
        Frame::Blink => blink_tex,
        Frame::Talk => talk_tex,
        Frame::Normal => app.sprites.get_frame(ui.ctx(), mood, Frame::Normal),
    };
    let prev_tex = prev_mood.and_then(|m| app.sprites.get_frame(ui.ctx(), m, Frame::Normal));
    let blink = if frame == Frame::Blink {
        1.0
    } else {
        app.anim.blink_scale()
    };
    let size = app.config.mascot_size as f32 * if compact { 0.7 } else { 1.0 };
    let area = ui.available_rect_before_wrap();
    if app.confetti_pending {
        app.confetti.burst(area.center().to_vec2());
        app.confetti_pending = false;
    }
    let confetti = &app.confetti;

    theme::card_frame(&pal, ui, |ui| {
        if let Some(b) = bubble.as_mut() {
            widgets::speech_bubble(ui, b, &pal);
        }
        ui.add_space(6.0);
        let (rect, _) = ui.allocate_exact_size(
            Vec2::new(
                ui.available_width(),
                ui.available_height()
                    .min(if compact { 320.0 } else { 460.0 }),
            ),
            egui::Sense::hover(),
        );
        let h = rect
            .height()
            .min((if compact { 280.0 } else { 400.0 }) * size);
        let w = h * 0.75;
        let sprite_rect = Rect::from_center_size(
            rect.center() + Vec2::new(shake, bob),
            Vec2::new(w * sx, h * sy * blink),
        );
        let had_prev = prev_tex.is_some();
        if let Some(t) = prev_tex {
            if fade < 1.0 {
                ui.put(
                    sprite_rect,
                    egui::Image::from_texture(egui::load::SizedTexture::from_handle(&t))
                        .fit_to_exact_size(sprite_rect.size())
                        .tint(Color32::from_white_alpha(((1.0 - fade) * 255.0) as u8)),
                );
            }
        }
        if let Some(t) = tex {
            let alpha = if had_prev { fade } else { 1.0 };
            ui.put(
                sprite_rect,
                egui::Image::from_texture(egui::load::SizedTexture::from_handle(&t))
                    .fit_to_exact_size(sprite_rect.size())
                    .tint(Color32::from_white_alpha((alpha * 255.0) as u8)),
            );
        } else {
            let c = theme::hex(match mood {
                Mood::Sleepy => "#8A8FB5",
                Mood::Angry => "#F87171",
                Mood::Nudging => "#FBBF24",
                Mood::Happy => "#4ADE80",
                Mood::Ecstatic => "#FACC15",
            });
            let head = Rect::from_center_size(
                rect.center() + Vec2::new(0.0, -h * 0.22),
                Vec2::new(w * 0.55, h * 0.28),
            );
            let body = Rect::from_center_size(
                rect.center() + Vec2::new(0.0, h * 0.14),
                Vec2::new(w * 0.7, h * 0.45),
            );
            ui.painter().add(egui::Shape::ellipse_filled(
                head.center(),
                head.size() * 0.5,
                c,
            ));
            ui.painter().add(egui::Shape::ellipse_filled(
                body.center(),
                body.size() * 0.5,
                c,
            ));
        }
        if app.config.mascot_dev {
            ui.painter().text(
                rect.center_bottom() - Vec2::new(0.0, 6.0),
                egui::Align2::CENTER_BOTTOM,
                mood.key(),
                egui::FontId::new(12.0, egui::FontFamily::Proportional),
                pal.text_dim,
            );
        }
        confetti.draw(ui.painter());
    });
    app.bubble = bubble;
}
