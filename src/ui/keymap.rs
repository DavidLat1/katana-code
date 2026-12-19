//! Frei belegbare Tastenkürzel. Standardbelegung hier, Abweichungen in `settings.keybindings`
//! (Aktions-ID → Kombination als Text, z. B. "Ctrl+Shift+P"; leerer Text = Kürzel aus).
use super::i18n::t;
use egui::{Key, Modifiers};
use std::collections::BTreeMap;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    NewSession, OpenFolder, Search, Palette, Model, Effort, Mode, CycleMode,
    Changes, ToggleSidebar, Settings, Git, ZoomIn, ZoomOut, ZoomReset,
    NextTab, PrevTab, CloseTab,
}

impl Action {
    pub const ALL: [Action; 18] = [
        Action::NewSession, Action::OpenFolder, Action::Search, Action::Palette, Action::Model, Action::Effort,
        Action::Mode, Action::CycleMode, Action::Changes, Action::ToggleSidebar, Action::Settings, Action::Git,
        Action::NextTab, Action::PrevTab, Action::CloseTab, Action::ZoomIn, Action::ZoomOut, Action::ZoomReset,
    ];

    /// Stabile ID für settings.json.
    pub fn id(self) -> &'static str {
        match self {
            Action::NewSession => "new_session", Action::OpenFolder => "open_folder", Action::Search => "search",
            Action::Palette => "palette", Action::Model => "model", Action::Effort => "effort", Action::Mode => "mode",
            Action::CycleMode => "cycle_mode", Action::Changes => "changes", Action::ToggleSidebar => "toggle_sidebar",
            Action::Settings => "settings", Action::Git => "git", Action::ZoomIn => "zoom_in", Action::ZoomOut => "zoom_out",
            Action::ZoomReset => "zoom_reset", Action::NextTab => "next_tab", Action::PrevTab => "prev_tab", Action::CloseTab => "close_tab",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Action::NewSession => t("Neue Session", "New session"),
            Action::OpenFolder => t("Projektordner öffnen", "Open project folder"),
            Action::Search => t("Sessions durchsuchen", "Search sessions"),
            Action::Palette => t("Befehlspalette", "Command palette"),
            Action::Model => t("Modell wählen", "Choose model"),
            Action::Effort => t("Denkaufwand", "Effort"),
            Action::Mode => t("Modus wählen", "Choose mode"),
            Action::CycleMode => t("Modus wechseln (Manuell → Edits → Plan → Auto)", "Cycle mode (Manual → Edits → Plan → Auto)"),
            Action::Changes => t("Änderungen und Dateien", "Changes and files"),
            Action::ToggleSidebar => t("Seitenleiste ein/aus", "Toggle sidebar"),
            Action::Settings => t("Einstellungen", "Settings"),
            Action::Git => "Git",
            Action::ZoomIn => t("Schrift größer", "Zoom in"),
            Action::ZoomOut => t("Schrift kleiner", "Zoom out"),
            Action::ZoomReset => t("Schriftgröße zurücksetzen", "Reset zoom"),
            Action::NextTab => t("Nächster Tab", "Next tab"),
            Action::PrevTab => t("Vorheriger Tab", "Previous tab"),
            Action::CloseTab => t("Tab schließen", "Close tab"),
        }
    }

    pub fn default_combo(self) -> &'static str {
        match self {
            Action::NewSession => "Ctrl+N", Action::OpenFolder => "Ctrl+O", Action::Search => "Ctrl+K",
            Action::Palette => "Ctrl+Shift+P", Action::Model => "Ctrl+Shift+I", Action::Effort => "Ctrl+Shift+E",
            Action::Mode => "Ctrl+Shift+M", Action::CycleMode => "Shift+Tab", Action::Changes => "Ctrl+Shift+D",
            Action::ToggleSidebar => "Ctrl+B", Action::Settings => "Ctrl+,", Action::Git => "Ctrl+Shift+G",
            Action::ZoomIn => "Ctrl++", Action::ZoomOut => "Ctrl+-", Action::ZoomReset => "Ctrl+0",
            Action::NextTab => "Ctrl+Tab", Action::PrevTab => "Ctrl+Shift+Tab", Action::CloseTab => "Ctrl+W",
        }
    }
}

/// Eine Tastenkombination.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Combo { pub mods: Modifiers, pub key: Key }

/// "Ctrl+Shift+P" → Combo. Groß-/Kleinschreibung egal, "Strg" geht auch.
pub fn parse(s: &str) -> Option<Combo> {
    let s = s.trim();
    if s.is_empty() { return None; }
    // letzter Teil ist die Taste; "Ctrl++" endet auf "+"
    let (mods_part, key_part) = if let Some(rest) = s.strip_suffix("++") { (rest, "+") }
        else { match s.rfind('+') { Some(i) => (&s[..i], &s[i + 1..]), None => ("", s) } };
    let mut mods = Modifiers::NONE;
    for m in mods_part.split('+').map(str::trim).filter(|m| !m.is_empty()) {
        match m.to_ascii_lowercase().as_str() {
            "ctrl" | "strg" | "cmd" | "control" => mods = mods | Modifiers::COMMAND,
            "shift" | "umschalt" => mods = mods | Modifiers::SHIFT,
            "alt" => mods = mods | Modifiers::ALT,
            _ => return None,
        }
    }
    let key = Key::from_name(key_part).or_else(|| Key::from_name(&key_part.to_ascii_uppercase()))?;
    Some(Combo { mods, key })
}

