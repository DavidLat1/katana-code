//! Skills: SKILL.md folders from the Claude CLI (user, project, plugins) and from the Claude desktop app.
//! Claude CLI sessions run CLI skills natively; desktop skills and every other model get the
//! skill instructions injected into the prompt.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Source {
    /// ~/.claude/skills
    User,
    /// <project>/.claude/skills
    Project,
    /// Installed Claude CLI plugin (name is plugin:skill)
    Plugin,
    /// Claude desktop app
    Desktop,
}

impl Source {
    /// The Claude CLI knows these skills itself.
    pub fn is_cli(self) -> bool { self != Source::Desktop }
    pub fn label(self) -> &'static str {
        match self { Source::User | Source::Project | Source::Plugin => "CLI", Source::Desktop => "Desktop" }
    }
}

#[derive(Clone, Debug)]
pub struct Skill {
    /// Command name without slash, e.g. "pdf" or "frontend-design:frontend-design".
    pub name: String,
    pub desc: String,
    /// Folder containing SKILL.md.
    pub dir: PathBuf,
    pub source: Source,
}

/// Reads name and description from the YAML frontmatter.
fn parse_frontmatter(text: &str) -> (Option<String>, String) {
    let mut name = None;
    let mut desc = String::new();
    let mut lines = text.lines();
    if lines.next().map(str::trim) != Some("---") { return (None, desc); }
    let mut in_desc = false;
    for l in lines {
        if l.trim() == "---" { break; }
        if let Some(v) = l.strip_prefix("name:") { name = Some(unquote(v)); in_desc = false; continue; }
        if let Some(v) = l.strip_prefix("description:") {
            let v = v.trim();
            in_desc = v.is_empty() || v == ">" || v == "|" || v == ">-" || v == "|-";
            if !in_desc { desc = unquote(v); }
            continue;
        }
        // folded multi-line description
        if in_desc && (l.starts_with(' ') || l.starts_with('\t')) {
            if !desc.is_empty() { desc.push(' '); }
            desc.push_str(l.trim());
        } else if !l.starts_with(' ') { in_desc = false; }
    }
    (name, desc)
}

fn unquote(v: &str) -> String {
    let v = v.trim();
    let v = v.strip_prefix('"').and_then(|s| s.strip_suffix('"')).or_else(|| v.strip_prefix('\'').and_then(|s| s.strip_suffix('\''))).unwrap_or(v);
    v.to_string()
}

/// Head of SKILL.md (frontmatter only, large files are not read completely).
fn read_head(path: &Path) -> Option<String> {
    use std::io::Read;
    let mut f = std::fs::File::open(path).ok()?;
    let mut buf = vec![0u8; 8192];
    let n = f.read(&mut buf).ok()?;
    buf.truncate(n);
    Some(String::from_utf8_lossy(&buf).into_owned())
}

/// All skills in a `skills` folder (one subfolder per skill).
fn scan_dir(dir: &Path, source: Source, prefix: Option<&str>, out: &mut Vec<(Skill, SystemTime)>) {
    let Ok(rd) = std::fs::read_dir(dir) else { return };
    for e in rd.flatten() {
        let d = e.path();
        let md = d.join("SKILL.md");
        let Some(head) = read_head(&md) else { continue };
        let (_, desc) = parse_frontmatter(&head);
        // Command name = folder name, like the Claude CLI (frontmatter name can differ, e.g. graphify vs graphify-windows)
        let base = e.file_name().to_string_lossy().into_owned();
        let name = match prefix { Some(p) => format!("{p}:{base}"), None => base };
        let mtime = std::fs::metadata(&md).and_then(|m| m.modified()).unwrap_or(SystemTime::UNIX_EPOCH);
        out.push((Skill { name, desc, dir: d, source }, mtime));
    }
}

/// Install paths of the Claude CLI plugins from installed_plugins.json: (plugin name, path).
fn plugin_paths(home: &Path) -> Vec<(String, PathBuf)> {
    let Ok(s) = std::fs::read_to_string(home.join(".claude/plugins/installed_plugins.json")) else { return vec![] };
    let Ok(v) = serde_json::from_str::<serde_json::Value>(&s) else { return vec![] };
    let Some(map) = v["plugins"].as_object() else { return vec![] };
    map.iter().filter_map(|(k, arr)| {
        let name = k.split('@').next().unwrap_or(k).to_string();
        let path = arr.as_array()?.iter().filter_map(|x| x["installPath"].as_str()).last()?;
        Some((name, PathBuf::from(path)))
    }).collect()
}

