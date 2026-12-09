use chrono::NaiveDate;
use egui::Ui;

use crate::app::{App, StatsRange};
use crate::scoring::{all_time_avg, best_day, best_weekday, ema, rolling_avg, streak, worst_day};
use crate::theme;
use crate::ui::widgets;

fn stat_card(ui: &mut Ui, label: &str, value: String, palette: &crate::theme::Palette) {
    theme::card_frame(palette, ui, |ui| {
        ui.set_min_width(118.0);
        ui.vertical(|ui| {
            ui.label(
                egui::RichText::new(label)
                    .size(theme::fs(11.0))
                    .color(palette.text_dim),
            );
            ui.label(egui::RichText::new(value).size(theme::fs(19.0)).strong());
        });
    });
}

fn day_detail(app: &mut App, ui: &mut Ui) {
    let Some(date) = app.day_detail else {
        return;
    };
    let mut open = true;
    let palette = app.palette;
    let entries = &app.day_detail_entries;
    let score = app
        .day_scores
        .iter()
        .find(|d| d.date == date)
        .map(|d| d.score)
        .unwrap_or(0.0);
    egui::Window::new(format!("Day detail · {}", date.format("%b %-d, %Y")))
        .open(&mut open)
        .resizable(false)
        .collapsible(false)
        .show(ui.ctx(), |ui| {
            ui.label(
                egui::RichText::new(format!("Score {score:.0} / 100"))
                    .color(palette.score_color(score)),
            );
            ui.separator();
            if entries.is_empty() {
                ui.label(egui::RichText::new("No entries on this day.").color(palette.text_dim));
            }
            for e in entries {
                ui.horizontal(|ui| {
                    let cat_color = theme::hex(&e.category_color);
                    if !widgets::category_icon_widget(
                        ui,
                        &e.category_icon,
                        cat_color,
                        16.0,
                        palette.surface,
                    ) {
                        ui.label(egui::RichText::new(&e.category_icon).color(cat_color));
                    }
                    ui.label(&e.title_name);
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.label(format!("{:.2} h", e.hours));
                    });
                });
            }
        });
    if !open {
        app.day_detail = None;
    }
}

pub fn show(app: &mut App, ui: &mut Ui) {
    app.ensure_stats();
    let palette = app.palette;
    let today = app.today();
    let cache = app.stats_cache.clone().unwrap_or(crate::app::StatsCache {
        range: app.stats_range,
        from: today,
        to: today,
        scores: Vec::new(),
        counts: std::collections::HashMap::new(),
        hours: Vec::new(),
        heatmap_counts: std::collections::HashMap::new(),
    });

    egui::ScrollArea::vertical().show(ui, |ui| {
        ui.heading("Stats");
        ui.horizontal(|ui| {
            for range in StatsRange::ALL {
                if ui
                    .selectable_label(app.stats_range == range, range.label())
                    .clicked()
                {
                    app.stats_range = range;
                    app.stats_cache = None;
                }
            }
        });
        ui.add_space(8.0);

        let skip = app.config.skip_empty_days;
        let avg7 = rolling_avg(&app.day_scores, today, 7, skip);
        let avg30 = rolling_avg(&app.day_scores, today, 30, skip);
        let all_time = all_time_avg(&app.day_scores, today, skip);
        let ema_value = ema(&app.day_scores, today, app.config.ema_alpha, skip);
        let st = streak(&app.day_scores, today, app.config.streak_threshold);
        ui.horizontal_wrapped(|ui| {
            stat_card(ui, "7d avg", format!("{avg7:.1}"), &palette);
            stat_card(ui, "30d avg", format!("{avg30:.1}"), &palette);
            stat_card(ui, "all-time", format!("{all_time:.1}"), &palette);
            stat_card(ui, "EMA", format!("{ema_value:.1}"), &palette);
            stat_card(ui, "current streak", format!("{} d", st.current), &palette);
            stat_card(ui, "best streak", format!("{} d", st.best), &palette);
        });
        ui.add_space(8.0);

        if cache.scores.is_empty() {
            ui.label(
                egui::RichText::new(
                    "Nothing logged in this range yet. Add an entry on the Today screen.",
                )
                .color(palette.text_dim),
            );
        }

        let mut selected = app.day_detail;
        theme::card_frame(&palette, ui, |ui| {
            ui.label(egui::RichText::new("Daily score").strong());
            let days: Vec<NaiveDate> = (0..=(cache.to - cache.from).num_days().max(0))
                .map(|i| cache.from + chrono::Duration::days(i))
                .collect();
            widgets::bar_chart(
                ui,
                &days,
                &cache.scores,
                &cache.counts,
                app.config.streak_threshold,
                &palette,
                &mut selected,
            );
        });
        ui.add_space(8.0);

        let counts = &cache.heatmap_counts;
        theme::card_frame(&palette, ui, |ui| {
            ui.label(egui::RichText::new("Activity · 26 weeks").strong());
            ui.add_space(4.0);
            widgets::heatmap(ui, today, &app.day_scores, counts, &palette, &mut selected);
        });
        ui.add_space(8.0);

        ui.columns(2, |cols| {
            let ui = &mut cols[0];
            theme::card_frame(&palette, ui, |ui| {
                ui.label(egui::RichText::new("Hours by category").strong());
                ui.horizontal(|ui| {
                    widgets::donut(ui, &cache.hours, &palette);
                    ui.vertical(|ui| {
                        for h in &cache.hours {
                            let archived = h.category.archived;
                            let dot = if archived {
                                theme::darken(theme::hex(&h.category.color), 0.5)
                            } else {
                                theme::hex(&h.category.color)
                            };
                            let text = if archived {
                                format!("{} (archived)", h.category.name)
                            } else {
                                h.category.name.clone()
                            };
                            let fg = if archived {
                                palette.text_dim
                            } else {
                                palette.text
                            };
                            ui.horizontal(|ui| {
                                ui.label(egui::RichText::new("●").color(dot));
                                ui.label(egui::RichText::new(text).color(fg));
                                ui.with_layout(
                                    egui::Layout::right_to_left(egui::Align::Center),
                                    |ui| {
                                        ui.label(format!("{:.1} h", h.hours));
                                    },
                                );
                            });
                        }
                        if cache.hours.is_empty() {
                            ui.label(egui::RichText::new("no hours").color(palette.text_dim));
                        }
                    });
                });
            });
            let ui = &mut cols[1];
            theme::card_frame(&palette, ui, |ui| {
                ui.label(egui::RichText::new("Insights").strong());
                let best = best_day(
                    &cache.scores,
                    cache.from,
                    cache.to,
                    app.config.skip_empty_days,
                );
                let worst = worst_day(
                    &cache.scores,
                    cache.from,
                    cache.to,
                    app.config.skip_empty_days,
                );
                let weekday = best_weekday(
                    &cache.scores,
                    cache.from,
                    cache.to,
                    app.config.skip_empty_days,
                );
                ui.label(match best {
                    Some(d) => format!("Best day: {} · {:.0}", d.date.format("%b %-d"), d.score),
                    None => "Best day: —".to_string(),
                });
                ui.label(match worst {
                    Some(d) => format!("Worst day: {} · {:.0}", d.date.format("%b %-d"), d.score),
                    None => "Worst day: —".to_string(),
                });
                ui.label(match weekday {
                    Some((w, s)) => format!("Best weekday: {w:?} · {s:.0}"),
                    None => "Best weekday: —".to_string(),
                });
            });
        });

        app.select_day(selected);
    });
    day_detail(app, ui);
}
