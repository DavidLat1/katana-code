//! Chat-Ansicht: virtualisierte Nachrichtenliste mit gecachtem Markdown, Tool-Karten, Diff, Thinking, Permission-Karte.
use super::i18n::t as tr;
use super::icons::{self, Icon};
use super::theme::{self, pal_ui, Palette};
use crate::core::Block;

use egui::{Color32, FontFamily, FontId, RichText, Sense, Stroke, UiBuilder, Vec2};
use std::collections::HashMap;

use super::markdown::{parse_md, render_nodes, Node};

/// Offene Berechtigungsanfrage (aus UiEvent::PermissionRequest).
#[derive(Clone, Debug)]
pub struct PermissionView {
    pub id: String,
    pub tool: String,
    pub input: serde_json::Value,
}

#[derive(Clone, Debug)]
pub enum ChatAction {
    /// Eigene Nachricht (Block-Index) bearbeiten und ab dort neu senden.
    Edit(usize),
    /// Erweiterte Antwort (Begründung, geänderter Input, „nicht mehr fragen“) und ggf. neuer Modus danach.
    Reply(crate::core::PermissionReply, Option<crate::core::PermissionMode>),
    /// Send this text (suggestion chip).
    Suggest(String),
    /// Re-send the last user message.
    Retry,
}

// ---------------------------------------------------------------- Markdown

struct MdEntry {
    len: usize,
    key: (bool, i32),
    nodes: Vec<Node>,
}

// ---------------------------------------------------------------- State

pub struct ChatState {
    heights: Vec<f32>,
    extra_h: f32,
    open: HashMap<usize, bool>,
    md: HashMap<usize, MdEntry>,
    last_w: f32,
    pub font_size: f32,
    session_key: String,
    /// Chat mode (no project) changes greeting and suggestions.
    pub chat_only: bool,
    streaming_since: Option<f64>,
    /// Scroll offset to apply on the next frame (jump-to-bottom button).
    jump_to: Option<f32>,
    /// Zustand der offenen Rückfrage-Karte.
    card: CardState,
    /// Turn-Statistik: (Blockanzahl am Turn-Ende, Dauer ms, Output-Tokens, Kosten USD).
    pub turn_stats: Vec<(usize, u64, u64, f64)>,
    /// Aufgeklappte Gruppen von Tool-Aufrufen (Index des ersten Aufrufs).
    groups_open: std::collections::HashSet<usize>,
    /// Denkblöcke: Beginn und Dauer in Sekunden (nur für live gesehene Blöcke).
    thinking: HashMap<usize, (f64, Option<f64>)>,
}

/// Eingaben auf der Rückfrage-Karte (Feedback-Text, gewählte Optionen).
#[derive(Default)]
pub struct CardState {
    id: String,
    feedback: String,
    show_feedback: bool,
    pub feedback_focused: bool,
    /// AskUserQuestion: je Frage die gewählten Optionen und ein Freitext.
    picks: HashMap<usize, Vec<usize>>,
    other: HashMap<usize, String>,
    plan_md: Option<(usize, Vec<Node>)>,
}

impl Default for ChatState {
    fn default() -> Self {
        Self { groups_open: Default::default(), thinking: Default::default(), heights: Vec::new(), extra_h: 0.0, open: HashMap::new(), md: HashMap::new(), last_w: 0.0, font_size: 15.0, session_key: String::new(), chat_only: false, streaming_since: None, jump_to: None, card: CardState::default(), turn_stats: vec![] }
    }
}

impl ChatState {
    /// Beim Wechsel der Session aufrufen (leert Caches).
    pub fn set_session(&mut self, key: &str) {
        if self.session_key != key {
            self.session_key = key.to_owned();
            self.reset();
        }
    }
    pub fn reset(&mut self) {
        self.heights.clear();
        self.open.clear();
        self.md.clear();
        self.groups_open.clear();
        self.thinking.clear();
    }
}

fn truncate_lines(s: &str, max_lines: usize, max_bytes: usize) -> (&str, bool) {
    let mut end = s.len().min(max_bytes);
    while !s.is_char_boundary(end) { end -= 1; }
    let mut cut = end < s.len();
    let mut n = 0;
    for (i, c) in s.char_indices() {
        if i >= end { break; }
        if c == '\n' {
            n += 1;
            if n >= max_lines { end = i; cut = true; break; }
        }
    }
    (&s[..end], cut)
}

// ---------------------------------------------------------------- Show

const GAP: f32 = 18.0;

/// Gruppen aus mindestens zwei aufeinanderfolgenden, fertigen Tool-Aufrufen: je Block der Index des ersten Aufrufs.
pub fn tool_groups(blocks: &[Block]) -> Vec<Option<usize>> {
    let mut out = vec![None; blocks.len()];
    let done = |b: &Block| matches!(b, Block::Tool { output: Some(_), name, .. } if name != "TodoWrite" && name != "Task" && name != "Agent");
    let mut i = 0;
    while i < blocks.len() {
        if done(&blocks[i]) {
            let mut j = i;
            while j < blocks.len() && done(&blocks[j]) { j += 1; }
            if j - i >= 2 { for k in i..j { out[k] = Some(i); } }
            i = j;
        } else { i += 1; }
    }
    out
}

/// Zusammenfassung einer Gruppe: „3 Dateien gelesen · 2 bearbeitet · 1 Befehl“ und Anzahl Fehler.
pub fn group_summary(blocks: &[Block]) -> (String, usize) {
    let (mut read, mut edit, mut cmd, mut search, mut web, mut other, mut err) = (0, 0, 0, 0, 0, 0, 0);
    for b in blocks {
        if let Block::Tool { name, is_error, .. } = b {
            if *is_error { err += 1; }
            match name.as_str() {
                "Read" => read += 1,
                "Edit" | "MultiEdit" | "Write" | "NotebookEdit" => edit += 1,
                "Bash" => cmd += 1,
                "Grep" | "Glob" => search += 1,
                "WebFetch" | "WebSearch" => web += 1,
                _ => other += 1,
            }
        }
    }
    let n = |c: usize, one: (&'static str, &'static str), many: (&'static str, &'static str)| -> Option<String> {
        if c == 0 { return None; }
        let (de, en) = if c == 1 { one } else { many };
        Some(format!("{c} {}", tr(de, en)))
    };
    let parts: Vec<String> = [
        n(read, ("Datei gelesen", "file read"), ("Dateien gelesen", "files read")),
        n(edit, ("Datei bearbeitet", "file edited"), ("Dateien bearbeitet", "files edited")),
        n(cmd, ("Befehl", "command"), ("Befehle", "commands")),
        n(search, ("Suche", "search"), ("Suchen", "searches")),
        n(web, ("Webseite", "web page"), ("Webseiten", "web pages")),
        n(other, ("Werkzeug", "tool"), ("Werkzeuge", "tools")),
    ].into_iter().flatten().collect();
    (parts.join(" · "), err)
}

/// Was passiert gerade? Aus dem letzten offenen Tool-Aufruf, z. B. „Liest src/main.rs“.
pub fn live_status(blocks: &[Block]) -> Option<String> {
    match blocks.last()? {
        Block::Tool { name, input, output: None, .. } => {
            let s = tool_summary(name, input);
            let s: String = s.lines().next().unwrap_or("").chars().take(70).collect();
            let verb = match name.as_str() {
                "Read" => tr("Liest", "Reading"),
                "Edit" | "MultiEdit" | "Write" | "NotebookEdit" => tr("Bearbeitet", "Editing"),
                "Bash" => tr("Führt aus:", "Running"),
                "Grep" | "Glob" => tr("Sucht nach", "Searching for"),
                "WebFetch" => tr("Ruft ab:", "Fetching"),
                "WebSearch" => tr("Sucht im Web nach", "Searching the web for"),
                "Task" | "Agent" => tr("Subagent:", "Subagent:"),
                _ => return Some(format!("{name} {s}").trim().to_string()),
            };
            Some(format!("{verb} {s}").trim().to_string())
        }
        Block::Thinking(_) => Some(tr("Denkt nach", "Thinking").to_string()),
        _ => None,
    }
}
const COL_MAX: f32 = 780.0;

