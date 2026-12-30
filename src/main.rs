#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
mod backend;
mod providers;
mod core;
mod git;
mod store;
mod ui;
mod skills;
mod proc_job;
mod update;

use crate::core::*;
use crate::git::{ops, repo};
use crate::store::{sessions::{IndexEntry, Store}, settings::{self, Settings}};
use crate::ui::{chat, commands, git_panel, input, settings_view, sidebar, theme, titlebar, toast};
use std::path::PathBuf;
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::Arc;

fn main() -> eframe::Result {
    // nach einem Update: auf die alte Instanz warten und deren EXE aufräumen
    update::after_start();
    let s = Settings::load();
    // OpenGL braucht rund ein Drittel des Arbeitsspeichers von DX12 (gemessen ~126 MB statt ~340 MB).
    // Klappt OpenGL nicht, startet die App mit DX12 neu.
    let gl = eframe::wgpu::Backends::GL;
    match eframe::run_native("Katana Code", native_options(&s, gl), Box::new({ let s = s.clone(); move |cc| Ok(Box::new(App::new(cc, s))) })) {
        Err(e) if std::env::var_os("WGPU_BACKEND").is_none() => {
            eprintln!("OpenGL renderer failed ({e}), falling back to DX12");
            eframe::run_native("Katana Code", native_options(&s, eframe::wgpu::Backends::DX12), Box::new(move |cc| Ok(Box::new(App::new(cc, s)))))
        }
        r => r,
    }
}

fn native_options(s: &Settings, backends: eframe::wgpu::Backends) -> eframe::NativeOptions {
    let mut vp = egui::ViewportBuilder::default()
        .with_inner_size([s.window_width.max(900.0), s.window_height.max(600.0)])
        .with_min_inner_size([760.0, 520.0])
        .with_decorations(false)
        .with_icon(Arc::new(egui::IconData { rgba: ui::tray::icon_rgba(64), width: 64, height: 64 }))
        .with_maximized(s.maximized)
        .with_title("Katana Code");
    if let (Some(x), Some(y)) = (s.window_x, s.window_y) {
        if (-4000.0..8000.0).contains(&x) && (-50.0..4000.0).contains(&y) { vp = vp.with_position([x, y]); }
    }
    eframe::NativeOptions {
        viewport: vp,
        wgpu_options: wgpu_options(backends),
        // Keine Aufzählung aller Windows-Schriften beim Start: eigene Schriften decken Latein, Symbole und Emoji ab,
        // CJK wird bei Bedarf nachgeladen (theme::ensure_fonts)
        system_font_fallback: false,
        ..Default::default()
    }
}

/// Renderer-Backend festlegen (Vulkan-Treiber crashen auf manchen Systemen mit 0xc0000005, daher nie Vulkan).
/// Per Umgebungsvariable `WGPU_BACKEND` weiterhin überschreibbar.
fn wgpu_options(backends: eframe::wgpu::Backends) -> eframe::WgpuConfiguration {
    let mut cfg = eframe::WgpuConfiguration::default();
    if let eframe::egui_wgpu::WgpuSetup::CreateNew(c) = &mut cfg.wgpu_setup {
        if std::env::var_os("WGPU_BACKEND").is_none() {
            c.instance_descriptor.backends = backends;
        }
    }
    cfg
}

/// Eine geöffnete Session samt (optional) laufendem Backend.
struct Live {
    rec: SessionRecord,
    rx: Option<Receiver<UiEvent>>,
    tx: Sender<UiEvent>,
    handle: Option<BackendHandle>,
    running: bool,
    /// Offene Berechtigungsanfragen (Warteschlange: Claude kann mehrere Tools parallel anfragen).
    perms: std::collections::VecDeque<chat::PermissionView>,
    slash: Vec<String>,
    dirty: bool,
    /// Befehle der CLI mit Beschreibung (aus `initialize`).
    commands: Vec<CommandInfo>,
    /// Tatsächliches Modell (aus SessionInit / set_model).
    actual_model: String,
    /// Modell-/Moduswechsel per Control-Request fehlgeschlagen: zwischen zwei Turns neu starten.
    pending_restart: bool,
    /// Hinweis während der Arbeit (z. B. API-Retry).
    note: Option<String>,
    /// Tool-Aufrufe von Subagents je Task-Aufruf.
    subs: std::collections::HashMap<String, Vec<(String, serde_json::Value)>>,
    /// Nachrichten, die nach dem aktuellen Turn gesendet werden.
    queue: Vec<String>,
    /// uuid der letzten CLI-Nachricht im laufenden Turn.
    last_uuid: Option<String>,
    /// Block-Index der eigenen Nachricht, die gerade bearbeitet wird.
    editing: Option<usize>,
    /// Nach einem Backend-Wechsel: beim nächsten Start den Verlauf als Kontext mitgeben.
    handoff: bool,
}

impl Live {
    fn new(rec: SessionRecord) -> Live {
        let (tx, rx) = channel();
        Live { rec, rx: Some(rx), tx, handle: None, running: false, perms: Default::default(), slash: vec![], dirty: false, commands: vec![], actual_model: String::new(), pending_restart: false, note: None, subs: Default::default(), queue: vec![], last_uuid: None, editing: None, handoff: false }
    }
    fn send_cmd(&self, c: BackendCmd) -> bool { self.handle.as_ref().is_some_and(|h| h.cmd_tx.send(c).is_ok()) }
}

/// Lese-/Chat-Modus: diese Tools sind gesperrt.
const CHAT_DISALLOWED: &[&str] = &["Write", "Edit", "MultiEdit", "NotebookEdit", "Bash", "ExitPlanMode"];

type GitSnap = (ops::GitStatus, Vec<ops::LogEntry>, Vec<ops::Branch>, Vec<ops::StashEntry>);

fn snapshot(cwd: &std::path::Path) -> anyhow::Result<GitSnap> {
    Ok((ops::status(cwd)?, ops::log(cwd, 50).unwrap_or_default(), ops::branches(cwd).unwrap_or_default(), ops::stash_list(cwd).unwrap_or_default()))
}

enum CmdMsg {
    Doctor(Vec<commands::Check>),
    Mcp(String),
    /// Abo-Limits aus der kurzlebigen CLI-Abfrage (None = fehlgeschlagen).
    Usage(Option<Vec<RateLimitInfo>>),
}

enum GitMsg {
    Refreshed(Box<Result<GitSnap, String>>),
    Diff(String, String),
    Info(String),
    Message(String),
    Prs(Result<Vec<repo::PullRequest>, String>),
    /// Schneller Git-Stand für Composer und Seitenleiste (None = kein Repository).
    Quick(std::path::PathBuf, Option<ui::side_panel::QuickGit>),
    PanelDiff(String, String),
    CliVersion(Result<String, String>),
    /// Automatisch erzeugter Titel: lokale Session-ID, Titel.
    Title(String, String),
    /// Modellliste eines Anbieters (auch Ergebnis von „Verbindung testen“).
    ProviderModels(String, Result<Vec<String>, String>),
    /// Status der Abo-CLIs.
    Agents(Vec<settings_view::AgentStatus>),
    /// Installierte Abo-CLIs (schnelle Suche beim Start).
    AgentsFound(Vec<BackendKind>),
    /// Releases von GitHub (true = von Hand geprüft).
    Releases(Result<Vec<update::Release>, String>, bool),
    UpdateProgress(f32),
    UpdateDownloaded(Result<PathBuf, String>),
}

const CHAT_PROMPT: &str = "You are in chat mode: a general conversation that is not tied to a code project. Answer directly and helpfully. Do not create or modify files.";

struct App {
    rt: tokio::runtime::Runtime,
    settings: Settings,
    store: Store,
    live: Vec<Live>,
    /// Skills aus Claude CLI und Claude Desktop App, im Hintergrund eingelesen.
    skills: Vec<skills::Skill>,
    skills_key: Option<(Option<std::path::PathBuf>, std::time::Instant)>,
    skills_rx: Option<std::sync::mpsc::Receiver<Vec<skills::Skill>>>,
    active: Option<usize>,
    side: sidebar::SidebarState,
    chat: chat::ChatState,
    input: input::InputState,
    set_view: settings_view::SettingsState,
    /// Eingerichtete andere Anbieter (IDs).
    provider_ready: Vec<String>,
    /// Angefangener Text je Session (Session-ID → Entwurf) und wem der aktuelle Eingabetext gehört.
    drafts: std::collections::HashMap<String, String>,
    draft_owner: Option<String>,
    draft_n: usize,
    /// Installierte Abo-CLIs.
    agents: Vec<BackendKind>,
    git: git_panel::GitViewState,
    /// Rechte Seitenleiste (Änderungen, Dateien) und schneller Git-Stand.
    panel: ui::side_panel::PanelState,
    palette: ui::palette::PaletteState,
    /// Benachrichtigungen, die gezeigt werden, wenn das Fenster im Hintergrund ist.
    notices: Vec<(String, String)>,
    /// Zuletzt angewendetes Hell/Dunkel (für Theme „System“).
    last_dark: bool,
    quick: Option<ui::side_panel::QuickGit>,
    quick_repo: bool,
    quick_at: Option<std::time::Instant>,
    quick_busy: bool,
    git_tx: Sender<GitMsg>,
    git_rx: Receiver<GitMsg>,
    ctx: egui::Context,
    last_save: std::time::Instant,
    settings_dirty: bool,
    /// Cached session index (meta files); refreshed only when something was saved/renamed/deleted.
    index: Vec<IndexEntry>,
    index_dirty: bool,
    /// Sessions of the Claude CLI (~/.claude/projects), read in the background.
    cli_index: std::sync::Arc<std::sync::Mutex<Option<Vec<IndexEntry>>>>,
    cli_scan: Option<std::time::Instant>,
    cli_cache: Vec<IndexEntry>,
    modal: Option<commands::Modal>,
    /// A response finished: ask for attention if the window is in the background.
    notify: bool,
    last_title: String,
    toasts: toast::Toasts,
    cmd_tx: Sender<CmdMsg>,
    cmd_rx: Receiver<CmdMsg>,
    /// Letzte Limit-Abfrage (None = sofort fällig, z.B. beim Start).
    last_usage_query: Option<std::time::Instant>,
    usage_busy: bool,
    was_focused: bool,
    last_running_save: std::time::Instant,
}

impl App {
    fn new(cc: &eframe::CreationContext<'_>, settings: Settings) -> Self {
        crate::ui::i18n::set_english(settings.language == settings::Language::En);
        // egui quits on Ctrl+Q by default. On German keyboards AltGr is Ctrl+Alt, so typing @ (AltGr+Q) closed the app.
        // Keyboard zoom is ours too (font size), so egui must not scale the whole UI on Ctrl +/-.
        cc.egui_ctx.options_mut(|o| { o.quit_shortcuts.clear(); o.zoom_with_keyboard = false; });
        crate::ui::win_fix::install(cc);
        backend::cli::set_cli_path(settings.claude_cli_path.clone());
        theme::apply(&cc.egui_ctx, dark_for(settings.theme, &cc.egui_ctx), settings.font_size);
        let rt = tokio::runtime::Builder::new_multi_thread().worker_threads(2).enable_all().build().expect("tokio");
        let (git_tx, git_rx) = channel();
        let (cmd_tx, cmd_rx) = channel();
        let mut app = App {
            rt, store: Store::open_default(), live: vec![], active: None, skills: vec![], skills_key: None, skills_rx: None,
            side: Default::default(), chat: chat::ChatState::default(), input: Default::default(),
            set_view: Default::default(), provider_ready: vec![], drafts: Default::default(), draft_owner: None, draft_n: 0, agents: vec![], git: git_panel::GitViewState { repo_public: false, ..Default::default() },
            panel: Default::default(), palette: Default::default(), notices: vec![], last_dark: dark_for(settings.theme, &cc.egui_ctx), quick: None, quick_repo: false, quick_at: None, quick_busy: false,
            git_tx, git_rx, ctx: cc.egui_ctx.clone(), last_save: std::time::Instant::now(), settings, settings_dirty: false,
            index: vec![], index_dirty: true, cli_index: Default::default(), cli_scan: None, cli_cache: vec![], modal: None, notify: false, last_title: String::new(), toasts: Default::default(), cmd_tx, cmd_rx,
            last_usage_query: None, usage_busy: false, was_focused: true,
            last_running_save: std::time::Instant::now(),
        };
        app.set_view.has_key = Some(settings::get_api_key().is_some());
        app.set_view.cli_logged_in = Some(settings::claude_cli_logged_in());
        app.check_cli();
        app.refresh_providers();
        app.find_agents();
        app.check_updates(false);
        app.restore_tabs();
        app.switch_context();
        app
    }

    fn is_dark(&self) -> bool { dark_for(self.settings.theme, &self.ctx) }

    /// `claude --version` im Hintergrund ausführen (Einrichtung und Einstellungen).
    fn check_cli(&mut self) {
        self.set_view.cli_version = None;
        self.set_view.cli_logged_in = Some(settings::claude_cli_logged_in());
        let tx = self.git_tx.clone(); let ctx = self.ctx.clone();
        let prog = backend::cli::program().to_string_lossy().to_string();
        std::thread::spawn(move || {
            let cwd = std::env::temp_dir();
            let r = ops::run(&prog, &cwd, &["--version"]).map(|v| v.trim().to_string()).map_err(|e| {
                let s = e.to_string();
                if s.contains("not found") || s.contains("program not found") || s.contains("cannot find") || s.contains("os error 2") { format!("{prog}: {}", crate::ui::i18n::t("nicht gefunden", "not found")) } else { s }
            });
            let _ = tx.send(GitMsg::CliVersion(r)); ctx.request_repaint();
        });
    }

    fn cwd(&self) -> PathBuf {
        self.active.and_then(|i| self.live.get(i)).map(|l| l.rec.cfg.cwd.clone())
            .or_else(|| std::env::current_dir().ok()).unwrap_or_else(|| PathBuf::from("."))
    }

    /// Aktueller Projektordner; ohne Projekt das neutrale Arbeitsverzeichnis.
    fn project(&self) -> Option<PathBuf> {
        if self.settings.no_project { return Some(settings::workspace_dir()); }
        self.settings.recent_projects.first().cloned()
    }

    fn chat_dir() -> PathBuf {
        let d = settings::base_dir().join("chat");
        let _ = std::fs::create_dir_all(&d);
        d
    }

    fn refresh_index(&mut self) {
        // rescan the CLI history in the background at most every 20 s (2 min while the window is in the background)
        let every = if self.was_focused { 20 } else { 120 };
        if self.cli_scan.map_or(true, |t| t.elapsed().as_secs() >= every) {
            self.cli_scan = Some(std::time::Instant::now());
            let slot = self.cli_index.clone(); let ctx = self.ctx.clone();
            std::thread::spawn(move || {
                let v = crate::store::sessions::list_cli_index();
                if let Ok(mut s) = slot.lock() { *s = Some(v); }
                ctx.request_repaint();
            });
        }
        if let Some(cli) = self.cli_index.lock().ok().and_then(|mut s| s.take()) {
            // only rebuild the list when something actually changed
            let same = cli.len() == self.cli_cache.len() && cli.iter().zip(&self.cli_cache).all(|(a, b)| a.id == b.id && a.updated_unix == b.updated_unix && a.title == b.title);
            if !same { self.cli_cache = cli; self.index_dirty = true; }
        }
        if self.index_dirty {
            let mut v = self.store.list_index();
            crate::store::sessions::merge_cli(&mut v, self.cli_cache.clone());
            v.retain(|e| !self.settings.hidden_sessions.contains(&e.id));
            for e in &v { theme::note_text(&e.title); }
            self.index = v; self.index_dirty = false;
        }
    }

