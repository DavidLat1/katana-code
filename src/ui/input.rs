//! Composer: slim rounded input like Claude, slash-command palette with descriptions (Tab completes,
//! keep typing arguments), @file mentions from the project, model/permission/connection chips.
use crate::core::{BackendKind, PermissionMode};
use crate::ui::commands::{self, COMMANDS};
use crate::ui::i18n::{self, t};
use crate::ui::icons::{self, Icon};
use crate::ui::settings_view::{backend_label, perm_label};
use crate::ui::theme;
use egui::{pos2, vec2, Align2, FontId, Key, Modifiers, RichText, Sense, Stroke};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};


const SKIP: &[&str] = &[".git", "node_modules", "target", ".venv", "venv", "__pycache__", ".idea", "dist", "build", ".next", "graphify-out"];

#[derive(Default)]
struct FileIndex { root: PathBuf, files: Vec<String>, loading: bool }

#[derive(Default)]
pub struct InputState {
    pub text: String,
    sel: usize,
    pub focus_next: bool,
    dismissed: Option<String>,
    files: Arc<Mutex<FileIndex>>,
    /// Suchtext im Modell-Menü.
    model_search: String,
    /// Menüs programmatisch öffnen (Tastenkürzel, /model, /permissions).
    pub open_model: bool,
    pub open_mode: bool,
    /// Frühere Eingaben (↑/↓ bei leerem Composer).
    history: Vec<String>,
    hist_pos: Option<usize>,
    /// Angeheftete Todo-Liste zugeklappt.
    todo_collapsed: bool,
    /// Bild-Anhänge der nächsten Nachricht.
    pub attachments: Vec<super::attach::Attachment>,
    paste_n: usize,
    /// Fehler beim Einfügen/Laden eines Bildes (für einen Toast).
    pub attach_error: Option<String>,
}

impl InputState {
    /// Eingabe für den Verlauf merken (ohne direkte Wiederholung).
    pub fn remember(&mut self, s: &str) {
        let s = s.trim();
        if s.is_empty() || self.history.last().map(|x| x.as_str()) == Some(s) { return; }
        self.history.push(s.to_string());
        if self.history.len() > 200 { self.history.remove(0); }
    }
}

pub enum InputAction {
    Send(String),
    Stop,
    OpenContext,
    SetBackend(BackendKind),
    SetModel(String),
    /// Modell eines anderen Anbieters: (Anbieter-ID, Modell).
    SetProviderModel(String, String),
    /// Abo-CLI (Codex/Antigravity) mit Modell ("default" = Standard der CLI).
    SetAgentModel(BackendKind, String),
    LoadProviderModels(String),
    OpenProviders,
    SetEffort(Option<String>),
    SetMode(PermissionMode),
    /// Datei über den Dialog anhängen.
    AttachFile,
    /// Ordner zur Session hinzufügen (--add-dir).
    AddDir,
    /// Wartende Nachricht entfernen.
    RemoveQueued(usize),
    /// Bearbeiten einer früheren Nachricht abbrechen.
    CancelEdit,
    /// Seitenleiste mit Änderungen bzw. Dateien umschalten.
    TogglePanel(super::side_panel::Tab),
}

/// Farbe des Modus-Chips (wie in Claude Code: neutral, grün, blau, violett, rot).
pub fn mode_color(p: &theme::Palette, m: &PermissionMode) -> egui::Color32 {
    match m {
        PermissionMode::Default => p.dim,
        PermissionMode::AcceptEdits => p.green,
        PermissionMode::Plan => egui::Color32::from_rgb(0x5B, 0x9B, 0xE6),
        PermissionMode::Auto => egui::Color32::from_rgb(0xA7, 0x8B, 0xFA),
        PermissionMode::BypassPermissions => p.red,
        PermissionMode::DontAsk => p.yellow,
    }
}

/// Chip mit farbigem Text (Modus).
fn colored_chip(ui: &mut egui::Ui, label: &str, col: egui::Color32, tip: &str) -> egui::Response {
    let p = theme::pal_ui(ui);
    let g = ui.painter().layout_no_wrap(label.to_string(), FontId::proportional(12.5), col);
    let (rect, r) = ui.allocate_exact_size(vec2(g.size().x + 30.0, 26.0), Sense::click());
    if r.hovered() { ui.painter().rect_filled(rect, 7, p.card_hover); ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand); }
    ui.painter().galley(pos2(rect.min.x + 9.0, rect.center().y - g.size().y / 2.0), g, col);
    icons::paint(ui.painter(), Icon::ChevronDown, pos2(rect.max.x - 12.0, rect.center().y), 10.0, col);
    r.on_hover_text(tip)
}

/// Menüzeile: Titel, Beschreibung, Häkchen. Gibt true bei Klick zurück.
fn menu_entry(ui: &mut egui::Ui, title: &str, sub: &str, selected: bool, title_col: Option<egui::Color32>, enabled: bool) -> bool {
    let p = theme::pal_ui(ui);
    let h = if sub.is_empty() { 28.0 } else { 40.0 };
    let (rect, r) = ui.allocate_exact_size(vec2(ui.available_width(), h), if enabled { Sense::click() } else { Sense::hover() });
    if r.hovered() && enabled { ui.painter().rect_filled(rect, 7, p.card_hover); ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand); }
    let tc = if !enabled { p.dim.gamma_multiply(0.6) } else { title_col.unwrap_or(p.text) };
    let ty = if sub.is_empty() { rect.center().y } else { rect.min.y + 13.0 };
    ui.painter().text(pos2(rect.min.x + 10.0, ty), Align2::LEFT_CENTER, title, FontId::proportional(13.5), tc);
    if !sub.is_empty() {
        let max = ((rect.width() - 40.0) / 6.2).max(10.0) as usize;
        let s: String = if sub.chars().count() > max { sub.chars().take(max - 1).collect::<String>() + "…" } else { sub.to_string() };
        ui.painter().text(pos2(rect.min.x + 10.0, rect.min.y + 29.0), Align2::LEFT_CENTER, s, FontId::proportional(11.5), p.dim);
    }
    if selected { icons::paint(ui.painter(), Icon::Check, pos2(rect.max.x - 14.0, rect.center().y), 13.0, p.accent); }
    r.clicked() && enabled
}

/// Kopfzeile einer Modellgruppe: Pfeil, Name, rechts Info (aktives Modell oder Anzahl) und optional eine Aktion.
/// Gibt (offen, Aktion geklickt) zurück. Der Auf/Zu-Zustand bleibt im egui-Speicher.
fn group_header(ui: &mut egui::Ui, key: &str, title: &str, info_txt: &str, info_active: bool, default_open: bool, force_open: bool, action: Option<&str>) -> (bool, bool) {
    let p = theme::pal_ui(ui);
    let id = ui.make_persistent_id(("model_group", key));
    let mut open = ui.data(|d| d.get_temp::<bool>(id)).unwrap_or(default_open);
    let (rect, r) = ui.allocate_exact_size(vec2(ui.available_width(), 28.0), Sense::click());
    let painter = ui.painter();
    if r.hovered() { painter.rect_filled(rect, 7, p.card_hover); ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand); }
    let shown = open || force_open;
    icons::paint(painter, if shown { Icon::ChevronDown } else { Icon::ChevronRight }, pos2(rect.min.x + 11.0, rect.center().y), 10.0, p.dim);
    painter.text(pos2(rect.min.x + 24.0, rect.center().y), Align2::LEFT_CENTER, title, FontId::proportional(12.5), p.text);
    let mut right = rect.max.x - 8.0;
    let mut action_rect = None;
    if let Some(a) = action {
        let col = if a == "↻" { p.dim } else { p.accent };
        let g = painter.layout_no_wrap(a.to_string(), FontId::proportional(11.5), col);
        let ar = egui::Rect::from_min_size(pos2(right - g.size().x - 6.0, rect.min.y), vec2(g.size().x + 12.0, rect.height()));
        let hot = r.hover_pos().is_some_and(|pp| ar.contains(pp));
        painter.galley(pos2(ar.min.x + 6.0, rect.center().y - g.size().y / 2.0), g, if hot { p.text } else { col });
        right = ar.min.x - 4.0;
        action_rect = Some(ar);
    }
    if !info_txt.is_empty() {
        let title_w = painter.layout_no_wrap(title.to_string(), FontId::proportional(12.5), p.text).size().x;
        let max = (((right - rect.min.x - 40.0 - title_w) / 6.0).max(4.0)) as usize;
        let s: String = if info_txt.chars().count() > max { info_txt.chars().take(max.saturating_sub(1)).collect::<String>() + "…" } else { info_txt.to_string() };
        painter.text(pos2(right, rect.center().y), Align2::RIGHT_CENTER, s, FontId::proportional(11.5), if info_active { p.accent } else { p.dim });
    }
    let mut acted = false;
    if r.clicked() {
        if action_rect.zip(r.interact_pointer_pos()).is_some_and(|(ar, pp)| ar.contains(pp)) { acted = true; }
        else { open = !shown; ui.data_mut(|d| d.insert_temp(id, open)); }
    }
    (open || force_open, acted)
}

