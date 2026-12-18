//! CLI-Backend: startet `claude -p --input-format stream-json --output-format stream-json`
//! als Subprozess und uebersetzt dessen JSON-Zeilen in `UiEvent`s.
//!
//! Architektur: ein Actor-Task (select! ueber Kommandos der UI und Zeilen des Readers) plus
//! ein Reader-Task (zeilenweise stdout, ein `String` pro Zeile wird weitergereicht, nicht kopiert)
//! und ein winziger stderr-Drainer (nur die letzten ~4 KB).
//!
//! Permissions: die CLI unterstuetzt `--permission-prompt-tool stdio`. Dann schickt sie
//! `{"type":"control_request","request_id":..,"request":{"subtype":"can_use_tool","tool_name":..,"input":..}}`
//! auf stdout und erwartet `{"type":"control_response","response":{"subtype":"success","request_id":..,
//! "response":{"behavior":"allow","updatedInput":<input>}}}` (bzw. `"behavior":"deny","message":..`) auf stdin.
//! Das wird auf `UiEvent::PermissionRequest` / `BackendCmd::PermissionAnswer` abgebildet.
//! Fallback: Fragt die CLI nie nach (z.B. wegen Allow-Regeln in den Settings oder Bypass-Modus),
//! entstehen schlicht keine PermissionRequests; unbekannte control_requests werden mit "error" beantwortet,
//! damit die CLI nicht haengt.
//!
//! Interrupt: Prozess wird gekillt; beim naechsten UserMessage wird lazy mit `--resume <session_id>`
//! neu gestartet. Die UI bekommt dabei ein `TurnDone` (Kosten 0), damit sie den "busy"-Zustand verlaesst.
use crate::core::*;
use serde_json::Value;
use std::collections::HashMap;
use std::process::Stdio;
use std::sync::{Arc, Mutex};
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

/// Tool-Result-Inhalt (String oder Array von {type:text,text}) zu String.
fn tool_result_text(c: &Value) -> String {
    match c {
        Value::String(t) => t.clone(),
        Value::Array(a) => {
            let mut out = String::new();
            for b in a {
                if let Some(t) = b.get("text").and_then(|t| t.as_str()) {
                    if !out.is_empty() {
                        out.push('\n');
                    }
                    out.push_str(t);
                } else if b.get("type").and_then(|t| t.as_str()) == Some("image") {
                    if !out.is_empty() {
                        out.push('\n');
                    }
                    out.push_str("[Bild]");
                }
            }
            out
        }
        Value::Null => String::new(),
        other => other.to_string(),
    }
}