/// Tool-Aufrufe von Subagents je Task-Aufruf (id -> [(Tool, Input)]).
pub type Subs = HashMap<String, Vec<(String, serde_json::Value)>>;

pub fn show(ui: &mut egui::Ui, st: &mut ChatState, blocks: &[Block], streaming: bool, perm: Option<&PermissionView>, subs: &Subs) -> Vec<ChatAction> {
    st.streaming_since = if streaming { st.streaming_since.or(Some(ui.input(|i| i.time))) } else { None };
    let mut actions = Vec::new();
    let avail = ui.available_width();
    let col_w = (avail - 40.0).clamp(200.0, COL_MAX).round();
    let x_off = ((avail - col_w) / 2.0).max(0.0);
    if (avail - st.last_w).abs() > 1.0 {
        st.last_w = avail;
    }
    if st.heights.len() > blocks.len() { st.heights.truncate(blocks.len()); }
    st.heights.resize(blocks.len(), 90.0);
    st.md.retain(|k, _| *k < blocks.len());

    if blocks.is_empty() && perm.is_none() {
        empty_state(ui, st, &mut actions);
        return actions;
    }

    let style_key = (ui.visuals().dark_mode, (st.font_size * 10.0) as i32);
    let mut dirty = false;
    let groups = tool_groups(blocks);
    let hidden = |st: &ChatState, i: usize| groups[i].is_some_and(|g| g != i && !st.groups_open.contains(&g));
    let status = live_status(blocks);
    let mut area = egui::ScrollArea::vertical().auto_shrink([false, false]).stick_to_bottom(true);
    if let Some(off) = st.jump_to.take() { area = area.vertical_scroll_offset(off); }
    let out = area
        .show_viewport(ui, |ui, viewport| {
            let n_extra = if perm.is_some() || streaming { 1 } else { 0 };
            let total: f32 = (0..blocks.len()).map(|i| if hidden(st, i) { 0.0 } else { st.heights[i] + GAP }).sum::<f32>() + if n_extra > 0 { st.extra_h + GAP } else { 0.0 } + 24.0;
            ui.set_min_height(total);
            ui.set_min_width(avail);
            let origin = ui.min_rect().min;
            let mut y = 12.0f32;
            let (vmin, vmax) = (viewport.min.y - 400.0, viewport.max.y + 400.0);
            for i in 0..blocks.len() {
                if hidden(st, i) { st.heights[i] = 0.0; continue; }
                let h = st.heights[i];
                if y + h >= vmin && y <= vmax {
                    let min = egui::pos2(theme::snap(ui, origin.x + x_off), theme::snap(ui, origin.y + y));
                    let rect = egui::Rect::from_min_size(min, Vec2::new(col_w, 10.0));
                    let mut child = ui.new_child(UiBuilder::new().max_rect(rect).layout(egui::Layout::top_down(egui::Align::Min)));
                    child.set_width(col_w);
                    let mut show_block = true;
                    if groups[i] == Some(i) {
                        // Kopfzeile der Gruppe; zugeklappt ersetzt sie alle Karten
                        let len = groups[i..].iter().take_while(|g| **g == Some(i)).count();
                        let open = st.groups_open.contains(&i);
                        if group_header(&mut child, i, &blocks[i..i + len], open) {
                            if open { st.groups_open.remove(&i); } else { st.groups_open.insert(i); }
                            dirty = true;
                        }
                        if open { child.add_space(6.0); } else { show_block = false; }
                    }
                    if show_block {
                        render_block(&mut child, st, i, &blocks[i], style_key, streaming && i + 1 == blocks.len(), &blocks[..], subs, &mut actions);
                    }
                    let nh = child.min_rect().height().max(8.0);
                    if (nh - h).abs() > 0.5 { st.heights[i] = nh; dirty = true; }
                }
                y += st.heights[i] + GAP;
            }
            if n_extra > 0 {
                let min = egui::pos2(theme::snap(ui, origin.x + x_off), theme::snap(ui, origin.y + y));
                let rect = egui::Rect::from_min_size(min, Vec2::new(col_w, 10.0));
                let mut child = ui.new_child(UiBuilder::new().max_rect(rect));
                child.set_width(col_w);
                if let Some(pv) = perm {
                    if st.card.id != pv.id { st.card = CardState { id: pv.id.clone(), ..Default::default() }; }
                    let fs = st.font_size;
                    permission_card(&mut child, &mut st.card, pv, fs, &mut actions);
                } else {
                    working_indicator(&mut child, st.streaming_since, status.as_deref());
                }
                let nh = child.min_rect().height();
                if (nh - st.extra_h).abs() > 0.5 { st.extra_h = nh; dirty = true; }
            }
        });

    // Hochgescrollt: kein Auto-Scroll; runder Knopf bzw. während einer Antwort die Pille „Neue Antwort“
    let max_off = (out.content_size.y - out.inner_rect.height()).max(0.0);
    let away = max_off - out.state.clamped_offset().y;
    if away > 120.0 && streaming {
        let p = pal_ui(ui);
        let label = tr("Neue Antwort", "New reply");
        let g = ui.painter().layout_no_wrap(label.to_string(), egui::FontId::proportional(12.5), p.text);
        let size = Vec2::new(g.size().x + 44.0, 32.0);
        let c = egui::pos2(theme::snap(ui, out.inner_rect.center().x), theme::snap(ui, out.inner_rect.max.y - 30.0));
        let rect = egui::Rect::from_center_size(c, size);
        let r = ui.interact(rect, ui.make_persistent_id("kt_new_reply"), Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand);
        let painter = ui.painter();
        painter.rect_filled(rect.translate(Vec2::new(0.0, 2.0)), 16, egui::Color32::from_black_alpha(40));
        painter.rect_filled(rect, 16, if r.hovered() { p.card_hover } else { p.card });
        painter.rect_stroke(rect, 16, Stroke::new(1.0, p.border), egui::StrokeKind::Inside);
        icons::paint(painter, Icon::ArrowDown, egui::pos2(rect.min.x + 18.0, c.y), 13.0, p.accent);
        painter.galley(egui::pos2(rect.min.x + 30.0, c.y - g.size().y / 2.0), g, p.text);
        if r.clicked() { st.jump_to = Some(max_off); ui.ctx().request_repaint(); }
    } else if away > 120.0 {
        let p = pal_ui(ui);
        let c = egui::pos2(theme::snap(ui, out.inner_rect.center().x), theme::snap(ui, out.inner_rect.max.y - 30.0));
        let rect = egui::Rect::from_center_size(c, Vec2::splat(36.0));
        let r = ui.interact(rect, ui.make_persistent_id("kt_to_bottom"), Sense::click())
            .on_hover_text(tr("Zur neuesten Nachricht", "Jump to latest"))
            .on_hover_cursor(egui::CursorIcon::PointingHand);
        let painter = ui.painter();
        painter.circle_filled(c + Vec2::new(0.0, 2.0), 18.0, egui::Color32::from_black_alpha(40));
        painter.circle_filled(c, 18.0, if r.hovered() { p.card_hover } else { p.card });
        painter.circle_stroke(c, 18.0, Stroke::new(1.0, p.border));
        icons::paint(painter, Icon::ArrowDown, c, 16.0, p.text);
        if r.clicked() {
            st.jump_to = Some(max_off);
            ui.ctx().request_repaint();
        }
    }
    if dirty { ui.ctx().request_repaint(); }
    actions
}

