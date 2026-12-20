//! CLI-Backend: startet `claude -p --input-format stream-json --output-format stream-json`
//! als Subprozess und uebersetzt dessen JSON-Zeilen in `UiEvent`s.
//!
//! Architektur: ein Actor-Task (select! ueber Kommandos der UI und Zeilen des Readers) plus
//! ein Reader-Task (zeilenweise stdout) und ein winziger stderr-Drainer (nur die letzten ~4 KB).
//!
//! Control-Protokoll (wie das offizielle Agent SDK, gegen CLI 2.1.353 geprueft):
//! Katana -> CLI: `{"type":"control_request","request_id":..,"request":{"subtype":..}}` mit den Subtypes
//! `initialize` (Modelle, Befehle, Account), `interrupt` (Turn abbrechen, Prozess laeuft weiter),
//! `set_model`, `set_permission_mode`, `set_max_thinking_tokens` und `get_usage` (Abo-Limits).
//! Die CLI antwortet mit `control_response` (`subtype` success/error).
//!
//! Permissions: mit `--permission-prompt-tool stdio` schickt die CLI `control_request` mit
//! `subtype: can_use_tool` und erwartet eine `control_response` mit `behavior: allow|deny`.
//! Unbekannte control_requests werden mit "error" beantwortet, damit die CLI nicht haengt.
//!
//! Debug: `KATANA_LOG_RAW=1` schreibt alle Zeilen (beide Richtungen) nach `<Datenordner>/logs/cli-raw.jsonl`.
use crate::core::*;
use serde_json::{Value, json};
use std::collections::HashMap;
use std::path::PathBuf;
use std::process::Stdio;
use std::sync::{Arc, Mutex, OnceLock};
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::process::{Child, ChildStdin, Command};
use tokio::sync::mpsc;

/// Zustand des Zeilenparsers (pro Prozess).
#[derive(Default)]
pub struct ParseState {
    /// In der aktuellen Assistant-Nachricht wurde Text per Stream-Delta geliefert (dann nicht doppelt aus `assistant` ausgeben).
    streamed_text: bool,
    streamed_thinking: bool,
    /// Letzte kumulative Kosten, um pro Turn ein Delta zu melden.
    last_total_cost: f64,
}

fn s(v: &Value) -> &str {
    v.as_str().unwrap_or("")
}

// ---------------------------------------------------------------- Programmpfad / Roh-Log

static CLI_PATH: OnceLock<Mutex<Option<PathBuf>>> = OnceLock::new();

/// Pfad zur Claude CLI aus den Einstellungen (None = `claude` aus dem PATH).
pub fn set_cli_path(p: Option<PathBuf>) {
    *CLI_PATH.get_or_init(|| Mutex::new(None)).lock().unwrap() = p.filter(|p| !p.as_os_str().is_empty());
}

pub fn program() -> PathBuf {
    CLI_PATH.get_or_init(|| Mutex::new(None)).lock().unwrap().clone().unwrap_or_else(|| PathBuf::from("claude"))
}

/// Einmalige Frage an Haiku über die CLI (ohne Werkzeuge, ohne MCP, ohne gespeicherte Session).
pub fn ask_once(cwd: &std::path::Path, prompt: &str) -> anyhow::Result<String> {
    use std::io::Write;
    let mut cmd = std::process::Command::new(program());
    cmd.args(["-p", "--model", "haiku", "--no-session-persistence", "--strict-mcp-config", "--restricted", "--disable-slash-commands", "--tools", ""])
        .current_dir(cwd)
        .stdin(std::process::Stdio::piped()).stdout(std::process::Stdio::piped()).stderr(std::process::Stdio::null());
    #[cfg(windows)]
    { use std::os::windows::process::CommandExt; cmd.creation_flags(0x0800_0000); }
    let mut ch = cmd.spawn()?;
    crate::proc_job::adopt_std(&ch);
    ch.stdin.take().ok_or_else(|| anyhow::anyhow!("stdin"))?.write_all(prompt.as_bytes())?;
    let o = ch.wait_with_output()?;
    anyhow::ensure!(o.status.success(), "claude -p fehlgeschlagen");
    Ok(String::from_utf8_lossy(&o.stdout).trim().to_string())
}

/// Abo-Limits ohne offene Session abfragen: kurzlebige CLI, nur `initialize` + `get_usage`
/// (kein Prompt, keine Tokens, keine gespeicherte Session), danach wird der Prozess beendet.
pub fn query_usage_once(cwd: &std::path::Path) -> anyhow::Result<Vec<RateLimitInfo>> {
    use std::io::{BufRead, Write};
    let mut cmd = std::process::Command::new(program());
    cmd.args(["-p", "--input-format", "stream-json", "--output-format", "stream-json", "--verbose",
              "--no-session-persistence", "--strict-mcp-config", "--restricted", "--disable-slash-commands", "--tools", ""])
        .current_dir(cwd)
        .stdin(std::process::Stdio::piped()).stdout(std::process::Stdio::piped()).stderr(std::process::Stdio::null());
    #[cfg(windows)]
    { use std::os::windows::process::CommandExt; cmd.creation_flags(0x0800_0000); }
    let mut ch = cmd.spawn()?;
    crate::proc_job::adopt_std(&ch);
    let mut stdin = ch.stdin.take().ok_or_else(|| anyhow::anyhow!("stdin"))?;
    let stdout = ch.stdout.take().ok_or_else(|| anyhow::anyhow!("stdout"))?;
    stdin.write_all(control_request_line("ku_init", "initialize", json!({})).as_bytes())?;
    stdin.write_all(control_request_line("ku_usage", "get_usage", json!({})).as_bytes())?;
    stdin.flush()?;
    // Lesen im eigenen Thread, damit ein hängender Prozess nach 30 s sicher beendet wird
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        for line in std::io::BufReader::new(stdout).lines() {
            let Ok(line) = line else { break };
            let Ok(v) = serde_json::from_str::<Value>(line.trim()) else { continue };
            let r = &v["response"];
            if v["type"] == "control_response" && r["request_id"] == "ku_usage" {
                let _ = tx.send(if r["subtype"] == "success" { Ok(parse_usage_response(&r["response"])) }
                                else { Err(anyhow::anyhow!("get_usage: {}", s(&r["error"]))) });
                return;
            }
        }
        let _ = tx.send(Err(anyhow::anyhow!("claude ended without usage data")));
    });
    let res = rx.recv_timeout(std::time::Duration::from_secs(30)).unwrap_or_else(|_| Err(anyhow::anyhow!("get_usage timeout")));
    drop(stdin);
    let _ = ch.kill();
    let _ = ch.wait();
    res
}

