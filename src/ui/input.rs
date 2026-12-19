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

pub const MODELS: &[&str] = &["opus", "sonnet", "haiku", "claude-opus-5-5", "claude-sonnet-5-5", "claude-haiku-5-5"];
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
}

pub enum InputAction {
    Send(String),
    Stop,
    OpenModel,
    OpenPermissions,
    OpenContext,
    SetBackend(BackendKind),
}

pub struct InputInfo<'a> {
    pub extra_slash: &'a [String],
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
    /// Anzahl wartender Nachrichten.
    pub queued: usize,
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
        for s in info.extra_slash {
            let n = if s.starts_with('/') { s.clone() } else { format!("/{s}") };
            if commands::find(&n).is_none() && subseq(&n.to_lowercase(), &q) && !v.iter().any(|x| matches!(x, Sugg::Cmd { name, .. } if *name == n)) {
                v.push(Sugg::Cmd { name: n, args: "", desc: t("Claude CLI Befehl", "Claude CLI command").into() });
            }
        }
        // exact/prefix matches first
        v.sort_by_key(|s| match s { Sugg::Cmd { name, .. } => if name.starts_with(&q) { 0 } else { 1 }, _ => 2 });
        v.truncate(9);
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
            if !sugg.is_empty() {
                if i.consume_key(Modifiers::NONE, Key::ArrowDown) { st.sel = (st.sel + 1) % sugg.len(); }
                if i.consume_key(Modifiers::NONE, Key::ArrowUp) { st.sel = (st.sel + sugg.len() - 1) % sugg.len(); }
                if i.consume_key(Modifiers::NONE, Key::Tab) { apply = Some(st.sel); }
                if i.consume_key(Modifiers::NONE, Key::Enter) { apply = Some(st.sel); run_cmd = true; }
                if i.consume_key(Modifiers::NONE, Key::Escape) { st.dismissed = Some(st.text.clone()); }
            } else if i.consume_key(Modifiers::NONE, Key::Enter) {
                send = true;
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
                        ui.painter().text(pos2(rect.min.x + 200.0f32.max(w + 90.0), rect.center().y), Align2::LEFT_CENTER, desc, FontId::proportional(12.5), p.dim);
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
        let hint = if info.chat_only { t("Schreib Claude eine Nachricht …", "Message Claude …") } else { t("Was soll Claude bauen? / für Befehle, @ für Dateien", "What should Claude build? / for commands, @ for files") };
        let out = egui::ScrollArea::vertical().max_height(220.0).stick_to_bottom(true).show(ui, |ui| {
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
            if chip(ui, &model_label(info.model), t("Modell wählen (/model)", "Choose model (/model)")).clicked() { actions.push(InputAction::OpenModel); }
            if !info.chat_only && chip(ui, perm_label(info.perm), t("Berechtigungen (/permissions)", "Permissions (/permissions)")).clicked() { actions.push(InputAction::OpenPermissions); }
            let br = chip(ui, backend_label(info.backend), t("Verbindung: Abo über Claude CLI oder API-Key", "Connection: plan via Claude CLI or API key"));
            egui::Popup::menu(&br).show(|ui| {
                for b in [BackendKind::Cli, BackendKind::Api] {
                    if ui.selectable_label(*info.backend == b, backend_label(&b)).clicked() { actions.push(InputAction::SetBackend(b)); ui.close(); }
                }
            });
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
    ui.vertical_centered(|ui| {
        ui.label(RichText::new(t("Enter senden · Shift+Enter neue Zeile · / Befehle · @ Dateien", "Enter send · Shift+Enter new line · / commands · @ files")).size(11.0).color(p.dim));
    });

    // Slash-Befehle (z. B. /usage) gehen auch bei erreichtem Limit
    if send && blocked && !st.text.trim_start().starts_with('/') { send = false; }
    if send && !info.running {
        let tx = st.text.trim().to_string();
        st.text.clear();
        st.dismissed = None;
        if !tx.is_empty() { actions.push(InputAction::Send(tx)); }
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
