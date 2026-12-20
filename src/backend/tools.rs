//! Lokale Tools fuer den API-Agent-Loop (Bash, Read, Write, Edit, Glob, Grep, WebFetch, TodoWrite).
use crate::core::PermissionMode;
use serde_json::{Value, json};
use std::path::{Component, Path, PathBuf};
use std::time::Duration;

const MAX_OUTPUT_CHARS: usize = 30_000;
const SKIP_DIRS: &[&str] = &[".git", "node_modules", "target", ".venv", "__pycache__", ".idea"];

pub struct ToolOutput {
    pub content: String,
    pub is_error: bool,
}

impl ToolOutput {
    fn ok(s: impl Into<String>) -> Self { Self { content: s.into(), is_error: false } }
    fn err(s: impl Into<String>) -> Self { Self { content: s.into(), is_error: true } }
}

#[derive(Clone)]
pub struct ToolCtx {
    pub cwd: PathBuf,
    /// Wenn true: Dateipfade muessen innerhalb von cwd liegen.
    pub restrict: bool,
}

#[derive(Debug, PartialEq, Clone, Copy)]
pub enum Decision { Allow, Ask, Deny }

pub fn decision(tool: &str, mode: &PermissionMode) -> Decision {
    let read_only = matches!(tool, "Read" | "Glob" | "Grep" | "TodoWrite");
    if read_only { return Decision::Allow; }
    match mode {
        PermissionMode::BypassPermissions => Decision::Allow,
        PermissionMode::Plan => Decision::Deny,
        PermissionMode::AcceptEdits => match tool {
            "Write" | "Edit" => Decision::Allow,
            _ => Decision::Ask,
        },
        // Auto: Edits im Projekt und Web-Abrufe ohne Rueckfrage, Shell-Befehle weiter mit Rueckfrage
        PermissionMode::Auto => match tool {
            "Write" | "Edit" | "WebFetch" => Decision::Allow,
            _ => Decision::Ask,
        },
        // dontAsk: alles, was nicht ohnehin erlaubt ist, wird ohne Rueckfrage abgelehnt
        PermissionMode::DontAsk => Decision::Deny,
        PermissionMode::Default => Decision::Ask,
    }
}

pub fn tool_names(mode: &PermissionMode) -> Vec<String> {
    definitions(mode).iter().filter_map(|d| d["name"].as_str().map(String::from)).collect()
}

