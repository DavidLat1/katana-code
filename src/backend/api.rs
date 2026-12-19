//! Direkter Agent-Loop gegen die Anthropic Messages API (Streaming per SSE, eigene Tools).
use crate::backend::openai;
use crate::backend::tools::{self, Decision, ToolCtx};
use crate::core::*;
use futures_util::StreamExt;
use serde_json::{Value, json};
use std::collections::{HashMap, VecDeque};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tokio::sync::{mpsc, oneshot};

const API_URL: &str = "https://api.anthropic.com/v1/messages";
const API_VERSION: &str = "2023-06-01";
const MAX_TOKENS: u64 = 32_000;
const MAX_RETRIES: u32 = 6;

// ---------- SSE ----------

#[derive(Debug, Clone, PartialEq)]
pub struct SseEvent { pub event: String, pub data: String }

#[derive(Default)]
pub struct SseParser { buf: Vec<u8>, event: String, data: Vec<String> }

impl SseParser {
    pub fn feed(&mut self, bytes: &[u8]) -> Vec<SseEvent> {
        self.buf.extend_from_slice(bytes);
        let mut out = vec![];
        while let Some(pos) = self.buf.iter().position(|&b| b == b'\n') {
            let line: Vec<u8> = self.buf.drain(..=pos).collect();
            let mut l = String::from_utf8_lossy(&line[..line.len() - 1]).into_owned();
            if l.ends_with('\r') { l.pop(); }
            if l.is_empty() {
                if !self.data.is_empty() || !self.event.is_empty() {
                    out.push(SseEvent { event: std::mem::take(&mut self.event), data: self.data.join("\n") });
                    self.data.clear();
                }
                continue;
            }
            if l.starts_with(':') { continue; }
            let (field, value) = match l.split_once(':') {
                Some((f, v)) => (f, v.strip_prefix(' ').unwrap_or(v)),
                None => (l.as_str(), ""),
            };
            match field {
                "event" => self.event = value.to_string(),
                "data" => self.data.push(value.to_string()),
                _ => {}
            }
        }
        out
    }
}

#[derive(Default, Clone, Copy, Debug, PartialEq)]
pub struct Usage { pub input: u64, pub output: u64, pub cache_read: u64, pub cache_write: u64 }

#[derive(Default)]
pub struct StreamAcc {
    blocks: Vec<Value>,
    json_bufs: Vec<String>,
    pub stop_reason: Option<String>,
    pub usage: Usage,
    /// Kosten laut Anbieter (sonst aus der Anthropic-Preisliste).
    pub cost: Option<f64>,
}

impl StreamAcc {
    fn from_parts(blocks: Vec<Value>, stop: String, usage: Usage, cost: Option<f64>) -> StreamAcc {
        let n = blocks.len();
        StreamAcc { blocks, json_bufs: vec![String::new(); n], stop_reason: Some(stop), usage, cost }
    }

    fn ensure(&mut self, idx: usize) {
        while self.blocks.len() <= idx { self.blocks.push(Value::Null); self.json_bufs.push(String::new()); }
    }

    fn set_usage(&mut self, u: &Value) {
        if let Some(n) = u["input_tokens"].as_u64() { self.usage.input = n; }
        if let Some(n) = u["output_tokens"].as_u64() { self.usage.output = n; }
        if let Some(n) = u["cache_read_input_tokens"].as_u64() { self.usage.cache_read = n; }
        if let Some(n) = u["cache_creation_input_tokens"].as_u64() { self.usage.cache_write = n; }
    }

    pub fn handle(&mut self, ev: &SseEvent, emit: &mut dyn FnMut(UiEvent)) -> Result<(), String> {
        let v: Value = serde_json::from_str(&ev.data).map_err(|e| format!("SSE-JSON ungueltig: {e}"))?;
        let ty = v["type"].as_str().unwrap_or(&ev.event).to_string();
        let idx = v["index"].as_u64().unwrap_or(0) as usize;
        match ty.as_str() {
            "message_start" => self.set_usage(&v["message"]["usage"]),
            "content_block_start" => {
                self.ensure(idx);
                let mut b = v["content_block"].clone();
                match b["type"].as_str() {
                    Some("text") => b["text"] = json!(""),
                    Some("thinking") => { b["thinking"] = json!(""); if b.get("signature").is_none() { b["signature"] = json!(""); } }
                    Some("tool_use") => b["input"] = json!({}),
                    _ => {}
                }
                self.blocks[idx] = b;
            }
            "content_block_delta" => {
                self.ensure(idx);
                let d = &v["delta"];
                match d["type"].as_str() {
                    Some("text_delta") => {
                        let t = d["text"].as_str().unwrap_or("");
                        append(&mut self.blocks[idx], "text", t);
                        emit(UiEvent::TextDelta(t.to_string()));
                    }
                    Some("thinking_delta") => {
                        let t = d["thinking"].as_str().unwrap_or("");
                        append(&mut self.blocks[idx], "thinking", t);
                        emit(UiEvent::ThinkingDelta(t.to_string()));
                    }
                    Some("signature_delta") => append(&mut self.blocks[idx], "signature", d["signature"].as_str().unwrap_or("")),
                    Some("input_json_delta") => self.json_bufs[idx].push_str(d["partial_json"].as_str().unwrap_or("")),
                    _ => {}
                }
            }
            "content_block_stop" => {
                self.ensure(idx);
                if self.blocks[idx]["type"] == "tool_use" {
                    let buf = std::mem::take(&mut self.json_bufs[idx]);
                    self.blocks[idx]["input"] = if buf.trim().is_empty() { json!({}) } else {
                        serde_json::from_str(&buf).map_err(|e| format!("Tool-Input ungueltig: {e}"))?
                    };
                }
            }
            "message_delta" => {
                if let Some(s) = v["delta"]["stop_reason"].as_str() { self.stop_reason = Some(s.to_string()); }
                self.set_usage(&v["usage"]);
            }
            "error" => return Err(v["error"]["message"].as_str().unwrap_or("Stream-Fehler").to_string()),
            _ => {}
        }
        Ok(())
    }

