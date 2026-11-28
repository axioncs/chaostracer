mod app;
mod config;
mod db;
mod mascot;
mod model;
mod scoring;
mod theme;
mod ui;

use std::path::PathBuf;

use chrono::Local;

fn demo_path() -> Option<PathBuf> {
    if std::env::args().skip(1).any(|a| a == "--demo") {
        Some(
            std::env::var("CHAOSTRACER_DB")
                .ok()
                .map(PathBuf::from)
                .unwrap_or_else(|| {
                    std::env::temp_dir()
                        .join(format!("chaostracer-demo-{}.sqlite", std::process::id()))
                }),
        )
    } else {
        None
    }
}

fn main() -> anyhow::Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("warn")),
        )
        .init();

    let demo = demo_path();
    let db_path = demo.clone().unwrap_or(db::default_db_path()?);
    let db = db::Db::open(&db_path)?;
    tracing::info!(?db_path, "database ready");

    if demo.is_some() {
        let cats = db.active_categories()?;
        if let Some(cat) = cats.first() {
            let title = db.ensure_title(cat.id, "Demo title")?;
            let today = Local::now().date_naive();
            if db.entries_for_date(today)?.is_empty() {
                db.insert_entry(today, title, 2.0, Some("seeded by --demo"))?;
            }
            let scores = db.day_scores(today, today, 4.0)?;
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

    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([1200.0, 800.0])
            .with_min_inner_size([960.0, 640.0])
            .with_title("ChaosTracer"),
        ..Default::default()
    };
    eframe::run_native(
        "ChaosTracer",
        options,
        Box::new(move |_cc| {
            Ok(Box::new(StartupApp {
                db_path: db_path.clone(),
                state: None,
            }))
        }),
    )
    .map_err(|e| anyhow::anyhow!("run_native: {e}"))?;
    Ok(())
}

struct StartupApp {
    db_path: PathBuf,
    state: Option<app::App>,
}

impl eframe::App for StartupApp {
    fn update(&mut self, ctx: &egui::Context, frame: &mut eframe::Frame) {
        if self.state.is_none() {
            match app::App::new(&self.db_path) {
                Ok(a) => {
                    let fonts = theme::load_fonts();
                    if fonts.embedded_nunito {
                        tracing::info!("Nunito fonts embedded");
                    }
                    ctx.set_fonts(fonts.ui);
                    ctx.set_style(theme::style(&a.palette, a.config.ui_scale as f32));
                    self.state = Some(a);
                }
                Err(e) => {
                    eprintln!("chaostracer: failed to start: {e:#}");
                    let _ = frame;
                    ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                    return;
                }
            }
        }
        if let Some(app) = self.state.as_mut() {
            app.update(ctx, frame);
        }
    }
}