fn raw_log_enabled() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| std::env::var("KATANA_LOG_RAW").map(|v| v == "1" || v.eq_ignore_ascii_case("true")).unwrap_or(false))
}

pub fn raw_log_path() -> PathBuf { crate::store::settings::base_dir().join("logs").join("cli-raw.jsonl") }

fn raw_log(dir: &str, line: &str) {
    if !raw_log_enabled() { return; }
    use std::io::Write;
    let p = raw_log_path();
    if let Some(d) = p.parent() { let _ = std::fs::create_dir_all(d); }
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(&p) {
        let _ = writeln!(f, "{dir} {}", line.trim_end());
    }
}

// ---------------------------------------------------------------- Parser

/// Tool-Result-Inhalt (String oder Array von {type:text,text}) zu String.
fn tool_result_text(c: &Value) -> String {
    match c {
        Value::String(t) => t.clone(),
        Value::Array(a) => {
            let mut out = String::new();
            for b in a {
                if let Some(t) = b.get("text").and_then(|t| t.as_str()) {
                    if !out.is_empty() { out.push('\n'); }
                    out.push_str(t);
                } else if b.get("type").and_then(|t| t.as_str()) == Some("image") {
                    if !out.is_empty() { out.push('\n'); }
                    out.push_str("[Bild]");
                }
            }
            out
        }
        Value::Null => String::new(),
        other => other.to_string(),
    }
}

fn now_unix() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}

/// Zeitpunkt als Unix-Sekunden: Zahl (Sekunden oder Millisekunden) oder ISO-8601-String.
fn unix_of(v: &Value) -> Option<u64> {
    if let Some(n) = v.as_f64() {
        let n = n as u64;
        return Some(if n > 100_000_000_000 { n / 1000 } else { n });
    }
    v.as_str().and_then(crate::store::sessions::parse_iso)
}

/// Auslastung normalisieren: 0..1 bleibt, 0..100 wird geteilt.
fn util_of(v: &Value) -> Option<f32> {
    v.as_f64().map(|u| if u > 1.0 { (u / 100.0) as f32 } else { u as f32 })
}

fn status_for(util: Option<f32>) -> String {
    match util { Some(u) if u >= 1.0 => "rejected", Some(u) if u >= 0.8 => "allowed_warning", Some(_) => "allowed", None => "" }.to_string()
}

/// `rate_limit_event` -> RateLimitInfo (Feldnamen camelCase oder snake_case).
pub fn parse_rate_limit(v: &Value) -> Option<RateLimitInfo> {
    let i = if v.get("rate_limit_info").is_some() { &v["rate_limit_info"] } else { v };
    let f = |a: &str, b: &str| if !i[a].is_null() { i[a].clone() } else { i[b].clone() };
    let kind = f("rateLimitType", "rate_limit_type");
    let kind = kind.as_str().unwrap_or("five_hour").to_string();
    let utilization = util_of(&f("utilization", "utilization"));
    let status = f("status", "status").as_str().map(String::from).unwrap_or_else(|| status_for(utilization));
    Some(RateLimitInfo {
        kind,
        status,
        utilization,
        resets_at: unix_of(&f("resetsAt", "resets_at")),
        using_overage: f("isUsingOverage", "is_using_overage").as_bool().unwrap_or(false) || f("overageInUse", "overage_in_use").as_bool().unwrap_or(false),
        seen_at: now_unix(),
    })
}

/// Antwort von `get_usage` -> eine RateLimitInfo pro vorhandenem Limit.
pub fn parse_usage_response(r: &Value) -> Vec<RateLimitInfo> {
    let mut out = Vec::new();
    let Some(map) = r["rate_limits"].as_object() else { return out };
    for (k, l) in map {
        if !l.is_object() { continue; }
        let util = util_of(if !l["utilization_precise"].is_null() { &l["utilization_precise"] } else { &l["utilization"] });
        if util.is_none() { continue; }
        let locked = !l["locked_reason"].is_null();
        out.push(RateLimitInfo {
            kind: k.clone(),
            status: if locked { "rejected".into() } else { status_for(util) },
            utilization: util,
            resets_at: unix_of(&l["resets_at"]),
            using_overage: false,
            seen_at: now_unix(),
        });
    }
    out.sort_by(|a, b| a.kind.cmp(&b.kind));
    out
}

/// Antwort von `initialize` -> Capabilities (+ aktueller Modus).
pub fn parse_initialize(r: &Value) -> Vec<UiEvent> {
    let models = r["models"].as_array().map(|a| a.iter().map(|m| ModelInfo {
        value: s(&m["value"]).to_string(),
        display_name: s(&m["displayName"]).to_string(),
        description: s(&m["description"]).to_string(),
        resolved: s(&m["resolvedModel"]).to_string(),
        effort_levels: m["supportedEffortLevels"].as_array().map(|e| e.iter().filter_map(|x| x.as_str().map(String::from)).collect()).unwrap_or_default(),
        overflow: m["overflow"].as_bool().unwrap_or(false),
    }).filter(|m| !m.value.is_empty()).collect()).unwrap_or_default();
    let commands = r["commands"].as_array().map(|a| a.iter().map(|c| CommandInfo {
        name: s(&c["name"]).to_string(),
        description: s(&c["description"]).to_string(),
        argument_hint: s(&c["argumentHint"]).to_string(),
    }).filter(|c| !c.name.is_empty()).collect()).unwrap_or_default();
    let subscription = r["account"]["subscriptionType"].as_str().map(String::from);
    let mut v = vec![UiEvent::Capabilities { models, commands, subscription }];
    if let Some(m) = r["current_permission_mode"].as_str().and_then(PermissionMode::from_cli) { v.push(UiEvent::ModeChanged(m)); }
    v
}

/// Erfolgreiche control_response auf einen eigenen Request -> UI-Events.
pub fn control_events(subtype: &str, r: &Value) -> Vec<UiEvent> {
    match subtype {
        "initialize" => parse_initialize(r),
        "set_permission_mode" => r["mode"].as_str().and_then(PermissionMode::from_cli).map(UiEvent::ModeChanged).into_iter().collect(),
        "set_model" => r["model"].as_str().map(|m| UiEvent::ModelChanged(m.to_string())).into_iter().collect(),
        "get_usage" => parse_usage_response(r).into_iter().map(UiEvent::RateLimit).collect(),
        _ => vec![],
    }
}