    /// Fertige Content-Bloecke (ohne leere Text-Bloecke, die die API ablehnt).
    pub fn into_content(self) -> Vec<Value> {
        self.blocks.into_iter()
            .filter(|b| !b.is_null() && !(b["type"] == "text" && b["text"].as_str().unwrap_or("").is_empty()))
            .collect()
    }
}

fn append(block: &mut Value, key: &str, add: &str) {
    let cur = block[key].as_str().unwrap_or("").to_string();
    block[key] = Value::String(cur + add);
}

// ---------- Modelle / Kosten ----------

pub fn resolve_model(m: &str) -> String {
    match m.trim().to_lowercase().as_str() {
        "" | "opus" => "claude-opus-5-5".into(),
        "sonnet" => "claude-sonnet-5-5".into(),
        "haiku" => "claude-haiku-5-5".into(),
        "fable" => "claude-fable-5-2".into(),
        _ => m.trim().to_string(),
    }
}

/// (input, output, cache_read) in USD pro 1M Tokens; Cache-Write = 1.25x input.
fn prices(model: &str) -> (f64, f64, f64) {
    match model {
        m if m.contains("fable-5-2") || m.contains("mythos-5-2") => (8.0, 40.0, 0.2),
        m if m.contains("fable") || m.contains("mythos") => (10.0, 50.0, 1.0),
        m if m.contains("opus-5-5") => (4.0, 20.0, 0.2),
        m if m.contains("opus") => (5.0, 25.0, 0.5),
        m if m.contains("sonnet-5-5") => (2.0, 10.0, 0.1),
        m if m.contains("sonnet-5") => (2.0, 10.0, 0.2),
        m if m.contains("sonnet") => (3.0, 15.0, 0.3),
        m if m.contains("haiku-5") => (0.1, 0.5, 0.01),
        _ => (1.0, 5.0, 0.1),
    }
}

pub fn cost_usd(model: &str, u: &Usage) -> f64 {
    let (i, o, r) = prices(model);
    (u.input as f64 * i + u.output as f64 * o + u.cache_read as f64 * r + u.cache_write as f64 * i * 1.25) / 1_000_000.0
}

fn thinking_param(model: &str) -> Option<Value> {
    if model.contains("haiku-4") || model.contains("-3-") || model.contains("claude-3") { return None; }
    Some(json!({"type":"adaptive","display":"summarized"}))
}

// ---------- Session ----------

struct Ctx {
    client: reqwest::Client,
    api_key: String,
    /// Modell und Modus sind zur Laufzeit wechselbar (ohne den Verlauf zu verlieren).
    model: Mutex<String>,
    cfg: Mutex<SessionConfig>,
    ui_tx: EventTx,
    repaint: RepaintFn,
    perms: Mutex<HashMap<String, oneshot::Sender<(bool, Option<String>)>>>,
    /// Tool je offener Rueckfrage (fuer "nicht mehr fragen").
    perm_tools: Mutex<HashMap<String, String>>,
    /// Tools, die fuer diese Session ohne Rueckfrage erlaubt wurden.
    session_allow: Mutex<std::collections::HashSet<String>>,
    tctx: Mutex<ToolCtx>,
    /// Gesetzt: OpenAI-kompatibler Anbieter statt Anthropic.
    wire: Option<openai::Wire>,
    /// Das Modell kann keine Werkzeuge: als reiner Chat weiter.
    no_tools: std::sync::atomic::AtomicBool,
}

impl Ctx {
    fn send(&self, ev: UiEvent) { let _ = self.ui_tx.send(ev); (self.repaint)(); }
    fn model(&self) -> String { self.model.lock().unwrap().clone() }
    fn mode(&self) -> PermissionMode { self.cfg.lock().unwrap().permission_mode.clone() }
    fn set_mode(&self, m: PermissionMode) {
        self.cfg.lock().unwrap().permission_mode = m.clone();
        self.tctx.lock().unwrap().restrict = m != PermissionMode::BypassPermissions;
    }
}

/// Header `anthropic-ratelimit-*` -> RateLimitInfo (Anfragen und Tokens).
pub fn rate_limits_from_headers(h: &reqwest::header::HeaderMap) -> Vec<RateLimitInfo> {
    let get = |k: &str| h.get(k).and_then(|v| v.to_str().ok()).map(String::from);
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
    let mut out = vec![];
    for (kind, key) in [("api_requests", "requests"), ("api_tokens", "tokens")] {
        let lim = get(&format!("anthropic-ratelimit-{key}-limit")).and_then(|v| v.parse::<f64>().ok());
        let rem = get(&format!("anthropic-ratelimit-{key}-remaining")).and_then(|v| v.parse::<f64>().ok());
        if let (Some(l), Some(r)) = (lim, rem) {
            if l <= 0.0 { continue; }
            let util = (1.0 - r / l).clamp(0.0, 1.0) as f32;
            out.push(RateLimitInfo {
                kind: kind.into(),
                status: if r <= 0.0 { "rejected".into() } else if util >= 0.8 { "allowed_warning".into() } else { "allowed".into() },
                utilization: Some(util),
                resets_at: get(&format!("anthropic-ratelimit-{key}-reset")).and_then(|v| crate::store::sessions::parse_iso(&v)),
                using_overage: false,
                seen_at: now,
            });
        }
    }
    out
}

