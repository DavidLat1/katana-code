//! Gemeinsamer Vertrag zwischen UI, Backends, Git und Store.
//! WICHTIG: Aenderungen hier nur additiv (neue Varianten/Felder), damit parallele Module nicht brechen.
use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use std::sync::mpsc::Sender;



/// Wie wird mit dem Modell gesprochen?
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub enum BackendKind {
    /// Claude Code CLI (`claude -p --output-format stream-json`), nutzt Claude Subscription/Login + alle CLI-Features.
    Cli,
    /// Direkte Anthropic Messages API mit API-Key (eigener Agent-Loop + Tools).
    Api,
    /// OpenAI-kompatibler Anbieter (OpenRouter, OpenAI, Groq, Gemini, Ollama …) mit demselben Agent-Loop.
    OpenAi { provider: String },
    /// OpenAI Codex CLI (Anmeldung mit ChatGPT).
    CodexCli,
    /// Google Antigravity CLI `agy` (Anmeldung mit Google).
    Antigravity,
}

impl BackendKind {
    /// Läuft der eigene Agent-Loop (API-Key-Anbieter)?
    pub fn is_api(&self) -> bool { matches!(self, BackendKind::Api | BackendKind::OpenAi { .. }) }
    /// Gleiche Familie = Session-ID der CLI bleibt gültig.
    pub fn same_family(&self, o: &BackendKind) -> bool {
        match (self, o) {
            (BackendKind::Cli, BackendKind::Cli) | (BackendKind::CodexCli, BackendKind::CodexCli) | (BackendKind::Antigravity, BackendKind::Antigravity) => true,
            (a, b) => a.is_api() && b.is_api(),
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub enum PermissionMode { Default, AcceptEdits, Plan, BypassPermissions, Auto, DontAsk }

impl PermissionMode {
    /// Wert fuer die Claude CLI (`--permission-mode`, `set_permission_mode`).
    pub fn cli_str(&self) -> &'static str {
        match self {
            PermissionMode::Default => "default",
            PermissionMode::AcceptEdits => "acceptEdits",
            PermissionMode::Plan => "plan",
            PermissionMode::BypassPermissions => "bypassPermissions",
            PermissionMode::Auto => "auto",
            PermissionMode::DontAsk => "dontAsk",
        }
    }
    pub fn from_cli(s: &str) -> Option<PermissionMode> {
        Some(match s {
            "default" => PermissionMode::Default,
            "acceptEdits" => PermissionMode::AcceptEdits,
            "plan" => PermissionMode::Plan,
            "bypassPermissions" => PermissionMode::BypassPermissions,
            "auto" => PermissionMode::Auto,
            "dontAsk" => PermissionMode::DontAsk,
            _ => return None,
        })
    }
    /// Shift+Tab-Rotation wie in der CLI: Manual -> Accept edits -> Plan -> Auto -> Manual.
    pub fn next(&self) -> PermissionMode {
        match self {
            PermissionMode::Default => PermissionMode::AcceptEdits,
            PermissionMode::AcceptEdits => PermissionMode::Plan,
            PermissionMode::Plan => PermissionMode::Auto,
            _ => PermissionMode::Default,
        }
    }
}

/// Ein Nutzungslimit des Abos (aus `rate_limit_event` oder `get_usage`).
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Default)]
pub struct RateLimitInfo {
    /// `five_hour`, `seven_day`, `seven_day_opus`, `seven_day_sonnet`, ... (neue Werte moeglich).
    pub kind: String,
    /// `allowed`, `allowed_warning`, `rejected` (leer = unbekannt).
    #[serde(default)]
    pub status: String,
    /// Auslastung 0..1.
    pub utilization: Option<f32>,
    /// Reset-Zeitpunkt (Unix-Sekunden).
    pub resets_at: Option<u64>,
    #[serde(default)]
    pub using_overage: bool,
    /// Wann dieser Stand empfangen wurde (Unix-Sekunden).
    #[serde(default)]
    pub seen_at: u64,
}

/// Ein Modell, wie es die CLI per `initialize` meldet.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Default)]
pub struct ModelInfo {
    pub value: String,
    pub display_name: String,
    pub description: String,
    #[serde(default)]
    pub resolved: String,
    #[serde(default)]
    pub effort_levels: Vec<String>,
    /// Nur in der erweiterten Liste ("Weitere Modelle").
    #[serde(default)]
    pub overflow: bool,
}