/// Kopfzeile einer Gruppe von Tool-Aufrufen. Gibt true bei Klick zurück.
fn group_header(ui: &mut egui::Ui, idx: usize, run: &[Block], open: bool) -> bool {
    let p = pal_ui(ui);
    let (txt, err) = group_summary(run);
    let r = ui.horizontal(|ui| {
        let (rect, _) = ui.allocate_exact_size(Vec2::splat(16.0), Sense::hover());
        icons::paint(ui.painter(), if open { Icon::ChevronDown } else { Icon::ChevronRight }, rect.center(), 13.0, p.dim);
        ui.label(RichText::new(txt).size(13.0).color(p.dim));
        if err > 0 { ui.label(RichText::new(format!("· {err} {}", tr("Fehler", "errors"))).size(13.0).color(p.red)); }
    }).response;
    let click = ui.interact(r.rect, egui::Id::unique(("kt_group_head", idx)), Sense::click());
    if click.hovered() { ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand); }
    click.clicked()
}

fn working_indicator(ui: &mut egui::Ui, since: Option<f64>, status: Option<&str>) {
    let p = pal_ui(ui);
    let now = ui.input(|i| i.time);
    const FRAMES: [&str; 6] = ["·", "✢", "✳", "✶", "✻", "✽"];
    let f = FRAMES[((now * 8.0) as usize) % FRAMES.len()];
    let verbs_de = ["Denkt nach", "Arbeitet", "Tüftelt", "Analysiert", "Schreibt"];
    let verbs_en = ["Thinking", "Working", "Tinkering", "Analyzing", "Writing"];
    let secs = since.map(|s| (now - s).max(0.0) as u64).unwrap_or(0);
    let i = ((secs / 4) as usize) % verbs_de.len();
    ui.horizontal(|ui| {
        ui.label(RichText::new(f).size(18.0).color(p.accent));
        let verb = status.map(String::from).unwrap_or_else(|| (if super::i18n::en() { verbs_en[i] } else { verbs_de[i] }).to_string());
        ui.add(egui::Label::new(RichText::new(format!("{verb} …")).color(p.accent)).truncate());
        ui.label(RichText::new(format!("{secs}s · {}", tr("Esc zum Stoppen", "Esc to stop"))).size(12.0).color(p.dim));
    });
    ui.ctx().request_repaint_after(std::time::Duration::from_millis(120));
}

fn empty_state(ui: &mut egui::Ui, st: &ChatState, actions: &mut Vec<ChatAction>) {
    let p = pal_ui(ui);
    let hour = super::i18n::local_hour();
    let greet = match hour { 5..=10 => tr("Guten Morgen", "Good morning"), 11..=17 => tr("Hallo", "Hello"), _ => tr("Guten Abend", "Good evening") };
    let sugg: [(&str, &str); 4] = if st.chat_only {
        [
            (tr("Erkläre mir ein Konzept einfach", "Explain a concept simply"), tr("Erkläre mir einfach und mit Beispiel, wie ", "Explain simply and with an example how ")),
            (tr("Hilf mir beim Formulieren", "Help me write something"), tr("Hilf mir, diesen Text klarer zu formulieren: ", "Help me phrase this more clearly: ")),
            (tr("Brainstorming", "Brainstorm ideas"), tr("Lass uns Ideen sammeln für ", "Let's brainstorm ideas for ")),
            (tr("Vergleiche zwei Optionen", "Compare two options"), tr("Vergleiche Vor- und Nachteile von ", "Compare the pros and cons of ")),
        ]
    } else {
        [
            (tr("Erkläre mir dieses Projekt", "Explain this project"), tr("Gib mir einen Überblick über dieses Projekt: Aufbau, wichtigste Dateien und wie man es startet.", "Give me an overview of this project: structure, key files and how to run it.")),
            (tr("Finde und behebe Bugs", "Find and fix bugs"), tr("Suche in diesem Projekt nach Bugs und behebe die wichtigsten.", "Look for bugs in this project and fix the most important ones.")),
            (tr("Schreibe Tests", "Write tests"), tr("Schreibe sinnvolle Tests für die wichtigsten Funktionen und führe sie aus.", "Write meaningful tests for the most important functions and run them.")),
            (tr("CLAUDE.md erstellen", "Create CLAUDE.md"), "/init"),
        ]
    };
    ui.vertical_centered(|ui| {
        ui.add_space((ui.available_height() * 0.28).max(20.0));
        let (rect, _) = ui.allocate_exact_size(egui::vec2(40.0, 40.0), Sense::hover());
        icons::paint(ui.painter(), Icon::Sparkle, rect.center(), 34.0, p.accent);
        ui.add_space(8.0);
        ui.label(RichText::new(greet).font(FontId::new(34.0, theme::serif())).color(p.text));
        ui.add_space(4.0);
        let sub = if st.chat_only { tr("Worüber möchtest du sprechen?", "What would you like to talk about?") } else { tr("Was bauen wir heute?", "What are we building today?") };
        ui.label(RichText::new(sub).size(15.0).color(p.dim));
        ui.add_space(22.0);
        let w = (ui.available_width() - 40.0).clamp(280.0, 640.0);
        ui.allocate_ui(egui::vec2(w, 120.0), |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = egui::vec2(8.0, 8.0);
                for (label, text) in sugg {
                    let b = egui::Button::new(RichText::new(label).size(13.0).color(p.text)).fill(p.card).stroke(Stroke::new(1.0, p.border)).corner_radius(18).min_size(egui::vec2(0.0, 34.0));
                    if ui.add(b).clicked() { actions.push(ChatAction::Suggest(text.to_string())); }
                }
            });
        });
    });
}

fn reply(id: &str, allow: bool) -> crate::core::PermissionReply {
    crate::core::PermissionReply { id: id.to_string(), allow, ..Default::default() }
}

/// Tastatur für die offene Karte (vor dem Composer abfragen): 1/2/3, Enter = Ja, Esc = Nein.
/// `composer_empty`: nur dann gehören Ziffern und Enter der Karte.
pub fn permission_keys(ctx: &egui::Context, st: &mut ChatState, pv: &PermissionView, composer_empty: bool) -> Option<ChatAction> {
    use egui::{Key, Modifiers};
    if st.card.id != pv.id || st.card.feedback_focused { return None; }
    let esc = ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape));
    if esc {
        return Some(match pv.tool.as_str() {
            "ExitPlanMode" => ChatAction::Reply(crate::core::PermissionReply { message: Some("The user wants to keep planning.".into()), ..reply(&pv.id, false) }, None),
            _ => ChatAction::Reply(reply(&pv.id, false), None),
        });
    }
    if !composer_empty || pv.tool == "AskUserQuestion" { return None; }
    let (k1, k2, k3, enter) = ctx.input_mut(|i| (
        i.consume_key(Modifiers::NONE, Key::Num1), i.consume_key(Modifiers::NONE, Key::Num2),
        i.consume_key(Modifiers::NONE, Key::Num3), i.consume_key(Modifiers::NONE, Key::Enter)));
    match pv.tool.as_str() {
        "ExitPlanMode" => {
            if k1 || enter { return Some(ChatAction::Reply(reply(&pv.id, true), Some(crate::core::PermissionMode::AcceptEdits))); }
            if k2 { return Some(ChatAction::Reply(reply(&pv.id, true), Some(crate::core::PermissionMode::Default))); }
            if k3 { st.card.show_feedback = true; }
        }
        _ => {
            if k1 || enter { return Some(ChatAction::Reply(reply(&pv.id, true), None)); }
            if k2 { return Some(ChatAction::Reply(crate::core::PermissionReply { remember: true, ..reply(&pv.id, true) }, None)); }
            if k3 { st.card.show_feedback = true; }
        }
    }
    None
}

