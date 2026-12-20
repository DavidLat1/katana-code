//! Theme: Claude-aehnliche warme Farben, Fonts (Segoe UI / Georgia / Consolas), Hilfs-Widgets.
use egui::{Color32, CornerRadius, FontData, FontDefinitions, FontFamily, FontId, Margin, Stroke, TextStyle};
use std::sync::Arc;

#[derive(Clone, Copy, Debug)]
pub struct Palette {
    pub bg: Color32,
    pub sidebar: Color32,
    pub card: Color32,
    pub card_hover: Color32,
    pub input_bg: Color32,
    pub border: Color32,
    pub text: Color32,
    pub dim: Color32,
    pub accent: Color32,
    pub accent_hover: Color32,
    pub accent_text: Color32,
    pub code_bg: Color32,
    pub user_bg: Color32,
    pub green: Color32,
    pub red: Color32,
    pub green_bg: Color32,
    pub red_bg: Color32,
    pub yellow: Color32,
}

const fn c(r: u8, g: u8, b: u8) -> Color32 { Color32::from_rgb(r, g, b) }

pub const DARK: Palette = Palette {
    bg: c(0x26, 0x26, 0x24),
    sidebar: c(0x1F, 0x1E, 0x1D),
    card: c(0x30, 0x30, 0x2E),
    card_hover: c(0x3A, 0x39, 0x37),
    input_bg: c(0x30, 0x30, 0x2E),
    border: c(0x44, 0x43, 0x40),
    text: c(0xEC, 0xEB, 0xE4),
    dim: c(0x9C, 0x9A, 0x92),
    accent: c(0xD9, 0x77, 0x57),
    accent_hover: c(0xE5, 0x89, 0x6A),
    accent_text: c(0xFF, 0xFF, 0xFF),
    code_bg: c(0x1B, 0x1A, 0x19),
    user_bg: c(0x3A, 0x39, 0x36),
    green: c(0x7F, 0xC8, 0x8A),
    red: c(0xE5, 0x6B, 0x6B),
    green_bg: c(0x24, 0x3A, 0x2A),
    red_bg: c(0x44, 0x26, 0x26),
    yellow: c(0xE6, 0xB4, 0x5A),
};

pub const LIGHT: Palette = Palette {
    bg: c(0xFA, 0xF9, 0xF5),
    sidebar: c(0xF0, 0xEE, 0xE6),
    card: c(0xFF, 0xFF, 0xFF),
    card_hover: c(0xF5, 0xF3, 0xEC),
    input_bg: c(0xFF, 0xFF, 0xFF),
    border: c(0xE0, 0xDD, 0xD2),
    text: c(0x29, 0x28, 0x24),
    dim: c(0x7A, 0x77, 0x6E),
    accent: c(0xC9, 0x64, 0x42),
    accent_hover: c(0xD9, 0x77, 0x57),
    accent_text: c(0xFF, 0xFF, 0xFF),
    code_bg: c(0xF0, 0xEE, 0xE6),
    user_bg: c(0xEE, 0xEB, 0xE0),
    green: c(0x2E, 0x8B, 0x4A),
    red: c(0xC0, 0x39, 0x39),
    green_bg: c(0xE1, 0xF2, 0xE4),
    red_bg: c(0xF8, 0xE1, 0xE0),
    yellow: c(0xB3, 0x7A, 0x14),
};

/// Palette passend zum aktuellen Visuals-Modus (keine Allokation).
pub fn pal(ctx_dark: bool) -> &'static Palette {
    if ctx_dark { &DARK } else { &LIGHT }
}
pub fn pal_ui(ui: &egui::Ui) -> &'static Palette { pal(ui.visuals().dark_mode) }

pub fn serif() -> FontFamily { FontFamily::Name("Serif".into()) }

pub fn bold() -> FontFamily { FontFamily::Name("Bold".into()) }
/// Kursiv (Segoe UI Italic).
pub fn italic() -> FontFamily { FontFamily::Name("Italic".into()) }
/// Halbfett-kursiv.
pub fn bold_italic() -> FontFamily { FontFamily::Name("BoldItalic".into()) }

/// CJK-Schriften (rund 33 MB) erst laden, wenn solcher Text wirklich auftaucht.
static CJK_WANTED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
static CJK_LOADED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

fn is_cjk(c: char) -> bool {
    matches!(c as u32, 0x1100..=0x11FF | 0x3000..=0x30FF | 0x3400..=0x4DBF | 0x4E00..=0x9FFF | 0xAC00..=0xD7AF | 0xF900..=0xFAFF | 0xFF00..=0xFFEF)
}

/// Text ansehen, der gleich angezeigt wird: enthält er CJK-Zeichen, werden die Schriften nachgeladen.
pub fn note_text(s: &str) {
    use std::sync::atomic::Ordering::Relaxed;
    if !CJK_WANTED.load(Relaxed) && s.chars().any(is_cjk) { CJK_WANTED.store(true, Relaxed); }
}