fn usage_input(u: &Value) -> u64 {
    let n = |k: &str| u[k].as_u64().unwrap_or(0);
    n("input_tokens") + n("cache_creation_input_tokens") + n("cache_read_input_tokens")
}

/// Parst eine stdout-Zeile der CLI und haengt die resultierenden Events an `out`.
/// Reine Funktion (ausser `st`) -> gut testbar. control_response wird im Actor ausgewertet.
pub fn parse_line(line: &str, st: &mut ParseState, out: &mut Vec<UiEvent>) {
    let line = line.trim();
    if line.is_empty() || !line.starts_with('{') { return; }
    let v: Value = match serde_json::from_str(line) { Ok(v) => v, Err(_) => return };
    let ty = s(&v["type"]);
    // Subagent-Nachrichten (parent_tool_use_id gesetzt) nicht in den Hauptverlauf mischen.
    let parent = v.get("parent_tool_use_id").and_then(|p| p.as_str()).filter(|p| !p.is_empty());
    if (ty == "assistant" || ty == "user") && parent.is_none() {
        if let Some(u) = v["uuid"].as_str().filter(|u| !u.is_empty()) { out.push(UiEvent::MessageUuid(u.to_string())); }
    }
    match ty {
        "system" => match s(&v["subtype"]) {
            "init" => {
                let strs = |k: &str| -> Vec<String> {
                    v[k].as_array().map(|a| a.iter().filter_map(|x| x.as_str().map(String::from)).collect()).unwrap_or_default()
                };
                out.push(UiEvent::SessionInit {
                    session_id: s(&v["session_id"]).to_string(),
                    model: s(&v["model"]).to_string(),
                    tools: strs("tools"),
                    slash_commands: strs("slash_commands"),
                });
            }
            "status" => {
                if let Some(m) = v["permissionMode"].as_str().and_then(PermissionMode::from_cli) { out.push(UiEvent::ModeChanged(m)); }
            }
            "compact_boundary" => {
                let m = &v["compact_metadata"];
                out.push(UiEvent::Compacted { pre_tokens: m["pre_tokens"].as_u64().or_else(|| m["preTokens"].as_u64()).unwrap_or(0) });
            }
            "api_retry" => out.push(UiEvent::Retrying {
                attempt: v["attempt"].as_u64().unwrap_or(0) as u32,
                delay_ms: v["retry_delay_ms"].as_u64().or_else(|| v["delay_ms"].as_u64()).unwrap_or(0),
                error: v["error"].as_str().map(String::from).unwrap_or_else(|| v["error"]["message"].as_str().unwrap_or("").to_string()),
            }),
            _ => {}
        },
        "rate_limit_event" => {
            if v.get("rate_limit_info").is_some() {
                if let Some(r) = parse_rate_limit(&v) { out.push(UiEvent::RateLimit(r)); }
            }
        }
        "stream_event" => {
            if parent.is_some() { return; }
            let ev = &v["event"];
            match s(&ev["type"]) {
                "message_start" => {
                    st.streamed_text = false;
                    st.streamed_thinking = false;
                    let n = usage_input(&ev["message"]["usage"]);
                    if n > 0 { out.push(UiEvent::Context(n)); }
                }
                "content_block_delta" => {
                    let d = &ev["delta"];
                    match s(&d["type"]) {
                        "text_delta" => {
                            let t = s(&d["text"]);
                            if !t.is_empty() { st.streamed_text = true; out.push(UiEvent::TextDelta(t.to_string())); }
                        }
                        "thinking_delta" => {
                            let t = s(&d["thinking"]);
                            if !t.is_empty() { st.streamed_thinking = true; out.push(UiEvent::ThinkingDelta(t.to_string())); }
                        }
                        _ => {}
                    }
                }
                _ => {}
            }
        }
        "assistant" => {
            let Some(blocks) = v["message"]["content"].as_array() else { return };
            if let Some(p) = parent {
                for b in blocks {
                    if s(&b["type"]) == "tool_use" {
                        out.push(UiEvent::SubTool { parent: p.to_string(), name: s(&b["name"]).to_string(), input: b["input"].clone() });
                    }
                }
                return;
            }
            for b in blocks {
                match s(&b["type"]) {
                    "tool_use" => out.push(UiEvent::ToolUse { id: s(&b["id"]).to_string(), name: s(&b["name"]).to_string(), input: b["input"].clone() }),
                    // Fallback, falls ohne --include-partial-messages / ohne Deltas geliefert.
                    "text" if !st.streamed_text => {
                        let t = s(&b["text"]);
                        if !t.is_empty() { out.push(UiEvent::TextDelta(t.to_string())); }
                    }
                    "thinking" if !st.streamed_thinking => {
                        let t = s(&b["thinking"]);
                        if !t.is_empty() { out.push(UiEvent::ThinkingDelta(t.to_string())); }
                    }
                    _ => {}
                }
            }
        }
        "user" => {
            if parent.is_some() { return; }
            if let Some(blocks) = v["message"]["content"].as_array() {
                for b in blocks {
                    if s(&b["type"]) == "tool_result" {
                        out.push(UiEvent::ToolResult {
                            id: s(&b["tool_use_id"]).to_string(),
                            output: tool_result_text(&b["content"]),
                            is_error: b["is_error"].as_bool().unwrap_or(false),
                        });
                    }
                }
            }
        }
        "result" => {
            let u = &v["usage"];
            let total = v["total_cost_usd"].as_f64();
            let cost = total.map(|t| {
                let d = (t - st.last_total_cost).max(0.0);
                st.last_total_cost = t.max(st.last_total_cost);
                d
            });
            if v["is_error"].as_bool().unwrap_or(false) {
                let msg = v["result"].as_str().filter(|m| !m.is_empty()).map(String::from)
                    .unwrap_or_else(|| format!("CLI error: {}", s(&v["subtype"])));
                out.push(UiEvent::Error(msg));
            }
            out.push(UiEvent::TurnDone {
                cost_usd: cost,
                input_tokens: usage_input(u),
                output_tokens: u["output_tokens"].as_u64().unwrap_or(0),
                duration_ms: v["duration_ms"].as_u64().or_else(|| v["duration_api_ms"].as_u64()).unwrap_or(0),
            });
        }
        "control_request" => {
            let r = &v["request"];
            if s(&r["subtype"]) == "can_use_tool" {
                out.push(UiEvent::PermissionRequest { id: s(&v["request_id"]).to_string(), tool: s(&r["tool_name"]).to_string(), input: r["input"].clone() });
            }
        }
        _ => {}
    }
}