/// Farbe einer Denkaufwand-Stufe (0 = Standard grau, danach von kühl nach heiß).
fn effort_color(p: &theme::Palette, frac: f32, is_default: bool) -> egui::Color32 {
    if is_default { return p.dim; }
    let stops = [
        egui::Color32::from_rgb(0x5B, 0x9B, 0xE6), // blau: schnell
        egui::Color32::from_rgb(0x4C, 0xC3, 0x8A), // grün: ausgewogen
        egui::Color32::from_rgb(0xE8, 0xA3, 0x3D), // orange: gründlich
        egui::Color32::from_rgb(0xE5, 0x5B, 0x4D), // rot: sehr gründlich
        egui::Color32::from_rgb(0xA7, 0x8B, 0xFA), // violett: maximal
    ];
    let f = frac.clamp(0.0, 1.0) * (stops.len() - 1) as f32;
    let i = (f.floor() as usize).min(stops.len() - 2);
    let lerp = |a: u8, b: u8| (a as f32 + (b as f32 - a as f32) * (f - i as f32)).round() as u8;
    let (a, b) = (stops[i], stops[i + 1]);
    egui::Color32::from_rgb(lerp(a.r(), b.r()), lerp(a.g(), b.g()), lerp(a.b(), b.b()))
}

/// Kurzbeschreibung einer Stufe.
fn effort_hint(e: Option<&str>) -> &'static str {
    match e {
        None => t("Vom Modell gewählt", "Chosen by the model"),
        Some("low" | "minimal") => t("Schnell und sparsam", "Fast and light"),
        Some("medium") => t("Ausgewogen", "Balanced"),
        Some("high") => t("Gründlicher nachdenken", "Thinks harder"),
        Some("xhigh") => t("Sehr gründlich", "Very thorough"),
        Some("max") => t("Maximal – langsamer, mehr Verbrauch", "Maximum – slower, uses more"),
        _ => "",
    }
}

/// Schieberegler für den Denkaufwand: Stufen Standard + Modellstufen, Farbe und Text wandern mit.
/// Gibt beim Loslassen oder Klicken die neue Stufe zurück (None = Standard).
fn effort_slider(ui: &mut egui::Ui, levels: &[String], current: Option<&str>) -> Option<Option<String>> {
    let p = theme::pal_ui(ui);
    let n = levels.len() + 1; // Stufe 0 = Standard
    let cur_idx = current.and_then(|c| levels.iter().position(|l| l == c)).map_or(0, |i| i + 1);
    let id = ui.make_persistent_id("effort_slider");
    let w = ui.available_width();
    let (rect, r) = ui.allocate_exact_size(vec2(w, 58.0), Sense::click_and_drag());
    let track_l = rect.min.x + 12.0;
    let track_r = rect.max.x - 12.0;
    let step = (track_r - track_l) / (n - 1).max(1) as f32;
    let idx_at = |x: f32| (((x - track_l) / step).round() as isize).clamp(0, n as isize - 1) as usize;
    // Position: beim Ziehen direkt unter dem Zeiger, sonst weich zur gewählten Stufe gleiten
    let dragging = r.dragged();
    let pointer_x = r.interact_pointer_pos().map(|pp| pp.x.clamp(track_l, track_r));
    let target = cur_idx as f32;
    let anim = ui.ctx().animate_value_with_time(id, target, 0.22);
    let pos_f = if dragging { pointer_x.map_or(anim, |x| (x - track_l) / step) } else { anim };
    let shown_idx = if dragging { pointer_x.map_or(cur_idx, idx_at) } else { cur_idx };
    let frac = if n > 2 { ((pos_f - 1.0) / (n - 2) as f32).clamp(0.0, 1.0) } else { 0.5 };
    let col = effort_color(p, frac, pos_f < 0.5);
    let level = if shown_idx == 0 { None } else { Some(levels[shown_idx - 1].as_str()) };
    let painter = ui.painter();
    // Kopfzeile: Titel links, Stufe und Beschreibung rechts in der Stufenfarbe
    let y0 = rect.min.y + 9.0;
    painter.text(pos2(rect.min.x + 2.0, y0), Align2::LEFT_CENTER, t("Denkaufwand", "Effort"), FontId::proportional(11.5), p.dim);
    let name = painter.layout_no_wrap(effort_label(level).to_string(), FontId::proportional(13.0), col);
    let name_w = name.size().x;
    painter.galley(pos2(rect.max.x - 2.0 - name_w, y0 - name.size().y / 2.0), name, col);
    painter.text(pos2(rect.max.x - 8.0 - name_w, y0), Align2::RIGHT_CENTER, effort_hint(level), FontId::proportional(11.0), p.dim);
    // Schiene mit gefülltem Teil bis zum Regler
    let ty = rect.min.y + 32.0;
    let knob_x = track_l + pos_f * step;
    painter.rect_filled(egui::Rect::from_min_max(pos2(track_l, ty - 3.0), pos2(track_r, ty + 3.0)), 3, p.border);
    if knob_x > track_l + 0.5 {
        painter.rect_filled(egui::Rect::from_min_max(pos2(track_l, ty - 3.0), pos2(knob_x, ty + 3.0)), 3, col.gamma_multiply(0.85));
    }
    for i in 0..n {
        let x = track_l + i as f32 * step;
        let passed = x <= knob_x + 0.5;
        painter.circle_filled(pos2(x, ty), 2.5, if passed { p.input_bg.gamma_multiply(0.9) } else { p.dim.gamma_multiply(0.6) });
    }
    // Regler: wächst beim Darüberfahren, leuchtet je höher die Stufe
    let hot = r.hovered() || dragging;
    let grow = ui.ctx().animate_bool_with_time(id.with("hot"), hot, 0.12);
    let rad = 7.5 + 2.0 * grow;
    if pos_f >= 0.5 { painter.circle_filled(pos2(knob_x, ty), rad + 3.0 + 4.0 * frac, col.gamma_multiply(0.10 + 0.18 * frac)); }
    painter.circle_filled(pos2(knob_x, ty), rad, col);
    painter.circle_filled(pos2(knob_x, ty), rad * 0.38, p.input_bg);
    // Enden beschriften
    let yl = rect.min.y + 50.0;
    painter.text(pos2(track_l - 4.0, yl), Align2::LEFT_CENTER, t("Standard", "Default"), FontId::proportional(10.5), p.dim);
    painter.text(pos2(track_r + 4.0, yl), Align2::RIGHT_CENTER, t("Gründlich", "Thorough"), FontId::proportional(10.5), p.dim);
    if hot { ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand); }
    // Auswahl erst beim Loslassen oder Klicken übernehmen (eine Änderung startet die Session neu)
    let picked = if r.drag_stopped() || r.clicked() { pointer_x.or(r.hover_pos().map(|pp| pp.x)).map(idx_at) } else { None };
    // Pfeiltasten, solange der Zeiger über dem Regler ist
    let key = if r.hovered() { ui.input(|i| if i.key_pressed(Key::ArrowLeft) { Some(cur_idx.saturating_sub(1)) } else if i.key_pressed(Key::ArrowRight) { Some((cur_idx + 1).min(n - 1)) } else { None }) } else { None };
    match picked.or(key) {
        Some(i) if i != cur_idx => Some(if i == 0 { None } else { Some(levels[i - 1].clone()) }),
        _ => None,
    }
}

