use std::collections::HashMap;
use std::time::{Duration, Instant};

use chrono::NaiveDate;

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
        self.duration = Duration::from_secs(6);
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

pub fn pill(ui: &mut Ui, text: &str, color: Color32) -> Response {
    let galley = ui.painter().layout_no_wrap(
        text.to_string(),
        FontId::new(crate::theme::fs(13.0), crate::theme::bold_family()),
        color,
    );
    let size = galley.size() + Vec2::new(22.0, 10.0);
    let (rect, resp) = ui.allocate_exact_size(size, Sense::hover());
    ui.painter().rect_filled(
        rect,
        crate::theme::pill_rounding(),
        crate::theme::tint(color, 38),
    );
    ui.painter()
        .galley(rect.center() - galley.size() * 0.5, galley, color);
    resp
}

#[derive(Clone, Copy)]
pub enum CategoryIcon {
    Pencil,
    Book,
    Play,
    Dice,
}

/// The seeded categories keep their legacy glyphs in the DB; those four map to
/// painter-drawn icons, anything else falls back to drawing the glyph as text.
pub fn category_icon(icon: &str) -> Option<CategoryIcon> {
    match icon {
        "\u{25a4}" => Some(CategoryIcon::Pencil),
        "\u{25a5}" => Some(CategoryIcon::Book),
        "\u{25b7}" => Some(CategoryIcon::Play),
        "\u{25a3}" => Some(CategoryIcon::Dice),
        _ => None,
    }
}

pub fn paint_category_icon(
    painter: &egui::Painter,
    rect: Rect,
    icon: &str,
    color: Color32,
    bg: Color32,
) -> bool {
    let Some(icon) = category_icon(icon) else {
        return false;
    };
    paint_category_icon_shape(painter, rect, icon, color, bg);
    true
}

pub fn category_icon_widget(
    ui: &mut Ui,
    icon: &str,
    color: Color32,
    size: f32,
    bg: Color32,
) -> bool {
    let Some(icon) = category_icon(icon) else {
        return false;
    };
    let (rect, _) = ui.allocate_exact_size(Vec2::splat(size), Sense::hover());
    paint_category_icon_shape(ui.painter(), rect, icon, color, bg);
    true
}

fn paint_category_icon_shape(
    painter: &egui::Painter,
    rect: Rect,
    icon: CategoryIcon,
    color: Color32,
    bg: Color32,
) {
    let (x0, y0) = (rect.min.x, rect.min.y);
    let (w, h) = (rect.width(), rect.height());
    let pt = |x: f32, y: f32| Pos2::new(x0 + x * w, y0 + y * h);
    let poly = |pts: &[(f32, f32)]| {
        painter.add(egui::Shape::convex_polygon(
            pts.iter().map(|&(x, y)| pt(x, y)).collect(),
            color,
            Stroke::NONE,
        ));
    };
    match icon {
        CategoryIcon::Pencil => {
            let s = std::f32::consts::FRAC_1_SQRT_2;
            let q = |a: f32, b: f32| (0.16 + s * (a + b), 0.84 + s * (b - a));
            poly(&[q(0.0, 0.0), q(0.28, 0.10), q(0.28, -0.10)]);
            poly(&[q(0.36, 0.10), q(0.78, 0.10), q(0.78, -0.10), q(0.36, -0.10)]);
            poly(&[q(0.86, 0.10), q(0.98, 0.10), q(0.98, -0.10), q(0.86, -0.10)]);
        }
        CategoryIcon::Book => {
            painter.rect_stroke(
                Rect::from_min_size(pt(0.24, 0.14), Vec2::new(0.52 * w, 0.72 * h)),
                CornerRadius::same((0.08 * h) as u8),
                Stroke::new((0.10 * h).max(1.2), color),
                egui::StrokeKind::Inside,
            );
            let line = |a: f32, b: f32, c: f32, d: f32| {
                painter.add(egui::Shape::line(
                    vec![pt(a, b), pt(c, d)],
                    Stroke::new((0.09 * h).max(1.1), color),
                ));
            };
            line(0.36, 0.22, 0.36, 0.78);
            line(0.46, 0.38, 0.64, 0.38);
            line(0.46, 0.54, 0.64, 0.54);
        }
        CategoryIcon::Play => {
            painter.rect_stroke(
                Rect::from_min_size(pt(0.10, 0.18), Vec2::new(0.80 * w, 0.64 * h)),
                CornerRadius::same((0.18 * h) as u8),
                Stroke::new((0.11 * h).max(1.2), color),
                egui::StrokeKind::Inside,
            );
            poly(&[(0.41, 0.33), (0.41, 0.67), (0.71, 0.50)]);
        }
        CategoryIcon::Dice => {
            painter.rect_filled(
                Rect::from_min_size(pt(0.14, 0.14), Vec2::new(0.72 * w, 0.72 * h)),
                CornerRadius::same((0.20 * h) as u8),
                color,
            );
            for (x, y) in [(0.35, 0.35), (0.65, 0.65)] {
                painter.circle_filled(pt(x, y), 0.10 * w, bg);
            }
        }
    }
}

