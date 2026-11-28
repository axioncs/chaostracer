use std::time::{Duration, Instant};

use egui::{
    Align2, Color32, CornerRadius, FontId, Id, Pos2, Rect, Response, Sense, Stroke, Ui, Vec2,
};

use crate::model::Entry;
use crate::theme::Palette;

#[derive(Debug, Clone)]
pub enum Undo {
    RestoreEntry(Entry),
}

#[derive(Debug, Clone)]
pub struct Toast {
    pub message: String,
    pub created: Instant,
    pub duration: Duration,
    pub undo: Option<Undo>,
}

impl Toast {
    pub fn new(message: impl Into<String>) -> Self {
        Self {
            message: message.into(),
            created: Instant::now(),
            duration: Duration::from_secs(3),
            undo: None,
        }
    }

    pub fn with_undo(mut self, undo: Undo) -> Self {
        self.undo = Some(undo);
        self
    }
}

fn fmt_hours(x: f64) -> String {
    if (x - x.round()).abs() < 1e-9 {
        format!("{}", x.round() as i64)
    } else {
        format!("{x}")
    }
}

pub fn score_ring(ui: &mut Ui, size: f32, score: f64, palette: &Palette) {
    let (rect, _) = ui.allocate_exact_size(Vec2::splat(size), Sense::hover());
    let painter = ui.painter();
    let center = rect.center();
    let radius = size * 0.5 - 14.0;
    let animated = ui
        .ctx()
        .animate_value_with_time(Id::new("score-ring-value"), score as f32, 0.6);
    let filled = (animated / 100.0).clamp(0.0, 1.0);
    let color = palette.score_color(score);

    painter.circle_stroke(center, radius, Stroke::new(14.0_f32, palette.border));

    if filled > 0.0 {
        const STEPS: usize = 120;
        let n = (STEPS as f32 * filled).ceil() as usize;
        let start = -std::f32::consts::FRAC_PI_2;
        let sweep = std::f32::consts::TAU * filled;
        let points: Vec<Pos2> = (0..=n)
            .map(|i| {
                let a = start + sweep * (i as f32 / n as f32);
                center + Vec2::new(a.cos() * radius, a.sin() * radius)
            })
            .collect();
        painter.add(egui::Shape::line(points, Stroke::new(14.0_f32, color)));
    }

    let show = animated.round() as i64;
    painter.text(
        center - Vec2::new(0.0, 10.0),
        Align2::CENTER_CENTER,
        show.to_string(),
        FontId::new(40.0, egui::FontFamily::Proportional),
        color,
    );
    painter.text(
        center + Vec2::new(0.0, 28.0),
        Align2::CENTER_CENTER,
        "of 100",
        FontId::new(13.0, egui::FontFamily::Proportional),
        palette.text_dim,
    );
}

pub fn category_chip(
    ui: &mut Ui,
    label: &str,
    icon: &str,
    color: Color32,
    selected: bool,
    palette: &Palette,
) -> Response {
    let text = if icon.is_empty() {
        label.to_string()
    } else {
        format!("{icon} {label}")
    };
    let fill = if selected { color } else { palette.surface };
    let fg = if selected {
        crate::theme::readable_on(color)
    } else {
        palette.text
    };
    ui.add(
        egui::Button::new(egui::RichText::new(text).color(fg))
            .fill(fill)
            .stroke(Stroke::new(
                1.0_f32,
                if selected { color } else { palette.border },
            ))
            .corner_radius(crate::theme::control_rounding()),
    )
}

pub fn hours_stepper(ui: &mut Ui, hours: &mut f64, palette: &Palette) {
    ui.horizontal(|ui| {
        if ui.button("−").clicked() {
            *hours = (*hours - 0.25).max(0.25);
        }
        ui.add(
            egui::DragValue::new(hours)
                .speed(0.05)
                .range(0.25..=24.0)
                .fixed_decimals(2)
                .suffix(" h"),
        );
        if ui.button("+").clicked() {
            *hours = (*hours + 0.25).min(24.0);
        }
        ui.separator();
        for preset in [0.5_f64, 1.0, 2.0] {
            let text = fmt_hours(preset);
            let b =
                egui::Button::new(egui::RichText::new(format!("{text}h")).color(palette.text_dim))
                    .fill(palette.surface)
                    .corner_radius(CornerRadius::same(8));
            if ui.add(b).clicked() {
                *hours = preset;
            }
        }
    });
}

