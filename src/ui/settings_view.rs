//! Settings: general (language, theme, font), Claude (backend, model, permissions, login, API key),
//! GitHub, shortcuts and about. Laid out as cards with label/control rows.
use crate::core::{BackendKind, PermissionMode};
use crate::store::settings::{Language, Settings, Theme};
use crate::ui::i18n::t;
use crate::ui::{input, theme};
use egui::RichText;

#[derive(Default)]
pub struct SettingsState {
    pub api_key_input: String,
    pub has_key: Option<bool>,
    pub cli_logged_in: Option<bool>,
    pub gh_info: Option<String>,
    pub status: String,
    /// Ergebnis von `claude --version` (None = Prüfung läuft).
    pub cli_version: Option<Result<String, String>>,
    confirm_wipe: bool,
    /// Aktion, für die gerade ein neues Kürzel aufgenommen wird.
    pub capturing: Option<crate::ui::keymap::Action>,
    /// Eingabefelder für Anbieter-Keys.
    provider_keys: std::collections::HashMap<String, String>,
    /// Ergebnis „Verbindung testen“ je Anbieter (None = läuft).
    pub provider_test: std::collections::HashMap<String, Option<Result<usize, String>>>,
    /// Herkunft der Keys (zwischengespeichert; leeren, um neu zu lesen).
    pub provider_src: std::collections::HashMap<String, crate::providers::KeySource>,
    /// Status der Abo-CLIs (Codex, Antigravity): Version, Anmeldung, Kontingent. None = noch nicht geprüft.
    pub agents: Option<Vec<AgentStatus>>,
    agents_requested: bool,
    /// Releases von GitHub (None = noch nicht geladen) und Stand eines laufenden Updates.
    pub releases: Option<Result<Vec<crate::update::Release>, String>>,
    pub checking_updates: bool,
    pub update_progress: Option<f32>,
    pub update_error: Option<String>,
    /// Gewählte Unterseite.
    pub page: Page,
}

#[derive(Clone)]
pub struct AgentStatus {
    pub kind: crate::backend::agent_cli::Kind,
    pub version: Result<String, String>,
    pub login: Option<Result<String, String>>,
    pub usage: Option<String>,
}

pub enum SettingsAction {
    SaveApiKey(String),
    DeleteApiKey,
    Changed,
    CheckGh,
    OpenDataDir,
    RefreshUsage,
    TestCli,
    PickCli,
    ResetCli,
    EditGlobalMemory,
    RestoreHidden,
    WipeSessions,
    CheckAgents,
    LoginAgent(crate::backend::agent_cli::Kind),
    SaveProviderKey(String, String),
    DeleteProviderKey(String),
    TestProvider(String),
    CheckUpdates,
    InstallUpdate,
    OpenUrl(String),
}

/// Updates: Stand, Knopf zum Aktualisieren mit Fortschritt, Liste der Releases mit Changelog.
fn about_updates(ui: &mut egui::Ui, st: &mut SettingsState, a: &mut Vec<SettingsAction>) {
    let p = theme::pal_ui(ui);
    let releases = match &st.releases {
        None => {
            ui.horizontal(|ui| { ui.spinner(); ui.label(t("Suche nach Updates …", "Checking for updates …")); });
            return;
        }
        Some(Err(e)) => {
            row(ui, t("Updates konnten nicht geprüft werden", "Could not check for updates"), e, |ui| {
                if ui.button(t("Erneut prüfen", "Check again")).clicked() { a.push(SettingsAction::CheckUpdates); }
            });
            return;
        }
        Some(Ok(r)) => r.clone(),
    };
    match crate::update::newer(&releases) {
        Some(n) => {
            let title = format!("{} {} {}", t("Neue Version", "New version"), n.tag, t("verfügbar", "available"));
            let hint = t("Wird heruntergeladen, ersetzt diese Version und startet die App neu. Offene Tabs bleiben erhalten.",
                "Downloads, replaces this version and restarts the app. Open tabs are kept.");
            row(ui, &title, hint, |ui| {
                match st.update_progress {
                    Some(f) => { ui.add(egui::ProgressBar::new(f).desired_width(160.0).show_percentage()); }
                    None => {
                        let b = egui::Button::new(RichText::new(t("Jetzt aktualisieren", "Update now")).color(p.accent_text)).fill(p.accent);
                        if ui.add(b).clicked() { a.push(SettingsAction::InstallUpdate); }
                    }
                }
            });
        }
        None => {
            let hint = format!("{} {}", t("Du nutzt die neueste Version", "You are on the latest version"), env!("CARGO_PKG_VERSION"));
            row(ui, t("Katana Code ist aktuell", "Katana Code is up to date"), &hint, |ui| {
                if st.checking_updates { ui.spinner(); }
                else if ui.button(t("Erneut prüfen", "Check again")).clicked() { a.push(SettingsAction::CheckUpdates); }
            });
        }
    }
    if let Some(e) = &st.update_error { ui.label(RichText::new(e).color(p.red).size(12.0)); }
    ui.add_space(10.0);
    ui.label(RichText::new(t("Releases", "Releases")).size(12.0).color(p.dim));
    ui.add_space(4.0);
    let cur = crate::update::current();
    for (i, r) in releases.iter().enumerate() {
        let is_cur = r.version() == Some(cur);
        let is_new = r.version().is_some_and(|v| v > cur);
        let mut head = format!("{}   {}", r.tag, r.date);
        if is_cur { head.push_str(&format!("   · {}", t("installiert", "installed"))); }
        if is_new { head.push_str(&format!("   · {}", t("neu", "new"))); }
        let col = if is_new { p.accent } else if is_cur { p.text } else { p.dim };
        egui::CollapsingHeader::new(RichText::new(head).color(col).size(13.0)).id_salt(("release", i)).default_open(i == 0 && is_new).show(ui, |ui| {
            let notes = if r.notes.is_empty() { t("Keine Beschreibung.", "No description.").to_string() } else { r.notes.clone() };
            for line in notes.lines() {
                let l = line.trim_end();
                if let Some(h) = l.strip_prefix("### ").or_else(|| l.strip_prefix("## ")) { ui.add_space(4.0); ui.label(RichText::new(h).strong().size(12.5)); }
                else if l.is_empty() { ui.add_space(2.0); }
                else { ui.label(RichText::new(l.replace('`', "")).size(12.5)); }
            }
            if !r.url.is_empty() && ui.link(t("Auf GitHub ansehen", "View on GitHub")).clicked() { a.push(SettingsAction::OpenUrl(r.url.clone())); }
        });
    }
}