pub fn pill_button(
    ui: &mut Ui,
    text: &str,
    fg: Color32,
    fill: Color32,
    hover_fill: Color32,
    stroke: Color32,
) -> Response {
    pill_button_core(
        ui,
        text,
        fg,
        fill,
        hover_fill,
        stroke,
        PillExtras::default(),
    )
}

pub fn pill_button_wide(
    ui: &mut Ui,
    text: &str,
    fg: Color32,
    fill: Color32,
    hover_fill: Color32,
    stroke: Color32,
    width: f32,
) -> Response {
    pill_button_core(
        ui,
        text,
        fg,
        fill,
        hover_fill,
        stroke,
        PillExtras {
            fixed_width: Some(width),
            ..Default::default()
        },
    )
}

#[derive(Default)]
struct PillExtras {
    icon: Option<(CategoryIcon, Color32)>,
    fixed_width: Option<f32>,
}

fn pill_button_core(
    ui: &mut Ui,
    text: &str,
    fg: Color32,
    fill: Color32,
    hover_fill: Color32,
    stroke: Color32,
    extras: PillExtras,
) -> Response {
    let galley = ui.painter().layout_no_wrap(
        text.to_string(),
        FontId::new(crate::theme::fs(14.0), crate::theme::bold_family()),
        fg,
    );
    let icon_w = if extras.icon.is_some() { 24.0 } else { 0.0 };
    let width = extras
        .fixed_width
        .unwrap_or(galley.size().x + 26.0 + icon_w)
        .max(32.0);
    let size = Vec2::new(width, 32.0);
    let (rect, resp) = ui.allocate_exact_size(size, Sense::click());
    let resp = resp.on_hover_cursor(egui::CursorIcon::PointingHand);
    let bg = if resp.is_pointer_button_down_on() {
        crate::theme::brighten(hover_fill, 0.10)
    } else if resp.hovered() {
        hover_fill
    } else {
        fill
    };
    ui.painter()
        .rect_filled(rect, crate::theme::pill_rounding(), bg);
    ui.painter().rect_stroke(
        rect,
        crate::theme::pill_rounding(),
        Stroke::new(1.0_f32, stroke),
        egui::StrokeKind::Inside,
    );
    let mut x = if extras.fixed_width.is_some() {
        rect.min.x + 14.0
    } else {
        rect.center().x - (galley.size().x + icon_w) * 0.5
    };
    if let Some((icon, backdrop)) = extras.icon {
        paint_category_icon_shape(
            ui.painter(),
            Rect::from_min_size(egui::pos2(x, rect.center().y - 9.0), Vec2::splat(18.0)),
            icon,
            fg,
            crate::theme::blend_over(bg, backdrop),
        );
        x += icon_w;
    }
    ui.painter().galley(
        egui::pos2(x, rect.center().y - galley.size().y * 0.5),
        galley,
        fg,
    );
    if resp.has_focus() {
        ui.painter().rect_stroke(
            rect.expand(2.0),
            crate::theme::pill_rounding(),
            ui.visuals().selection.stroke,
            egui::StrokeKind::Inside,
        );
    }
    resp
}