/// Folders where the Claude desktop app keeps its skills. It stores a copy per agent session
/// under local-agent-mode-sessions/skills-plugin/<id>/<id>/skills.
fn desktop_skill_dirs() -> Vec<PathBuf> {
    let mut roots: Vec<PathBuf> = Vec::new();
    if let Some(local) = dirs::data_local_dir() {
        // MSIX install: Claude-Data/claude_<id>, Packages/Claude_<id>/LocalCache/Roaming/Claude
        if let Ok(rd) = std::fs::read_dir(local.join("Claude-Data")) { roots.extend(rd.flatten().map(|e| e.path())); }
        if let Ok(rd) = std::fs::read_dir(local.join("Packages")) {
            for e in rd.flatten() {
                if e.file_name().to_string_lossy().to_lowercase().starts_with("claude_") { roots.push(e.path().join("LocalCache/Roaming/Claude")); }
            }
        }
        roots.push(local.join("Claude"));
    }
    if let Some(roaming) = dirs::data_dir() { roots.push(roaming.join("Claude")); } // also ~/Library/Application Support/Claude on macOS
    if let Some(cfg) = dirs::config_dir() { roots.push(cfg.join("Claude")); }
    let mut out = Vec::new();
    for r in roots {
        let base = r.join("local-agent-mode-sessions").join("skills-plugin");
        let Ok(a) = std::fs::read_dir(&base) else { continue };
        for e1 in a.flatten() {
            let Ok(b) = std::fs::read_dir(e1.path()) else { continue };
            for e2 in b.flatten() {
                let s = e2.path().join("skills");
                if s.is_dir() { out.push(s); }
            }
        }
    }
    out
}

/// Finds all skills. Duplicates (desktop copies per session, plugin versions) keep the newest copy;
/// a CLI skill wins over a desktop skill with the same name.
pub fn scan(cwd: Option<&Path>) -> Vec<Skill> {
    let mut found: Vec<(Skill, SystemTime)> = Vec::new();
    if let Some(home) = dirs::home_dir() {
        scan_dir(&home.join(".claude/skills"), Source::User, None, &mut found);
        for (name, path) in plugin_paths(&home) { scan_dir(&path.join("skills"), Source::Plugin, Some(&name), &mut found); }
    }
    if let Some(c) = cwd { scan_dir(&c.join(".claude/skills"), Source::Project, None, &mut found); }
    for d in desktop_skill_dirs() { scan_dir(&d, Source::Desktop, None, &mut found); }
    let mut best: HashMap<String, (Skill, SystemTime)> = HashMap::new();
    for (s, t) in found {
        let key = s.name.to_lowercase();
        let replace = match best.get(&key) {
            None => true,
            Some((old, ot)) => (s.source.is_cli() && !old.source.is_cli()) || (s.source.is_cli() == old.source.is_cli() && t > *ot),
        };
        if replace { best.insert(key, (s, t)); }
    }
    let mut v: Vec<Skill> = best.into_values().map(|(s, _)| s).collect();
    v.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()));
    v
}

/// Finds a skill by its command name ("/pdf" or "pdf"), case-insensitive.
pub fn find<'a>(skills: &'a [Skill], name: &str) -> Option<&'a Skill> {
    let n = name.trim_start_matches('/').to_lowercase();
    skills.iter().find(|s| s.name.to_lowercase() == n)
}

/// Prompt that hands the skill to a model which does not know it natively.
/// `file_access`: the model can read files itself (Claude CLI, Codex, Antigravity).
pub fn prompt(skill: &Skill, args: &str, file_access: bool) -> String {
    let md = skill.dir.join("SKILL.md");
    let body = std::fs::read_to_string(&md).unwrap_or_default();
    let task = if args.trim().is_empty() { "Follow the skill. If you need more information from me to do it, ask first." } else { args.trim() };
    let mut p = format!("Use the skill \"{}\" for this request. Its instructions follow.\n", skill.name);
    if file_access {
        p.push_str(&format!("The skill folder is {}. Files the instructions mention (scripts, references, templates) are relative to that folder; read them when needed.\n", skill.dir.display()));
    } else {
        p.push_str("You cannot open the files the instructions mention; work from the text alone.\n");
    }
    p.push_str(&format!("\n<skill name=\"{}\">\n{}\n</skill>\n\nRequest: {}", skill.name, body.trim(), task));
    p
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn frontmatter_quoted_and_folded() {
        let (n, d) = parse_frontmatter("---\nname: cro\ndescription: \"Improve conversions\"\nmetadata:\n  version: 2\n---\nbody");
        assert_eq!(n.as_deref(), Some("cro"));
        assert_eq!(d, "Improve conversions");
        let (n, d) = parse_frontmatter("---\nname: pdf\ndescription: >\n  Read and\n  write PDFs\n---\n");
        assert_eq!(n.as_deref(), Some("pdf"));
        assert_eq!(d, "Read and write PDFs");
        assert_eq!(parse_frontmatter("no frontmatter").0, None);
    }

    #[test]
    #[ignore]
    fn scan_this_machine() {
        for s in scan(None) { println!("{:<45} {:?}", s.name, s.source); }
    }

    #[test]
    fn find_ignores_slash_and_case() {
        let s = vec![Skill { name: "Git".into(), desc: String::new(), dir: PathBuf::new(), source: Source::User }];
        assert!(find(&s, "/git").is_some());
        assert!(find(&s, "nope").is_none());
    }
}

// change 001 - Skills aus Claude CLI (Benutzer, Projekt, Plugins) und Claude Desktop App finden, Prompt fuer Modelle ohne eigene Skills
// change 002 - Befehlsname ist der Ordnername wie in der Claude CLI
