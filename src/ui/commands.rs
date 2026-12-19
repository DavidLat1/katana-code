//! Slash commands: registry (name, args, description) and the dialogs that local commands open.
use super::i18n::{self, t};
use super::icons::{self, Icon};
use super::sidebar::{display_title, SessionItem};
use super::settings_view::perm_label;
use super::theme::{self, pal_ui};
use crate::core::PermissionMode;
use egui::{vec2, RichText};
use std::path::PathBuf;

pub struct Cmd {
    pub name: &'static str,
    pub args: &'static str,
    pub de: &'static str,
    pub en: &'static str,
}

impl Cmd {
    pub fn desc(&self) -> &'static str { t(self.de, self.en) }
}

macro_rules! c { ($n:expr, $a:expr, $de:expr, $en:expr) => { Cmd { name: $n, args: $a, de: $de, en: $en } }; }

pub const COMMANDS: &[Cmd] = &[
    c!("/help", "", "Alle Befehle und Tastenkürzel", "All commands and shortcuts"),
    c!("/clear", "", "Verlauf leeren und neu beginnen", "Clear history and start fresh"),
    c!("/new", "", "Neue Session", "New session"),
    c!("/compact", "[Hinweise]", "Verlauf zusammenfassen (CLI)", "Summarize history (CLI)"),
    c!("/model", "[name]", "Modell wählen", "Choose model"),
    c!("/permissions", "", "Modus wählen (Manuell, Edits, Plan, Auto …)", "Choose mode (Manual, Edits, Plan, Auto …)"),
    c!("/mode", "[modus]", "Modus direkt setzen (default, acceptEdits, plan, auto)", "Set mode directly (default, acceptEdits, plan, auto)"),
    c!("/effort", "[stufe]", "Denkaufwand (low, medium, high, xhigh, max, default)", "Effort (low, medium, high, xhigh, max, default)"),
    c!("/plan", "", "Plan-Modus: nur lesen und planen", "Plan mode: read and plan only"),
    c!("/usage", "", "Token-Nutzung dieser Session und gesamt", "Token usage for this session and overall"),
    c!("/cost", "", "Token-Nutzung (wie /usage)", "Token usage (same as /usage)"),
    c!("/context", "", "Kontextfenster-Auslastung", "Context window usage"),
    c!("/status", "", "Session-, Modell- und Projektinfo", "Session, model and project info"),
    c!("/doctor", "", "Installation prüfen (claude, git, gh)", "Check installation (claude, git, gh)"),
    c!("/init", "", "CLAUDE.md für das Projekt erstellen", "Create CLAUDE.md for the project"),
    c!("/memory", "", "CLAUDE.md bearbeiten", "Edit CLAUDE.md"),
    c!("/review", "", "Aktuelle Änderungen reviewen", "Review current changes"),
    c!("/security-review", "", "Sicherheitsreview der Änderungen", "Security review of the changes"),
    c!("/resume", "", "Frühere Session fortsetzen", "Resume a previous session"),
    c!("/rename", "<titel>", "Session umbenennen", "Rename session"),
    c!("/export", "", "Chat als Markdown exportieren", "Export chat as Markdown"),
    c!("/mcp", "", "MCP-Server anzeigen", "Show MCP servers"),
    c!("/agents", "", "Subagents im Projekt anzeigen", "Show project subagents"),
    c!("/git", "", "Git-Ansicht öffnen", "Open Git view"),
    c!("/create_repo", "", "GitHub-Repo aus dem Projekt erstellen", "Create GitHub repo from project"),
    c!("/config", "", "Einstellungen öffnen", "Open settings"),
    c!("/theme", "", "Hell/Dunkel umschalten", "Toggle light/dark"),
    c!("/language", "", "Sprache umschalten (DE/EN)", "Toggle language (DE/EN)"),
    c!("/exit", "", "App schließen", "Quit app"),
];

pub fn find(name: &str) -> Option<&'static Cmd> { COMMANDS.iter().find(|c| c.name == name) }

