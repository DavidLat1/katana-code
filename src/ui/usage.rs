//! Nutzungslimits des Abos wie in der Claude-App: Ring, Balken, Popover, Warnbanner.
//! Datenquelle: `rate_limit_event` und `get_usage` der Claude CLI (keine Credentials).
use super::i18n::{self, t};
use super::theme::{pal_ui, Palette};
use crate::core::RateLimitInfo;
use egui::{vec2, Color32, RichText, Sense, Stroke};

/// Ab hier wird gewarnt (wie claude.ai: 80 %).
pub const WARN: f32 = 0.8;

fn now() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}

/// Anzeigename eines Limit-Typs.
pub fn kind_label(kind: &str) -> String {
    match kind {
        "five_hour" => t("5-Stunden-Limit", "5-hour limit").into(),
        "seven_day" => t("Wochenlimit", "Weekly limit").into(),
        "seven_day_opus" => t("Woche (Opus)", "Weekly (Opus)").into(),
        "seven_day_sonnet" => t("Woche (Sonnet)", "Weekly (Sonnet)").into(),
        "seven_day_oauth_apps" => t("Woche (Apps)", "Weekly (apps)").into(),
        "api_requests" => t("API-Anfragen", "API requests").into(),
        "api_tokens" => t("API-Tokens", "API tokens").into(),
        "overage" => t("Zusatznutzung", "Extra usage").into(),
        k => k.replace('_', " "),
    }
}

/// Kurzname für die Sidebar.
pub fn kind_short(kind: &str) -> String {
    match kind {
        "five_hour" => "5 h".into(),
        "seven_day" => t("Woche", "Week").into(),
        "seven_day_opus" => "Opus".into(),
        "seven_day_sonnet" => "Sonnet".into(),
        "api_requests" => "Req".into(),
        "api_tokens" => "Tok".into(),
        k => kind_label(k),
    }
}

fn order(kind: &str) -> u8 {
    match kind { "five_hour" => 0, "seven_day" => 1, "seven_day_opus" => 2, "seven_day_sonnet" => 3, "api_tokens" => 4, "api_requests" => 5, _ => 9 }
}

/// Auslastung mit Blick auf die Uhr: ist der Reset vorbei, ist das Limit wieder frei.
pub fn util(l: &RateLimitInfo) -> f32 {
    if l.resets_at.is_some_and(|r| r <= now()) { return 0.0; }
    l.utilization.unwrap_or(if l.status == "rejected" { 1.0 } else { 0.0 }).clamp(0.0, 1.0)
}

pub fn is_rejected(l: &RateLimitInfo) -> bool {
    !l.resets_at.is_some_and(|r| r <= now()) && (l.status == "rejected" || util(l) >= 1.0)
}

/// Sortierte, sinnvolle Limits (ohne leere Einträge).
pub fn sorted(limits: &[RateLimitInfo]) -> Vec<&RateLimitInfo> {
    let mut v: Vec<&RateLimitInfo> = limits.iter().filter(|l| l.utilization.is_some() || !l.status.is_empty()).collect();
    v.sort_by_key(|l| order(&l.kind));
    v
}

/// Das am stärksten ausgelastete Limit.
pub fn worst(limits: &[RateLimitInfo]) -> Option<&RateLimitInfo> {
    limits.iter().max_by(|a, b| util(a).partial_cmp(&util(b)).unwrap_or(std::cmp::Ordering::Equal))
}

pub fn color(p: &Palette, f: f32) -> Color32 {
    if f >= 0.95 { p.red } else if f >= WARN { p.yellow } else { p.accent }
}

/// Reset-Text: „setzt um 18:00 zurück (in 2 Std 14 Min)“.
pub fn reset_text(l: &RateLimitInfo) -> String {
    match l.resets_at {
        Some(r) if r > now() => format!("{} {} ({} {})", t("Reset", "Resets"), i18n::clock(r), t("in", "in"), i18n::until(r)),
        Some(_) => t("Zurückgesetzt", "Reset").into(),
        None => String::new(),
    }
}