/// Nummerierte Auswahlzeile der Karte.
fn card_option(ui: &mut egui::Ui, n: usize, label: &str, primary: bool) -> bool {
    let p = pal_ui(ui);
    let (rect, r) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 32.0), Sense::click());
    let fill = if primary && r.hovered() { p.accent_hover } else if primary { p.accent } else if r.hovered() { p.card_hover } else { p.bg };
    ui.painter().rect_filled(rect, 8, fill);
    if !primary { ui.painter().rect_stroke(rect, 8, Stroke::new(1.0, p.border), egui::StrokeKind::Inside); }
    let col = if primary { p.accent_text } else { p.text };
    ui.painter().text(rect.min + Vec2::new(12.0, 16.0), egui::Align2::LEFT_CENTER, format!("{n}"), FontId::monospace(12.5), col.gamma_multiply(0.7));
    ui.painter().text(rect.min + Vec2::new(32.0, 16.0), egui::Align2::LEFT_CENTER, label, FontId::proportional(13.5), col);
    if r.hovered() { ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand); }
    ui.add_space(4.0);
    r.clicked()
}

/// Feedback-Zeile („Nein, und Claude sagen, was anders gemacht werden soll“).
fn feedback_box(ui: &mut egui::Ui, cs: &mut CardState, hint: &str) -> bool {
    let r = ui.add(egui::TextEdit::multiline(&mut cs.feedback).hint_text(hint).desired_rows(2).desired_width(f32::INFINITY));
    if cs.show_feedback && !cs.feedback_focused && cs.feedback.is_empty() { r.request_focus(); }
    cs.feedback_focused = r.has_focus();
    let send = r.has_focus() && ui.input_mut(|i| i.consume_key(egui::Modifiers::COMMAND, egui::Key::Enter));
    ui.horizontal(|ui| {
        let b = theme::primary_button(ui, tr("Senden", "Send")).clicked();
        ui.label(RichText::new(tr("Strg+Enter", "Ctrl+Enter")).size(11.0).color(pal_ui(ui).dim));
        b
    }).inner || send
}

fn permission_card(ui: &mut egui::Ui, cs: &mut CardState, pv: &PermissionView, fs: f32, actions: &mut Vec<ChatAction>) {
    let p = pal_ui(ui);
    egui::Frame::new()
        .fill(p.card)
        .stroke(Stroke::new(1.5, p.accent))
        .corner_radius(12)
        .inner_margin(14)
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            match pv.tool.as_str() {
                "ExitPlanMode" => plan_card(ui, cs, pv, fs, actions),
                "AskUserQuestion" => question_card(ui, cs, pv, actions),
                _ => tool_permission_card(ui, cs, pv, fs, actions),
            }
        });
}

/// Plan bestätigen: gerendertes Markdown + drei Antworten.
fn plan_card(ui: &mut egui::Ui, cs: &mut CardState, pv: &PermissionView, fs: f32, actions: &mut Vec<ChatAction>) {
    let p = pal_ui(ui);
    ui.label(RichText::new(tr("Claude hat einen Plan erstellt", "Claude has a plan")).strong().color(p.accent));
    ui.add_space(6.0);
    let plan = pv.input.get("plan").and_then(|v| v.as_str()).unwrap_or("");
    if cs.plan_md.as_ref().map_or(true, |(l, _)| *l != plan.len()) { cs.plan_md = Some((plan.len(), parse_md(plan, p, fs))); }
    egui::Frame::new().fill(p.bg).corner_radius(8).inner_margin(12).show(ui, |ui| {
        ui.set_width(ui.available_width());
        egui::ScrollArea::vertical().max_height(360.0).auto_shrink([false, true]).show(ui, |ui| {
            if let Some((_, nodes)) = &cs.plan_md { render_nodes(ui, nodes, p, usize::MAX); }
        });
    });
    ui.add_space(8.0);
    ui.label(RichText::new(tr("Möchtest du fortfahren?", "Would you like to proceed?")).color(p.dim));
    ui.add_space(4.0);
    if card_option(ui, 1, tr("Ja, Edits automatisch annehmen", "Yes, and auto-accept edits"), true) {
        actions.push(ChatAction::Reply(reply(&pv.id, true), Some(crate::core::PermissionMode::AcceptEdits)));
    }
    if card_option(ui, 2, tr("Ja, jede Änderung bestätigen", "Yes, and manually approve edits"), false) {
        actions.push(ChatAction::Reply(reply(&pv.id, true), Some(crate::core::PermissionMode::Default)));
    }
    if card_option(ui, 3, tr("Nein, weiter planen", "No, keep planning"), false) { cs.show_feedback = !cs.show_feedback; }
    if cs.show_feedback && feedback_box(ui, cs, tr("Was soll Claude am Plan ändern?", "What should Claude change in the plan?")) {
        let msg = if cs.feedback.trim().is_empty() { "The user wants to keep planning.".to_string() } else { cs.feedback.trim().to_string() };
        actions.push(ChatAction::Reply(crate::core::PermissionReply { message: Some(msg), ..reply(&pv.id, false) }, None));
    }
    ui.label(RichText::new(tr("1 / 2 / 3 wählen · Esc weiter planen", "1 / 2 / 3 to choose · Esc keep planning")).size(11.0).color(p.dim));
}