/// Prompt sent to the model for prompt-style commands.
pub fn prompt_for(name: &str) -> Option<&'static str> {
    Some(match name {
        "/init" => "Please analyze this codebase and create a CLAUDE.md file containing: 1) build, lint and test commands, including how to run a single test; 2) a high-level overview of the architecture and code organization that requires reading several files to understand; 3) important conventions. If a CLAUDE.md already exists, suggest improvements to it instead. Keep it concise.",
        "/review" => "Review the current uncommitted changes in this repository (use git diff and git status). Report bugs, risky changes, missing tests and style problems, ordered by severity, with file and line references. Do not modify files.",
        "/security-review" => "Do a security review of the current uncommitted changes in this repository (use git diff). Look for injection, path traversal, secrets in code, unsafe deserialization, auth and permission problems. List concrete findings with file and line, severity and a suggested fix. Do not modify files.",
        _ => return None,
    })
}

#[derive(Clone, Debug)]
pub struct Check { pub name: String, pub ok: bool, pub detail: String }

pub enum Modal {
    Help,
    Model,
    Permissions,
    Usage,
    Context,
    Status,
    Doctor(Option<Vec<Check>>),
    Resume(String),
    Memory { path: PathBuf, text: String, existed: bool },
    Mcp(Option<String>),
    Agents(Vec<(String, String)>),
    Info { title: String, body: String },
}

pub enum ModalAction {
    SetModel(String),
    SetPermission(PermissionMode),
    Open(String),
    SaveMemory(PathBuf, String),
    RefreshUsage,
    /// `/context` an die CLI senden (Aufschlüsselung nach Kategorien).
    CliContext,
}

/// Data the dialogs display.
pub struct ModalData<'a> {
    pub model: &'a str,
    pub perm: &'a PermissionMode,
    pub backend: &'a str,
    pub tokens_in: u64,
    pub tokens_out: u64,
    pub turns: u32,
    pub last_context: u64,
    pub total_tokens: u64,
    pub sessions: &'a [SessionItem],
    pub session_id: &'a str,
    pub cli_session: Option<&'a str>,
    pub cwd: &'a std::path::Path,
    pub title: &'a str,
    pub limits: &'a [crate::core::RateLimitInfo],
    pub cost_usd: f64,
    pub is_api: bool,
    /// Tatsächliches Modell (für Kontextgröße).
    pub actual_model: &'a str,
}


fn kv(ui: &mut egui::Ui, k: &str, v: &str) {
    let p = pal_ui(ui);
    ui.label(RichText::new(k).color(p.dim));
    ui.label(RichText::new(v).monospace());
    ui.end_row();
}

fn bar(ui: &mut egui::Ui, frac: f32) {
    let p = pal_ui(ui);
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 10.0), egui::Sense::hover());
    ui.painter().rect_filled(rect, 5, p.card_hover);
    let mut r = rect;
    r.set_width(rect.width() * frac.clamp(0.0, 1.0));
    let col = if frac > 0.85 { p.red } else if frac > 0.6 { p.yellow } else { p.accent };
    ui.painter().rect_filled(r, 5, col);
}