#[derive(Default)]
struct Stats { usage: Usage, cost: f64 }

fn build_system(cfg: &SessionConfig) -> String {
    let shell = if cfg!(windows) { "PowerShell (Windows)" } else { "sh" };
    let mut s = format!(
        "Du bist Katana Code, ein interaktiver Coding-Agent im Terminal-Stil. Du hilfst bei Softwareentwicklung im Projektordner und nutzt dafuer die bereitgestellten Tools (Read, Edit, Write, Glob, Grep, Bash, WebFetch, TodoWrite). \
Lies Dateien vor dem Aendern, mache gezielte Aenderungen mit Edit, halte Antworten knapp und praezise. Fuer mehrstufige Aufgaben pflege eine Todo-Liste.\n\n\
Umgebung:\n- Arbeitsverzeichnis: {}\n- Plattform: {}\n- Bash-Tool fuehrt aus mit: {}\n- Berechtigungsmodus: {:?}",
        cfg.cwd.display(), std::env::consts::OS, shell, cfg.permission_mode);
    if cfg.permission_mode == PermissionMode::Plan {
        s.push_str("\n\nPlan-Modus: Du darfst nur lesen und suchen. Erstelle einen Plan, aendere nichts.");
    }
    if let Some(a) = &cfg.system_prompt_append { if !a.trim().is_empty() { s.push_str("\n\n"); s.push_str(a); } }
    s
}

pub fn spawn(cfg: SessionConfig, api_key: String, ui_tx: EventTx, repaint: RepaintFn, rt: &tokio::runtime::Handle) -> BackendHandle {
    spawn_inner(cfg, api_key, None, ui_tx, repaint, rt)
}

/// Agent-Loop gegen einen OpenAI-kompatiblen Anbieter.
pub fn spawn_openai(cfg: SessionConfig, wire: openai::Wire, ui_tx: EventTx, repaint: RepaintFn, rt: &tokio::runtime::Handle) -> BackendHandle {
    spawn_inner(cfg, String::new(), Some(wire), ui_tx, repaint, rt)
}

fn spawn_inner(cfg: SessionConfig, api_key: String, wire: Option<openai::Wire>, ui_tx: EventTx, repaint: RepaintFn, rt: &tokio::runtime::Handle) -> BackendHandle {
    let (cmd_tx, cmd_rx) = mpsc::unbounded_channel();
    let model = if wire.is_some() { cfg.model.trim().to_string() } else { resolve_model(&cfg.model) };
    let client = reqwest::Client::builder()
        .connect_timeout(Duration::from_secs(20))
        .user_agent("katana-code")
        .build()
        .expect("reqwest client");
    let ctx = Arc::new(Ctx {
        client, api_key, model: Mutex::new(model),
        tctx: Mutex::new(ToolCtx { cwd: cfg.cwd.clone(), restrict: cfg.permission_mode != PermissionMode::BypassPermissions }),
        cfg: Mutex::new(cfg), ui_tx, repaint,
        perms: Mutex::new(HashMap::new()),
        perm_tools: Mutex::new(HashMap::new()),
        session_allow: Mutex::new(Default::default()),
        wire, no_tools: Default::default(),
    });
    rt.spawn(main_loop(ctx, cmd_rx));
    BackendHandle { cmd_tx }
}

enum Outcome { Done(Result<(), String>), Interrupted, Shutdown }

async fn main_loop(ctx: Arc<Ctx>, mut rx: mpsc::UnboundedReceiver<BackendCmd>) {
    ctx.send(UiEvent::SessionInit {
        session_id: uuid::Uuid::new_v4().to_string(),
        model: ctx.model(),
        tools: tools::tool_names(&ctx.mode()),
        slash_commands: vec![],
    });
    let mut history: Vec<Value> = std::mem::take(&mut ctx.cfg.lock().unwrap().seed);
    let mut queue: VecDeque<Value> = VecDeque::new();
    'outer: loop {
        let content = match queue.pop_front() {
            Some(t) => t,
            None => match rx.recv().await {
                Some(BackendCmd::Shutdown) | None => break,
                Some(c) => match handle_cmd(&ctx, c) { Some(t) => t, None => continue },
            },
        };
        // zwei User-Nachrichten hintereinander (z. B. nach einem Fehler) zu einer zusammenfassen
        if history.last().is_some_and(|m| m["role"] == "user") {
            let prev = history.pop().unwrap_or_default();
            let mut parts = as_parts(&prev["content"]);
            parts.extend(as_parts(&content));
            history.push(json!({"role":"user","content":parts}));
        } else {
            history.push(json!({"role":"user","content":content}));
        }
        let base = history.len() - 1;
        let started = Instant::now();
        let mut stats = Stats::default();
        let outcome = {
            let turn = run_turn(&ctx, &mut history, &mut stats);
            tokio::pin!(turn);
            loop {
                tokio::select! {
                    res = &mut turn => break Outcome::Done(res),
                    c = rx.recv() => match c {
                        Some(BackendCmd::Interrupt) => break Outcome::Interrupted,
                        Some(BackendCmd::Shutdown) | None => break Outcome::Shutdown,
                        Some(c) => if let Some(t) = handle_cmd(&ctx, c) { queue.push_back(t) },
                    },
                }
            }
        };
        match outcome {
            Outcome::Done(Err(e)) => ctx.send(UiEvent::Error(e)),
            Outcome::Done(Ok(())) => {}
            Outcome::Interrupted => {
                ctx.perms.lock().unwrap().clear();
                history.truncate(base + 1);
                history.push(json!({"role":"assistant","content":[{"type":"text","text":"[Vom Benutzer unterbrochen]"}]}));
            }
            Outcome::Shutdown => break 'outer,
        }
        ctx.send(UiEvent::TurnDone {
            cost_usd: Some(stats.cost),
            input_tokens: stats.usage.input + stats.usage.cache_read + stats.usage.cache_write,
            output_tokens: stats.usage.output,
            duration_ms: started.elapsed().as_millis() as u64,
        });
    }
    ctx.send(UiEvent::Closed);
}