/// Combo → Text für Anzeige und Speicherung ("Strg" auf Deutsch nur in der Anzeige).
pub fn format(c: &Combo, display: bool) -> String {
    let mut s = String::new();
    if c.mods.command || c.mods.ctrl { s.push_str(if display && !super::i18n::en() { "Strg+" } else { "Ctrl+" }); }
    if c.mods.shift { s.push_str("Shift+"); }
    if c.mods.alt { s.push_str("Alt+"); }
    s.push_str(c.key.symbol_or_name());
    s
}

fn same_mods(a: Modifiers, b: Modifiers) -> bool {
    (a.command || a.ctrl) == (b.command || b.ctrl) && a.shift == b.shift && a.alt == b.alt
}

#[derive(Clone, Default)]
pub struct Keymap { map: Vec<(Action, Option<Combo>)> }

impl Keymap {
    pub fn new(overrides: &BTreeMap<String, String>) -> Keymap {
        Keymap { map: Action::ALL.iter().map(|a| {
            let s = overrides.get(a.id()).map(String::as_str).unwrap_or(a.default_combo());
            (*a, parse(s))
        }).collect() }
    }

    pub fn combo(&self, a: Action) -> Option<Combo> {
        self.map.iter().find(|(x, _)| *x == a).and_then(|(_, c)| *c)
    }

    /// Text für Menüs und Palette ("" wenn nicht belegt).
    pub fn label(&self, a: Action) -> String { self.combo(a).map(|c| format(&c, true)).unwrap_or_default() }

    /// Wurde das Kürzel gedrückt? Verbraucht das Ereignis. Modifier müssen genau passen
    /// (bei + / − / = zählt Shift nicht, weil es je nach Tastatur nötig ist).
    pub fn pressed(&self, i: &mut egui::InputState, a: Action) -> bool {
        let Some(c) = self.combo(a) else { return false };
        let loose = matches!(c.key, Key::Plus | Key::Minus | Key::Equals) && !c.mods.shift;
        if !loose && !same_mods(i.modifiers, c.mods) { return false; }
        let hit = i.consume_key(c.mods, c.key);
        // Strg+= gilt auf US-Tastaturen auch als Strg++
        hit || (c.key == Key::Plus && i.consume_key(c.mods, Key::Equals))
    }

    /// Andere Aktionen mit derselben Kombination.
    pub fn conflicts(&self, a: Action) -> Vec<Action> {
        let Some(c) = self.combo(a) else { return vec![] };
        self.map.iter().filter(|(x, y)| *x != a && *y == Some(c)).map(|(x, _)| *x).collect()
    }
}

/// Nächste gedrückte Taste mit Modifiern (für die Belegung in den Einstellungen).
/// Reine Modifier und Esc zählen nicht (Esc bricht ab).
pub fn capture(i: &mut egui::InputState) -> Option<Combo> {
    let mut found = None;
    i.events.retain(|e| {
        if found.is_some() { return true; }
        if let egui::Event::Key { key, pressed: true, modifiers, .. } = e {
            if *key != Key::Escape {
                let mut mods = Modifiers::NONE;
                if modifiers.command || modifiers.ctrl { mods = mods | Modifiers::COMMAND; }
                if modifiers.shift { mods = mods | Modifiers::SHIFT; }
                if modifiers.alt { mods = mods | Modifiers::ALT; }
                found = Some(Combo { mods, key: *key });
                return false;
            }
        }
        true
    });
    found
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn parse_and_format_round_trip() {
        for a in Action::ALL {
            let c = parse(a.default_combo()).unwrap_or_else(|| panic!("{}", a.id()));
            assert_eq!(parse(&format(&c, false)), Some(c), "{}", a.id());
        }
        let c = parse("strg+shift+p").unwrap();
        assert!(c.mods.command && c.mods.shift && c.key == Key::P);
        assert_eq!(parse("Ctrl++").unwrap().key, Key::Plus);
        assert_eq!(parse(""), None);
        assert_eq!(parse("Hyper+X"), None);
    }
    #[test]
    fn overrides_and_conflicts() {
        let mut o = BTreeMap::new();
        o.insert("palette".to_string(), "Ctrl+K".to_string());
        o.insert("git".to_string(), String::new());
        let k = Keymap::new(&o);
        assert_eq!(k.combo(Action::Palette), parse("Ctrl+K"));
        assert_eq!(k.combo(Action::Git), None);
        assert_eq!(k.conflicts(Action::Palette), vec![Action::Search]);
        assert!(k.conflicts(Action::NewSession).is_empty());
    }
}

// change 001 - Neu: frei belegbare Tastenkuerzel mit Standardbelegung, Parser, Konflikterkennung und Aufnahme