/// AskUserQuestion: Frage(n) mit Options-Buttons und „Andere …“.
fn question_card(ui: &mut egui::Ui, cs: &mut CardState, pv: &PermissionView, actions: &mut Vec<ChatAction>) {
    let p = pal_ui(ui);
    let qs = pv.input.get("questions").and_then(|v| v.as_array()).cloned().unwrap_or_default();
    ui.label(RichText::new(tr("Claude hat eine Frage", "Claude has a question")).strong().color(p.accent));
    for (qi, q) in qs.iter().enumerate() {
        ui.add_space(8.0);
        let header = q.get("header").and_then(|v| v.as_str()).unwrap_or("");
        if !header.is_empty() { ui.label(RichText::new(header).size(11.5).color(p.dim)); }
        ui.label(RichText::new(q.get("question").and_then(|v| v.as_str()).unwrap_or("")).strong());
        let multi = q.get("multiSelect").and_then(|v| v.as_bool()).unwrap_or(false);
        let opts = q.get("options").and_then(|v| v.as_array()).cloned().unwrap_or_default();
        for (oi, o) in opts.iter().enumerate() {
            let label = o.get("label").and_then(|v| v.as_str()).unwrap_or("");
            let desc = o.get("description").and_then(|v| v.as_str()).unwrap_or("");
            let picked = cs.picks.get(&qi).is_some_and(|v| v.contains(&oi));
            let (rect, r) = ui.allocate_exact_size(Vec2::new(ui.available_width(), if desc.is_empty() { 30.0 } else { 44.0 }), Sense::click());
            ui.painter().rect_filled(rect, 8, if picked { p.card_hover } else if r.hovered() { p.bg } else { Color32::TRANSPARENT });
            ui.painter().rect_stroke(rect, 8, Stroke::new(1.0, if picked { p.accent } else { p.border }), egui::StrokeKind::Inside);
            let mark = if multi { if picked { "☑" } else { "☐" } } else if picked { "◉" } else { "○" };
            ui.painter().text(rect.min + Vec2::new(12.0, 15.0), egui::Align2::LEFT_CENTER, format!("{mark}  {label}"), FontId::proportional(13.5), p.text);
            if !desc.is_empty() { ui.painter().text(rect.min + Vec2::new(32.0, 32.0), egui::Align2::LEFT_CENTER, desc, FontId::proportional(11.5), p.dim); }
            if r.hovered() { ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand); }
            if r.clicked() {
                let e = cs.picks.entry(qi).or_default();
                if multi { if picked { e.retain(|x| *x != oi); } else { e.push(oi); } } else { *e = vec![oi]; }
                cs.other.remove(&qi);
            }
            ui.add_space(3.0);
        }
        let other = cs.other.entry(qi).or_default();
        let r = ui.add(egui::TextEdit::singleline(other).hint_text(tr("Andere Antwort …", "Other …")).desired_width(f32::INFINITY));
        if r.changed() && !other.is_empty() && !multi { cs.picks.remove(&qi); }
        cs.feedback_focused = r.has_focus();
    }
    ui.add_space(8.0);
    let complete = qs.iter().enumerate().all(|(qi, _)| cs.picks.get(&qi).is_some_and(|v| !v.is_empty()) || cs.other.get(&qi).is_some_and(|s| !s.trim().is_empty()));
    ui.horizontal(|ui| {
        if ui.add_enabled(complete, egui::Button::new(RichText::new(tr("Antworten", "Submit")).color(p.accent_text)).fill(p.accent).corner_radius(8)).clicked() {
            let mut answers = serde_json::Map::new();
            for (qi, q) in qs.iter().enumerate() {
                let opts = q.get("options").and_then(|v| v.as_array()).cloned().unwrap_or_default();
                let mut parts: Vec<String> = cs.picks.get(&qi).map(|v| v.iter().filter_map(|i| opts.get(*i)).filter_map(|o| o.get("label").and_then(|l| l.as_str()).map(String::from)).collect()).unwrap_or_default();
                if let Some(o) = cs.other.get(&qi).filter(|s| !s.trim().is_empty()) { parts.push(o.trim().to_string()); }
                answers.insert(q.get("question").and_then(|v| v.as_str()).unwrap_or("").to_string(), serde_json::Value::String(parts.join(", ")));
            }
            let mut input = pv.input.clone();
            input["answers"] = serde_json::Value::Object(answers);
            actions.push(ChatAction::Reply(crate::core::PermissionReply { updated_input: Some(input), ..reply(&pv.id, true) }, None));
        }
        if ui.button(tr("Überspringen", "Skip")).clicked() {
            actions.push(ChatAction::Reply(crate::core::PermissionReply { message: Some("The user skipped the question.".into()), ..reply(&pv.id, false) }, None));
        }
    });
}

/// Normale Berechtigung: Zusammenfassung, Diff-Vorschau, drei Antworten.
fn tool_permission_card(ui: &mut egui::Ui, cs: &mut CardState, pv: &PermissionView, fs: f32, actions: &mut Vec<ChatAction>) {
    let p = pal_ui(ui);
    let verb = match pv.tool.as_str() {
        "Edit" | "MultiEdit" | "Write" | "NotebookEdit" => tr("Claude möchte diese Datei ändern:", "Claude wants to edit:"),
        "Bash" => tr("Claude möchte diesen Befehl ausführen:", "Claude wants to run this command:"),
        "WebFetch" | "WebSearch" => tr("Claude möchte im Web nachsehen:", "Claude wants to use the web:"),
        _ => tr("Claude möchte ausführen:", "Claude wants to run:"),
    };
    ui.horizontal(|ui| {
        ui.label(RichText::new(verb).strong().color(p.accent));
        ui.label(RichText::new(&pv.tool).monospace().color(p.dim));
    });
    let summary = tool_summary(&pv.tool, &pv.input);
    let g = |k: &str| pv.input.get(k).and_then(|v| v.as_str()).unwrap_or("");
    match pv.tool.as_str() {
        "Edit" => { code_line(ui, p, &summary); diff_view(ui, p, g("old_string"), g("new_string"), fs); }
        "Write" => { code_line(ui, p, &summary); diff_view(ui, p, "", g("content"), fs); }
        "MultiEdit" => {
            code_line(ui, p, &summary);
            if let Some(arr) = pv.input.get("edits").and_then(|v| v.as_array()) {
                for e in arr.iter().take(10) { diff_view(ui, p, e.get("old_string").and_then(|v| v.as_str()).unwrap_or(""), e.get("new_string").and_then(|v| v.as_str()).unwrap_or(""), fs); }
            }
        }
        _ => {
            let text = if summary.is_empty() { serde_json::to_string_pretty(&pv.input).unwrap_or_default() } else { summary };
            let (t, _) = truncate_lines(&text, 12, 1500);
            code_frame(ui, p, |ui| { ui.add(egui::Label::new(RichText::new(t).monospace()).wrap()); });
            let desc = g("description");
            if !desc.is_empty() { ui.label(RichText::new(desc).size(12.0).color(p.dim)); }
        }
    }
    ui.add_space(8.0);
    if card_option(ui, 1, tr("Ja", "Yes"), true) { actions.push(ChatAction::Reply(reply(&pv.id, true), None)); }
    let again = match pv.tool.as_str() {
        "Edit" | "MultiEdit" | "Write" => tr("Ja, und in dieser Session bei Edits nicht mehr fragen", "Yes, and don't ask again for edits this session"),
        _ => tr("Ja, und für diese Session nicht mehr fragen", "Yes, and don't ask again this session"),
    };
    if card_option(ui, 2, again, false) { actions.push(ChatAction::Reply(crate::core::PermissionReply { remember: true, ..reply(&pv.id, true) }, None)); }
    if card_option(ui, 3, tr("Nein, und Claude sagen, was anders gemacht werden soll", "No, and tell Claude what to do differently"), false) { cs.show_feedback = !cs.show_feedback; }
    if cs.show_feedback && feedback_box(ui, cs, tr("Was soll Claude stattdessen tun?", "What should Claude do instead?")) {
        actions.push(ChatAction::Reply(crate::core::PermissionReply { message: Some(cs.feedback.trim().to_string()), ..reply(&pv.id, false) }, None));
    }
    ui.label(RichText::new(tr("1 / 2 / 3 wählen · Enter = Ja · Esc = Nein", "1 / 2 / 3 to choose · Enter = yes · Esc = no")).size(11.0).color(p.dim));
}

fn code_line(ui: &mut egui::Ui, p: &Palette, s: &str) {
    ui.label(RichText::new(s).monospace().size(12.5).color(p.text));
    ui.add_space(4.0);
}

fn code_frame(ui: &mut egui::Ui, p: &Palette, f: impl FnOnce(&mut egui::Ui)) {
    egui::Frame::new().fill(p.code_bg).corner_radius(8).inner_margin(10).show(ui, |ui| {
        ui.set_width(ui.available_width());
        f(ui);
    });
}

