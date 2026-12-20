//! Andere Agent-CLIs als Backend: OpenAI Codex CLI (`codex exec --json`, Anmeldung mit ChatGPT)
//! und Google Antigravity CLI (`agy -p --output-format stream-json`, Anmeldung mit Google).
//! Katana Code startet nur die offizielle CLI und liest deren JSON-Ausgabe; Tokens oder Login-Dateien werden nie gelesen.
//! Pro Nachricht läuft ein Prozess; die Session wird über die ID der CLI fortgesetzt.
use crate::core::*;
use serde_json::{Value, json};
use std::path::PathBuf;
use std::time::Instant;
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::sync::mpsc;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind { Codex, Antigravity }

impl Kind {
    pub fn program_name(self) -> &'static str { match self { Kind::Codex => "codex", Kind::Antigravity => "agy" } }
    pub fn label(self) -> &'static str { match self { Kind::Codex => "Codex", Kind::Antigravity => "Antigravity" } }
    pub fn install_cmd(self) -> &'static str {
        match self { Kind::Codex => "npm install -g @openai/codex", Kind::Antigravity => "https://antigravity.google" }
    }
    pub fn of(b: &BackendKind) -> Option<Kind> {
        match b { BackendKind::CodexCli => Some(Kind::Codex), BackendKind::Antigravity => Some(Kind::Antigravity), _ => None }
    }
}

/// Programm im PATH finden (unter Windows auch `.cmd`-Starter von npm).
pub fn find_program(name: &str) -> Option<PathBuf> {
    let path = std::env::var_os("PATH")?;
    let exts: &[&str] = if cfg!(windows) { &["exe", "cmd", "bat"] } else { &[""] };
    for dir in std::env::split_paths(&path) {
        for e in exts {
            let p = if e.is_empty() { dir.join(name) } else { dir.join(format!("{name}.{e}")) };
            if p.is_file() { return Some(p); }
        }
    }
    None
}

fn std_command(prog: &std::path::Path) -> std::process::Command {
    let mut c = std::process::Command::new(prog);
    #[cfg(windows)]
    { use std::os::windows::process::CommandExt; c.creation_flags(0x0800_0000); }
    c
}

/// `--version` der CLI (Fehlertext, wenn nicht installiert).
pub fn version(kind: Kind) -> Result<String, String> {
    let prog = find_program(kind.program_name()).ok_or_else(|| format!("{} {}", kind.label(), crate::ui::i18n::t("ist nicht installiert", "is not installed")))?;
    let o = std_command(&prog).arg("--version").output().map_err(|e| e.to_string())?;
    let s = String::from_utf8_lossy(&o.stdout).trim().to_string();
    if s.is_empty() { Err(String::from_utf8_lossy(&o.stderr).trim().chars().take(200).collect()) } else { Ok(s) }
}

/// Anmeldestatus nur über die CLI selbst (`codex login status` bzw. `agy login --status`).
pub fn login_status(kind: Kind) -> Option<Result<String, String>> {
    let prog = find_program(kind.program_name())?;
    let args: &[&str] = match kind { Kind::Codex => &["login", "status"], Kind::Antigravity => &["login", "--status"] };
    let o = match std_command(&prog).args(args).output() { Ok(o) => o, Err(e) => return Some(Err(e.to_string())) };
    let out = format!("{}{}", String::from_utf8_lossy(&o.stdout), String::from_utf8_lossy(&o.stderr)).trim().to_string();
    let out = if out.is_empty() { if o.status.success() { crate::ui::i18n::t("angemeldet", "signed in").to_string() } else { crate::ui::i18n::t("nicht angemeldet", "not signed in").to_string() } } else { out };
    Some(if o.status.success() { Ok(out) } else { Err(out) })
}

/// Modelle der Antigravity CLI (`agy models`: Zeilen `id<TAB>Name`). Codex hat keine Liste.
pub fn list_models(kind: Kind) -> Result<Vec<(String, String)>, String> {
    if kind != Kind::Antigravity { return Ok(vec![]); }
    let prog = find_program("agy").ok_or("agy fehlt")?;
    let o = std_command(&prog).arg("models").output().map_err(|e| e.to_string())?;
    Ok(parse_agy_models(&String::from_utf8_lossy(&o.stdout)))
}

pub fn parse_agy_models(s: &str) -> Vec<(String, String)> {
    s.lines().filter_map(|l| { let (id, name) = l.split_once('\t')?; let id = id.trim(); (!id.is_empty() && !id.contains(' ')).then(|| (id.to_string(), name.trim().to_string())) }).collect()
}