/// Parst eine stdout-Zeile der CLI und haengt die resultierenden Events an `out`.
/// Reine Funktion (ausser `st`) -> gut testbar.
pub fn parse_line(line: &str, st: &mut ParseState, out: &mut Vec<UiEvent>) {
    let line = line.trim();
    if line.is_empty() || !line.starts_with('{') {
        return;
    }
    let v: Value = match serde_json::from_str(line) {
        Ok(v) => v,
        Err(_) => return,
    };
    let ty = s(&v["type"]);
    // Subagent-Nachrichten (parent_tool_use_id gesetzt) nicht in den Hauptverlauf mischen.
    let is_sub = !v["parent_tool_use_id"].is_null() && v.get("parent_tool_use_id").is_some();
    match ty {
        "system" => {
            if s(&v["subtype"]) == "init" {
                let strs = |k: &str| -> Vec<String> {
                    v[k].as_array()
                        .map(|a| a.iter().filter_map(|x| x.as_str().map(String::from)).collect())
                        .unwrap_or_default()
                };
                out.push(UiEvent::SessionInit {
                    session_id: s(&v["session_id"]).to_string(),
                    model: s(&v["model"]).to_string(),
                    tools: strs("tools"),
                    slash_commands: strs("slash_commands"),
                });
            }
        }
        "stream_event" => {
            if is_sub {
                return;
            }
            let ev = &v["event"];
            match s(&ev["type"]) {
                "message_start" => {
                    st.streamed_text = false;
                    st.streamed_thinking = false;
                }
                "content_block_delta" => {
                    let d = &ev["delta"];
                    match s(&d["type"]) {
                        "text_delta" => {
                            let t = s(&d["text"]);
                            if !t.is_empty() {
                                st.streamed_text = true;
                                out.push(UiEvent::TextDelta(t.to_string()));
                            }
                        }
                        "thinking_delta" => {
                            let t = s(&d["thinking"]);
                            if !t.is_empty() {
                                st.streamed_thinking = true;
                                out.push(UiEvent::ThinkingDelta(t.to_string()));
                            }
                        }
                        _ => {}
                    }
                }
                _ => {}
            }
        }
        "assistant" => {
            if is_sub {
                return;
            }
            if let Some(blocks) = v["message"]["content"].as_array() {
                for b in blocks {
                    match s(&b["type"]) {
                        "tool_use" => out.push(UiEvent::ToolUse {
                            id: s(&b["id"]).to_string(),
                            name: s(&b["name"]).to_string(),
                            input: b["input"].clone(),
                        }),
                        // Fallback, falls ohne --include-partial-messages / ohne Deltas geliefert.
                        "text" if !st.streamed_text => {
                            let t = s(&b["text"]);
                            if !t.is_empty() {
                                out.push(UiEvent::TextDelta(t.to_string()));
                            }
                        }
                        "thinking" if !st.streamed_thinking => {
                            let t = s(&b["thinking"]);
                            if !t.is_empty() {
                                out.push(UiEvent::ThinkingDelta(t.to_string()));
                            }
                        }
                        _ => {}
                    }
                }
            }
        }
        "user" => {
            if is_sub {
                return;
            }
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
            let n = |k: &str| u[k].as_u64().unwrap_or(0);
            let input = n("input_tokens") + n("cache_creation_input_tokens") + n("cache_read_input_tokens");
            let total = v["total_cost_usd"].as_f64();
            let cost = total.map(|t| {
                let d = (t - st.last_total_cost).max(0.0);
                st.last_total_cost = t.max(st.last_total_cost);
                d
            });
            if v["is_error"].as_bool().unwrap_or(false) {
                let msg = v["result"].as_str().filter(|m| !m.is_empty()).map(String::from).unwrap_or_else(|| {
                    format!("CLI-Fehler: {}", s(&v["subtype"]))
                });
                out.push(UiEvent::Error(msg));
            }
            out.push(UiEvent::TurnDone {
                cost_usd: cost,
                input_tokens: input,
                output_tokens: n("output_tokens"),
                duration_ms: v["duration_ms"].as_u64().or_else(|| v["duration_api_ms"].as_u64()).unwrap_or(0),
            });
        }
        "control_request" => {
            let r = &v["request"];
            if s(&r["subtype"]) == "can_use_tool" {
                out.push(UiEvent::PermissionRequest {
                    id: s(&v["request_id"]).to_string(),
                    tool: s(&r["tool_name"]).to_string(),
                    input: r["input"].clone(),
                });
            }
        }
        _ => {}
    }
}

/// JSON-Zeile fuer eine User-Nachricht.
pub fn user_message_line(text: &str) -> String {
    let mut l = serde_json::json!({"type":"user","message":{"role":"user","content":text}}).to_string();
    l.push('\n');
    l
}

/// JSON-Zeile fuer die Antwort auf eine Permission-Anfrage.
pub fn permission_response_line(request_id: &str, allow: bool, input: &Value) -> String {
    let resp = if allow {
        serde_json::json!({"behavior":"allow","updatedInput":input})
    } else {
        serde_json::json!({"behavior":"deny","message":"Vom Benutzer abgelehnt"})
    };
    let mut l = serde_json::json!({
        "type":"control_response",
        "response":{"subtype":"success","request_id":request_id,"response":resp}
    })
    .to_string();
    l.push('\n');
    l
}

fn error_response_line(request_id: &str, msg: &str) -> String {
    let mut l = serde_json::json!({
        "type":"control_response",
        "response":{"subtype":"error","request_id":request_id,"error":msg}
    })
    .to_string();
    l.push('\n');
    l
}

fn mode_str(m: &PermissionMode) -> &'static str {
    match m {
        PermissionMode::Default => "default",
        PermissionMode::AcceptEdits => "acceptEdits",
        PermissionMode::Plan => "plan",
        PermissionMode::BypassPermissions => "bypassPermissions",
    }
}

/// Kommandozeilenargumente (ohne Programmname).
pub fn build_args(cfg: &SessionConfig, resume: Option<&str>) -> Vec<String> {
    let mut a: Vec<String> = [
        "-p",
        "--input-format",
        "stream-json",
        "--output-format",
        "stream-json",
        "--verbose",
        "--include-partial-messages",
        "--permission-prompt-tool",
        "stdio",
        "--permission-mode",
        mode_str(&cfg.permission_mode),
    ]
    .iter()
    .map(|x| x.to_string())
    .collect();
    if cfg.permission_mode == PermissionMode::BypassPermissions {
        a.push("--allow-dangerously-skip-permissions".into());
    }
    if !cfg.model.trim().is_empty() {
        a.push("--model".into());
        a.push(cfg.model.clone());
    }
    if let Some(id) = resume {
        a.push("--resume".into());
        a.push(id.to_string());
    }
    if let Some(p) = cfg.system_prompt_append.as_ref().filter(|p| !p.trim().is_empty()) {
        a.push("--append-system-prompt".into());
        a.push(p.clone());
    }
    a
}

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