/// Modell-Menü (Strg+Shift+I): Suche oben, darunter scrollbare Gruppen je Anbieter, unten Denkaufwand und Verbindung.
/// `max_h` ist die verfügbare Höhe, damit das Menü nie über den Fensterrand hinausragt.
fn model_menu(ui: &mut egui::Ui, st: &mut InputState, info: &InputInfo, actions: &mut Vec<InputAction>, max_h: f32) {
    let p = theme::pal_ui(ui);
    ui.set_min_width(320.0);
    ui.spacing_mut().item_spacing.y = 2.0;
    let sr = ui.add(egui::TextEdit::singleline(&mut st.model_search).hint_text(t("Modell suchen …", "Search models …")).desired_width(f32::INFINITY));
    if st.model_search.is_empty() && !sr.has_focus() { sr.request_focus(); }
    ui.add_space(4.0);
    let q = st.model_search.to_lowercase();
    let searching = !q.is_empty();
    let entries = model_entries(info.models);
    let cur = if info.model.is_empty() { "default" } else { info.model };
    let matches = |e: &(String, String, String, bool)| q.is_empty() || e.0.to_lowercase().contains(&q) || e.1.to_lowercase().contains(&q) || e.2.to_lowercase().contains(&q);
    let mut close = false;
    let other = match info.backend { BackendKind::OpenAi { provider } => Some(provider.as_str()), _ => None };
    let claude_on = matches!(info.backend, BackendKind::Cli | BackendKind::Api);
    let cur = if claude_on { cur } else { "\u{0}" };
    let grouped = !info.providers.is_empty() || !info.agents.is_empty();
    // Feste Teile: Suche (~36) und Fußbereich (~150) abziehen, Rest scrollt
    let list_h = (max_h - 210.0).clamp(140.0, 560.0);
    egui::ScrollArea::vertical().id_salt("model_menu_list").max_height(list_h).auto_shrink([false, true]).show(ui, |ui| {
        // Claude
        let main: Vec<&(String, String, String, bool)> = entries.iter().filter(|e| !e.3 && matches(e)).collect();
        let more: Vec<&(String, String, String, bool)> = entries.iter().filter(|e| e.3 && matches(e)).collect();
        if !main.is_empty() || !more.is_empty() {
            let active = entries.iter().find(|e| e.0 == cur).map(|e| e.1.clone()).unwrap_or_default();
            let open = if grouped { group_header(ui, "claude", "Claude", &active, claude_on, true, searching, None).0 } else { true };
            if open {
                for e in main {
                    if menu_entry(ui, &e.1, &e.2, e.0 == cur, None, true) { actions.push(InputAction::SetModel(e.0.clone())); close = true; }
                }
                if !more.is_empty() {
                    let (open_more, _) = group_header(ui, "claude_more", t("Weitere Modelle", "More models"), &more.len().to_string(), false, false, searching, None);
                    if open_more {
                        for e in more {
                            if menu_entry(ui, &e.1, &e.2, e.0 == cur, None, true) { actions.push(InputAction::SetModel(e.0.clone())); close = true; }
                        }
                    }
                }
            }
        }
        // Abo-CLIs: Standardmodell, bekannte Modelle, frei eingegebenes Modell
        for ag in info.agents {
            let (title, key) = match ag { BackendKind::CodexCli => ("ChatGPT · Codex", "codex"), _ => ("Google · Antigravity", "agy") };
            let models = info.provider_models.get(key).map(Vec::as_slice).unwrap_or(&[]);
            let on = info.backend == ag;
            let active = if on { if info.model.is_empty() || info.model == "default" { t("Standard", "Default").to_string() } else { info.model.to_string() } } else if models.is_empty() { String::new() } else { format!("{} {}", models.len(), t("Modelle", "models")) };
            let reload = if key == "agy" { Some("↻") } else { None };
            ui.add_space(2.0);
            let (open, acted) = group_header(ui, key, title, &active, on, on, searching, reload);
            if acted { actions.push(InputAction::LoadProviderModels(key.into())); }
            if !open { continue; }
            if !searching && menu_entry(ui, t("Standard", "Default"), t("Modell aus der Konfiguration der CLI", "Model from the CLI configuration"), on && (info.model.is_empty() || info.model == "default"), None, true) {
                actions.push(InputAction::SetAgentModel(ag.clone(), "default".into())); close = true;
            }
            for m in models.iter().filter(|m| q.is_empty() || m.to_lowercase().contains(&q)).take(if searching { 30 } else { 8 }) {
                if menu_entry(ui, m, "", on && info.model == m.as_str(), None, true) { actions.push(InputAction::SetAgentModel(ag.clone(), m.clone())); close = true; }
            }
            if searching && !q.contains(' ') && !models.iter().any(|m| m.to_lowercase() == q) {
                let label = format!("„{}“ {}", st.model_search.trim(), t("verwenden", "use"));
                if menu_entry(ui, &label, "", false, Some(p.dim), true) { actions.push(InputAction::SetAgentModel(ag.clone(), st.model_search.trim().to_string())); close = true; }
            }
        }
        // Andere Anbieter: je eine Gruppe, ohne geladene Modelle nur die Kopfzeile mit „Modelle laden“
        for id in info.providers {
            let name = crate::providers::name(id);
            let models = info.provider_models.get(id).map(Vec::as_slice).unwrap_or(&[]);
            let hits: Vec<&String> = models.iter().filter(|m| q.is_empty() || m.to_lowercase().contains(&q) || name.to_lowercase().contains(&q)).collect();
            if searching && hits.is_empty() { continue; }
            let on = other == Some(id.as_str());
            let active = if on { short_model(info.model).to_string() } else if models.is_empty() { String::new() } else { format!("{} {}", models.len(), t("Modelle", "models")) };
            let action = if models.is_empty() { t("Modelle laden", "Load models") } else { "↻" };
            ui.add_space(2.0);
            let (open, acted) = group_header(ui, id, name, &active, on, on, searching && !models.is_empty(), Some(action));
            if acted { actions.push(InputAction::LoadProviderModels(id.clone())); }
            if !open || models.is_empty() { continue; }
            let limit = if searching { 40 } else { 12 };
            for m in hits.iter().take(limit) {
                let sel = on && info.model == m.as_str();
                if menu_entry(ui, short_model(m), if m.contains('/') { m } else { "" }, sel, None, true) {
                    actions.push(InputAction::SetProviderModel(id.clone(), (*m).clone())); close = true;
                }
            }
            if hits.len() > limit {
                ui.label(RichText::new(format!("   {} {} – {}", hits.len() - limit, t("weitere", "more"), t("Suche nutzen", "use search"))).size(11.0).color(p.dim));
            }
        }
    });
    ui.add_space(2.0);
    if ui.add(egui::Button::new(RichText::new(t("+ Anbieter hinzufügen …", "+ Add provider …")).size(12.0).color(p.accent)).frame(false)).clicked() {
        actions.push(InputAction::OpenProviders); close = true;
    }
    ui.separator();
    let levels: Vec<String> = info.models.iter().find(|m| m.value == cur || m.resolved == cur).map(|m| m.effort_levels.clone()).filter(|l| !l.is_empty())
        .unwrap_or_else(|| EFFORTS.iter().map(|e| e.0.to_string()).collect());
    if let Some(e) = effort_slider(ui, &levels, info.effort) { actions.push(InputAction::SetEffort(e)); }
    ui.separator();
    ui.label(RichText::new(t("Verbindung", "Connection")).size(11.5).color(p.dim));
    ui.horizontal(|ui| {
        for b in [BackendKind::Cli, BackendKind::Api] {
            if ui.selectable_label(*info.backend == b, backend_label(&b)).clicked() { actions.push(InputAction::SetBackend(b)); close = true; }
        }
    });
    if close { st.model_search.clear(); ui.close(); }
}