pub fn definitions(mode: &PermissionMode) -> Vec<Value> {
    let mut v = vec![
        json!({"name":"Read","description":"Liest eine Datei (Textdateien) mit Zeilennummern. Optional offset (1-basiert) und limit (Zeilen).",
            "input_schema":{"type":"object","properties":{"file_path":{"type":"string","description":"Absoluter oder relativer Pfad"},"offset":{"type":"integer"},"limit":{"type":"integer"}},"required":["file_path"]}}),
        json!({"name":"Glob","description":"Findet Dateien per Glob-Muster (z.B. **/*.rs), neueste zuerst.",
            "input_schema":{"type":"object","properties":{"pattern":{"type":"string"},"path":{"type":"string","description":"Startverzeichnis (optional)"}},"required":["pattern"]}}),
        json!({"name":"Grep","description":"Durchsucht Dateien per Regex. output_mode: files_with_matches (Standard), content, count.",
            "input_schema":{"type":"object","properties":{"pattern":{"type":"string"},"path":{"type":"string"},"glob":{"type":"string"},"output_mode":{"type":"string","enum":["files_with_matches","content","count"]},"-i":{"type":"boolean"},"-n":{"type":"boolean"},"head_limit":{"type":"integer"}},"required":["pattern"]}}),
        json!({"name":"TodoWrite","description":"Aktualisiert die Aufgabenliste der Session (komplette Liste senden).",
            "input_schema":{"type":"object","properties":{"todos":{"type":"array","items":{"type":"object","properties":{"content":{"type":"string"},"status":{"type":"string","enum":["pending","in_progress","completed"]},"activeForm":{"type":"string"}},"required":["content","status"]}}},"required":["todos"]}}),
    ];
    if *mode != PermissionMode::Plan {
        v.insert(0, json!({"name":"Bash","description":"Fuehrt einen Shell-Befehl aus (PowerShell unter Windows, sonst sh). Timeout in ms (Standard 120000, max 600000).",
            "input_schema":{"type":"object","properties":{"command":{"type":"string"},"timeout":{"type":"integer"},"description":{"type":"string"}},"required":["command"]}}));
        v.insert(2, json!({"name":"Write","description":"Schreibt eine Datei (ueberschreibt, legt Ordner an).",
            "input_schema":{"type":"object","properties":{"file_path":{"type":"string"},"content":{"type":"string"}},"required":["file_path","content"]}}));
        v.insert(3, json!({"name":"Edit","description":"Ersetzt exakt old_string durch new_string in einer Datei. old_string muss eindeutig sein, ausser replace_all=true.",
            "input_schema":{"type":"object","properties":{"file_path":{"type":"string"},"old_string":{"type":"string"},"new_string":{"type":"string"},"replace_all":{"type":"boolean"}},"required":["file_path","old_string","new_string"]}}));
        v.push(json!({"name":"WebFetch","description":"Laedt eine URL und liefert den Text (HTML wird vereinfacht).",
            "input_schema":{"type":"object","properties":{"url":{"type":"string"},"prompt":{"type":"string","description":"Was soll aus der Seite entnommen werden"}},"required":["url"]}}));
    }
    v
}

pub async fn execute(name: &str, input: &Value, ctx: &ToolCtx) -> ToolOutput {
    match name {
        "Bash" => bash(input, ctx).await,
        "Read" => read(input, ctx).await,
        "Write" => write(input, ctx).await,
        "Edit" => edit(input, ctx).await,
        "Glob" => glob(input, ctx).await,
        "Grep" => grep(input, ctx).await,
        "WebFetch" => webfetch(input).await,
        "TodoWrite" => {
            let n = input["todos"].as_array().map(|a| a.len()).unwrap_or(0);
            ToolOutput::ok(format!("Aufgabenliste aktualisiert ({n} Eintraege)."))
        }
        other => ToolOutput::err(format!("Unbekanntes Tool: {other}")),
    }
}

// ---------- Pfade ----------

fn normalize(p: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for c in p.components() {
        match c {
            Component::ParentDir => { out.pop(); }
            Component::CurDir => {}
            other => out.push(other.as_os_str()),
        }
    }
    out
}

/// Normalized comparison key: canonical if possible, no \\?\ prefix, lowercase, forward slashes.
fn path_key(p: &Path) -> String {
    let c = std::fs::canonicalize(p).unwrap_or_else(|_| p.to_path_buf());
    c.to_string_lossy().trim_start_matches(r"\\?\").replace('\\', "/").to_lowercase()
}

/// Locations that hold credentials. Never readable or searchable by agent tools, regardless of permission mode.
fn sensitive_roots() -> &'static Vec<String> {
    static R: std::sync::OnceLock<Vec<String>> = std::sync::OnceLock::new();
    R.get_or_init(|| {
        let mut v: Vec<PathBuf> = vec![crate::store::settings::base_dir(), crate::store::settings::claude_home().join(".credentials.json")];
        if let Some(h) = dirs::home_dir() {
            for s in [".claude/.credentials.json", ".ssh", ".aws", ".azure", ".gnupg", ".git-credentials", ".netrc", ".npmrc", ".docker/config.json", ".config/gh", ".config/gcloud"] { v.push(h.join(s)); }
        }
        if let Some(a) = dirs::config_dir() { v.push(a.join("GitHub CLI")); }
        v.iter().map(|p| path_key(p)).collect()
    })
}

