//! Session-Persistenz: eine JSON-Datei je Session + kleine Meta-Datei fuer den schnellen Index.
//! Zusaetzlich Nur-Lese-Import vorhandener Claude-Code-Sessions (~/.claude/projects/*/*.jsonl).
use super::settings::{atomic_write, base_dir, claude_home};
use crate::core::{Block, PermissionMode, SessionConfig, SessionRecord, BackendKind};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};

pub const DEFAULT_TITLE: &str = "Neue Session";
const CLI_PREFIX: &str = "cli:";

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub enum Source { Local, ClaudeCli }

/// Leichte Metadaten fuer die Seitenleiste (keine Blocks).
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct IndexEntry {
    pub id: String,
    pub title: String,
    pub cwd: PathBuf,
    pub updated_unix: u64,
    pub cost_usd: f64,
    pub source: Source,
    #[serde(default)]
    pub tokens: u64,
    #[serde(default)]
    pub chat_only: bool,
    /// Claude CLI session id behind a local session ("" = none), to hide the CLI duplicate.
    #[serde(default)]
    pub cli_id: Option<String>,
}

pub struct Store { dir: PathBuf }

fn now() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}

fn valid_id(id: &str) -> bool {
    !id.is_empty() && id.len() <= 100 && id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
}

/// Titel aus erster User-Nachricht: erste nichtleere Zeile, max. 60 Zeichen.
pub fn title_from_text(t: &str) -> String {
    let line = t.lines().map(str::trim).find(|l| !l.is_empty()).unwrap_or("");
    let mut s: String = line.chars().take(60).collect();
    if line.chars().count() > 60 { s.push('…'); }
    s
}

/// Setzt Titel automatisch, solange er leer/Default ist und eine User-Nachricht existiert.
/// Titel ist noch automatisch (Standard oder erste Zeile der ersten Nachricht) und darf ersetzt werden.
pub fn has_auto_title(rec: &SessionRecord) -> bool {
    if rec.title.trim().is_empty() || rec.title == DEFAULT_TITLE { return true; }
    rec.blocks.iter().find_map(|b| if let Block::User(t) = b { Some(title_from_text(t)) } else { None })
        .is_some_and(|t| t == rec.title)
}

/// Prompt für einen kurzen Titel aus der ersten Frage und dem Anfang der Antwort.
pub fn title_prompt(user: &str, answer: &str) -> String {
    let u: String = user.chars().take(1500).collect();
    let a: String = answer.chars().take(1500).collect();
    format!("Give this conversation a short title of 2 to 6 words, in the language of the user's message. \
Reply with the title only: no quotes, no trailing period, no emoji.\n\nUser:\n{u}\n\nAssistant:\n{a}")
}

/// Antwort des Modells zu einem sauberen Titel machen (erste Zeile, ohne Anführungszeichen und Markdown).
pub fn clean_title(raw: &str) -> String {
    let line = raw.lines().map(str::trim).find(|l| !l.is_empty()).unwrap_or("");
    let line = line.strip_prefix("Title:").or_else(|| line.strip_prefix("Titel:")).unwrap_or(line).trim();
    let t = line.trim_matches(|c: char| matches!(c, '"' | '\'' | '„' | '“' | '”' | '*' | '#' | '`') || c.is_whitespace());
    let t = t.trim_end_matches(['.', '!', ':']).trim();
    let mut s: String = t.chars().take(60).collect();
    if t.chars().count() > 60 { s.push('…'); }
    s
}

pub fn auto_title(rec: &mut SessionRecord) {
    if rec.title.trim().is_empty() || rec.title == DEFAULT_TITLE {
        if let Some(Block::User(t)) = rec.blocks.iter().find(|b| matches!(b, Block::User(_))) {
            let t = title_from_text(t);
            if !t.is_empty() { rec.title = t; }
        }
    }
}