/// Renders the open dialog. Returns actions; sets `modal` to None when closed.
pub fn show(ctx: &egui::Context, modal: &mut Option<Modal>, d: &ModalData) -> Vec<ModalAction> {
    let mut out = Vec::new();
    let Some(m) = modal.as_mut() else { return out };
    let mut close = false;
    let p = theme::pal(ctx.global_style().visuals.dark_mode);
    let frame = egui::Frame::new().fill(p.card).stroke(egui::Stroke::new(1.0, p.border)).corner_radius(16).inner_margin(22);
    let resp = egui::Modal::new(egui::Id::unique("kt_cmd_modal")).frame(frame).show(ctx, |ui| {
        ui.set_width(520.0);
        let title = match m {
            Modal::Help => t("Befehle & Tastenkürzel", "Commands & shortcuts").to_string(),
            Modal::Model => t("Modell wählen", "Choose model").to_string(),
            Modal::Permissions => t("Berechtigungen", "Permissions").to_string(),
            Modal::Usage => t("Nutzung", "Usage").to_string(),
            Modal::Context => t("Kontextfenster", "Context window").to_string(),
            Modal::Status => "Status".to_string(),
            Modal::Doctor(_) => "Doctor".to_string(),
            Modal::Resume(_) => t("Session fortsetzen", "Resume session").to_string(),
            Modal::Memory { .. } => "CLAUDE.md".to_string(),
            Modal::Mcp(_) => t("MCP-Server", "MCP servers").to_string(),
            Modal::Agents(_) => "Subagents".to_string(),
            Modal::Info { title, .. } => title.clone(),
        };
        ui.horizontal(|ui| {
            ui.label(RichText::new(title).family(theme::serif()).size(22.0));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui.add(egui::Button::new(RichText::new("✕").size(14.0)).frame(false)).clicked() { close = true; }
            });
        });
        ui.add_space(10.0);
        match m {
            Modal::Help => {
                egui::ScrollArea::vertical().max_height(420.0).show(ui, |ui| {
                    egui::Grid::new("help").num_columns(2).spacing([18.0, 7.0]).show(ui, |ui| {
                        for c in COMMANDS {
                            ui.label(RichText::new(format!("{} {}", c.name, c.args)).monospace().color(p.accent));
                            ui.label(c.desc());
                            ui.end_row();
                        }
                    });
                    ui.add_space(10.0);
                    ui.label(RichText::new(t("Tipp: / tippen, mit Tab vervollständigen und Argumente weiterschreiben. @ fügt Dateien aus dem Projekt ein.", "Tip: type /, complete with Tab and keep typing arguments. @ inserts project files.")).color(p.dim).size(12.5));
                });
            }
            Modal::Model => {
                for (name, de, en) in [
                    ("opus", "Stärkstes Modell für komplexe Aufgaben", "Most capable, for complex work"),
                    ("sonnet", "Schnell und stark – beste Balance", "Fast and strong – best balance"),
                    ("haiku", "Am schnellsten, für einfache Aufgaben", "Fastest, for simple tasks"),
                    ("claude-opus-5-5", "Opus 5.5 (feste Version)", "Opus 5.5 (pinned)"),
                    ("claude-sonnet-5-5", "Sonnet 5.5 (feste Version)", "Sonnet 5.5 (pinned)"),
                    ("claude-haiku-5-5", "Haiku 5.5 (feste Version)", "Haiku 5.5 (pinned)"),
                ] {
                    if choice(ui, name, t(de, en), d.model == name) { out.push(ModalAction::SetModel(name.into())); close = true; }
                }
            }
            Modal::Permissions => {
                for m2 in super::settings_view::PERM_MODES {
                    if choice(ui, perm_label(&m2), super::settings_view::perm_desc(&m2), *d.perm == m2) { out.push(ModalAction::SetPermission(m2)); close = true; }
                }
            }
            Modal::Usage => {
                ui.label(RichText::new(if d.is_api { t("API-LIMITS", "API LIMITS") } else { t("ABO-LIMITS", "PLAN LIMITS") }).size(12.0).strong().color(p.dim));
                ui.add_space(4.0);
                let list = super::usage::sorted(d.limits);
                if list.is_empty() {
                    ui.label(RichText::new(t("Noch keine Limit-Daten – sie kommen mit der ersten Antwort.", "No limit data yet – it arrives with the first answer.")).size(12.5).color(p.dim));
                } else {
                    for l in &list { super::usage::bar_row(ui, l); }
                    if let Some(l) = list.iter().max_by_key(|l| l.seen_at) { ui.label(RichText::new(super::usage::age_text(l)).size(11.0).color(p.dim)); }
                }
                if ui.small_button(t("Aktualisieren", "Refresh")).clicked() { out.push(ModalAction::RefreshUsage); }
                ui.add_space(12.0);
                ui.label(RichText::new(t("DIESE SESSION", "THIS SESSION")).size(12.0).strong().color(p.dim));
                ui.add_space(4.0);
                egui::Grid::new("usage").num_columns(2).spacing([24.0, 8.0]).show(ui, |ui| {
                    kv(ui, t("Antworten", "Turns"), &d.turns.to_string());
                    kv(ui, t("Eingabe-Tokens (inkl. Cache)", "Input tokens (incl. cache)"), &i18n::tokens(d.tokens_in));
                    kv(ui, t("Ausgabe-Tokens", "Output tokens"), &i18n::tokens(d.tokens_out));
                    if d.is_api || d.cost_usd > 0.0 { kv(ui, t("Kosten (geschätzt)", "Cost (estimated)"), &format!("$ {:.3}", d.cost_usd)); }
                    kv(ui, t("Alle Sessions", "All sessions"), &i18n::tokens(d.total_tokens));
                });
                ui.add_space(8.0);
                ui.label(RichText::new(if d.is_api { t("API-Modus: Abrechnung pro Token.", "API mode: billed per token.") } else { t("Mit dem Abo (CLI) fallen keine Extrakosten an; es zählen die Limits oben.", "With a plan (CLI) there is no extra cost; the limits above apply.") }).size(12.0).color(p.dim));
            }
            Modal::Context => {
                let win = super::input::context_window(if d.actual_model.is_empty() { d.model } else { d.actual_model }, d.last_context);
                let frac = d.last_context as f32 / win as f32;
                ui.label(format!("{} / {} Tokens  ({:.0} %)", i18n::tokens(d.last_context), i18n::tokens(win), frac * 100.0));
                ui.add_space(6.0);
                bar(ui, frac);
                ui.add_space(8.0);
                let auto = if win >= 1_000_000 { t("Automatisches Zusammenfassen ab ca. 400k Tokens (einstellbar mit /autocompact).", "Auto-compact starts around 400k tokens (adjust with /autocompact).") } else { t("Automatisches Zusammenfassen kurz vor vollem Fenster.", "Auto-compact runs shortly before the window is full.") };
                ui.label(RichText::new(auto).size(12.0).color(p.dim));
                ui.label(RichText::new(t("Wird es voll, hilft /compact (CLI) oder /clear.", "When it fills up, use /compact (CLI) or /clear.")).size(12.0).color(p.dim));
                if !d.is_api {
                    ui.add_space(6.0);
                    if ui.button(t("Aufschlüsselung von der CLI holen (/context)", "Get breakdown from the CLI (/context)")).on_hover_text(t("System-Prompt, Tools, MCP, Memory, Nachrichten – erscheint im Chat", "System prompt, tools, MCP, memory, messages – shown in the chat")).clicked() { out.push(ModalAction::CliContext); close = true; }
                }
            }
            Modal::Status => {
                egui::Grid::new("status").num_columns(2).spacing([24.0, 8.0]).show(ui, |ui| {
                    kv(ui, "Session", display_title(d.title));
                    kv(ui, "ID", d.session_id);
                    kv(ui, "CLI-Session", d.cli_session.unwrap_or("–"));
                    kv(ui, t("Verbindung", "Connection"), d.backend);
                    kv(ui, t("Modell", "Model"), d.model);
                    kv(ui, t("Berechtigungen", "Permissions"), perm_label(d.perm));
                    kv(ui, t("Ordner", "Folder"), &d.cwd.display().to_string());
                });
            }
            Modal::Doctor(res) => match res {
                None => { ui.horizontal(|ui| { ui.spinner(); ui.label(t("Prüfe …", "Checking …")); }); }
                Some(list) => {
                    for c in list.iter() {
                        ui.horizontal(|ui| {
                            let (rect, _) = ui.allocate_exact_size(vec2(18.0, 18.0), egui::Sense::hover());
                            if c.ok { icons::paint(ui.painter(), Icon::Check, rect.center(), 14.0, p.green); }
                            else { ui.painter().text(rect.center(), egui::Align2::CENTER_CENTER, "✕", egui::FontId::proportional(13.0), p.red); }
                            ui.label(RichText::new(&c.name).strong());
                            ui.label(RichText::new(&c.detail).color(p.dim).size(12.5));
                        });
                    }
                }
            },
            Modal::Resume(q) => {
                ui.add(egui::TextEdit::singleline(q).hint_text(t("Suchen …", "Search …")).desired_width(f32::INFINITY)).request_focus();
                ui.add_space(6.0);
                let ql = q.to_lowercase();
                let mut list: Vec<&SessionItem> = d.sessions.iter().filter(|s| ql.is_empty() || display_title(&s.title).to_lowercase().contains(&ql) || s.project().to_lowercase().contains(&ql)).collect();
                list.sort_by(|a, b| b.updated_unix.cmp(&a.updated_unix));
                egui::ScrollArea::vertical().max_height(380.0).show(ui, |ui| {
                    for s in list.iter().take(60) {
                        let sub = format!("{} · {}", if s.chat_only { "Chat".to_string() } else { s.project() }, i18n::time_ago(s.updated_unix));
                        if choice(ui, display_title(&s.title), &sub, s.id == d.session_id) { out.push(ModalAction::Open(s.id.clone())); close = true; }
                    }
                    if list.is_empty() { ui.label(RichText::new(t("Keine Treffer", "No matches")).color(p.dim)); }
                });
            }
            Modal::Memory { path, text, existed } => {
                ui.label(RichText::new(path.display().to_string()).size(12.0).color(p.dim));
                if !*existed { ui.label(RichText::new(t("Noch nicht vorhanden – wird beim Speichern angelegt. Tipp: /init erstellt sie automatisch.", "Does not exist yet – created on save. Tip: /init generates it.")).size(12.0).color(p.yellow)); }
                ui.add_space(4.0);
                egui::ScrollArea::vertical().max_height(360.0).show(ui, |ui| {
                    ui.add(egui::TextEdit::multiline(text).code_editor().desired_rows(16).desired_width(f32::INFINITY));
                });
                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    if theme::primary_button(ui, t("Speichern", "Save")).clicked() { out.push(ModalAction::SaveMemory(path.clone(), text.clone())); close = true; }
                    if ui.button(t("Abbrechen", "Cancel")).clicked() { close = true; }
                });
            }
            Modal::Mcp(res) => match res {
                None => { ui.horizontal(|ui| { ui.spinner(); ui.label(t("Lade `claude mcp list` …", "Running `claude mcp list` …")); }); }
                Some(s) => {
                    egui::ScrollArea::vertical().max_height(360.0).show(ui, |ui| {
                        ui.add(egui::Label::new(RichText::new(if s.trim().is_empty() { t("Keine MCP-Server konfiguriert.", "No MCP servers configured.") } else { s.as_str() }).monospace()).wrap());
                    });
                    ui.label(RichText::new(t("Hinzufügen im Terminal: claude mcp add …", "Add in a terminal: claude mcp add …")).size(12.0).color(p.dim));
                }
            },
            Modal::Agents(list) => {
                if list.is_empty() {
                    ui.label(t("Keine Subagents gefunden (.claude/agents/*.md im Projekt oder im Home-Ordner).", "No subagents found (.claude/agents/*.md in the project or home folder)."));
                }
                for (name, desc) in list.iter() {
                    ui.label(RichText::new(name).strong().color(p.accent));
                    if !desc.is_empty() { ui.label(RichText::new(desc).size(12.5).color(p.dim)); }
                    ui.add_space(4.0);
                }
            }
            Modal::Info { body, .. } => { ui.label(body.as_str()); }
        }
    });
    if resp.should_close() || close { *modal = None; }
    out
}