/// Modus-Menü (Strg+Shift+M, Ziffern 1–5 wählen).
fn mode_menu(ui: &mut egui::Ui, info: &InputInfo, actions: &mut Vec<InputAction>) {
    let p = theme::pal_ui(ui);
    ui.set_min_width(320.0);
    let mut modes: Vec<PermissionMode> = super::settings_view::PERM_MODES.to_vec();
    if *info.perm == PermissionMode::DontAsk { modes.push(PermissionMode::DontAsk); }
    let api = *info.backend == BackendKind::Api;
    let mut picked = None;
    // Ziffern wählen direkt
    ui.input_mut(|i| {
        for (n, k) in [Key::Num1, Key::Num2, Key::Num3, Key::Num4, Key::Num5, Key::Num6].iter().enumerate() {
            if n < modes.len() && i.consume_key(Modifiers::NONE, *k) { picked = Some(modes[n].clone()); }
        }
    });
    for (n, m) in modes.iter().enumerate() {
        let title = format!("{}  {} {}", n + 1, super::settings_view::perm_icon(m), perm_label(m));
        let mut sub = super::settings_view::perm_desc(m).to_string();
        let enabled = !(api && *m == PermissionMode::DontAsk);
        if *m == PermissionMode::BypassPermissions { sub = format!("⚠ {sub}"); }
        if api && *m == PermissionMode::Auto { sub = t("API: Edits automatisch, Befehle mit Rückfrage", "API: edits automatic, commands ask").into(); }
        if menu_entry(ui, &title, &sub, info.perm == m, Some(mode_color(p, m)), enabled) { picked = Some(m.clone()); }
    }
    ui.separator();
    ui.label(RichText::new(t("Shift+Tab wechselt Manuell → Edits → Plan → Auto", "Shift+Tab cycles Manual → Edits → Plan → Auto")).size(11.0).color(p.dim));
    if let Some(m) = picked { actions.push(InputAction::SetMode(m)); ui.close(); }
}

/// Kurzname eines Anbieter-Modells (Teil nach dem letzten `/`).
pub fn short_model(m: &str) -> &str { m.rsplit('/').next().unwrap_or(m) }

pub fn model_display_info(info: &InputInfo) -> String {
    if let BackendKind::OpenAi { provider } = info.backend {
        let short = crate::providers::get(provider).map_or("API", |p| p.short);
        return format!("{short} · {}", short_model(info.model));
    }
    if matches!(info.backend, BackendKind::CodexCli | BackendKind::Antigravity) {
        let short = if *info.backend == BackendKind::CodexCli { "Codex" } else { "Antigravity" };
        let m = if info.model.is_empty() || info.model == "default" { if info.actual_model.is_empty() { t("Standard", "Default") } else { info.actual_model } } else { info.model };
        return format!("{short} · {m}");
    }
    let m = if info.model.is_empty() || info.model == "default" { "default" } else { info.model };
    let base = model_display(m, info.models);
    // bei "Standard" das tatsächliche Modell zeigen
    if m == "default" && !info.actual_model.is_empty() { format!("{} · {}", base, model_display(info.actual_model, info.models)) } else { base }
}

pub struct InputInfo<'a> {
    pub extra_slash: &'a [String],
    /// Skills aus Claude CLI und Claude Desktop App.
    pub skills: &'a [crate::skills::Skill],
    pub running: bool,
    pub model: &'a str,
    pub backend: &'a BackendKind,
    pub perm: &'a PermissionMode,
    pub cwd: &'a Path,
    pub context: u64,
    pub chat_only: bool,
    pub limits: &'a [crate::core::RateLimitInfo],
    /// Tatsächliches Modell (aus der CLI), sonst leer.
    pub actual_model: &'a str,
    pub models: &'a [crate::core::ModelInfo],
    pub effort: Option<&'a str>,
    /// Hinweis während der Arbeit (z. B. Retry).
    pub note: Option<&'a str>,
    /// Wartende Nachrichten (gehen nach dem aktuellen Turn raus).
    pub queued: &'a [String],
    /// Letzte Todo-Liste (TodoWrite-Input), solange noch etwas offen ist.
    pub todos: Option<&'a serde_json::Value>,
    /// Es wird gerade eine frühere Nachricht bearbeitet.
    pub editing: bool,
    /// Git: Branch und Anzahl geänderter Dateien.
    pub git: Option<(&'a str, usize)>,
    /// Installierte Abo-CLIs (Codex, Antigravity).
    pub agents: &'a [BackendKind],
    /// Eingerichtete Anbieter (IDs) und ihre zwischengespeicherten Modelllisten.
    pub providers: &'a [String],
    pub provider_models: &'a std::collections::BTreeMap<String, Vec<String>>,
}

/// Kontextfenster eines Modells (Tokens).
pub fn context_window(model: &str, used: u64) -> u64 {
    let m = model.to_lowercase();
    let w = if m.contains("[1m]") || m.contains("-1m") { 1_000_000 }
        else if m.contains("opus-5") || m.contains("sonnet-5") || m.contains("fable-5") || m.contains("opus-4-6") || m.contains("opus-4-7") || m.contains("opus-4-8") { 1_000_000 }
        else { 200_000 };
    if used > w { 1_000_000 } else { w }
}

enum Sugg { Cmd { name: String, args: &'static str, desc: String }, File(String) }

fn subseq(hay: &str, needle: &str) -> bool {
    let mut it = hay.chars();
    needle.chars().all(|c| it.any(|h| h == c))
}

/// The @token at the end of the text, if any (without the @).
fn at_token(text: &str) -> Option<&str> {
    if text.ends_with(char::is_whitespace) { return None; }
    let start = text.rfind(char::is_whitespace).map(|i| i + 1).unwrap_or(0);
    text[start..].strip_prefix('@')
}

fn walk(root: &Path, cap: usize) -> Vec<String> {
    let mut out = Vec::new();
    let mut stack = vec![root.to_path_buf()];
    while let Some(d) = stack.pop() {
        let Ok(rd) = std::fs::read_dir(&d) else { continue };
        for e in rd.flatten() {
            let Ok(ft) = e.file_type() else { continue };
            let name = e.file_name();
            let n = name.to_string_lossy();
            if ft.is_dir() {
                if !SKIP.iter().any(|s| *s == n) && !(n.starts_with('.') && n != ".claude" && n != ".github") { stack.push(e.path()); }
            } else if ft.is_file() {
                if let Ok(rel) = e.path().strip_prefix(root) { out.push(rel.to_string_lossy().replace('\\', "/")); }
                if out.len() >= cap { return out; }
            }
        }
    }
    out.sort();
    out
}

impl InputState {
    /// Dateiliste des Projekts (lädt im Hintergrund nach) für den Dateibaum.
    pub fn with_files<R>(&self, root: &Path, ctx: &egui::Context, f: impl FnOnce(&[String]) -> R) -> R {
        self.ensure_files(root, ctx);
        let g = self.files.lock().unwrap();
        if g.root == root { f(&g.files) } else { f(&[]) }
    }

