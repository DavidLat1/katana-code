//! Einstellungen + sichere API-Key-Ablage.
//! Basisverzeichnis: env `KATANA_DATA_DIR` oder `dirs::config_dir()/KatanaCode`.
use crate::core::{BackendKind, ModelInfo, PermissionMode, RateLimitInfo};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

const KEYRING_SERVICE: &str = "KatanaCode";
const KEYRING_USER: &str = "anthropic-api-key";

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub enum Theme { Dark, Light, System }

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq, Default)]
pub enum Language { #[default] De, En }

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub theme: Theme,
    pub font_size: f32,
    pub default_model: String,
    pub default_backend: BackendKind,
    pub default_permission_mode: PermissionMode,
    pub recent_projects: Vec<PathBuf>,
    /// Aktuell wird ohne Projektordner gearbeitet (neue Code-Sessions landen unter „Ohne Ordner“).
    pub no_project: bool,
    pub claude_cli_path: Option<PathBuf>,
    pub window_width: f32,
    pub window_height: f32,
    pub window_x: Option<f32>,
    pub window_y: Option<f32>,
    pub maximized: bool,
    pub sidebar_width: f32,
    pub sidebar_open: bool,
    pub language: Language,
    /// Sidebar mode: true = Code (projects), false = Chat.
    pub code_mode: bool,
    /// Platzhalter: Aktion -> Tastenkuerzel (z.B. "new_session" -> "Ctrl+N").
    pub hotkeys: std::collections::BTreeMap<String, String>,
    /// Letzter bekannter Stand der Abo-Limits (damit beim Start etwas sichtbar ist).
    pub limits_cache: Vec<RateLimitInfo>,
    /// Zuletzt von der CLI gemeldete Modellliste.
    pub models_cache: Vec<ModelInfo>,
    /// Ausgeblendete Claude-CLI-Sessions (Loeschen = Ausblenden, die CLI-Datei bleibt).
    pub hidden_sessions: Vec<String>,
    /// Standard-Denkaufwand fuer neue Sessions (None = Standard der CLI).
    pub default_effort: Option<String>,
    /// Angeheftete Sessions (oben in der Liste).
    pub pinned_sessions: Vec<String>,
    /// Beim Beenden offene Tabs (Session-IDs) und der aktive Tab, werden beim Start wieder geöffnet.
    pub open_tabs: Vec<String>,
    pub active_tab: Option<String>,
    /// Archivierte Sessions (aus der Liste ausgeblendet, im Archiv sichtbar).
    pub archived_sessions: Vec<String>,
    /// Per Drag and Drop verschobene Sessions: ID -> Ordner in der Seitenleiste (None = ohne Ordner).
    /// Nur Einordnung, das Arbeitsverzeichnis der Session bleibt unverändert.
    pub session_folders: std::collections::BTreeMap<String, Option<PathBuf>>,
    /// Windows-Benachrichtigung, wenn Claude fertig ist oder fragt (Fenster im Hintergrund).
    pub notifications: bool,
    /// Tray-Symbol mit Status.
    pub tray_icon: bool,
    /// Einrichtungskarte ausgeblendet.
    pub setup_dismissed: bool,
    /// Abo-Art laut CLI (z. B. pro, max).
    pub plan: Option<String>,
    /// Nach der ersten Antwort einen kurzen Titel von Haiku erzeugen lassen.
    pub auto_titles: bool,
    /// Eigene Tastenkürzel: Aktions-ID → Kombination ("" = aus). Fehlende IDs nutzen die Standardbelegung.
    pub keybindings: std::collections::BTreeMap<String, String>,
    /// Basis-URL des eigenen OpenAI-kompatiblen Anbieters.
    pub custom_provider_url: String,
    /// Zwischengespeicherte Modelllisten je Anbieter.
    pub provider_models: std::collections::BTreeMap<String, Vec<String>>,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            theme: Theme::Dark,
            font_size: 14.0,
            default_model: "sonnet".into(),
            default_backend: BackendKind::Cli,
            default_permission_mode: PermissionMode::Default,
            recent_projects: Vec::new(),
            no_project: false,
            claude_cli_path: None,
            window_width: 1280.0,
            window_height: 800.0,
            window_x: None,
            window_y: None,
            maximized: false,
            sidebar_width: 270.0,
            sidebar_open: true,
            language: Language::De,
            code_mode: true,
            hotkeys: std::collections::BTreeMap::new(),
            limits_cache: Vec::new(),
            models_cache: Vec::new(),
            hidden_sessions: Vec::new(),
            default_effort: None,
            pinned_sessions: Vec::new(),
            open_tabs: Vec::new(),
            active_tab: None,
            archived_sessions: Vec::new(),
            session_folders: Default::default(),
            notifications: true,
            tray_icon: true,
            setup_dismissed: false,
            plan: None,
            auto_titles: true,
            keybindings: Default::default(),
            custom_provider_url: String::new(),
            provider_models: Default::default(),
        }
    }
}

