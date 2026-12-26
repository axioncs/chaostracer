use egui::{Color32, CornerRadius, Id, Rect, RichText, Stroke, Ui, Vec2};
use egui_extras::{Size, StripBuilder};

use crate::app::App;
use crate::mascot::{Frame, Mood};
use crate::scoring::rolling_avg;
use crate::theme;
use crate::ui::widgets;

fn stat_pills(app: &App, ui: &mut Ui) {
    let today = app.today();
    let avg = rolling_avg(&app.day_scores, today, 7, app.config.skip_empty_days);
    let streak = crate::scoring::streak(&app.day_scores, today, app.config.streak_threshold);
    let pal = app.palette;
    ui.horizontal_wrapped(|ui| {
        widgets::pill(ui, &format!("{:.1} h logged", app.today_hours), pal.accent);
        widgets::pill(ui, &format!("7d avg {avg:.1}"), pal.accent2);
        widgets::pill(ui, &format!("{}-day streak", streak.current), pal.gold);
    });
}

fn score_card(app: &mut App, ui: &mut Ui) {
    let pal = app.palette;
    let score = app.today_score;
    theme::card_frame(&pal, ui, |ui| {
        ui.set_width(ui.available_width());
        ui.horizontal(|ui| {
            widgets::score_ring(ui, 150.0, score, !app.config.reduce_motion, &pal);
            ui.add_space(14.0);
            ui.vertical(|ui| {
                ui.label(theme::heavy("Daily score").size(theme::fs(24.0)));
                ui.add_space(6.0);
                stat_pills(app, ui);
            });
        });
    });
}