/// Unterseiten der Einstellungen (linke Navigation).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Page { #[default] General, Claude, Providers, Usage, Shortcuts, GitHub, Privacy, About }

impl Page {
    pub const ALL: [Page; 8] = [Page::General, Page::Claude, Page::Providers, Page::Usage, Page::Shortcuts, Page::GitHub, Page::Privacy, Page::About];
    pub fn label(self) -> &'static str {
        match self {
            Page::General => t("Allgemein", "General"), Page::Claude => "Claude", Page::Providers => t("KI-Anbieter", "AI providers"),
            Page::Usage => t("Nutzung", "Usage"), Page::Shortcuts => t("Tastenkürzel", "Shortcuts"), Page::GitHub => "GitHub",
            Page::Privacy => t("Datenschutz", "Privacy"), Page::About => t("Über", "About"),
        }
    }
    fn hint(self) -> &'static str {
        match self {
            Page::General => t("Sprache, Design, Schrift und Benachrichtigungen", "Language, theme, font and notifications"),
            Page::Claude => t("Verbindung, Standardmodell, Modus und Claude CLI", "Connection, default model, mode and Claude CLI"),
            Page::Providers => t("ChatGPT, Google, OpenRouter, lokale Modelle und mehr", "ChatGPT, Google, OpenRouter, local models and more"),
            Page::Usage => t("Limits deines Claude-Abos", "Limits of your Claude plan"),
            Page::Shortcuts => t("Alle Kürzel ansehen und neu belegen", "See and rebind all shortcuts"),
            Page::GitHub => t("GitHub CLI für Repos und Pull Requests", "GitHub CLI for repos and pull requests"),
            Page::Privacy => t("Gespeicherte Sessions verwalten", "Manage stored sessions"),
            Page::About => t("Version, Updates und Datenordner", "Version, updates and data folder"),
        }
    }
}

/// Linke Navigation: eine Zeile pro Unterseite.
fn nav(ui: &mut egui::Ui, cur: &mut Page, update_dot: bool) {
    let p = theme::pal_ui(ui);
    ui.add_space(18.0);
    ui.label(RichText::new(t("Einstellungen", "Settings")).family(theme::serif()).size(22.0));
    ui.add_space(12.0);
    for pg in Page::ALL {
        let sel = *cur == pg;
        let (rect, r) = ui.allocate_exact_size(egui::vec2(ui.available_width(), 32.0), egui::Sense::click());
        if sel { ui.painter().rect_filled(rect, 8, p.card); }
        else if r.hovered() { ui.painter().rect_filled(rect, 8, p.card_hover.gamma_multiply(0.6)); ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand); }
        if sel { ui.painter().rect_filled(egui::Rect::from_min_size(rect.min + egui::vec2(0.0, 8.0), egui::vec2(3.0, 16.0)), 2, p.accent); }
        ui.painter().text(rect.left_center() + egui::vec2(14.0, 0.0), egui::Align2::LEFT_CENTER, pg.label(), egui::FontId::proportional(13.5), if sel { p.text } else { p.dim });
        // Punkt bei „Über“, wenn eine neue Version bereitsteht
        if update_dot && pg == Page::About { ui.painter().circle_filled(egui::pos2(rect.max.x - 16.0, rect.center().y), 4.0, p.accent); }
        if r.clicked() { *cur = pg; }
        ui.add_space(2.0);
    }
}