/// Kontingent (`agy usage`) als lesbarer Text, z. B. „Gemini Models: 0 % übrig bis …“.
pub fn usage_text(kind: Kind) -> Option<String> {
    if kind != Kind::Antigravity { return None; }
    let prog = find_program("agy")?;
    let o = std_command(&prog).arg("usage").output().ok()?;
    let lines: Vec<String> = String::from_utf8_lossy(&o.stdout).lines().filter_map(|l| {
        let c: Vec<&str> = l.split('\t').map(str::trim).collect();
        (c.len() >= 3).then(|| format!("{}: {} {}{}", c[0], c[2], crate::ui::i18n::t("übrig", "left"), c.get(3).map(|r| format!(" ({} {r})", crate::ui::i18n::t("Reset", "reset"))).unwrap_or_default()))
    }).collect();
    (!lines.is_empty()).then(|| lines.join("\n"))
}

/// Anmeldung in einem sichtbaren Konsolenfenster starten (die CLI öffnet den Browser-Login selbst).
pub fn open_login(kind: Kind) -> Result<(), String> {
    let prog = find_program(kind.program_name()).ok_or_else(|| format!("{} {}", kind.label(), crate::ui::i18n::t("ist nicht installiert", "is not installed")))?;
    let p = prog.to_string_lossy().to_string();
    let arg = format!("\"{p}\" login");
    std::process::Command::new("cmd").args(["/C", "start", "", "cmd", "/K", &arg]).spawn().map_err(|e| e.to_string())?;
    Ok(())
}

// ---------- Argumente ----------

/// Katana-Modus → Sandbox der Codex CLI (exec fragt nie nach, deshalb begrenzt die Sandbox).
fn codex_sandbox(cfg: &SessionConfig) -> &'static str {
    if cfg.chat_only { return "read-only"; }
    match cfg.permission_mode {
        PermissionMode::Plan => "read-only",
        PermissionMode::BypassPermissions => "danger-full-access",
        _ => "workspace-write",
    }
}

/// Katana-Modus → `--mode` der Antigravity CLI (None = deren Standard).
fn agy_mode(cfg: &SessionConfig) -> Option<&'static str> {
    if cfg.chat_only { return Some("plan"); }
    match cfg.permission_mode {
        PermissionMode::Plan => Some("plan"),
        PermissionMode::AcceptEdits => Some("accept-edits"),
        PermissionMode::Auto | PermissionMode::DontAsk => Some("auto"),
        _ => None,
    }
}

fn model_arg(cfg: &SessionConfig) -> Option<&str> {
    let m = cfg.model.trim();
    if m.is_empty() || m == "default" { None } else { Some(m) }
}

/// Argumente für einen Turn. Codex liest den Prompt von stdin, Antigravity bekommt ihn mit `-p`.
pub fn build_args(kind: Kind, cfg: &SessionConfig, resume: Option<&str>, images: &[PathBuf], prompt: &str) -> Vec<String> {
    let mut a: Vec<String> = vec![];
    match kind {
        Kind::Codex => {
            a.push("exec".into());
            if let Some(id) = resume { a.push("resume".into()); a.push(id.into()); }
            a.extend(["--json".into(), "--skip-git-repo-check".into()]);
            if cfg.permission_mode == PermissionMode::BypassPermissions && !cfg.chat_only {
                a.push("--dangerously-bypass-approvals-and-sandbox".into());
            } else {
                a.extend(["-c".into(), format!("sandbox_mode=\"{}\"", codex_sandbox(cfg)), "-c".into(), "approval_policy=\"never\"".into()]);
            }
            if let Some(m) = model_arg(cfg) { a.extend(["-m".into(), m.into()]); }
            if let Some(e) = cfg.effort.as_deref().filter(|e| matches!(*e, "low" | "medium" | "high")) { a.extend(["-c".into(), format!("model_reasoning_effort=\"{e}\"")]); }
            for i in images { a.extend(["-i".into(), i.to_string_lossy().to_string()]); }
            a.push("-".into());
        }
        Kind::Antigravity => {
            a.extend(["--output-format".into(), "stream-json".into()]);
            if let Some(m) = agy_mode(cfg) { a.extend(["--mode".into(), m.into()]); }
            if cfg.permission_mode == PermissionMode::BypassPermissions && !cfg.chat_only { a.push("--dangerously-skip-permissions".into()); }
            if let Some(m) = model_arg(cfg) { a.extend(["--model".into(), m.into()]); }
            if let Some(e) = cfg.effort.as_deref() { a.extend(["--effort".into(), e.into()]); }
            if let Some(id) = resume { a.extend(["--conversation".into(), id.into()]); }
            for d in &cfg.extra_dirs { a.extend(["--add-dir".into(), d.to_string_lossy().to_string()]); }
            a.extend(["-p".into(), prompt.into()]);
        }
    }
    a
}

// ---------- JSONL → UiEvent ----------