pub fn is_sensitive(p: &Path) -> bool {
    let k = path_key(p);
    sensitive_roots().iter().any(|r| k == *r || k.starts_with(&format!("{r}/")))
}

/// Resolves a path relative to cwd, normalizes it, enforces the project boundary (if restrict, incl. symlinks)
/// and always refuses credential locations.
pub fn resolve(ctx: &ToolCtx, p: &str) -> Result<PathBuf, String> {
    if p.trim().is_empty() { return Err("Pfad fehlt".into()); }
    let pb = PathBuf::from(p);
    let full = normalize(&if pb.is_absolute() { pb } else { ctx.cwd.join(pb) });
    // canonicalize the deepest existing ancestor
    let mut existing = full.clone();
    let mut rest: Vec<std::ffi::OsString> = vec![];
    while !existing.exists() {
        match existing.file_name() {
            Some(n) => rest.push(n.to_os_string()),
            None => break,
        }
        if !existing.pop() { break; }
    }
    let mut canon = std::fs::canonicalize(&existing).unwrap_or(existing);
    for r in rest.into_iter().rev() { canon.push(r); }
    if is_sensitive(&canon) || is_sensitive(&full) {
        return Err(format!("Zugriff verweigert (Zugangsdaten): {}", full.display()));
    }
    if ctx.restrict {
        let root = std::fs::canonicalize(&ctx.cwd).unwrap_or_else(|_| normalize(&ctx.cwd));
        if !canon.starts_with(&root) {
            return Err(format!("Pfad liegt ausserhalb des Projektordners: {}", full.display()));
        }
    }
    Ok(full)
}

fn truncate_middle(s: &str, max: usize) -> String {
    let n = s.chars().count();
    if n <= max { return s.to_string(); }
    let head: String = s.chars().take(max / 2).collect();
    let tail: String = s.chars().skip(n - max / 2).collect();
    format!("{head}\n... [{} Zeichen ausgelassen] ...\n{tail}", n - max)
}

// ---------- Bash ----------

async fn read_capped<R: tokio::io::AsyncRead + Unpin>(mut r: R, cap: usize) -> Vec<u8> {
    use tokio::io::AsyncReadExt;
    let mut out = Vec::new();
    let mut buf = [0u8; 8192];
    loop {
        match r.read(&mut buf).await {
            Ok(0) | Err(_) => break,
            Ok(n) => {
                if out.len() < cap {
                    let take = n.min(cap - out.len());
                    out.extend_from_slice(&buf[..take]);
                }
            }
        }
    }
    out
}

async fn bash(input: &Value, ctx: &ToolCtx) -> ToolOutput {
    let Some(command) = input["command"].as_str() else { return ToolOutput::err("command fehlt"); };
    let timeout_ms = input["timeout"].as_u64().unwrap_or(120_000).clamp(1_000, 600_000);
    let mut cmd;
    if cfg!(windows) {
        cmd = tokio::process::Command::new("powershell.exe");
        cmd.args(["-NoProfile", "-NonInteractive", "-Command"])
            .arg(format!("[Console]::OutputEncoding=[Text.Encoding]::UTF8; {command}"));
        #[cfg(windows)]
        cmd.creation_flags(0x0800_0000);
    } else {
        cmd = tokio::process::Command::new("sh");
        cmd.arg("-c").arg(command);
    }
    cmd.current_dir(&ctx.cwd)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .kill_on_drop(true);
    let mut child = match cmd.spawn() {
        Ok(c) => c,
        Err(e) => return ToolOutput::err(format!("Start fehlgeschlagen: {e}")),
    };
    crate::proc_job::adopt_tokio(&child);
    let (so, se) = (child.stdout.take().unwrap(), child.stderr.take().unwrap());
    let work = async { tokio::join!(read_capped(so, 1 << 20), read_capped(se, 1 << 20), child.wait()) };
    match tokio::time::timeout(Duration::from_millis(timeout_ms), work).await {
        Ok((o, e, st)) => {
            let mut text = String::from_utf8_lossy(&o).into_owned();
            let es = String::from_utf8_lossy(&e);
            if !es.trim().is_empty() {
                if !text.is_empty() && !text.ends_with('\n') { text.push('\n'); }
                text.push_str(&es);
            }
            let code = st.ok().and_then(|s| s.code()).unwrap_or(-1);
            let mut text = truncate_middle(text.trim_end(), MAX_OUTPUT_CHARS);
            if text.is_empty() { text = "(keine Ausgabe)".into(); }
            if code != 0 { text.push_str(&format!("\n[Exit-Code {code}]")); }
            ToolOutput { content: text, is_error: code != 0 }
        }
        Err(_) => {
            let _ = child.start_kill();
            ToolOutput::err(format!("Zeitlimit von {timeout_ms} ms ueberschritten, Prozess beendet."))
        }
    }
}