fn answer(ctx: &Ctx, id: &str, allow: bool, msg: Option<String>) {
    ctx.perm_tools.lock().unwrap().remove(id);
    if let Some(tx) = ctx.perms.lock().unwrap().remove(id) { let _ = tx.send((allow, msg)); }
}

/// Befehle, die keinen Turn starten, sofort ausfuehren. Gibt den Inhalt einer User-Nachricht zurueck.
fn handle_cmd(ctx: &Ctx, c: BackendCmd) -> Option<Value> {
    match c {
        BackendCmd::UserMessage(t) => return Some(json!(t)),
        BackendCmd::UserMessageWithImages { text, images } => {
            let mut v: Vec<Value> = images.iter().map(|(m, d)| json!({"type":"image","source":{"type":"base64","media_type":m,"data":d}})).collect();
            if !text.is_empty() { v.push(json!({"type":"text","text":text})); }
            return Some(Value::Array(v));
        }
        BackendCmd::PermissionAnswer { id, allow } => answer(ctx, &id, allow, None),
        BackendCmd::PermissionReplyCmd(r) => {
            if r.allow && r.remember {
                if let Some(tool) = ctx.perm_tools.lock().unwrap().get(&r.id).cloned() { ctx.session_allow.lock().unwrap().insert(tool); }
            }
            answer(ctx, &r.id, r.allow, r.message)
        }
        BackendCmd::SetModel(m) => {
            let r = if ctx.wire.is_some() { m.trim().to_string() } else { resolve_model(&m) };
            *ctx.model.lock().unwrap() = r.clone();
            ctx.send(UiEvent::ModelChanged(r));
        }
        BackendCmd::SetPermissionMode(m) => { ctx.set_mode(m.clone()); ctx.send(UiEvent::ModeChanged(m)); }
        BackendCmd::SetThinking(_) | BackendCmd::QueryUsage | BackendCmd::Interrupt | BackendCmd::Shutdown => {}
    }
    None
}

async fn run_turn(ctx: &Ctx, history: &mut Vec<Value>, stats: &mut Stats) -> Result<(), String> {
    loop {
        let acc = stream_request(ctx, history).await?;
        stats.usage.input += acc.usage.input;
        stats.usage.output += acc.usage.output;
        stats.usage.cache_read += acc.usage.cache_read;
        stats.usage.cache_write += acc.usage.cache_write;
        stats.cost += acc.cost.unwrap_or_else(|| cost_usd(&ctx.model(), &acc.usage));
        ctx.send(UiEvent::Context(acc.usage.input + acc.usage.cache_read + acc.usage.cache_write));
        let stop = acc.stop_reason.clone().unwrap_or_default();
        let mut content = acc.into_content();
        match stop.as_str() {
            "tool_use" => {}
            "max_tokens" => {
                content.retain(|b| b["type"] != "tool_use");
                if !content.is_empty() { history.push(json!({"role":"assistant","content":content})); }
                return Err("Antwort wegen max_tokens abgeschnitten.".into());
            }
            "refusal" => {
                if !content.is_empty() { history.push(json!({"role":"assistant","content":content})); }
                return Err("Das Modell hat die Anfrage aus Sicherheitsgruenden abgelehnt.".into());
            }
            "pause_turn" => { history.push(json!({"role":"assistant","content":content})); continue; }
            _ => {
                if !content.is_empty() { history.push(json!({"role":"assistant","content":content})); }
                return Ok(());
            }
        }
        // tool_use: Tools ausfuehren
        let uses: Vec<Value> = content.iter().filter(|b| b["type"] == "tool_use").cloned().collect();
        history.push(json!({"role":"assistant","content":content}));
        let mut results = vec![];
        for u in uses {
            let id = u["id"].as_str().unwrap_or("").to_string();
            let name = u["name"].as_str().unwrap_or("").to_string();
            let input = u["input"].clone();
            ctx.send(UiEvent::ToolUse { id: id.clone(), name: name.clone(), input: input.clone() });
            let (text, is_error) = run_tool(ctx, &id, &name, &input).await;
            ctx.send(UiEvent::ToolResult { id: id.clone(), output: text.clone(), is_error });
            results.push(json!({"type":"tool_result","tool_use_id":id,"content":text,"is_error":is_error}));
        }
        history.push(json!({"role":"user","content":results}));
    }
}