    /// Does a session belong to the current sidebar context (Chat, or Code + current project)?
    fn matches_ctx(&self, cwd: &std::path::Path, chat_only: bool) -> bool {
        if self.settings.code_mode { !chat_only && self.project().map_or(true, |p| sidebar::same_path(cwd, &p)) } else { chat_only }
    }

    /// Tabs vom letzten Mal wieder öffnen (ohne CLI-Prozess; der startet erst beim Senden).
    fn restore_tabs(&mut self) {
        let ids = std::mem::take(&mut self.settings.open_tabs);
        let active = self.settings.active_tab.take();
        for id in &ids {
            if id.starts_with("cli:") || self.store.has(id) { self.open_saved(id); }
        }
        let want = active.and_then(|a| self.live_index(&a)).or_else(|| (!self.live.is_empty()).then(|| self.live.len() - 1));
        if let Some(i) = want { self.activate_tab(i); }
        self.settings.open_tabs = ids;
    }

    /// After a mode/project change: show the newest session of that context, or start a fresh one.
    fn switch_context(&mut self) {
        self.side.view = sidebar::View::Chat;
        if let Some(l) = self.active.and_then(|i| self.live.get(i)) {
            if self.matches_ctx(&l.rec.cfg.cwd, l.rec.cfg.chat_only) { return; }
        }
        let live_best = self.live.iter().enumerate()
            .filter(|(_, l)| self.matches_ctx(&l.rec.cfg.cwd, l.rec.cfg.chat_only))
            .max_by_key(|(_, l)| l.rec.updated_unix).map(|(i, _)| i);
        if let Some(i) = live_best { self.active = Some(i); return; }
        self.refresh_index();
        let saved = self.index.iter().find(|e| self.matches_ctx(&e.cwd, e.chat_only)).map(|e| e.id.clone());
        match saved { Some(id) => self.open_saved(&id), None => self.new_session() }
        if self.active.is_none() { self.new_session(); }
    }

    fn new_session(&mut self) {
        self.input.focus_next = true;
        let chat = !self.settings.code_mode;
        let cwd = if chat { Self::chat_dir() } else { self.project().or_else(|| std::env::current_dir().ok()).unwrap_or_default() };
        self.side.view = sidebar::View::Chat;
        self.git.status = None;
        if settings::is_workspace(&cwd) { let _ = std::fs::create_dir_all(&cwd); }
        // Reuse an idle empty session of the same context instead of piling up blank ones.
        if let Some(i) = self.live.iter().position(|l| l.rec.blocks.is_empty() && l.handle.is_none() && l.rec.cfg.chat_only == chat && sidebar::same_path(&l.rec.cfg.cwd, &cwd)) {
            self.active = Some(i);
            return;
        }
        let mut cfg = SessionConfig::new(self.settings.default_backend.clone(), self.settings.default_model.clone(), cwd,
            if chat { PermissionMode::Default } else { self.settings.default_permission_mode.clone() });
        cfg.effort = self.settings.default_effort.clone();
        if chat {
            cfg.system_prompt_append = Some(CHAT_PROMPT.into());
            cfg.chat_only = true;
            cfg.disallowed_tools = CHAT_DISALLOWED.iter().map(|s| s.to_string()).collect();
        }
        self.live.push(Live::new(crate::store::sessions::new_record(cfg)));
        self.active = Some(self.live.len() - 1);
    }

    /// Choose a project folder: switches to Code mode and shows that project's sessions.
    fn set_project(&mut self, dir: PathBuf) {
        self.settings.add_recent_project(&dir);
        self.settings.code_mode = true;
        self.settings_dirty = true;
        self.git.status = None; self.git.diff.clear();
        self.switch_context();
    }

    /// Neue Session direkt in diesem Ordner starten (ohne vorher eine alte Session von dort zu öffnen).
    fn new_session_in(&mut self, dir: PathBuf) {
        self.settings.add_recent_project(&dir);
        self.settings.code_mode = true;
        self.settings_dirty = true;
        self.git.diff.clear();
        self.new_session();
    }

    fn pick_project(&mut self) {
        let title = crate::ui::i18n::t("Projektordner wählen", "Choose project folder");
        if let Some(d) = rfd::FileDialog::new().set_title(title).set_directory(self.cwd()).pick_folder() { self.set_project(d); }
    }

    /// Fenstergröße/-position/Maximiert-Status merken (wird beim nächsten Start wiederhergestellt).
    fn track_window(&mut self, ctx: &egui::Context) {
        let (inner, outer, maxi, mini) = ctx.input(|i| { let v = i.viewport(); (v.inner_rect, v.outer_rect, v.maximized.unwrap_or(false), v.minimized.unwrap_or(false)) });
        if mini { return; }
        if maxi != self.settings.maximized { self.settings.maximized = maxi; self.settings_dirty = true; }
        if maxi { return; }
        if let Some(r) = inner {
            if r.width() >= 300.0 && r.height() >= 300.0 && ((r.width() - self.settings.window_width).abs() > 1.0 || (r.height() - self.settings.window_height).abs() > 1.0) {
                self.settings.window_width = r.width(); self.settings.window_height = r.height(); self.settings_dirty = true;
            }
        }
        if let Some(o) = outer {
            if o.min.x > -10000.0 && o.min.y > -10000.0 && (self.settings.window_x.map_or(true, |x| (x - o.min.x).abs() > 1.0) || self.settings.window_y.map_or(true, |y| (y - o.min.y).abs() > 1.0)) {
                self.settings.window_x = Some(o.min.x); self.settings.window_y = Some(o.min.y); self.settings_dirty = true;
            }
        }
    }

    fn open_saved(&mut self, id: &str) {
        if let Some(i) = self.live_index(id) { self.active = Some(i); return; }
        let rec = self.store.load(id).or_else(|_| crate::store::sessions::import_cli(id));
        match rec {
            Ok(mut rec) => {
                theme::note_text(&rec.title);
                for b in &rec.blocks { if let Block::User(t) | Block::Assistant(t) = b { theme::note_text(t); } }
                if rec.cli_session_id.is_none() { rec.cli_session_id = Some(id.trim_start_matches("cli:").to_string()); }
                // CLI-Session lokal weiterführen: eigene ID, damit Speichern/Umbenennen funktioniert (die CLI-Datei bleibt unverändert)
                if rec.id.starts_with("cli:") { rec.id = uuid::Uuid::new_v4().to_string(); self.copy_marks(id, &rec.id); }
                if !rec.cfg.chat_only && sidebar::same_path(&rec.cfg.cwd, &settings::base_dir().join("chat")) { rec.cfg.chat_only = true; }
                // alte Chat-Sessions liefen im Plan-Modus: auf Manuell + gesperrte Schreib-Tools umstellen
                if rec.cfg.chat_only && rec.cfg.disallowed_tools.is_empty() {
                    rec.cfg.permission_mode = PermissionMode::Default;
                    rec.cfg.disallowed_tools = CHAT_DISALLOWED.iter().map(|s| s.to_string()).collect();
                }
                self.live.push(Live::new(rec));
                self.active = Some(self.live.len() - 1);
            }
            Err(e) => {
                let ctx = self.ctx.clone();
                self.toasts.error(&ctx, format!("{}: {e}", crate::ui::i18n::t("Session konnte nicht geladen werden", "Could not load session")));
            }
        }
    }

    /// Tab nach vorn holen: passt Chat/Code-Modus und Projekt an die Session an.
    /// Entwurf pro Session: beim Wechsel den Eingabetext der alten Session merken und den der neuen laden.
    fn swap_draft(&mut self) {
        let now = self.active.and_then(|i| self.live.get(i)).map(|l| l.rec.id.clone());
        if now == self.draft_owner { return; }
        // gleiche Session mit neuer ID (z. B. umbenannte CLI-Session): Text behalten
        if let Some(old) = &self.draft_owner { if !self.live.iter().any(|l| &l.rec.id == old) && self.live.len() == self.draft_n { self.draft_owner = now; return; } }
        if let Some(old) = self.draft_owner.take() {
            let txt = std::mem::take(&mut self.input.text);
            if txt.trim().is_empty() { self.drafts.remove(&old); } else { self.drafts.insert(old, txt); }
        }
        if let Some(id) = &now { self.input.text = self.drafts.remove(id).unwrap_or_default(); }
        self.draft_owner = now;
        self.draft_n = self.live.len();
    }

    fn activate_tab(&mut self, i: usize) {
        let Some(l) = self.live.get(i) else { return };
        let (chat, cwd) = (l.rec.cfg.chat_only, l.rec.cfg.cwd.clone());
        if self.settings.code_mode == chat { self.settings.code_mode = !chat; self.settings_dirty = true; }
        if !chat && self.project().map_or(true, |p| !sidebar::same_path(&p, &cwd)) {
            self.settings.add_recent_project(&cwd); self.settings_dirty = true;
            self.git.status = None; self.git.diff.clear();
        }
        self.active = Some(i);
        self.side.view = sidebar::View::Chat;
        self.input.focus_next = true;
        self.quick_at = None;
    }

    /// Tab verschieben: Session von Index `from` an die Stelle von `to` (aktive Session bleibt aktiv).
    fn move_tab(&mut self, from: usize, to: usize) {
        if from == to || from >= self.live.len() || to >= self.live.len() { return; }
        let active_id = self.active.and_then(|i| self.live.get(i)).map(|l| l.rec.id.clone());
        let l = self.live.remove(from);
        self.live.insert(to, l);
        self.active = active_id.and_then(|id| self.live.iter().position(|l| l.rec.id == id));
    }

    /// Tab schließen: speichert, beendet den CLI-Prozess und wechselt zum Nachbarn.
    fn close_tab(&mut self, i: usize) {
        if i >= self.live.len() { return; }
        if !self.live[i].rec.blocks.is_empty() && self.store.save(&self.live[i].rec).is_ok() { self.index_dirty = true; }
        self.restart(i);
        self.live.remove(i);
        match self.active {
            Some(a) if a == i => {
                self.active = None;
                let visible = |l: &Live| !l.rec.blocks.is_empty() || l.running;
                let next = (i..self.live.len()).find(|&j| visible(&self.live[j])).or_else(|| (0..i.min(self.live.len())).rev().find(|&j| visible(&self.live[j])));
                match next { Some(j) => self.activate_tab(j), None => self.switch_context() }
            }
            Some(a) if a > i => self.active = Some(a - 1),
            _ => {}
        }
    }

    /// Index einer offenen Session (lokale ID oder `cli:<id>` ihrer CLI-Session).
    fn live_index(&self, id: &str) -> Option<usize> {
        let cli = id.strip_prefix("cli:");
        self.live.iter().position(|l| l.rec.id == id || cli.is_some() && l.rec.cli_session_id.as_deref() == cli)
    }

    /// Session umbenennen; eine reine CLI-Session wird dabei als lokale Kopie übernommen.
    fn rename_session(&mut self, id: &str, title: &str) {
        use crate::ui::i18n::t;
        let ctx = self.ctx.clone();
        if let Some(i) = self.live_index(id) {
            let l = &mut self.live[i];
            l.rec.title = title.trim().to_string(); l.dirty = true;
            if !l.rec.blocks.is_empty() { let _ = self.store.save(&l.rec); }
        } else if id.starts_with("cli:") {
            match crate::store::sessions::import_cli(id) {
                Ok(mut rec) => {
                    rec.id = uuid::Uuid::new_v4().to_string();
                    rec.title = title.trim().to_string();
                    self.copy_marks(id, &rec.id);
                    if let Err(e) = self.store.save(&rec) { self.toasts.error(&ctx, format!("{}: {e}", t("Umbenennen fehlgeschlagen", "Rename failed"))); }
                }
                Err(e) => self.toasts.error(&ctx, format!("{}: {e}", t("Umbenennen fehlgeschlagen", "Rename failed"))),
            }
        } else if let Err(e) = self.store.rename(id, title) {
            self.toasts.error(&ctx, format!("{}: {e}", t("Umbenennen fehlgeschlagen", "Rename failed")));
        }
        self.index_dirty = true;
    }

    /// CLI-Session bekommt eine lokale ID: Anheftung, Archiv und Ordner übernehmen.
    fn copy_marks(&mut self, old: &str, new: &str) {
        let s = &mut self.settings;
        for list in [&mut s.pinned_sessions, &mut s.archived_sessions] {
            if list.iter().any(|x| x == old) { list.push(new.to_string()); }
        }
        if let Some(f) = s.session_folders.get(old).cloned() { s.session_folders.insert(new.to_string(), f); }
        self.settings_dirty = true;
    }

    /// Session löschen. CLI-Sessions werden nur ausgeblendet (die Datei der CLI bleibt).
    fn delete_session(&mut self, id: &str) {
        let cli_id = self.index.iter().find(|e| e.id == id).and_then(|e| e.cli_id.clone()).filter(|c| !c.is_empty())
            .or_else(|| self.live_index(id).and_then(|i| self.live[i].rec.cli_session_id.clone()))
            .or_else(|| id.strip_prefix("cli:").map(String::from));
        if !id.starts_with("cli:") {
            if let Err(e) = self.store.delete(id) { let ctx = self.ctx.clone(); self.toasts.error(&ctx, e.to_string()); }
        }
        if let Some(c) = cli_id {
            let key = format!("cli:{c}");
            if !self.settings.hidden_sessions.contains(&key) { self.settings.hidden_sessions.push(key); self.settings_dirty = true; }
        }
        if self.settings.session_folders.remove(id).is_some() { self.settings_dirty = true; }
        self.index_dirty = true;
        if let Some(i) = self.live_index(id) { self.restart(i); self.live.remove(i); self.active = None; }
        if self.active.is_none() { self.switch_context(); }
    }

    fn start_backend(&mut self, idx: usize) -> Result<(), String> {
        if settings::is_workspace(&self.live[idx].rec.cfg.cwd) { let _ = std::fs::create_dir_all(&self.live[idx].rec.cfg.cwd); }
        let repaint: RepaintFn = { let c = self.ctx.clone(); Arc::new(move || c.request_repaint()) };
        let custom_url = self.settings.custom_provider_url.clone();
        let l = &mut self.live[idx];
        let mut cfg = l.rec.cfg.clone();
        // nach einem Wechsel zu einer anderen CLI: bisherigen Verlauf als Kontext mitgeben
        if l.handoff {
            l.handoff = false;
            if !cfg.backend.is_api() && !l.rec.blocks.is_empty() {
                let prev = cfg.system_prompt_append.take().unwrap_or_default();
                cfg.system_prompt_append = Some(format!("{prev}\n\nBisheriger Verlauf dieser Unterhaltung (bitte nahtlos fortsetzen):\n{}", transcript(&l.rec.blocks)).trim().to_string());
            }
        }
        if cfg.resume_id.is_none() { cfg.resume_id = l.rec.cli_session_id.clone(); }
        // API-Anbieter haben keinen eigenen Verlauf: bisherige Blöcke mitgeben (auch nach einem Anbieterwechsel)
        if cfg.backend.is_api() && cfg.seed.is_empty() { cfg.seed = backend::api::history_from_blocks(&l.rec.blocks); }
        let h = match cfg.backend.clone() {
            BackendKind::Cli => backend::cli::spawn(cfg, l.tx.clone(), repaint, self.rt.handle()),
            BackendKind::Api => {
                let key = settings::get_api_key().ok_or("Kein API-Key gespeichert – bitte unter Einstellungen hinterlegen.")?;
                backend::api::spawn(cfg, key, l.tx.clone(), repaint, self.rt.handle())
            }
            BackendKind::CodexCli | BackendKind::Antigravity => {
                let kind = backend::agent_cli::Kind::of(&cfg.backend).unwrap_or(backend::agent_cli::Kind::Codex);
                backend::agent_cli::spawn(kind, cfg, l.tx.clone(), repaint, self.rt.handle())
            }
            BackendKind::OpenAi { provider } => {
                let provider = provider.clone();
                let name = providers::name(&provider).to_string();
                let key = providers::key(&provider);
                let needs_key = providers::get(&provider).is_some_and(|p| p.auth == providers::Auth::Key && p.id != providers::CUSTOM);
                if needs_key && key.is_none() {
                    return Err(format!("{} {name} {}", crate::ui::i18n::t("Kein API-Key für", "No API key for"), crate::ui::i18n::t("– bitte unter Einstellungen → Anbieter hinterlegen.", "– please add it under Settings → Providers.")));
                }
                let base = providers::base_url(&provider, &custom_url);
                if base.is_empty() { return Err(crate::ui::i18n::t("Eigener Anbieter: keine Basis-URL eingetragen (Einstellungen → Anbieter).", "Custom provider: no base URL set (Settings → Providers).").into()); }
                if cfg.model.trim().is_empty() || cfg.model == "default" { return Err(crate::ui::i18n::t("Bitte zuerst ein Modell wählen.", "Please choose a model first.").into()); }
                backend::api::spawn_openai(cfg, backend::openai::Wire { provider, base, key }, l.tx.clone(), repaint, self.rt.handle())
            }
        };
        l.handle = Some(h);
        Ok(())
    }