// ---------- Read / Write / Edit ----------

async fn read(input: &Value, ctx: &ToolCtx) -> ToolOutput {
    let path = match resolve(ctx, input["file_path"].as_str().unwrap_or("")) { Ok(p) => p, Err(e) => return ToolOutput::err(e) };
    match tokio::fs::metadata(&path).await {
        Ok(m) if m.is_dir() => return ToolOutput::err("Pfad ist ein Verzeichnis (Glob oder Bash ls nutzen)."),
        Ok(m) if m.len() > 10 * 1024 * 1024 => return ToolOutput::err("Datei ueber 10 MB, nicht lesbar."),
        Err(e) => return ToolOutput::err(format!("Datei nicht lesbar: {e}")),
        _ => {}
    }
    let bytes = match tokio::fs::read(&path).await { Ok(b) => b, Err(e) => return ToolOutput::err(format!("Lesefehler: {e}")) };
    if bytes.iter().take(8000).any(|&b| b == 0) { return ToolOutput::err("Binaerdatei, nicht als Text lesbar."); }
    let text = String::from_utf8_lossy(&bytes);
    let offset = input["offset"].as_u64().unwrap_or(1).max(1) as usize;
    let limit = input["limit"].as_u64().unwrap_or(2000).clamp(1, 5000) as usize;
    let total = text.lines().count();
    if total == 0 { return ToolOutput::ok("(leere Datei)"); }
    let mut out = String::new();
    for (i, line) in text.lines().enumerate().skip(offset - 1).take(limit) {
        let l: String = if line.chars().count() > 2000 { line.chars().take(2000).collect::<String>() + "..." } else { line.to_string() };
        out.push_str(&format!("{:>6}\t{}\n", i + 1, l));
    }
    if out.is_empty() { return ToolOutput::err(format!("offset {offset} hinter Dateiende ({total} Zeilen).")); }
    if offset - 1 + limit < total { out.push_str(&format!("[... weitere Zeilen bis {total}, mit offset/limit lesen]\n")); }
    ToolOutput::ok(out)
}

async fn write(input: &Value, ctx: &ToolCtx) -> ToolOutput {
    let path = match resolve(ctx, input["file_path"].as_str().unwrap_or("")) { Ok(p) => p, Err(e) => return ToolOutput::err(e) };
    let Some(content) = input["content"].as_str() else { return ToolOutput::err("content fehlt"); };
    if let Some(parent) = path.parent() {
        if let Err(e) = tokio::fs::create_dir_all(parent).await { return ToolOutput::err(format!("Ordner anlegen fehlgeschlagen: {e}")); }
    }
    let existed = path.exists();
    match tokio::fs::write(&path, content).await {
        Ok(_) => ToolOutput::ok(format!("{} {} ({} Zeilen)", if existed { "Aktualisiert" } else { "Erstellt" }, path.display(), content.lines().count())),
        Err(e) => ToolOutput::err(format!("Schreibfehler: {e}")),
    }
}