/// Zustand eines Turns beim Übersetzen.
#[derive(Default)]
pub struct Parse {
    /// Das letzte Ereignis war Text (für Absätze zwischen mehreren Nachrichten).
    last_text: bool,
    pub done: bool,
    pub failed: bool,
    pub input_tokens: u64,
    pub output_tokens: u64,
    /// Schon angezeigte Werkzeug-Schritte (Antigravity meldet ACTIVE und DONE).
    seen: Vec<String>,
    got_text: bool,
}

fn text(p: &mut Parse, out: &mut Vec<UiEvent>, t: &str) {
    if t.is_empty() { return; }
    if p.last_text { out.push(UiEvent::TextDelta("\n\n".into())); }
    out.push(UiEvent::TextDelta(t.to_string()));
    p.last_text = true;
}

fn tool(p: &mut Parse, out: &mut Vec<UiEvent>, id: String, name: &str, input: Value) {
    p.last_text = false;
    out.push(UiEvent::ToolUse { id, name: name.into(), input });
}

/// Eine Zeile der Codex CLI (`codex exec --json`).
pub fn parse_codex(line: &str, p: &mut Parse, model: &str) -> Vec<UiEvent> {
    let mut out = vec![];
    let Ok(v) = serde_json::from_str::<Value>(line) else { return out };
    let item = &v["item"];
    let id = item["id"].as_str().unwrap_or("").to_string();
    match (v["type"].as_str().unwrap_or(""), item["type"].as_str().unwrap_or("")) {
        ("thread.started", _) => out.push(UiEvent::SessionInit {
            session_id: v["thread_id"].as_str().unwrap_or("").into(), model: model.into(), tools: vec![], slash_commands: vec![],
        }),
        ("item.started", "command_execution") => tool(p, &mut out, id, "Bash", json!({"command": item["command"]})),
        ("item.completed", "command_execution") => {
            let code = item["exit_code"].as_i64();
            out.push(UiEvent::ToolResult { id, output: item["aggregated_output"].as_str().unwrap_or("").into(), is_error: code.is_some_and(|c| c != 0) || item["status"] == "failed" });
        }
        ("item.completed", "agent_message") => text(p, &mut out, item["text"].as_str().unwrap_or("")),
        ("item.completed", "reasoning") => { p.last_text = false; out.push(UiEvent::ThinkingDelta(item["text"].as_str().unwrap_or("").into())); }
        ("item.completed", "file_change") => {
            for (n, c) in item["changes"].as_array().cloned().unwrap_or_default().iter().enumerate() {
                let kind = c["kind"].as_str().unwrap_or("update");
                let name = if kind == "add" { "Write" } else { "Edit" };
                let tid = format!("{id}-{n}");
                tool(p, &mut out, tid.clone(), name, json!({"file_path": c["path"]}));
                out.push(UiEvent::ToolResult { id: tid, output: kind.into(), is_error: item["status"] == "failed" });
            }
        }
        ("item.started", "mcp_tool_call") => {
            let name = format!("mcp__{}__{}", item["server"].as_str().unwrap_or("mcp"), item["tool"].as_str().unwrap_or("tool"));
            tool(p, &mut out, id, &name, item["arguments"].clone());
        }
        ("item.completed", "mcp_tool_call") => {
            let r = if item["result"].is_null() { item["error"].to_string() } else { item["result"].to_string() };
            out.push(UiEvent::ToolResult { id, output: r, is_error: item["status"] == "failed" });
        }
        ("item.completed", "web_search") => {
            tool(p, &mut out, id.clone(), "WebSearch", json!({"query": item["query"]}));
            out.push(UiEvent::ToolResult { id, output: String::new(), is_error: false });
        }
        ("item.completed", "todo_list") => {
            let todos: Vec<Value> = item["items"].as_array().cloned().unwrap_or_default().iter()
                .map(|t| json!({"content": t["text"], "status": if t["completed"].as_bool().unwrap_or(false) { "completed" } else { "pending" }})).collect();
            tool(p, &mut out, id.clone(), "TodoWrite", json!({"todos": todos}));
            out.push(UiEvent::ToolResult { id, output: String::new(), is_error: false });
        }
        ("item.completed", "error") => out.push(UiEvent::Error(item["message"].as_str().unwrap_or("Fehler").into())),
        ("turn.completed", _) => {
            let u = &v["usage"];
            p.input_tokens += u["input_tokens"].as_u64().unwrap_or(0);
            p.output_tokens += u["output_tokens"].as_u64().unwrap_or(0);
            out.push(UiEvent::Context(u["input_tokens"].as_u64().unwrap_or(0)));
            p.done = true;
        }
        ("turn.failed", _) => {
            out.push(UiEvent::Error(v["error"]["message"].as_str().unwrap_or("Codex: Turn fehlgeschlagen").into()));
            p.failed = true; p.done = true;
        }
        ("error", _) => { out.push(UiEvent::Error(v["message"].as_str().unwrap_or("Codex-Fehler").into())); p.failed = true; }
        _ => {}
    }
    out
}