    fn send(&mut self, text: String) {
        let Some(idx) = self.active else { return };
        // Claude arbeitet noch: einreihen (lokale Befehle wie /usage laufen sofort)
        if self.live[idx].running && !(text.starts_with('/') && commands::find(text.split_whitespace().next().unwrap_or("")).is_some_and(|c| commands::prompt_for(c.name).is_none())) {
            self.live[idx].queue.push(text);
            return;
        }
        if text.starts_with('/') {
            let (name, args) = match text.split_once(char::is_whitespace) {
                Some((n, a)) => (n.to_lowercase(), a.trim().to_string()),
                None => (text.to_lowercase(), String::new()),
            };
            if self.run_command(idx, &name, &args, &text) { return; }
        }
        self.send_raw(idx, text.clone(), text, vec![]);
    }

    /// Nachricht mit Bild-Anhängen senden (Anzeige: Text plus 📎-Zeilen).
    fn send_with(&mut self, idx: usize, text: String, atts: Vec<ui::attach::Attachment>) {
        if atts.is_empty() { self.send(text); return; }
        let (display, images) = Self::with_images(&text, atts);
        self.send_raw(idx, display, text, images);
    }

    fn with_images(text: &str, atts: Vec<ui::attach::Attachment>) -> (String, Vec<(String, String)>) {
        let mut display = text.to_string();
        for a in &atts { if !display.is_empty() { display.push('\n'); } display.push_str(&format!("📎 {}", a.name)); }
        (display, atts.into_iter().map(|a| (a.media, a.data)).collect())
    }

    /// Shows `display` as the user's message and sends `prompt` (plus images) to the backend.
    fn send_raw(&mut self, idx: usize, display: String, prompt: String, images: Vec<(String, String)>) {
        if self.live[idx].handle.is_none() {
            if let Err(e) = self.start_backend(idx) { self.live[idx].rec.blocks.push(Block::Error(e)); return; }
        }
        let l = &mut self.live[idx];
        l.rec.blocks.push(Block::User(display));
        crate::store::sessions::auto_title(&mut l.rec);
        l.rec.updated_unix = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
        l.running = true; l.dirty = true;
        let cmd = if images.is_empty() { BackendCmd::UserMessage(prompt) } else { BackendCmd::UserMessageWithImages { text: prompt, images } };
        if let Some(h) = &l.handle { let _ = h.cmd_tx.send(cmd); }
    }

    /// Ab Block `at` (eigene Nachricht) neu ansetzen: Verlauf ab dort verwerfen und `text` senden.
    /// CLI mit bekannter Stelle: neue Session bis zur Nachricht davor (`--resume-session-at` + `--fork-session`),
    /// das Original bleibt erhalten. Sonst (API, alte Sessions): frische Session, bisheriger Verlauf als Kontext.
    fn resend_from(&mut self, idx: usize, at: usize, text: String, atts: Vec<ui::attach::Attachment>) {
        self.restart(idx);
        let l = &mut self.live[idx];
        let at = at.min(l.rec.blocks.len());
        let earlier: Vec<Block> = l.rec.blocks[..at].to_vec();
        let has_history = earlier.iter().any(|b| matches!(b, Block::User(_)));
        let uuid = l.rec.turn_uuids.iter().filter(|(n, _)| *n <= at).max_by_key(|(n, _)| *n).map(|(_, u)| u.clone());
        l.rec.blocks.truncate(at);
        l.rec.turn_uuids.retain(|(n, _)| *n <= at);
        l.rec.last_context = 0;
        l.subs.clear();
        l.last_uuid = None;
        l.editing = None;
        l.dirty = true;
        // resume_id würde sonst die (alte) Session erzwingen; Quelle ist cli_session_id
        l.rec.cfg.resume_id = None;
        let mut prompt = text.clone();
        if !has_history {
            l.rec.cli_session_id = None;
        } else if l.rec.cfg.backend == BackendKind::Cli && uuid.is_some() && l.rec.cli_session_id.is_some() {
            l.rec.cfg.resume_at = uuid;
        } else if l.rec.cfg.backend.is_api() {
            // der Verlauf geht beim Start als seed mit
            l.rec.cli_session_id = None;
        } else {
            l.rec.cli_session_id = None;
            prompt = format!("{}\n\n{}", transcript(&earlier), text);
        }
        self.chat.reset();
        let (display, images) = Self::with_images(&text, atts);
        self.send_raw(idx, display, prompt, images);
        self.live[idx].rec.cfg.resume_at = None;
    }

    /// Modell wechseln: ohne Neustart per Control-Request; ohne laufendes Backend wirkt es beim nächsten Start.
    /// Eingerichtete Anbieter neu ermitteln (nach Key-Änderungen).
    fn refresh_providers(&mut self) {
        self.provider_ready = providers::ALL.iter().map(|p| p.id).filter(|id| providers::configured(id, &self.settings.custom_provider_url)).map(String::from).collect();
        self.set_view.provider_src.clear();
    }

    /// Modellliste eines Anbieters im Hintergrund laden.
    fn fetch_provider_models(&mut self, id: String) {
        if id == "agy" {
            let (tx, ctx) = (self.git_tx.clone(), self.ctx.clone());
            std::thread::spawn(move || {
                let r = backend::agent_cli::list_models(backend::agent_cli::Kind::Antigravity).map(|v| v.into_iter().map(|(id, _)| id).collect());
                let _ = tx.send(GitMsg::ProviderModels("agy".into(), r));
                ctx.request_repaint();
            });
            return;
        }
        self.set_view.provider_test.insert(id.clone(), None);
        let base = providers::base_url(&id, &self.settings.custom_provider_url);
        let key = providers::key(&id);
        let (tx, ctx) = (self.git_tx.clone(), self.ctx.clone());
        self.rt.spawn(async move {
            let r = providers::fetch_models(base, key).await;
            let _ = tx.send(GitMsg::ProviderModels(id, r));
            ctx.request_repaint();
        });
    }

    /// Modell eines anderen Anbieters wählen: Wechsel startet den Agent-Loop neu, der Verlauf geht mit.
    fn set_provider_model(&mut self, idx: usize, provider: String, model: String) {
        let nb = BackendKind::OpenAi { provider: provider.clone() };
        let l = &mut self.live[idx];
        l.rec.cfg.model = model.clone();
        l.actual_model.clear();
        l.dirty = true;
        if l.rec.cfg.backend != nb {
            self.switch_backend(idx, nb);
        } else {
            l.send_cmd(BackendCmd::SetModel(model.clone()));
        }
        let ctx = self.ctx.clone();
        self.toasts.info(&ctx, format!("{} {} · {}", crate::ui::i18n::t("Modell:", "Model:"), providers::name(&provider), input::short_model(&model)));
    }

    /// Backend einer Session wechseln. Bei anderer Familie gilt die Session-ID nicht mehr: der Verlauf geht als Kontext mit.
    fn switch_backend(&mut self, idx: usize, nb: BackendKind) {
        let l = &mut self.live[idx];
        if l.rec.cfg.backend == nb { return; }
        if !l.rec.cfg.backend.same_family(&nb) {
            l.rec.cli_session_id = None;
            l.rec.cfg.resume_id = None;
            l.handoff = !l.rec.blocks.is_empty();
            l.slash.clear();
        }
        l.rec.cfg.backend = nb;
        l.dirty = true;
        self.restart(idx);
    }

    /// Codex oder Antigravity mit Modell wählen.
    fn set_agent_model(&mut self, idx: usize, kind: BackendKind, model: String) {
        let same = self.live[idx].rec.cfg.backend == kind;
        { let l = &mut self.live[idx]; l.rec.cfg.model = model.clone(); l.actual_model.clear(); l.dirty = true; }
        if same { self.live[idx].send_cmd(BackendCmd::SetModel(model.clone())); } else { self.switch_backend(idx, kind.clone()); }
        let name = if kind == BackendKind::CodexCli { "Codex" } else { "Antigravity" };
        let m = if model == "default" { crate::ui::i18n::t("Standard", "Default").to_string() } else { model };
        let ctx = self.ctx.clone();
        self.toasts.info(&ctx, format!("{} {name} · {m}", crate::ui::i18n::t("Modell:", "Model:")));
    }

    /// Beim Start nur nachsehen, ob Codex und Antigravity installiert sind (Suche im PATH, kein Prozess).
    /// Version, Anmeldung und Kontingent prüft erst die Einstellungsseite (check_agents).
    fn find_agents(&mut self) {
        let (tx, ctx) = (self.git_tx.clone(), self.ctx.clone());
        std::thread::spawn(move || {
            use backend::agent_cli::{self as ac, Kind};
            let found: Vec<BackendKind> = [Kind::Codex, Kind::Antigravity].into_iter()
                .filter(|k| ac::find_program(k.program_name()).is_some())
                .map(|k| match k { Kind::Codex => BackendKind::CodexCli, Kind::Antigravity => BackendKind::Antigravity })
                .collect();
            let _ = tx.send(GitMsg::AgentsFound(found));
            ctx.request_repaint();
        });
    }

    /// Einmal beim Start (und auf Wunsch) die Releases auf GitHub abfragen.
    fn check_updates(&mut self, manual: bool) {
        self.set_view.checking_updates = true;
        let (tx, ctx) = (self.git_tx.clone(), self.ctx.clone());
        self.rt.spawn(async move {
            let r = update::fetch_releases().await;
            let _ = tx.send(GitMsg::Releases(r, manual));
            ctx.request_repaint();
        });
    }

    /// Neue Version herunterladen; danach wird die EXE getauscht und neu gestartet.
    fn install_update(&mut self) {
        let Some(Ok(list)) = &self.set_view.releases else { return };
        let Some((url, size)) = update::newer(list).and_then(|r| r.asset.clone()) else { return };
        self.set_view.update_progress = Some(0.0);
        self.set_view.update_error = None;
        let (tx, ctx) = (self.git_tx.clone(), self.ctx.clone());
        self.rt.spawn(async move {
            let (tx2, ctx2) = (tx.clone(), ctx.clone());
            let r = update::download(&url, size, move |f| { let _ = tx2.send(GitMsg::UpdateProgress(f)); ctx2.request_repaint(); }).await;
            let _ = tx.send(GitMsg::UpdateDownloaded(r));
            ctx.request_repaint();
        });
    }

    /// Status von Codex und Antigravity im Hintergrund prüfen (Version, Anmeldung, Kontingent).
    fn check_agents(&mut self) {
        let (tx, ctx) = (self.git_tx.clone(), self.ctx.clone());
        std::thread::spawn(move || {
            use backend::agent_cli::{self as ac, Kind};
            let list = [Kind::Codex, Kind::Antigravity].into_iter().map(|k| {
                let version = ac::version(k);
                let ok = version.is_ok();
                settings_view::AgentStatus { kind: k, version, login: if ok { ac::login_status(k) } else { None }, usage: if ok { ac::usage_text(k) } else { None } }
            }).collect();
            let _ = tx.send(GitMsg::Agents(list));
            ctx.request_repaint();
        });
    }

    fn set_model(&mut self, idx: usize, m: String) {
        // zurück von einem anderen Anbieter zu Claude: Standard-Verbindung, Verlauf geht als Kontext mit
        if !matches!(self.live[idx].rec.cfg.backend, BackendKind::Cli | BackendKind::Api) {
            let b = if self.settings.default_backend == BackendKind::Api { BackendKind::Api } else { BackendKind::Cli };
            self.switch_backend(idx, b);
        }
        let l = &mut self.live[idx];
        l.rec.cfg.model = m.clone();
        l.actual_model.clear();
        l.dirty = true;
        l.send_cmd(BackendCmd::SetModel(m.clone()));
        self.settings.default_model = m.clone();
        self.settings_dirty = true;
        let ctx = self.ctx.clone();
        let label = input::model_display(&m, &self.settings.models_cache);
        self.toasts.info(&ctx, format!("{} {label}", crate::ui::i18n::t("Modell:", "Model:")));
    }

    /// Modus wechseln: ohne Neustart per Control-Request.
    fn set_perm(&mut self, idx: usize, m: PermissionMode) {
        let l = &mut self.live[idx];
        if l.rec.cfg.permission_mode == m { return; }
        l.rec.cfg.permission_mode = m.clone();
        l.dirty = true;
        l.send_cmd(BackendCmd::SetPermissionMode(m.clone()));
        if !l.rec.cfg.chat_only { self.settings.default_permission_mode = m.clone(); self.settings_dirty = true; }
        let ctx = self.ctx.clone();
        self.toasts.info(&ctx, format!("{} {}", crate::ui::i18n::t("Modus:", "Mode:"), settings_view::perm_label(&m)));
    }

    /// Denkaufwand ändern (CLI-Flag `--effort`): wirkt nach einem Neustart zwischen zwei Turns.
    fn set_effort(&mut self, idx: usize, e: Option<String>) {
        let l = &mut self.live[idx];
        l.rec.cfg.effort = e.clone();
        l.dirty = true;
        if l.handle.is_some() { if l.running { l.pending_restart = true; } else { self.restart(idx); } }
        self.settings.default_effort = e.clone();
        self.settings_dirty = true;
        let ctx = self.ctx.clone();
        self.toasts.info(&ctx, format!("{} {}", crate::ui::i18n::t("Denkaufwand:", "Effort:"), input::effort_label(e.as_deref())));
    }

    /// Opens a session and syncs the sidebar context (Chat/Code + project) to it.
    fn select_session(&mut self, id: &str) {
        self.input.focus_next = true;
        self.open_saved(id);
        self.side.view = sidebar::View::Chat;
        let project = self.project();
        if let Some(l) = self.active.and_then(|i| self.live.get(i)) {
            let (chat_only, cwd) = (l.rec.cfg.chat_only, l.rec.cfg.cwd.clone());
            if chat_only { if self.settings.code_mode { self.settings.code_mode = false; self.settings_dirty = true; } }
            else if !self.settings.code_mode || project.as_deref().map_or(true, |pp| !sidebar::same_path(pp, &cwd)) {
                self.settings.code_mode = true; self.settings.add_recent_project(&cwd); self.settings_dirty = true;
            }
        }
    }