async fn run_tool(ctx: &Ctx, id: &str, name: &str, input: &Value) -> (String, bool) {
    // im Plan-Modus sind schreibende Tools nicht angeboten; Sicherheitsnetz auch gegen halluzinierte Namen
    let mode = ctx.mode();
    let allowed_def = tools::definitions(&mode).iter().any(|d| d["name"] == name);
    if !allowed_def { return (format!("Tool {name} is not available in this mode."), true); }
    let pre_allowed = ctx.session_allow.lock().unwrap().contains(name);
    match if pre_allowed { Decision::Allow } else { tools::decision(name, &mode) } {
        Decision::Deny => return ("Not allowed in the current permission mode.".into(), true),
        Decision::Ask => {
            let (tx, rx) = oneshot::channel();
            ctx.perms.lock().unwrap().insert(id.to_string(), tx);
            ctx.perm_tools.lock().unwrap().insert(id.to_string(), name.to_string());
            ctx.send(UiEvent::PermissionRequest { id: id.to_string(), tool: name.to_string(), input: input.clone() });
            let (ok, msg) = rx.await.unwrap_or((false, None));
            if !ok {
                return (match msg { Some(m) if !m.trim().is_empty() => format!("The user denied this action and said: {m}"), _ => "The user denied this action.".into() }, true);
            }
        }
        Decision::Allow => {}
    }
    let tctx = ctx.tctx.lock().unwrap().clone();
    let out = tools::execute(name, input, &tctx).await;
    (out.content, out.is_error)
}

fn with_cache_marker(history: &[Value]) -> Vec<Value> {
    let mut msgs = history.to_vec();
    if let Some(last) = msgs.last_mut() {
        let cc = json!({"type":"ephemeral"});
        if let Some(s) = last["content"].as_str().map(String::from) {
            last["content"] = json!([{"type":"text","text":s,"cache_control":cc}]);
        } else if let Some(arr) = last["content"].as_array_mut() {
            if let Some(b) = arr.last_mut() { b["cache_control"] = cc; }
        }
    }
    msgs
}

async fn stream_request(ctx: &Ctx, history: &[Value]) -> Result<StreamAcc, String> {
    if let Some(w) = &ctx.wire { return stream_openai(ctx, w, history).await; }
    let model = ctx.model();
    let (system, defs) = { let c = ctx.cfg.lock().unwrap(); (build_system(&c), tools::definitions(&c.permission_mode)) };
    let mut body = json!({
        "model": model,
        "max_tokens": MAX_TOKENS,
        "stream": true,
        "system": [{"type":"text","text":system,"cache_control":{"type":"ephemeral"}}],
        "tools": defs,
        "messages": with_cache_marker(history),
    });
    if let Some(t) = thinking_param(&model) { body["thinking"] = t; }

    let mut attempt = 0u32;
    let resp = loop {
        let sent = ctx.client.post(API_URL)
            .header("x-api-key", &ctx.api_key)
            .header("anthropic-version", API_VERSION)
            .json(&body)
            .send().await;
        let retry_after;
        match sent {
            Ok(r) if r.status().is_success() => {
                for l in rate_limits_from_headers(r.headers()) { ctx.send(UiEvent::RateLimit(l)); }
                break r;
            }
            Ok(r) => {
                let status = r.status();
                for l in rate_limits_from_headers(r.headers()) { ctx.send(UiEvent::RateLimit(l)); }
                retry_after = r.headers().get("retry-after").and_then(|v| v.to_str().ok()).and_then(|v| v.parse::<u64>().ok());
                let text = r.text().await.unwrap_or_default();
                let msg = serde_json::from_str::<Value>(&text).ok()
                    .and_then(|v| v["error"]["message"].as_str().map(String::from)).unwrap_or(text);
                let retryable = matches!(status.as_u16(), 429 | 500 | 502 | 503 | 504 | 529);
                if retryable && attempt < MAX_RETRIES {
                    let d = retry_after.unwrap_or_else(|| (1u64 << attempt).min(30)).min(60);
                    ctx.send(UiEvent::Retrying { attempt: attempt + 1, delay_ms: d * 1000, error: format!("{} {msg}", status.as_u16()) });
                }
                if !retryable || attempt >= MAX_RETRIES {
                    let hint = if status.as_u16() == 401 { " (API-Key pruefen)" } else { "" };
                    return Err(format!("API-Fehler {}{hint}: {msg}", status.as_u16()));
                }
            }
            Err(e) => {
                if attempt >= MAX_RETRIES { return Err(format!("Netzwerkfehler: {e}")); }
                retry_after = None;
            }
        }
        let delay = retry_after.unwrap_or_else(|| (1u64 << attempt).min(30)).min(60);
        attempt += 1;
        tokio::time::sleep(Duration::from_secs(delay)).await;
    };

    let mut parser = SseParser::default();
    let mut acc = StreamAcc::default();
    let mut stream = resp.bytes_stream();
    loop {
        let chunk = match tokio::time::timeout(Duration::from_secs(120), stream.next()).await {
            Err(_) => return Err("Zeitueberschreitung: 120 s keine Daten vom Stream.".into()),
            Ok(None) => break,
            Ok(Some(c)) => c.map_err(|e| format!("Stream-Fehler: {e}"))?,
        };
        for ev in parser.feed(&chunk) {
            acc.handle(&ev, &mut |u| ctx.send(u))?;
        }
    }
    if acc.stop_reason.is_none() { return Err("Stream vorzeitig beendet.".into()); }
    Ok(acc)
}