/// Basisverzeichnis der App-Daten.
pub fn base_dir() -> PathBuf {
    if let Some(p) = std::env::var_os("KATANA_DATA_DIR") {
        return PathBuf::from(p);
    }
    dirs::config_dir().unwrap_or_else(|| PathBuf::from(".")).join("KatanaCode")
}

/// Neutrales Arbeitsverzeichnis für Code-Sessions ohne Projektordner.
pub fn workspace_dir() -> PathBuf { base_dir().join("workspace") }

pub fn is_workspace(p: &Path) -> bool {
    static DIR: std::sync::OnceLock<String> = std::sync::OnceLock::new();
    let d = DIR.get_or_init(|| workspace_dir().to_string_lossy().into_owned());
    p.to_string_lossy().trim_end_matches(['\\', '/']).eq_ignore_ascii_case(d)
}

/// Atomares Schreiben: tmp-Datei im selben Ordner, dann rename.
pub fn atomic_write(path: &Path, data: &[u8]) -> std::io::Result<()> {
    static N: AtomicU64 = AtomicU64::new(0);
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let tmp = path.with_extension(format!("tmp{}-{}", std::process::id(), N.fetch_add(1, Ordering::Relaxed)));
    std::fs::write(&tmp, data)?;
    match std::fs::rename(&tmp, path) {
        Ok(()) => Ok(()),
        Err(e) => {
            let _ = std::fs::remove_file(&tmp);
            Err(e)
        }
    }
}

impl Settings {
    pub fn load() -> Settings { Self::load_from(&base_dir()) }
    pub fn save(&self) -> anyhow::Result<()> { self.save_to(&base_dir()) }

    /// Fehlende/defekte Datei -> Defaults.
    pub fn load_from(base: &Path) -> Settings {
        std::fs::read(base.join("settings.json"))
            .ok()
            .and_then(|b| serde_json::from_slice(&b).ok())
            .unwrap_or_default()
    }

    pub fn save_to(&self, base: &Path) -> anyhow::Result<()> {
        atomic_write(&base.join("settings.json"), &serde_json::to_vec_pretty(self)?)?;
        Ok(())
    }

    /// Projekt nach vorn in die Liste der zuletzt genutzten (max. 20, ohne Duplikate).
    /// Der Ordner für Sessions ohne Projekt kommt nicht in die Liste, er schaltet nur auf „ohne Projekt“ um.
    pub fn add_recent_project(&mut self, p: &Path) {
        self.no_project = is_workspace(p);
        if self.no_project { return; }
        self.recent_projects.retain(|x| x != p);
        self.recent_projects.insert(0, p.to_path_buf());
        self.recent_projects.truncate(20);
    }
}

// ---------------- API key ----------------
// Stored in the Windows Credential Manager (keyring) only. A plaintext file is used solely under cfg!(test).
// A legacy plaintext file (apikey.txt) is migrated into the keyring and deleted.

fn fallback_path() -> PathBuf { base_dir().join("apikey.txt") }
fn use_keyring() -> bool { !cfg!(test) }

fn entry() -> Option<keyring::Entry> { keyring::Entry::new(KEYRING_SERVICE, KEYRING_USER).ok() }

pub fn get_api_key() -> Option<String> {
    if use_keyring() {
        if let Some(k) = entry().and_then(|e| e.get_password().ok()).filter(|k| !k.is_empty()) { return Some(k); }
        // migrate legacy plaintext key
        let legacy = std::fs::read_to_string(fallback_path()).ok().map(|s| s.trim().to_string()).filter(|s| !s.is_empty())?;
        if entry().map_or(false, |e| e.set_password(&legacy).is_ok()) { let _ = std::fs::remove_file(fallback_path()); }
        return Some(legacy);
    }
    std::fs::read_to_string(fallback_path()).ok().map(|s| s.trim().to_string()).filter(|s| !s.is_empty())
}