/// Exakter String-Replace. Liefert (neuer Inhalt, Anzahl Ersetzungen).
pub fn apply_edit(content: &str, old: &str, new: &str, replace_all: bool) -> Result<(String, usize), String> {
    if old.is_empty() { return Err("old_string ist leer".into()); }
    if old == new { return Err("old_string und new_string sind identisch".into()); }
    let count = content.matches(old).count();
    if count == 0 { return Err("old_string nicht gefunden (exakte Uebereinstimmung inkl. Whitespace noetig)".into()); }
    if count > 1 && !replace_all {
        return Err(format!("old_string kommt {count} mal vor; mehr Kontext angeben oder replace_all=true setzen"));
    }
    if replace_all { Ok((content.replace(old, new), count)) } else { Ok((content.replacen(old, new, 1), 1)) }
}

async fn edit(input: &Value, ctx: &ToolCtx) -> ToolOutput {
    let path = match resolve(ctx, input["file_path"].as_str().unwrap_or("")) { Ok(p) => p, Err(e) => return ToolOutput::err(e) };
    let (Some(old), Some(new)) = (input["old_string"].as_str(), input["new_string"].as_str()) else { return ToolOutput::err("old_string/new_string fehlen"); };
    let content = match tokio::fs::read_to_string(&path).await { Ok(c) => c, Err(e) => return ToolOutput::err(format!("Lesefehler: {e}")) };
    match apply_edit(&content, old, new, input["replace_all"].as_bool().unwrap_or(false)) {
        Ok((s, n)) => match tokio::fs::write(&path, s).await {
            Ok(_) => ToolOutput::ok(format!("{n} Ersetzung(en) in {}", path.display())),
            Err(e) => ToolOutput::err(format!("Schreibfehler: {e}")),
        },
        Err(e) => ToolOutput::err(e),
    }
}

// ---------- Glob / Grep ----------

fn expand_braces(p: &str) -> Vec<String> {
    let Some(start) = p.find('{') else { return vec![p.to_string()] };
    let mut depth = 0;
    let mut end = None;
    for (i, c) in p[start..].char_indices() {
        match c { '{' => depth += 1, '}' => { depth -= 1; if depth == 0 { end = Some(start + i); break; } } _ => {} }
    }
    let Some(end) = end else { return vec![p.to_string()] };
    let (pre, post) = (&p[..start], &p[end + 1..]);
    let mut parts = vec![];
    let (mut d, mut last) = (0, start + 1);
    for (i, c) in p[start + 1..end].char_indices() {
        let idx = start + 1 + i;
        match c { '{' => d += 1, '}' => d -= 1, ',' if d == 0 => { parts.push(&p[last..idx]); last = idx + 1; } _ => {} }
    }
    parts.push(&p[last..end]);
    parts.iter().flat_map(|alt| expand_braces(&format!("{pre}{alt}{post}"))).collect()
}

fn gm(p: &[u8], s: &[u8]) -> bool {
    if p.is_empty() { return s.is_empty(); }
    if p.starts_with(b"**/") {
        if gm(&p[3..], s) { return true; }
        return match s.iter().position(|&c| c == b'/') { Some(i) => gm(p, &s[i + 1..]), None => false };
    }
    if p == b"**" { return true; }
    match p[0] {
        b'*' => {
            let mut i = 0;
            loop {
                if gm(&p[1..], &s[i..]) { return true; }
                if i < s.len() && s[i] != b'/' { i += 1 } else { return false }
            }
        }
        b'?' => !s.is_empty() && s[0] != b'/' && gm(&p[1..], &s[1..]),
        c => !s.is_empty() && s[0] == c && gm(&p[1..], &s[1..]),
    }
}