/// Antigravity-Werkzeugnamen → Namen der Tool-Karten.
fn agy_tool(name: &str) -> String {
    match name {
        "run_command" => "Bash", "view_file" | "read_file" => "Read", "write_to_file" | "write_file" => "Write",
        "replace_file_content" | "multi_replace_file_content" | "edit_file" => "Edit", "find_by_name" | "list_dir" => "Glob",
        "grep_search" => "Grep", "read_url_content" => "WebFetch", "search_web" => "WebSearch",
        other => return other.to_string(),
    }.to_string()
}

/// Parameter der Antigravity-Werkzeuge an die Feldnamen der Tool-Karten angleichen.
fn agy_input(p: &Value) -> Value {
    let mut v = p.clone();
    let pick = |keys: &[&str]| keys.iter().find_map(|k| p.get(*k).cloned());
    if let Some(c) = pick(&["CommandLine", "command"]) { v["command"] = c; }
    if let Some(f) = pick(&["AbsolutePath", "TargetFile", "FilePath", "File", "path"]) { v["file_path"] = f; }
    if let Some(q) = pick(&["Query", "SearchPattern", "Pattern", "query"]) { v["pattern"] = q.clone(); v["query"] = q; }
    if let Some(u) = pick(&["Url", "url"]) { v["url"] = u; }
    v
}

fn str_field<'a>(v: &'a Value, keys: &[&str]) -> Option<&'a str> { keys.iter().find_map(|k| v[*k].as_str()).filter(|s| !s.is_empty()) }

/// Eine Zeile der Antigravity CLI (`agy -p --output-format stream-json`, agy 1.6.1).
pub fn parse_agy(line: &str, p: &mut Parse, model: &str) -> Vec<UiEvent> {
    let mut out = vec![];
    let Ok(v) = serde_json::from_str::<Value>(line) else { return out };
    match v["event"].as_str().unwrap_or("") {
        "init" => out.push(UiEvent::SessionInit {
            session_id: v["conversation_id"].as_str().unwrap_or("").into(), model: model.into(), tools: vec![], slash_commands: vec![],
        }),
        "step_update" => {
            let st = &v["step_update"];
            let id = format!("agy-{}", st["step_index"].as_u64().unwrap_or(0));
            let done = st["state"] == "DONE";
            match st["step_type"].as_str().unwrap_or("") {
                "tool" => {
                    let info = &st["tool_info"];
                    let name = agy_tool(info["name"].as_str().or_else(|| st["tool_name"].as_str()).unwrap_or("tool"));
                    if !p.seen.contains(&id) {
                        p.seen.push(id.clone());
                        tool(p, &mut out, id.clone(), &name, agy_input(&info["parameters"]));
                    }
                    if done || st["state"] == "ERROR" {
                        let o = info["output"].as_str().map(String::from).unwrap_or_else(|| info["error"].as_str().unwrap_or("").to_string());
                        let err = st["state"] == "ERROR" || o.contains("exited with code") && !o.contains("exited with code 0");
                        out.push(UiEvent::ToolResult { id, output: o, is_error: err });
                    }
                }
                "agent_response" | "planner_response" if done => {
                    if let Some(t) = str_field(st, &["text", "response", "content", "message"]) { text(p, &mut out, t); p.got_text = true; }
                    if let Some(t) = str_field(st, &["thinking", "reasoning"]) { out.push(UiEvent::ThinkingDelta(t.into())); }
                    if let Some(u) = st.get("usage") { out.push(UiEvent::Context(u["input_tokens"].as_u64().unwrap_or(0))); }
                }
                _ => {}
            }
        }
        // Text als Stream, falls die CLI ihn so liefert
        "text" | "text_delta" | "message_delta" | "assistant" => {
            if let Some(t) = str_field(&v, &["text", "delta", "content"]).or_else(|| str_field(&v[v["event"].as_str().unwrap_or("")], &["text", "delta", "content"])) {
                out.push(UiEvent::TextDelta(t.into())); p.last_text = true; p.got_text = true;
            }
        }
        "result" => {
            let r = &v["result"];
            let u = &r["usage"];
            p.input_tokens += u["input_tokens"].as_u64().unwrap_or(0) + u["cache_read_tokens"].as_u64().unwrap_or(0);
            p.output_tokens += u["output_tokens"].as_u64().unwrap_or(0) + u["thinking_tokens"].as_u64().unwrap_or(0);
            if !p.got_text { if let Some(t) = str_field(r, &["response"]) { text(p, &mut out, t); } }
            if r["status"] == "ERROR" || r["finished_reason"] == "error" {
                out.push(UiEvent::Error(format!("Antigravity: {}", r["error"].as_str().unwrap_or("Fehler"))));
                p.failed = true;
            }
            p.done = true;
        }
        _ => {}
    }
    out
}