    fn export(&mut self, idx: usize) {
        use crate::ui::i18n::t;
        let rec = &self.live[idx].rec;
        let mut md = format!("# {}\n\n", sidebar::display_title(&rec.title));
        for b in &rec.blocks {
            match b {
                Block::User(s) => md.push_str(&format!("**{}:**\n\n{s}\n\n", t("Du", "You"))),
                Block::Assistant(s) => md.push_str(&format!("**Claude:**\n\n{s}\n\n")),
                Block::Tool { name, input, .. } => md.push_str(&format!("> `{name}` {}\n\n", chat::tool_summary(name, input).lines().next().unwrap_or(""))),
                Block::Error(e) => md.push_str(&format!("> ⚠ {e}\n\n")),
                Block::Thinking(_) => {}
            }
        }
        let fname: String = sidebar::display_title(&rec.title).chars().map(|c| if c.is_alphanumeric() || c == '-' || c == ' ' { c } else { '_' }).collect::<String>().trim().replace(' ', "-");
        let dir = if rec.cfg.chat_only { dirs::document_dir().unwrap_or_else(|| rec.cfg.cwd.clone()) } else { rec.cfg.cwd.clone() };
        let ctx = self.ctx.clone();
        if let Some(path) = rfd::FileDialog::new().set_directory(dir).set_file_name(format!("{fname}.md")).add_filter("Markdown", &["md"]).save_file() {
            match std::fs::write(&path, md) {
                Ok(_) => self.toasts.info(&ctx, format!("{} {}", t("Exportiert:", "Exported:"), path.display())),
                Err(e) => self.toasts.error(&ctx, format!("{}: {e}", t("Export fehlgeschlagen", "Export failed"))),
            }
        }
    }

    /// Skills im Hintergrund neu einlesen: beim Start, beim Projektwechsel und alle 2 Minuten.
    fn refresh_skills(&mut self, ctx: &egui::Context) {
        if let Some(rx) = &self.skills_rx {
            match rx.try_recv() {
                Ok(v) => { self.skills = v; self.skills_rx = None; }
                Err(std::sync::mpsc::TryRecvError::Empty) => return,
                Err(_) => self.skills_rx = None,
            }
        }
        let cwd = self.active.and_then(|i| self.live.get(i)).filter(|l| !l.rec.cfg.chat_only).map(|l| l.rec.cfg.cwd.clone());
        let stale = match &self.skills_key { None => true, Some((c, at)) => *c != cwd || at.elapsed() > std::time::Duration::from_secs(120) };
        if !stale { return; }
        self.skills_key = Some((cwd.clone(), std::time::Instant::now()));
        let (tx, rx) = std::sync::mpsc::channel();
        self.skills_rx = Some(rx);
        let ctx = ctx.clone();
        std::thread::spawn(move || { let _ = tx.send(skills::scan(cwd.as_deref())); ctx.request_repaint(); });
    }

    /// Local slash commands. Returns false if the text should go to the backend unchanged.
    fn run_command(&mut self, idx: usize, name: &str, args: &str, raw: &str) -> bool {
        use crate::ui::i18n::t;
        use commands::Modal;
        let ctx = self.ctx.clone();
        let is_cli = self.live[idx].rec.cfg.backend == BackendKind::Cli;
        let chat_only = self.live[idx].rec.cfg.chat_only;
        match name {
            "/help" => self.modal = Some(Modal::Help),
            "/clear" => {
                let l = &mut self.live[idx];
                l.rec.blocks.clear(); l.rec.cli_session_id = None; l.rec.cfg.resume_id = None; l.rec.last_context = 0; l.dirty = true;
                self.chat.reset(); self.restart(idx);
                self.toasts.info(&ctx, t("Verlauf geleert – neuer Kontext", "History cleared – fresh context"));
            }
            "/new" => self.new_session(),
            "/model" => if args.is_empty() { self.input.open_model = true } else { self.set_model(idx, args.to_string()) },
            "/effort" => {
                let e = args.trim().to_lowercase();
                if e.is_empty() { self.input.open_model = true } else { self.set_effort(idx, if e == "default" || e == "auto" { None } else { Some(e) }) }
            }
            "/permissions" | "/mode" => if args.is_empty() { self.input.open_mode = true } else if let Some(m) = PermissionMode::from_cli(args.trim()) { self.set_perm(idx, m) } else { self.input.open_mode = true },
            "/plan" => self.set_perm(idx, PermissionMode::Plan),
            "/usage" | "/cost" => self.modal = Some(Modal::Usage),
            "/context" => self.modal = Some(Modal::Context),
            "/status" => self.modal = Some(Modal::Status),
            "/doctor" => {
                self.modal = Some(Modal::Doctor(None));
                let tx = self.cmd_tx.clone();
                let (cli, key) = (settings::claude_cli_logged_in(), settings::get_api_key().is_some());
                std::thread::spawn(move || { let _ = tx.send(CmdMsg::Doctor(commands::doctor(cli, key))); ctx.request_repaint(); });
            }
            "/memory" => {
                let path = self.live[idx].rec.cfg.cwd.join("CLAUDE.md");
                let text = std::fs::read_to_string(&path);
                self.modal = Some(Modal::Memory { existed: text.is_ok(), text: text.unwrap_or_default(), path });
            }
            "/resume" => self.modal = Some(Modal::Resume(String::new())),
            "/thinking" => {
                let a = args.trim().to_lowercase();
                let tokens = if a.is_empty() || a == "off" || a == "aus" || a == "0" { None } else { a.trim_end_matches('k').parse::<u32>().ok().map(|n| if a.ends_with('k') { n * 1000 } else { n }) };
                self.live[idx].send_cmd(BackendCmd::SetThinking(tokens));
                let msg = match tokens { Some(n) => format!("{} {n}", t("Denk-Budget:", "Thinking budget:")), None => t("Denk-Budget: Standard", "Thinking budget: default").to_string() };
                self.toasts.info(&ctx, msg);
            }
            "/rename" => {
                if args.is_empty() { self.input.text = "/rename ".into(); self.input.focus_next = true; }
                else { let l = &mut self.live[idx]; l.rec.title = args.to_string(); l.dirty = true; self.index_dirty = true; self.toasts.info(&ctx, t("Umbenannt", "Renamed")); }
            }
            "/export" => self.export(idx),
            "/mcp" => {
                self.modal = Some(Modal::Mcp(None));
                let tx = self.cmd_tx.clone();
                let cwd = self.live[idx].rec.cfg.cwd.clone();
                std::thread::spawn(move || {
                    let out = ops::run_output("claude", &cwd, &["mcp", "list"])
                        .map(|o| format!("{}{}", String::from_utf8_lossy(&o.stdout), String::from_utf8_lossy(&o.stderr)))
                        .unwrap_or_else(|e| e.to_string());
                    let _ = tx.send(CmdMsg::Mcp(out)); ctx.request_repaint();
                });
            }
            "/agents" => self.modal = Some(Modal::Agents(commands::agents(&self.live[idx].rec.cfg.cwd))),
            "/git" => { self.settings.code_mode = true; self.side.view = sidebar::View::Git; self.refresh_git(); }
            "/create_repo" => {
                self.side.view = sidebar::View::Git; self.git.create_open = true;
                self.git.repo_name = repo::sanitize_repo_name(&self.cwd().file_name().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default());
                self.refresh_git();
            }
            "/config" | "/settings" => self.side.view = sidebar::View::Settings,
            "/theme" => {
                self.settings.theme = if self.is_dark() { settings::Theme::Light } else { settings::Theme::Dark };
                theme::apply(&ctx, self.is_dark(), self.settings.font_size);
                self.chat.reset(); self.settings_dirty = true;
            }
            "/language" => {
                self.settings.language = if self.settings.language == settings::Language::En { settings::Language::De } else { settings::Language::En };
                crate::ui::i18n::set_english(self.settings.language == settings::Language::En);
                self.chat.reset(); self.settings_dirty = true;
            }
            "/exit" | "/quit" => ctx.send_viewport_cmd(egui::ViewportCommand::Close),
            "/compact" => {
                if is_cli { return false; }
                self.toasts.error(&ctx, t("/compact gibt es nur mit der Claude CLI. Alternativ /clear.", "/compact needs the Claude CLI connection. Use /clear instead."));
            }
            n if commands::prompt_for(n).is_some() => {
                if chat_only { self.toasts.error(&ctx, t("Dieser Befehl braucht ein Projekt (Code-Modus).", "This command needs a project (Code mode).")); return true; }
                let mut pr = commands::prompt_for(n).unwrap_or_default().to_string();
                if !args.is_empty() { pr.push_str(&format!("\n\nAdditional instructions: {args}")); }
                self.send_raw(idx, raw.to_string(), pr, vec![]);
            }
            _ => {
                // Skills: the Claude CLI runs its own skills; desktop skills and other models get the SKILL.md in the prompt
                let skill = skills::find(&self.skills, name).cloned();
                let bare = name.trim_start_matches('/');
                let cli_knows = self.live[idx].slash.iter().any(|s| s.trim_start_matches('/').eq_ignore_ascii_case(bare));
                if is_cli && (cli_knows || skill.as_ref().is_some_and(|s| s.source.is_cli())) { return false; }
                if let Some(s) = skill {
                    let file_access = matches!(self.live[idx].rec.cfg.backend, BackendKind::Cli | BackendKind::CodexCli | BackendKind::Antigravity);
                    let pr = skills::prompt(&s, args, file_access);
                    self.send_raw(idx, raw.to_string(), pr, vec![]);
                    return true;
                }
                if is_cli { return false; } // other custom CLI commands (plugins) are handled by claude itself
                self.toasts.error(&ctx, format!("{}: {name}  –  /help", t("Unbekannter Befehl", "Unknown command")));
            }
        }
        true
    }

    /// Pfad zur Claude CLI wählen (claude.exe oder claude.cmd).
    fn pick_cli(&mut self) {
        if let Some(f) = rfd::FileDialog::new().set_title(crate::ui::i18n::t("Claude CLI wählen", "Choose Claude CLI")).add_filter("claude", &["exe", "cmd", "bat", "ps1"]).pick_file() {
            backend::cli::set_cli_path(Some(f.clone()));
            self.settings.claude_cli_path = Some(f);
            self.settings_dirty = true;
            self.check_cli();
        }
    }

    /// Alle lokal gespeicherten Sessions löschen; CLI-Sessions nur ausblenden.
    fn wipe_sessions(&mut self) {
        for l in &mut self.live {
            if let Some(h) = l.handle.take() { let _ = h.cmd_tx.send(BackendCmd::Shutdown); }
        }
        let mut n = 0;
        for e in self.index.clone() {
            if e.id.starts_with("cli:") { if !self.settings.hidden_sessions.contains(&e.id) { self.settings.hidden_sessions.push(e.id.clone()); } }
            else if self.store.delete(&e.id).is_ok() { n += 1; }
        }
        for e in self.cli_cache.clone() {
            if !self.settings.hidden_sessions.contains(&e.id) { self.settings.hidden_sessions.push(e.id.clone()); }
        }
        self.settings.pinned_sessions.clear();
        self.settings.archived_sessions.clear();
        self.settings.session_folders.clear();
        self.settings_dirty = true;
        self.live.clear();
        self.active = None;
        self.index_dirty = true;
        self.chat.reset();
        self.switch_context();
        let ctx = self.ctx.clone();
        self.toasts.info(&ctx, format!("{n} {}", crate::ui::i18n::t("Sessions gelöscht", "sessions deleted")));
    }

    /// Datei über den Dialog anhängen: als @-Erwähnung in den Composer.
    fn attach_file(&mut self, idx: usize) {
        let cwd = self.live[idx].rec.cfg.cwd.clone();
        if let Some(files) = rfd::FileDialog::new().set_directory(&cwd).pick_files() {
            self.add_files(files, &cwd);
        }
    }

    /// Bilder werden echte Anhänge, andere Dateien @-Erwähnungen.
    fn add_files(&mut self, files: Vec<std::path::PathBuf>, cwd: &std::path::Path) {
        for f in files {
            if ui::attach::is_image(&f) {
                match ui::attach::from_path(&self.ctx, &f) {
                    Ok(a) => self.input.attachments.push(a),
                    Err(e) => { let ctx = self.ctx.clone(); self.toasts.error(&ctx, e); }
                }
                continue;
            }
            let shown = f.strip_prefix(cwd).map(|r| r.to_string_lossy().replace('\\', "/")).unwrap_or_else(|_| f.display().to_string());
            if !self.input.text.is_empty() && !self.input.text.ends_with(' ') { self.input.text.push(' '); }
            self.input.text.push_str(&format!("@{shown} "));
        }
        self.input.focus_next = true;
    }

    /// Laufende Antwort abbrechen: Turn per interrupt beenden, offene Rückfragen verwerfen.
    fn stop(&mut self, idx: usize) {
        let l = &mut self.live[idx];
        l.send_cmd(BackendCmd::Interrupt);
        l.running = false; l.perms.clear(); l.note = None; l.dirty = true;
    }

    fn restart(&mut self, idx: usize) {
        let l = &mut self.live[idx];
        if let Some(h) = l.handle.take() { let _ = h.cmd_tx.send(BackendCmd::Shutdown); }
        l.running = false; l.dirty = true; l.perms.clear();
    }