// ---------------------------------------------------------------- Zeilen nach stdin

fn line_of(v: Value) -> String {
    let mut l = v.to_string();
    l.push('\n');
    l
}

/// JSON-Zeile fuer eine User-Nachricht.
pub fn user_message_line(text: &str) -> String {
    line_of(json!({"type":"user","message":{"role":"user","content":text}}))
}

/// User-Nachricht mit Bildern (base64).
pub fn user_message_images_line(text: &str, images: &[(String, String)]) -> String {
    let mut content: Vec<Value> = images.iter().map(|(media, data)| json!({"type":"image","source":{"type":"base64","media_type":media,"data":data}})).collect();
    if !text.is_empty() { content.push(json!({"type":"text","text":text})); }
    line_of(json!({"type":"user","message":{"role":"user","content":content}}))
}

/// JSON-Zeile fuer die Antwort auf eine Permission-Anfrage.
#[cfg(test)]
pub fn permission_response_line(request_id: &str, allow: bool, input: &Value) -> String {
    permission_reply_line(&PermissionReply { id: request_id.into(), allow, ..Default::default() }, input, &Value::Null)
}

/// Erweiterte Antwort: geaenderter Input, "nicht mehr fragen" (suggestions) und Begruendung beim Ablehnen.
pub fn permission_reply_line(r: &PermissionReply, input: &Value, suggestions: &Value) -> String {
    let resp = if r.allow {
        let mut o = json!({"behavior":"allow","updatedInput": r.updated_input.clone().unwrap_or_else(|| input.clone())});
        if r.remember && suggestions.as_array().is_some_and(|a| !a.is_empty()) { o["updatedPermissions"] = suggestions.clone(); }
        o
    } else {
        json!({"behavior":"deny","message": r.message.clone().filter(|m| !m.trim().is_empty()).unwrap_or_else(|| "The user denied this action.".into())})
    };
    line_of(json!({"type":"control_response","response":{"subtype":"success","request_id":r.id,"response":resp}}))
}

fn error_response_line(request_id: &str, msg: &str) -> String {
    line_of(json!({"type":"control_response","response":{"subtype":"error","request_id":request_id,"error":msg}}))
}

/// Eigener Control-Request (subtype + Felder).
pub fn control_request_line(request_id: &str, subtype: &str, fields: Value) -> String {
    let mut req = json!({"subtype": subtype});
    if let (Some(o), Some(f)) = (req.as_object_mut(), fields.as_object()) {
        for (k, v) in f { o.insert(k.clone(), v.clone()); }
    }
    line_of(json!({"type":"control_request","request_id":request_id,"request":req}))
}

/// Kommandozeilenargumente (ohne Programmname).
pub fn build_args(cfg: &SessionConfig, resume: Option<&str>) -> Vec<String> {
    let mut a: Vec<String> = [
        "-p", "--input-format", "stream-json", "--output-format", "stream-json", "--verbose",
        "--include-partial-messages", "--permission-prompt-tool", "stdio",
        "--permission-mode", cfg.permission_mode.cli_str(),
        // erlaubt den spaeteren Wechsel nach Bypass per set_permission_mode (aktiviert ihn nicht)
        "--allow-dangerously-skip-permissions",
    ].iter().map(|x| x.to_string()).collect();
    if !cfg.model.trim().is_empty() && cfg.model != "default" {
        a.push("--model".into());
        a.push(cfg.model.clone());
    }
    if let Some(e) = cfg.effort.as_ref().filter(|e| !e.is_empty()) {
        a.push("--effort".into());
        a.push(e.clone());
    }
    if !cfg.disallowed_tools.is_empty() {
        a.push("--disallowedTools".into());
        a.push(cfg.disallowed_tools.join(","));
    }
    for d in &cfg.extra_dirs {
        a.push("--add-dir".into());
        a.push(d.display().to_string());
    }
    if let Some(id) = resume {
        a.push("--resume".into());
        a.push(id.to_string());
        // Bearbeiten: nur bis zu dieser Nachricht übernehmen, als neue Session (Original bleibt erhalten)
        if let Some(at) = cfg.resume_at.as_ref().filter(|a| !a.is_empty()) {
            a.push("--resume-session-at".into());
            a.push(at.clone());
            a.push("--fork-session".into());
        }
    }
    if let Some(p) = cfg.system_prompt_append.as_ref().filter(|p| !p.trim().is_empty()) {
        a.push("--append-system-prompt".into());
        a.push(p.clone());
    }
    a
}

// ---------------------------------------------------------------- Prozess

enum Msg {
    Line(u64, String),
    Eof(u64),
}

struct Proc {
    gen_id: u64,
    child: Child,
    stdin: ChildStdin,
    stderr_tail: Arc<Mutex<String>>,
}

impl Proc {
    async fn write(&mut self, line: &str) -> bool {
        raw_log(">", line);
        self.stdin.write_all(line.as_bytes()).await.is_ok() && self.stdin.flush().await.is_ok()
    }
}

fn start(cfg: &SessionConfig, resume: Option<&str>, gen_id: u64, tx: mpsc::Sender<Msg>) -> std::io::Result<Proc> {
    let mut cmd = Command::new(program());
    cmd.args(build_args(cfg, resume))
        .current_dir(&cfg.cwd)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);
    #[cfg(windows)]
    cmd.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    let mut child = cmd.spawn()?;
    crate::proc_job::adopt_tokio(&child);
    let stdin = child.stdin.take().expect("stdin piped");
    let stdout = child.stdout.take().expect("stdout piped");
    let mut stderr = child.stderr.take().expect("stderr piped");

    tokio::spawn(async move {
        let mut rd = BufReader::with_capacity(64 * 1024, stdout);
        loop {
            let mut line = String::new();
            match rd.read_line(&mut line).await {
                Ok(0) | Err(_) => break,
                Ok(_) => {
                    if tx.send(Msg::Line(gen_id, line)).await.is_err() { return; }
                }
            }
        }
        let _ = tx.send(Msg::Eof(gen_id)).await;
    });

    let tail = Arc::new(Mutex::new(String::new()));
    let tail2 = tail.clone();
    tokio::spawn(async move {
        let mut buf = [0u8; 1024];
        while let Ok(n) = stderr.read(&mut buf).await {
            if n == 0 { break; }
            let mut t = tail2.lock().unwrap();
            t.push_str(&String::from_utf8_lossy(&buf[..n]));
            if t.len() > 4096 {
                let mut cut = t.len() - 4096;
                while !t.is_char_boundary(cut) { cut += 1; }
                t.drain(..cut);
            }
        }
    });
    Ok(Proc { gen_id, child, stdin, stderr_tail: tail })
}