// ---------- Prozess ----------

struct Ctx {
    kind: Kind,
    cfg: SessionConfig,
    session: Option<String>,
    ui_tx: EventTx,
    repaint: RepaintFn,
}

impl Ctx {
    fn send(&self, ev: UiEvent) { let _ = self.ui_tx.send(ev); (self.repaint)(); }
}

pub fn spawn(kind: Kind, cfg: SessionConfig, ui_tx: EventTx, repaint: RepaintFn, rt: &tokio::runtime::Handle) -> BackendHandle {
    let (cmd_tx, cmd_rx) = mpsc::unbounded_channel();
    let session = cfg.resume_id.clone();
    rt.spawn(main_loop(Ctx { kind, cfg, session, ui_tx, repaint }, cmd_rx));
    BackendHandle { cmd_tx }
}

enum Turn { Done, Interrupted, Shutdown }

async fn main_loop(mut ctx: Ctx, mut rx: mpsc::UnboundedReceiver<BackendCmd>) {
    let mut queue: std::collections::VecDeque<(String, Vec<(String, String)>)> = Default::default();
    loop {
        let (prompt, images) = match queue.pop_front() {
            Some(m) => m,
            None => match rx.recv().await {
                None | Some(BackendCmd::Shutdown) => break,
                Some(c) => match handle_cmd(&mut ctx, c) { Some(m) => m, None => continue },
            },
        };
        let started = Instant::now();
        let mut p = Parse::default();
        let res = run_turn(&mut ctx, &prompt, &images, &mut p, &mut rx, &mut queue).await;
        match res {
            Ok(Turn::Shutdown) => break,
            Ok(Turn::Interrupted) | Ok(Turn::Done) => {}
            Err(e) => ctx.send(UiEvent::Error(e)),
        }
        ctx.send(UiEvent::TurnDone { cost_usd: None, input_tokens: p.input_tokens, output_tokens: p.output_tokens, duration_ms: started.elapsed().as_millis() as u64 });
    }
    ctx.send(UiEvent::Closed);
}

fn handle_cmd(ctx: &mut Ctx, c: BackendCmd) -> Option<(String, Vec<(String, String)>)> {
    match c {
        BackendCmd::UserMessage(t) => return Some((t, vec![])),
        BackendCmd::UserMessageWithImages { text, images } => return Some((text, images)),
        BackendCmd::SetModel(m) => { ctx.cfg.model = m.clone(); ctx.send(UiEvent::ModelChanged(m)); }
        BackendCmd::SetPermissionMode(m) => { ctx.cfg.permission_mode = m.clone(); ctx.send(UiEvent::ModeChanged(m)); }
        _ => {}
    }
    None
}

/// Bilder für `-i` als Temp-Dateien ablegen.
fn write_images(images: &[(String, String)]) -> Vec<PathBuf> {
    use base64::Engine;
    let dir = std::env::temp_dir().join("katana-cli-images");
    let _ = std::fs::create_dir_all(&dir);
    images.iter().filter_map(|(mime, data)| {
        let ext: String = mime.rsplit('/').next().unwrap_or("png").chars().filter(|c| c.is_ascii_alphanumeric()).take(5).collect();
        let ext = if ext.is_empty() { "png".to_string() } else { ext };
        let bytes = base64::engine::general_purpose::STANDARD.decode(data).ok()?;
        let p = dir.join(format!("{}.{ext}", uuid::Uuid::new_v4()));
        std::fs::write(&p, bytes).ok().map(|_| p)
    }).collect()
}

/// Prozessbaum beenden (npm-Starter `.cmd` → node → CLI).
fn kill_tree(pid: Option<u32>) {
    #[cfg(windows)]
    if let Some(pid) = pid { let _ = std_command(std::path::Path::new("taskkill")).args(["/T", "/F", "/PID", &pid.to_string()]).output(); }
    #[cfg(not(windows))]
    let _ = pid;
}