fn section(ui: &mut egui::Ui, cur: Page, this: Page, title: &str, body: impl FnOnce(&mut egui::Ui)) {
    if cur != this { return; }
    let p = theme::pal_ui(ui);
    // der Seitentitel steht schon oben; der Abschnittstitel bleibt nur als Kennung
    let _ = title;
    ui.add_space(16.0);
    theme::card_frame(p).show(ui, |ui| {
        ui.set_width(ui.available_width());
        body(ui);
    });
}

fn row(ui: &mut egui::Ui, label: &str, hint: &str, control: impl FnOnce(&mut egui::Ui)) {
    let p = theme::pal_ui(ui);
    ui.horizontal(|ui| {
        ui.set_min_height(34.0);
        ui.vertical(|ui| {
            ui.label(RichText::new(label));
            if !hint.is_empty() { ui.label(RichText::new(hint).size(11.5).color(p.dim)); }
        });
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), control);
    });
}

pub fn perm_label(m: &PermissionMode) -> &'static str {
    match m {
        PermissionMode::Default => t("Manuell", "Manual"),
        PermissionMode::AcceptEdits => t("Edits automatisch", "Accept edits"),
        PermissionMode::Plan => "Plan",
        PermissionMode::Auto => "Auto",
        PermissionMode::BypassPermissions => t("Ohne Rückfrage", "Bypass permissions"),
        PermissionMode::DontAsk => t("Nicht fragen", "Don't ask"),
    }
}

/// Kurzbeschreibung je Modus (Menü).
pub fn perm_desc(m: &PermissionMode) -> &'static str {
    match m {
        PermissionMode::Default => t("Fragt vor Änderungen und Befehlen, zeigt den Diff", "Asks before edits and commands, shows the diff"),
        PermissionMode::AcceptEdits => t("Edits und einfache Dateibefehle automatisch", "Edits and simple file commands automatically"),
        PermissionMode::Plan => t("Nur lesen und planen, nichts ändern", "Read and plan only, change nothing"),
        PermissionMode::Auto => t("Ein Klassifikator prüft Aktionen statt Routine-Rückfragen", "A classifier reviews actions instead of routine prompts"),
        PermissionMode::BypassPermissions => t("Alles ohne Rückfrage – nur in vertrauten Projekten", "Everything without asking – trusted projects only"),
        PermissionMode::DontAsk => t("Lehnt alles ab, was nicht erlaubt ist", "Denies everything not pre-approved"),
    }
}

/// Symbol vor dem Modusnamen (wie in Claude Code).
pub fn perm_icon(m: &PermissionMode) -> &'static str {
    match m {
        PermissionMode::Default => "",
        PermissionMode::AcceptEdits => "⏵⏵",
        PermissionMode::Plan => "⏸",
        PermissionMode::Auto => "⚡",
        PermissionMode::BypassPermissions => "⚠",
        PermissionMode::DontAsk => "⊘",
    }
}

/// Modi für Menüs (dontAsk nur, wenn er schon aktiv ist).
pub const PERM_MODES: [PermissionMode; 5] = [PermissionMode::Default, PermissionMode::AcceptEdits, PermissionMode::Plan, PermissionMode::Auto, PermissionMode::BypassPermissions];

pub fn backend_label(b: &BackendKind) -> &'static str {
    match b {
        BackendKind::Cli => t("Claude Abo (CLI)", "Claude plan (CLI)"),
        BackendKind::Api => t("API-Key", "API key"),
        BackendKind::OpenAi { provider } => crate::providers::get(provider).filter(|p| p.id != crate::providers::CUSTOM).map_or(t("Eigener Anbieter", "Custom provider"), |p| p.name),
        BackendKind::CodexCli => t("ChatGPT Abo (Codex)", "ChatGPT plan (Codex)"),
        BackendKind::Antigravity => t("Google Abo (Antigravity)", "Google plan (Antigravity)"),
    }
}