fn start(cfg: &SessionConfig, resume: Option<&str>, gen_id: u64, tx: mpsc::Sender<Msg>) -> std::io::Result<Proc> {
    let mut cmd = Command::new("claude");
    cmd.args(build_args(cfg, resume))
        .current_dir(&cfg.cwd)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);
    #[cfg(windows)]
    cmd.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    let mut child = cmd.spawn()?;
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
                    if tx.send(Msg::Line(gen_id, line)).await.is_err() {
                        return;
                    }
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
            if n == 0 {
                break;
            }
            let mut t = tail2.lock().unwrap();
            t.push_str(&String::from_utf8_lossy(&buf[..n]));
            if t.len() > 4096 {
                let mut cut = t.len() - 4096;
                while !t.is_char_boundary(cut) {
                    cut += 1;
                }
                t.drain(..cut);
            }
        }
    });
    Ok(Proc { gen_id, child, stdin, stderr_tail: tail })
}

pub fn spawn(cfg: SessionConfig, ui_tx: EventTx, repaint: RepaintFn, rt: &tokio::runtime::Handle) -> BackendHandle {
    let (cmd_tx, mut cmd_rx) = mpsc::unbounded_channel::<BackendCmd>();
    rt.spawn(async move {
        let emit = |ev: UiEvent| {
            let _ = ui_tx.send(ev);
            repaint();
        };
        let (line_tx, mut line_rx) = mpsc::channel::<Msg>(256);
        let mut gen_id = 0u64;
        let mut session_id: Option<String> = cfg.resume_id.clone();
        let mut proc: Option<Proc> = None;
        let mut pending_perm: HashMap<String, Value> = HashMap::new();
        let mut st = ParseState::default();
        let mut evs: Vec<UiEvent> = Vec::new();
        let mut turn_active = false;

        macro_rules! launch {
            () => {{
                gen_id += 1;
                st = ParseState::default();
                match start(&cfg, session_id.as_deref(), gen_id, line_tx.clone()) {
                    Ok(p) => {
                        proc = Some(p);
                        true
                    }
                    Err(e) => {
                        let hint = if e.kind() == std::io::ErrorKind::NotFound {
                            " (ist `claude` im PATH?)"
                        } else {
                            ""
                        };
                        emit(UiEvent::Error(format!("claude konnte nicht gestartet werden: {e}{hint}")));
                        false
                    }
                }
            }};
        }

        // Eager start, damit SessionInit/Slash-Commands frueh da sind.
        launch!();

        loop {
            tokio::select! {
                cmd = cmd_rx.recv() => {
                    let Some(cmd) = cmd else { break };
                    match cmd {
                        BackendCmd::UserMessage(text) => {
                            if proc.is_none() && !launch!() {
                                emit(UiEvent::TurnDone { cost_usd: None, input_tokens: 0, output_tokens: 0, duration_ms: 0 });
                                continue;
                            }
                            let p = proc.as_mut().unwrap();
                            turn_active = true;
                            if p.stdin.write_all(user_message_line(&text).as_bytes()).await.is_err()
                                || p.stdin.flush().await.is_err()
                            {
                                turn_active = false;
                                emit(UiEvent::Error("Schreiben an claude fehlgeschlagen (Prozess beendet?)".into()));
                                proc = None; // naechste Nachricht startet neu mit --resume
                                emit(UiEvent::TurnDone { cost_usd: None, input_tokens: 0, output_tokens: 0, duration_ms: 0 });
                            }
                        }
                        BackendCmd::PermissionAnswer { id, allow } => {
                            if let Some(p) = proc.as_mut() {
                                let input = pending_perm.remove(&id).unwrap_or(Value::Null);
                                let _ = p.stdin.write_all(permission_response_line(&id, allow, &input).as_bytes()).await;
                                let _ = p.stdin.flush().await;
                            }
                        }
                        BackendCmd::Interrupt => {
                            if let Some(mut p) = proc.take() {
                                let _ = p.child.start_kill();
                                let _ = p.child.wait().await;
                                pending_perm.clear();
                                // Stale Zeilen des alten Prozesses werden ueber gen_id verworfen.
                                if turn_active {
                                    turn_active = false;
                                    emit(UiEvent::TurnDone { cost_usd: None, input_tokens: 0, output_tokens: 0, duration_ms: 0 });
                                }
                            }
                        }
                        BackendCmd::Shutdown => break,
                    }
                }
                msg = line_rx.recv() => {
                    let Some(msg) = msg else { break };
                    match msg {
                        Msg::Line(g, line) => {
                            if g != gen_id { continue; }
                            evs.clear();
                            parse_line(&line, &mut st, &mut evs);
                            for ev in evs.drain(..) {
                                match &ev {
                                    UiEvent::SessionInit { session_id: sid, .. } if !sid.is_empty() => {
                                        session_id = Some(sid.clone());
                                    }
                                    UiEvent::PermissionRequest { id, input, .. } => {
                                        pending_perm.insert(id.clone(), input.clone());
                                    }
                                    UiEvent::TurnDone { .. } => turn_active = false,
                                    _ => {}
                                }
                                emit(ev);
                            }
                            // Unbekannte control_requests beantworten, sonst wartet die CLI evtl. endlos.
                            if line.contains("\"control_request\"") && !line.contains("\"can_use_tool\"") {
                                if let (Some(p), Ok(v)) = (proc.as_mut(), serde_json::from_str::<Value>(&line)) {
                                    let _ = p.stdin.write_all(error_response_line(s(&v["request_id"]), "nicht unterstuetzt").as_bytes()).await;
                                    let _ = p.stdin.flush().await;
                                }
                            }
                        }
                        Msg::Eof(g) => {
                            if g != gen_id { continue; }
                            if let Some(mut p) = proc.take() {
                                let status = p.child.wait().await.ok();
                                let tail = p.stderr_tail.lock().unwrap().trim().to_string();
                                let failed = status.map(|s| !s.success()).unwrap_or(true);
                                if failed || !tail.is_empty() && turn_active {
                                    emit(UiEvent::Error(if tail.is_empty() {
                                        format!("claude beendet ({})", status.map(|s| s.to_string()).unwrap_or_default())
                                    } else {
                                        tail
                                    }));
                                }
                            }
                            pending_perm.clear();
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
        let _ = p_unused();
        emit(UiEvent::Closed);
    });
    BackendHandle { cmd_tx }
}

#[inline]
fn p_unused() {}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(lines: &[&str]) -> Vec<UiEvent> {
        let mut st = ParseState::default();
        let mut out = Vec::new();
        for l in lines {
            parse_line(l, &mut st, &mut out);
        }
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
    fn subagent_messages_skipped() {
        let e = run(&[r#"{"type":"assistant","message":{"content":[{"type":"text","text":"x"}]},"parent_tool_use_id":"toolu_1"}"#]);
        assert!(e.is_empty());
    }

    #[test]
    fn result_cost_is_delta() {
        let l1 = r#"{"duration_ms":10,"type":"result","total_cost_usd":0.5,"usage":{"input_tokens":2,"cache_read_input_tokens":8,"output_tokens":7}}"#;
        let l2 = r#"{"duration_ms":20,"type":"result","total_cost_usd":0.75,"usage":{"input_tokens":1,"output_tokens":3}}"#;
        let e = run(&[l1, l2]);
        match (&e[0], &e[1]) {
            (
                UiEvent::TurnDone { cost_usd: Some(c1), input_tokens: i1, output_tokens: o1, duration_ms: d1 },
                UiEvent::TurnDone { cost_usd: Some(c2), .. },
            ) => {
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
        let l = permission_response_line("r1", true, &serde_json::json!({"a":1}));
        let v: Value = serde_json::from_str(&l).unwrap();
        assert_eq!(v["response"]["request_id"], "r1");
        assert_eq!(v["response"]["response"]["behavior"], "allow");
        assert_eq!(v["response"]["response"]["updatedInput"]["a"], 1);
        let d: Value = serde_json::from_str(&permission_response_line("r1", false, &Value::Null)).unwrap();
        assert_eq!(d["response"]["response"]["behavior"], "deny");
    }

    #[test]
    fn garbage_ignored() {
        assert!(run(&["", "nicht json", "{kaputt", r#"{"type":"rate_limit_event"}"#]).is_empty());
    }

    #[test]
    fn user_line_and_args() {
        let l = user_message_line("a \"b\"\nc");
        assert!(l.ends_with('\n') && l.matches('\n').count() == 1);
        let v: Value = serde_json::from_str(&l).unwrap();
        assert_eq!(v["message"]["content"], "a \"b\"\nc");
        let cfg = SessionConfig {
            backend: BackendKind::Cli,
            model: "opus".into(),
            cwd: ".".into(),
            permission_mode: PermissionMode::Plan,
            system_prompt_append: Some("x".into()),
            resume_id: None,
            chat_only: false,
        };
        let a = build_args(&cfg, Some("sid"));
        assert!(a.windows(2).any(|w| w == ["--resume", "sid"]));
        assert!(a.windows(2).any(|w| w == ["--permission-mode", "plan"]));
        assert!(a.windows(2).any(|w| w == ["--append-system-prompt", "x"]));
    }
}

// change 001 - CLI-Backend: spawn, Actor-Loop, stream-json Parser, Permission-Protokoll, Tests
// change 002 - Test an chat_only angepasst