async fn run_turn(ctx: &mut Ctx, prompt: &str, images: &[(String, String)], p: &mut Parse,
                  rx: &mut mpsc::UnboundedReceiver<BackendCmd>, queue: &mut std::collections::VecDeque<(String, Vec<(String, String)>)>) -> Result<Turn, String> {
    let prog = find_program(ctx.kind.program_name())
        .ok_or_else(|| format!("{} {} – {}: {}", ctx.kind.label(), crate::ui::i18n::t("ist nicht installiert", "is not installed"), crate::ui::i18n::t("installieren mit", "install with"), ctx.kind.install_cmd()))?;
    let imgs = if ctx.kind == Kind::Codex { write_images(images) } else { vec![] };
    if ctx.kind == Kind::Antigravity && !images.is_empty() { ctx.send(UiEvent::Retrying { attempt: 0, delay_ms: 0, error: crate::ui::i18n::t("Antigravity: Bilder werden hier nicht mitgeschickt", "Antigravity: images are not sent here").into() }); }
    let mut text = prompt.to_string();
    if let Some(a) = ctx.cfg.system_prompt_append.as_deref().filter(|_| ctx.session.is_none()) { text = format!("{a}\n\n{text}"); }
    let args = build_args(ctx.kind, &ctx.cfg, ctx.session.as_deref(), &imgs, &text);
    let mut cmd = tokio::process::Command::new(&prog);
    cmd.args(&args).current_dir(&ctx.cfg.cwd)
        .stdin(std::process::Stdio::piped()).stdout(std::process::Stdio::piped()).stderr(std::process::Stdio::piped())
        .kill_on_drop(true);
    #[cfg(windows)]
    cmd.creation_flags(0x0800_0000);
    let mut child = cmd.spawn().map_err(|e| format!("{} {}: {e}", ctx.kind.label(), crate::ui::i18n::t("konnte nicht gestartet werden", "could not be started")))?;
    crate::proc_job::adopt_tokio(&child);
    let pid = child.id();
    if let Some(mut si) = child.stdin.take() {
        if ctx.kind == Kind::Codex { si.write_all(text.as_bytes()).await.map_err(|e| e.to_string())?; }
        drop(si);
    }
    let mut lines = BufReader::new(child.stdout.take().ok_or("stdout")?).lines();
    let mut stderr = child.stderr.take().ok_or("stderr")?;
    let err_task = tokio::spawn(async move { let mut s = String::new(); let _ = stderr.read_to_string(&mut s).await; s });
    let model = ctx.cfg.model.clone();
    let outcome = loop {
        tokio::select! {
            l = lines.next_line() => match l {
                Ok(Some(line)) => {
                    let evs = match ctx.kind { Kind::Codex => parse_codex(&line, p, &model), Kind::Antigravity => parse_agy(&line, p, &model) };
                    for e in evs {
                        if let UiEvent::SessionInit { session_id, .. } = &e { if !session_id.is_empty() { ctx.session = Some(session_id.clone()); } }
                        ctx.send(e);
                    }
                }
                Ok(None) | Err(_) => break Turn::Done,
            },
            c = rx.recv() => match c {
                Some(BackendCmd::Interrupt) => { kill_tree(pid); break Turn::Interrupted; }
                None | Some(BackendCmd::Shutdown) => { kill_tree(pid); break Turn::Shutdown; }
                Some(c) => if let Some(m) = handle_cmd(ctx, c) { queue.push_back(m) },
            },
        }
    };
    let status = child.wait().await.ok();
    let err = err_task.await.unwrap_or_default();
    for i in imgs { let _ = std::fs::remove_file(i); }
    if matches!(outcome, Turn::Done) && !p.done && !p.failed {
        // ohne Abschluss-Ereignis beendet: letzte sinnvolle Zeilen von stderr zeigen (ohne Log-Rauschen)
        let msg: Vec<&str> = err.lines().filter(|l| !l.contains(" INFO ") && !l.contains(" WARN ") && !l.contains(" ERROR codex_mcp") && !l.starts_with("AGY_ERROR") && !l.trim().is_empty()).collect();
        let tail = msg.iter().rev().take(4).rev().cloned().collect::<Vec<_>>().join("\n");
        let code = status.and_then(|s| s.code()).map(|c| format!(" (Exit {c})")).unwrap_or_default();
        return Err(format!("{} {}{code}{}", ctx.kind.label(), crate::ui::i18n::t("wurde ohne Antwort beendet", "ended without an answer"), if tail.is_empty() { String::new() } else { format!(":\n{tail}") }));
    }
    Ok(outcome)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cfg(mode: PermissionMode) -> SessionConfig { SessionConfig::new(BackendKind::CodexCli, "default".into(), ".".into(), mode) }

    /// Echter Lauf mit installierter Codex CLI (manuell: cargo test live_codex -- --ignored).
    #[test]
    #[ignore]
    fn live_codex_two_turns_with_resume() {
        let rt = tokio::runtime::Builder::new_multi_thread().enable_all().build().unwrap();
        let dir = std::env::temp_dir().join("katana-live-codex");
        std::fs::create_dir_all(&dir).unwrap();
        let (tx, rx) = std::sync::mpsc::channel();
        let cfg = SessionConfig::new(BackendKind::CodexCli, "default".into(), dir, PermissionMode::Plan);
        let h = spawn(Kind::Codex, cfg, tx, std::sync::Arc::new(|| {}), rt.handle());
        let mut answers = vec![];
        for q in ["Merke dir das Wort APFEL. Antworte nur mit OK.", "Welches Wort solltest du dir merken? Antworte nur mit dem Wort."] {
            h.cmd_tx.send(BackendCmd::UserMessage(q.into())).unwrap();
            let mut text = String::new();
            loop {
                match rx.recv_timeout(std::time::Duration::from_secs(180)).expect("timeout") {
                    UiEvent::TextDelta(t) => text.push_str(&t),
                    UiEvent::Error(e) => panic!("{e}"),
                    UiEvent::TurnDone { .. } => break,
                    _ => {}
                }
            }
            answers.push(text);
        }
        println!("{answers:?}");
        assert!(answers[1].to_uppercase().contains("APFEL"));
        let _ = h.cmd_tx.send(BackendCmd::Shutdown);
    }

    #[test]
    fn codex_args_map_modes_and_resume() {
        let a = build_args(Kind::Codex, &cfg(PermissionMode::Plan), None, &[], "x");
        assert_eq!(a[0], "exec");
        assert!(a.contains(&"sandbox_mode=\"read-only\"".to_string()));
        assert_eq!(a.last().unwrap(), "-");
        let mut c = cfg(PermissionMode::AcceptEdits);
        c.model = "gpt-5.5".into();
        let a = build_args(Kind::Codex, &c, Some("t1"), &[], "x");
        assert_eq!(&a[..3], &["exec", "resume", "t1"]);
        assert!(a.contains(&"sandbox_mode=\"workspace-write\"".to_string()));
        assert!(a.windows(2).any(|w| w == ["-m", "gpt-5.5"]));
        let a = build_args(Kind::Codex, &cfg(PermissionMode::BypassPermissions), None, &[], "x");
        assert!(a.contains(&"--dangerously-bypass-approvals-and-sandbox".to_string()));
        let g = build_args(Kind::Antigravity, &cfg(PermissionMode::AcceptEdits), Some("s9"), &[], "hallo");
        assert!(g.windows(2).any(|w| w == ["--mode", "accept-edits"]));
        assert!(g.windows(2).any(|w| w == ["--conversation", "s9"]));
        assert!(g.ends_with(&["-p".to_string(), "hallo".to_string()]));
    }

    /// Zeilen aus einem echten Lauf von `codex exec --json` (codex-cli 0.174.0).
    #[test]
    fn codex_fixture_from_real_run() {
        let lines = [
            r#"{"type":"thread.started","thread_id":"01a28f23-2922-7e41-9cc6-a245ad00a9ce"}"#,
            r#"{"type":"turn.started"}"#,
            r#"{"type":"item.completed","item":{"id":"item_0","type":"agent_message","text":"Ich führe den angegebenen Shell-Befehl aus."}}"#,
            r#"{"type":"item.started","item":{"id":"item_1","type":"command_execution","command":"powershell.exe -Command 'echo hallo .'","aggregated_output":"","exit_code":null,"status":"in_progress"}}"#,
            r#"{"type":"item.completed","item":{"id":"item_1","type":"command_execution","command":"powershell.exe -Command 'echo hallo .'","aggregated_output":"hallo\r\n.\r\n","exit_code":0,"status":"completed"}}"#,
            r#"{"type":"item.completed","item":{"id":"item_2","type":"agent_message","text":"FERTIG"}}"#,
            r#"{"type":"turn.completed","usage":{"input_tokens":38592,"cached_input_tokens":30347,"cache_write_input_tokens":0,"output_tokens":140,"reasoning_output_tokens":27}}"#,
        ];
        let mut p = Parse::default();
        let evs: Vec<UiEvent> = lines.iter().flat_map(|l| parse_codex(l, &mut p, "default")).collect();
        assert!(matches!(&evs[0], UiEvent::SessionInit { session_id, .. } if session_id.starts_with("01a28f23")));
        assert!(matches!(&evs[2], UiEvent::ToolUse { name, .. } if name == "Bash"));
        assert!(matches!(&evs[3], UiEvent::ToolResult { is_error: false, output, .. } if output.starts_with("hallo")));
        // nach einer Tool-Karte kein Absatz-Einschub
        assert!(matches!(&evs[4], UiEvent::TextDelta(t) if t == "FERTIG"));
        assert!(p.done);
        assert_eq!((p.input_tokens, p.output_tokens), (38592, 140));
    }

    #[test]
    fn codex_failures_and_file_changes() {
        let mut p = Parse::default();
        let e = parse_codex(r#"{"type":"item.completed","item":{"id":"i3","type":"file_change","changes":[{"path":"src/a.rs","kind":"update"},{"path":"b.txt","kind":"add"}],"status":"completed"}}"#, &mut p, "");
        assert!(matches!(&e[0], UiEvent::ToolUse { name, input, .. } if name == "Edit" && input["file_path"] == "src/a.rs"));
        assert!(matches!(&e[2], UiEvent::ToolUse { name, .. } if name == "Write"));
        let e = parse_codex(r#"{"type":"turn.failed","error":{"message":"usage limit reached"}}"#, &mut p, "");
        assert!(matches!(&e[0], UiEvent::Error(m) if m == "usage limit reached"));
        assert!(p.failed && p.done);
        assert!(parse_codex("kein json", &mut Parse::default(), "").is_empty());
    }

    /// Zeilen aus einem echten Lauf von `agy -p --output-format stream-json` (agy 1.6.1, Kontingent erschöpft).
    #[test]
    fn agy_fixture_from_real_run() {
        let lines = [
            r#"{"event":"init","conversation_id":"c48b5400-e377-415d-a556-959f01b0bdab","init":{"cwd":"C:\\x","tools":["run_command"],"permission_mode":"request-review"}}"#,
            r#"{"event":"step_update","step_update":{"conversation_id":"c48b","step_index":0,"state":"DONE","step_type":"user_input"}}"#,
            r#"{"event":"step_update","step_update":{"conversation_id":"c48b","step_index":1,"state":"DONE","step_type":"agent_response","duration_seconds":2.2,"usage":{"input_tokens":15083,"output_tokens":86,"thinking_tokens":44,"cache_read_tokens":0,"total_tokens":15169}}}"#,
            r#"{"event":"step_update","step_update":{"conversation_id":"c48b","step_index":2,"state":"ACTIVE","step_type":"tool","tool_name":"run_command","tool_info":{"name":"run_command","parameters":{"CommandLine":"echo hallo"}}}}"#,
            r#"{"event":"step_update","step_update":{"conversation_id":"c48b","step_index":2,"state":"DONE","step_type":"tool","tool_name":"run_command","duration_seconds":5.0,"tool_info":{"name":"run_command","parameters":{"CommandLine":"echo hallo"},"output":"Command exited with code 0.\n\nCommand output:\nhallo\r\n"}}}"#,
            r#"{"event":"step_update","step_update":{"conversation_id":"c48b","step_index":3,"state":"DONE","step_type":"error_message"}}"#,
            r#"{"event":"result","result":{"conversation_id":"c48b","status":"ERROR","response":"","error":"Individual quota reached.","duration_seconds":7.0,"num_turns":1,"usage":{"input_tokens":15083,"output_tokens":86,"thinking_tokens":44,"cache_read_tokens":0,"total_tokens":15169},"finished_reason":"error"}}"#,
        ];
        let mut p = Parse::default();
        let evs: Vec<UiEvent> = lines.iter().flat_map(|l| parse_agy(l, &mut p, "")).collect();
        assert!(matches!(&evs[0], UiEvent::SessionInit { session_id, .. } if session_id.starts_with("c48b5400")));
        let tools: Vec<&UiEvent> = evs.iter().filter(|e| matches!(e, UiEvent::ToolUse { .. })).collect();
        assert_eq!(tools.len(), 1, "ACTIVE und DONE ergeben nur eine Karte");
        assert!(matches!(tools[0], UiEvent::ToolUse { name, input, .. } if name == "Bash" && input["command"] == "echo hallo"));
        assert!(evs.iter().any(|e| matches!(e, UiEvent::ToolResult { is_error: false, output, .. } if output.contains("hallo"))));
        assert!(evs.iter().any(|e| matches!(e, UiEvent::Error(m) if m.contains("quota"))));
        assert!(p.done && p.failed);
    }

    #[test]
    fn agy_text_from_result_and_models() {
        let mut p = Parse::default();
        let e = parse_agy(r#"{"event":"result","result":{"status":"SUCCESS","response":"FERTIG","usage":{"input_tokens":10,"output_tokens":2}}}"#, &mut p, "");
        assert!(matches!(&e[0], UiEvent::TextDelta(t) if t == "FERTIG"));
        let m = parse_agy_models("Fetching available models...\ngemini-helium-high\tGemini Helium (High)\ngemini-4-hydrogen-low\tGemini Hydrogen (Low)\n");
        assert_eq!(m, vec![("gemini-helium-high".to_string(), "Gemini Helium (High)".to_string()), ("gemini-4-hydrogen-low".to_string(), "Gemini Hydrogen (Low)".to_string())]);
    }
}

// change 001 - Neu: Codex CLI und Gemini CLI als Backend - Start ueber die offizielle CLI, JSONL auf Chat-Ereignisse, Modi auf Sandbox bzw. Freigabe, Fortsetzen per Session-ID
// change 002 - Gemini CLI durch Antigravity ersetzt: agy -p stream-json, Modi, Fortsetzen per Konversations-ID, Modellliste und Kontingent
// change 003 - Dateiendung der Bild-Temp-Dateien bereinigt
// change 004 - Prozess im Job-Objekt: endet mit der App