    fn ensure_files(&self, root: &Path, ctx: &egui::Context) {
        let mut g = self.files.lock().unwrap();
        if g.loading || (g.root == root && !g.files.is_empty()) { return; }
        g.loading = true;
        g.root = root.to_path_buf();
        let arc = self.files.clone();
        let root = root.to_path_buf();
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let files = walk(&root, 20_000);
            let mut g = arc.lock().unwrap();
            if g.root == root { g.files = files; }
            g.loading = false;
            ctx.request_repaint();
        });
    }

    fn file_hits(&self, q: &str) -> Vec<String> {
        let g = self.files.lock().unwrap();
        let ql = q.to_lowercase();
        let mut scored: Vec<(usize, &String)> = g.files.iter().filter_map(|f| {
            let fl = f.to_lowercase();
            let base = fl.rsplit('/').next().unwrap_or(&fl);
            if ql.is_empty() { Some((2, f)) }
            else if base.starts_with(&ql) { Some((0, f)) }
            else if fl.contains(&ql) { Some((1, f)) }
            else if subseq(&fl, &ql) { Some((3, f)) }
            else { None }
        }).collect();
        scored.sort_by(|a, b| a.0.cmp(&b.0).then(a.1.len().cmp(&b.1.len())));
        scored.into_iter().take(8).map(|(_, f)| f.clone()).collect()
    }
}

fn suggestions(st: &InputState, info: &InputInfo, ctx: &egui::Context) -> Vec<Sugg> {
    if st.dismissed.as_deref() == Some(st.text.as_str()) { return vec![]; }
    let text = &st.text;
    if text.starts_with('/') && !text.contains(char::is_whitespace) {
        let q = text.to_lowercase();
        let mut v: Vec<Sugg> = Vec::new();
        for c in COMMANDS {
            if c.name.starts_with(&q) || subseq(c.name, &q) { v.push(Sugg::Cmd { name: c.name.into(), args: c.args, desc: c.desc().into() }); }
        }
        // Skills (CLI und Desktop App) mit Herkunft und Beschreibung; danach Argument als Aufgabe eintippen
        for s in info.skills {
            let n = format!("/{}", s.name);
            let nl = n.to_lowercase();
            if commands::find(&nl).is_none() && (nl.starts_with(&q) || subseq(&nl, &q) || s.desc.to_lowercase().contains(q.trim_start_matches('/')) && q.len() > 3) {
                let desc = if s.desc.is_empty() { format!("Skill · {}", s.source.label()) } else { format!("Skill · {} – {}", s.source.label(), s.desc) };
                v.push(Sugg::Cmd { name: n, args: t("[Aufgabe]", "[task]"), desc });
            }
        }
        for s in info.extra_slash {
            let n = if s.starts_with('/') { s.clone() } else { format!("/{s}") };
            let nl = n.to_lowercase();
            if commands::find(&n).is_none() && subseq(&nl, &q) && !v.iter().any(|x| matches!(x, Sugg::Cmd { name, .. } if name.to_lowercase() == nl)) {
                v.push(Sugg::Cmd { name: n, args: "", desc: t("Claude CLI Befehl", "Claude CLI command").into() });
            }
        }
        // exact/prefix matches first
        v.sort_by_key(|s| match s { Sugg::Cmd { name, .. } => if name.to_lowercase().starts_with(&q) { 0 } else { 1 }, _ => 2 });
        v.truncate(12);
        return v;
    }
    if let Some(q) = at_token(text) {
        if info.chat_only { return vec![]; }
        st.ensure_files(info.cwd, ctx);
        return st.file_hits(q).into_iter().map(Sugg::File).collect();
    }
    vec![]
}

fn chip(ui: &mut egui::Ui, label: &str, tip: &str) -> egui::Response {
    let p = theme::pal_ui(ui);
    let g = ui.painter().layout_no_wrap(label.to_string(), FontId::proportional(12.5), p.dim);
    let (rect, r) = ui.allocate_exact_size(vec2(g.size().x + 30.0, 26.0), Sense::click());
    if r.hovered() { ui.painter().rect_filled(rect, 7, p.card_hover); }
    let col = if r.hovered() { p.text } else { p.dim };
    ui.painter().galley(pos2(rect.min.x + 9.0, rect.center().y - g.size().y / 2.0), g, col);
    icons::paint(ui.painter(), Icon::ChevronDown, pos2(rect.max.x - 12.0, rect.center().y), 10.0, col);
    if r.hovered() { ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand); }
    r.on_hover_text(tip)
}

/// Feste Modellliste, falls die CLI (noch) keine geliefert hat: (Wert, Name, Beschreibung DE, EN).
pub const FALLBACK_MODELS: &[(&str, &str, &str, &str)] = &[
    ("default", "Standard (empfohlen)|Default (recommended)", "Opus 5.5 · für komplexe und alltägliche Aufgaben", "Opus 5.5 · for complex work and everyday tasks"),
    ("opus", "Opus 5.5", "Für komplexe und alltägliche Aufgaben", "For complex work and everyday tasks"),
    ("sonnet", "Sonnet 5.5", "Effizient für einfachere Aufgaben", "Most efficient for simpler tasks"),
    ("haiku", "Haiku 5.5", "Am schnellsten für kurze Antworten", "Fastest for quick answers"),
    ("fable", "Fable 5.2", "Für die schwierigsten Aufgaben", "For your toughest challenges"),
];

pub const EFFORTS: &[(&str, &str, &str)] = &[
    ("low", "Niedrig", "Low"), ("medium", "Mittel", "Medium"), ("high", "Hoch", "High"), ("xhigh", "Sehr hoch", "Extra high"), ("max", "Maximal", "Max"),
];

pub fn effort_label(e: Option<&str>) -> &'static str {
    match e.and_then(|e| EFFORTS.iter().find(|x| x.0 == e)) { Some(x) => t(x.1, x.2), None => t("Standard", "Default") }
}

/// Modelle für das Menü: (Wert, Anzeigename, Beschreibung, weitere) – aus der CLI oder Fallback.
pub fn model_entries(cache: &[crate::core::ModelInfo]) -> Vec<(String, String, String, bool)> {
    if cache.is_empty() {
        return FALLBACK_MODELS.iter().map(|(v, n, de, en)| {
            let name = n.split_once('|').map(|(d, e)| t(d, e)).unwrap_or(n).to_string();
            (v.to_string(), name, t(de, en).to_string(), false)
        }).collect();
    }
    cache.iter().map(|m| {
        let name = if m.value == "default" { t("Standard (empfohlen)", "Default (recommended)").to_string() } else { m.display_name.clone() };
        (m.value.clone(), name, m.description.clone(), m.overflow)
    }).collect()
}

/// Anzeigename eines Modellwerts (Alias, feste ID oder "default").
pub fn model_display(m: &str, cache: &[crate::core::ModelInfo]) -> String {
    if m.is_empty() || m == "default" { return t("Standard", "Default").to_string(); }
    if let Some(x) = cache.iter().find(|x| x.value == m || x.resolved == m) { return x.display_name.clone(); }
    if let Some(x) = FALLBACK_MODELS.iter().find(|x| x.0 == m) { return x.1.split('|').next().unwrap_or(x.1).to_string(); }
    model_label(m)
}

pub fn model_label(m: &str) -> String {
    let base = m.trim_start_matches("claude-");
    let mut parts = base.split('-');
    let name = parts.next().unwrap_or(base);
    let mut c = name.chars();
    let name = match c.next() { Some(f) => f.to_uppercase().collect::<String>() + c.as_str(), None => return m.to_string() };
    let ver: Vec<&str> = parts.collect();
    if ver.is_empty() { name } else { format!("{name} {}", ver.join(".")) }
}