pub fn autocomplete_text(
    ui: &mut Ui,
    id: Id,
    text: &mut String,
    suggestions: &[String],
    hint: &str,
    palette: &Palette,
) -> Response {
    let response = ui.add(
        egui::TextEdit::singleline(text)
            .id(id)
            .hint_text(egui::RichText::new(hint).color(palette.text_dim))
            .desired_width(f32::INFINITY),
    );

    let query = text.trim().to_lowercase();
    if !query.is_empty() && !suggestions.is_empty() {
        let matches: Vec<&String> = suggestions
            .iter()
            .filter(|s| s.to_lowercase().contains(&query) && s.to_lowercase() != query)
            .take(6)
            .collect();
        if !matches.is_empty() {
            egui::Frame::NONE
                .fill(palette.surface)
                .stroke(Stroke::new(1.0_f32, palette.border))
                .corner_radius(CornerRadius::same(8))
                .inner_margin(egui::Margin::same(4))
                .show(ui, |ui| {
                    ui.set_width(response.rect.width());
                    for s in matches {
                        let b = egui::Button::new(s.as_str().to_string())
                            .fill(Color32::TRANSPARENT)
                            .corner_radius(CornerRadius::same(4));
                        if ui.add(b).clicked() {
                            *text = s.clone();
                        }
                    }
                });
        }
    }
    response
}

pub fn toast_stack(
    ctx: &egui::Context,
    toasts: &mut Vec<Toast>,
    palette: &Palette,
    mut on_undo: impl FnMut(Undo),
) {
    let now = Instant::now();
    toasts.retain(|t| now.duration_since(t.created) < t.duration);
    if toasts.is_empty() {
        return;
    }

    let mut dismissed: Vec<usize> = Vec::new();
    egui::Area::new(Id::new("chaostracer-toasts"))
        .anchor(Align2::RIGHT_BOTTOM, Vec2::new(-16.0, -16.0))
        .show(ctx, |ui| {
            ui.set_width(300.0);
            for (i, toast) in toasts.iter().enumerate() {
                egui::Frame::NONE
                    .fill(palette.surface_hover)
                    .stroke(Stroke::new(1.0_f32, palette.border))
                    .corner_radius(CornerRadius::same(12))
                    .inner_margin(egui::Margin::symmetric(12, 10))
                    .show(ui, |ui| {
                        ui.label(&toast.message);
                        if let Some(undo) = toast.undo.clone() {
                            if ui.button("Undo").clicked() {
                                on_undo(undo);
                                dismissed.push(i);
                            }
                        }
                    });
                ui.add_space(6.0);
            }
        });
    for i in dismissed.into_iter().rev() {
        toasts.remove(i);
    }
}

pub fn background_gradient(ctx: &egui::Context, palette: &Palette) {
    let painter = ctx.layer_painter(egui::LayerId::background());
    let rect = ctx.content_rect();
    let top = crate::theme::brighten(palette.bg, 0.06);
    let bottom = palette.bg;
    let mesh = egui::Mesh {
        vertices: vec![
            egui::epaint::Vertex {
                pos: rect.left_top(),
                color: top,
                uv: egui::Pos2::ZERO,
            },
            egui::epaint::Vertex {
                pos: rect.right_top(),
                color: top,
                uv: egui::Pos2::ZERO,
            },
            egui::epaint::Vertex {
                pos: rect.left_bottom(),
                color: bottom,
                uv: egui::Pos2::ZERO,
            },
            egui::epaint::Vertex {
                pos: rect.right_bottom(),
                color: bottom,
                uv: egui::Pos2::ZERO,
            },
        ],
        indices: vec![0, 2, 1, 1, 2, 3],
        texture_id: egui::TextureId::Managed(0),
    };
    painter.add(egui::Shape::mesh(mesh));
}

pub fn card_hit(ui: &mut Ui, rect: Rect, palette: &Palette, hovered_fill: bool) -> bool {
    crate::theme::shadow(ui, rect, 12.0, 1.0);
    let hovered = ui.rect_contains_pointer(rect);
    let fill = if hovered && hovered_fill {
        palette.surface_hover
    } else {
        palette.surface
    };
    ui.painter().rect_filled(rect, CornerRadius::same(12), fill);
    ui.painter().rect_stroke(
        rect,
        CornerRadius::same(12),
        Stroke::new(1.0_f32, palette.border),
        egui::StrokeKind::Inside,
    );
    hovered
}

pub fn mascot_placeholder(ui: &mut Ui, palette: &Palette) {
    crate::theme::card_frame(palette, ui, |ui| {
        ui.vertical_centered(|ui| {
            ui.add_space(ui.available_height() * 0.3);
            let (rect, _) = ui.allocate_exact_size(egui::Vec2::splat(56.0), egui::Sense::hover());
            ui.painter().circle_stroke(
                rect.center(),
                24.0,
                egui::Stroke::new(2.0_f32, palette.text_dim),
            );
            ui.label(egui::RichText::new("Mascot arrives in M3").color(palette.text_dim));
        });
    });
}