/// Einmal pro Frame: fehlende CJK-Schriften nachladen, wenn sie gebraucht werden.
pub fn ensure_fonts(ctx: &egui::Context) {
    use std::sync::atomic::Ordering::Relaxed;
    if CJK_WANTED.load(Relaxed) && !CJK_LOADED.swap(true, Relaxed) { load_fonts(ctx); ctx.request_repaint(); }
}

fn load_fonts(ctx: &egui::Context) {
    let mut fonts = FontDefinitions::default();
    let dir = std::path::Path::new("C:\\Windows\\Fonts");
    let mut add = |key: &str, file: &str| -> bool {
        match std::fs::read(dir.join(file)) {
            Ok(bytes) => {
                fonts.font_data.insert(key.to_owned(), Arc::new(FontData::from_owned(bytes)));
                true
            }
            Err(_) => false,
        }
    };
    let sans = add("segoe", "segoeui.ttf");
    let serif_ok = add("georgia", "georgia.ttf");
    let mono = add("consolas", "consola.ttf");
    let emoji = add("segoeemoji", "seguiemj.ttf");
    let bold_ok = add("segoebold", "segoeuib.ttf");
    // Halbfett wirkt ruhiger als Fett (wie in der Claude-App); echte Kursivschnitte statt schräggestellter Schrift
    let semi_ok = add("segoesemi", "seguisb.ttf");
    let italic_ok = add("segoeitalic", "segoeuii.ttf");
    let semi_italic_ok = add("segoesemiitalic", "seguisbi.ttf");
    let sym = add("segoesym", "seguisym.ttf");
    // CJK als letzter Fallback, damit chinesische, japanische und koreanische Zeichen nicht als Kästchen erscheinen
    let want_cjk = CJK_WANTED.load(std::sync::atomic::Ordering::Relaxed);
    let cjk = want_cjk && add("cjk", "msyh.ttc");
    let korean = want_cjk && add("korean", "malgun.ttf");
    let tail: Vec<&str> = [("cjk", cjk), ("korean", korean)].into_iter().filter(|x| x.1).map(|x| x.0).collect();
    if sans {
        fonts.families.entry(FontFamily::Proportional).or_default().insert(0, "segoe".into());
    }
    if mono {
        fonts.families.entry(FontFamily::Monospace).or_default().insert(0, "consolas".into());
    }
    if sym {
        fonts.families.entry(FontFamily::Proportional).or_default().push("segoesym".into());
        fonts.families.entry(FontFamily::Monospace).or_default().push("segoesym".into());
    }
    if emoji {
        fonts.families.entry(FontFamily::Proportional).or_default().push("segoeemoji".into());
        fonts.families.entry(FontFamily::Monospace).or_default().push("segoeemoji".into());
    }
    for k in &tail {
        fonts.families.entry(FontFamily::Proportional).or_default().push((*k).into());
        fonts.families.entry(FontFamily::Monospace).or_default().push((*k).into());
    }
    let mut fam = |name: FontFamily, keys: &[(&str, bool)]| {
        let mut v: Vec<String> = keys.iter().filter(|(_, ok)| *ok).map(|(k, _)| k.to_string()).collect();
        if sans { v.push("segoe".into()); }
        if sym { v.push("segoesym".into()); }
        if emoji { v.push("segoeemoji".into()); }
        v.extend(tail.iter().map(|k| k.to_string()));
        fonts.families.insert(name, v);
    };
    fam(bold(), &[("segoesemi", semi_ok), ("segoebold", bold_ok)]);
    fam(italic(), &[("segoeitalic", italic_ok)]);
    fam(bold_italic(), &[("segoesemiitalic", semi_italic_ok), ("segoeitalic", italic_ok)]);
    let mut serif_list: Vec<String> = Vec::new();
    if serif_ok { serif_list.push("georgia".into()); }
    if let Some(p) = fonts.families.get(&FontFamily::Proportional) { serif_list.extend(p.iter().cloned()); }
    fonts.families.insert(serif(), serif_list);
    ctx.set_fonts(fonts);
}