pub fn show(ui: &mut egui::Ui, st: &mut InputState, info: &InputInfo) -> Vec<InputAction> {
    let mut actions = Vec::new();
    let p = theme::pal_ui(ui);
    let edit_id = ui.make_persistent_id("kt_composer");
    let focused = ui.memory(|m| m.has_focus(edit_id));
    let sugg = suggestions(st, info, ui.ctx());
    if !sugg.is_empty() { st.sel = st.sel.min(sugg.len() - 1); } else { st.sel = 0; }

    // ---- Keyboard (before the TextEdit consumes keys) ----
    let mut send = false;
    let mut apply: Option<usize> = None;
    let mut run_cmd = false;
    if focused {
        ui.input_mut(|i| {
            // Shift+Enter bleibt beim Textfeld und fügt eine neue Zeile ein (consume_key ignoriert Shift sonst)
            let shift = i.modifiers.shift;
            if !sugg.is_empty() {
                if i.consume_key(Modifiers::NONE, Key::ArrowDown) { st.sel = (st.sel + 1) % sugg.len(); }
                if i.consume_key(Modifiers::NONE, Key::ArrowUp) { st.sel = (st.sel + sugg.len() - 1) % sugg.len(); }
                if i.consume_key(Modifiers::NONE, Key::Tab) { apply = Some(st.sel); }
                if !shift && i.consume_key(Modifiers::NONE, Key::Enter) { apply = Some(st.sel); run_cmd = true; }
                if i.consume_key(Modifiers::NONE, Key::Escape) { st.dismissed = Some(st.text.clone()); }
            } else if !shift && i.consume_key(Modifiers::NONE, Key::Enter) {
                send = true;
            } else if !st.history.is_empty() && (st.text.is_empty() || st.hist_pos.is_some_and(|p| st.history.get(p) == Some(&st.text))) && i.key_pressed(Key::ArrowUp) {
                i.consume_key(Modifiers::NONE, Key::ArrowUp);
                let p = st.hist_pos.map(|p| p.saturating_sub(1)).unwrap_or(st.history.len() - 1);
                st.hist_pos = Some(p);
                st.text = st.history[p].clone();
                st.focus_next = true;
            } else if st.hist_pos.is_some_and(|p| st.history.get(p) == Some(&st.text)) && i.key_pressed(Key::ArrowDown) {
                i.consume_key(Modifiers::NONE, Key::ArrowDown);
                let p = st.hist_pos.unwrap() + 1;
                if p < st.history.len() { st.hist_pos = Some(p); st.text = st.history[p].clone(); } else { st.hist_pos = None; st.text.clear(); }
                st.focus_next = true;
            } else {
                i.consume_key(Modifiers::NONE, Key::Tab);
            }
        });
    }

    // ---- Suggestion palette (above the composer) ----
    if !sugg.is_empty() {
        egui::Frame::new().fill(p.card).stroke(Stroke::new(1.0, p.border)).corner_radius(12).inner_margin(6).show(ui, |ui| {
            ui.set_width(ui.available_width());
            for (i, s) in sugg.iter().enumerate() {
                let (rect, r) = ui.allocate_exact_size(vec2(ui.available_width(), 30.0), Sense::click());
                if i == st.sel || r.hovered() { ui.painter().rect_filled(rect, 7, p.card_hover); }
                match s {
                    Sugg::Cmd { name, args, desc } => {
                        let g = ui.painter().layout_no_wrap(name.clone(), FontId::monospace(13.0), p.accent);
                        let w = g.size().x;
                        ui.painter().galley(pos2(rect.min.x + 10.0, rect.center().y - g.size().y / 2.0), g, p.accent);
                        if !args.is_empty() { ui.painter().text(pos2(rect.min.x + 16.0 + w, rect.center().y), Align2::LEFT_CENTER, *args, FontId::monospace(12.0), p.dim); }
                        let dx = rect.min.x + 200.0f32.max(w + 90.0);
                        let max = ((rect.max.x - dx - 8.0) / 6.6).max(8.0) as usize;
                        let d: String = if desc.chars().count() > max { desc.chars().take(max - 1).collect::<String>() + "…" } else { desc.clone() };
                        ui.painter().text(pos2(dx, rect.center().y), Align2::LEFT_CENTER, d, FontId::proportional(12.5), p.dim);
                        if desc.chars().count() > max && r.hovered() { r.clone().on_hover_ui_at_pointer(|ui| { ui.set_max_width(420.0); ui.label(desc.as_str()); }); }
                    }
                    Sugg::File(f) => {
                        icons::paint(ui.painter(), Icon::Folder, pos2(rect.min.x + 18.0, rect.center().y), 13.0, p.dim);
                        ui.painter().text(pos2(rect.min.x + 34.0, rect.center().y), Align2::LEFT_CENTER, f, FontId::monospace(12.5), p.text);
                    }
                }
                if r.clicked() { apply = Some(i); }
            }
            ui.label(RichText::new(t("↑↓ wählen · Tab vervollständigen · Enter ausführen · Esc schließen", "↑↓ select · Tab complete · Enter run · Esc close")).size(11.0).color(p.dim));
        });
        ui.add_space(6.0);
    }
    if let Some(i) = apply {
        match &sugg[i] {
            Sugg::Cmd { name, args, .. } => {
                if run_cmd && args.is_empty() { st.text = name.clone(); send = true; }
                else { st.text = format!("{name} "); }
            }
            Sugg::File(f) => {
                let start = st.text.rfind(char::is_whitespace).map(|i| i + 1).unwrap_or(0);
                st.text.truncate(start);
                st.text.push_str(&format!("@{f} "));
            }
        }
        st.focus_next = true;
    }

    // ---- Angeheftete Todo-Liste (wie in Claude Code) ----
    if let Some(td) = info.todos {
        let arr = td.get("todos").and_then(|v| v.as_array()).map(|a| a.len()).unwrap_or(0);
        let done = td.get("todos").and_then(|v| v.as_array()).map(|a| a.iter().filter(|x| x.get("status").and_then(|s| s.as_str()) == Some("completed")).count()).unwrap_or(0);
        egui::Frame::new().fill(p.card).stroke(Stroke::new(1.0, p.border)).corner_radius(12).inner_margin(egui::Margin::symmetric(12, 8)).show(ui, |ui| {
            ui.set_width(ui.available_width());
            let head = format!("{}  {} {done}/{arr}", if st.todo_collapsed { "▸" } else { "▾" }, t("Aufgaben", "Tasks"));
            if ui.add(egui::Label::new(RichText::new(head).size(12.5).strong().color(p.dim)).sense(Sense::click())).clicked() { st.todo_collapsed = !st.todo_collapsed; }
            if !st.todo_collapsed {
                egui::ScrollArea::vertical().max_height(150.0).show(ui, |ui| { super::chat::todo_list(ui, p, td, 13.0); });
            }
        });
        ui.add_space(6.0);
    }
    // ---- Bearbeiten-Hinweis ----
    if info.editing {
        ui.horizontal(|ui| {
            icons::paint(ui.painter(), Icon::Pencil, ui.cursor().min + vec2(8.0, 9.0), 13.0, p.accent);
            ui.add_space(18.0);
            ui.label(RichText::new(t("Frühere Nachricht bearbeiten – der Verlauf ab dort wird ersetzt", "Editing an earlier message – the conversation from there is replaced")).size(12.0).color(p.accent));
            if ui.small_button(t("Abbrechen", "Cancel")).clicked() { actions.push(InputAction::CancelEdit); }
        });
        ui.add_space(4.0);
    }
    // ---- Bild einfügen (Strg+V mit Bild in der Zwischenablage) ----
    let pasted: Vec<std::sync::Arc<egui::ColorImage>> = ui.input(|i| i.events.iter().filter_map(|e| if let egui::Event::PasteImage(img) = e { Some(img.clone()) } else { None }).collect());
    for img in pasted {
        st.paste_n += 1;
        match super::attach::from_color_image(ui.ctx(), &img, st.paste_n) {
            Ok(a) => { st.attachments.push(a); st.focus_next = true; }
            Err(e) => st.attach_error = Some(e),
        }
    }
    // ---- Anhänge als Kacheln ----
    if !st.attachments.is_empty() {
        let mut remove = None;
        ui.horizontal_wrapped(|ui| {
            for (n, a) in st.attachments.iter().enumerate() {
                egui::Frame::new().fill(p.card).stroke(Stroke::new(1.0, p.border)).corner_radius(10).inner_margin(6).show(ui, |ui| {
                    ui.horizontal(|ui| {
                        if let Some(tex) = &a.thumb {
                            let s = tex.resolution_vec2();
                            let k = 44.0 / s.x.max(s.y).max(1.0);
                            ui.add(egui::Image::new((tex.id(), s * k)).corner_radius(6)).on_hover_ui(|ui| { ui.add(egui::Image::new((tex.id(), s * (240.0 / s.x.max(s.y).max(1.0))))); });
                        }
                        ui.vertical(|ui| {
                            let short: String = a.name.chars().take(22).collect();
                            ui.label(RichText::new(short).size(12.0));
                            ui.label(RichText::new(format!("{}×{} · {}", a.size.0, a.size.1, super::attach::human_size(a.bytes))).size(10.5).color(p.dim));
                        });
                        if ui.small_button("✕").on_hover_text(t("Entfernen", "Remove")).clicked() { remove = Some(n); }
                    });
                });
            }
        });
        if let Some(n) = remove { st.attachments.remove(n); }
        ui.add_space(4.0);
    }
    // ---- Wartende Nachrichten ----
    for (i, q) in info.queued.iter().enumerate() {
        ui.horizontal(|ui| {
            let short: String = q.lines().next().unwrap_or("").chars().take(70).collect();
            ui.label(RichText::new(format!("⏳ {}: {short}", t("wartet", "queued"))).size(12.0).color(p.dim));
            if ui.small_button("✕").on_hover_text(t("Entfernen", "Remove")).clicked() { actions.push(InputAction::RemoveQueued(i)); }
        });
    }
    if !info.queued.is_empty() { ui.add_space(4.0); }

    // ---- Limit-Hinweis (ab 80 %) bzw. roter Banner bei erreichtem Limit ----
    let blocked = super::usage::composer_banner(ui, info.limits);
    if let Some(n) = info.note {
        ui.label(RichText::new(n).size(11.5).color(p.yellow));
        ui.add_space(2.0);
    }

    // ---- Composer card ----
    let stroke = if focused { Stroke::new(1.0, p.accent.gamma_multiply(0.55)) } else { Stroke::new(1.0, p.border) };
    egui::Frame::new().fill(p.input_bg).stroke(stroke).corner_radius(18).inner_margin(egui::Margin { left: 16, right: 10, top: 12, bottom: 8 }).show(ui, |ui| {
        ui.set_width(ui.available_width());
        let hint = if info.running { t("Weiterschreiben – die Nachricht wird nach dieser Antwort gesendet …", "Keep typing – sent after this answer …") }
            else if info.chat_only { t("Schreib Claude eine Nachricht …", "Message Claude …") } else { t("Was soll Claude bauen? / für Befehle, @ für Dateien", "What should Claude build? / for commands, @ for files") };
        // Eingabefeld wächst mit dem Text bis etwa zur halben Fensterhöhe, danach scrollt es
        let grow_max = (ui.ctx().content_rect().height() * 0.5).max(220.0);
        let out = egui::ScrollArea::vertical().max_height(grow_max).stick_to_bottom(true).show(ui, |ui| {
            egui::TextEdit::multiline(&mut st.text)
                .id(edit_id)
                .lock_focus(true)
                .hint_text(hint)
                .desired_rows(1)
                .desired_width(f32::INFINITY)
                .frame(egui::Frame::NONE)
                .font(egui::TextStyle::Body)
                .show(ui)
        }).inner;
        if out.response.changed() { theme::note_text(&st.text); }
        if st.focus_next {
            out.response.request_focus();
            let end = egui::text::CCursor::new(st.text.chars().count());
            let mut s = out.state.clone();
            s.cursor.set_char_range(Some(egui::text::CCursorRange::one(end)));
            s.store(ui.ctx(), edit_id);
            st.focus_next = false;
        }
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 2.0;
            // „+“-Menü: Anhänge, Ordner, Slash-Befehle (Modus hat einen eigenen Chip)
            let plus = icons::button(ui, Icon::Plus, 26.0, t("Hinzufügen … (Bilder auch per Strg+V oder Ziehen)", "Add … (images also via Ctrl+V or drag & drop)"));
            egui::Popup::menu(&plus).width(240.0).show(|ui| {
                if ui.button(t("📎  Datei oder Bild anhängen …", "📎  Attach file or image …")).clicked() { actions.push(InputAction::AttachFile); ui.close(); }
                if !info.chat_only && ui.button(t("📁  Ordner hinzufügen …", "📁  Add folder …")).clicked() { actions.push(InputAction::AddDir); ui.close(); }
                if ui.button(t("/  Slash-Befehle", "/  Slash commands")).clicked() { st.text = "/".into(); st.focus_next = true; ui.close(); }
            });
            // Modell-Chip mit Popup
            let mr = chip(ui, &model_display_info(info), t("Modell, Denkaufwand und Verbindung (Strg+Shift+I)", "Model, effort and connection (Ctrl+Shift+I)"));
            let model_popup = egui::Popup::menu(&mr).width(320.0).close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside);
            if st.open_model { egui::Popup::open_id(ui.ctx(), model_popup.get_id()); st.open_model = false; }
            // Platz bis zum Fensterrand: das Menü öffnet dort, wo mehr Raum ist, und wird nie höher als das Fenster
            let screen = ui.ctx().content_rect();
            let space = (mr.rect.min.y - screen.min.y).max(screen.max.y - mr.rect.max.y) - 24.0;
            model_popup.show(|ui| model_menu(ui, st, info, &mut actions, space));
            // Modus-Chip mit Popup (im Chat-Modus ausgeblendet)
            if !info.chat_only {
                let label = format!("{} {}", super::settings_view::perm_icon(info.perm), perm_label(info.perm)).trim().to_string();
                let pr = colored_chip(ui, &label, mode_color(p, info.perm), t("Modus (Strg+Shift+M, Shift+Tab wechselt)", "Mode (Ctrl+Shift+M, Shift+Tab cycles)"));
                let mode_popup = egui::Popup::menu(&pr).width(340.0);
                if st.open_mode { egui::Popup::open_id(ui.ctx(), mode_popup.get_id()); st.open_mode = false; }
                mode_popup.show(|ui| mode_menu(ui, info, &mut actions));
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let (rect, r) = ui.allocate_exact_size(vec2(32.0, 32.0), Sense::click());
                let empty = st.text.trim().is_empty();
                if info.running {
                    ui.painter().circle_filled(rect.center(), 15.0, if r.hovered() { p.card_hover } else { p.card });
                    ui.painter().circle_stroke(rect.center(), 15.0, Stroke::new(1.0, p.border));
                    icons::paint(ui.painter(), Icon::Stop, rect.center(), 16.0, p.text);
                    if r.on_hover_text(t("Stoppen (Esc)", "Stop (Esc)")).clicked() { actions.push(InputAction::Stop); }
                } else {
                    let fill = if empty || blocked { p.accent.gamma_multiply(0.45) } else if r.hovered() { p.accent_hover } else { p.accent };
                    ui.painter().circle_filled(rect.center(), 15.0, fill);
                    icons::paint(ui.painter(), Icon::ArrowUp, rect.center(), 15.0, p.accent_text);
                    let tip = if blocked { t("Limit erreicht – Senden bis zum Reset gesperrt", "Limit reached – sending blocked until reset") } else { t("Senden (Enter)", "Send (Enter)") };
                    if r.on_hover_text(tip).clicked() { send = true; }
                }
                if info.context > 0 {
                    let model = if info.actual_model.is_empty() { info.model } else { info.actual_model };
                    let win = context_window(model, info.context);
                    let frac = (info.context as f32 / win as f32).clamp(0.0, 1.0);
                    let (rect, r) = ui.allocate_exact_size(vec2(26.0, 26.0), Sense::click());
                    super::usage::paint_ring(ui.painter(), rect.center(), 8.0, 2.4, frac, p.card_hover, if frac > 0.85 { p.red } else { p.accent });
                    if r.hovered() { ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand); }
                    if r.on_hover_text(format!("{}: {} / {} ({:.0} %)", t("Kontext", "Context"), i18n::tokens(info.context), i18n::tokens(win), frac * 100.0)).clicked() { actions.push(InputAction::OpenContext); }
                }
                if info.backend == &BackendKind::Cli || !info.limits.is_empty() {
                    super::usage::ring_button(ui, info.limits, 26.0);
                }
            });
        });
    });
    ui.add_space(4.0);
    ui.horizontal(|ui| {
        let full = ui.available_width();
        // links: Branch und Änderungen (Klick öffnet die Seitenleiste), rechts: Dateien
        if !info.chat_only {
            if let Some((branch, n)) = info.git {
                let txt = if n > 0 { format!("⎇ {branch} · {n} {}", t("geändert", "changed")) } else { format!("⎇ {branch}") };
                let r = ui.add(egui::Label::new(RichText::new(txt).size(11.0).color(if n > 0 { p.yellow } else { p.dim })).sense(Sense::click()));
                if r.on_hover_text(t("Änderungen anzeigen (Strg+Shift+D)", "Show changes (Ctrl+Shift+D)")).on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                    actions.push(InputAction::TogglePanel(super::side_panel::Tab::Changes));
                }
            }
        }
        let used = full - ui.available_width();
        let hint = if !info.chat_only && *info.perm != PermissionMode::Default {
            let on = if crate::ui::i18n::en() { "on" } else { "an" };
            (format!("{} {} {on}  ({})", super::settings_view::perm_icon(info.perm), perm_label(info.perm), t("Shift+Tab zum Wechseln", "Shift+Tab to cycle")), mode_color(p, info.perm))
        } else {
            if info.chat_only {
                (t("KI kann Fehler machen. Bitte überprüfe die Antworten.", "AI can make mistakes. Please double-check answers.").to_string(), p.dim)
            } else {
                (t("Enter senden · Shift+Enter neue Zeile · / Befehle · @ Dateien", "Enter send · Shift+Enter new line · / commands · @ files").to_string(), p.dim)
            }
        };
        let g = ui.painter().layout_no_wrap(hint.0.clone(), FontId::proportional(11.0), hint.1);
        let left = ((full - g.size().x) / 2.0 - used).max(8.0);
        ui.add_space(left);
        ui.label(RichText::new(hint.0).size(11.0).color(hint.1));
        if !info.chat_only {
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let r = ui.add(egui::Label::new(RichText::new(t("🗀 Dateien", "🗀 Files")).size(11.0).color(p.dim)).sense(Sense::click()));
                if r.on_hover_text(t("Dateibaum des Projekts", "Project file tree")).on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                    actions.push(InputAction::TogglePanel(super::side_panel::Tab::Files));
                }
            });
        }
    });

    // Slash-Befehle (z. B. /usage) gehen auch bei erreichtem Limit
    if send && blocked && !st.text.trim_start().starts_with('/') { send = false; }
    // Während Claude arbeitet, wird die Nachricht eingereiht (geht nach dem Turn raus)
    if send {
        let tx = st.text.trim().to_string();
        st.text.clear();
        st.dismissed = None;
        st.hist_pos = None;
        if !tx.is_empty() || !st.attachments.is_empty() { st.remember(&tx); actions.push(InputAction::Send(tx)); }
    }
    actions
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn at_token_detection() {
        assert_eq!(at_token("fix @src/ma"), Some("src/ma"));
        assert_eq!(at_token("@"), Some(""));
        assert_eq!(at_token("fix @src "), None);
        assert_eq!(at_token("mail a@b"), None);
    }
    #[test]
    fn model_labels() {
        assert_eq!(model_label("sonnet"), "Sonnet");
        assert_eq!(model_label("claude-opus-5-5"), "Opus 5.5");
    }
}