#[allow(clippy::too_many_arguments)]
fn render_block(ui: &mut egui::Ui, st: &mut ChatState, idx: usize, b: &Block, key: (bool, i32), live_last: bool, all: &[Block], subs: &Subs, actions: &mut Vec<ChatAction>) {
    let p = pal_ui(ui);
    match b {
        Block::User(text) => {
            let w = ui.available_width();
            let fs = st.font_size;
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Min), |ui| {
                ui.set_max_width(w);
                egui::Frame::new().fill(p.user_bg).corner_radius(16).inner_margin(egui::Margin::symmetric(16, 11)).show(ui, |ui| {
                    ui.set_max_width(w * 0.82);
                    // lange Einfügungen (Logs, Code) eingeklappt mit „Mehr anzeigen“
                    let (short, long) = collapse_text(text, 12);
                    let expanded = *st.open.get(&idx).unwrap_or(&false);
                    ui.vertical(|ui| {
                        ui.add(egui::Label::new(RichText::new(if long && !expanded { short } else { text.as_str() }).size(fs)).wrap());
                        if long {
                            let n = text.lines().count();
                            let lbl = if expanded { tr("Weniger anzeigen", "Show less").to_string() } else { format!("{} · {n} {}", tr("Mehr anzeigen", "Show more"), tr("Zeilen", "lines")) };
                            let r = ui.add(egui::Label::new(RichText::new(lbl).size(12.5).color(p.accent)).sense(Sense::click())).on_hover_cursor(egui::CursorIcon::PointingHand);
                            if r.clicked() { st.open.insert(idx, !expanded); }
                        }
                    });
                });
                // Aktionen links neben der Blase: Platz immer reserviert (feste Zeilenhöhe), sichtbar beim Überfahren
                let row_hover = ui.ui_contains_pointer();
                ui.add_space(4.0);
                for (icon, tip, edit) in [(Icon::Pencil, tr("Bearbeiten und neu senden", "Edit and resend"), true), (Icon::Copy, tr("Kopieren", "Copy"), false)] {
                    let (r, resp) = ui.allocate_exact_size(Vec2::splat(26.0), Sense::click());
                    if row_hover || resp.hovered() {
                        if resp.hovered() { ui.painter().rect_filled(r, 6, p.card_hover); ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand); }
                        icons::paint(ui.painter(), icon, r.center(), 14.0, if resp.hovered() { p.text } else { p.dim });
                        let resp = resp.on_hover_text(tip);
                        if resp.clicked() {
                            if edit { actions.push(ChatAction::Edit(idx)); } else { ui.ctx().copy_text(text.clone()); }
                        }
                    }
                }
            });
        }
        Block::Assistant(text) => {
            markdown(ui, st, idx, text, key, p);
            // actions under a finished answer (end of turn)
            let turn_end = !live_last && all.get(idx + 1).map_or(true, |n| matches!(n, Block::User(_)));
            if turn_end {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 2.0;
                    if icons::button(ui, Icon::Copy, 24.0, tr("Antwort kopieren", "Copy answer")).clicked() {
                        ui.ctx().copy_text(text.clone());
                    }
                    if idx + 1 == all.len() && icons::button(ui, Icon::Retry, 24.0, tr("Antwort neu erzeugen", "Retry")).clicked() {
                        actions.push(ChatAction::Retry);
                    }
                    // dezente Statistik des Turns: Dauer · Tokens · Kosten
                    if let Some(&(_, ms, toks, cost)) = st.turn_stats.iter().find(|s| s.0 == idx + 1) {
                        let mut parts = vec![];
                        if ms > 0 { parts.push(if ms >= 60_000 { format!("{} min {} s", ms / 60_000, (ms % 60_000) / 1000) } else { format!("{:.0} s", (ms as f64 / 1000.0).max(1.0)) }); }
                        if toks > 0 { parts.push(format!("{} {}", super::i18n::tokens(toks), tr("Tokens", "tokens"))); }
                        if cost > 0.0 { parts.push(format!("${cost:.3}")); }
                        if !parts.is_empty() {
                            ui.add_space(6.0);
                            ui.label(RichText::new(parts.join(" · ")).size(11.0).color(p.dim));
                        }
                    }
                });
            }
            if live_last {
                let on = (ui.input(|i| i.time) * 2.0) as i64 % 2 == 0;
                ui.label(RichText::new(if on { "▍" } else { " " }).color(p.accent));
                ui.ctx().request_repaint_after(std::time::Duration::from_millis(250));
            }
        }
        Block::Thinking(t) => {
            // Dauer messen, solange der Block live ist
            let now = ui.input(|i| i.time);
            // nur live gesehene Blöcke bekommen eine Dauer (alte Sessions zeigen „Gedankengang“)
            if live_last { st.thinking.entry(idx).or_insert((now, None)); }
            else if let Some(e) = st.thinking.get_mut(&idx) { if e.1.is_none() { e.1 = Some(now - e.0); } }
            let (start, dur) = st.thinking.get(&idx).copied().unwrap_or((now, None));
            let secs = (now - start).max(0.0);
            let label = if live_last { format!("{} {:.0} s", tr("Denkt nach …", "Thinking …"), secs) }
                else if let Some(d) = dur { format!("{} {:.0} s {}", tr("Hat", "Thought for"), d.max(1.0), tr("nachgedacht", "")).trim().to_string() }
                else { tr("Gedankengang", "Thought process").to_string() };
            let open = st.open.entry(idx).or_insert(false);
            let r = ui.horizontal(|ui| {
                let (rect, _) = ui.allocate_exact_size(Vec2::splat(16.0), Sense::hover());
                icons::paint(ui.painter(), if *open { Icon::ChevronDown } else { Icon::ChevronRight }, rect.center(), 13.0, p.dim);
                ui.label(RichText::new(label).size(13.0).color(p.dim));
            }).response;
            if live_last { ui.ctx().request_repaint_after(std::time::Duration::from_millis(500)); }
            let click = ui.interact(r.rect, egui::Id::unique(("kt_think", idx)), Sense::click());
            if click.hovered() { ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand); }
            if click.clicked() { *open = !*open; }
            if *open {
                let (s, cut) = truncate_lines(t, 400, 40_000);
                ui.horizontal(|ui| {
                    ui.add_space(6.0);
                    ui.vertical(|ui| {
                        ui.label(RichText::new(s).italics().color(p.dim).size(st.font_size * 0.92));
                        if cut { ui.label(RichText::new(tr("… gekürzt", "… truncated")).small().color(p.dim)); }
                    });
                });
            }
        }
        Block::Tool { id, name, input, output, is_error } => tool_card(ui, st, idx, name, input, output.as_deref(), *is_error, live_last, subs.get(id)),
        Block::Error(e) if is_limit_error(e) => {
            // Limit statt roter Fehlerbox: ruhiger Hinweis mit Erklärung
            egui::Frame::new().fill(p.card).stroke(Stroke::new(1.0, p.yellow)).corner_radius(10).inner_margin(12).show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.label(RichText::new(tr("Nutzungslimit erreicht", "Usage limit reached")).strong().color(p.yellow));
                ui.label(RichText::new(e.as_str()).size(12.5).color(p.dim));
                ui.label(RichText::new(tr("Die Reset-Zeit siehst du am Nutzungsring unten links oder mit /usage.", "See the reset time at the usage ring or with /usage.")).size(12.0).color(p.dim));
            });
        }
        Block::Error(e) if is_cut_error(e) => {
            // Antwort an der Längengrenze abgeschnitten: ruhiger Hinweis mit „Weiter“
            egui::Frame::new().fill(p.card).stroke(Stroke::new(1.0, p.border)).corner_radius(10).inner_margin(12).show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal(|ui| {
                    ui.label(RichText::new(tr("Die Antwort hat die Längengrenze erreicht.", "The answer hit the length limit.")).color(p.dim));
                    if idx + 1 == all.len() {
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            let b = egui::Button::new(RichText::new(tr("Weiter", "Continue")).color(egui::Color32::WHITE)).fill(p.accent).corner_radius(8);
                            if ui.add(b).on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                                actions.push(ChatAction::Suggest(tr("Bitte fahre genau dort fort, wo du aufgehört hast.", "Please continue exactly where you left off.").to_string()));
                            }
                        });
                    }
                });
            });
        }
        Block::Error(e) => {
            egui::Frame::new().fill(p.red_bg).stroke(Stroke::new(1.0, p.red)).corner_radius(10).inner_margin(12).show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.label(RichText::new(e.as_str()).color(p.red));
            });
        }
    }
}