/// „Stand vor 5 Min“.
pub fn age_text(l: &RateLimitInfo) -> String {
    if l.seen_at == 0 { return String::new(); }
    format!("{} {}", t("Stand", "As of"), i18n::time_ago(l.seen_at))
}

/// Ring (0..1) in einem Rechteck.
pub fn paint_ring(painter: &egui::Painter, c: egui::Pos2, r: f32, w: f32, frac: f32, track: Color32, col: Color32) {
    painter.circle_stroke(c, r, Stroke::new(w, track));
    let n = 48;
    let k = (n as f32 * frac.clamp(0.0, 1.0)).round() as usize;
    if k == 0 { return; }
    let pts: Vec<egui::Pos2> = (0..=k).map(|i| {
        let a = -std::f32::consts::FRAC_PI_2 + i as f32 / n as f32 * std::f32::consts::TAU;
        c + vec2(a.cos(), a.sin()) * r
    }).collect();
    painter.add(egui::Shape::line(pts, Stroke::new(w, col)));
}

/// Kleiner Nutzungsring (stärkstes Limit). Klick öffnet das Popover mit allen Limits.
pub fn ring_button(ui: &mut egui::Ui, limits: &[RateLimitInfo], size: f32) -> egui::Response {
    let p = pal_ui(ui);
    let (rect, resp) = ui.allocate_exact_size(vec2(size, size), Sense::click());
    let f = worst(limits).map(util).unwrap_or(0.0);
    paint_ring(ui.painter(), rect.center(), size * 0.32, 2.4, f, p.card_hover, color(p, f));
    if resp.hovered() { ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand); }
    let tip = sorted(limits).iter().map(|l| format!("{}: {:.0} %  {}", kind_label(&l.kind), util(l) * 100.0, reset_text(l))).collect::<Vec<_>>().join("\n");
    let resp = resp.on_hover_text(if tip.is_empty() { t("Limits werden geladen …", "Loading usage limits …").to_string() } else { tip });
    egui::Popup::menu(&resp).width(300.0).show(|ui| { popover(ui, limits); });
    resp
}

/// Balken mit Beschriftung, Prozent und Reset.
pub fn bar_row(ui: &mut egui::Ui, l: &RateLimitInfo) {
    let p = pal_ui(ui);
    let f = util(l);
    ui.horizontal(|ui| {
        ui.label(RichText::new(kind_label(&l.kind)).size(13.0));
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            ui.label(RichText::new(format!("{:.0} %", f * 100.0)).monospace().size(12.5).color(color(p, f)));
        });
    });
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 8.0), Sense::hover());
    ui.painter().rect_filled(rect, 4, p.card_hover);
    let mut r = rect;
    r.set_width((rect.width() * f).max(if f > 0.0 { 4.0 } else { 0.0 }));
    ui.painter().rect_filled(r, 4, color(p, f));
    let rt = reset_text(l);
    if !rt.is_empty() || l.using_overage {
        let extra = if l.using_overage { format!("  ·  {}", t("nutzt Zusatznutzung", "using extra usage")) } else { String::new() };
        ui.label(RichText::new(format!("{rt}{extra}")).size(11.5).color(p.dim));
    }
    ui.add_space(6.0);
}

/// Popover-Inhalt mit allen Limits.
pub fn popover(ui: &mut egui::Ui, limits: &[RateLimitInfo]) {
    let p = pal_ui(ui);
    ui.set_min_width(280.0);
    ui.label(RichText::new(t("Nutzungslimits", "Usage limits")).strong());
    ui.add_space(6.0);
    let list = sorted(limits);
    if list.is_empty() {
        ui.label(RichText::new(t("Noch keine Daten. Sie werden automatisch über die Claude CLI geladen (Anmeldung nötig).", "No data yet. They load automatically via the Claude CLI (sign-in required).")).size(12.0).color(p.dim));
        return;
    }
    for l in &list { bar_row(ui, l); }
    if let Some(l) = list.iter().max_by_key(|l| l.seen_at) {
        ui.label(RichText::new(age_text(l)).size(11.0).color(p.dim));
    }
    ui.hyperlink_to(RichText::new(t("Nutzung auf claude.ai ansehen ↗", "View usage on claude.ai ↗")).size(12.0), "https://claude.ai/settings/usage");
}