/// Glob-Match auf relativem Pfad mit '/'-Trennern. Muster ohne '/' matchen in jeder Tiefe.
pub fn glob_match(pattern: &str, rel: &str) -> bool {
    let norm = |s: &str| if cfg!(windows) { s.to_lowercase() } else { s.to_string() };
    let rel = norm(rel);
    expand_braces(&norm(pattern)).iter().any(|p| {
        let p = if p.contains('/') { p.clone() } else { format!("**/{p}") };
        gm(p.trim_start_matches("./").as_bytes(), rel.as_bytes())
    })
}

fn walk_files(root: &Path, cap: usize) -> Vec<PathBuf> {
    let mut out = vec![];
    let mut stack = vec![root.to_path_buf()];
    if root.is_file() { return if is_sensitive(root) { vec![] } else { stack }; }
    while let Some(dir) = stack.pop() {
        let Ok(rd) = std::fs::read_dir(&dir) else { continue };
        for e in rd.flatten() {
            let Ok(ft) = e.file_type() else { continue };
            let path = e.path();
            if is_sensitive(&path) { continue; }
            if ft.is_dir() {
                let name = e.file_name();
                if !SKIP_DIRS.iter().any(|s| name == *s) { stack.push(path); }
            } else if ft.is_file() {
                out.push(path);
                if out.len() >= cap { return out; }
            }
        }
    }
    out
}

fn rel_str(root: &Path, p: &Path) -> String {
    p.strip_prefix(root).unwrap_or(p).to_string_lossy().replace('\\', "/")
}

async fn glob(input: &Value, ctx: &ToolCtx) -> ToolOutput {
    let Some(pattern) = input["pattern"].as_str().map(String::from) else { return ToolOutput::err("pattern fehlt"); };
    let root = match input["path"].as_str() { Some(p) if !p.is_empty() => match resolve(ctx, p) { Ok(p) => p, Err(e) => return ToolOutput::err(e) }, _ => ctx.cwd.clone() };
    let res = tokio::task::spawn_blocking(move || {
        let mut hits: Vec<(std::time::SystemTime, String)> = walk_files(&root, 200_000).into_iter()
            .filter_map(|f| {
                let rel = rel_str(&root, &f);
                if glob_match(&pattern, &rel) {
                    let m = f.metadata().and_then(|m| m.modified()).unwrap_or(std::time::UNIX_EPOCH);
                    Some((m, rel))
                } else { None }
            }).collect();
        hits.sort_by(|a, b| b.0.cmp(&a.0));
        hits
    }).await;
    match res {
        Ok(h) if h.is_empty() => ToolOutput::ok("Keine Dateien gefunden."),
        Ok(h) => {
            let total = h.len();
            let mut s: Vec<String> = h.into_iter().take(500).map(|x| x.1).collect();
            if total > 500 { s.push(format!("... {} weitere", total - 500)); }
            ToolOutput::ok(s.join("\n"))
        }
        Err(e) => ToolOutput::err(format!("Glob fehlgeschlagen: {e}")),
    }
}

