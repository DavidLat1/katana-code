//! Gemeinsamer Vertrag zwischen UI, Backends, Git und Store.
//! WICHTIG: Aenderungen hier nur additiv (neue Varianten/Felder), damit parallele Module nicht brechen.
use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use std::sync::mpsc::Sender;

pub type SessionId = String;

/// Wie wird mit dem Modell gesprochen?
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub enum BackendKind {
    /// Claude Code CLI (`claude -p --output-format stream-json`), nutzt Claude Subscription/Login + alle CLI-Features.
    Cli,
    /// Direkte Anthropic Messages API mit API-Key (eigener Agent-Loop + Tools).
    Api,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub enum PermissionMode { Default, AcceptEdits, Plan, BypassPermissions }

/// Konfiguration einer Session.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct SessionConfig {
    pub backend: BackendKind,
    pub model: String,            // z.B. "claude-opus-5-5", "opus", "sonnet"
    pub cwd: PathBuf,             // Projektordner
    pub permission_mode: PermissionMode,
    pub system_prompt_append: Option<String>,
    pub resume_id: Option<String>, // CLI: --resume <id>
    /// Chat mode: general conversation outside a project (read-only, no edits).
    #[serde(default)]
    pub chat_only: bool,
}

/// Ereignisse Backend -> UI (ueber std mpsc, UI pollt pro Frame, ruft ctx.request_repaint()).
#[derive(Clone, Debug)]
pub enum UiEvent {
    /// CLI/API hat Session-ID vergeben (fuer --resume).
    SessionInit { session_id: String, model: String, tools: Vec<String>, slash_commands: Vec<String> },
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
}

/// Befehle UI -> Backend.
#[derive(Clone, Debug)]
pub enum BackendCmd {
    UserMessage(String),
    Interrupt,
    PermissionAnswer { id: String, allow: bool },
    Shutdown,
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
}
// change 001 - SessionConfig chat_only und Token-Zaehler in SessionRecord