fn markdown(ui: &mut egui::Ui, st: &mut ChatState, idx: usize, text: &str, key: (bool, i32), p: &'static Palette) {
    let stale = match st.md.get(&idx) { Some(e) => e.len != text.len() || e.key != key, None => true };
    if stale {
        let nodes = parse_md(text, p, st.font_size);
        st.md.insert(idx, MdEntry { len: text.len(), key, nodes });
    }
    let entry = &st.md[&idx];
    render_nodes(ui, &entry.nodes, p, idx);
}

/// Erste Zeilen eines langen Textes; true, wenn es mehr als `max` Zeilen (oder sehr viele Zeichen) sind.
pub fn collapse_text(text: &str, max: usize) -> (&str, bool) {
    let limit = 1200;
    let mut end = text.len();
    if let Some((i, _)) = text.match_indices(char::from(10)).nth(max.saturating_sub(3)) { end = i; }
    if end > limit { end = text.char_indices().map(|(i, _)| i).take_while(|i| *i <= limit).last().unwrap_or(0); }
    let long = text.lines().count() > max || text.len() > limit + 200;
    (if long { &text[..end] } else { text }, long)
}

/// Antwort wegen der maximalen Länge abgeschnitten?
pub fn is_cut_error(e: &str) -> bool {
    let l = e.to_lowercase();
    l.contains("max_tokens") || l.contains("max_output_tokens") || l.contains("output token maximum")
}

/// Fehlertext der CLI/API bei erreichtem Nutzungslimit?
pub fn is_limit_error(e: &str) -> bool {
    let l = e.to_lowercase();
    l.contains("usage limit") || l.contains("limit reached") || l.contains("rate_limit") || l.contains("rate limit") || l.contains("limit will reset")
}

pub fn tool_summary(name: &str, input: &serde_json::Value) -> String {
    let g = |k: &str| input.get(k).and_then(|v| v.as_str()).unwrap_or("");
    match name {
        "Bash" => g("command").to_owned(),
        "Read" | "Edit" | "Write" | "MultiEdit" | "NotebookEdit" => g("file_path").to_owned(),
        "Grep" | "Glob" => {
            let pat = g("pattern");
            let path = g("path");
            if path.is_empty() { pat.to_owned() } else { format!("{pat}  in {path}") }
        }
        "WebFetch" => g("url").to_owned(),
        "WebSearch" => g("query").to_owned(),
        "Task" | "Agent" => g("description").to_owned(),
        _ => {
            if let Some(o) = input.as_object() {
                for v in o.values() { if let Some(s) = v.as_str() { return s.to_owned(); } }
            }
            String::new()
        }
    }
}

/// Vektor-Icon je Werkzeug (statt Emojis, die egui nicht überall darstellt).
fn tool_icon(name: &str) -> Icon {
    match name {
        "Bash" => Icon::Terminal,
        "Read" => Icon::File,
        "Edit" | "MultiEdit" | "Write" | "NotebookEdit" => Icon::Pencil,
        "Grep" | "Glob" => Icon::Search,
        "WebFetch" | "WebSearch" => Icon::Globe,
        "Task" | "Agent" => Icon::Bot,
        _ => Icon::Gear,
    }
}

#[allow(clippy::too_many_arguments)]
fn tool_card(ui: &mut egui::Ui, st: &mut ChatState, idx: usize, name: &str, input: &serde_json::Value, output: Option<&str>, is_error: bool, live: bool, sub: Option<&Vec<(String, serde_json::Value)>>) {
    let p = pal_ui(ui);
    let open = *st.open.entry(idx).or_insert(false);
    let summary = tool_summary(name, input);
    let one_line = summary.lines().next().unwrap_or("");
    let one_line: String = if one_line.chars().count() > 90 { one_line.chars().take(90).collect::<String>() + "…" } else { one_line.to_owned() };
    let pending = output.is_none();
    let frame = egui::Frame::new().fill(p.card).stroke(Stroke::new(1.0, if is_error { p.red } else { p.border })).corner_radius(10).inner_margin(egui::Margin::symmetric(12, 9));
    let r = frame.show(ui, |ui| {
        ui.set_width(ui.available_width());
        let head = ui.horizontal(|ui| {
            let (ir, _) = ui.allocate_exact_size(Vec2::splat(16.0), Sense::hover());
            icons::paint(ui.painter(), tool_icon(name), ir.center(), 14.0, p.accent);
            ui.label(RichText::new(name).strong());
            ui.label(RichText::new(&one_line).color(p.dim).monospace().size(st.font_size * 0.85));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.label(RichText::new(if open { "▾" } else { "▸" }).color(p.dim));
                let (txt, col) = if pending { (if live { tr("läuft", "running") } else { "…" }, p.yellow) } else if is_error { (tr("Fehler", "Error"), p.red) } else { ("✓", p.green) };
                ui.label(RichText::new(txt).small().color(col));
            });
        });
        // Subagent-Fortschritt: die letzten Tool-Aufrufe eingerückt, auch zugeklappt
        if let Some(sv) = sub.filter(|v| !v.is_empty()) {
            let n = if open { 40 } else { 5 };
            let skip = sv.len().saturating_sub(n);
            if skip > 0 { ui.label(RichText::new(format!("   … {} {}", skip, tr("weitere", "more"))).size(11.5).color(p.dim)); }
            for (tn, ti) in sv.iter().skip(skip) {
                let s = tool_summary(tn, ti);
                let s: String = s.lines().next().unwrap_or("").chars().take(80).collect();
                ui.label(RichText::new(format!("   ↳ {tn}  {s}")).monospace().size(st.font_size * 0.8).color(p.dim));
            }
        }
        // Bash: die letzten Zeilen der Ausgabe immer sichtbar
        if !open && name == "Bash" {
            if let Some(out) = output.filter(|o| !o.trim().is_empty()) {
                let lines: Vec<&str> = out.lines().collect();
                let tail = lines[lines.len().saturating_sub(5)..].join("\n");
                ui.add(egui::Label::new(RichText::new(tail).monospace().size(st.font_size * 0.8).color(if is_error { p.red } else { p.dim })).wrap());
            }
        }
        if open {
            ui.add_space(6.0);
            tool_body(ui, p, name, input, output, is_error, st.font_size);
        }
        head.response
    });
    let click = ui.interact(r.response.rect, ui.scope_id().with(("tool", idx)), Sense::click());
    if click.clicked() {
        st.open.insert(idx, !open);
    }
    if click.hovered() { ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand); }
    if pending && live { ui.ctx().request_repaint_after(std::time::Duration::from_millis(500)); }
}