/// Slash-Befehl der CLI mit Beschreibung (aus `initialize`).
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Default)]
pub struct CommandInfo { pub name: String, pub description: String, pub argument_hint: String }

/// Erweiterte Antwort auf eine Berechtigungsanfrage.
#[derive(Clone, Debug, Default)]
pub struct PermissionReply {
    pub id: String,
    pub allow: bool,
    /// Begruendung fuer Claude beim Ablehnen (bzw. Feedback).
    pub message: Option<String>,
    /// Geaenderter Tool-Input (z.B. Antworten fuer AskUserQuestion).
    pub updated_input: Option<serde_json::Value>,
    /// Fuer diese Session nicht mehr fragen (nutzt die permission_suggestions der CLI).
    pub remember: bool,
}

/// Konfiguration einer Session.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct SessionConfig {
    pub backend: BackendKind,
    pub model: String,            // z.B. "claude-opus-5-5", "opus", "sonnet"
    pub cwd: PathBuf,             // Projektordner
    pub permission_mode: PermissionMode,
    pub system_prompt_append: Option<String>,
    pub resume_id: Option<String>, // CLI: --resume <id>
    /// CLI: nur bis zu dieser Nachricht (uuid) fortsetzen, als neue Session
    /// (`--resume-session-at` + `--fork-session`). Gilt nur für den nächsten Start, wird nicht gespeichert.
    #[serde(default, skip_serializing)]
    pub resume_at: Option<String>,
    /// Chat mode: general conversation outside a project (read-only, no edits).
    #[serde(default)]
    pub chat_only: bool,
    /// Denkaufwand (`low`, `medium`, `high`, `xhigh`, `max`; None = Standard).
    #[serde(default)]
    pub effort: Option<String>,
    /// Gesperrte Tools (CLI `--disallowedTools`), z.B. im Chat-Modus die Schreib-Tools.
    #[serde(default)]
    pub disallowed_tools: Vec<String>,
    /// Zusaetzliche Ordner (CLI `--add-dir`).
    #[serde(default)]
    pub extra_dirs: Vec<PathBuf>,
    /// Bisheriger Verlauf für API-Anbieter (Anthropic-Format), damit ein Wechsel den Kontext behält. Nur beim Start.
    #[serde(default, skip)]
    pub seed: Vec<serde_json::Value>,
}

impl SessionConfig {
    pub fn new(backend: BackendKind, model: String, cwd: PathBuf, permission_mode: PermissionMode) -> Self {
        SessionConfig { backend, model, cwd, permission_mode, system_prompt_append: None, resume_id: None, resume_at: None, chat_only: false, effort: None, disallowed_tools: vec![], extra_dirs: vec![], seed: vec![] }
    }
}