pub fn spawn(cfg: SessionConfig, ui_tx: EventTx, repaint: RepaintFn, rt: &tokio::runtime::Handle) -> BackendHandle {
    let (cmd_tx, mut cmd_rx) = mpsc::unbounded_channel::<BackendCmd>();
    rt.spawn(async move {
        let mut cfg = cfg;
        let emit = |ev: UiEvent| {
            let _ = ui_tx.send(ev);
            repaint();
        };
        let (line_tx, mut line_rx) = mpsc::channel::<Msg>(256);
        let mut gen_id = 0u64;
        let mut session_id: Option<String> = cfg.resume_id.clone();
        let mut proc: Option<Proc> = None;
        // offene Berechtigungsanfragen: id -> (input, permission_suggestions)
        let mut pending_perm: HashMap<String, (Value, Value)> = HashMap::new();
        // eigene offene Control-Requests: id -> subtype
        let mut pending_ctrl: HashMap<String, String> = HashMap::new();
        let mut req_n = 0u64;
        #[allow(unused_assignments)]
        let mut st = ParseState::default();
        let mut evs: Vec<UiEvent> = Vec::new();
        let mut turn_active = false;
        let mut interrupted = false;

        macro_rules! launch {
            () => {{
                gen_id += 1;
                st = ParseState::default();
                match start(&cfg, session_id.as_deref(), gen_id, line_tx.clone()) {
                    // resume_at gilt nur für den ersten Start; spätere Neustarts setzen die neue Session fort
                    Ok(p) => { proc = Some(p); cfg.resume_at = None; true }
                    Err(e) => {
                        let hint = if e.kind() == std::io::ErrorKind::NotFound { " (is `claude` in PATH? Set the path in Settings)" } else { "" };
                        emit(UiEvent::Error(format!("claude could not be started: {e}{hint}")));
                        false
                    }
                }
            }};
        }
        macro_rules! control {
            ($sub:expr, $fields:expr) => {{
                if let Some(p) = proc.as_mut() {
                    req_n += 1;
                    let id = format!("kt_{gen_id}_{req_n}");
                    pending_ctrl.insert(id.clone(), $sub.to_string());
                    p.write(&control_request_line(&id, $sub, $fields)).await
                } else { false }
            }};
        }

        // Eager start, damit SessionInit/Capabilities frueh da sind.
        if launch!() {
            control!("initialize", json!({}));
            control!("get_usage", json!({}));
        }

        loop {
            tokio::select! {
                cmd = cmd_rx.recv() => {
                    let Some(cmd) = cmd else { break };
                    match cmd {
                        BackendCmd::UserMessage(_) | BackendCmd::UserMessageWithImages { .. } => {
                            if proc.is_none() {
                                if !launch!() {
                                    emit(UiEvent::TurnDone { cost_usd: None, input_tokens: 0, output_tokens: 0, duration_ms: 0 });
                                    continue;
                                }
                                control!("initialize", json!({}));
                            }
                            let line = match &cmd {
                                BackendCmd::UserMessage(t) => user_message_line(t),
                                BackendCmd::UserMessageWithImages { text, images } => user_message_images_line(text, images),
                                _ => unreachable!(),
                            };
                            turn_active = true;
                            interrupted = false;
                            if !proc.as_mut().unwrap().write(&line).await {
                                turn_active = false;
                                emit(UiEvent::Error("Writing to claude failed (process ended?)".into()));
                                proc = None; // naechste Nachricht startet neu mit --resume
                                emit(UiEvent::TurnDone { cost_usd: None, input_tokens: 0, output_tokens: 0, duration_ms: 0 });
                            }
                        }
                        BackendCmd::PermissionAnswer { id, allow } => {
                            let (input, sugg) = pending_perm.remove(&id).unwrap_or((Value::Null, Value::Null));
                            if let Some(p) = proc.as_mut() {
                                p.write(&permission_reply_line(&PermissionReply { id, allow, ..Default::default() }, &input, &sugg)).await;
                            }
                        }
                        BackendCmd::PermissionReplyCmd(r) => {
                            let (input, sugg) = pending_perm.remove(&r.id).unwrap_or((Value::Null, Value::Null));
                            if let Some(p) = proc.as_mut() { p.write(&permission_reply_line(&r, &input, &sugg)).await; }
                        }
                        BackendCmd::Interrupt => {
                            if !turn_active { continue; }
                            // offene Rueckfragen ablehnen, dann Turn per Control-Request abbrechen (Prozess bleibt, Cache bleibt)
                            let open: Vec<String> = pending_perm.keys().cloned().collect();
                            for id in open {
                                if let Some(p) = proc.as_mut() {
                                    p.write(&permission_reply_line(&PermissionReply { id: id.clone(), allow: false, message: Some("Interrupted by the user.".into()), ..Default::default() }, &Value::Null, &Value::Null)).await;
                                }
                            }
                            pending_perm.clear();
                            interrupted = true;
                            if !control!("interrupt", json!({})) {
                                // kein Prozess -> UI aus dem busy-Zustand holen
                                turn_active = false;
                                emit(UiEvent::TurnDone { cost_usd: None, input_tokens: 0, output_tokens: 0, duration_ms: 0 });
                            }
                        }
                        BackendCmd::SetModel(m) => {
                            cfg.model = m.clone();
                            let val = if m.trim().is_empty() { "default".to_string() } else { m };
                            control!("set_model", json!({"model": val}));
                        }
                        BackendCmd::SetPermissionMode(m) => {
                            cfg.permission_mode = m.clone();
                            if !control!("set_permission_mode", json!({"mode": m.cli_str()})) {
                                emit(UiEvent::ModeChanged(m));
                            }
                        }
                        BackendCmd::SetThinking(n) => { control!("set_max_thinking_tokens", json!({"max_thinking_tokens": n})); }
                        BackendCmd::QueryUsage => { control!("get_usage", json!({})); }
                        BackendCmd::Shutdown => break,
                    }
                }
                msg = line_rx.recv() => {
                    let Some(msg) = msg else { break };
                    match msg {
                        Msg::Line(g, line) => {
                            if g != gen_id { continue; }
                            raw_log("<", &line);
                            let is_ctrl = line.contains("\"control_");
                            let v: Option<Value> = if is_ctrl { serde_json::from_str(&line).ok() } else { None };
                            // Antworten auf eigene Control-Requests
                            if let Some(v) = v.as_ref().filter(|v| s(&v["type"]) == "control_response") {
                                let r = &v["response"];
                                if let Some(sub) = pending_ctrl.remove(s(&r["request_id"])) {
                                    if s(&r["subtype"]) == "success" {
                                        for ev in control_events(&sub, &r["response"]) { emit(ev); }
                                    } else {
                                        let err = r["error"].as_str().unwrap_or("error").to_string();
                                        if sub == "interrupt" {
                                            // Fallback: Prozess beenden, naechste Nachricht startet mit --resume
                                            if let Some(mut p) = proc.take() { let _ = p.child.start_kill(); let _ = p.child.wait().await; }
                                            if turn_active { turn_active = false; emit(UiEvent::TurnDone { cost_usd: None, input_tokens: 0, output_tokens: 0, duration_ms: 0 }); }
                                        }
                                        emit(UiEvent::ControlFailed { subtype: sub, error: err });
                                    }
                                }
                                continue;
                            }
                            evs.clear();
                            parse_line(&line, &mut st, &mut evs);
                            for ev in evs.drain(..) {
                                match &ev {
                                    UiEvent::SessionInit { session_id: sid, .. } if !sid.is_empty() => session_id = Some(sid.clone()),
                                    UiEvent::PermissionRequest { id, input, .. } => {
                                        let sugg = v.as_ref().map(|v| v["request"]["permission_suggestions"].clone()).unwrap_or(Value::Null);
                                        pending_perm.insert(id.clone(), (input.clone(), sugg));
                                    }
                                    UiEvent::ModeChanged(m) => cfg.permission_mode = m.clone(),
                                    UiEvent::TurnDone { .. } => { turn_active = false; }
                                    // Abbruch durch den Nutzer ist kein Fehler
                                    UiEvent::Error(_) if interrupted => continue,
                                    _ => {}
                                }
                                emit(ev);
                            }
                            if !turn_active { interrupted = false; }
                            // Unbekannte control_requests beantworten, sonst wartet die CLI evtl. endlos.
                            if let Some(v) = v.as_ref().filter(|v| s(&v["type"]) == "control_request" && s(&v["request"]["subtype"]) != "can_use_tool") {
                                if let Some(p) = proc.as_mut() { p.write(&error_response_line(s(&v["request_id"]), "not supported")).await; }
                            }
                        }
                        Msg::Eof(g) => {
                            if g != gen_id { continue; }
                            if let Some(mut p) = proc.take() {
                                let status = p.child.wait().await.ok();
                                let tail = p.stderr_tail.lock().unwrap().trim().to_string();
                                let failed = status.map(|s| !s.success()).unwrap_or(true);
                                if (failed || !tail.is_empty() && turn_active) && !interrupted {
                                    emit(UiEvent::Error(if tail.is_empty() {
                                        format!("claude exited ({})", status.map(|s| s.to_string()).unwrap_or_default())
                                    } else { tail }));
                                }
                                let _ = p.gen_id;
                            }
                            pending_perm.clear();
                            pending_ctrl.clear();
                            if turn_active {
                                turn_active = false;
                                emit(UiEvent::TurnDone { cost_usd: None, input_tokens: 0, output_tokens: 0, duration_ms: 0 });
                            }
                            // Naechste UserMessage startet lazy mit --resume neu.
                        }
                    }
                }
            }
        }
        if let Some(mut p) = proc.take() {
            let _ = p.child.start_kill();
            let _ = p.child.wait().await;
        }
        emit(UiEvent::Closed);
    });
    BackendHandle { cmd_tx }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(lines: &[&str]) -> Vec<UiEvent> {
        let mut st = ParseState::default();
        let mut out = Vec::new();
        for l in lines { parse_line(l, &mut st, &mut out); }
        out
    }

    #[test]
    fn init() {
        let e = run(&[r#"{"type":"system","subtype":"init","session_id":"abc","model":"claude-x","tools":["Bash","Read"],"slash_commands":["Git","cro"]}"#]);
        match &e[0] {
            UiEvent::SessionInit { session_id, model, tools, slash_commands } => {
                assert_eq!(session_id, "abc");
                assert_eq!(model, "claude-x");
                assert_eq!(tools, &["Bash", "Read"]);
                assert_eq!(slash_commands, &["Git", "cro"]);
            }
            _ => panic!(),
        }
    }

    #[test]
    fn text_and_no_duplicate() {
        let e = run(&[
            r#"{"type":"stream_event","event":{"type":"message_start","message":{}},"parent_tool_use_id":null}"#,
            r#"{"type":"stream_event","event":{"type":"content_block_delta","index":0,"delta":{"type":"text_delta","text":"Hi"}},"parent_tool_use_id":null}"#,
            r#"{"type":"assistant","message":{"content":[{"type":"text","text":"Hi"}]},"parent_tool_use_id":null}"#,
        ]);
        assert_eq!(e.len(), 1);
        assert!(matches!(&e[0], UiEvent::TextDelta(t) if t == "Hi"));
    }

    #[test]
    fn context_from_message_start() {
        let e = run(&[r#"{"type":"stream_event","event":{"type":"message_start","message":{"usage":{"input_tokens":3,"cache_read_input_tokens":1000,"cache_creation_input_tokens":20}}},"parent_tool_use_id":null}"#]);
        assert!(matches!(&e[0], UiEvent::Context(1023)));
    }

    #[test]
    fn assistant_text_fallback_without_deltas() {
        let e = run(&[r#"{"type":"assistant","message":{"content":[{"type":"text","text":"Yo"}]},"parent_tool_use_id":null}"#]);
        assert!(matches!(&e[0], UiEvent::TextDelta(t) if t == "Yo"));
    }

    #[test]
    fn thinking_delta() {
        let e = run(&[r#"{"type":"stream_event","event":{"type":"content_block_delta","delta":{"type":"thinking_delta","thinking":"hm"}},"parent_tool_use_id":null}"#]);
        assert!(matches!(&e[0], UiEvent::ThinkingDelta(t) if t == "hm"));
    }

    #[test]
    fn tool_use_and_result() {
        let e = run(&[
            r#"{"type":"assistant","message":{"content":[{"type":"tool_use","id":"t1","name":"Bash","input":{"command":"echo hi"}}]},"parent_tool_use_id":null}"#,
            r#"{"type":"user","message":{"role":"user","content":[{"tool_use_id":"t1","type":"tool_result","content":"hi","is_error":false}]},"parent_tool_use_id":null}"#,
            r#"{"type":"user","message":{"role":"user","content":[{"tool_use_id":"t2","type":"tool_result","content":[{"type":"text","text":"a"},{"type":"text","text":"b"}],"is_error":true}]}}"#,
        ]);
        assert!(matches!(&e[0], UiEvent::ToolUse { id, name, input } if id == "t1" && name == "Bash" && input["command"] == "echo hi"));
        assert!(matches!(&e[1], UiEvent::ToolResult { id, output, is_error } if id == "t1" && output == "hi" && !*is_error));
        assert!(matches!(&e[2], UiEvent::ToolResult { output, is_error, .. } if output == "a\nb" && *is_error));
    }

    #[test]
    fn subagent_text_skipped_tools_forwarded() {
        let e = run(&[
            r#"{"type":"assistant","message":{"content":[{"type":"text","text":"x"}]},"parent_tool_use_id":"toolu_1"}"#,
            r#"{"type":"assistant","message":{"content":[{"type":"tool_use","id":"s1","name":"Grep","input":{"pattern":"fn"}}]},"parent_tool_use_id":"toolu_1"}"#,
        ]);
        assert_eq!(e.len(), 1);
        assert!(matches!(&e[0], UiEvent::SubTool { parent, name, .. } if parent == "toolu_1" && name == "Grep"));
    }

    #[test]
    fn result_cost_is_delta() {
        let l1 = r#"{"duration_ms":10,"type":"result","total_cost_usd":0.5,"usage":{"input_tokens":2,"cache_read_input_tokens":8,"output_tokens":7}}"#;
        let l2 = r#"{"duration_ms":20,"type":"result","total_cost_usd":0.75,"usage":{"input_tokens":1,"output_tokens":3}}"#;
        let e = run(&[l1, l2]);
        match (&e[0], &e[1]) {
            (UiEvent::TurnDone { cost_usd: Some(c1), input_tokens: i1, output_tokens: o1, duration_ms: d1 }, UiEvent::TurnDone { cost_usd: Some(c2), .. }) => {
                assert!((c1 - 0.5).abs() < 1e-9 && (c2 - 0.25).abs() < 1e-9);
                assert_eq!((*i1, *o1, *d1), (10, 7, 10));
            }
            _ => panic!(),
        }
    }

    #[test]
    fn result_error() {
        let e = run(&[r#"{"type":"result","is_error":true,"result":"kaputt","usage":{}}"#]);
        assert!(matches!(&e[0], UiEvent::Error(m) if m == "kaputt"));
        assert!(matches!(&e[1], UiEvent::TurnDone { .. }));
    }

    #[test]
    fn permission_request_and_response() {
        let e = run(&[r#"{"type":"control_request","request_id":"r1","request":{"subtype":"can_use_tool","tool_name":"Write","input":{"file_path":"x"}}}"#]);
        assert!(matches!(&e[0], UiEvent::PermissionRequest { id, tool, input } if id == "r1" && tool == "Write" && input["file_path"] == "x"));
        let l = permission_response_line("r1", true, &json!({"a":1}));
        let v: Value = serde_json::from_str(&l).unwrap();
        assert_eq!(v["response"]["request_id"], "r1");
        assert_eq!(v["response"]["response"]["behavior"], "allow");
        assert_eq!(v["response"]["response"]["updatedInput"]["a"], 1);
        let d: Value = serde_json::from_str(&permission_response_line("r1", false, &Value::Null)).unwrap();
        assert_eq!(d["response"]["response"]["behavior"], "deny");
    }

    #[test]
    fn permission_reply_extended() {
        let sugg = json!([{"type":"addRules","rules":[{"toolName":"Bash"}],"behavior":"allow","destination":"session"}]);
        let r = PermissionReply { id: "r2".into(), allow: true, remember: true, ..Default::default() };
        let v: Value = serde_json::from_str(&permission_reply_line(&r, &json!({"c":1}), &sugg)).unwrap();
        assert_eq!(v["response"]["response"]["updatedPermissions"][0]["destination"], "session");
        let r = PermissionReply { id: "r2".into(), allow: true, updated_input: Some(json!({"answers":{"q":"a"}})), ..Default::default() };
        let v: Value = serde_json::from_str(&permission_reply_line(&r, &json!({"c":1}), &Value::Null)).unwrap();
        assert_eq!(v["response"]["response"]["updatedInput"]["answers"]["q"], "a");
        assert!(v["response"]["response"].get("updatedPermissions").is_none());
        let r = PermissionReply { id: "r2".into(), allow: false, message: Some("lieber X".into()), ..Default::default() };
        let v: Value = serde_json::from_str(&permission_reply_line(&r, &Value::Null, &Value::Null)).unwrap();
        assert_eq!(v["response"]["response"]["message"], "lieber X");
    }

    #[test]
    fn garbage_ignored() {
        assert!(run(&["", "nicht json", "{kaputt", r#"{"type":"unbekannt"}"#]).is_empty());
    }

    #[test]
    fn rate_limit_event() {
        let e = run(&[r#"{"type":"rate_limit_event","rate_limit_info":{"status":"allowed_warning","resetsAt":1797183906,"rateLimitType":"five_hour","utilization":0.85,"isUsingOverage":false},"session_id":"x"}"#]);
        match &e[0] {
            UiEvent::RateLimit(r) => {
                assert_eq!(r.kind, "five_hour");
                assert_eq!(r.status, "allowed_warning");
                assert_eq!(r.resets_at, Some(1797183906));
                assert!((r.utilization.unwrap() - 0.85).abs() < 1e-6);
            }
            _ => panic!(),
        }
    }

    #[test]
    fn usage_response() {
        let r = json!({"rate_limits":{"five_hour":{"utilization":19,"utilization_precise":18.2,"resets_at":"2026-12-19T18:30:00+00:00","locked_reason":null},"seven_day":{"utilization":23,"resets_at":"2026-12-21T09:00:00+00:00","locked_reason":null},"seven_day_opus":null,"extra_usage":{"is_enabled":false}}});
        let v = parse_usage_response(&r);
        assert_eq!(v.len(), 2);
        assert_eq!(v[0].kind, "five_hour");
        assert!((v[0].utilization.unwrap() - 0.182).abs() < 1e-4);
        assert_eq!(v[0].status, "allowed");
        assert_eq!(v[0].resets_at, crate::store::sessions::parse_iso("2026-12-19T18:30:00Z"));
    }

    #[test]
    fn initialize_response() {
        let r = json!({"models":[{"value":"default","resolvedModel":"claude-opus-5-5","displayName":"Default (recommended)","description":"Opus 5.5","supportedEffortLevels":["low","high"]},{"value":"claude-opus-4-6","displayName":"Opus 4.6","description":"x","overflow":true}],
            "commands":[{"name":"Git","description":"Git chain","argumentHint":""}],"account":{"subscriptionType":"Claude Pro"},"current_permission_mode":"default"});
        let e = parse_initialize(&r);
        match &e[0] {
            UiEvent::Capabilities { models, commands, subscription } => {
                assert_eq!(models.len(), 2);
                assert_eq!(models[0].effort_levels, vec!["low", "high"]);
                assert!(models[1].overflow);
                assert_eq!(commands[0].name, "Git");
                assert_eq!(subscription.as_deref(), Some("Claude Pro"));
            }
            _ => panic!(),
        }
        assert!(matches!(&e[1], UiEvent::ModeChanged(PermissionMode::Default)));
        assert!(matches!(&control_events("set_permission_mode", &json!({"mode":"auto"}))[0], UiEvent::ModeChanged(PermissionMode::Auto)));
        assert!(matches!(&control_events("set_model", &json!({"model":"claude-haiku-5-5"}))[0], UiEvent::ModelChanged(m) if m == "claude-haiku-5-5"));
    }

    #[test]
    fn status_and_compact() {
        let e = run(&[
            r#"{"type":"system","subtype":"status","status":null,"permissionMode":"acceptEdits"}"#,
            r#"{"type":"system","subtype":"compact_boundary","compact_metadata":{"trigger":"manual","pre_tokens":12345}}"#,
        ]);
        assert!(matches!(&e[0], UiEvent::ModeChanged(PermissionMode::AcceptEdits)));
        assert!(matches!(&e[1], UiEvent::Compacted { pre_tokens: 12345 }));
    }

    #[test]
    fn control_line_format() {
        let v: Value = serde_json::from_str(&control_request_line("kt_1", "set_model", json!({"model":"haiku"}))).unwrap();
        assert_eq!(v["type"], "control_request");
        assert_eq!(v["request"]["subtype"], "set_model");
        assert_eq!(v["request"]["model"], "haiku");
        let img: Value = serde_json::from_str(&user_message_images_line("sieh", &[("image/png".into(), "AAA".into())])).unwrap();
        assert_eq!(img["message"]["content"][0]["source"]["media_type"], "image/png");
        assert_eq!(img["message"]["content"][1]["text"], "sieh");
    }

    #[test]
    fn user_line_and_args() {
        let l = user_message_line("a \"b\"\nc");
        assert!(l.ends_with('\n') && l.matches('\n').count() == 1);
        let v: Value = serde_json::from_str(&l).unwrap();
        assert_eq!(v["message"]["content"], "a \"b\"\nc");
        let mut cfg = SessionConfig::new(BackendKind::Cli, "opus".into(), ".".into(), PermissionMode::Plan);
        cfg.system_prompt_append = Some("x".into());
        cfg.effort = Some("high".into());
        cfg.disallowed_tools = vec!["Write".into(), "Edit".into()];
        let a = build_args(&cfg, Some("sid"));
        assert!(a.windows(2).any(|w| w == ["--resume", "sid"]));
        assert!(!a.iter().any(|x| x == "--fork-session"));
        let mut c2 = cfg.clone();
        c2.resume_at = Some("u1".into());
        let a2 = build_args(&c2, Some("sid"));
        assert!(a2.windows(2).any(|w| w == ["--resume-session-at", "u1"]));
        assert!(a2.iter().any(|x| x == "--fork-session"));
        // ohne resume kein resume-session-at
        assert!(!build_args(&c2, None).iter().any(|x| x == "--resume-session-at"));
        assert!(a.windows(2).any(|w| w == ["--permission-mode", "plan"]));
        assert!(a.windows(2).any(|w| w == ["--append-system-prompt", "x"]));
        assert!(a.windows(2).any(|w| w == ["--effort", "high"]));
        assert!(a.windows(2).any(|w| w == ["--disallowedTools", "Write,Edit"]));
        cfg.model = "default".into();
        assert!(!build_args(&cfg, None).iter().any(|x| x == "--model"));
    }
}

// change 001 - CLI-Backend: spawn, Actor-Loop, stream-json Parser, Permission-Protokoll, Tests
// change 002 - Test an chat_only angepasst
// change 003 - Control-Protokoll: initialize, interrupt ohne Prozess-Kill, set_model, set_permission_mode, set_max_thinking_tokens, get_usage - rate_limit_event, Kontext aus message_start, Subagent-Tools, compact_boundary, Roh-Log KATANA_LOG_RAW, erweiterte Permission-Antworten, Bilder, Effort und disallowedTools, CLI-Pfad aus den Einstellungen
// change 004 - MessageUuid aus assistant- und user-Zeilen, --resume-session-at mit --fork-session fuer Nachricht bearbeiten
// change 005 - Aufraeumen: Testhilfe nur in Tests
// change 006 - ask_once: einmalige Haiku-Anfrage ohne Werkzeuge und ohne gespeicherte Session
// change 007 - query_usage_once: Abo-Limits ohne offene Session über kurzlebige CLI abfragen - nur initialize und get_usage, Timeout 30 s
// change 008 - Limit- und Titel-Abfrage im schlanken Modus: restricted, ohne Slash-Befehle
// change 009 - Claude CLI im Job-Objekt: endet mit der App samt MCP-Servern