pub fn new_record(cfg: SessionConfig) -> SessionRecord {
    let t = now();
    SessionRecord {
        id: uuid::Uuid::new_v4().to_string(),
        title: DEFAULT_TITLE.into(),
        cli_session_id: cfg.resume_id.clone(),
        cfg,
        blocks: Vec::new(),
        created_unix: t,
        updated_unix: t,
        total_cost_usd: 0.0, tokens_in: 0, tokens_out: 0, turns: 0, last_context: 0, turn_uuids: vec![], turn_stats: vec![],
    }
}

#[cfg(test)]
mod title_tests {
    use super::*;
    #[test]
    fn clean_title_strips_noise() {
        assert_eq!(clean_title("\"Rust-Fehler beheben.\"\n"), "Rust-Fehler beheben");
        assert_eq!(clean_title("Titel: **Pläne für Berlin**"), "Pläne für Berlin");
        assert_eq!(clean_title("\n\n  # Kurzer Titel  \nmehr"), "Kurzer Titel");
        assert!(clean_title(&"x".repeat(100)).ends_with('…'));
    }
    #[test]
    fn auto_title_detection() {
        let mut cfg = SessionConfig::new(BackendKind::Cli, "default".into(), std::env::temp_dir(), PermissionMode::Default);
        cfg.chat_only = true;
        let mut rec = new_record(cfg);
        assert!(has_auto_title(&rec));
        rec.blocks.push(Block::User("Wie koche ich Reis?\nDetails".into()));
        rec.title = "Wie koche ich Reis?".into();
        assert!(has_auto_title(&rec));
        rec.title = "Mein Reis".into();
        assert!(!has_auto_title(&rec));
    }
}

/// Gruppierung nach Projekt (cwd); Gruppen und Eintraege nach Aktualitaet absteigend.
#[allow(dead_code)]
pub fn group_by_project(entries: Vec<IndexEntry>) -> Vec<(PathBuf, Vec<IndexEntry>)> {
    let mut map: HashMap<PathBuf, Vec<IndexEntry>> = HashMap::new();
    for e in entries { map.entry(e.cwd.clone()).or_default().push(e); }
    let mut v: Vec<_> = map.into_iter().collect();
    for (_, l) in v.iter_mut() { l.sort_by(|a, b| b.updated_unix.cmp(&a.updated_unix)); }
    v.sort_by(|a, b| b.1[0].updated_unix.cmp(&a.1[0].updated_unix));
    v
}

impl Store {
    pub fn open_default() -> Store { Store::new(base_dir()) }
    pub fn new(base: impl Into<PathBuf>) -> Store { Store { dir: base.into().join("sessions") } }

    fn path(&self, id: &str) -> PathBuf { self.dir.join(format!("{id}.json")) }
    fn meta_path(&self, id: &str) -> PathBuf { self.dir.join(format!("{id}.meta")) }
    /// Gibt es eine lokal gespeicherte Session mit dieser ID?
    pub fn has(&self, id: &str) -> bool { self.path(id).exists() }

    /// Atomar speichern (Session + Meta). Fuer die UI: debounced aufrufen (z.B. alle 1-2 s bei Aenderung).
    pub fn save(&self, rec: &SessionRecord) -> anyhow::Result<()> {
        anyhow::ensure!(valid_id(&rec.id), "ungueltige Session-ID");
        let mut title_rec = rec.clone_title_only();
        auto_title(&mut title_rec);
        let meta = IndexEntry {
            id: rec.id.clone(),
            title: title_rec.title,
            cwd: rec.cfg.cwd.clone(),
            updated_unix: rec.updated_unix,
            cost_usd: rec.total_cost_usd,
            source: Source::Local,
            tokens: rec.tokens_in + rec.tokens_out,
            chat_only: rec.cfg.chat_only,
            cli_id: Some(rec.cli_session_id.clone().unwrap_or_default()),
        };
        atomic_write(&self.path(&rec.id), &serde_json::to_vec(rec)?)?;
        atomic_write(&self.meta_path(&rec.id), &serde_json::to_vec(&meta)?)?;
        Ok(())
    }

    pub fn load(&self, id: &str) -> anyhow::Result<SessionRecord> {
        if let Some(cli) = id.strip_prefix(CLI_PREFIX) { return import_cli(cli); }
        anyhow::ensure!(valid_id(id), "ungueltige Session-ID");
        let mut rec: SessionRecord = serde_json::from_slice(&std::fs::read(self.path(id))?)?;
        auto_title(&mut rec);
        Ok(rec)
    }