pub fn set_api_key(key: &str) -> anyhow::Result<()> {
    let key = key.trim();
    if use_keyring() {
        let e = entry().ok_or_else(|| anyhow::anyhow!("Windows Credential Manager not available - key NOT saved"))?;
        e.set_password(key).map_err(|e| anyhow::anyhow!("Could not store key securely: {e}"))?;
        let _ = std::fs::remove_file(fallback_path());
        return Ok(());
    }
    atomic_write(&fallback_path(), key.as_bytes())?;
    Ok(())
}

pub fn delete_api_key() -> anyhow::Result<()> {
    if use_keyring() { if let Some(e) = entry() { let _ = e.delete_credential(); } }
    let _ = std::fs::remove_file(fallback_path());
    Ok(())
}

/// Ist die Claude CLI eingeloggt? Prueft nur die Existenz der Credentials-Datei (Inhalt wird nie gelesen).
pub fn claude_cli_logged_in() -> bool {
    claude_home().join(".credentials.json").is_file()
}

/// `~/.claude` (env `KATANA_CLAUDE_DIR` ueberschreibt, fuer Tests).
pub fn claude_home() -> PathBuf {
    if let Some(p) = std::env::var_os("KATANA_CLAUDE_DIR") {
        return PathBuf::from(p);
    }
    dirs::home_dir().unwrap_or_else(|| PathBuf::from(".")).join(".claude")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tmp() -> PathBuf {
        let p = std::env::temp_dir().join(format!("kt-settings-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&p).unwrap();
        p
    }

    #[test]
    fn roundtrip_and_defaults() {
        let d = tmp();
        assert_eq!(Settings::load_from(&d).font_size, 14.0);
        let mut s = Settings::default();
        s.theme = Theme::Light;
        s.add_recent_project(Path::new("a"));
        s.add_recent_project(Path::new("b"));
        s.add_recent_project(Path::new("a"));
        s.save_to(&d).unwrap();
        let l = Settings::load_from(&d);
        assert_eq!(l.theme, Theme::Light);
        assert_eq!(l.recent_projects, vec![PathBuf::from("a"), PathBuf::from("b")]);
        // ohne Projekt: Liste bleibt, nur der Schalter wechselt
        s.add_recent_project(&workspace_dir());
        assert!(s.no_project && s.recent_projects == l.recent_projects);
        s.add_recent_project(Path::new("b"));
        assert!(!s.no_project);
        // partielle JSON ok
        std::fs::write(d.join("settings.json"), r#"{"font_size": 20.0}"#).unwrap();
        assert_eq!(Settings::load_from(&d).font_size, 20.0);
        let _ = std::fs::remove_dir_all(d);
    }
}

// change 001 - Settings, atomic_write, API-Key via keyring mit Datei-Fallback, CLI-Login-Erkennung
// change 002 - Felder fuer Fensterposition, Maximiert-Status, Seitenleiste
// change 003 - Security: kein Klartext-Fallback fuer den API-Key ausserhalb von Tests - Migration von apikey.txt in den Schluesselbund
// change 004 - Sprache und Seitenleisten-Modus Chat oder Code
// change 005 - Cache fuer Limits und Modelle, ausgeblendete CLI-Sessions, Standard-Denkaufwand
// change 006 - angeheftete und archivierte Sessions
// change 007 - Theme System, Benachrichtigungen und Tray-Symbol schaltbar
// change 008 - Einrichtungskarte ausblendbar
// change 009 - Abo-Art merken
// change 010 - Einstellung auto_titles
// change 011 - keybindings fuer frei belegbare Tastenkuerzel
// change 012 - eigene Anbieter-URL und Modell-Cache je Anbieter
// change 013 - Offene Tabs und aktiver Tab fuer den naechsten Start
// change 014 - Ordner-Zuordnung verschobener Sessions
// change 015 - Arbeiten ohne Projektordner: eigenes Arbeitsverzeichnis workspace und Schalter no_project
// change 016 - Test fuer no_project
