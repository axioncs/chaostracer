#![cfg_attr(windows, windows_subsystem = "windows")]

mod app;
mod config;
mod db;
mod export;
mod mascot;
mod model;
mod scoring;
mod theme;
mod ui;

use std::path::PathBuf;

use chrono::{Duration, Local, NaiveDate};
use rand::Rng;

fn demo_path() -> Option<PathBuf> {
    if std::env::args().skip(1).any(|a| a == "--demo") {
        Some(std::env::temp_dir().join(format!("chaostracer-demo-{}.sqlite", std::process::id())))
    } else {
        None
    }
}

fn demo_data_path() -> Option<PathBuf> {
    if std::env::args().skip(1).any(|a| a == "--demo-data") {
        Some(std::env::temp_dir().join(format!(
            "chaostracer-demo-data-{}.sqlite",
            std::process::id()
        )))
    } else {
        None
    }
}

fn seed_demo_data(db: &db::Db, days: usize, end: NaiveDate) -> anyhow::Result<usize> {
    let mut rng = rand::rng();
    let cats = db.active_categories()?;
    if cats.is_empty() {
        return Ok(0);
    }
    let titles: Vec<(i64, f64)> = cats
        .iter()
        .map(|c| {
            Ok((
                db.ensure_title(c.id, &format!("Sample {}", c.name))?,
                c.weight,
            ))
        })
        .collect::<anyhow::Result<_>>()?;
    let mut count = 0;
    for day in 0..days {
        let date = end - Duration::days(day as i64);
        if rng.random_bool(0.15) {
            continue;
        }
        let entries = rng.random_range(1..=3);
        for _ in 0..entries {
            let (title_id, weight) = titles[rng.random_range(0..titles.len())];
            let boost = if weight >= 0.8 { 1.0 } else { 0.6 };
            let hours = (rng.random_range(0.25_f64..3.5) * boost * 4.0).round() / 4.0;
            let hours = hours.clamp(0.25, 6.0);
            db.insert_entry(date, title_id, hours, None)?;
            count += 1;
        }
    }
    Ok(count)
}

fn main() -> anyhow::Result<()> {
    let log_dir = db::default_db_path()?
        .parent()
        .unwrap_or_else(|| std::path::Path::new("."))
        .to_path_buf();
    std::fs::create_dir_all(&log_dir)?;
    let file_appender = tracing_appender::rolling::daily(&log_dir, "chaostracer.log");
    let (non_blocking, _log_guard) = tracing_appender::non_blocking(file_appender);
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("warn")),
        )
        .with_writer(non_blocking)
        .init();

    let demo = demo_path();
    let demo_data = demo_data_path();
    let db_path = demo
        .clone()
        .or(demo_data.clone())
        .unwrap_or(db::default_db_path()?);
    if demo.is_some() || demo_data.is_some() {
        let db = db::Db::open(&db_path)?;
        tracing::info!(?db_path, "database ready");

        if let Some(path) = &demo_data {
            if db.entry_count()? == 0 {
                let n = seed_demo_data(&db, 120, Local::now().date_naive())?;
                println!("seeded {n} demo entries into {}", path.display());
            }
        }

        if demo.is_some() {
            let cats = db.active_categories()?;
            if let Some(cat) = cats.first() {
                let title = db.ensure_title(cat.id, "Demo title")?;
                let today = Local::now().date_naive();
                if db.entries_for_date(today)?.is_empty() {
                    db.insert_entry(today, title, 2.0, Some("seeded by --demo"))?;
                }
                let target = config::Config::load_default()
                    .map(|(c, _)| c.daily_target_hours)
                    .unwrap_or(4.0);
                let scores = db.day_scores(today, today, target)?;
                let score = scores.first().map(|d| d.score).unwrap_or(0.0);
                println!(
                    "demo db: {}\ntoday ({}): score {:.1}",
                    db_path.display(),
                    today,
                    score
                );
            } else {
                println!("demo db: {} (no categories seeded)", db_path.display());
            }
            return Ok(());
        }
    }

    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([1200.0, 800.0])
            .with_min_inner_size([960.0, 640.0])
            .with_title("ChaosTracer")
            .with_app_id("chaostracer"),
        ..Default::default()
    };
    eframe::run_native(
        "ChaosTracer",
        options,
        Box::new(move |_cc| {
            Ok(Box::new(StartupApp {
                db_path: db_path.clone(),
                state: None,
                fonts_ready: false,
                error: None,
            }))
        }),
    )
    .map_err(|e| anyhow::anyhow!("run_native: {e}"))?;
    Ok(())
}

struct StartupApp {
    db_path: PathBuf,
    state: Option<app::App>,
    fonts_ready: bool,
    error: Option<String>,
}

impl eframe::App for StartupApp {
    fn logic(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        if self.state.is_none() && self.error.is_none() {
            match app::App::new(&self.db_path) {
                Ok(a) => {
                    let fonts = theme::load_fonts();
                    if fonts.embedded_nunito {
                        tracing::info!("Nunito fonts embedded");
                    }
                    ctx.set_fonts(fonts.ui);
                    self.state = Some(a);
                    // Fonts only take effect next pass; drawing now would hit missing families.
                    ctx.request_repaint();
                }
                Err(e) => {
                    tracing::error!("failed to start: {e:#}");
                    eprintln!("chaostracer: failed to start: {e:#}");
                    self.error = Some(format!("{e:#}"));
                }
            }
            return;
        }
        if let Some(app) = self.state.as_mut() {
            app.logic(ctx);
        }
    }

    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        if let Some(error) = &self.error {
            egui::CentralPanel::default().show(ui, |ui| {
                ui.vertical_centered(|ui| {
                    ui.label(format!("ChaosTracer failed to start\n\n{error}"));
                    if ui.button("Close").clicked() {
                        ui.ctx().send_viewport_cmd(egui::ViewportCommand::Close);
                    }
                });
            });
            return;
        }
        if let Some(app) = self.state.as_mut() {
            if !self.fonts_ready {
                self.fonts_ready = true;
                theme::mark_fonts_ready();
                app.apply_theme(ui.ctx());
            }
            app.ui(ui);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn demo_data_seeds_four_months() {
        let db = db::Db::open_in_memory().unwrap();
        let end = Local::now().date_naive();
        let n = seed_demo_data(&db, 120, end).unwrap();
        assert!(n > 100, "seeded {n}");
        assert_eq!(db.entry_count().unwrap(), n as i64);
        let first = db.first_entry_date().unwrap().unwrap();
        assert!((end - first).num_days() >= 100);
        assert!((end - first).num_days() <= 119);
    }
}