    pub fn delete(&self, id: &str) -> anyhow::Result<()> {
        anyhow::ensure!(valid_id(id), "ungueltige Session-ID");
        let _ = std::fs::remove_file(self.meta_path(id));
        match std::fs::remove_file(self.path(id)) {
            Ok(()) => Ok(()),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
            Err(e) => Err(e.into()),
        }
    }

    /// Umbenennen: aendert nur Titel (laedt die Session einmal, schreibt neu).
    pub fn rename(&self, id: &str, title: &str) -> anyhow::Result<()> {
        let mut rec = self.load(id)?;
        rec.title = title.trim().to_string();
        if rec.title.is_empty() { rec.title = DEFAULT_TITLE.into(); }
        self.save(&rec)
    }

    /// Nur lokale Sessions, nur Meta-Dateien (kein Laden der Blocks). Neueste zuerst.
    pub fn list_index(&self) -> Vec<IndexEntry> {
        let mut out = Vec::new();
        let Ok(rd) = std::fs::read_dir(&self.dir) else { return out };
        for ent in rd.flatten() {
            let p = ent.path();
            match p.extension().and_then(|e| e.to_str()) {
                Some("meta") => {
                    if let Some(mut e) = std::fs::read(&p).ok().and_then(|b| serde_json::from_slice::<IndexEntry>(&b).ok()) {
                        // old meta without cli_id: read the session once and rewrite the meta
                        if e.cli_id.is_none() {
                            if let Ok(rec) = self.load(&e.id) { let _ = self.save(&rec); e.cli_id = Some(rec.cli_session_id.unwrap_or_default()); }
                        }
                        out.push(e);
                    }
                }
                Some("json") => {
                    // Fallback: Session ohne Meta-Datei einmalig voll lesen und Meta nachziehen.
                    let stem = p.file_stem().and_then(|s| s.to_str()).unwrap_or("").to_string();
                    if !self.meta_path(&stem).exists() {
                        if let Ok(rec) = self.load(&stem) {
                            let _ = self.save(&rec);
                        }
                    }
                }
                _ => {}
            }
        }
        out.sort_by(|a, b| b.updated_unix.cmp(&a.updated_unix));
        out
    }

    /// Lokale + importierbare Claude-CLI-Sessions (CLI-Sessions, die schon lokal fortgesetzt wurden, werden nicht doppelt gelistet).
    #[allow(dead_code)]
    pub fn list_all(&self) -> Vec<IndexEntry> {
        let mut local = self.list_index();
        merge_cli(&mut local, list_cli_index());
        local
    }

}

/// Adds CLI sessions that are not already continued as a local session; newest first.
pub fn merge_cli(local: &mut Vec<IndexEntry>, cli: Vec<IndexEntry>) {
    let known: std::collections::HashSet<String> = local.iter().filter_map(|e| e.cli_id.clone()).filter(|s| !s.is_empty()).collect();
    for e in cli {
        if !known.contains(e.id.trim_start_matches(CLI_PREFIX)) { local.push(e); }
    }
    local.sort_by(|a, b| b.updated_unix.cmp(&a.updated_unix));
}

impl SessionRecord {
    /// Billige Kopie nur mit Feldern, die fuer den Titel relevant sind (erste User-Nachricht).
    fn clone_title_only(&self) -> SessionRecord {
        SessionRecord {
            id: self.id.clone(),
            title: self.title.clone(),
            cfg: self.cfg.clone(),
            cli_session_id: None,
            blocks: self.blocks.iter().find(|b| matches!(b, Block::User(_))).cloned().into_iter().collect(),
            created_unix: 0,
            updated_unix: 0,
            total_cost_usd: 0.0, tokens_in: 0, tokens_out: 0, turns: 0, last_context: 0, turn_uuids: vec![], turn_stats: vec![],
        }
    }
}

// ---------------- Claude-CLI-Import (nur lesen) ----------------

