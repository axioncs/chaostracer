use egui::{Color32, CornerRadius, Stroke, TextStyle};

#[derive(Debug, Clone, Copy)]
pub struct Palette {
    pub bg: Color32,
    pub surface: Color32,
    pub surface_hover: Color32,
    pub border: Color32,
    pub text: Color32,
    pub text_dim: Color32,
    pub accent: Color32,
    pub accent2: Color32,
    pub success: Color32,
    pub warn: Color32,
    pub danger: Color32,
    pub gold: Color32,
}

impl Default for Palette {
    fn default() -> Self {
        Self {
            bg: hex("#0F1020"),
            surface: hex("#181A2E"),
            surface_hover: hex("#21243F"),
            border: hex("#2A2E52"),
            text: hex("#E8E9F5"),
            text_dim: hex("#8A8FB5"),
            accent: hex("#A78BFA"),
            accent2: hex("#F472B6"),
            success: hex("#4ADE80"),
            warn: hex("#FBBF24"),
            danger: hex("#F87171"),
            gold: hex("#FACC15"),
        }
    }
}

impl Palette {
    pub fn with_accent(mut self, accent: Color32) -> Self {
        self.accent = accent;
        self
    }

    pub fn score_color(&self, score: f64) -> Color32 {
        if score < 30.0 {
            self.danger
        } else if score < 60.0 {
            self.warn
        } else if score < 90.0 {
            self.success
        } else {
            self.gold
        }
    }
}

pub fn is_valid_hex(s: &str) -> bool {
    let Some(t) = s.strip_prefix('#') else {
        return false;
    };
    if !t.is_ascii() {
        return false;
    }
    matches!(t.len(), 3 | 6) && t.bytes().all(|b| b.is_ascii_hexdigit())
}

pub fn hex(s: &str) -> Color32 {
    let t = s.trim().strip_prefix('#').unwrap_or(s.trim());
    if !t.is_ascii() {
        return Color32::MAGENTA;
    }
    let expand = |c: char| c.to_digit(16);
    match t.len() {
        6 => {
            let r = u8::from_str_radix(&t[0..2], 16).unwrap_or(255);
            let g = u8::from_str_radix(&t[2..4], 16).unwrap_or(0);
            let b = u8::from_str_radix(&t[4..6], 16).unwrap_or(255);
            Color32::from_rgb(r, g, b)
        }
        3 => {
            let r = expand(t.chars().next().unwrap_or('f')).unwrap_or(15) * 17;
            let g = expand(t.chars().nth(1).unwrap_or('0')).unwrap_or(0) * 17;
            let b = expand(t.chars().nth(2).unwrap_or('f')).unwrap_or(15) * 17;
            Color32::from_rgb(r as u8, g as u8, b as u8)
        }
        _ => Color32::MAGENTA,
    }
}

pub fn color_to_hex(c: Color32) -> String {
    format!("#{:02X}{:02X}{:02X}", c.r(), c.g(), c.b())
}

pub const RADIUS_CARD: f32 = 12.0;
pub const RADIUS_CONTROL: f32 = 8.0;

pub fn card_rounding() -> CornerRadius {
    CornerRadius::same(RADIUS_CARD as u8)
}

pub fn control_rounding() -> CornerRadius {
    CornerRadius::same(RADIUS_CONTROL as u8)
}

pub fn card_frame(pal: &Palette, ui: &mut egui::Ui, add: impl FnOnce(&mut egui::Ui)) {
    egui::Frame::group(ui.style())
        .fill(pal.surface)
        .stroke(Stroke::new(1.0_f32, pal.border))
        .corner_radius(card_rounding())
        .inner_margin(egui::Margin::same(12))
        .show(ui, add);
}

pub fn shadow(ui: &mut egui::Ui, rect: egui::Rect, radius: f32, strength: f32) {
    let painter = ui.painter();
    const LAYERS: [(f32, u8); 4] = [(6.0, 8), (4.0, 12), (2.0, 18), (0.0, 26)];
    for (spread, alpha) in LAYERS {
        let a = (alpha as f32 * strength).clamp(0.0, 255.0) as u8;
        let r = rect.expand(spread);
        painter.rect_filled(
            r,
            CornerRadius::same((radius + spread) as u8),
            Color32::from_black_alpha(a),
        );
    }
}