/// Inhalt einer Nachricht als Blockliste (Text wird zu einem Textblock).
fn as_parts(c: &Value) -> Vec<Value> {
    match c {
        Value::String(s) => vec![json!({"type":"text","text":s})],
        Value::Array(a) => a.clone(),
        _ => vec![],
    }
}

/// Session-Blöcke → Verlauf im Anthropic-Format (für den Start mit bestehendem Verlauf, etwa nach einem Anbieterwechsel).
/// Aufeinanderfolgende Nachrichten derselben Rolle werden zusammengefasst; Tool-Aufrufe bleiben mit Ergebnis erhalten.
pub fn history_from_blocks(blocks: &[Block]) -> Vec<Value> {
    let mut out: Vec<Value> = vec![];
    let mut push = |role: &str, part: Value| {
        if let Some(last) = out.last_mut().filter(|m| m["role"] == role) {
            if let Some(a) = last["content"].as_array_mut() { a.push(part); return; }
        }
        out.push(json!({"role":role,"content":[part]}));
    };
    for b in blocks {
        match b {
            Block::User(t) if !t.trim().is_empty() => push("user", json!({"type":"text","text":t})),
            Block::Assistant(t) if !t.trim().is_empty() => push("assistant", json!({"type":"text","text":t})),
            Block::Tool { id, name, input, output, is_error } => {
                push("assistant", json!({"type":"tool_use","id":id,"name":name,"input":input}));
                let text = output.clone().unwrap_or_else(|| "[abgebrochen]".into());
                push("user", json!({"type":"tool_result","tool_use_id":id,"content":text,"is_error":is_error}));
            }
            _ => {}
        }
    }
    // die API erwartet den Anfang mit einer User-Nachricht
    while out.first().is_some_and(|m| m["role"] != "user") { out.remove(0); }
    out
}