/// Wendet Theme an. Billig: macht nur Arbeit, wenn sich (dark, font_size) geaendert haben.
pub fn apply(ctx: &egui::Context, dark: bool, font_size: f32) {
    let key = egui::Id::unique("kt_theme_applied");
    let sig = (dark, (font_size * 10.0) as i32);
    let prev: Option<(bool, i32)> = ctx.data(|d| d.get_temp(key));
    if prev == Some(sig) { return; }
    if prev.is_none() { load_fonts(ctx); }
    ctx.data_mut(|d| d.insert_temp(key, sig));

    let p = pal(dark);
    let mut style = (*ctx.global_style()).clone();
    style.text_styles.insert(TextStyle::Heading, FontId::new(font_size * 1.55, serif()));
    style.text_styles.insert(TextStyle::Body, FontId::new(font_size, FontFamily::Proportional));
    style.text_styles.insert(TextStyle::Button, FontId::new(font_size, FontFamily::Proportional));
    style.text_styles.insert(TextStyle::Small, FontId::new(font_size * 0.82, FontFamily::Proportional));
    style.text_styles.insert(TextStyle::Monospace, FontId::new(font_size * 0.92, FontFamily::Monospace));
    style.spacing.item_spacing = egui::vec2(8.0, 7.0);
    style.spacing.button_padding = egui::vec2(12.0, 6.0);
    style.spacing.interact_size.y = 28.0;
    style.spacing.window_margin = Margin::same(14);
    style.spacing.scroll.bar_width = 6.0;
    style.spacing.scroll.floating = true;
    style.spacing.menu_margin = Margin::same(6);
    style.spacing.combo_height = 320.0;

    let mut v = if dark { egui::Visuals::dark() } else { egui::Visuals::light() };
    v.panel_fill = p.bg;
    // Sharper text: no sub-pixel binning (it blurs glyphs), keep hinting on.
    v.text_options.subpixel_binning = false;
    v.text_options.font_hinting = true;
    v.window_fill = p.card;
    v.extreme_bg_color = p.input_bg;
    v.faint_bg_color = p.card;
    v.window_stroke = Stroke::new(1.0, p.border);
    v.window_corner_radius = CornerRadius::same(14);
    v.menu_corner_radius = CornerRadius::same(10);
    v.override_text_color = Some(p.text);
    v.hyperlink_color = p.accent;
    v.selection.bg_fill = p.accent.gamma_multiply(0.45);
    v.selection.stroke = Stroke::new(1.0, p.accent);
    let r = CornerRadius::same(8);
    for w in [&mut v.widgets.noninteractive, &mut v.widgets.inactive, &mut v.widgets.hovered, &mut v.widgets.active, &mut v.widgets.open] {
        w.corner_radius = r;
    }
    v.widgets.noninteractive.bg_stroke = Stroke::new(1.0, p.border);
    v.widgets.inactive.bg_fill = p.border; // slider rail, checkbox
    v.slider_trailing_fill = true;
    v.widgets.inactive.weak_bg_fill = p.card;
    v.widgets.inactive.bg_stroke = Stroke::new(1.0, p.border);
    v.widgets.hovered.bg_fill = p.card_hover;
    v.widgets.hovered.weak_bg_fill = p.card_hover;
    v.widgets.hovered.bg_stroke = Stroke::new(1.0, p.accent);
    v.widgets.active.bg_fill = p.card_hover;
    v.widgets.active.weak_bg_fill = p.card_hover;
    v.widgets.active.bg_stroke = Stroke::new(1.0, p.accent);
    v.widgets.open.bg_fill = p.card_hover;
    v.widgets.open.weak_bg_fill = p.card_hover;
    style.visuals = v;
    // Pin egui to our theme (otherwise it follows the OS theme and our style lands in the wrong slot).
    let th = if dark { egui::Theme::Dark } else { egui::Theme::Light };
    ctx.set_theme(th);
    ctx.set_style_of(th, style);
}

/// Primaerer (oranger) Button.
pub fn primary_button(ui: &mut egui::Ui, text: &str) -> egui::Response {
    let p = pal_ui(ui);
    ui.add(
        egui::Button::new(egui::RichText::new(text).color(p.accent_text).strong())
            .fill(p.accent)
            .stroke(Stroke::NONE)
            .corner_radius(CornerRadius::same(9)),
    )
}

/// Karten-Frame mit Rahmen und Rundung.
pub fn card_frame(p: &Palette) -> egui::Frame {
    egui::Frame::new()
        .fill(p.card)
        .stroke(Stroke::new(1.0, p.border))
        .corner_radius(CornerRadius::same(12))
        .inner_margin(Margin::same(12))
}

/// Snaps a coordinate to the physical pixel grid. Centered columns otherwise land on half pixels
/// (odd window widths) and text and lines get smeared.
pub fn snap(ui: &egui::Ui, v: f32) -> f32 {
    let ppp = ui.ctx().pixels_per_point();
    (v * ppp).round() / ppp
}

/// Space to add so that the next widget starts `pad` further right, on a whole pixel.
pub fn snapped_pad(ui: &egui::Ui, pad: f32) -> f32 {
    let x = ui.cursor().min.x;
    (snap(ui, x + pad) - x).max(0.0)
}
// change 001 - theme.rs: Paletten, Fonts, apply, Button-Helper
// change 002 - Schaerfere Schrift: kein Subpixel-Binning, Segoe UI Symbol als Fallback fuer Icons
// change 003 - Theme fest setzen statt dem System-Theme zu folgen - Akzentfarben greifen jetzt ueberall
// change 004 - Schiebereglerspur sichtbar und mit Akzentfarbe gefuellt
// change 005 - snap und snapped_pad - zentrierte Spalten auf ganze Pixel
// change 006 - Halbfett statt Fett, echte Kursivschnitte fuer den Chat
// change 007 - ungenutzten flat_button entfernt
// change 008 - CJK-Fallback: Microsoft YaHei und Malgun Gothic fuer asiatische Zeichen
// change 009 - CJK-Schriften erst bei Bedarf laden: note_text und ensure_fonts