    fn poll_backend(&mut self) {
        let mut notify = false;
        let mut limits: Vec<RateLimitInfo> = vec![];
        let mut restart: Vec<usize> = vec![];
        let mut infos: Vec<String> = vec![];
        let mut notices: Vec<(String, String)> = vec![];
        let mut titles: Vec<(String, PathBuf, String)> = vec![];
        let mut plan: Option<String> = None;
        let mut new_models: Option<Vec<ModelInfo>> = None;
        for (li, l) in self.live.iter_mut().enumerate() {
            let Some(rx) = &l.rx else { continue };
            while let Ok(ev) = rx.try_recv() {
                l.dirty = true;
                match ev {
                    UiEvent::SessionInit { session_id, slash_commands, model, .. } => {
                        l.rec.cli_session_id = Some(session_id); l.slash = slash_commands;
                        if !model.is_empty() { l.actual_model = model; }
                    }
                    UiEvent::RateLimit(r) => limits.push(r),
                    UiEvent::Capabilities { models, commands, subscription } => {
                        l.commands = commands;
                        if let Some(s) = subscription.filter(|s| !s.is_empty()) { plan = Some(s); }
                        if !models.is_empty() { new_models = Some(models); }
                    }
                    UiEvent::ModeChanged(m) => if l.rec.cfg.permission_mode != m { l.rec.cfg.permission_mode = m; },
                    UiEvent::ModelChanged(m) => l.actual_model = m,
                    UiEvent::ControlFailed { subtype, error } => {
                        if !error.is_empty() && subtype != "get_usage" { infos.push(format!("Fehler: {subtype}: {error}")); }
                        if matches!(subtype.as_str(), "set_model" | "set_permission_mode" | "set_max_thinking_tokens") {
                            if l.running { l.pending_restart = true; } else { restart.push(li); }
                        }
                    }
                    UiEvent::Context(n) => l.rec.last_context = n,
                    UiEvent::SubTool { parent, name, input } => l.subs.entry(parent).or_default().push((name, input)),
                    UiEvent::Compacted { pre_tokens } => {
                        infos.push(format!("{} ({} → …)", crate::ui::i18n::t("Verlauf zusammengefasst", "History compacted"), crate::ui::i18n::tokens(pre_tokens)));
                    }
                    UiEvent::Retrying { attempt, delay_ms, error } => {
                        l.note = Some(format!("{} {attempt} · {}s · {}", crate::ui::i18n::t("Neuer Versuch", "Retry"), delay_ms / 1000, error.chars().take(80).collect::<String>()));
                    }
                    UiEvent::TextDelta(t) => { theme::note_text(&t); match l.rec.blocks.last_mut() { Some(Block::Assistant(s)) => s.push_str(&t), _ => l.rec.blocks.push(Block::Assistant(t)) } },
                    UiEvent::ThinkingDelta(t) => match l.rec.blocks.last_mut() { Some(Block::Thinking(s)) => s.push_str(&t), _ => l.rec.blocks.push(Block::Thinking(t)) },
                    UiEvent::ToolUse { id, name, input } => l.rec.blocks.push(Block::Tool { id, name, input, output: None, is_error: false }),
                    UiEvent::ToolResult { id, output, is_error } => {
                        for b in l.rec.blocks.iter_mut().rev() {
                            if let Block::Tool { id: tid, output: o, is_error: e, .. } = b { if *tid == id { *o = Some(output); *e = is_error; break; } }
                        }
                    }
                    UiEvent::PermissionRequest { id, tool, input } => {
                        notices.push((sidebar::display_title(&l.rec.title).to_string(), format!("{} {tool}", crate::ui::i18n::t("Claude wartet auf deine Freigabe:", "Claude needs your approval:"))));
                        l.perms.push_back(chat::PermissionView { id, tool, input });
                    }
                    UiEvent::MessageUuid(u) => l.last_uuid = Some(u),
                    UiEvent::TurnDone { cost_usd, input_tokens, output_tokens, duration_ms } => {
                        let n = l.rec.blocks.len();
                        l.rec.turn_stats.retain(|s| s.0 != n);
                        l.rec.turn_stats.push((n, duration_ms, output_tokens, cost_usd.unwrap_or(0.0)));
                        let last = l.rec.blocks.iter().rev().find_map(|b| if let Block::Assistant(a) = b { Some(a.as_str()) } else { None }).unwrap_or("");
                        notices.push((format!("✓ {}", sidebar::display_title(&l.rec.title)), ui::tray::short(last, 120)));
                        if let Some(u) = l.last_uuid.take() {
                            let n = l.rec.blocks.len();
                            l.rec.turn_uuids.retain(|(k, _)| *k != n);
                            l.rec.turn_uuids.push((n, u));
                        }
                        l.running = false; l.rec.total_cost_usd += cost_usd.unwrap_or(0.0); notify = true; l.note = None; l.perms.clear();
                        l.rec.tokens_in += input_tokens; l.rec.tokens_out += output_tokens; l.rec.turns += 1;
                        if l.rec.turns == 1 && crate::store::sessions::has_auto_title(&l.rec) {
                            let first = l.rec.blocks.iter().find_map(|b| if let Block::User(t) = b { Some(t.clone()) } else { None }).unwrap_or_default();
                            if !first.trim().is_empty() { titles.push((l.rec.id.clone(), l.rec.cfg.cwd.clone(), crate::store::sessions::title_prompt(&first, last))); }
                        }
                        if l.rec.last_context == 0 { l.rec.last_context = input_tokens; }
                        if l.pending_restart { l.pending_restart = false; restart.push(li); }
                        else { l.send_cmd(BackendCmd::QueryUsage); }
                    }
                    UiEvent::Error(e) => {
                        if chat::is_limit_error(&e) { l.send_cmd(BackendCmd::QueryUsage); }
                        l.rec.blocks.push(Block::Error(e)); l.running = false;
                    }
                    UiEvent::Closed => { l.running = false; l.handle = None; l.perms.clear(); }
                }
            }
        }
        if self.settings.auto_titles {
            for (id, cwd, prompt) in titles {
                let tx = self.git_tx.clone(); let ctx = self.ctx.clone();
                std::thread::spawn(move || {
                    let cwd = if cwd.is_dir() { cwd } else { std::env::temp_dir() };
                    if let Ok(raw) = backend::cli::ask_once(&cwd, &prompt) {
                        let t = crate::store::sessions::clean_title(&raw);
                        if !t.is_empty() { let _ = tx.send(GitMsg::Title(id, t)); ctx.request_repaint(); }
                    }
                });
            }
        }
        if notify { self.notify = true; self.quick_at = None; }
        self.notices.extend(notices);
        if let Some(pl) = plan { if self.settings.plan.as_deref() != Some(pl.as_str()) { self.settings.plan = Some(pl); self.settings_dirty = true; } }
        // Warteschlange: nächste Nachricht senden, sobald der Turn fertig ist
        let ready: Vec<usize> = self.live.iter().enumerate().filter(|(_, l)| !l.running && !l.queue.is_empty() && l.perms.is_empty()).map(|(i, _)| i).collect();
        for i in ready {
            let t = self.live[i].queue.remove(0);
            let prev = self.active;
            self.active = Some(i);
            self.send(t);
            self.active = prev;
        }
        if let Some(m) = new_models { if m != self.settings.models_cache { self.settings.models_cache = m; self.settings_dirty = true; } }
        for i in restart { self.restart(i); }
        for r in limits { self.update_limit(r); }
        let ctx = self.ctx.clone();
        for i in infos { self.toasts.info(&ctx, i); }
    }

    /// Neuen Stand eines Abo-Limits übernehmen (global, in den Settings gecacht).
    fn update_limit(&mut self, r: RateLimitInfo) {
        match self.settings.limits_cache.iter_mut().find(|x| x.kind == r.kind) {
            Some(x) => *x = r,
            None => self.settings.limits_cache.push(r),
        }
        self.settings_dirty = true;
    }

    /// Abo-Limits live halten: sofort beim Start, alle 5 Min. im Vordergrund (15 Min. im Hintergrund)
    /// und beim Zurückkehren ins Fenster. Läuft eine Claude-Session, fragt sie per Control-Protokoll,
    /// sonst eine kurzlebige CLI ohne Prompt (keine Tokens). Zwischen den Abfragen schläft die UI.
    fn poll_usage(&mut self, ctx: &egui::Context) {
        let focused = ctx.input(|i| i.viewport().focused.unwrap_or(true));
        let refocus = focused && !self.was_focused;
        self.was_focused = focused;
        let interval = if focused { 300 } else { 900 };
        let age = self.last_usage_query.map(|t| t.elapsed().as_secs());
        let due = match age { None => true, Some(a) => a >= interval || (refocus && a >= 60) };
        if !due {
            // die UI zum nächsten Termin aufwecken (sonst zeichnet egui im Leerlauf nicht neu)
            let left = interval.saturating_sub(age.unwrap_or(0)).max(1);
            ctx.request_repaint_after(std::time::Duration::from_secs(left));
            return;
        }
        self.last_usage_query = Some(std::time::Instant::now());
        ctx.request_repaint_after(std::time::Duration::from_secs(interval));
        if let Some(l) = self.live.iter().find(|l| l.handle.is_some() && l.rec.cfg.backend == BackendKind::Cli) {
            l.send_cmd(BackendCmd::QueryUsage);
            return;
        }
        if self.usage_busy || self.set_view.cli_logged_in != Some(true) { return; }
        self.usage_busy = true;
        let tx = self.cmd_tx.clone(); let ctx = ctx.clone();
        let cwd = settings::base_dir();
        std::thread::spawn(move || {
            let _ = std::fs::create_dir_all(&cwd);
            let r = backend::cli::query_usage_once(&cwd).ok();
            let _ = tx.send(CmdMsg::Usage(r)); ctx.request_repaint();
        });
    }

    fn autosave(&mut self) {
        if self.last_save.elapsed().as_secs() < 2 { return; }
        self.last_save = std::time::Instant::now();
        if self.settings_dirty { if self.settings.save().is_ok() { self.settings_dirty = false; } }
        // während einer Antwort höchstens alle 10 s speichern (Schutz bei Absturz in langen Turns)
        let running_due = self.last_running_save.elapsed().as_secs() >= 10;
        if running_due { self.last_running_save = std::time::Instant::now(); }
        for l in &mut self.live {
            if l.dirty && !l.rec.blocks.is_empty() && (!l.running || running_due) {
                l.rec.updated_unix = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
                if self.store.save(&l.rec).is_ok() { l.dirty = false; self.index_dirty = true; }
            }
        }
    }

    // ---------- Git (Threads, Ergebnis über Kanal) ----------
    fn refresh_git(&mut self) {
        let cwd = self.cwd(); let tx = self.git_tx.clone(); let ctx = self.ctx.clone();
        self.git.busy = true;
        std::thread::spawn(move || {
            let r = if !ops::is_repo(&cwd) { Err("NOT_REPO".to_string()) } else {
                snapshot(&cwd).map_err(|e| e.to_string())
            };
            let _ = tx.send(GitMsg::Refreshed(Box::new(r))); ctx.request_repaint();
        });
    }

