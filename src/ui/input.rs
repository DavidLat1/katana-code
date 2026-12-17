//! Eingabeleiste: mehrzeiliges Textfeld, Slash-Palette, Modell/Backend/Permission-Auswahl, Senden/Stop.
use crate::core::{BackendKind, PermissionMode};
use crate::ui::theme;
use egui::{Key, Modifiers, RichText};

pub const BUILTIN_SLASH: &[&str] = &[
    "/git", "/create_repo", "/clear", "/compact", "/model", "/resume", "/help", "/init", "/review",
    "/cost", "/config", "/mcp", "/agents", "/permissions", "/plan",
];
pub const MODELS: &[&str] = &["opus", "sonnet", "haiku", "claude-opus-5-5", "claude-sonnet-5-5", "claude-haiku-5-5"];

#[derive(Default)]
pub struct InputState {
    pub text: String,
    pub slash_sel: usize,
    pub focus_next: bool,
}

pub enum InputAction {
    Send(String),
    Stop,
    SetModel(String),
    SetBackend(BackendKind),
    SetPermission(PermissionMode),
}

fn subseq(hay: &str, needle: &str) -> bool {
    let mut it = hay.chars();
    needle.chars().all(|c| it.any(|h| h == c))
}

/// `extra_slash`: dynamische Befehle aus SessionInit. `running`: Backend arbeitet gerade.
pub fn show(
    ui: &mut egui::Ui,
    st: &mut InputState,
    extra_slash: &[String],
    running: bool,
    model: &str,
    backend: &BackendKind,
    perm: &PermissionMode,
) -> Vec<InputAction> {
    let mut actions = Vec::new();
    let p = theme::pal_ui(ui);

    // Slash-Palette (nur solange noch kein Leerzeichen getippt wurde)
    let mut cands: Vec<String> = Vec::new();
    if st.text.starts_with('/') && !st.text.contains(char::is_whitespace) {
        let q = st.text.to_lowercase();
        for c in BUILTIN_SLASH.iter().map(|s| s.to_string()).chain(extra_slash.iter().map(|s| {
            if s.starts_with('/') { s.clone() } else { format!("/{s}") }
        })) {
            if subseq(&c.to_lowercase(), &q) && !cands.contains(&c) {
                cands.push(c);
            }
        }
        cands.truncate(8);
    }
    if !cands.is_empty() {
        st.slash_sel = st.slash_sel.min(cands.len() - 1);
        theme::card_frame(p).show(ui, |ui| {
            for (i, c) in cands.iter().enumerate() {
                let r = ui.selectable_label(i == st.slash_sel, RichText::new(c).monospace());
                if r.clicked() {
                    st.text = format!("{c} ");
                    st.focus_next = true;
                }
            }
        });
    }

    let mut send = false;
    theme::card_frame(p).show(ui, |ui| {
        let (down, up, tab, enter) = ui.input_mut(|i| {
            let has = !cands.is_empty();
            (
                has && i.consume_key(Modifiers::NONE, Key::ArrowDown),
                has && i.consume_key(Modifiers::NONE, Key::ArrowUp),
                has && i.consume_key(Modifiers::NONE, Key::Tab),
                !has && i.consume_key(Modifiers::NONE, Key::Enter),
            )
        });
        if down && !cands.is_empty() { st.slash_sel = (st.slash_sel + 1) % cands.len(); }
        if up && !cands.is_empty() { st.slash_sel = (st.slash_sel + cands.len() - 1) % cands.len(); }
        if tab && !cands.is_empty() {
            st.text = format!("{} ", cands[st.slash_sel]);
        }
        let out = egui::TextEdit::multiline(&mut st.text)
            .hint_text("Nachricht an Claude … (Enter senden, Shift+Enter neue Zeile, / für Befehle)")
            .desired_rows(2)
            .desired_width(f32::INFINITY)
            .frame(egui::Frame::NONE)
            .show(ui);
        if st.focus_next {
            out.response.request_focus();
            st.focus_next = false;
        }
        if enter && out.response.has_focus() { send = true; }
        // Enter bei offener Palette: Auswahl übernehmen und senden, wenn Befehl ohne Argumente
        if !cands.is_empty() && out.response.has_focus() && ui.input(|i| i.key_pressed(Key::Enter) && !i.modifiers.shift) {
            st.text = cands[st.slash_sel].clone();
            send = true;
        }
        // Enter hat evtl. eine Zeilenschaltung eingefügt (consume vor TextEdit greift nicht immer) -> trimmen
        ui.horizontal(|ui| {
            egui::ComboBox::from_id_salt("model").selected_text(model).show_ui(ui, |ui| {
                for m in MODELS {
                    if ui.selectable_label(model == *m, *m).clicked() { actions.push(InputAction::SetModel(m.to_string())); }
                }
            });
            let bl = if *backend == BackendKind::Cli { "CLI (Abo)" } else { "API-Key" };
            egui::ComboBox::from_id_salt("backend").selected_text(bl).show_ui(ui, |ui| {
                if ui.selectable_label(*backend == BackendKind::Cli, "CLI (Abo)").clicked() { actions.push(InputAction::SetBackend(BackendKind::Cli)); }
                if ui.selectable_label(*backend == BackendKind::Api, "API-Key").clicked() { actions.push(InputAction::SetBackend(BackendKind::Api)); }
            });
            let pl = |m: &PermissionMode| match m {
                PermissionMode::Default => "Fragen",
                PermissionMode::AcceptEdits => "Edits ok",
                PermissionMode::Plan => "Plan",
                PermissionMode::BypassPermissions => "Autonom",
            };
            egui::ComboBox::from_id_salt("perm").selected_text(pl(perm)).show_ui(ui, |ui| {
                for m in [PermissionMode::Default, PermissionMode::AcceptEdits, PermissionMode::Plan, PermissionMode::BypassPermissions] {
                    if ui.selectable_label(*perm == m, pl(&m)).clicked() { actions.push(InputAction::SetPermission(m)); }
                }
            });
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if running {
                    if theme::primary_button(ui, "■ Stopp").clicked() { actions.push(InputAction::Stop); }
                } else if theme::primary_button(ui, "Senden ↑").clicked() {
                    send = true;
                }
            });
        });
    });

    if send && !running {
        let t = st.text.trim().to_string();
        if !t.is_empty() {
            st.text.clear();
            actions.push(InputAction::Send(t));
        } else {
            st.text.clear();
        }
    }
    actions
}

// change 001 - Eingabeleiste mit Slash-Palette, Modell-, Backend- und Permission-Auswahl