fn projects_dir() -> PathBuf { claude_home().join("projects") }

/// Minimaler ISO-8601-Parser ("2026-12-13T17:45:06.090Z") -> Unix-Sekunden.
pub fn parse_iso(s: &str) -> Option<u64> {
    let b = s.as_bytes();
    if b.len() < 19 { return None; }
    let n = |r: std::ops::Range<usize>| s.get(r)?.parse::<i64>().ok();
    let (y, m, d, hh, mm, ss) = (n(0..4)?, n(5..7)?, n(8..10)?, n(11..13)?, n(14..16)?, n(17..19)?);
    let y2 = if m <= 2 { y - 1 } else { y };
    let era = y2.div_euclid(400);
    let yoe = y2 - era * 400;
    let doy = (153 * (if m > 2 { m - 3 } else { m + 9 }) + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    let days = era * 146097 + doe - 719468;
    u64::try_from(days * 86400 + hh * 3600 + mm * 60 + ss).ok()
}

fn mtime_unix(p: &Path) -> u64 {
    std::fs::metadata(p).and_then(|m| m.modified()).ok()
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map(|d| d.as_secs()).unwrap_or(0)
}

/// Text einer User-Nachricht (String oder Array mit text-Teilen); tool_result-Teile separat.
fn user_text(content: &serde_json::Value) -> String {
    match content {
        serde_json::Value::String(s) => s.clone(),
        serde_json::Value::Array(a) => a.iter()
            .filter(|p| p.get("type").and_then(|t| t.as_str()) == Some("text"))
            .filter_map(|p| p.get("text").and_then(|t| t.as_str()))
            .collect::<Vec<_>>().join("\n"),
        _ => String::new(),
    }
}

fn is_real_user_text(t: &str) -> bool {
    let t = t.trim();
    !t.is_empty() && !t.starts_with('<') && !t.starts_with("Caveat:") && !t.starts_with("[Request interrupted")
}

fn tool_result_text(c: &serde_json::Value) -> String {
    match c {
        serde_json::Value::String(s) => s.clone(),
        serde_json::Value::Array(a) => a.iter().filter_map(|p| p.get("text").and_then(|t| t.as_str())).collect::<Vec<_>>().join("\n"),
        other => other.to_string(),
    }
}

/// Index aller Claude-CLI-Sessions. Liest je Datei nur den Anfang (max. 200 Zeilen) fuer Titel/cwd.
/// Titel und cwd stehen am Dateianfang und aendern sich nicht mehr: einmal gefunden, kommen sie aus dem Cache,
/// danach wird je Datei nur noch das Aenderungsdatum gelesen.
pub fn list_cli_index() -> Vec<IndexEntry> {
    use std::collections::HashMap;
    use std::sync::Mutex;
    // Pfad -> (mtime beim letzten Lesen, gefundener Titel und cwd)
    type Cache = Mutex<HashMap<PathBuf, (u64, Option<(String, PathBuf)>)>>;
    static CACHE: std::sync::OnceLock<Cache> = std::sync::OnceLock::new();
    let cache = CACHE.get_or_init(|| Mutex::new(HashMap::new()));
    let mut out = Vec::new();
    let Ok(dirs) = std::fs::read_dir(projects_dir()) else { return out };
    for d in dirs.flatten() {
        let Ok(files) = std::fs::read_dir(d.path()) else { continue };
        for f in files.flatten() {
            let p = f.path();
            if p.extension().and_then(|e| e.to_str()) != Some("jsonl") { continue; }
            let Some(sid) = p.file_stem().and_then(|s| s.to_str()).map(String::from) else { continue };
            let mtime = mtime_unix(&p);
            let cached = cache.lock().ok().and_then(|c| c.get(&p).cloned());
            let known = match cached {
                Some((_, Some(tc))) => Some(Some(tc)),
                Some((m, None)) if m == mtime => Some(None), // leer oder ohne cwd und seitdem unveraendert
                _ => None,
            };
            if let Some(k) = known {
                if let Some((title, cwd)) = k {
                    out.push(IndexEntry { id: format!("{CLI_PREFIX}{sid}"), title, cwd, updated_unix: mtime, cost_usd: 0.0, source: Source::ClaudeCli, tokens: 0, chat_only: false, cli_id: None });
                }
                continue;
            }
            let Ok(file) = std::fs::File::open(&p) else { continue };
            let (mut title, mut cwd) = (String::new(), None::<PathBuf>);
            for line in BufReader::new(file).lines().take(200).map_while(Result::ok) {
                let Ok(v) = serde_json::from_str::<serde_json::Value>(&line) else { continue };
                if cwd.is_none() {
                    if let Some(c) = v.get("cwd").and_then(|c| c.as_str()) { cwd = Some(PathBuf::from(c)); }
                }
                if title.is_empty() && v.get("type").and_then(|t| t.as_str()) == Some("user")
                    && v.get("isSidechain").and_then(|s| s.as_bool()) != Some(true)
                    && v.get("isMeta").and_then(|s| s.as_bool()) != Some(true)
                {
                    if let Some(c) = v.get("message").and_then(|m| m.get("content")) {
                        let t = user_text(c);
                        if is_real_user_text(&t) { title = title_from_text(&t); }
                    }
                }
                if !title.is_empty() && cwd.is_some() { break; }
            }
            let found = cwd.filter(|_| !title.is_empty()).map(|c| (title.clone(), c));
            if let Ok(mut c) = cache.lock() { c.insert(p.clone(), (mtime, found.clone())); }
            let Some((title, cwd)) = found else { continue }; // leer oder ohne cwd (z.B. nur Metadaten)
            out.push(IndexEntry { id: format!("{CLI_PREFIX}{sid}"), title, cwd, updated_unix: mtime, cost_usd: 0.0, source: Source::ClaudeCli, tokens: 0, chat_only: false, cli_id: None });
        }
    }
    out.sort_by(|a, b| b.updated_unix.cmp(&a.updated_unix));
    out
}

fn find_cli_file(sid: &str) -> Option<PathBuf> {
    if !valid_id(sid) { return None; }
    for d in std::fs::read_dir(projects_dir()).ok()?.flatten() {
        let p = d.path().join(format!("{sid}.jsonl"));
        if p.is_file() { return Some(p); }
    }
    None
}

/// Importiert eine CLI-Session (id mit oder ohne Praefix `cli:`) als SessionRecord. Robust gegen unbekannte/defekte Zeilen.
/// `cfg.resume_id` = CLI-Session-ID, damit sie per `--resume` fortgesetzt werden kann.
pub fn import_cli(id: &str) -> anyhow::Result<SessionRecord> {
    let sid = id.strip_prefix(CLI_PREFIX).unwrap_or(id);
    let path = find_cli_file(sid).ok_or_else(|| anyhow::anyhow!("CLI-Session {sid} nicht gefunden"))?;
    let file = std::fs::File::open(&path)?;
    let (mut blocks, mut cwd, mut model) = (Vec::<Block>::new(), None::<PathBuf>, String::new());
    let mut pending: HashMap<String, usize> = HashMap::new(); // tool_use id -> Index in blocks
    let (mut first_ts, mut last_ts) = (None::<u64>, None::<u64>);
    let mut turn_uuids: Vec<(usize, String)> = vec![];
    let mut last_uuid: Option<String> = None;
    for line in BufReader::new(file).lines().map_while(Result::ok) {
        let Ok(v) = serde_json::from_str::<serde_json::Value>(&line) else { continue };
        if let Some(ts) = v.get("timestamp").and_then(|t| t.as_str()).and_then(parse_iso) {
            first_ts.get_or_insert(ts);
            last_ts = Some(ts);
        }
        if cwd.is_none() {
            if let Some(c) = v.get("cwd").and_then(|c| c.as_str()) { cwd = Some(PathBuf::from(c)); }
        }
        if v.get("isSidechain").and_then(|s| s.as_bool()) == Some(true) { continue; }
        let Some(content) = v.get("message").and_then(|m| m.get("content")) else { continue };
        match v.get("type").and_then(|t| t.as_str()) {
            Some("user") => {
                if v.get("isMeta").and_then(|s| s.as_bool()) == Some(true) { continue; }
                if let Some(arr) = content.as_array() {
                    for part in arr {
                        if part.get("type").and_then(|t| t.as_str()) == Some("tool_result") {
                            let tid = part.get("tool_use_id").and_then(|t| t.as_str()).unwrap_or("");
                            if let Some(&i) = pending.get(tid) {
                                if let Block::Tool { output, is_error, .. } = &mut blocks[i] {
                                    *output = Some(tool_result_text(part.get("content").unwrap_or(&serde_json::Value::Null)));
                                    *is_error = part.get("is_error").and_then(|b| b.as_bool()).unwrap_or(false);
                                }
                            }
                        }
                    }
                }
                let t = user_text(content);
                if is_real_user_text(&t) {
                    if let Some(u) = &last_uuid { turn_uuids.push((blocks.len(), u.clone())); }
                    blocks.push(Block::User(t));
                }
                if let Some(u) = v.get("uuid").and_then(|u| u.as_str()) { last_uuid = Some(u.to_string()); }
            }
            Some("assistant") => {
                if let Some(u) = v.get("uuid").and_then(|u| u.as_str()) { last_uuid = Some(u.to_string()); }
                if let Some(m) = v.get("message").and_then(|m| m.get("model")).and_then(|m| m.as_str()) {
                    if !m.starts_with('<') { model = m.to_string(); }
                }
                match content {
                    serde_json::Value::String(s) if !s.trim().is_empty() => blocks.push(Block::Assistant(s.clone())),
                    serde_json::Value::Array(arr) => for part in arr {
                        match part.get("type").and_then(|t| t.as_str()) {
                            Some("text") => if let Some(t) = part.get("text").and_then(|t| t.as_str()) {
                                if !t.trim().is_empty() { blocks.push(Block::Assistant(t.to_string())); }
                            },
                            Some("thinking") => if let Some(t) = part.get("thinking").and_then(|t| t.as_str()) {
                                if !t.trim().is_empty() { blocks.push(Block::Thinking(t.to_string())); }
                            },
                            Some("tool_use") => {
                                let tid = part.get("id").and_then(|t| t.as_str()).unwrap_or("").to_string();
                                pending.insert(tid.clone(), blocks.len());
                                blocks.push(Block::Tool {
                                    id: tid,
                                    name: part.get("name").and_then(|t| t.as_str()).unwrap_or("?").to_string(),
                                    input: part.get("input").cloned().unwrap_or(serde_json::Value::Null),
                                    output: None,
                                    is_error: false,
                                });
                            }
                            _ => {}
                        }
                    },
                    _ => {}
                }
            }
            _ => {}
        }
    }
    let cwd = cwd.unwrap_or_default();
    let mtime = mtime_unix(&path);
    let mut rec = SessionRecord {
        id: format!("{CLI_PREFIX}{sid}"),
        title: DEFAULT_TITLE.into(),
        cfg: SessionConfig { resume_id: Some(sid.to_string()), ..SessionConfig::new(BackendKind::Cli, if model.is_empty() { "sonnet".into() } else { model }, cwd, PermissionMode::Default) },
        cli_session_id: Some(sid.to_string()),
        blocks,
        created_unix: first_ts.unwrap_or(mtime),
        updated_unix: last_ts.unwrap_or(mtime),
        total_cost_usd: 0.0, tokens_in: 0, tokens_out: 0, turns: 0, last_context: 0, turn_uuids, turn_stats: vec![],
    };
    auto_title(&mut rec);
    Ok(rec)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tmp() -> PathBuf {
        let p = std::env::temp_dir().join(format!("kt-sessions-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&p).unwrap();
        p
    }
    fn cfg(cwd: &str) -> SessionConfig {
        SessionConfig::new(BackendKind::Api, "sonnet".into(), cwd.into(), PermissionMode::Default)
    }

    #[test]
    fn save_load_rename_delete_group() {
        let d = tmp();
        let st = Store::new(&d);
        let mut a = new_record(cfg("/p1"));
        a.blocks.push(Block::User("Hallo Welt\nzweite Zeile".into()));
        a.updated_unix = 100;
        let mut b = new_record(cfg("/p1"));
        b.updated_unix = 200;
        let mut c = new_record(cfg("/p2"));
        c.updated_unix = 150;
        for r in [&a, &b, &c] { st.save(r).unwrap(); }
        let idx = st.list_index();
        assert_eq!(idx.len(), 3);
        assert_eq!(idx.iter().find(|e| e.id == a.id).unwrap().title, "Hallo Welt");
        assert_eq!(st.load(&a.id).unwrap().title, "Hallo Welt");
        let g = group_by_project(idx);
        assert_eq!(g.len(), 2);
        assert_eq!(g[0].0, PathBuf::from("/p1"));
        assert_eq!(g[0].1[0].id, b.id);
        st.rename(&a.id, "Mein Titel").unwrap();
        assert_eq!(st.list_index().iter().find(|e| e.id == a.id).unwrap().title, "Mein Titel");
        st.delete(&a.id).unwrap();
        assert_eq!(st.list_index().len(), 2);
        assert!(st.save(&SessionRecord { id: "../x".into(), ..b.clone() }).is_err());
        let _ = std::fs::remove_dir_all(d);
    }

    #[test]
    fn iso_parse() {
        assert_eq!(parse_iso("1970-01-02T00:00:01.000Z"), Some(86401));
        assert_eq!(parse_iso("2026-12-13T17:45:06.090Z"), Some(1797183906));
    }

    #[test]
    fn cli_import() {
        let d = tmp();
        let proj = d.join("projects").join("C--x");
        std::fs::create_dir_all(&proj).unwrap();
        let lines = [
            r#"{"type":"mode","mode":"normal"}"#,
            "kaputte zeile {",
            r#"{"type":"user","cwd":"C:\\x","timestamp":"2026-12-13T17:45:06.090Z","message":{"role":"user","content":"fix den bug"}}"#,
            r#"{"type":"assistant","message":{"model":"claude-opus-5-5","content":[{"type":"text","text":"ok"},{"type":"tool_use","id":"t1","name":"Bash","input":{"command":"ls"}}]}}"#,
            r#"{"type":"user","message":{"role":"user","content":[{"type":"tool_result","tool_use_id":"t1","content":"datei.txt","is_error":false}]}}"#,
            r#"{"type":"unbekannt","foo":1}"#,
        ];
        std::fs::write(proj.join("abc-123.jsonl"), lines.join("\n")).unwrap();
        // Env nur in diesem Test setzen; Tests dieses Moduls nutzen sonst kein claude_home.
        unsafe { std::env::set_var("KATANA_CLAUDE_DIR", &d); }
        let idx = list_cli_index();
        assert_eq!(idx.len(), 1);
        assert_eq!(idx[0].title, "fix den bug");
        assert_eq!(idx[0].cwd, PathBuf::from("C:\\x"));
        let rec = import_cli("cli:abc-123").unwrap();
        assert_eq!(rec.cfg.resume_id.as_deref(), Some("abc-123"));
        assert_eq!(rec.blocks.len(), 3);
        assert!(matches!(&rec.blocks[2], Block::Tool { output: Some(o), .. } if o == "datei.txt"));
        unsafe { std::env::remove_var("KATANA_CLAUDE_DIR"); }
        let _ = std::fs::remove_dir_all(d);
    }
}

// change 001 - Store fuer Sessions (atomar, Meta-Index, lazy), Gruppierung, Auto-Titel, CLI-Import
// change 002 - Token-Zaehler und chat_only im Index
// change 003 - CLI-Session-ID im Index, merge_cli fuer die Seitenleiste, abgebrochene Anfragen nicht als Titel
// change 004 - Turn-uuids beim CLI-Import merken - fuer Nachricht bearbeiten
// change 005 - Turn-Statistik
// change 006 - has_auto_title, title_prompt und clean_title fuer automatische Titel per Haiku
// change 007 - CLI-Index mit Cache je Datei: Titel und cwd nur einmal lesen
// change 008 - Store::has fuer gespeicherte Sessions
