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
    pub surface_alt: Color32,
    pub bubble: Color32,
    pub input: Color32,
    pub input_border: Color32,
    pub card_radius: f32,
    pub control_radius: f32,
}

impl Default for Palette {
    fn default() -> Self {
        Self {
            bg: hex("#15101D"),
            surface: hex("#221A30"),
            surface_hover: hex("#2E2247"),
            border: hex("#33284A"),
            text: hex("#F3E9FF"),
            text_dim: hex("#BBA8D8"),
            accent: hex("#A78BFA"),
            accent2: hex("#F472B6"),
            success: hex("#4ADE80"),
            warn: hex("#FBBF24"),
            danger: hex("#FF8A80"),
            gold: hex("#FACC15"),
            surface_alt: hex("#2A1F40"),
            bubble: hex("#3B2C5C"),
            input: hex("#1A1325"),
            input_border: hex("#3A2D52"),
            card_radius: RADIUS_CARD,
            control_radius: RADIUS_CONTROL,
        }
    }
}

impl Palette {
    // Neutrals follow the accent: delta from the default accent, so the default palette is unchanged.
    pub fn with_accent(mut self, accent: Color32) -> Self {
        let base = hex("#A78BFA");
        let delta = [
            i32::from(accent.r()) - i32::from(base.r()),
            i32::from(accent.g()) - i32::from(base.g()),
            i32::from(accent.b()) - i32::from(base.b()),
        ];
        self.bg = shifted(self.bg, delta, 0.20);
        self.surface = shifted(self.surface, delta, 0.22);
        self.surface_hover = shifted(self.surface_hover, delta, 0.25);
        self.border = shifted(self.border, delta, 0.28);
        self.text_dim = shifted(self.text_dim, delta, 0.12);
        self.surface_alt = shifted(self.surface_alt, delta, 0.22);
        self.bubble = shifted(self.bubble, delta, 0.30);
        self.input = shifted(self.input, delta, 0.18);
        self.input_border = shifted(self.input_border, delta, 0.28);
        self.accent = accent;
        self.accent2 = hue_rotate(accent, 72.0);
        self
    }