pub fn show(ui: &mut egui::Ui, st: &mut SettingsState, s: &mut Settings) -> Vec<SettingsAction> {
    let mut a = Vec::new();
    let p = theme::pal_ui(ui);
    // links Navigation, rechts die gewählte Seite (eigener Scrollbereich)
    let nav_w = 190.0;
    let total = ui.available_width();
    let content_w = (total - nav_w - 40.0).clamp(320.0, 700.0).round();
    let pad = ((total - nav_w - content_w) / 2.0 - 10.0).clamp(12.0, 80.0);
    ui.horizontal_top(|ui| {
        ui.add_space(theme::snapped_pad(ui, pad));
        ui.vertical(|ui| { ui.set_width(nav_w); let dot = st.releases.as_ref().and_then(|r| r.as_ref().ok()).is_some_and(|r| crate::update::newer(r).is_some()); nav(ui, &mut st.page, dot); });
        ui.add_space(24.0);
        let page = st.page;
        egui::ScrollArea::vertical().id_salt(("settings_page", page as u8)).show(ui, |ui| {
        ui.vertical(|ui| {
            ui.set_width(content_w);
            ui.add_space(18.0);
            ui.label(RichText::new(page.label()).family(theme::serif()).size(26.0));
            ui.label(RichText::new(page.hint()).size(12.5).color(p.dim));

            section(ui, page, Page::General, t("ALLGEMEIN", "GENERAL"), |ui| {
                row(ui, t("Sprache", "Language"), "", |ui| {
                    let mut ch = false;
                    ch |= ui.selectable_value(&mut s.language, Language::En, "English").changed();
                    ch |= ui.selectable_value(&mut s.language, Language::De, "Deutsch").changed();
                    if ch { a.push(SettingsAction::Changed); }
                });
                ui.separator();
                row(ui, t("Erscheinungsbild", "Appearance"), "", |ui| {
                    let mut ch = false;
                    ch |= ui.selectable_value(&mut s.theme, Theme::Light, t("Hell", "Light")).changed();
                    ch |= ui.selectable_value(&mut s.theme, Theme::Dark, t("Dunkel", "Dark")).changed();
                    ch |= ui.selectable_value(&mut s.theme, Theme::System, t("Wie Windows", "System")).changed();
                    if ch { a.push(SettingsAction::Changed); }
                });
                ui.separator();
                row(ui, t("Benachrichtigungen", "Notifications"), t("Wenn Claude fertig ist oder fragt und das Fenster im Hintergrund ist", "When Claude is done or asks and the window is in the background"), |ui| {
                    if ui.checkbox(&mut s.notifications, "").changed() { a.push(SettingsAction::Changed); }
                });
                ui.separator();
                row(ui, t("Automatische Titel", "Automatic titles"), t("Nach der ersten Antwort einen kurzen Titel mit Haiku erzeugen", "Let Haiku write a short title after the first answer"), |ui| {
                    if ui.checkbox(&mut s.auto_titles, "").changed() { a.push(SettingsAction::Changed); }
                });
                ui.separator();
                row(ui, t("Tray-Symbol", "Tray icon"), t("Status im Infobereich: arbeitet, wartet auf dich, bereit", "Status in the notification area: working, waiting for you, ready"), |ui| {
                    if ui.checkbox(&mut s.tray_icon, "").changed() { a.push(SettingsAction::Changed); }
                });
                ui.separator();
                row(ui, t("Schriftgröße", "Font size"), t("Auch mit Strg + / Strg − / Strg 0", "Also Ctrl + / Ctrl − / Ctrl 0"), |ui| {
                    if ui.add(egui::Slider::new(&mut s.font_size, 11.0..=22.0).step_by(0.5)).changed() { a.push(SettingsAction::Changed); }
                });
            });

            section(ui, page, Page::Claude, "CLAUDE", |ui| {
                row(ui, t("Verbindung", "Connection"), t("Standard für neue Sessions", "Default for new sessions"), |ui| {
                    egui::ComboBox::from_id_salt("set_backend").selected_text(backend_label(&s.default_backend)).show_ui(ui, |ui| {
                        for b in [BackendKind::Cli, BackendKind::Api] {
                            if ui.selectable_label(s.default_backend == b, backend_label(&b)).clicked() { s.default_backend = b; a.push(SettingsAction::Changed); }
                        }
                    });
                });
                ui.separator();
                row(ui, t("Modell", "Model"), t("Standard für neue Sessions", "Default for new sessions"), |ui| {
                    let entries = input::model_entries(&s.models_cache);
                    egui::ComboBox::from_id_salt("set_model").selected_text(input::model_display(&s.default_model, &s.models_cache)).show_ui(ui, |ui| {
                        for (v, name, desc, _) in &entries {
                            if ui.selectable_label(s.default_model == *v, name.as_str()).on_hover_text(desc.as_str()).clicked() { s.default_model = v.clone(); a.push(SettingsAction::Changed); }
                        }
                    });
                });
                ui.separator();
                row(ui, t("Denkaufwand", "Effort"), t("Standard für neue Sessions (Strg+Shift+E)", "Default for new sessions (Ctrl+Shift+E)"), |ui| {
                    egui::ComboBox::from_id_salt("set_effort").selected_text(input::effort_label(s.default_effort.as_deref())).show_ui(ui, |ui| {
                        if ui.selectable_label(s.default_effort.is_none(), input::effort_label(None)).clicked() { s.default_effort = None; a.push(SettingsAction::Changed); }
                        for (v, _, _) in input::EFFORTS {
                            if ui.selectable_label(s.default_effort.as_deref() == Some(*v), input::effort_label(Some(v))).clicked() { s.default_effort = Some(v.to_string()); a.push(SettingsAction::Changed); }
                        }
                    });
                });
                ui.separator();
                row(ui, t("Modus", "Mode"), t("Was Claude ohne Rückfrage darf", "What Claude may do without asking"), |ui| {
                    egui::ComboBox::from_id_salt("set_perm").selected_text(perm_label(&s.default_permission_mode)).show_ui(ui, |ui| {
                        for m in PERM_MODES {
                            if ui.selectable_label(s.default_permission_mode == m, perm_label(&m)).clicked() { s.default_permission_mode = m; a.push(SettingsAction::Changed); }
                        }
                    });
                });
                ui.separator();
                let (ok, txt) = match st.cli_logged_in {
                    Some(true) => (true, t("Eingeloggt – dein Abo wird genutzt", "Logged in – your plan is used")),
                    _ => (false, t("Nicht eingeloggt – im Terminal `claude` starten und /login", "Not logged in – run `claude` in a terminal and /login")),
                };
                row(ui, t("Claude CLI", "Claude CLI"), txt, |ui| {
                    ui.label(RichText::new(if ok { "●" } else { "○" }).color(if ok { p.green } else { p.red }));
                });
                ui.separator();
                let path_txt = s.claude_cli_path.as_ref().map(|p| p.display().to_string()).unwrap_or_else(|| t("claude (aus dem PATH)", "claude (from PATH)").into());
                let ver = match &st.cli_version {
                    None => t("wird geprüft …", "checking …").to_string(),
                    Some(Ok(v)) => format!("✓ {v}"),
                    Some(Err(e)) => format!("✗ {e}"),
                };
                row(ui, t("Pfad zur Claude CLI", "Claude CLI path"), &format!("{path_txt}\n{ver}"), |ui| {
                    if ui.button(t("Testen", "Test")).clicked() { a.push(SettingsAction::TestCli); }
                    if s.claude_cli_path.is_some() && ui.button(t("Zurücksetzen", "Reset")).clicked() { a.push(SettingsAction::ResetCli); }
                    if ui.button(t("Wählen …", "Choose …")).clicked() { a.push(SettingsAction::PickCli); }
                });
                ui.separator();
                row(ui, t("Globale CLAUDE.md", "Global CLAUDE.md"), t("Anweisungen für alle Projekte (~/.claude/CLAUDE.md)", "Instructions for all projects (~/.claude/CLAUDE.md)"), |ui| {
                    if ui.button(t("Bearbeiten …", "Edit …")).clicked() { a.push(SettingsAction::EditGlobalMemory); }
                });
                ui.separator();
                let hint = match st.has_key { Some(true) => t("Sicher im Windows-Schlüsselbund gespeichert", "Stored securely in Windows Credential Manager"), _ => t("Noch kein Key gespeichert", "No key stored yet") };
                row(ui, t("Anthropic API-Key", "Anthropic API key"), hint, |ui| {
                    if st.has_key == Some(true) && ui.button(t("Löschen", "Remove")).clicked() { a.push(SettingsAction::DeleteApiKey); }
                    if ui.button(t("Speichern", "Save")).clicked() && !st.api_key_input.trim().is_empty() {
                        a.push(SettingsAction::SaveApiKey(st.api_key_input.trim().to_string()));
                        st.api_key_input.clear();
                    }
                    ui.add(egui::TextEdit::singleline(&mut st.api_key_input).password(true).hint_text("sk-ant-…").desired_width(220.0));
                });
                if !st.status.is_empty() { ui.label(RichText::new(&st.status).size(12.0).color(p.dim)); }
            });

            section(ui, page, Page::Usage, t("NUTZUNG", "USAGE"), |ui| {
                let list = crate::ui::usage::sorted(&s.limits_cache);
                if list.is_empty() {
                    ui.label(RichText::new(t("Noch keine Daten. Die Limits deines Abos erscheinen nach der ersten Antwort über die Claude CLI.", "No data yet. Your plan limits appear after the first answer via the Claude CLI.")).size(12.5).color(p.dim));
                } else {
                    for l in &list { crate::ui::usage::bar_row(ui, l); }
                }
                ui.horizontal(|ui| {
                    if ui.button(t("Aktualisieren", "Refresh")).clicked() { a.push(SettingsAction::RefreshUsage); }
                    ui.hyperlink_to(t("Abo-Seite auf claude.ai ↗", "Plan page on claude.ai ↗"), "https://claude.ai/settings/usage");
                    if let Some(l) = list.iter().max_by_key(|l| l.seen_at) { ui.label(RichText::new(crate::ui::usage::age_text(l)).size(11.0).color(p.dim)); }
                });
            });

            section(ui, page, Page::GitHub, "GITHUB", |ui| {
                row(ui, "GitHub CLI (gh)", st.gh_info.as_deref().unwrap_or(t("Für Repo-Erstellung und Pull Requests", "For repo creation and pull requests")), |ui| {
                    if ui.button(t("Status prüfen", "Check status")).clicked() { a.push(SettingsAction::CheckGh); }
                });
            });

            section(ui, page, Page::Privacy, t("DATENSCHUTZ", "PRIVACY"), |ui| {
                let n = s.hidden_sessions.len();
                row(ui, &format!("{} ({n})", t("Ausgeblendete CLI-Sessions", "Hidden CLI sessions")), t("Gelöschte Sessions der Claude CLI wieder in der Liste zeigen", "Show deleted Claude CLI sessions in the list again"), |ui| {
                    if ui.add_enabled(n > 0, egui::Button::new(t("Zurückholen", "Restore"))).clicked() { a.push(SettingsAction::RestoreHidden); }
                });
                ui.separator();
                row(ui, t("Alle lokalen Sessions löschen", "Delete all local sessions"), t("Löscht die in Katana Code gespeicherten Verläufe. Sessions der Claude CLI werden nur ausgeblendet.", "Deletes the conversations stored by Katana Code. Claude CLI sessions are only hidden."), |ui| {
                    if st.confirm_wipe {
                        if ui.button(t("Abbrechen", "Cancel")).clicked() { st.confirm_wipe = false; }
                        if ui.button(RichText::new(t("Wirklich alles löschen", "Really delete everything")).color(p.red)).clicked() { a.push(SettingsAction::WipeSessions); st.confirm_wipe = false; }
                    } else if ui.button(RichText::new(t("Löschen …", "Delete …")).color(p.red)).clicked() {
                        st.confirm_wipe = true;
                    }
                });
            });

            section(ui, page, Page::Providers, t("ANBIETER", "PROVIDERS"), |ui| {
                use crate::providers::{self, Auth, KeySource};
                ui.label(RichText::new(t(
                    "Andere Modelle per API-Key oder lokal. Werkzeuge und Modi funktionieren wie bei Claude. Code und Dateien gehen an den jeweiligen Anbieter – nur Ollama und LM Studio bleiben auf diesem PC. Keys liegen im Windows-Schlüsselbund.",
                    "Other models via API key or locally. Tools and modes work as with Claude. Code and files go to that provider – only Ollama and LM Studio stay on this PC. Keys are kept in the Windows credential store.")).size(12.0).color(p.dim));
                ui.add_space(8.0);
                // Abo-Anmeldung über die offizielle CLI des Anbieters
                ui.label(RichText::new(t("Mit Abo anmelden (über die offizielle CLI)", "Sign in with a plan (via the official CLI)")).size(12.5).strong());
                if !st.agents_requested { st.agents_requested = true; a.push(SettingsAction::CheckAgents); }
                match &st.agents {
                    None => { ui.horizontal(|ui| { ui.spinner(); ui.label(t("prüfe …", "checking …")); }); }
                    Some(list) => for ag in list.clone() {
                        use crate::backend::agent_cli::Kind;
                        let title = match ag.kind { Kind::Codex => t("ChatGPT · Codex CLI", "ChatGPT · Codex CLI"), Kind::Antigravity => t("Google · Antigravity", "Google · Antigravity") };
                        ui.horizontal(|ui| {
                            let ok = ag.version.is_ok() && ag.login.as_ref().is_some_and(|l| l.is_ok());
                            ui.label(RichText::new(if ok { "●" } else { "○" }).color(if ok { p.green } else { p.dim }));
                            ui.label(RichText::new(title).color(p.text));
                            match &ag.version {
                                Ok(v) => { ui.label(RichText::new(v).size(11.5).color(p.dim)); }
                                Err(_) => { ui.label(RichText::new(t("nicht installiert", "not installed")).size(11.5).color(p.dim)); }
                            }
                        });
                        ui.indent(("agent", ag.kind.program_name()), |ui| {
                            match &ag.version {
                                Err(_) => {
                                    let cmd = ag.kind.install_cmd();
                                    ui.horizontal(|ui| {
                                        if cmd.starts_with("http") { ui.hyperlink_to(t("Herunterladen", "Download"), cmd); }
                                        else {
                                            ui.label(RichText::new(cmd).monospace().size(11.5));
                                            if ui.small_button(t("Kopieren", "Copy")).clicked() { ui.ctx().copy_text(cmd.to_string()); }
                                        }
                                    });
                                }
                                Ok(_) => {
                                    if let Some(l) = &ag.login {
                                        let (txt, col) = match l { Ok(s) => (s.clone(), p.green), Err(s) => (s.clone(), p.red) };
                                        ui.label(RichText::new(txt.lines().next().unwrap_or("").to_string()).size(11.5).color(col));
                                    }
                                    if let Some(u) = &ag.usage { ui.label(RichText::new(u).size(11.5).color(p.dim)); }
                                    ui.horizontal(|ui| {
                                        if ui.button(t("Anmelden …", "Sign in …")).on_hover_text(t("Öffnet die Anmeldung der CLI in einem Konsolenfenster", "Opens the CLI sign-in in a console window")).clicked() { a.push(SettingsAction::LoginAgent(ag.kind)); }
                                        if ui.button(t("Status prüfen", "Check status")).clicked() { st.agents = None; a.push(SettingsAction::CheckAgents); }
                                    });
                                }
                            }
                        });
                        ui.add_space(4.0);
                    },
                }
                ui.add_space(8.0);
                ui.label(RichText::new(t("Per API-Key oder lokal", "Via API key or local")).size(12.5).strong());
                ui.add_space(4.0);
                for pv in providers::ALL {
                    let id = pv.id.to_string();
                    let src = *st.provider_src.entry(id.clone()).or_insert_with(|| providers::key_source(pv.id));
                    let ready = match pv.auth { Auth::None => true, Auth::Key if pv.id == providers::CUSTOM => !s.custom_provider_url.trim().is_empty(), Auth::Key => src != KeySource::Missing };
                    let status = if pv.local { t("lokal, ohne Key", "local, no key") } else { match src {
                        KeySource::Stored => t("Key gespeichert", "key saved"),
                        KeySource::Env => t("Key aus Umgebung", "key from environment"),
                        KeySource::Missing if pv.id == providers::CUSTOM && ready => t("eingerichtet", "set up"),
                        KeySource::Missing => t("nicht eingerichtet", "not set up"),
                    } };
                    let dot = if ready && !pv.local { RichText::new("●").color(p.green) } else if pv.local { RichText::new("●").color(p.dim) } else { RichText::new("○").color(p.dim) };
                    egui::CollapsingHeader::new(RichText::new(format!("{}   ", providers::name(pv.id))).color(p.text))
                        .id_salt(("prov", pv.id)).icon(move |ui, openness, r| { let _ = openness; ui.painter().text(r.rect.center(), egui::Align2::CENTER_CENTER, dot.text(), egui::FontId::proportional(11.0), if ready && !pv.local { p.green } else { p.dim }); })
                        .show(ui, |ui| {
                        ui.label(RichText::new(status).size(11.5).color(p.dim));
                        if pv.id == providers::CUSTOM {
                            ui.horizontal(|ui| {
                                ui.label(t("Basis-URL", "Base URL"));
                                if ui.add(egui::TextEdit::singleline(&mut s.custom_provider_url).hint_text("https://…/v1").desired_width(280.0)).lost_focus() { a.push(SettingsAction::Changed); }
                            });
                        }
                        if pv.auth == Auth::Key {
                            ui.horizontal(|ui| {
                                let buf = st.provider_keys.entry(id.clone()).or_default();
                                let hint = if src == KeySource::Stored { t("gespeichert – zum Ersetzen neu eingeben", "saved – type to replace") } else { t("API-Key einfügen …", "Paste API key …") };
                                ui.add(egui::TextEdit::singleline(buf).password(true).hint_text(hint).desired_width(240.0));
                                if ui.add_enabled(!buf.trim().is_empty(), egui::Button::new(t("Speichern", "Save"))).clicked() {
                                    a.push(SettingsAction::SaveProviderKey(id.clone(), std::mem::take(buf)));
                                }
                                if src == KeySource::Stored && ui.button(t("Entfernen", "Remove")).clicked() { a.push(SettingsAction::DeleteProviderKey(id.clone())); }
                            });
                            if src == KeySource::Env { ui.label(RichText::new(format!("{} {}", t("Gefunden in", "Found in"), pv.env)).size(11.5).color(p.dim)); }
                        }
                        ui.horizontal(|ui| {
                            if ui.add_enabled(ready, egui::Button::new(t("Verbindung testen", "Test connection"))).clicked() { a.push(SettingsAction::TestProvider(id.clone())); }
                            match st.provider_test.get(&id) {
                                Some(None) => { ui.spinner(); }
                                Some(Some(Ok(n))) => { ui.label(RichText::new(format!("✓ {n} {}", t("Modelle", "models"))).color(p.green)); }
                                Some(Some(Err(e))) => { ui.label(RichText::new(format!("✗ {e}")).color(p.red)); }
                                None => {}
                            }
                            if !pv.key_url.is_empty() {
                                ui.hyperlink_to(if pv.local { t("Herunterladen", "Download") } else { t("Key besorgen", "Get a key") }, pv.key_url);
                            }
                        });
                    });
                }
            });

            section(ui, page, Page::Shortcuts, t("TASTENKÜRZEL", "KEYBOARD SHORTCUTS"), |ui| {
                use crate::ui::keymap::{self, Action, Keymap};
                ui.label(RichText::new(t("Auf ein Kürzel klicken und die neue Kombination drücken. Esc bricht ab.", "Click a shortcut and press the new combination. Esc cancels.")).size(12.0).color(p.dim));
                ui.add_space(6.0);
                if let Some(cap) = st.capturing {
                    let (got, esc) = ui.input_mut(|i| (keymap::capture(i), i.consume_key(egui::Modifiers::NONE, egui::Key::Escape)));
                    if let Some(c) = got {
                        let txt = keymap::format(&c, false);
                        if txt == cap.default_combo() { s.keybindings.remove(cap.id()); } else { s.keybindings.insert(cap.id().into(), txt); }
                        st.capturing = None;
                        a.push(SettingsAction::Changed);
                    } else if esc { st.capturing = None; }
                }
                let km = Keymap::new(&s.keybindings);
                egui::Grid::new("keymap").num_columns(3).spacing([16.0, 6.0]).show(ui, |ui| {
                    for act in Action::ALL {
                        ui.label(act.label());
                        let waiting = st.capturing == Some(act);
                        let txt = if waiting { t("Taste drücken …", "Press keys …").to_string() } else {
                            let l = km.label(act);
                            if l.is_empty() { t("— aus —", "— off —").to_string() } else { l }
                        };
                        let conflict = !km.conflicts(act).is_empty();
                        let col = if waiting { p.accent } else if conflict { p.red } else { p.text };
                        let b = ui.add(egui::Button::new(RichText::new(txt).monospace().color(col)).min_size(egui::vec2(130.0, 24.0)));
                        if b.clicked() { st.capturing = if waiting { None } else { Some(act) }; }
                        if conflict {
                            let names: Vec<&str> = km.conflicts(act).iter().map(|c| c.label()).collect();
                            b.on_hover_text(format!("{} {}", t("Auch belegt für:", "Also used for:"), names.join(", ")));
                        }
                        ui.horizontal(|ui| {
                            if s.keybindings.contains_key(act.id()) && ui.small_button("↺").on_hover_text(t("Standard wiederherstellen", "Restore default")).clicked() {
                                s.keybindings.remove(act.id()); a.push(SettingsAction::Changed);
                            }
                            if km.combo(act).is_some() && ui.small_button("✕").on_hover_text(t("Kürzel entfernen", "Remove shortcut")).clicked() {
                                s.keybindings.insert(act.id().into(), String::new()); a.push(SettingsAction::Changed);
                            }
                        });
                        ui.end_row();
                    }
                });
                if !s.keybindings.is_empty() && ui.button(t("Alle Kürzel zurücksetzen", "Reset all shortcuts")).clicked() {
                    s.keybindings.clear(); a.push(SettingsAction::Changed);
                }
                ui.add_space(10.0);
                ui.label(RichText::new(t("Feste Kürzel", "Fixed shortcuts")).size(12.0).color(p.dim));
                ui.add_space(4.0);
                let keys: &[(&str, &str, &str)] = &[
                    ("Strg+V", "Bild aus der Zwischenablage anhängen", "Attach image from clipboard"),
                    ("↑ / ↓", "Frühere Eingaben (leeres Eingabefeld)", "Earlier prompts (empty composer)"),
                    ("1 / 2 / 3", "Antwort auf eine Rückfrage", "Answer a permission request"),
                    ("Shift+Enter", "Neue Zeile im Eingabefeld", "New line in the composer"),
                    ("Strg+1 … 8", "Zum Tab an dieser Stelle", "Go to the tab at this position"),
                    ("Strg+9", "Zum letzten Tab", "Go to the last tab"),
                    ("Esc", "Antwort stoppen bzw. Rückfrage ablehnen", "Stop response or deny request"),
                    ("Tab", "Befehl oder @Datei vervollständigen", "Complete command or @file"),
                ];
                egui::Grid::new("keys").num_columns(2).spacing([24.0, 8.0]).show(ui, |ui| {
                    for &(k, de, en) in keys {
                        let k = if crate::ui::i18n::en() { k.replace("Strg", "Ctrl") } else { k.to_string() };
                        ui.label(RichText::new(k).monospace().color(p.accent));
                        ui.label(t(de, en));
                        ui.end_row();
                    }
                });
            });

            section(ui, page, Page::About, t("ÜBER", "ABOUT"), |ui| {
                row(ui, &format!("Katana Code {}", env!("CARGO_PKG_VERSION")), t("Daten, Sessions und Einstellungen", "Data, sessions and settings"), |ui| {
                    if ui.button(t("Datenordner öffnen", "Open data folder")).clicked() { a.push(SettingsAction::OpenDataDir); }
                });
            });
            section(ui, page, Page::About, t("UPDATES", "UPDATES"), |ui| {
                about_updates(ui, st, &mut a);
            });
            ui.add_space(30.0);
        });
        });
    });
    a
}