pub fn style(pal: &Palette, scale: f32) -> egui::Style {
    let mut st = egui::Style::default();

    st.visuals.dark_mode = true;
    st.visuals.override_text_color = Some(pal.text);
    st.visuals.widgets.noninteractive.bg_fill = pal.surface;
    st.visuals.widgets.noninteractive.weak_bg_fill = pal.surface;
    st.visuals.widgets.inactive.bg_fill = pal.surface_hover;
    st.visuals.widgets.inactive.weak_bg_fill = pal.surface;
    st.visuals.widgets.hovered.bg_fill = brighten(pal.surface_hover, 0.08);
    st.visuals.widgets.hovered.weak_bg_fill = pal.surface_hover;
    st.visuals.widgets.active.bg_fill = darken(pal.surface_hover, 0.12);
    st.visuals.widgets.active.weak_bg_fill = pal.surface_hover;
    st.visuals.widgets.open.bg_fill = pal.surface_hover;

    st.visuals.selection.bg_fill =
        Color32::from_rgba_unmultiplied(pal.accent.r(), pal.accent.g(), pal.accent.b(), 60);
    st.visuals.selection.stroke = Stroke::new(1.0_f32, pal.accent);
    st.visuals.hyperlink_color = pal.accent;
    st.visuals.widgets.hovered.fg_stroke.color = pal.accent2;
    st.visuals.faint_bg_color = pal.bg;
    st.visuals.extreme_bg_color = pal.bg;
    st.visuals.error_fg_color = pal.danger;
    st.visuals.warn_fg_color = pal.warn;
    st.visuals.window_fill = pal.surface;
    st.visuals.panel_fill = pal.bg;
    st.visuals.window_stroke = Stroke::new(1.0_f32, pal.border);

    st.spacing.item_spacing = egui::vec2(8.0, 8.0) * scale;
    st.spacing.button_padding = egui::vec2(10.0, 6.0) * scale;
    st.spacing.interact_size = egui::vec2(28.0, 24.0) * scale;
    st.spacing.window_margin = egui::Margin::same(12);

    st.text_styles = [
        (
            TextStyle::Heading,
            egui::FontId::new(22.0 * scale, egui::FontFamily::Proportional),
        ),
        (
            TextStyle::Body,
            egui::FontId::new(14.0 * scale, egui::FontFamily::Proportional),
        ),
        (
            TextStyle::Button,
            egui::FontId::new(14.0 * scale, egui::FontFamily::Proportional),
        ),
        (
            TextStyle::Small,
            egui::FontId::new(12.0 * scale, egui::FontFamily::Proportional),
        ),
        (
            TextStyle::Monospace,
            egui::FontId::new(13.0 * scale, egui::FontFamily::Monospace),
        ),
    ]
    .into_iter()
    .collect();

    st
}

pub fn brighten(c: Color32, t: f32) -> Color32 {
    mix(c, Color32::WHITE, t)
}

pub fn darken(c: Color32, t: f32) -> Color32 {
    mix(c, Color32::BLACK, t)
}

fn mix(a: Color32, b: Color32, t: f32) -> Color32 {
    let t = t.clamp(0.0, 1.0);
    let lerp = |x: u8, y: u8| {
        (x as f32 + (y as f32 - x as f32) * t)
            .round()
            .clamp(0.0, 255.0) as u8
    };
    Color32::from_rgb(lerp(a.r(), b.r()), lerp(a.g(), b.g()), lerp(a.b(), b.b()))
}

pub fn readable_on(bg: Color32) -> Color32 {
    let l = 0.299 * f32::from(bg.r()) + 0.587 * f32::from(bg.g()) + 0.114 * f32::from(bg.b());
    if l > 150.0 {
        Color32::from_rgb(24, 26, 40)
    } else {
        Color32::from_rgb(240, 240, 250)
    }
}

pub struct Fonts {
    pub ui: egui::FontDefinitions,
    pub embedded_nunito: bool,
}