async fn stream_openai(ctx: &Ctx, w: &openai::Wire, history: &[Value]) -> Result<StreamAcc, String> {
    use std::sync::atomic::Ordering;
    if w.key.is_some() && !crate::providers::key_allowed(&w.base) {
        return Err(crate::ui::i18n::t(crate::providers::INSECURE_URL.0, crate::providers::INSECURE_URL.1).into());
    }
    let model = ctx.model();
    let (system, defs) = { let c = ctx.cfg.lock().unwrap(); (build_system(&c), tools::definitions(&c.permission_mode)) };
    let mut attempt = 0u32;
    let resp = loop {
        let mut body = json!({
            "model": model,
            "stream": true,
            "stream_options": {"include_usage": true},
            "messages": openai::to_openai_messages(&system, history),
        });
        if !ctx.no_tools.load(Ordering::Relaxed) && !defs.is_empty() { body["tools"] = json!(openai::tools_to_openai(&defs)); }
        if w.provider == "openrouter" { body["usage"] = json!({"include": true}); }
        let mut req = ctx.client.post(format!("{}/chat/completions", w.base)).json(&body);
        if let Some(k) = &w.key { req = req.bearer_auth(k); }
        if w.provider == "openrouter" { req = req.header("X-Title", "Katana Code"); }
        let retry_after;
        match req.send().await {
            Ok(r) if r.status().is_success() => break r,
            Ok(r) => {
                let status = r.status().as_u16();
                retry_after = r.headers().get("retry-after").and_then(|v| v.to_str().ok()).and_then(|v| v.parse::<u64>().ok());
                let text = r.text().await.unwrap_or_default();
                let msg = serde_json::from_str::<Value>(&text).ok()
                    .and_then(|v| v["error"]["message"].as_str().map(String::from).or_else(|| v["error"].as_str().map(String::from)))
                    .unwrap_or(text);
                if status == 400 && body.get("tools").is_some() && openai::tools_unsupported(&msg) {
                    ctx.no_tools.store(true, Ordering::Relaxed);
                    ctx.send(UiEvent::Retrying { attempt: 1, delay_ms: 0, error: crate::ui::i18n::t("Modell kann keine Werkzeuge – weiter als reiner Chat", "Model has no tool support – continuing as plain chat").into() });
                    continue;
                }
                let retryable = matches!(status, 429 | 500 | 502 | 503 | 504);
                if !retryable || attempt >= MAX_RETRIES {
                    return Err(format!("{} {status}{}: {msg}", crate::providers::name(&w.provider), openai::error_hint(status)));
                }
                let d = retry_after.unwrap_or_else(|| (1u64 << attempt).min(30)).min(60);
                ctx.send(UiEvent::Retrying { attempt: attempt + 1, delay_ms: d * 1000, error: format!("{status} {msg}") });
            }
            Err(e) => {
                if e.is_connect() && attempt == 0 && crate::providers::get(&w.provider).is_some_and(|p| p.local) {
                    return Err(format!("{} {}", crate::providers::name(&w.provider), crate::ui::i18n::t("ist nicht erreichbar – läuft der Dienst?", "is not reachable – is it running?")));
                }
                if attempt >= MAX_RETRIES { return Err(format!("Netzwerkfehler: {e}")); }
                retry_after = None;
            }
        }
        let delay = retry_after.unwrap_or_else(|| (1u64 << attempt).min(30)).min(60);
        attempt += 1;
        tokio::time::sleep(Duration::from_secs(delay)).await;
    };
    let mut parser = SseParser::default();
    let mut acc = openai::Acc::default();
    let mut stream = resp.bytes_stream();
    loop {
        let chunk = match tokio::time::timeout(Duration::from_secs(180), stream.next()).await {
            Err(_) => return Err("Zeitueberschreitung: 180 s keine Daten vom Stream.".into()),
            Ok(None) => break,
            Ok(Some(c)) => c.map_err(|e| format!("Stream-Fehler: {e}"))?,
        };
        for ev in parser.feed(&chunk) { acc.handle(&ev.data, &mut |u| ctx.send(u))?; }
        if acc.done { break; }
    }
    if !acc.finished() { return Err("Stream vorzeitig beendet.".into()); }
    let (usage, cost) = (acc.usage, acc.cost.or(Some(0.0)));
    let (content, stop) = acc.into_content()?;
    Ok(StreamAcc::from_parts(content, stop, usage, cost))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Kompletter Agent-Loop gegen einen lokalen Mock-Server: erst ein Tool-Aufruf (Glob), dann Text.
    #[test]
    fn openai_agent_loop_against_mock_server() {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let rt = tokio::runtime::Builder::new_multi_thread().enable_all().build().unwrap();
        let listener = rt.block_on(tokio::net::TcpListener::bind("127.0.0.1:0")).unwrap();
        let port = listener.local_addr().unwrap().port();
        let bodies = Arc::new(Mutex::new(Vec::<String>::new()));
        let seen = bodies.clone();
        rt.spawn(async move {
            for n in 0..2 {
                let (mut sock, _) = listener.accept().await.unwrap();
                let mut buf = vec![0u8; 65536];
                let mut req = Vec::new();
                // Header und Body lesen (Content-Length)
                loop {
                    let k = sock.read(&mut buf).await.unwrap();
                    req.extend_from_slice(&buf[..k]);
                    let txt = String::from_utf8_lossy(&req).to_string();
                    if let Some(h) = txt.find("\r\n\r\n") {
                        let len = txt[..h].lines().find_map(|l| l.to_ascii_lowercase().strip_prefix("content-length:").map(|v| v.trim().parse::<usize>().unwrap())).unwrap_or(0);
                        if req.len() >= h + 4 + len { seen.lock().unwrap().push(txt[h + 4..].to_string()); break; }
                    }
                }
                let events: Vec<&str> = if n == 0 { vec![
                    r#"{"choices":[{"delta":{"content":"Ich suche."}}]}"#,
                    r#"{"choices":[{"delta":{"tool_calls":[{"index":0,"id":"c1","function":{"name":"Glob","arguments":"{\"pattern\":\"*.nothing\"}"}}]},"finish_reason":"tool_calls"}]}"#,
                    r#"{"choices":[],"usage":{"prompt_tokens":50,"completion_tokens":5}}"#,
                ] } else { vec![
                    r#"{"choices":[{"delta":{"content":"Nichts gefunden."},"finish_reason":"stop"}]}"#,
                    r#"{"choices":[],"usage":{"prompt_tokens":80,"completion_tokens":4}}"#,
                ] };
                let mut body = String::new();
                for e in events { body.push_str(&format!("data: {e}\n\n")); }
                body.push_str("data: [DONE]\n\n");
                let resp = format!("HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len());
                sock.write_all(resp.as_bytes()).await.unwrap();
                sock.shutdown().await.ok();
            }
        });
        let (tx, rx) = std::sync::mpsc::channel();
        let dir = std::env::temp_dir().join(format!("katana-mock-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let cfg = SessionConfig::new(BackendKind::OpenAi { provider: "custom".into() }, "test-model".into(), dir, PermissionMode::Default);
        let wire = openai::Wire { provider: "custom".into(), base: format!("http://127.0.0.1:{port}/v1"), key: Some("k".into()) };
        let h = spawn_openai(cfg, wire, tx, Arc::new(|| {}), rt.handle());
        h.cmd_tx.send(BackendCmd::UserMessage("finde etwas".into())).unwrap();
        let mut text = String::new();
        let mut tool_done = false;
        let deadline = Instant::now() + Duration::from_secs(20);
        loop {
            let ev = rx.recv_timeout(deadline.saturating_duration_since(Instant::now())).expect("Zeitüberschreitung im Mock-Test");
            match ev {
                UiEvent::TextDelta(t) => text.push_str(&t),
                UiEvent::ToolResult { id, .. } => { assert_eq!(id, "c1"); tool_done = true; }
                UiEvent::Error(e) => panic!("Fehler: {e}"),
                UiEvent::TurnDone { input_tokens, output_tokens, .. } => { assert_eq!((input_tokens, output_tokens), (130, 9)); break; }
                _ => {}
            }
        }
        assert!(tool_done);
        assert_eq!(text, "Ich suche.Nichts gefunden.");
        let b = bodies.lock().unwrap();
        let second: Value = serde_json::from_str(&b[1]).unwrap();
        assert_eq!(second["messages"][3]["role"], "tool");
        assert_eq!(second["tools"][0]["type"], "function");
        let _ = h.cmd_tx.send(BackendCmd::Shutdown);
        let _ = std::fs::remove_dir_all(std::env::temp_dir().join(format!("katana-mock-{}", std::process::id())));
    }

    #[test]
    fn history_from_blocks_keeps_tools_and_alternation() {
        let blocks = vec![
            Block::Assistant("verwaist".into()),
            Block::User("hallo".into()),
            Block::Assistant("ich lese".into()),
            Block::Tool { id: "t1".into(), name: "Read".into(), input: json!({"file_path":"a"}), output: Some("x".into()), is_error: false },
            Block::Thinking("egal".into()),
            Block::Assistant("fertig".into()),
            Block::Error("boom".into()),
        ];
        let h = history_from_blocks(&blocks);
        let roles: Vec<&str> = h.iter().map(|m| m["role"].as_str().unwrap()).collect();
        assert_eq!(roles, vec!["user", "assistant", "user", "assistant"]);
        assert_eq!(h[1]["content"][1]["type"], "tool_use");
        assert_eq!(h[2]["content"][0]["tool_use_id"], "t1");
        assert_eq!(h[3]["content"][0]["text"], "fertig");
    }

    #[test]
    fn sse_chunked_and_crlf() {
        let mut p = SseParser::default();
        assert!(p.feed(b"event: ping\r\ndata: {\"a\"").is_empty());
        let evs = p.feed(b":1}\r\n\r\n: comment\nevent: x\ndata: l1\ndata: l2\n\n");
        assert_eq!(evs.len(), 2);
        assert_eq!(evs[0], SseEvent { event: "ping".into(), data: "{\"a\":1}".into() });
        assert_eq!(evs[1].data, "l1\nl2");
    }

    fn ev(data: Value) -> SseEvent { SseEvent { event: String::new(), data: data.to_string() } }

    #[test]
    fn accumulate_text_and_tool() {
        let mut acc = StreamAcc::default();
        let mut evs = vec![];
        let mut emit = |e: UiEvent| evs.push(e);
        let seq = vec![
            json!({"type":"message_start","message":{"usage":{"input_tokens":10,"cache_read_input_tokens":5,"output_tokens":1}}}),
            json!({"type":"content_block_start","index":0,"content_block":{"type":"text","text":""}}),
            json!({"type":"content_block_delta","index":0,"delta":{"type":"text_delta","text":"Hal"}}),
            json!({"type":"content_block_delta","index":0,"delta":{"type":"text_delta","text":"lo"}}),
            json!({"type":"content_block_stop","index":0}),
            json!({"type":"content_block_start","index":1,"content_block":{"type":"tool_use","id":"t1","name":"Read","input":{}}}),
            json!({"type":"content_block_delta","index":1,"delta":{"type":"input_json_delta","partial_json":"{\"file_path\":"}}),
            json!({"type":"content_block_delta","index":1,"delta":{"type":"input_json_delta","partial_json":"\"a.rs\"}"}}),
            json!({"type":"content_block_stop","index":1}),
            json!({"type":"message_delta","delta":{"stop_reason":"tool_use"},"usage":{"output_tokens":42}}),
            json!({"type":"message_stop"}),
        ];
        for s in seq { acc.handle(&ev(s), &mut emit).unwrap(); }
        assert_eq!(acc.stop_reason.as_deref(), Some("tool_use"));
        assert_eq!(acc.usage, Usage { input: 10, output: 42, cache_read: 5, cache_write: 0 });
        let c = acc.into_content();
        assert_eq!(c[0]["text"], "Hallo");
        assert_eq!(c[1]["input"]["file_path"], "a.rs");
        assert_eq!(evs.len(), 2);
    }

    #[test]
    fn error_event_and_empty_text() {
        let mut acc = StreamAcc::default();
        let mut emit = |_e: UiEvent| {};
        let r = acc.handle(&ev(json!({"type":"error","error":{"type":"overloaded_error","message":"busy"}})), &mut emit);
        assert_eq!(r.unwrap_err(), "busy");
        acc.handle(&ev(json!({"type":"content_block_start","index":0,"content_block":{"type":"text","text":""}})), &mut emit).unwrap();
        assert!(acc.into_content().is_empty());
    }

    #[test]
    fn models_and_cost() {
        assert_eq!(resolve_model("opus"), "claude-opus-5-5");
        assert_eq!(resolve_model("claude-sonnet-5"), "claude-sonnet-5");
        let c = cost_usd("claude-opus-5-5", &Usage { input: 1_000_000, output: 1_000_000, cache_read: 0, cache_write: 0 });
        assert!((c - 24.0).abs() < 1e-9);
    }

    #[test]
    fn cache_marker_on_last_message() {
        let h = vec![json!({"role":"user","content":"hi"})];
        let m = with_cache_marker(&h);
        assert_eq!(m[0]["content"][0]["cache_control"]["type"], "ephemeral");
        assert!(h[0]["content"].is_string());
    }
}

// change 001 - API-Agent-Loop mit SSE-Streaming, Tool-Schleife, Prompt-Caching, Kosten, Retry, Interrupt und Permission-Flow
// change 002 - Modell und Modus zur Laufzeit wechselbar ohne Verlust des Verlaufs, Rate-Limit-Header, Kontext-Event, Retry-Hinweis, Bilder, Ablehnen mit Begruendung, Fuer-Session-erlauben
// change 003 - OpenAI-kompatible Anbieter im selben Agent-Loop, Start mit bestehendem Verlauf, Kosten vom Anbieter, Modelle ohne Werkzeuge als Chat
// change 004 - Key wird nicht unverschluesselt an fremde Server gesendet