/// Ereignisse Backend -> UI (ueber std mpsc, UI pollt pro Frame, ruft ctx.request_repaint()).
#[derive(Clone, Debug)]
pub enum UiEvent {
    /// CLI/API hat Session-ID vergeben (fuer --resume).
    SessionInit { session_id: String, model: String, #[allow(dead_code)] tools: Vec<String>, slash_commands: Vec<String> },
    TextDelta(String),
    ThinkingDelta(String),
    ToolUse { id: String, name: String, input: serde_json::Value },
    ToolResult { id: String, output: String, is_error: bool },
    /// Backend fragt um Erlaubnis; UI antwortet ueber BackendHandle::answer_permission.
    PermissionRequest { id: String, tool: String, input: serde_json::Value },
    TurnDone { cost_usd: Option<f64>, input_tokens: u64, output_tokens: u64, duration_ms: u64 },
    Error(String),
    /// Prozess/Stream beendet.
    Closed,
    /// Nutzungslimit des Abos (rate_limit_event / get_usage).
    RateLimit(RateLimitInfo),
    /// Verfuegbare Modelle und Befehle (CLI `initialize`).
    Capabilities { models: Vec<ModelInfo>, commands: Vec<CommandInfo>, subscription: Option<String> },
    /// Die CLI hat den Modus gewechselt (z.B. nach Bestaetigen eines Plans) oder einen Wechsel bestaetigt.
    ModeChanged(PermissionMode),
    /// Modellwechsel bestaetigt (aufgeloester Modellname).
    ModelChanged(String),
    /// Ein Control-Request wurde abgelehnt (Subtype) -> UI faellt auf Neustart zwischen Turns zurueck.
    ControlFailed { subtype: String, error: String },
    /// Aktuelle Kontextgroesse (Eingabe-Tokens der letzten Modell-Anfrage).
    Context(u64),
    /// Tool-Aufruf eines Subagents (unter dem Task/Agent-Aufruf `parent`).
    SubTool { parent: String, name: String, input: serde_json::Value },
    /// Verlauf wurde zusammengefasst (`compact_boundary`).
    Compacted { pre_tokens: u64 },
    /// API-Retry, z.B. wartet auf Limit-Reset.
    Retrying { attempt: u32, delay_ms: u64, error: String },
    /// uuid einer Nachricht im CLI-Verlauf (zum späteren Neuansetzen beim Bearbeiten).
    MessageUuid(String),
}

/// Befehle UI -> Backend.
#[derive(Clone, Debug)]
pub enum BackendCmd {
    UserMessage(String),
    Interrupt,
    #[allow(dead_code)]
    PermissionAnswer { id: String, allow: bool },
    Shutdown,
    /// Modell ohne Neustart wechseln ("" = Standard).
    SetModel(String),
    /// Modus ohne Neustart wechseln.
    SetPermissionMode(PermissionMode),
    /// Denk-Budget (None = Standard).
    SetThinking(Option<u32>),
    /// Abo-Limits abfragen (CLI `get_usage`).
    QueryUsage,
    /// Erweiterte Berechtigungsantwort.
    PermissionReplyCmd(PermissionReply),
    /// User-Nachricht mit Bildern (base64, media_type).
    UserMessageWithImages { text: String, images: Vec<(String, String)> },
}

/// Handle auf ein laufendes Backend (pro Session).
pub struct BackendHandle {
    pub cmd_tx: tokio::sync::mpsc::UnboundedSender<BackendCmd>,
}

/// Jedes Backend (Cli, Api) implementiert diese Funktion-Signatur:
/// `spawn(cfg, ui_tx, repaint) -> BackendHandle`. `repaint` wird nach jedem Event aufgerufen.
pub type RepaintFn = std::sync::Arc<dyn Fn() + Send + Sync>;
pub type EventTx = Sender<UiEvent>;

/// Persistierte Chat-Nachricht (fuer Session-Verlauf in der UI).
#[derive(Clone, Debug, Serialize, Deserialize)]
pub enum Block {
    User(String),
    Assistant(String),
    Thinking(String),
    Tool { id: String, name: String, input: serde_json::Value, output: Option<String>, is_error: bool },
    Error(String),
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct SessionRecord {
    pub id: String,            // lokale UUID
    pub title: String,
    pub cfg: SessionConfig,
    pub cli_session_id: Option<String>,
    pub blocks: Vec<Block>,
    pub created_unix: u64,
    pub updated_unix: u64,
    pub total_cost_usd: f64,
    #[serde(default)]
    pub tokens_in: u64,
    #[serde(default)]
    pub tokens_out: u64,
    #[serde(default)]
    pub turns: u32,
    /// Input tokens of the last turn = current context size.
    #[serde(default)]
    pub last_context: u64,
    /// Turn-Enden im CLI-Verlauf: (Anzahl Blöcke an dieser Stelle, uuid der letzten Nachricht).
    #[serde(default)]
    pub turn_uuids: Vec<(usize, String)>,
    /// Statistik je Turn: (Anzahl Blöcke am Turn-Ende, Dauer ms, Output-Tokens, Kosten USD).
    #[serde(default)]
    pub turn_stats: Vec<(usize, u64, u64, f64)>,
}
// change 001 - SessionConfig chat_only und Token-Zaehler in SessionRecord
// change 002 - Control-Protokoll: PermissionMode Auto und DontAsk, RateLimitInfo, ModelInfo, CommandInfo, PermissionReply, neue UiEvents und BackendCmds
// change 003 - resume_at fuer Bearbeiten ab einer Nachricht, MessageUuid-Event, turn_uuids im SessionRecord
// change 004 - Turn-Statistik im SessionRecord, unbenutzten Typ entfernt
// change 005 - BackendKind::OpenAi fuer andere Anbieter, seed-Verlauf fuer Anbieterwechsel
// change 006 - BackendKind CodexCli und Antigravity, same_family fuer den Anbieterwechsel