async fn grep(input: &Value, ctx: &ToolCtx) -> ToolOutput {
    let Some(pat) = input["pattern"].as_str().map(String::from) else { return ToolOutput::err("pattern fehlt"); };
    let root = match input["path"].as_str() { Some(p) if !p.is_empty() => match resolve(ctx, p) { Ok(p) => p, Err(e) => return ToolOutput::err(e) }, _ => ctx.cwd.clone() };
    let re = match regex::RegexBuilder::new(&pat).case_insensitive(input["-i"].as_bool().unwrap_or(false)).build() {
        Ok(r) => r, Err(e) => return ToolOutput::err(format!("Ungueltiges Regex: {e}")),
    };
    let glob_f = input["glob"].as_str().map(String::from);
    let mode = input["output_mode"].as_str().unwrap_or("files_with_matches").to_string();
    let numbers = input["-n"].as_bool().unwrap_or(true);
    let head = input["head_limit"].as_u64().unwrap_or(250) as usize;
    let res = tokio::task::spawn_blocking(move || {
        let mut lines: Vec<String> = vec![];
        let base = if root.is_file() { root.parent().unwrap_or(&root).to_path_buf() } else { root.clone() };
        'files: for f in walk_files(&root, 200_000) {
            let rel = rel_str(&base, &f);
            if let Some(g) = &glob_f { if !glob_match(g, &rel) { continue; } }
            let Ok(meta) = f.metadata() else { continue };
            if meta.len() > 2 * 1024 * 1024 { continue; }
            let Ok(bytes) = std::fs::read(&f) else { continue };
            if bytes.iter().take(8000).any(|&b| b == 0) { continue; }
            let text = String::from_utf8_lossy(&bytes);
            let mut count = 0;
            for (i, l) in text.lines().enumerate() {
                if re.is_match(l) {
                    count += 1;
                    if mode == "content" {
                        let shown: String = l.chars().take(400).collect();
                        lines.push(if numbers { format!("{rel}:{}:{shown}", i + 1) } else { format!("{rel}:{shown}") });
                        if lines.len() >= head { break 'files; }
                    } else if mode == "files_with_matches" { break; }
                }
            }
            if count > 0 {
                match mode.as_str() {
                    "files_with_matches" => lines.push(rel.clone()),
                    "count" => lines.push(format!("{rel}:{count}")),
                    _ => {}
                }
                if lines.len() >= head { break; }
            }
        }
        lines
    }).await;
    match res {
        Ok(l) if l.is_empty() => ToolOutput::ok("Keine Treffer."),
        Ok(l) => ToolOutput::ok(truncate_middle(&l.join("\n"), MAX_OUTPUT_CHARS)),
        Err(e) => ToolOutput::err(format!("Grep fehlgeschlagen: {e}")),
    }
}

// ---------- WebFetch ----------

fn html_to_text(html: &str) -> String {
    let mut s = html.to_string();
    for tag in ["script", "style", "noscript", "svg"] {
        let re = regex::RegexBuilder::new(&format!(r"<{tag}\b.*?</{tag}>")).case_insensitive(true).dot_matches_new_line(true).build().unwrap();
        s = re.replace_all(&s, "").into_owned();
    }
    let s = regex::Regex::new(r"(?i)<(br|/p|/div|/li|/h[1-6]|/tr)\b[^>]*>").unwrap().replace_all(&s, "\n");
    let s = regex::Regex::new(r"<[^>]+>").unwrap().replace_all(&s, "");
    let s = s.replace("&nbsp;", " ").replace("&amp;", "&").replace("&lt;", "<").replace("&gt;", ">").replace("&quot;", "\"").replace("&#39;", "'");
    let s = regex::Regex::new(r"[ \t]+").unwrap().replace_all(&s, " ");
    regex::Regex::new(r"\n\s*\n+").unwrap().replace_all(s.trim(), "\n\n").into_owned()
}