pub fn toggle_switch(ui: &mut Ui, value: &mut bool, palette: &Palette) -> Response {
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(46.0, 26.0), Sense::click());
    let resp = resp.on_hover_cursor(egui::CursorIcon::PointingHand);
    if resp.clicked() {
        *value = !*value;
    }
    let (bg, thumb) = if *value {
        (palette.accent, crate::theme::readable_on(palette.accent))
    } else {
        (palette.surface_hover, palette.text_dim)
    };
    ui.painter()
        .rect_filled(rect, crate::theme::pill_rounding(), bg);
    let cx = if *value {
        rect.right() - 13.0
    } else {
        rect.left() + 13.0
    };
    ui.painter().add(egui::Shape::circle_filled(
        egui::pos2(cx, rect.center().y),
        9.0,
        thumb,
    ));
    if resp.has_focus() {
        ui.painter().rect_stroke(
            rect.expand(2.0),
            crate::theme::pill_rounding(),
            ui.visuals().selection.stroke,
            egui::StrokeKind::Inside,
        );
    }
    resp
}

pub fn segmented(
    ui: &mut Ui,
    options: &[&str],
    selected: usize,
    palette: &Palette,
) -> Option<usize> {
    let mut clicked = None;
    ui.horizontal(|ui| {
        for (i, option) in options.iter().enumerate() {
            let resp = if i == selected {
                pill_button(
                    ui,
                    option,
                    crate::theme::readable_on(palette.accent),
                    palette.accent,
                    crate::theme::brighten(palette.accent, 0.1),
                    palette.accent,
                )
            } else {
                pill_button(
                    ui,
                    option,
                    palette.text_dim,
                    palette.surface_alt,
                    palette.surface_hover,
                    palette.border,
                )
            };
            if resp.clicked() {
                clicked = Some(i);
            }
        }
    });
    clicked
}

pub fn setting_row(
    ui: &mut Ui,
    palette: &Palette,
    label: &str,
    hint: &str,
    add: impl FnOnce(&mut Ui),
) {
    ui.horizontal(|ui| {
        ui.vertical(|ui| {
            ui.set_width(210.0);
            ui.label(egui::RichText::new(label).color(palette.text));
            if !hint.is_empty() {
                ui.label(
                    egui::RichText::new(hint)
                        .size(crate::theme::fs(12.0))
                        .color(palette.text_dim),
                );
            }
        });
        ui.add_space(12.0);
        add(ui);
    });
    ui.add_space(8.0);
}

pub fn logo(ui: &mut Ui, size: f32, palette: &Palette) {
    let (rect, _) = ui.allocate_exact_size(Vec2::splat(size), Sense::hover());
    let p = ui.painter();
    p.rect_filled(
        rect,
        CornerRadius::same((size * 0.28) as u8),
        palette.surface_alt,
    );
    let c = rect.center();
    let r = size * 0.30;
    let t = size * 0.10;
    p.circle_stroke(c, r, Stroke::new(t, palette.border));
    let start = -std::f32::consts::FRAC_PI_2;
    let pts: Vec<Pos2> = (0..=24)
        .map(|i| {
            let a = start + std::f32::consts::FRAC_PI_2 * (i as f32 / 24.0);
            c + Vec2::new(a.cos(), a.sin()) * r
        })
        .collect();
    p.add(egui::Shape::line(
        pts.clone(),
        Stroke::new(t, palette.accent),
    ));
    p.circle_filled(pts[0], t * 0.5, palette.accent);
    p.circle_filled(pts[24], t * 0.5, palette.accent);
    p.circle_filled(c, size * 0.085, palette.accent2);
}