fn entry_card(app: &mut App, ui: &mut Ui, row: &crate::model::EntryRow) {
    let pal = app.palette;
    let offset = app.slide_offset(row.id, ui.ctx());
    if offset > 0.0 {
        ui.add_space(offset);
    }

    let avail_w = ui.available_width();
    let text_w = (avail_w - 70.0 - 16.0 - 248.0).max(60.0);
    let mut title = egui::text::LayoutJob::simple(
        row.title_name.clone(),
        egui::FontId::new(theme::fs(17.0), theme::bold_family()),
        pal.text,
        text_w,
    );
    title.wrap.max_rows = 1;
    title.wrap.break_anywhere = true;
    let title = ui.painter().layout_job(title);
    let mut sub_job = egui::text::LayoutJob::simple(
        format!("{} · {}", row.date.format("%b %-d"), row.category_name),
        egui::FontId::proportional(theme::fs(13.0)),
        pal.text_dim,
        text_w,
    );
    sub_job.wrap.max_rows = 1;
    sub_job.wrap.break_anywhere = true;
    let sub = ui.painter().layout_job(sub_job);
    let block_h = title.size().y + 2.0 + sub.size().y;
    // Card height follows the text (text scale) instead of a fixed 66 px.
    let height = (block_h + 24.0).max(66.0);
    let (rect, _) = ui.allocate_exact_size(Vec2::new(avail_w, height), egui::Sense::hover());
    let hovered = widgets::card_hit(ui, rect, &pal, true, 24.0);

    let cat = theme::hex(&row.category_color);
    let tile = Rect::from_min_size(
        egui::pos2(rect.min.x + 14.0, rect.center().y - 23.0),
        Vec2::splat(46.0),
    );
    ui.painter()
        .rect_filled(tile, theme::control_rounding(&pal), theme::tint(cat, 56));
    let icon_rect = Rect::from_center_size(tile.center(), Vec2::splat(26.0));
    if !widgets::paint_category_icon(
        ui.painter(),
        icon_rect,
        &row.category_icon,
        cat,
        theme::blend_over(theme::tint(cat, 56), pal.surface),
    ) {
        ui.painter().text(
            tile.center(),
            egui::Align2::CENTER_CENTER,
            &row.category_icon,
            egui::FontId::proportional(theme::fs(20.0)),
            cat,
        );
    }

    let content = Rect::from_min_max(
        rect.min + Vec2::new(70.0, 0.0),
        rect.max - Vec2::new(16.0, 0.0),
    );
    let top = rect.center().y - block_h * 0.5;
    let sub_y = top + title.size().y + 2.0;
    ui.painter()
        .galley(egui::pos2(content.min.x, top), title, pal.text);
    ui.painter()
        .galley(egui::pos2(content.min.x, sub_y), sub, pal.text_dim);

    ui.scope_builder(egui::UiBuilder::new().max_rect(content), |ui| {
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            let pts = crate::scoring::contribution(&crate::scoring::CategoryUsage {
                hours: row.hours,
                weight: row.category_weight,
                cap_h: row.category_cap_h,
            }) / app.config.daily_target_hours.max(f64::EPSILON)
                * 100.0;
            widgets::pill(
                ui,
                &format!("+{:.0} pts", pts.clamp(0.0, 100.0)),
                pal.success,
            );
            ui.label(theme::bold(format!("{:.2} h", row.hours)).color(pal.text_dim));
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
    ui.add_space(8.0);
}

fn quick_add(app: &mut App, ui: &mut Ui) {
    let pal = app.palette;
    let cat_count = app.categories.len();
    if cat_count == 0 {
        ui.label(RichText::new("Add a category in Settings first.").color(pal.text_dim));
        return;
    }
    app.quick_add.category_idx = app.quick_add.category_idx.min(cat_count - 1);

    let top = ui.cursor().top();
    theme::card_frame(&pal, ui, |ui| {
        ui.set_width(ui.available_width());
        ui.spacing_mut().interact_size.y = 34.0;
        ui.label(theme::bold("Quick add").size(theme::fs(17.0)));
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
        ui.add_space(2.0);
        // Top-aligned so the suggestion list can sit under the field.
        ui.horizontal_top(|ui| {
            ui.vertical(|ui| {
                ui.add_space(8.0);
                ui.label("Title");
            });
            let suggestions = app.quick_add_titles().to_vec();
            let field = ui.vertical(|ui| {
                widgets::autocomplete_text(
                    ui,
                    Id::unique("quick-add-title"),
                    &mut app.quick_add.title,
                    &suggestions,
                    "type to search or enter a new title",
                    &pal,
                )
            });
            let resp = field.inner;
            if resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                app.submit_quick_add();
            }
        });
        ui.horizontal(|ui| {
            ui.label("Hours");
            widgets::hours_stepper(ui, &mut app.quick_add.hours, &pal);
        });
        ui.horizontal(|ui| {
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if widgets::pill_button(
                    ui,
                    "Add entry",
                    theme::readable_on(pal.accent2),
                    pal.accent2,
                    theme::brighten(pal.accent2, 0.1),
                    pal.accent2,
                )
                .clicked()
                {
                    app.submit_quick_add();
                }
                if widgets::pill_button(
                    ui,
                    "Clear",
                    pal.text,
                    pal.surface_alt,
                    pal.surface_hover,
                    pal.border,
                )
                .clicked()
                {
                    app.clear_quick_add();
                }
            });
        });
        if let Some(v) = &app.quick_add.validation {
            ui.label(RichText::new(v).color(pal.danger));
        }
    });
    app.quick_add_h = ui.cursor().top() - top;

    if ui.input(|i| i.key_pressed(egui::Key::Escape)) {
        app.clear_quick_add();
    }
}

pub fn show(app: &mut App, ui: &mut Ui) {
    let pal = app.palette;
    let window_w = ui
        .ctx()
        .input(|i| i.viewport().inner_rect.map(|r| r.width()));
    let compact = window_w.map_or_else(|| ui.available_width() < 1100.0, |w| w < 1100.0);
    let side_w = if compact { 340.0 } else { 420.0 };
    let entries = app.today_entries.clone();

    StripBuilder::new(ui)
        .size(Size::exact(side_w))
        .size(Size::exact(24.0))
        .size(Size::remainder())
        .horizontal(|mut strip| {
            strip.cell(|ui| mascot_panel(app, ui, compact));
            strip.empty();
            strip.cell(|ui| {
                let qh = app.quick_add_h;
                score_card(app, ui);
                ui.add_space(12.0);

                if entries.is_empty() {
                    ui.label(RichText::new("Nothing logged yet today.").color(pal.text_dim));
                }
                let room = (ui.available_height() - qh - 12.0).max(0.0);
                egui::ScrollArea::vertical()
                    .max_height(room)
                    .auto_shrink([false, true])
                    .show(ui, |ui| {
                        for row in &entries {
                            entry_card(app, ui, row);
                        }
                    });

                let remaining = ui.available_height();
                if remaining > qh {
                    ui.add_space(remaining - qh);
                }
                quick_add(app, ui);
            });
        });
}