    pub fn with_card_radius(mut self, card_radius: f32) -> Self {
        self.card_radius = card_radius;
        self.control_radius = card_radius * (RADIUS_CONTROL / RADIUS_CARD);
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

fn shifted(base: Color32, delta: [i32; 3], k: f32) -> Color32 {
    let ch = |v: u8, d: i32| ((i32::from(v) + (d as f32 * k).round() as i32).clamp(0, 255)) as u8;
    Color32::from_rgb(
        ch(base.r(), delta[0]),
        ch(base.g(), delta[1]),
        ch(base.b(), delta[2]),
    )
}

fn rgb_to_hsl(c: Color32) -> (f32, f32, f32) {
    let r = f32::from(c.r()) / 255.0;
    let g = f32::from(c.g()) / 255.0;
    let b = f32::from(c.b()) / 255.0;
    let max = r.max(g).max(b);
    let min = r.min(g).min(b);
    let d = max - min;
    let l = (max + min) / 2.0;
    let s = if d == 0.0 {
        0.0
    } else if l < 0.5 {
        d / (max + min)
    } else {
        d / (2.0 - max - min)
    };
    let h = if d == 0.0 {
        0.0
    } else if max == r {
        60.0 * ((g - b) / d % 6.0)
    } else if max == g {
        60.0 * ((b - r) / d + 2.0)
    } else {
        60.0 * ((r - g) / d + 4.0)
    };
    (if h < 0.0 { h + 360.0 } else { h }, s, l)
}

fn hsl_to_rgb(h: f32, s: f32, l: f32) -> Color32 {
    let c = (1.0 - (2.0 * l - 1.0).abs()) * s;
    let x = c * (1.0 - ((h / 60.0) % 2.0 - 1.0).abs());
    let m = l - c / 2.0;
    let (r, g, b) = if h < 60.0 {
        (c, x, 0.0)
    } else if h < 120.0 {
        (x, c, 0.0)
    } else if h < 180.0 {
        (0.0, c, x)
    } else if h < 240.0 {
        (0.0, x, c)
    } else if h < 300.0 {
        (x, 0.0, c)
    } else {
        (c, 0.0, x)
    };
    let ch = |v: f32| ((v + m).clamp(0.0, 1.0) * 255.0).round() as u8;
    Color32::from_rgb(ch(r), ch(g), ch(b))
}

// Vivid secondary colour at a fixed hue offset, kept in a readable lightness band.
fn hue_rotate(c: Color32, degrees: f32) -> Color32 {
    let (h, s, l) = rgb_to_hsl(c);
    hsl_to_rgb(
        (h + degrees).rem_euclid(360.0),
        s.clamp(0.55, 0.85),
        l.clamp(0.55, 0.72),
    )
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

pub const RADIUS_CARD: f32 = 28.0;
pub const RADIUS_CONTROL: f32 = 16.0;

pub fn card_rounding(pal: &Palette) -> CornerRadius {
    CornerRadius::same(pal.card_radius as u8)
}

pub fn control_rounding(pal: &Palette) -> CornerRadius {
    CornerRadius::same(pal.control_radius as u8)
}

static TEXT_SCALE: std::sync::atomic::AtomicU32 =
    std::sync::atomic::AtomicU32::new(1.0_f32.to_bits());

pub fn set_text_scale(scale: f32) {
    TEXT_SCALE.store(
        scale.clamp(0.85, 1.3).to_bits(),
        std::sync::atomic::Ordering::Relaxed,
    );
}

pub fn text_scale() -> f32 {
    f32::from_bits(TEXT_SCALE.load(std::sync::atomic::Ordering::Relaxed))
}

fn scaled(base: f32, scale: f32) -> f32 {
    base * scale
}

/// Hard-coded font size scaled by the configured text size (`apply_theme` sets it).
pub fn fs(base: f32) -> f32 {
    scaled(base, text_scale())
}

pub fn pill_rounding() -> CornerRadius {
    CornerRadius::same(255)
}

pub fn card_frame(pal: &Palette, ui: &mut egui::Ui, add: impl FnOnce(&mut egui::Ui)) {
    egui::Frame::group(ui.style())
        .fill(pal.surface)
        .stroke(Stroke::new(1.0_f32, pal.border))
        .corner_radius(card_rounding(pal))
        .inner_margin(egui::Margin::same(18))
        .show(ui, add);
}

pub fn section_card(
    pal: &Palette,
    ui: &mut egui::Ui,
    title: &str,
    add: impl FnOnce(&mut egui::Ui),
) {
    card_frame(pal, ui, |ui| {
        ui.set_width(ui.available_width());
        ui.label(heavy(title).size(fs(17.0)).color(pal.text));
        ui.add_space(8.0);
        add(ui);
    });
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

pub fn style(pal: &Palette, text_scale: f32, spacing_scale: f32) -> egui::Style {
    let mut st = egui::Style::default();

    st.visuals.dark_mode = true;
    st.visuals.override_text_color = Some(pal.text);
    st.visuals.widgets.noninteractive.bg_fill = pal.surface;
    st.visuals.widgets.noninteractive.weak_bg_fill = pal.surface;
    st.visuals.widgets.noninteractive.bg_stroke = Stroke::new(1.0_f32, pal.border);
    st.visuals.widgets.inactive.bg_fill = pal.surface_hover;
    st.visuals.widgets.inactive.weak_bg_fill = pal.surface_alt;
    st.visuals.widgets.inactive.bg_stroke = Stroke::new(1.0_f32, pal.input_border);
    st.visuals.widgets.hovered.bg_fill = brighten(pal.surface_hover, 0.08);
    st.visuals.widgets.hovered.weak_bg_fill = pal.surface_hover;
    st.visuals.widgets.hovered.bg_stroke = Stroke::new(1.0_f32, pal.accent);
    st.visuals.widgets.active.bg_fill = darken(pal.surface_hover, 0.12);
    st.visuals.widgets.active.weak_bg_fill = pal.surface_hover;
    st.visuals.widgets.open.bg_fill = pal.surface_hover;

    let ctrl = control_rounding(pal);
    st.visuals.widgets.noninteractive.corner_radius = ctrl;
    st.visuals.widgets.inactive.corner_radius = ctrl;
    st.visuals.widgets.hovered.corner_radius = ctrl;
    st.visuals.widgets.active.corner_radius = ctrl;
    st.visuals.widgets.open.corner_radius = ctrl;
    st.visuals.window_corner_radius = CornerRadius::same((pal.card_radius * 0.85) as u8);
    st.visuals.menu_corner_radius = CornerRadius::same(pal.control_radius as u8);

    st.visuals.selection.bg_fill =
        Color32::from_rgba_unmultiplied(pal.accent.r(), pal.accent.g(), pal.accent.b(), 60);
    st.visuals.selection.stroke = Stroke::new(1.0_f32, pal.accent);
    st.visuals.hyperlink_color = pal.accent;
    st.visuals.widgets.hovered.fg_stroke.color = pal.accent2;
    st.visuals.faint_bg_color = pal.bg;
    st.visuals.extreme_bg_color = pal.input;
    st.visuals.error_fg_color = pal.danger;
    st.visuals.warn_fg_color = pal.warn;
    st.visuals.window_fill = pal.surface;
    st.visuals.panel_fill = pal.bg;
    st.visuals.window_stroke = Stroke::new(1.0_f32, pal.border);

    st.spacing.item_spacing = egui::vec2(8.0, 8.0) * spacing_scale;
    st.spacing.button_padding = egui::vec2(14.0, 7.0) * spacing_scale;
    st.spacing.interact_size = egui::vec2(28.0, 28.0) * spacing_scale;
    st.spacing.window_margin = egui::Margin::same(16);

    st.text_styles = [
        (
            TextStyle::Heading,
            egui::FontId::new(24.0 * text_scale, bold_family()),
        ),
        (
            TextStyle::Body,
            egui::FontId::new(14.0 * text_scale, egui::FontFamily::Proportional),
        ),
        (
            TextStyle::Button,
            egui::FontId::new(14.0 * text_scale, bold_family()),
        ),
        (
            TextStyle::Small,
            egui::FontId::new(12.0 * text_scale, egui::FontFamily::Proportional),
        ),
        (
            TextStyle::Monospace,
            egui::FontId::new(13.0 * text_scale, egui::FontFamily::Monospace),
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

/// Same colour at a given alpha (for tinted tiles and pills on dark surfaces).
pub fn tint(c: Color32, alpha: u8) -> Color32 {
    Color32::from_rgba_unmultiplied(c.r(), c.g(), c.b(), alpha)
}

/// `fg` composited over opaque `bg`, as one opaque colour.
pub fn blend_over(fg: Color32, bg: Color32) -> Color32 {
    if fg.a() == 255 {
        return fg;
    }
    let [r, g, b, a] = fg.to_srgba_unmultiplied();
    let t = f32::from(a) / 255.0;
    let mix = |f: u8, b: u8| (f32::from(f) * t + f32::from(b) * (1.0 - t)).round() as u8;
    Color32::from_rgb(mix(r, bg.r()), mix(g, bg.g()), mix(b, bg.b()))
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

// Nunito, Google Fonts, SIL OFL 1.1. DejaVu Sans is a glyph fallback for symbols
// (▤ ▥ ▷ …) that Nunito and egui's built-in fonts lack.
pub const NUNITO_FILES: &[(&str, &[u8])] = &[
    (
        "Nunito-Regular",
        include_bytes!("../assets/fonts/Nunito-Regular.ttf"),
    ),
    (
        "Nunito-SemiBold",
        include_bytes!("../assets/fonts/Nunito-SemiBold.ttf"),
    ),
    (
        "Nunito-Bold",
        include_bytes!("../assets/fonts/Nunito-Bold.ttf"),
    ),
    (
        "Nunito-ExtraBold",
        include_bytes!("../assets/fonts/Nunito-ExtraBold.ttf"),
    ),
];

const SYMBOLS: (&str, &[u8]) = (
    "DejaVuSans",
    include_bytes!("../assets/fonts/DejaVuSans.ttf"),
);

pub const BOLD_FAMILY: &str = "Nunito Bold";
pub const HEAVY_FAMILY: &str = "Nunito ExtraBold";

static FONTS_READY: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Called once from main after `ctx.set_fonts`; until then (and in tests with a
/// default context) the named families don't exist and egui would panic on them.
pub fn mark_fonts_ready() {
    FONTS_READY.store(true, std::sync::atomic::Ordering::Relaxed);
}

fn family(name: &str) -> egui::FontFamily {
    if FONTS_READY.load(std::sync::atomic::Ordering::Relaxed) {
        egui::FontFamily::Name(name.into())
    } else {
        egui::FontFamily::Proportional
    }
}

pub fn bold_family() -> egui::FontFamily {
    family(BOLD_FAMILY)
}

pub fn bold(text: impl Into<String>) -> egui::RichText {
    egui::RichText::new(text).family(bold_family())
}

pub fn heavy(text: impl Into<String>) -> egui::RichText {
    egui::RichText::new(text).family(family(HEAVY_FAMILY))
}

pub fn load_fonts() -> Fonts {
    let mut defs = egui::FontDefinitions::default();
    let mut any = false;
    for (name, bytes) in NUNITO_FILES.iter().chain(std::iter::once(&SYMBOLS)) {
        if bytes.is_empty() {
            continue;
        }
        let data = egui::FontData::from_static(bytes);
        defs.font_data
            .insert((*name).to_string(), std::sync::Arc::new(data));
        any |= *name != SYMBOLS.0;
    }
    let base = defs
        .families
        .get(&egui::FontFamily::Proportional)
        .cloned()
        .unwrap_or_default();
    for (family, face) in [
        (BOLD_FAMILY, "Nunito-Bold"),
        (HEAVY_FAMILY, "Nunito-ExtraBold"),
    ] {
        let mut list = base.clone();
        if defs.font_data.contains_key(face) {
            list.insert(0, face.to_string());
        }
        defs.families
            .insert(egui::FontFamily::Name(family.into()), list);
    }
    let prop = defs
        .families
        .entry(egui::FontFamily::Proportional)
        .or_default();
    if any {
        prop.insert(0, "Nunito-Regular".to_string());
    }
    if defs.font_data.contains_key(SYMBOLS.0) {
        for fam in [
            egui::FontFamily::Proportional,
            egui::FontFamily::Name(BOLD_FAMILY.into()),
            egui::FontFamily::Name(HEAVY_FAMILY.into()),
        ] {
            defs.families
                .entry(fam)
                .or_default()
                .push(SYMBOLS.0.to_string());
        }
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
    fn bold_families_always_registered() {
        let defs = load_fonts().ui;
        for name in [BOLD_FAMILY, HEAVY_FAMILY] {
            assert!(defs
                .families
                .contains_key(&egui::FontFamily::Name(name.into())));
        }
    }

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
    fn blend_over_composites_alpha() {
        assert_eq!(blend_over(Color32::RED, Color32::BLUE), Color32::RED);
        assert_eq!(
            blend_over(Color32::TRANSPARENT, Color32::BLUE),
            Color32::BLUE
        );
        let mid = blend_over(tint(Color32::WHITE, 128), Color32::BLACK);
        assert_eq!(mid, Color32::from_rgb(128, 128, 128));
    }

    #[test]
    fn accent_tints_neutrals_and_keeps_semantics() {
        let d = Palette::default();
        let same = Palette::default().with_accent(hex("#A78BFA"));
        assert_eq!(same.bg, d.bg);
        assert_eq!(same.surface, d.surface);
        assert_eq!(same.border, d.border);
        assert_eq!(same.input, d.input);

        let red = Palette::default().with_accent(hex("#F87171"));
        assert_eq!(red.accent, hex("#F87171"));
        assert!(red.bg.r() > d.bg.r(), "bg follows accent hue: {red:?}");
        assert!(red.bg.g() < d.bg.g());
        assert!(red.border.r() > d.border.r());
        assert!(red.bubble.r() > d.bubble.r());
        assert_eq!(red.text, d.text);
        assert_eq!(red.success, d.success);
        assert_eq!(red.danger, d.danger);

        let cyan = Palette::default().with_accent(hex("#38BDF8"));
        assert!(cyan.bg.g() > d.bg.g(), "bg follows accent hue: {cyan:?}");
        assert!(cyan.bg.b() >= d.bg.b());

        assert_ne!(red.accent2, red.accent);
        assert!(same.accent2.r() > 180 && same.accent2.b() > 120, "{same:?}");
    }

    #[test]
    fn hue_rotation_moves_dominant_channel() {
        let green = hue_rotate(Color32::RED, 120.0);
        assert!(green.g() > green.r() && green.g() > green.b(), "{green:?}");
        let blue = hue_rotate(Color32::RED, 240.0);
        assert!(blue.b() > blue.r() && blue.b() > blue.g(), "{blue:?}");
    }

    #[test]
    fn radii_default_and_scale_together() {
        let p = Palette::default();
        assert_eq!(p.card_radius, 28.0);
        assert_eq!(p.control_radius, 16.0);
        assert_eq!(card_rounding(&p), CornerRadius::same(28));
        assert_eq!(control_rounding(&p), CornerRadius::same(16));
        let p = Palette::default().with_card_radius(14.0);
        assert_eq!(p.card_radius, 14.0);
        assert_eq!(p.control_radius, 8.0);
        assert_eq!(card_rounding(&p), CornerRadius::same(14));
        assert_eq!(control_rounding(&p), CornerRadius::same(8));
    }

    #[test]
    fn scaled_multiplies_base_size() {
        assert_eq!(scaled(17.0, 1.0), 17.0);
        assert!((scaled(17.0, 1.3) - 22.1).abs() < 1e-4);
        assert!((scaled(13.0, 0.85) - 11.05).abs() < 1e-4);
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