// change 001 - Einstellungsansicht
// change 002 - Komplett neu: Karten-Layout, Sprache Deutsch/Englisch, Standard-Verbindung, Modell, Berechtigungen, Tastenkuerzel, Ueber
// change 003 - Spalte auf ganze Pixel
// change 004 - Modi Manuell Edits Plan Auto Ohne-Rueckfrage mit Beschreibung und Symbol, Karte Nutzung mit Limit-Balken
// change 005 - Modell-Auswahl mit Anzeigenamen aus der CLI, Standard-Denkaufwand
// change 006 - Design wie Windows, Schalter fuer Benachrichtigungen und Tray-Symbol
// change 007 - CLI-Pfad waehlen und testen, globale CLAUDE.md bearbeiten, Datenschutz-Karte, neue Tastenkuerzel
// change 008 - Schalter fuer automatische Titel
// change 009 - Tastenkuerzel frei belegbar: Aufnahme per Klick, Konflikte rot, einzeln oder alle zuruecksetzen
// change 010 - Einstellungsseite Anbieter: Status, Key speichern oder entfernen, eigene URL, Verbindung testen, Link zum Key
// change 011 - Abo-Anmeldung fuer Codex und Antigravity: Version, Anmeldestatus, Kontingent, Anmelden-Knopf
// change 012 - Einstellungen mit linker Navigation und Unterseiten: Allgemein, Claude, KI-Anbieter, Nutzung, Tastenkuerzel, GitHub, Datenschutz, Ueber
// change 013 - Ueber: Update-Status, Jetzt aktualisieren mit Fortschritt, Release-Liste mit Changelog, Punkt in der Navigation, neue feste Kuerzel