/// Selectable card row with title + subtitle. Returns true on click.
fn choice(ui: &mut egui::Ui, title: &str, sub: &str, selected: bool) -> bool {
    let p = pal_ui(ui);
    let (rect, r) = ui.allocate_exact_size(vec2(ui.available_width(), 46.0), egui::Sense::click());
    let fill = if selected { p.card_hover } else if r.hovered() { p.bg } else { egui::Color32::TRANSPARENT };
    ui.painter().rect_filled(rect, 9, fill);
    if selected { ui.painter().rect_stroke(rect, 9, egui::Stroke::new(1.0, p.accent), egui::StrokeKind::Inside); }
    ui.painter().text(rect.min + vec2(12.0, 14.0), egui::Align2::LEFT_CENTER, title, egui::FontId::proportional(14.0), p.text);
    ui.painter().text(rect.min + vec2(12.0, 32.0), egui::Align2::LEFT_CENTER, sub, egui::FontId::proportional(11.5), p.dim);
    if selected { icons::paint(ui.painter(), Icon::Check, egui::pos2(rect.max.x - 18.0, rect.center().y), 14.0, p.accent); }
    if r.hovered() { ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand); }
    r.clicked()
}

/// Runs the environment checks (blocking; call from a thread).
pub fn doctor(cli_logged_in: bool, has_key: bool) -> Vec<Check> {
    let ver = |prog: &str| -> (bool, String) {
        match crate::git::ops::run(prog, &std::env::temp_dir(), &["--version"]) {
            Ok(s) => (true, s.lines().next().unwrap_or("").trim().to_string()),
            Err(e) => (false, e.to_string()),
        }
    };
    let mut v = Vec::new();
    let (ok, d) = ver("claude");
    v.push(Check { name: "Claude CLI".into(), ok, detail: d });
    v.push(Check { name: t("Claude Login", "Claude login").into(), ok: cli_logged_in, detail: if cli_logged_in { t("eingeloggt", "logged in").into() } else { t("claude starten und /login", "run claude and /login").into() } });
    v.push(Check { name: "API-Key".into(), ok: has_key, detail: if has_key { t("gespeichert", "stored").into() } else { t("optional – nur für API-Modus", "optional – API mode only").into() } });
    let (ok, d) = ver("git");
    v.push(Check { name: "Git".into(), ok, detail: d });
    let (ok, d) = ver("gh");
    v.push(Check { name: "GitHub CLI".into(), ok, detail: d });
    if ok {
        let g = crate::git::repo::gh_auth_status();
        v.push(Check { name: t("GitHub Login", "GitHub login").into(), ok: g.logged_in, detail: g.user.unwrap_or_default() });
    }
    v
}