/// Draws one sprite texture stretched over `rect` with the given opacity.
fn put_sprite(ui: &mut Ui, rect: Rect, tex: &egui::TextureHandle, alpha: u8) {
    ui.put(
        rect,
        egui::Image::from_texture(egui::load::SizedTexture::from_handle(tex))
            .fit_to_exact_size(rect.size())
            .tint(Color32::from_white_alpha(alpha)),
    );
}

pub fn mascot_panel(app: &mut App, ui: &mut Ui, compact: bool) {
    if !app.config.mascot_enabled {
        ui.label(egui::RichText::new("Mascot off").color(app.palette.text_dim));
        return;
    }
    let pal = app.palette;
    let mood = app.mood;
    let forced = app.forced_mood;
    let bob = app.anim.bob();
    let shake = app.anim.shake_offset();
    let (sx, sy) = app.anim.scale();
    let mut bubble = app.bubble.take();
    if app.config.reduce_motion {
        if let Some(b) = bubble.as_mut() {
            b.skipped = true; // show the whole line at once, no typewriter
        }
    }
    let typing = bubble.as_ref().is_some_and(|b| !b.skipped);
    let talk_tex = app.sprites.get_frame(ui.ctx(), mood, Frame::Talk).texture();
    let blink_tex = app
        .sprites
        .get_frame(ui.ctx(), mood, Frame::Blink)
        .texture();
    let frame = crate::mascot::select_frame(talk_tex.is_some(), typing, app.anim.time);
    let body = app.sprites.body(ui.ctx(), mood, &mut app.anim);
    let loading = body.loading;
    let tex = match frame {
        Frame::Talk if !loading => talk_tex,
        _ => body.top,
    };
    let prev_tex = body.under;
    let fade = app.anim.crossfade();
    // With blink art the eyelids are an overlay; without it, a barely visible squash.
    let blink_amount = app.anim.blink_amount();
    let blink = if blink_tex.is_some() {
        1.0
    } else {
        app.anim.blink_scale()
    };
    let size = app.config.mascot_size as f32 * if compact { 0.8 } else { 1.0 };
    let area = ui.available_rect_before_wrap();
    if app.confetti_pending {
        if !app.config.reduce_motion {
            app.confetti.burst(area.center().to_vec2());
        }
        app.confetti_pending = false;
    }
    let dev = app.config.mascot_dev;
    let confetti = &app.confetti;
    // Some(None) = Auto, Some(Some(m)) = force m; applied after the frame because
    // `confetti` borrows `app` while the chips are drawn.
    let mut picked: Option<Option<Mood>> = None;

    egui::Frame::NONE
        .fill(pal.surface_alt)
        .stroke(Stroke::new(1.0_f32, pal.input_border))
        .corner_radius(CornerRadius::same((pal.card_radius + 8.0) as u8))
        .inner_margin(egui::Margin::same(20))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            let panel_rect = ui.available_rect_before_wrap();
            ui.add_space(6.0);

            let chips_h = if dev { 118.0 } else { 0.0 };
            let avail = (ui.available_height() - chips_h).max(160.0);
            let (rect, _) = ui
                .allocate_exact_size(Vec2::new(ui.available_width(), avail), egui::Sense::hover());

            let glow_r = rect.width() * 0.46;
            let glow_center = egui::pos2(rect.center().x, rect.bottom() + glow_r * 0.25);
            let clip = Rect::from_min_max(
                rect.left_top() - Vec2::new(20.0, 20.0),
                egui::pos2(
                    rect.right() + 20.0,
                    rect.bottom() + if dev { 0.0 } else { 20.0 },
                ),
            );
            ui.painter().with_clip_rect(clip).circle_filled(
                glow_center,
                glow_r,
                theme::tint(pal.accent, 40),
            );

            let cap = (if compact { 340.0 } else { 520.0 }) * size;
            let h = rect.height().min(cap);
            let w = h * 0.75;
            // Anchor the sprite at its feet: squash, breathing and blink scale
            // upwards from the bottom edge instead of lifting the whole body.
            let bottom = rect.bottom() + bob;
            let cx = rect.center().x + shake;
            let sprite_w = w * sx;
            let sprite_h = h * sy * blink;
            let sprite_rect = Rect::from_min_max(
                egui::pos2(cx - sprite_w * 0.5, bottom - sprite_h),
                egui::pos2(cx + sprite_w * 0.5, bottom),
            );

            // Crossfade: the old mood stays fully opaque underneath while the
            // new one fades in on top, so the body never dips in opacity.
            let fading = fade < 1.0;
            let has_prev = prev_tex.is_some();
            if fading {
                if let Some(t) = prev_tex.as_ref() {
                    put_sprite(ui, sprite_rect, t, 255);
                }
            }
            if let Some(t) = tex.as_ref() {
                let alpha = if fading && has_prev { fade } else { 1.0 };
                put_sprite(ui, sprite_rect, t, (alpha * 255.0) as u8);
                if !fading && !loading && blink_amount > 0.0 {
                    if let Some(bt) = blink_tex.as_ref() {
                        let a = (blink_amount.clamp(0.0, 1.0) * 255.0) as u8;
                        put_sprite(ui, sprite_rect, bt, a);
                    }
                }
            } else if !loading {
                let c = theme::hex(match mood {
                    Mood::Sleepy => "#8A8FB5",
                    Mood::Angry => "#F87171",
                    Mood::Nudging => "#FBBF24",
                    Mood::Happy => "#4ADE80",
                    Mood::Ecstatic => "#FACC15",
                    Mood::Idle => "#93A5D8",
                    Mood::Scorn => "#FB923C",
                });
                let head = Rect::from_center_size(
                    sprite_rect.center() + Vec2::new(0.0, -h * 0.22),
                    Vec2::new(w * 0.55, h * 0.28),
                );
                let body = Rect::from_center_size(
                    sprite_rect.center() + Vec2::new(0.0, h * 0.14),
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
            if dev {
                ui.painter().text(
                    rect.center_bottom() - Vec2::new(0.0, 6.0),
                    egui::Align2::CENTER_BOTTOM,
                    mood.key(),
                    egui::FontId::new(theme::fs(12.0), egui::FontFamily::Proportional),
                    pal.text_dim,
                );
            }
            confetti.draw(ui.painter());
            if let Some(b) = bubble.as_mut() {
                widgets::speech_bubble_at(ui, b, &pal, sprite_rect, panel_rect);
            }

            if dev {
                ui.add_space(6.0);
                ui.horizontal_wrapped(|ui| {
                    if widgets::category_chip(ui, "Auto", "", pal.accent, forced.is_none(), &pal)
                        .clicked()
                    {
                        picked = Some(None);
                    }
                    for m in [
                        Mood::Sleepy,
                        Mood::Idle,
                        Mood::Scorn,
                        Mood::Angry,
                        Mood::Nudging,
                        Mood::Happy,
                        Mood::Ecstatic,
                    ] {
                        if widgets::category_chip(
                            ui,
                            m.key(),
                            "",
                            pal.accent2,
                            forced == Some(m),
                            &pal,
                        )
                        .clicked()
                        {
                            picked = Some(Some(m));
                        }
                    }
                });
            }
        });

    app.bubble = bubble;
    match picked {
        Some(Some(m)) => app.force_mood(m),
        Some(None) => app.clear_forced_mood(),
        None => {}
    }
}