/// Kompakte Zeile für den Sidebar-Footer: „5 h: 42 % · Woche: 18 %“.
pub fn compact_text(limits: &[RateLimitInfo]) -> Option<String> {
    let v: Vec<String> = sorted(limits).iter().filter(|l| matches!(l.kind.as_str(), "five_hour" | "seven_day" | "api_tokens"))
        .map(|l| format!("{}: {:.0} %", kind_short(&l.kind), util(l) * 100.0)).collect();
    if v.is_empty() { None } else { Some(v.join(" · ")) }
}

/// Banner über dem Composer. Gibt true zurück, wenn das Limit erreicht ist (Senden gesperrt).
pub fn composer_banner(ui: &mut egui::Ui, limits: &[RateLimitInfo]) -> bool {
    let p = pal_ui(ui);
    let Some(w) = worst(limits) else { return false };
    let f = util(w);
    if is_rejected(w) {
        egui::Frame::new().fill(p.red_bg).stroke(Stroke::new(1.0, p.red)).corner_radius(10).inner_margin(egui::Margin::symmetric(12, 8)).show(ui, |ui| {
            ui.set_width(ui.available_width());
            let when = w.resets_at.map(|r| format!(" – {} {} ({})", t("wieder verfügbar um", "available again at"), i18n::clock(r), i18n::until(r))).unwrap_or_default();
            ui.label(RichText::new(format!("{}{when}", t("Limit erreicht", "Limit reached"))).color(p.red).strong());
            ui.label(RichText::new(format!("{} · {}", kind_label(&w.kind), t("Senden ist bis zum Reset gesperrt.", "Sending is blocked until the reset."))).size(11.5).color(p.red));
        });
        ui.add_space(6.0);
        ui.ctx().request_repaint_after(std::time::Duration::from_secs(30));
        return true;
    }
    if f >= WARN {
        ui.horizontal(|ui| {
            ui.add_space(6.0);
            let (rect, _) = ui.allocate_exact_size(vec2(8.0, 8.0), Sense::hover());
            ui.painter().circle_filled(rect.center(), 3.5, color(p, f));
            ui.label(RichText::new(format!("{} {:.0} % {} – {}", t("Du hast", "You have used"), f * 100.0,
                if i18n::en() { format!("of your {}", kind_label(&w.kind).to_lowercase()) } else { format!("deines {} verbraucht", kind_label(&w.kind)) },
                reset_text(w))).size(12.0).color(p.dim));
        });
        ui.add_space(4.0);
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;
    fn l(kind: &str, u: f32, reset: Option<u64>, status: &str) -> RateLimitInfo {
        RateLimitInfo { kind: kind.into(), status: status.into(), utilization: Some(u), resets_at: reset, using_overage: false, seen_at: 1 }
    }
    #[test]
    fn util_respects_reset() {
        let past = l("five_hour", 0.9, Some(10), "allowed_warning");
        assert_eq!(util(&past), 0.0);
        assert!(!is_rejected(&past));
        let fut = l("five_hour", 1.0, Some(now() + 3600), "rejected");
        assert!(is_rejected(&fut));
        let v = vec![l("seven_day", 0.2, None, ""), fut.clone()];
        assert_eq!(worst(&v).unwrap().kind, "five_hour");
        assert_eq!(sorted(&v)[0].kind, "five_hour");
        assert!(compact_text(&v).unwrap().starts_with("5 h: 100 %"));
    }
}

// change 001 - usage.rs: Nutzungslimits mit Ring, Balken, Popover, Sidebar-Text und Composer-Banner
// change 002 - Texte: Limits laden automatisch, nicht erst mit der ersten Antwort