    fn git_op<F: FnOnce(&std::path::Path) -> anyhow::Result<String> + Send + 'static>(&mut self, f: F) {
        let cwd = self.cwd(); let tx = self.git_tx.clone(); let ctx = self.ctx.clone();
        self.git.busy = true;
        std::thread::spawn(move || {
            let m = match f(&cwd) { Ok(s) => s, Err(e) => format!("Fehler: {e}") };
            let _ = tx.send(GitMsg::Info(m));
            if let Ok(s) = snapshot(&cwd) { let _ = tx.send(GitMsg::Refreshed(Box::new(Ok(s)))); }
            ctx.request_repaint();
        });
    }

    fn handle_git(&mut self, a: git_panel::GitAction) {
        use git_panel::GitAction as G;
        match a {
            G::Refresh => self.refresh_git(),
            G::Stage(p) => self.git_op(move |c| ops::stage(c, &p).map(|_| String::new())),
            G::Unstage(p) => self.git_op(move |c| ops::unstage(c, &p).map(|_| String::new())),
            G::StageAll => self.git_op(|c| ops::stage_all(c).map(|_| String::new())),
            G::Discard(p) => self.git_op(move |c| ops::discard(c, &p).map(|_| format!("{p} zurückgesetzt"))),
            G::Commit(m) => { self.git.message.clear(); self.git_op(move |c| ops::commit(c, &m, false)) }
            G::Checkout(n) => self.git_op(move |c| ops::checkout(c, &n).map(|_| format!("Auf {n} gewechselt"))),
            G::CreateBranch(n) => self.git_op(move |c| ops::create_branch(c, &n, true).map(|_| format!("Branch {n} erstellt"))),
            G::DeleteBranch(n) => self.git_op(move |c| ops::delete_branch(c, &n, false).map(|_| format!("Branch {n} gelöscht"))),
            G::Fetch => self.git_op(|c| ops::fetch(c)),
            G::StashPush => self.git_op(|c| ops::stash_push(c, None, true)),
            G::StashPop => self.git_op(|c| ops::stash_pop(c)),
            G::LoadPrs => {
                let cwd = self.cwd(); let tx = self.git_tx.clone(); let ctx = self.ctx.clone();
                self.git.busy = true;
                std::thread::spawn(move || { let _ = tx.send(GitMsg::Prs(repo::list_prs(&cwd).map_err(|e| e.to_string()))); ctx.request_repaint(); });
            }
            G::CreatePr { title, body } => self.git_op(move |c| repo::create_pr(c, &title, &body).map(|u| format!("Pull Request: {u}"))),
            G::Push => self.git_op(|c| ops::push(c)),
            G::Pull => self.git_op(|c| ops::pull(c)),
            G::Init => self.git_op(|c| ops::init(c).map(|_| "Repository initialisiert".into())),
            G::CreateRepo { name, desc, public } => self.git_op(move |c| {
                let v = if public { repo::Visibility::Public } else { repo::Visibility::Private };
                repo::create_repo(c, &name, v, &desc).map(|u| format!("Repo erstellt: {u}"))
            }),
            G::ShowDiff { path, staged } => {
                let cwd = self.cwd(); let tx = self.git_tx.clone(); let ctx = self.ctx.clone();
                std::thread::spawn(move || {
                    let d = ops::diff(&cwd, &ops::DiffTarget::File { path: path.clone(), staged }).unwrap_or_else(|e| e.to_string());
                    let _ = tx.send(GitMsg::Diff(path, d)); ctx.request_repaint();
                });
            }
            G::GenerateMessage => {
                let cwd = self.cwd(); let tx = self.git_tx.clone(); let ctx = self.ctx.clone();
                self.git.busy = true;
                std::thread::spawn(move || {
                    let r = (|| -> anyhow::Result<String> {
                        use std::io::Write;
                        let c = ops::suggest_commit_message_context(&cwd)?;
                        let mut ch = ops::command("claude", &cwd).args(["-p", "--model", "haiku"])
                            .stdin(std::process::Stdio::piped()).stdout(std::process::Stdio::piped()).stderr(std::process::Stdio::null()).spawn()?;
                        crate::proc_job::adopt_std(&ch);
                        let prompt = format!("Schreibe eine kurze Git-Commit-Nachricht (Betreff max. 72 Zeichen, optional kurzer Body) für diese Änderungen. Antworte nur mit der Nachricht.\n\n{c}");
                        ch.stdin.take().unwrap().write_all(prompt.as_bytes())?;
                        let o = ch.wait_with_output()?;
                        Ok(String::from_utf8_lossy(&o.stdout).trim().to_string())
                    })();
                    let _ = tx.send(match r { Ok(m) => GitMsg::Message(m), Err(e) => GitMsg::Info(format!("Fehler: {e}")) });
                    ctx.request_repaint();
                });
            }
        }
    }

    fn poll_cmd(&mut self) {
        while let Ok(m) = self.cmd_rx.try_recv() {
            match (m, self.modal.as_mut()) {
                (CmdMsg::Doctor(v), Some(commands::Modal::Doctor(r))) => *r = Some(v),
                (CmdMsg::Mcp(v), Some(commands::Modal::Mcp(r))) => *r = Some(v),
                (CmdMsg::Usage(v), _) => { self.usage_busy = false; for r in v.unwrap_or_default() { self.update_limit(r); } }
                _ => {}
            }
        }
    }

    /// Branch und geänderte Dateien im Hintergrund holen (alle 15 s, nach jeder Antwort, bei Projektwechsel).
    fn poll_quick_git(&mut self) {
        if self.quick_busy || self.side.view != sidebar::View::Chat { return; }
        let Some(l) = self.active.and_then(|i| self.live.get(i)) else { return };
        if l.rec.cfg.chat_only { return; }
        let cwd = l.rec.cfg.cwd.clone();
        let every = if self.was_focused { 15 } else { 90 }; // im Hintergrund seltener git status
        let stale = self.quick_at.map_or(true, |t| t.elapsed().as_secs() >= every) || self.quick.as_ref().map_or(self.quick_repo, |q| q.cwd != cwd);
        if !stale { return; }
        self.quick_busy = true;
        self.quick_at = Some(std::time::Instant::now());
        let tx = self.git_tx.clone(); let ctx = self.ctx.clone();
        std::thread::spawn(move || {
            let q = if !ops::is_repo(&cwd) { None } else {
                ops::status(&cwd).ok().map(|s| ui::side_panel::QuickGit {
                    cwd: cwd.clone(), branch: s.branch.clone(), ahead: s.ahead, behind: s.behind,
                    files: s.files.iter().map(|f| {
                        let c = if f.untracked { '?' } else if f.conflicted { '!' } else if f.worktree_status != '.' { f.worktree_status } else { f.index_status };
                        (c, f.path.replace('\\', "/"))
                    }).collect(),
                })
            };
            let _ = tx.send(GitMsg::Quick(cwd, q)); ctx.request_repaint();
        });
    }

    fn poll_git(&mut self) {
        while let Ok(m) = self.git_rx.try_recv() {
            self.git.busy = false;
            match m {
                GitMsg::Refreshed(r) => match *r {
                    Ok((s, l, b, st)) => { self.git.status = Some(s); self.git.log = l; self.git.branches = b; self.git.stashes = st; self.git.not_repo = false; }
                    Err(e) => { self.git.status = None; self.git.not_repo = e == "NOT_REPO"; if !self.git.not_repo { self.git.info = e; } }
                },
                GitMsg::Diff(t, d) => { self.git.diff_title = t; self.git.diff = d; }
                GitMsg::Quick(cwd, q) => {
                    self.quick_busy = false;
                    self.quick_repo = q.is_some();
                    self.quick = Some(q.unwrap_or(ui::side_panel::QuickGit { cwd, ..Default::default() }));
                }
                GitMsg::PanelDiff(f, d) => self.panel.diff = Some((f, d)),
                GitMsg::CliVersion(r) => self.set_view.cli_version = Some(r),
                GitMsg::Agents(list) => {
                    self.agents = list.iter().filter(|a| a.version.is_ok()).map(|a| match a.kind { backend::agent_cli::Kind::Codex => BackendKind::CodexCli, backend::agent_cli::Kind::Antigravity => BackendKind::Antigravity }).collect();
                    if self.agents.contains(&BackendKind::Antigravity) && !self.settings.provider_models.contains_key("agy") { self.fetch_provider_models("agy".into()); }
                    self.set_view.agents = Some(list);
                }
                GitMsg::Releases(r, manual) => {
                    self.set_view.checking_updates = false;
                    let ctx = self.ctx.clone();
                    if let Ok(list) = &r {
                        if let Some(n) = update::newer(list) {
                            let msg = format!("{} {} – {}", crate::ui::i18n::t("Neue Version", "New version"), n.tag, crate::ui::i18n::t("Einstellungen → Über → Jetzt aktualisieren", "Settings → About → Update now"));
                            self.toasts.info(&ctx, msg.clone());
                            if self.settings.notifications { ui::tray::notify("Katana Code", &msg); }
                        } else if manual {
                            self.toasts.info(&ctx, crate::ui::i18n::t("Katana Code ist aktuell", "Katana Code is up to date"));
                        }
                    } else if manual {
                        if let Err(e) = &r { self.toasts.error(&ctx, e.clone()); }
                    }
                    // ein Fehler beim stillen Start-Check überschreibt keine schon geladene Liste
                    if r.is_ok() || manual || self.set_view.releases.is_none() { self.set_view.releases = Some(r); }
                }
                GitMsg::UpdateProgress(f) => if self.set_view.update_progress.is_some() { self.set_view.update_progress = Some(f) },
                GitMsg::UpdateDownloaded(r) => {
                    let ctx = self.ctx.clone();
                    match r.and_then(|p| update::install_and_restart(&p)) {
                        Ok(()) => ctx.send_viewport_cmd(egui::ViewportCommand::Close),
                        Err(e) => {
                            self.set_view.update_progress = None;
                            self.set_view.update_error = Some(format!("{}: {e}", crate::ui::i18n::t("Update fehlgeschlagen", "Update failed")));
                            self.toasts.error(&ctx, crate::ui::i18n::t("Update fehlgeschlagen", "Update failed"));
                        }
                    }
                }
                GitMsg::AgentsFound(found) => {
                    if self.set_view.agents.is_none() { self.agents = found; }
                    if self.agents.contains(&BackendKind::Antigravity) && !self.settings.provider_models.contains_key("agy") { self.fetch_provider_models("agy".into()); }
                }
                GitMsg::ProviderModels(id, r) => {
                    match &r {
                        Ok(v) => { self.settings.provider_models.insert(id.clone(), v.clone()); self.settings_dirty = true; }
                        Err(e) => { let ctx = self.ctx.clone(); self.toasts.error(&ctx, format!("{}: {e}", providers::name(&id))); }
                    }
                    self.set_view.provider_test.insert(id, Some(r.map(|v| v.len())));
                }
                GitMsg::Title(id, title) => {
                    if let Some(l) = self.live.iter_mut().find(|l| l.rec.id == id) {
                        if crate::store::sessions::has_auto_title(&l.rec) {
                            l.rec.title = title;
                            if self.store.save(&l.rec).is_ok() { self.index_dirty = true; }
                        }
                    }
                }
                GitMsg::Info(i) => if !i.is_empty() { if i.starts_with("Fehler") { self.toasts.error(&self.ctx, i.clone()); } else { self.toasts.info(&self.ctx, i.clone()); } self.git.info = i },
                GitMsg::Message(m) => self.git.message = m,
                GitMsg::Prs(r) => match r { Ok(v) => self.git.prs = Some(v), Err(e) => { self.git.prs = Some(vec![]); self.toasts.error(&self.ctx, e); } },
            }
        }
    }
}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut egui::Ui, _f: &mut eframe::Frame) {
        use crate::ui::i18n::t;
        theme::ensure_fonts(ui.ctx());
        self.poll_backend();
        self.poll_git();
        self.poll_cmd();
        self.poll_usage(&ui.ctx().clone());
        self.track_window(ui.ctx());
        self.autosave();
        self.refresh_index();
        self.refresh_skills(ui.ctx());
        self.swap_draft();
        // Esc gehört der offenen Rückfrage-Karte (= Nein), sonst stoppt es die Antwort
        let any_running = self.active.and_then(|i| self.live.get(i)).map_or(false, |l| l.running && l.perms.is_empty());
        // Tastenkürzel aus der eigenen Belegung (Einstellungen → Tastenkürzel); während der Aufnahme eines Kürzels ruhen sie
        let km = ui::keymap::Keymap::new(&self.settings.keybindings);
        let in_chat = self.side.view == sidebar::View::Chat;
        let capturing = self.set_view.capturing.is_some();
        let k = ui.input_mut(|i| {
            use ui::keymap::Action as A;
            let mut p = |a: A, ok: bool| ok && !capturing && km.pressed(i, a);
            // Strg+Shift-Kombinationen zuerst, damit Strg+X nicht die Shift-Variante schluckt
            [
                p(A::Palette, true), p(A::Git, true), p(A::Model, in_chat), p(A::Effort, in_chat), p(A::Mode, in_chat),
                p(A::Changes, in_chat), p(A::CycleMode, in_chat), p(A::NewSession, true), p(A::Settings, true),
                p(A::ToggleSidebar, true), p(A::OpenFolder, true), p(A::Search, true), p(A::ZoomIn, true),
                p(A::ZoomOut, true), p(A::ZoomReset, true),
                p(A::PrevTab, true), p(A::NextTab, true), p(A::CloseTab, true),
            ]
        });
        let [k_pal, k_git, k_model, k_effort, k_mode, k_panel, k_cycle, k_new, k_set, k_side, k_open, k_search, k_zin, k_zout, k_z0, k_prev_tab, k_next_tab, k_close_tab] = k;
        let k_esc = any_running && !capturing && ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape));
        if k_panel { self.panel.open = !self.panel.open; if self.panel.open { self.quick_at = None; } }
        if k_pal { self.palette.toggle(); }
        // Theme „System“ folgt Windows: bei Wechsel neu anwenden
        let dark = self.is_dark();
        if dark != self.last_dark { self.last_dark = dark; theme::apply(ui.ctx(), dark, self.settings.font_size); self.chat.reset(); }
        self.poll_quick_git();
        if k_model || k_effort { self.input.open_model = true; }
        if k_mode { self.input.open_mode = true; }
        let maxi = ui.ctx().input(|i| i.viewport().maximized.unwrap_or(false));
        let p = theme::pal_ui(ui);

        // Session items: cached index + live (unsaved) sessions
        // CLI-Sessions aus dem internen Chat-Ordner gehören in den Chat-Bereich, nicht unter die Projekte
        let chat_dir = settings::base_dir().join("chat");
        let mut items: Vec<sidebar::SessionItem> = self.index.iter()
            .filter(|e| self.live_index(&e.id).is_none())
            .map(|e| sidebar::SessionItem { id: e.id.clone(), title: e.title.clone(), cwd: e.cwd.clone(), folder: sidebar::home_folder(&e.cwd), updated_unix: e.updated_unix, running: false, tokens: e.tokens, chat_only: e.chat_only || sidebar::same_path(&e.cwd, &chat_dir), pinned: false, archived: false })
            .collect();
        for l in &self.live {
            if l.rec.blocks.is_empty() && !l.running { continue; }
            items.push(sidebar::SessionItem { id: l.rec.id.clone(), title: l.rec.title.clone(), cwd: l.rec.cfg.cwd.clone(), folder: sidebar::home_folder(&l.rec.cfg.cwd), updated_unix: l.rec.updated_unix, running: l.running, tokens: l.rec.tokens_in + l.rec.tokens_out, chat_only: l.rec.cfg.chat_only, pinned: false, archived: false });
        }
        for it in items.iter_mut() {
            it.pinned = self.settings.pinned_sessions.contains(&it.id);
            it.archived = self.settings.archived_sessions.contains(&it.id);
            if let Some(f) = self.settings.session_folders.get(&it.id) { it.folder = f.clone(); }
        }
        let total_tokens: u64 = items.iter().map(|i| i.tokens).sum();
        let active_id = self.active.and_then(|i| self.live.get(i)).map(|l| l.rec.id.clone());
        let project = self.project();
        if k_search { self.settings.sidebar_open = true; self.side.focus_search = true; }

        // ---- Sidebar (full height, holds the window lights) ----
        let mut side_actions = vec![];
        if self.settings.sidebar_open {
            let inp = sidebar::SidebarInput {
                sessions: &items, active: active_id.as_deref(), code_mode: self.settings.code_mode,
                project: if self.settings.code_mode { project.as_deref() } else { None },
                recent: &self.settings.recent_projects, maximized: maxi, limits: &self.settings.limits_cache,
            };
            let r = egui::Panel::left("sidebar").default_size(self.settings.sidebar_width.round()).size_range(230.0..=440.0).resizable(true)
                .frame(egui::Frame::new().fill(p.sidebar).inner_margin(egui::Margin { left: 10, right: 10, top: 4, bottom: 0 }))
                .show(ui, |ui| { side_actions = sidebar::show(ui, &mut self.side, &inp); });
            let w = r.response.rect.width().round();
            if (w - self.settings.sidebar_width).abs() > 1.0 { self.settings.sidebar_width = w; self.settings_dirty = true; }
        }

        // ---- Top bar ----
        let (title, subtitle) = match self.side.view {
            sidebar::View::Chat => self.active.and_then(|i| self.live.get(i)).map(|l| (
                sidebar::display_title(&l.rec.title).to_string(),
                if l.rec.cfg.chat_only { "Chat".to_string() } else { sidebar::project_name(&l.rec.cfg.cwd) },
            )).unwrap_or_default(),
            sidebar::View::Git => ("Git".to_string(), project.as_deref().map(sidebar::project_name).unwrap_or_default()),
            sidebar::View::Settings => (t("Einstellungen", "Settings").to_string(), String::new()),
        };
        // Tabs: alle offenen Sessions mit Inhalt (plus die aktive)
        let tab_idx: Vec<usize> = self.live.iter().enumerate()
            .filter(|(i, l)| !l.rec.blocks.is_empty() || l.running || Some(*i) == self.active)
            .map(|(i, _)| i).collect();
        let tabs: Vec<titlebar::TabInfo> = tab_idx.iter().map(|&i| {
            let l = &self.live[i];
            titlebar::TabInfo { title: sidebar::display_title(&l.rec.title).to_string(), running: l.running, waiting: !l.perms.is_empty(), chat: l.rec.cfg.chat_only }
        }).collect();
        let active_tab = if self.side.view == sidebar::View::Chat { self.active.and_then(|a| tab_idx.iter().position(|&i| i == a)) } else { None };
        let mut top_actions = vec![];
        egui::Panel::top("topbar").exact_size(titlebar::HEIGHT).resizable(false).show_separator_line(false)
            .frame(egui::Frame::new().fill(p.bg))
            .show(ui, |ui| { top_actions = titlebar::top_bar(ui, &title, &subtitle, self.settings.sidebar_open, maxi, &tabs, active_tab); });
        if (k_next_tab || k_prev_tab) && tab_idx.len() >= 2 {
            let cur = active_tab.unwrap_or(0);
            let n = if k_next_tab { (cur + 1) % tab_idx.len() } else { (cur + tab_idx.len() - 1) % tab_idx.len() };
            top_actions.push(titlebar::TitleAction::SelectTab(n));
        }
        if k_close_tab { if let Some(n) = active_tab { top_actions.push(titlebar::TitleAction::CloseTab(n)); } }
        // Strg+1 … Strg+8: Tab an dieser Stelle, Strg+9: letzter Tab (wie im Browser)
        if !capturing && tab_idx.len() >= 2 {
            use egui::Key::*;
            let keys = [Num1, Num2, Num3, Num4, Num5, Num6, Num7, Num8, Num9];
            let hit = ui.input_mut(|i| keys.iter().position(|k| i.consume_key(egui::Modifiers::COMMAND, *k)));
            if let Some(k) = hit {
                let n = if k == 8 { tab_idx.len() - 1 } else { k };
                if n < tab_idx.len() { top_actions.push(titlebar::TitleAction::SelectTab(n)); }
            }
        }

        let mut pick = k_open;
        for a in top_actions {
            match a {
                titlebar::TitleAction::ToggleSidebar => { self.settings.sidebar_open = !self.settings.sidebar_open; self.settings_dirty = true; }
                titlebar::TitleAction::SelectTab(n) => if let Some(&i) = tab_idx.get(n) { self.activate_tab(i) },
                titlebar::TitleAction::CloseTab(n) => if let Some(&i) = tab_idx.get(n) { self.close_tab(i) },
                titlebar::TitleAction::MoveTab(a, b) => if let (Some(&i), Some(&j)) = (tab_idx.get(a), tab_idx.get(b)) { self.move_tab(i, j) },
                titlebar::TitleAction::NewTab => self.new_session(),
            }
        }
        for a in side_actions {
            match a {
                sidebar::SidebarAction::NewSession => self.new_session(),
                sidebar::SidebarAction::Select(id) => self.select_session(&id),
                sidebar::SidebarAction::Rename(id, tt) => self.rename_session(&id, &tt),
                sidebar::SidebarAction::Delete(id) => self.delete_session(&id),
                sidebar::SidebarAction::Pin(id, on) => {
                    self.settings.pinned_sessions.retain(|x| *x != id);
                    if on { self.settings.pinned_sessions.push(id); }
                    self.settings_dirty = true;
                }
                sidebar::SidebarAction::Archive(id, on) => {
                    self.settings.archived_sessions.retain(|x| *x != id);
                    self.settings.pinned_sessions.retain(|x| *x != id);
                    if on { self.settings.archived_sessions.push(id); }
                    self.settings_dirty = true;
                }
                sidebar::SidebarAction::MoveToFolder(id, dir) => { self.settings.session_folders.insert(id, dir); self.settings_dirty = true; }
                sidebar::SidebarAction::ResetFolder(id) => { self.settings.session_folders.remove(&id); self.settings_dirty = true; }
                sidebar::SidebarAction::SwitchView(v) => { self.side.view = v; if v == sidebar::View::Git { self.refresh_git(); } }
                sidebar::SidebarAction::SetCodeMode(m) => { self.settings.code_mode = m; self.settings_dirty = true; self.switch_context(); }
                sidebar::SidebarAction::PickProject => pick = true,
                sidebar::SidebarAction::OpenProject(d) => self.set_project(d),
                sidebar::SidebarAction::NewSessionIn(d) => self.new_session_in(d),
                sidebar::SidebarAction::ToggleSidebar => { self.settings.sidebar_open = !self.settings.sidebar_open; self.settings_dirty = true; }
            }
        }
        if k_side { self.settings.sidebar_open = !self.settings.sidebar_open; self.settings_dirty = true; }
        if pick { self.pick_project(); }
        if k_new { self.new_session(); }
        if k_set { self.side.view = sidebar::View::Settings; }
        if k_git { self.settings.code_mode = true; self.side.view = sidebar::View::Git; self.refresh_git(); }
        if k_zin || k_zout || k_z0 {
            self.settings.font_size = if k_z0 { 14.0 } else { (self.settings.font_size + if k_zin { 1.0 } else { -1.0 }).clamp(11.0, 22.0) };
            theme::apply(ui.ctx(), self.is_dark(), self.settings.font_size);
            self.settings_dirty = true;
        }
        if self.active.map_or(true, |i| i >= self.live.len()) { self.active = None; self.switch_context(); }
        let idx = self.active.unwrap();
        let mut card_actions = vec![];
        if self.side.view == sidebar::View::Chat && self.modal.is_none() {
            if let Some(pv) = self.live[idx].perms.front().cloned() {
                self.chat.set_session(&self.live[idx].rec.id);
                if let Some(a) = chat::permission_keys(ui.ctx(), &mut self.chat, &pv, self.input.text.trim().is_empty()) { card_actions.push(a); }
            }
        }
        if k_cycle && !self.live[idx].rec.cfg.chat_only {
            let next = self.live[idx].rec.cfg.permission_mode.next();
            self.set_perm(idx, next);
        }
        if k_esc { self.stop(idx); }
        if let Some(cmd) = ui::palette::show(ui.ctx(), &mut self.palette, &km) {
            use ui::palette::Cmd as C;
            match cmd {
                C::NewSession => self.new_session(),
                C::OpenFolder => self.pick_project(),
                C::Search => { self.settings.sidebar_open = true; self.side.focus_search = true; }
                C::Settings => self.side.view = sidebar::View::Settings,
                C::Git => { self.settings.code_mode = true; self.side.view = sidebar::View::Git; self.refresh_git(); }
                C::ToggleSidebar => { self.settings.sidebar_open = !self.settings.sidebar_open; self.settings_dirty = true; }
                C::Changes | C::Files => {
                    self.side.view = sidebar::View::Chat;
                    self.panel.open = true; self.quick_at = None;
                    self.panel.tab = if cmd == C::Files { ui::side_panel::Tab::Files } else { ui::side_panel::Tab::Changes };
                }
                C::Model => { self.side.view = sidebar::View::Chat; self.input.open_model = true; }
                C::Mode => { self.side.view = sidebar::View::Chat; self.input.open_mode = true; }
                C::Usage => self.modal = Some(commands::Modal::Usage),
                C::Context => self.modal = Some(commands::Modal::Context),
                C::Help => self.modal = Some(commands::Modal::Help),
                C::Stop => self.stop(idx),
                C::ThemeSystem | C::ThemeLight | C::ThemeDark => {
                    self.settings.theme = match cmd { C::ThemeLight => settings::Theme::Light, C::ThemeDark => settings::Theme::Dark, _ => settings::Theme::System };
                    self.settings_dirty = true;
                }
                C::LangDe | C::LangEn => {
                    self.settings.language = if cmd == C::LangEn { settings::Language::En } else { settings::Language::De };
                    crate::ui::i18n::set_english(cmd == C::LangEn);
                    self.chat.reset(); self.settings_dirty = true;
                }
                C::ZoomIn | C::ZoomOut | C::ZoomReset => {
                    self.settings.font_size = match cmd { C::ZoomReset => 14.0, C::ZoomIn => (self.settings.font_size + 1.0).min(22.0), _ => (self.settings.font_size - 1.0).max(11.0) };
                    theme::apply(ui.ctx(), self.is_dark(), self.settings.font_size);
                    self.settings_dirty = true;
                }
                C::ToggleNotifications => {
                    self.settings.notifications = !self.settings.notifications;
                    self.settings_dirty = true;
                    let msg = if self.settings.notifications { t("Benachrichtigungen an", "Notifications on") } else { t("Benachrichtigungen aus", "Notifications off") };
                    self.toasts.info(ui.ctx(), msg);
                }
            }
        }

        // ---- Main area ----
        let mut input_actions = vec![];
        let mut chat_actions = vec![];
        let mut git_actions = vec![];
        let mut set_actions = vec![];
        let mut panel_actions: Vec<ui::side_panel::PanelAction> = vec![];
        let mut setup_actions: Vec<ui::onboarding::SetupAction> = vec![];
        egui::CentralPanel::default().frame(egui::Frame::new().fill(p.bg).inner_margin(egui::Margin { left: 24, right: 24, top: 0, bottom: 10 })).show(ui, |ui| {
            match self.side.view {
                sidebar::View::Chat => {
                    let l = &self.live[idx];
                    // rechte Seitenleiste: Änderungen und Dateien
                    if self.panel.open && !l.rec.cfg.chat_only {
                        let touched = ui::side_panel::touched_files(&l.rec.blocks, &l.rec.cfg.cwd);
                        let quick = self.quick.as_ref().filter(|q| q.cwd == l.rec.cfg.cwd);
                        let cwd = l.rec.cfg.cwd.clone();
                        let ctx = ui.ctx().clone();
                        let panel = &mut self.panel;
                        let quick_repo = self.quick_repo;
                        egui::Panel::right("side_panel").default_size(330.0).size_range(240.0..=640.0).resizable(true)
                            .frame(egui::Frame::new().fill(p.sidebar).inner_margin(10).corner_radius(10))
                            .show(ui, |ui| {
                                self.input.with_files(&cwd, &ctx, |files| {
                                    let inp = ui::side_panel::PanelInput { git: quick, touched: &touched, files, is_repo: quick_repo || quick.is_none() };
                                    panel_actions = ui::side_panel::show(ui, panel, &inp);
                                });
                            });
                    }
                    egui::Panel::bottom("input").frame(egui::Frame::new().fill(p.bg).inner_margin(egui::Margin::symmetric(0, 6))).resizable(false).show_separator_line(false).show(ui, |ui| {
                        let info = input::InputInfo { extra_slash: &l.slash, skills: &self.skills, running: l.running, model: &l.rec.cfg.model, backend: &l.rec.cfg.backend, perm: &l.rec.cfg.permission_mode, cwd: &l.rec.cfg.cwd, context: l.rec.last_context, chat_only: l.rec.cfg.chat_only, limits: &self.settings.limits_cache, actual_model: &l.actual_model, models: &self.settings.models_cache, effort: l.rec.cfg.effort.as_deref(), note: l.note.as_deref(), queued: &l.queue, todos: chat::open_todos(&l.rec.blocks), editing: l.editing.is_some(),
                            git: self.quick.as_ref().filter(|q| q.cwd == l.rec.cfg.cwd && self.quick_repo).map(|q| (q.branch.as_deref().unwrap_or("HEAD"), q.files.len())),
                            providers: &self.provider_ready, provider_models: &self.settings.provider_models, agents: &self.agents };
                        // same column as the chat (centered, max 780) instead of the full width
                        let avail = ui.available_width();
                        let w = (avail - 40.0).clamp(200.0, 780.0).round();
                        let pad = ((avail - w) / 2.0).max(0.0).round();
                        ui.horizontal(|ui| {
                            ui.add_space(theme::snapped_pad(ui, pad));
                            ui.vertical(|ui| { ui.set_width(w); input_actions = input::show(ui, &mut self.input, &info); });
                        });
                    });
                    egui::CentralPanel::default().frame(egui::Frame::NONE).show(ui, |ui| {
                        // Einrichtung: CLI fehlt oder nicht angemeldet (nur im leeren Chat)
                        if l.rec.blocks.is_empty() && l.rec.cfg.backend == BackendKind::Cli && !self.settings.setup_dismissed {
                            let project = if l.rec.cfg.chat_only { None } else { Some(l.rec.cfg.cwd.as_path()) };
                            let info = ui::onboarding::SetupInfo {
                                cli: self.set_view.cli_version.as_ref(), logged_in: self.set_view.cli_logged_in.unwrap_or(false),
                                has_key: self.set_view.has_key.unwrap_or(false), code_mode: !l.rec.cfg.chat_only, project,
                            };
                            if ui::onboarding::needed(&info) {
                                let avail = ui.available_width();
                                let w = (avail - 40.0).clamp(200.0, 680.0).round();
                                ui.add_space(24.0);
                                ui.horizontal(|ui| {
                                    ui.add_space(theme::snapped_pad(ui, ((avail - w) / 2.0).max(0.0).round()));
                                    ui.vertical(|ui| { ui.set_width(w); setup_actions = ui::onboarding::show(ui, &info); });
                                });
                            }
                        }
                        self.chat.set_session(&l.rec.id);
                        self.chat.font_size = self.settings.font_size;
                        self.chat.chat_only = l.rec.cfg.chat_only;
                        self.chat.turn_stats.clone_from(&l.rec.turn_stats);
                        chat_actions = chat::show(ui, &mut self.chat, &l.rec.blocks, l.running, l.perms.front(), &l.subs);
                    });
                }
                sidebar::View::Git => egui::ScrollArea::vertical().show(ui, |ui| { git_actions = git_panel::show(ui, &mut self.git); }).inner,
                sidebar::View::Settings => { set_actions = settings_view::show(ui, &mut self.set_view, &mut self.settings); }
            }
        });

        chat_actions.extend(card_actions);
        for a in chat_actions {
            match a {
                chat::ChatAction::Reply(r, mode) => {
                    let l = &mut self.live[idx];
                    l.perms.retain(|p| p.id != r.id);
                    l.send_cmd(BackendCmd::PermissionReplyCmd(r));
                    if let Some(m) = mode { self.set_perm(idx, m); }
                }

                // a suggestion ending in a space is a sentence starter: put it in the composer
                chat::ChatAction::Suggest(tx) => if tx.ends_with(' ') { self.input.text = tx; self.input.focus_next = true; } else { self.send(tx); },
                chat::ChatAction::Retry => {
                    // Retry ersetzt die letzte Antwort – auch im Gedächtnis der CLI (neu ansetzen vor der letzten Nachricht)
                    let l = &self.live[idx];
                    if !l.running {
                        if let Some(pos) = l.rec.blocks.iter().rposition(|b| matches!(b, Block::User(_))) {
                            if let Block::User(u) = l.rec.blocks[pos].clone() {
                                let text = u.lines().filter(|x| !x.starts_with("📎 ")).collect::<Vec<_>>().join("\n");
                                self.resend_from(idx, pos, text, vec![]);
                            }
                        }
                    }
                }
                chat::ChatAction::Edit(i) => {
                    if let Some(Block::User(u)) = self.live[idx].rec.blocks.get(i).cloned() {
                        self.input.text = u.lines().filter(|x| !x.starts_with("📎 ")).collect::<Vec<_>>().join("\n");
                        self.input.focus_next = true;
                        self.live[idx].editing = Some(i);
                    }
                }
            }
        }
        for a in input_actions {
            match a {
                input::InputAction::Send(tx) => {
                    let atts = std::mem::take(&mut self.input.attachments);
                    if let Some(at) = self.live[idx].editing.take() {
                        self.resend_from(idx, at, tx, atts);
                    } else if self.live[idx].running && !atts.is_empty() {
                        // Bilder lassen sich nicht einreihen: zurück in den Composer
                        self.input.text = tx;
                        self.input.attachments = atts;
                        self.toasts.info(ui.ctx(), t("Bilder können nach dieser Antwort gesendet werden.", "Images can be sent after this answer."));
                    } else {
                        self.send_with(idx, tx, atts);
                    }
                }
                input::InputAction::CancelEdit => { self.live[idx].editing = None; self.input.text.clear(); }
                input::InputAction::TogglePanel(tab) => {
                    if self.panel.open && self.panel.tab == tab { self.panel.open = false; } else { self.panel.open = true; self.panel.tab = tab; self.quick_at = None; }
                }
                input::InputAction::Stop => self.stop(idx),
                input::InputAction::SetModel(m) => self.set_model(idx, m),
                input::InputAction::SetProviderModel(pv, m) => self.set_provider_model(idx, pv, m),
                input::InputAction::SetAgentModel(k, m) => self.set_agent_model(idx, k, m),
                input::InputAction::LoadProviderModels(pv) => self.fetch_provider_models(pv),
                input::InputAction::OpenProviders => { self.side.view = sidebar::View::Settings; self.set_view.page = settings_view::Page::Providers; }
                input::InputAction::SetEffort(e) => self.set_effort(idx, e),
                input::InputAction::SetMode(m) => {
                    if m == PermissionMode::BypassPermissions { self.toasts.error(ui.ctx(), t("Achtung: Ohne Rückfrage führt Claude alles direkt aus.", "Careful: Claude now runs everything without asking.")); }
                    self.set_perm(idx, m)
                }
                input::InputAction::AttachFile => self.attach_file(idx),
                input::InputAction::RemoveQueued(i) => { let q = &mut self.live[idx].queue; if i < q.len() { q.remove(i); } }
                input::InputAction::AddDir => {
                    if let Some(d) = rfd::FileDialog::new().set_title(t("Ordner hinzufügen", "Add folder")).pick_folder() {
                        let l = &mut self.live[idx];
                        if !l.rec.cfg.extra_dirs.contains(&d) { l.rec.cfg.extra_dirs.push(d.clone()); l.dirty = true; }
                        if l.handle.is_some() { if l.running { l.pending_restart = true; } else { self.restart(idx); } }
                        self.toasts.info(ui.ctx(), format!("{} {}", t("Ordner hinzugefügt:", "Folder added:"), d.display()));
                    }
                }
                input::InputAction::OpenContext => self.modal = Some(commands::Modal::Context),
                input::InputAction::SetBackend(b) => { self.live[idx].rec.cfg.backend = b.clone(); self.settings.default_backend = b; self.settings_dirty = true; self.restart(idx); }
            }
        }
        for a in git_actions { self.handle_git(a); }
        for a in set_actions {
            match a {
                settings_view::SettingsAction::SaveApiKey(k) => { self.set_view.status = match settings::set_api_key(&k) { Ok(_) => t("API-Key gespeichert.", "API key saved.").into(), Err(e) => format!("{}: {e}", t("Fehler", "Error")) }; self.set_view.has_key = Some(settings::get_api_key().is_some()); }
                settings_view::SettingsAction::DeleteApiKey => { let _ = settings::delete_api_key(); self.set_view.has_key = Some(false); }
                settings_view::SettingsAction::SaveProviderKey(id, k) => {
                    match providers::set_key(&id, &k) {
                        Ok(()) => { self.refresh_providers(); self.fetch_provider_models(id); }
                        Err(e) => self.toasts.error(ui.ctx(), format!("{}: {e}", t("Fehler", "Error"))),
                    }
                }
                settings_view::SettingsAction::DeleteProviderKey(id) => { providers::delete_key(&id); self.settings.provider_models.remove(&id); self.set_view.provider_test.remove(&id); self.refresh_providers(); self.settings_dirty = true; }
                settings_view::SettingsAction::TestProvider(id) => self.fetch_provider_models(id),
                settings_view::SettingsAction::CheckAgents => self.check_agents(),
                settings_view::SettingsAction::CheckUpdates => self.check_updates(true),
                settings_view::SettingsAction::InstallUpdate => self.install_update(),
                settings_view::SettingsAction::OpenUrl(u) => { let _ = std::process::Command::new("explorer").arg(u).spawn(); }
                settings_view::SettingsAction::LoginAgent(k) => {
                    if let Err(e) = backend::agent_cli::open_login(k) { self.toasts.error(ui.ctx(), e); }
                    else { self.toasts.info(ui.ctx(), t("Anmeldung im Konsolenfenster abschließen, dann „Status prüfen“.", "Finish signing in in the console window, then click Check status.")); }
                }
                settings_view::SettingsAction::Changed => {
                    crate::ui::i18n::set_english(self.settings.language == settings::Language::En);
                    theme::apply(ui.ctx(), self.is_dark(), self.settings.font_size);
                    if !self.settings.tray_icon { ui::tray::remove(); }
                    self.refresh_providers();
                    self.chat.reset();
                    self.settings_dirty = true;
                }
                settings_view::SettingsAction::CheckGh => { let g = repo::gh_auth_status(); self.set_view.gh_info = Some(g.message); }
                settings_view::SettingsAction::OpenDataDir => { let _ = std::process::Command::new("explorer").arg(settings::base_dir()).spawn(); }
                settings_view::SettingsAction::TestCli => self.check_cli(),
                settings_view::SettingsAction::PickCli => self.pick_cli(),
                settings_view::SettingsAction::ResetCli => {
                    self.settings.claude_cli_path = None; self.settings_dirty = true;
                    backend::cli::set_cli_path(None);
                    self.check_cli();
                }
                settings_view::SettingsAction::EditGlobalMemory => {
                    let path = settings::claude_home().join("CLAUDE.md");
                    let text = std::fs::read_to_string(&path);
                    self.modal = Some(commands::Modal::Memory { existed: text.is_ok(), text: text.unwrap_or_default(), path });
                }
                settings_view::SettingsAction::RestoreHidden => {
                    self.settings.hidden_sessions.clear(); self.settings_dirty = true;
                    self.cli_scan = None; self.index_dirty = true;
                    self.toasts.info(ui.ctx(), t("CLI-Sessions werden wieder angezeigt.", "CLI sessions are shown again."));
                }
                settings_view::SettingsAction::WipeSessions => self.wipe_sessions(),
                settings_view::SettingsAction::RefreshUsage => { self.last_usage_query = None; let c = self.ctx.clone(); self.poll_usage(&c); }
            }
        }
        // ---- Drag & drop: dropped files become @mentions ----
        let (dropped, hovering) = ui.ctx().input(|i| (i.raw.dropped_files.iter().map(|f| f.path().to_path_buf()).collect::<Vec<_>>(), !i.raw.hovered_files.is_empty()));
        if hovering {
            let r = ui.ctx().content_rect();
            let painter = ui.ctx().layer_painter(egui::LayerId::new(egui::Order::Foreground, egui::Id::unique("kt_drop")));
            painter.rect_filled(r, 0, egui::Color32::from_black_alpha(110));
            painter.rect_stroke(r.shrink(18.0), 18, egui::Stroke::new(2.0, p.accent), egui::StrokeKind::Inside);
            painter.text(r.center(), egui::Align2::CENTER_CENTER, t("Dateien hier ablegen", "Drop files here"), egui::FontId::proportional(24.0), egui::Color32::WHITE);
        }
        if !dropped.is_empty() {
            let cwd = self.cwd();
            self.add_files(dropped, &cwd);
            self.side.view = sidebar::View::Chat;
        }
        if let Some(e) = self.input.attach_error.take() { self.toasts.error(ui.ctx(), e); }
        for a in setup_actions {
            use ui::onboarding::SetupAction as SA;
            match a {
                SA::PickCli => self.pick_cli(),
                SA::Recheck => { self.check_cli(); self.set_view.has_key = Some(settings::get_api_key().is_some()); }
                SA::OpenFolder => self.pick_project(),
                SA::Settings => self.side.view = sidebar::View::Settings,
                SA::Dismiss => { self.settings.setup_dismissed = true; self.settings_dirty = true; }
            }
        }
        for a in panel_actions {
            use ui::side_panel::PanelAction as PA;
            let cwd = self.cwd();
            match a {
                PA::ShowDiff(f) => {
                    let tx = self.git_tx.clone(); let ctx = self.ctx.clone();
                    std::thread::spawn(move || {
                        let mut d = ops::diff(&cwd, &ops::DiffTarget::File { path: f.clone(), staged: false }).unwrap_or_else(|e| e.to_string());
                        if d.trim().is_empty() { d = ops::diff(&cwd, &ops::DiffTarget::File { path: f.clone(), staged: true }).unwrap_or_default(); }
                        let _ = tx.send(GitMsg::PanelDiff(f, d)); ctx.request_repaint();
                    });
                }
                PA::Discard(f) => {
                    match ops::discard(&cwd, &f) {
                        Ok(()) => { self.toasts.info(ui.ctx(), format!("{} {f}", t("Verworfen:", "Discarded:"))); if self.panel.diff.as_ref().is_some_and(|(d, _)| *d == f) { self.panel.diff = None; } }
                        Err(e) => self.toasts.error(ui.ctx(), e.to_string()),
                    }
                    self.quick_at = None;
                }
                PA::Mention(f) => {
                    if !self.input.text.is_empty() && !self.input.text.ends_with(' ') { self.input.text.push(' '); }
                    self.input.text.push_str(&format!("@{f} "));
                    self.input.focus_next = true;
                }
                PA::OpenGit => { self.side.view = sidebar::View::Git; self.refresh_git(); }
                PA::Refresh => self.quick_at = None,
            }
        }

        // ---- Window title + taskbar attention ----
        let wt = format!("{} – Katana Code", title);
        if wt != self.last_title { ui.ctx().send_viewport_cmd(egui::ViewportCommand::Title(wt.clone())); self.last_title = wt; }
        let focused = ui.ctx().input(|i| i.viewport().focused.unwrap_or(true));
        if self.notify {
            self.notify = false;
            if !focused {
                ui.ctx().send_viewport_cmd(egui::ViewportCommand::RequestUserAttention(egui::UserAttentionType::Informational));
            }
        }
        // Windows-Benachrichtigung nur, wenn das Fenster im Hintergrund ist
        for (title, body) in std::mem::take(&mut self.notices) {
            if !focused && self.settings.notifications { ui::tray::notify(&title, &body); }
        }
        // Tray-Status: arbeitet / wartet auf dich / bereit
        if self.settings.tray_icon {
            let running = self.live.iter().filter(|l| l.running).count();
            let waiting = self.live.iter().filter(|l| !l.perms.is_empty()).count();
            let tip = if waiting > 0 { format!("Katana Code – {}", t("wartet auf dich", "waiting for you")) }
                else if running > 0 { format!("Katana Code – {} ({running})", t("Claude arbeitet", "Claude is working")) }
                else { format!("Katana Code – {}", t("bereit", "ready")) };
            ui::tray::set_status(&tip);
        }

        // ---- Dialogs of slash commands ----
        if self.modal.is_some() {
            let idx = self.active.unwrap_or(0).min(self.live.len() - 1);
            let l = &self.live[idx];
            let data = commands::ModalData {
                model: &l.rec.cfg.model, perm: &l.rec.cfg.permission_mode, backend: settings_view::backend_label(&l.rec.cfg.backend),
                tokens_in: l.rec.tokens_in, tokens_out: l.rec.tokens_out, turns: l.rec.turns, last_context: l.rec.last_context,
                total_tokens, sessions: &items, session_id: &l.rec.id, cli_session: l.rec.cli_session_id.as_deref(), cwd: &l.rec.cfg.cwd, title: &l.rec.title,
                limits: &self.settings.limits_cache, cost_usd: l.rec.total_cost_usd, is_api: l.rec.cfg.backend.is_api(), actual_model: &l.actual_model, plan: self.settings.plan.as_deref(),
            };
            let acts = commands::show(ui.ctx(), &mut self.modal, &data);
            for a in acts {
                match a {

                    commands::ModalAction::Open(id) => self.select_session(&id),
                    commands::ModalAction::SaveMemory(path, text) => match std::fs::write(&path, text) {
                        Ok(_) => self.toasts.info(ui.ctx(), t("CLAUDE.md gespeichert", "CLAUDE.md saved")),
                        Err(e) => self.toasts.error(ui.ctx(), format!("{}: {e}", t("Fehler", "Error"))),
                    },
                    commands::ModalAction::RefreshUsage => { self.last_usage_query = None; let c = self.ctx.clone(); self.poll_usage(&c); }
                    commands::ModalAction::CliContext => self.send_raw(idx, "/context".into(), "/context".into(), vec![]),
                }
            }
        }
        self.toasts.show(ui.ctx());
        if self.live.iter().any(|l| l.running) { ui.ctx().request_repaint_after(std::time::Duration::from_millis(100)); }
    }

    fn on_exit(&mut self) {
        // offene Tabs merken (Sessions mit Inhalt werden gleich gespeichert), beim nächsten Start wieder öffnen
        self.settings.open_tabs = self.live.iter().filter(|l| !l.rec.blocks.is_empty()).map(|l| l.rec.id.clone()).collect();
        self.settings.active_tab = self.active.and_then(|i| self.live.get(i)).filter(|l| !l.rec.blocks.is_empty()).map(|l| l.rec.id.clone());
        for l in &mut self.live {
            if let Some(h) = l.handle.take() { let _ = h.cmd_tx.send(BackendCmd::Shutdown); }
            if !l.rec.blocks.is_empty() { let _ = self.store.save(&l.rec); }
        }
        let _ = self.settings.save();
        ui::tray::remove();
    }
}