// Nunito, Google Fonts, SIL OFL 1.1 (fonts.googleapis.com css2 v32).
pub const NUNITO_FILES: &[(&str, &[u8])] = &[
    (
        "Nunito-Regular",
        include_bytes!("../assets/fonts/Nunito-Regular.ttf"),
    ),
    (
        "Nunito-SemiBold",
        include_bytes!("../assets/fonts/Nunito-SemiBold.ttf"),
    ),
];

pub fn load_fonts() -> Fonts {
    let mut defs = egui::FontDefinitions::default();
    let mut any = false;
    for (name, bytes) in NUNITO_FILES {
        if bytes.is_empty() {
            continue;
        }
        {
            let data = egui::FontData::from_static(bytes);
            defs.font_data
                .insert((*name).to_string(), std::sync::Arc::new(data));
            any = true;
        }
    }
    if any {
        defs.families
            .entry(egui::FontFamily::Proportional)
            .or_default()
            .insert(0, "Nunito-Regular".to_string());
        defs.families
            .entry(egui::FontFamily::Name("Nunito SemiBold".into()))
            .or_default()
            .insert(0, "Nunito-SemiBold".to_string());
    }
    Fonts {
        ui: defs,
        embedded_nunito: any,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hex_parses_6_and_3_digit() {
        assert_eq!(hex("#0F1020"), Color32::from_rgb(0x0F, 0x10, 0x20));
        assert_eq!(hex("0F1020"), Color32::from_rgb(0x0F, 0x10, 0x20));
        assert_eq!(hex("#FFF"), Color32::from_rgb(0xFF, 0xFF, 0xFF));
        assert_eq!(hex("#000"), Color32::from_rgb(0, 0, 0));
    }

    #[test]
    fn hex_never_panics_on_multibyte_input() {
        assert_eq!(hex("ééé"), Color32::MAGENTA);
        assert_eq!(hex("#tttttt"), Color32::MAGENTA);
        assert!(is_valid_hex("#A78BFA"));
        assert!(is_valid_hex("#abc"));
        assert!(!is_valid_hex("A78BFA"));
        assert!(!is_valid_hex("#12345"));
        assert!(!is_valid_hex("#ééé"));
    }

    #[test]
    fn hex_bad_input_is_magenta() {
        assert_eq!(hex("not-a-color"), Color32::MAGENTA);
    }

    #[test]
    fn color_hex_round_trip() {
        for s in ["#A78BFA", "#4ADE80", "#000000", "#FFFFFF"] {
            assert_eq!(color_to_hex(hex(s)).to_lowercase(), s.to_lowercase());
        }
    }

    #[test]
    fn score_color_bands() {
        let p = Palette::default();
        assert_eq!(p.score_color(0.0), p.danger);
        assert_eq!(p.score_color(29.9), p.danger);
        assert_eq!(p.score_color(30.0), p.warn);
        assert_eq!(p.score_color(59.9), p.warn);
        assert_eq!(p.score_color(60.0), p.success);
        assert_eq!(p.score_color(89.9), p.success);
        assert_eq!(p.score_color(90.0), p.gold);
        assert_eq!(p.score_color(100.0), p.gold);
    }

    #[test]
    fn accent_override_leaves_rest() {
        let p = Palette::default().with_accent(Color32::RED);
        assert_eq!(p.accent, Color32::RED);
        assert_eq!(p.bg, hex("#0F1020"));
    }

    #[test]
    fn darken_and_brighten_are_monotone() {
        let c = Color32::from_rgb(100, 100, 100);
        assert!(darken(c, 0.5).r() < c.r());
        assert!(brighten(c, 0.5).r() > c.r());
        assert_eq!(darken(c, 0.0), c);
        assert_eq!(brighten(c, 0.0), c);
        assert_eq!(darken(c, 1.0), Color32::BLACK);
        assert_eq!(brighten(c, 1.0), Color32::WHITE);
    }

    #[test]
    fn readable_on_picks_contrast() {
        assert_eq!(readable_on(Color32::WHITE), Color32::from_rgb(24, 26, 40));
        assert_eq!(
            readable_on(Color32::BLACK),
            Color32::from_rgb(240, 240, 250)
        );
    }
}