async fn webfetch(input: &Value) -> ToolOutput {
    use futures_util::StreamExt;
    let Some(url) = input["url"].as_str() else { return ToolOutput::err("url fehlt"); };
    if !(url.starts_with("http://") || url.starts_with("https://")) { return ToolOutput::err("Nur http(s)-URLs erlaubt"); }
    static CLIENT: std::sync::OnceLock<reqwest::Client> = std::sync::OnceLock::new();
    let client = CLIENT.get_or_init(|| reqwest::Client::builder().timeout(Duration::from_secs(30)).user_agent("katana-code").build().unwrap());
    let resp = match client.get(url).send().await { Ok(r) => r, Err(e) => return ToolOutput::err(format!("Abruf fehlgeschlagen: {e}")) };
    let status = resp.status();
    let is_html = resp.headers().get("content-type").and_then(|v| v.to_str().ok()).map(|v| v.contains("html")).unwrap_or(false);
    let mut body = Vec::new();
    let mut stream = resp.bytes_stream();
    while let Some(chunk) = stream.next().await {
        match chunk { Ok(c) => { body.extend_from_slice(&c); if body.len() > 2 << 20 { break; } } Err(e) => return ToolOutput::err(format!("Lesefehler: {e}")) }
    }
    let raw = String::from_utf8_lossy(&body);
    let text = if is_html { html_to_text(&raw) } else { raw.into_owned() };
    let mut out = format!("[HTTP {status}] {url}\n");
    if let Some(p) = input["prompt"].as_str() { out.push_str(&format!("Aufgabe: {p}\n")); }
    out.push('\n');
    out.push_str(&truncate_middle(&text, 40_000));
    ToolOutput { content: out, is_error: !status.is_success() }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn edit_unique_and_all() {
        assert_eq!(apply_edit("a b a", "b", "c", false).unwrap(), ("a c a".to_string(), 1));
        assert!(apply_edit("a b a", "a", "x", false).is_err());
        assert_eq!(apply_edit("a b a", "a", "x", true).unwrap(), ("x b x".to_string(), 2));
        assert!(apply_edit("abc", "zzz", "x", false).is_err());
        assert!(apply_edit("abc", "a", "a", false).is_err());
        assert!(apply_edit("abc", "", "a", false).is_err());
    }

    #[test]
    fn glob_matching() {
        assert!(glob_match("**/*.rs", "src/backend/api.rs"));
        assert!(glob_match("*.rs", "src/main.rs"));
        assert!(glob_match("src/**/*.rs", "src/main.rs"));
        assert!(!glob_match("src/*.rs", "src/a/main.rs"));
        assert!(glob_match("*.{rs,toml}", "Cargo.toml"));
        assert!(!glob_match("*.rs", "main.py"));
    }

    #[test]
    fn path_restriction() {
        let cwd = std::env::temp_dir();
        let ctx = ToolCtx { cwd: cwd.clone(), restrict: true };
        assert!(resolve(&ctx, "sub/file.txt").is_ok());
        assert!(resolve(&ctx, "../../../outside.txt").is_err());
    }

    #[test]
    fn credentials_are_blocked_even_unrestricted() {
        let ctx = ToolCtx { cwd: std::env::temp_dir(), restrict: false };
        let home = dirs::home_dir().unwrap();
        for p in [".claude/.credentials.json", ".ssh/id_rsa", ".git-credentials", ".netrc"] {
            assert!(resolve(&ctx, &home.join(p).to_string_lossy()).is_err(), "{p}");
        }
        assert!(resolve(&ctx, &crate::store::settings::base_dir().join("apikey.txt").to_string_lossy()).is_err());
        assert!(resolve(&ctx, "ok.txt").is_ok());
    }

    #[test]
    fn permissions() {
        assert_eq!(decision("Bash", &PermissionMode::Default), Decision::Ask);
        assert_eq!(decision("Edit", &PermissionMode::AcceptEdits), Decision::Allow);
        assert_eq!(decision("Edit", &PermissionMode::Plan), Decision::Deny);
        assert_eq!(decision("Read", &PermissionMode::Plan), Decision::Allow);
        assert_eq!(decision("Bash", &PermissionMode::BypassPermissions), Decision::Allow);
        assert_eq!(decision("Edit", &PermissionMode::Auto), Decision::Allow);
        assert_eq!(decision("Bash", &PermissionMode::Auto), Decision::Ask);
        assert_eq!(decision("Bash", &PermissionMode::DontAsk), Decision::Deny);
    }
}

// change 001 - Tools Bash Read Write Edit Glob Grep WebFetch TodoWrite mit Permission-Entscheidung und Pfad-Begrenzung
// change 002 - Security: Zugangsdaten-Pfade (Claude Login, SSH, gh, App-Daten) fuer alle Tools gesperrt - auch Glob und Grep
// change 003 - echte ~/.claude/.credentials.json immer sperren, auch wenn KATANA_CLAUDE_DIR umgebogen ist
// change 004 - Modi Auto und DontAsk fuer das API-Backend
// change 005 - Befehle im Job-Objekt: enden mit der App
