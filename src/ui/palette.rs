//! Befehlspalette (Strg+Shift+P): alle Aktionen der App per Suche erreichbar.
use super::i18n::t;
use super::theme::pal_ui;
use egui::{pos2, vec2, Align2, FontId, Key, Modifiers, RichText, Sense};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Cmd {
    NewSession, OpenFolder, Search, Settings, Git, ToggleSidebar, Changes, Files,
    Model, Mode, Usage, Context, Help, Stop,
    ThemeSystem, ThemeLight, ThemeDark, LangDe, LangEn,
    ZoomIn, ZoomOut, ZoomReset, ToggleNotifications,
}

#[derive(Default)]
pub struct PaletteState {
    pub open: bool,
    query: String,
    sel: usize,
    focus: bool,
}

impl PaletteState {
    pub fn toggle(&mut self) { self.open = !self.open; self.query.clear(); self.sel = 0; self.focus = true; }
}

fn entries() -> Vec<(Cmd, &'static str, &'static str)> {
    vec![
        (Cmd::NewSession, t("Neue Session", "New session"), "Ctrl+N"),
        (Cmd::OpenFolder, t("Ordner öffnen …", "Open folder …"), "Ctrl+O"),
        (Cmd::Search, t("Sessions suchen", "Search sessions"), "Ctrl+K"),
        (Cmd::Model, t("Modell wählen", "Choose model"), "Ctrl+Shift+I"),
        (Cmd::Mode, t("Modus wählen (Manuell, Edits, Plan, Auto)", "Choose mode (Manual, Edits, Plan, Auto)"), "Ctrl+Shift+M"),
        (Cmd::Changes, t("Änderungen anzeigen", "Show changes"), "Ctrl+Shift+D"),
        (Cmd::Files, t("Dateibaum anzeigen", "Show file tree"), ""),
        (Cmd::Git, t("Git-Ansicht", "Git view"), "Ctrl+Shift+G"),
        (Cmd::Usage, t("Nutzung und Limits", "Usage and limits"), "/usage"),
        (Cmd::Context, t("Kontext anzeigen", "Show context"), "/context"),
        (Cmd::Stop, t("Antwort stoppen", "Stop answer"), "Esc"),
        (Cmd::ToggleSidebar, t("Seitenleiste ein/aus", "Toggle sidebar"), "Ctrl+B"),
        (Cmd::Settings, t("Einstellungen", "Settings"), "Ctrl+,"),
        (Cmd::ThemeSystem, t("Design: wie Windows", "Theme: follow Windows"), ""),
        (Cmd::ThemeLight, t("Design: Hell", "Theme: Light"), ""),
        (Cmd::ThemeDark, t("Design: Dunkel", "Theme: Dark"), ""),
        (Cmd::LangDe, "Sprache: Deutsch", ""),
        (Cmd::LangEn, "Language: English", ""),
        (Cmd::ZoomIn, t("Schrift größer", "Zoom in"), "Ctrl +"),
        (Cmd::ZoomOut, t("Schrift kleiner", "Zoom out"), "Ctrl −"),
        (Cmd::ZoomReset, t("Schriftgröße zurücksetzen", "Reset zoom"), "Ctrl 0"),
        (Cmd::ToggleNotifications, t("Benachrichtigungen ein/aus", "Toggle notifications"), ""),
        (Cmd::Help, t("Hilfe und Befehle", "Help and commands"), "/help"),
    ]
}

/// Einfache unscharfe Suche: alle Wörter der Anfrage müssen vorkommen.
fn matches(label: &str, q: &str) -> bool {
    let l = label.to_lowercase();
    q.split_whitespace().all(|w| l.contains(w))
}

pub fn show(ctx: &egui::Context, st: &mut PaletteState) -> Option<Cmd> {
    if !st.open { return None; }
    let q = st.query.to_lowercase();
    let list: Vec<(Cmd, &str, &str)> = entries().into_iter().filter(|(_, l, k)| q.is_empty() || matches(l, &q) || k.to_lowercase().contains(q.trim())).collect();
    let (down, up, enter) = ctx.input_mut(|i| (i.consume_key(Modifiers::NONE, Key::ArrowDown), i.consume_key(Modifiers::NONE, Key::ArrowUp), i.consume_key(Modifiers::NONE, Key::Enter)));
    if !list.is_empty() {
        if down { st.sel = (st.sel + 1) % list.len(); }
        if up { st.sel = (st.sel + list.len() - 1) % list.len(); }
        st.sel = st.sel.min(list.len() - 1);
    }
    let mut chosen = if enter { list.get(st.sel).map(|e| e.0) } else { None };
    let resp = egui::Modal::new(egui::Id::unique("kt_palette")).show(ctx, |ui| {
        let p = pal_ui(ui);
        ui.set_width(480.0);
        let r = ui.add(egui::TextEdit::singleline(&mut st.query).hint_text(t("Befehl suchen …", "Search commands …")).desired_width(f32::INFINITY));
        if st.focus { r.request_focus(); st.focus = false; }
        if r.changed() { st.sel = 0; }
        ui.add_space(6.0);
        egui::ScrollArea::vertical().max_height(380.0).show(ui, |ui| {
            if list.is_empty() { ui.label(RichText::new(t("Keine Treffer", "No results")).color(p.dim)); }
            for (n, (cmd, label, key)) in list.iter().enumerate() {
                let (rect, r) = ui.allocate_exact_size(vec2(ui.available_width(), 30.0), Sense::click());
                if n == st.sel || r.hovered() { ui.painter().rect_filled(rect, 7, p.card_hover); }
                if r.hovered() { st.sel = n; }
                ui.painter().text(pos2(rect.min.x + 10.0, rect.center().y), Align2::LEFT_CENTER, *label, FontId::proportional(13.5), p.text);
                if !key.is_empty() { ui.painter().text(pos2(rect.max.x - 10.0, rect.center().y), Align2::RIGHT_CENTER, *key, FontId::monospace(11.5), p.dim); }
                if n == st.sel { r.scroll_to_me(None); }
                if r.clicked() { chosen = Some(*cmd); }
            }
        });
    });
    if resp.should_close() || chosen.is_some() { st.open = false; }
    chosen
}

#[cfg(test)]
mod tests {
    #[test]
    fn fuzzy_words() {
        assert!(super::matches("Design: Dunkel", "dun des"));
        assert!(!super::matches("Neue Session", "git"));
    }
}

// change 001 - Befehlspalette mit Suche, Pfeiltasten und Enter