/// Hell oder dunkel für die gewählte Einstellung (System folgt Windows).
fn dark_for(th: settings::Theme, ctx: &egui::Context) -> bool {
    match th {
        settings::Theme::Dark => true,
        settings::Theme::Light => false,
        settings::Theme::System => ctx.system_theme().map_or(true, |t| t == egui::Theme::Dark),
    }
}

/// Bisheriger Verlauf als Text (Fallback, wenn die CLI nicht an der Stelle neu ansetzen kann).
/// Hält die letzten ~40 000 Zeichen; Werkzeugaufrufe nur als kurze Zeile.
fn transcript(blocks: &[Block]) -> String {
    let mut parts: Vec<String> = vec![];
    for b in blocks {
        match b {
            Block::User(t) => parts.push(format!("User: {t}")),
            Block::Assistant(t) => parts.push(format!("Assistant: {t}")),
            Block::Tool { name, .. } => parts.push(format!("(Assistant used tool {name})")),
            _ => {}
        }
    }
    let mut out = String::new();
    for p in parts.iter().rev() {
        if out.len() + p.len() > 40_000 { break; }
        out = if out.is_empty() { p.clone() } else { format!("{p}\n\n{out}") };
    }
    format!("<earlier_conversation>\nThis conversation was edited. Earlier messages, for context:\n\n{out}\n</earlier_conversation>")
}