// change 001 - Eingabeleiste mit Slash-Palette, Modell-, Backend- und Permission-Auswahl
// change 002 - Neu: schlanke Claude-Eingabe, Befehls-Palette mit Beschreibung und Tab, @Datei-Vorschlaege, Chips, runder Senden-Button, Kontext-Ring

#[cfg(test)]
mod walk_tests {
    #[test]
    fn walk_project() {
        let files = super::walk(std::path::Path::new("."), 20_000);
        assert!(files.iter().any(|f| f == "src/main.rs"), "{:?}", &files[..files.len().min(5)]);
        let st = super::InputState::default();
        st.files.lock().unwrap().files = files;
        assert!(!st.file_hits("chat").is_empty());
        assert!(!st.file_hits("").is_empty());
    }
}
// change 003 - Limit-Banner ueber dem Composer, Senden bei erreichtem Limit gesperrt, Nutzungsring, Kontextfenster je Modell
// change 004 - Modell-Popup mit Suche, weiteren Modellen, Denkaufwand und Verbindung - Modus-Popup farbig mit Ziffernwahl - Plus-Menue - Modus-Hinweis unter dem Composer
// change 005 - Angeheftete Todo-Liste, Warteschlange fuer Nachrichten waehrend Claude arbeitet, Prompt-Verlauf mit Pfeiltasten
// change 006 - Bild-Anhaenge mit Vorschau-Kacheln, Einfuegen per Strg+V, Hinweis beim Bearbeiten einer frueheren Nachricht
// change 007 - Branch und Aenderungen unter dem Composer, Dateien-Knopf, Dateiliste fuer den Dateibaum
// change 008 - Modell-Menue mit Gruppen fuer andere Anbieter, Modelle laden, Chip mit Anbieter-Kuerzel
// change 009 - Modell-Menue mit Codex und Antigravity: Standard, bekannte Modelle, eigenes Modell per Suche
// change 010 - Hinweis unter dem Eingabefeld im Chat-Modus: KI kann Fehler machen
// change 011 - Modell-Menue uebersichtlicher: aufklappbare Gruppen je Anbieter mit aktivem Modell, scrollbare Liste mit Hoehe bis zum Fensterrand
// change 012 - Shift+Enter fuegt eine neue Zeile ein statt zu senden
// change 013 - Denkaufwand als Schieberegler mit wandernder Farbe, Beschreibung und weich gleitendem Regler
// change 014 - Modus-Auswahl aus dem Plus-Menue entfernt: doppelt zum Modus-Chip
// change 015 - Skills im Slash-Menue: Claude CLI und Claude Desktop App mit Herkunft und Beschreibung, lange Beschreibungen gekuerzt mit Tooltip
// change 016 - Eingabetext meldet CJK-Zeichen fuer das Nachladen der Schriften
// change 017 - Eingabefeld waechst bis zur halben Fensterhoehe