/// Reads subagent definitions (name + description from front matter).
pub fn agents(cwd: &std::path::Path) -> Vec<(String, String)> {
    let mut out = Vec::new();
    let mut dirs = vec![cwd.join(".claude").join("agents")];
    if let Some(h) = dirs::home_dir() { dirs.push(h.join(".claude").join("agents")); }
    for d in dirs {
        let Ok(rd) = std::fs::read_dir(&d) else { continue };
        for e in rd.flatten() {
            let p = e.path();
            if p.extension().and_then(|x| x.to_str()) != Some("md") { continue; }
            let text = std::fs::read_to_string(&p).unwrap_or_default();
            let field = |k: &str| text.lines().find_map(|l| l.strip_prefix(k).map(|v| v.trim().trim_matches('"').to_string()));
            let name = field("name:").unwrap_or_else(|| p.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default());
            let desc = field("description:").unwrap_or_default();
            if !out.iter().any(|(n, _)| *n == name) { out.push((name, desc)); }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn registry_is_consistent() {
        let mut names: Vec<&str> = COMMANDS.iter().map(|c| c.name).collect();
        let n = names.len();
        names.sort();
        names.dedup();
        assert_eq!(n, names.len(), "duplicate command");
        assert!(COMMANDS.iter().all(|c| c.name.starts_with('/')));
        for p in ["/init", "/review", "/security-review"] { assert!(prompt_for(p).is_some() && find(p).is_some()); }
    }
}

// change 001 - commands.rs: Slash-Befehle mit Beschreibung und eigenen Dialogen (Hilfe, Modell, Berechtigungen, Nutzung, Kontext, Status, Doctor, Resume, CLAUDE.md, MCP, Agents)
// change 002 - Nutzung mit Abo-Limits und Reset-Zeiten, Kosten im API-Modus, Kontextfenster je Modell, Modi aus settings_view