pub fn score_ring(ui: &mut Ui, size: f32, score: f64, animate: bool, palette: &Palette) {
    let (rect, _) = ui.allocate_exact_size(Vec2::splat(size), Sense::hover());
    let painter = ui.painter();
    let center = rect.center();
    let thick = (size * 0.1).max(10.0);
    let radius = size * 0.5 - thick;
    // Value animations request repaints every frame; never while unfocused.
    let animate = animate && ui.ctx().input(|i| i.focused);
    let animated = ui.ctx().animate_value_with_time(
        Id::unique("score-ring-value"),
        score as f32,
        if animate { 0.6 } else { 0.0 },
    );
    let filled = (animated / 100.0).clamp(0.0, 1.0);
    let color = palette.score_color(score);

    painter.circle_stroke(center, radius, Stroke::new(thick, palette.border));
    if filled > 0.0 {
        let n = (120.0 * filled).ceil().max(2.0) as usize;
        let start = -std::f32::consts::FRAC_PI_2;
        let sweep = std::f32::consts::TAU * filled;
        let pts: Vec<Pos2> = (0..=n)
            .map(|i| {
                let a = start + sweep * (i as f32 / n as f32);
                center + Vec2::new(a.cos(), a.sin()) * radius
            })
            .collect();
        painter.add(egui::Shape::line(pts.clone(), Stroke::new(thick, color)));
        // round caps
        painter.circle_filled(pts[0], thick * 0.5, color);
        painter.circle_filled(*pts.last().unwrap(), thick * 0.5, color);
    }
    painter.text(
        center - Vec2::new(0.0, size * 0.05),
        Align2::CENTER_CENTER,
        (animated.round() as i64).to_string(),
        FontId::new(size * 0.27, egui::FontFamily::Proportional),
        color,
    );
    painter.text(
        center + Vec2::new(0.0, size * 0.17),
        Align2::CENTER_CENTER,
        "of 100",
        FontId::new(crate::theme::fs(12.0), egui::FontFamily::Proportional),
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
    let lit = crate::theme::brighten(color, 0.3);
    let (fg, fill, hover_fill, stroke_c) = if selected {
        (
            crate::theme::readable_on(color),
            color,
            crate::theme::brighten(color, 0.1),
            color,
        )
    } else {
        (
            palette.text,
            crate::theme::tint(color, 28),
            crate::theme::tint(color, 70),
            crate::theme::tint(lit, 130),
        )
    };
    match category_icon(icon) {
        Some(ic) => pill_button_core(
            ui,
            label,
            fg,
            fill,
            hover_fill,
            stroke_c,
            PillExtras {
                icon: Some((ic, palette.surface)),
                ..Default::default()
            },
        ),
        None => {
            let text = if icon.is_empty() {
                label.to_string()
            } else {
                format!("{icon} {label}")
            };
            pill_button(ui, &text, fg, fill, hover_fill, stroke_c)
        }
    }
}

pub fn hours_stepper(ui: &mut Ui, hours: &mut f64, palette: &Palette) {
    let quiet = |ui: &mut Ui, text: &str, fg: Color32| {
        pill_button(
            ui,
            text,
            fg,
            palette.surface_alt,
            palette.surface_hover,
            palette.border,
        )
        .clicked()
    };
    ui.horizontal(|ui| {
        if quiet(ui, "−", palette.text) {
            *hours = (*hours - 0.25).max(0.25);
        }
        ui.add(
            egui::DragValue::new(hours)
                .speed(0.05)
                .range(0.25..=24.0)
                .fixed_decimals(2)
                .suffix(" h"),
        );
        if quiet(ui, "+", palette.text) {
            *hours = (*hours + 0.25).min(24.0);
        }
        ui.add_space(8.0);
        for preset in [0.5_f64, 1.0, 2.0] {
            if quiet(ui, &format!("{}h", fmt_hours(preset)), palette.text_dim) {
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
            .margin(egui::Margin::symmetric(12, 8))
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
                .fill(palette.surface_alt)
                .stroke(Stroke::new(1.0_f32, palette.border))
                .corner_radius(CornerRadius::same(14))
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
    egui::Area::new(Id::unique("chaostracer-toasts"))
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

pub fn card_hit(
    ui: &mut Ui,
    rect: Rect,
    palette: &Palette,
    hovered_fill: bool,
    radius: f32,
) -> bool {
    crate::theme::shadow(ui, rect, radius, 1.0);
    let hovered = ui.rect_contains_pointer(rect);
    let fill = if hovered && hovered_fill {
        palette.surface_hover
    } else {
        palette.surface
    };
    let r = CornerRadius::same(radius as u8);
    ui.painter().rect_filled(rect, r, fill);
    ui.painter().rect_stroke(
        rect,
        r,
        Stroke::new(1.0_f32, palette.border),
        egui::StrokeKind::Inside,
    );
    hovered
}

pub struct BubbleState {
    pub text: String,
    pub started: Instant,
    pub skipped: bool,
    pub persistent: bool,
}

impl BubbleState {
    pub fn new(text: impl Into<String>) -> Self {
        Self {
            text: text.into(),
            started: Instant::now(),
            skipped: false,
            persistent: false,
        }
    }

    pub fn mood_line(text: impl Into<String>) -> Self {
        Self {
            persistent: true,
            ..Self::new(text)
        }
    }

    pub fn expired(&self) -> bool {
        !self.persistent && self.started.elapsed() >= Duration::from_secs(6)
    }
}

pub fn speech_bubble_at(
    ui: &mut Ui,
    bubble: &mut BubbleState,
    palette: &Palette,
    sprite_rect: Rect,
    bounds: Rect,
) -> bool {
    let elapsed = bubble.started.elapsed().as_secs_f32();
    let chars = (elapsed * 40.0) as usize;
    if !bubble.skipped {
        bubble.skipped = chars >= bubble.text.chars().count();
    }
    let shown: String = if bubble.skipped {
        bubble.text.clone()
    } else {
        bubble.text.chars().take(chars).collect()
    };
    let wrap_w = (bounds.width() - 48.0).clamp(72.0, 288.0);
    let galley = ui.painter().layout(
        shown,
        egui::FontId::new(crate::theme::fs(15.0), egui::FontFamily::Proportional),
        palette.text,
        wrap_w,
    );
    let size = galley.size() + Vec2::new(32.0, 24.0);
    let lo = bounds.left() + size.x * 0.5 + 2.0;
    let hi = bounds.right() - size.x * 0.5 - 2.0;
    let cx = if lo <= hi {
        sprite_rect.center().x.clamp(lo, hi)
    } else {
        bounds.center().x
    };
    let top = (sprite_rect.top() - 12.0 - size.y).max(bounds.top() + 4.0);
    let rect = Rect::from_min_size(egui::pos2(cx - size.x * 0.5, top), size);
    let painter = ui.painter();
    if rect.bottom() < sprite_rect.top() - 2.0 {
        let tip_x = sprite_rect
            .center()
            .x
            .clamp(rect.left() + 12.0, rect.right() - 12.0);
        painter.add(egui::Shape::convex_polygon(
            vec![
                egui::pos2(tip_x - 9.0, rect.bottom() - 4.0),
                egui::pos2(tip_x + 9.0, rect.bottom() - 4.0),
                egui::pos2(tip_x, sprite_rect.top() - 3.0),
            ],
            palette.bubble,
            Stroke::NONE,
        ));
    }
    painter.rect_filled(rect, CornerRadius::same(18), palette.bubble);
    painter.galley(rect.min + Vec2::new(16.0, 12.0), galley, palette.text);
    if ui
        .interact(
            rect,
            ui.scope_id().with("speech-bubble"),
            egui::Sense::click(),
        )
        .clicked()
    {
        bubble.skipped = true;
    }
    !bubble.skipped
}

#[derive(Debug, Clone)]
struct Particle {
    pos: Vec2,
    vel: Vec2,
    color: Color32,
    life: f32,
}

#[derive(Default)]
pub struct Confetti {
    parts: Vec<Particle>,
}

impl Confetti {
    pub fn burst(&mut self, center: Vec2) {
        use rand::Rng;
        let mut rng = rand::rng();
        for _ in 0..60 {
            let angle = rng.random_range(0.0..std::f32::consts::TAU);
            let speed = rng.random_range(80.0..260.0);
            self.parts.push(Particle {
                pos: center,
                vel: Vec2::new(angle.cos() * speed, angle.sin() * speed - 120.0),
                color: Color32::from_rgb(
                    rng.random_range(100..255),
                    rng.random_range(120..255),
                    rng.random_range(120..255),
                ),
                life: rng.random_range(0.8..1.8),
            });
        }
    }

    pub fn tick(&mut self, dt: f32) {
        for p in &mut self.parts {
            p.vel.y += 300.0 * dt;
            p.pos += p.vel * dt;
            p.life -= dt;
        }
        self.parts.retain(|p| p.life > 0.0);
    }

    pub fn draw(&self, painter: &egui::Painter) {
        for p in &self.parts {
            let a = (p.life * 160.0).clamp(0.0, 160.0) as u8;
            let color = Color32::from_rgba_unmultiplied(p.color.r(), p.color.g(), p.color.b(), a);
            painter.rect_filled(
                Rect::from_center_size(egui::Pos2::new(p.pos.x, p.pos.y), Vec2::new(6.0, 9.0)),
                CornerRadius::same(1),
                color,
            );
        }
    }
}

fn arc(center: egui::Pos2, radius: f32, from: f32, to: f32, steps: usize) -> Vec<egui::Pos2> {
    (0..=steps)
        .map(|i| {
            let a = from + (to - from) * (i as f32 / steps as f32);
            center + Vec2::new(a.cos() * radius, a.sin() * radius)
        })
        .collect()
}

pub fn bar_chart(
    ui: &mut Ui,
    days: &[NaiveDate],
    scores: &[crate::model::DayScore],
    counts: &HashMap<NaiveDate, usize>,
    threshold: f64,
    palette: &Palette,
    selected: &mut Option<NaiveDate>,
) {
    let (rect, _) =
        ui.allocate_exact_size(Vec2::new(ui.available_width(), 200.0), egui::Sense::hover());
    let painter = ui.painter();
    painter.rect_filled(rect, CornerRadius::same(12), palette.bg);
    let map: HashMap<NaiveDate, f64> = scores.iter().map(|d| (d.date, d.score)).collect();
    let n = days.len();
    if n == 0 {
        return;
    }
    let slot = rect.width() / n as f32;
    let mut hover: Option<String> = None;
    let baseline = rect.bottom() - 14.0;
    let usable = rect.height() - 34.0;
    for (i, date) in days.iter().enumerate().take(n) {
        let date = *date;
        let score = map.get(&date).copied().unwrap_or(0.0);
        let h = ((score / 100.0).max(0.0) as f32) * usable;
        let bar = Rect::from_min_max(
            egui::pos2(rect.left() + i as f32 * slot + 1.0, baseline - h),
            egui::pos2(rect.left() + (i as f32 + 1.0) * slot - 1.0, baseline),
        );
        let resp = ui.interact(bar, Id::unique(("bar", date)), egui::Sense::click());
        painter.rect_filled(
            bar,
            CornerRadius::same(2),
            if resp.hovered() {
                crate::theme::brighten(palette.score_color(score), 0.15)
            } else {
                palette.score_color(score)
            },
        );
        if resp.clicked() {
            *selected = Some(date);
        }
        if resp.hovered() {
            let count = counts.get(&date).copied().unwrap_or(0);
            hover = Some(format!(
                "{}  {:.0}  ·  {} entries",
                date.format("%b %-d"),
                score,
                count
            ));
        }
    }
    if let Some(text) = hover {
        let font = egui::FontId::new(crate::theme::fs(12.0), egui::FontFamily::Proportional);
        let width = painter
            .text(
                egui::Pos2::ZERO,
                egui::Align2::LEFT_TOP,
                &text,
                font.clone(),
                palette.text,
            )
            .width();
        let pos = ui.input(|i| i.pointer.hover_pos().unwrap_or(rect.center()));
        let tip = Rect::from_min_size(pos + Vec2::new(10.0, 10.0), Vec2::new(width + 16.0, 24.0));
        painter.rect_filled(tip, CornerRadius::same(6), palette.surface_hover);
        painter.rect_stroke(
            tip,
            CornerRadius::same(6),
            Stroke::new(1.0_f32, palette.border),
            egui::StrokeKind::Inside,
        );
        painter.text(
            tip.left_top() + Vec2::new(8.0, 4.0),
            egui::Align2::LEFT_TOP,
            &text,
            font,
            palette.text,
        );
    }
    let y = baseline - (threshold / 100.0).clamp(0.0, 1.0) as f32 * usable;
    let mut x = rect.left();
    while x < rect.right() {
        let end = (x + 6.0).min(rect.right());
        painter.line_segment(
            [egui::pos2(x, y), egui::pos2(end, y)],
            Stroke::new(1.0_f32, palette.text_dim),
        );
        x += 10.0;
    }
    painter.text(
        rect.left_top() + Vec2::new(4.0, 2.0),
        egui::Align2::LEFT_TOP,
        format!("target {threshold:.0}"),
        egui::FontId::new(crate::theme::fs(11.0), egui::FontFamily::Proportional),
        palette.text_dim,
    );
}

pub fn heatmap(
    ui: &mut Ui,
    to: NaiveDate,
    scores: &[crate::model::DayScore],
    counts: &HashMap<NaiveDate, usize>,
    palette: &Palette,
    selected: &mut Option<NaiveDate>,
) {
    let weeks = 26;
    let start = to - chrono::Duration::days(weeks * 7 - 1);
    let map: HashMap<NaiveDate, f64> = scores.iter().map(|d| (d.date, d.score)).collect();
    let cell = 13.0;
    let gap = 3.0;
    let (rect, _) = ui.allocate_exact_size(
        Vec2::new((weeks as f32) * (cell + gap), 7.0 * (cell + gap) + 20.0),
        egui::Sense::hover(),
    );
    let painter = ui.painter();
    let mut hover_text: Option<(NaiveDate, f64, usize, Rect)> = None;
    for week in 0..weeks {
        for day in 0..7 {
            let date = start + chrono::Duration::days(week * 7 + day);
            if date > to {
                continue;
            }
            let r = Rect::from_min_size(
                rect.left_top() + Vec2::new(week as f32 * (cell + gap), day as f32 * (cell + gap)),
                Vec2::new(cell, cell),
            );
            let score = map.get(&date).copied();
            let level = score
                .map(|s| match s {
                    s if s >= 90.0 => 4,
                    s if s >= 60.0 => 3,
                    s if s >= 30.0 => 2,
                    _ => 1,
                })
                .unwrap_or(0);
            let base = [
                palette.surface,
                palette.danger,
                palette.warn,
                palette.success,
                palette.gold,
            ][level];
            let resp = ui.interact(r, Id::unique(("heat", date)), egui::Sense::click());
            painter.rect_filled(
                r,
                CornerRadius::same(3),
                if resp.hovered() {
                    crate::theme::brighten(base, 0.2)
                } else {
                    base
                },
            );
            if resp.clicked() {
                *selected = Some(date);
            }
            if resp.hovered() {
                hover_text = Some((
                    date,
                    score.unwrap_or(0.0),
                    counts.get(&date).copied().unwrap_or(0),
                    r,
                ));
            }
        }
    }
    painter.text(
        rect.left_bottom() - Vec2::new(0.0, -4.0),
        egui::Align2::LEFT_TOP,
        format!("{} weeks", weeks),
        egui::FontId::new(crate::theme::fs(11.0), egui::FontFamily::Proportional),
        palette.text_dim,
    );
    if let Some((date, score, count, r)) = hover_text {
        let text = format!(
            "{}  {:.0}  ·  {} entries",
            date.format("%b %-d, %Y"),
            score,
            count
        );
        let tip = Rect::from_min_size(r.right_top() + Vec2::new(8.0, -6.0), Vec2::new(190.0, 24.0));
        painter.rect_filled(tip, CornerRadius::same(6), palette.surface_hover);
        painter.rect_stroke(
            tip,
            CornerRadius::same(6),
            Stroke::new(1.0_f32, palette.border),
            egui::StrokeKind::Inside,
        );
        painter.text(
            tip.left_top() + Vec2::new(8.0, 4.0),
            egui::Align2::LEFT_TOP,
            &text,
            egui::FontId::new(crate::theme::fs(12.0), egui::FontFamily::Proportional),
            palette.text,
        );
    }
}

pub fn donut(ui: &mut Ui, hours: &[crate::model::CategoryHours], palette: &Palette) {
    let size = 170.0;
    let (rect, _) = ui.allocate_exact_size(Vec2::new(size, size), egui::Sense::hover());
    let painter = ui.painter();
    let center = rect.center();
    let radius = size * 0.42;
    let total: f64 = hours.iter().map(|h| h.hours).sum();
    if total <= 0.0 {
        painter.circle_stroke(center, radius, Stroke::new(22.0_f32, palette.surface));
        painter.text(
            center,
            egui::Align2::CENTER_CENTER,
            "no hours",
            egui::FontId::new(crate::theme::fs(12.0), egui::FontFamily::Proportional),
            palette.text_dim,
        );
        return;
    }
    let mut angle = -std::f32::consts::FRAC_PI_2;
    for h in hours {
        let sweep = (h.hours / total * std::f32::consts::TAU as f64) as f32;
        painter.add(egui::Shape::line(
            arc(center, radius, angle, angle + sweep, 32),
            Stroke::new(22.0_f32, crate::theme::hex(&h.category.color)),
        ));
        angle += sweep;
    }
}

pub fn sparkline(ui: &mut Ui, values: &[(NaiveDate, f64)], palette: &Palette, height: f32) {
    let (rect, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), height), Sense::hover());
    let painter = ui.painter();
    painter.rect_filled(rect, CornerRadius::same(6), palette.bg);
    if values.is_empty() {
        painter.text(
            rect.center(),
            Align2::CENTER_CENTER,
            "no entries",
            FontId::new(crate::theme::fs(11.0), egui::FontFamily::Proportional),
            palette.text_dim,
        );
        return;
    }
    let mut sorted = values.to_vec();
    sorted.sort_by_key(|(d, _)| *d);
    let first_date = sorted[0].0;
    let x_span = (sorted[sorted.len() - 1].0 - first_date).num_days().max(1) as f32;
    let max = sorted
        .iter()
        .map(|(_, h)| *h)
        .fold(0.0_f64, f64::max)
        .max(0.25);
    let points: Vec<Pos2> = sorted
        .iter()
        .map(|(d, h)| {
            let x = rect.left() + ((*d - first_date).num_days() as f32 / x_span) * rect.width();
            let y = rect.bottom() - 4.0 - (*h / max) as f32 * (rect.height() - 10.0);
            egui::pos2(x, y)
        })
        .collect();
    painter.add(egui::Shape::line(
        points,
        Stroke::new(2.0_f32, palette.accent),
    ));
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Entry;
    use chrono::NaiveDate;

    #[test]
    fn undo_toasts_last_longer() {
        let plain = Toast::new("plain");
        assert_eq!(plain.duration, Duration::from_secs(3));
        let entry = Entry {
            id: 1,
            date: NaiveDate::from_ymd_opt(2026, 11, 28).unwrap(),
            title_id: 1,
            hours: 1.0,
            note: None,
            created_at: String::new(),
        };
        let undo = Toast::new("deleted").with_undo(Undo::RestoreEntry(entry));
        assert_eq!(undo.duration, Duration::from_secs(6));
        assert!(undo.undo.is_some());
    }
}