// change 001 - Grundgeruest: eframe 0.38 Trait-Methode ui statt update
// change 002 - Hauptanwendung: Sessions, Backends, Git, Einstellungen verdrahtet
// change 001 - Renderer: DX12/GL statt Vulkan erzwingen - Vulkan-Treiber verursachte Access Violation im Release
// change 003 - Eigene Titelleiste (macOS-Stil), Fenster-Zustand und Seitenleisten-Breite persistent, Projektordner-Dialog, Tastenkuerzel Strg+N Strg+, Strg+B Strg+O Strg+Shift+G
// change 004 - Git: Branches wechseln/erstellen/loeschen, Fetch, Stash push/pop
// change 005 - Security: neue GitHub-Repos standardmaessig privat
// change 006 - Neues Layout: Seitenleiste volle Hoehe mit Ampel-Punkten, Chat/Code-Modus, Projekt-Kontext mit eigenen Sessions, Index-Cache, Token-Zaehler, Strg+K, Zoom, Esc stoppt
// change 007 - Slash-Befehle mit eigener UI, Prompt-Befehle, CLI-Durchreichung, Export, Toasts, neue Eingabeleiste
// change 008 - Chat-Aktionen: Vorschlaege und Erneut senden
// change 009 - Fix: @ auf deutscher Tastatur (AltGr+Q) hat die App beendet - egui-Quit-Kuerzel und egui-Zoom deaktiviert
// change 010 - Pull Requests, Drag und Drop von Dateien, Fenstertitel, Taskleisten-Hinweis wenn Claude fertig ist
// change 011 - Claude-CLI-Sessions unter Zuletzt (Hintergrund-Scan), Eingabefeld so schmal wie die Chat-Spalte
// change 013 - Eingabefeld und Seitenleiste auf ganze Pixel
// change 012 - win_fix installieren - Fenstermodus wieder scharf
// change 014 - Control-Protokoll: Modell und Modus ohne Neustart, Limits, Kontext, Subagents, Chat-Modus mit gesperrten Schreib-Tools statt Plan, Fehler beim Laden als Toast
// change 015 - Berechtigungsanfragen als Warteschlange, Stop und Esc verwerfen offene Karten
// change 016 - CLI-Sessions: lokale Kopie beim Fortsetzen und Umbenennen, Loeschen blendet aus, Speichern alle 10 s waehrend einer Antwort, Retry ersetzt die letzte Antwort, Fehler als Toast
// change 017 - Nutzungslimits: Sidebar-Ring, Composer-Banner, /usage mit Abo-Limits, Abfrage alle 5 Min und nach jeder Antwort
// change 018 - Modell- und Modus-Popup im Composer, Strg+Shift+I E M, Shift+Tab rotiert den Modus, /effort, /mode, Plus-Menue mit Anhang und Ordner
// change 019 - Rueckfrage-Karten: Plan bestaetigen setzt den Modus, AskUserQuestion, drei Optionen mit Tastatur, Esc lehnt ab statt zu stoppen
// change 020 - Nachrichten-Warteschlange waehrend einer Antwort, angeheftete Todo-Liste, Subagent-Fortschritt
// change 021 - Bilder anhaengen per Dialog, Ziehen und Strg+V, Nachricht bearbeiten und Retry setzen die CLI per resume-session-at und fork-session an der richtigen Stelle neu an
// change 022 - Sidebar: Anheften und Archivieren werden in den Einstellungen gespeichert
// change 023 - rechte Seitenleiste mit Aenderungen und Dateibaum, Branch und Aenderungsanzahl unter dem Composer, Strg+Shift+D
// change 024 - Tray-Symbol mit Status, Windows-Benachrichtigungen, Befehlspalette Strg+Shift+P, Design wie Windows, App-Symbol
// change 025 - Einrichtungskarte beim ersten Start, CLI-Pfad waehlen und testen, globale CLAUDE.md, Sessions loeschen und CLI-Sessions zurueckholen
// change 026 - Turn-Statistik unter Antworten, Abo-Art aus der CLI, Fehler von Control-Requests als Hinweis, /thinking, toter Code entfernt
// change 027 - Automatische Titel: nach der ersten Antwort schreibt Haiku einen kurzen Titel, manuelle Titel bleiben unberuehrt
// change 028 - Tastenkuerzel ueber die eigene Belegung, ruhen waehrend der Aufnahme in den Einstellungen
// change 029 - Tabs: offene Sessions als Tabs, Wechsel passt Modus und Projekt an, Schliessen speichert und beendet den Prozess, Strg+Tab und Strg+W
// change 030 - Andere Anbieter: OpenAI-kompatible Sessions starten, Verlauf als seed beim Start und beim Bearbeiten
// change 031 - Anbieter in der Oberflaeche: Modelle laden, Modell eines Anbieters waehlen und zurueck zu Claude, Keys speichern und testen
// change 032 - Codex und Antigravity als Backend: Start, Wechsel mit Verlaufsuebergabe, Modellwahl, Status und Anmeldung
// change 033 - Einstellungen ohne aeusseren Scrollbereich, Anbieter hinzufuegen oeffnet direkt die Seite KI-Anbieter
// change 034 - Entwurf pro Session: angefangener Text bleibt beim Wechseln der Session erhalten
// change 035 - Nutzungslimits live: Abfrage sofort beim Start, alle 5 Min im Vordergrund, 15 Min im Hintergrund, beim Zurückkehren ins Fenster - ohne Session über kurzlebige CLI, UI schläft dazwischen
// change 036 - Skills: Claude CLI fuehrt eigene Skills aus, Desktop-Skills und andere Modelle bekommen die SKILL.md im Prompt, Skills im Hintergrund eingelesen
// change 037 - Projekte und Anheften: neue Session in einem Projekt, Chat-Ordner-Sessions als Chats
// change 038 - Performance: OpenGL-Renderer mit DX12-Fallback, keine System-Schriftsuche, CJK-Schriften bei Bedarf, Codex/Antigravity beim Start nur im PATH suchen, CLI-Verlauf mit Cache, seltener im Hintergrund
// change 039 - Tabs verschieben, Strg+1 bis 9, offene Tabs beim Start wiederherstellen, Update-Pruefung beim Start und Update in der App, Kindprozesse im Job-Objekt
// change 040 - Sessions in der Seitenleiste in Ordner verschieben, Anheftung und Ordner bleiben beim Oeffnen einer CLI-Session erhalten
// change 041 - Code-Sessions ohne Ordner starten, Plus an einem Projekt oeffnet keine alte Session mehr nebenbei