fn tool_body(ui: &mut egui::Ui, p: &Palette, name: &str, input: &serde_json::Value, output: Option<&str>, is_error: bool, fs: f32) {
    let g = |k: &str| input.get(k).and_then(|v| v.as_str());
    match name {
        "Edit" => {
            diff_view(ui, p, g("old_string").unwrap_or(""), g("new_string").unwrap_or(""), fs);
        }
        "MultiEdit" => {
            if let Some(arr) = input.get("edits").and_then(|v| v.as_array()) {
                for e in arr.iter().take(20) {
                    diff_view(ui, p, e.get("old_string").and_then(|v| v.as_str()).unwrap_or(""), e.get("new_string").and_then(|v| v.as_str()).unwrap_or(""), fs);
                }
            }
        }
        "Write" => diff_view(ui, p, "", g("content").unwrap_or(""), fs),
        "TodoWrite" => { todo_list(ui, p, input, fs); return; }
        "Bash" => {
            code_frame(ui, p, |ui| { ui.add(egui::Label::new(RichText::new(format!("$ {}", g("command").unwrap_or(""))).monospace().color(p.accent)).wrap()); });
        }
        _ => {
            let s = serde_json::to_string_pretty(input).unwrap_or_default();
            let (t, _) = truncate_lines(&s, 30, 3000);
            code_frame(ui, p, |ui| { ui.add(egui::Label::new(RichText::new(t).monospace().color(p.dim)).wrap()); });
        }
    }
    if let Some(out) = output {
        if !out.is_empty() && !matches!(name, "Edit" | "Write" | "MultiEdit") || is_error {
            let (t, cut) = truncate_lines(out, 80, 8000);
            code_frame(ui, p, |ui| {
                ui.add(egui::Label::new(RichText::new(t).monospace().color(if is_error { p.red } else { p.text })).wrap());
                if cut { ui.label(RichText::new(tr("… Ausgabe gekürzt", "… output truncated")).small().color(p.dim)); }
            });
        }
    }
}

/// Letzte Todo-Liste der Session, solange noch nicht alles erledigt ist.
pub fn open_todos(blocks: &[Block]) -> Option<&serde_json::Value> {
    let input = blocks.iter().rev().take(400).find_map(|b| match b { Block::Tool { name, input, .. } if name == "TodoWrite" => Some(input), _ => None })?;
    let arr = input.get("todos")?.as_array()?;
    let open = arr.iter().any(|t| t.get("status").and_then(|s| s.as_str()) != Some("completed"));
    if open && !arr.is_empty() { Some(input) } else { None }
}

/// Todo-Liste als Checkliste (☐ offen, ◐ in Arbeit, ☑ erledigt).
pub fn todo_list(ui: &mut egui::Ui, p: &Palette, input: &serde_json::Value, fs: f32) {
    let Some(arr) = input.get("todos").and_then(|v| v.as_array()) else { return };
    for td in arr {
        let status = td.get("status").and_then(|v| v.as_str()).unwrap_or("pending");
        let content = td.get("content").and_then(|v| v.as_str()).unwrap_or("");
        let active = td.get("activeForm").and_then(|v| v.as_str()).unwrap_or(content);
        let (mark, col, text) = match status {
            "completed" => ("☑", p.green, content),
            "in_progress" => ("◐", p.accent, active),
            _ => ("☐", p.dim, content),
        };
        let mut rt = RichText::new(format!("{mark}  {text}")).size(fs * 0.92);
        rt = if status == "completed" { rt.color(p.dim).strikethrough() } else if status == "in_progress" { rt.color(p.text).strong() } else { rt.color(p.text) };
        let _ = col;
        ui.label(rt);
    }
}

fn diff_view(ui: &mut egui::Ui, p: &Palette, old: &str, new: &str, fs: f32) {
    const MAX: usize = 120;
    egui::Frame::new().fill(p.code_bg).corner_radius(8).inner_margin(egui::Margin::same(0)).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.spacing_mut().item_spacing.y = 0.0;
        let mono = FontId::new(fs * 0.88, FontFamily::Monospace);
        let mut shown = 0usize;
        for (src, sign, bg, fg) in [(old, "- ", p.red_bg, p.red), (new, "+ ", p.green_bg, p.green)] {
            if src.is_empty() { continue; }
            for l in src.lines() {
                if shown >= MAX { break; }
                shown += 1;
                let w = ui.available_width();
                let galley = ui.painter().layout(format!("{sign}{l}"), mono.clone(), fg, w - 16.0);
                let (rect, _) = ui.allocate_exact_size(Vec2::new(w, galley.size().y + 2.0), Sense::hover());
                ui.painter().rect_filled(rect, 0, bg);
                ui.painter().galley(rect.min + Vec2::new(8.0, 1.0), galley, Color32::PLACEHOLDER);
            }
        }
        if shown >= MAX { ui.label(RichText::new(tr("  … Diff gekürzt", "  … diff truncated")).small().color(p.dim)); }
    });
}

#[cfg(test)]
mod group_tests {
    use super::*;
    use serde_json::json;
    fn t(name: &str, done: bool) -> Block { Block::Tool { id: name.into(), name: name.into(), input: json!({}), output: done.then(|| "ok".into()), is_error: false } }
    #[test]
    fn groups_need_two_finished_tools() {
        let b = vec![Block::User("x".into()), t("Read", true), t("Read", true), t("Edit", true), Block::Assistant("a".into()), t("Bash", true), t("Bash", false)];
        let g = tool_groups(&b);
        assert_eq!(g, vec![None, Some(1), Some(1), Some(1), None, None, None]);
        assert!(is_cut_error("Antwort wegen max_tokens abgeschnitten."));
        let log: String = (0..30).map(|i| format!("zeile {i}\n")).collect();
        let (short, long) = collapse_text(&log, 12);
        assert!(long && short.lines().count() == 10, "{short}");
        assert_eq!(collapse_text("kurz", 12), ("kurz", false));
        assert!(!is_cut_error("Netzwerkfehler"));
        let (s, err) = group_summary(&b[1..4]);
        assert!(s.contains('2') && s.contains('1'), "{s}");
        assert_eq!(err, 0);
        assert!(live_status(&b).is_some_and(|s| !s.is_empty()));
    }
}

// change 001 - chat.rs: virtualisierte Liste, Markdown-Cache, Tool-Karten, Diff, Permission-Karte
// change 002 - Begruessung mit Vorschlaegen, Nutzer-Blase rechts, Kopieren und Erneut-senden unter Antworten, Claude-Animation mit Sekunden, Deutsch und Englisch
// change 003 - Chat-Spalte auf ganze Pixel - Fix fuer unscharfen Text im Fenstermodus
// change 004 - Button zum neuesten Beitrag springen wenn hochgescrollt
// change 005 - Begruessung mit echter lokaler Uhrzeit
// change 006 - Limit-Fehler als ruhiger Hinweis statt roter Fehlerbox
// change 007 - Plan-Bestaetigung mit gerendertem Markdown und drei Antworten, AskUserQuestion mit Options-Buttons und Freitext, Berechtigungskarte mit drei Optionen, Diff-Vorschau und Tastatur
// change 009 - Markdown-Parser nach markdown.rs ausgelagert
// change 008 - Subagent-Fortschritt unter Task-Karten, Bash-Ausgabe immer sichtbar, TodoWrite als Checkliste
// change 010 - Bearbeiten-Stift und Kopieren an eigenen Nachrichten, Retry-Icon
// change 011 - Dauer, Tokens und Kosten des Turns unter der Antwort
// change 012 - Tool-Aufrufe gruppiert mit Zusammenfassung, Statuszeile mit aktueller Taetigkeit, Denkdauer, Vektor-Icons statt Emojis
// change 013 - Weiter-Knopf bei abgeschnittener Antwort, Pille Neue Antwort beim Hochscrollen waehrend des Streamens
// change 014 - lange eigene Nachrichten eingeklappt mit Mehr anzeigen
