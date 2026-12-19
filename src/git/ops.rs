//! Git-Operationen ueber das `git`-Binary (kein libgit2). Alle Funktionen sind synchron;
//! die UI ruft sie in Threads auf.
use anyhow::{Context, Result, bail};
use serde::{Deserialize, Serialize};
use std::path::Path;
use std::process::{Command, Output};

/// Baut ein Command ohne Konsolenfenster (Windows) und ohne interaktive Prompts.
pub fn command(prog: &str, cwd: &Path) -> Command {
    let mut c = Command::new(prog);
    c.current_dir(cwd)
        .env("GIT_TERMINAL_PROMPT", "0")
        .env("GCM_INTERACTIVE", "never")
        .env("LC_ALL", "C");
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        c.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    }
    c
}

/// Fuehrt ein Programm aus und liefert die rohe Ausgabe; "nicht gefunden" wird deutsch gemeldet.
pub fn run_output(prog: &str, cwd: &Path, args: &[&str]) -> Result<Output> {
    command(prog, cwd).args(args).output().map_err(|e| {
        if e.kind() == std::io::ErrorKind::NotFound {
            match prog {
                "gh" => anyhow::anyhow!(
                    "GitHub CLI (gh) ist nicht installiert. Installation: winget install GitHub.cli"
                ),
                "git" => anyhow::anyhow!(
                    "git ist nicht installiert. Installation: winget install Git.Git"
                ),
                _ => anyhow::anyhow!("{prog} nicht gefunden"),
            }
        } else {
            anyhow::anyhow!("{prog} konnte nicht gestartet werden: {e}")
        }
    })
}

/// Wie `run_output`, aber Fehlerstatus wird zu Err (stderr bzw. stdout als Text).
pub fn run(prog: &str, cwd: &Path, args: &[&str]) -> Result<String> {
    let out = run_output(prog, cwd, args)?;
    if !out.status.success() {
        let err = String::from_utf8_lossy(&out.stderr).trim().to_string();
        let o = String::from_utf8_lossy(&out.stdout).trim().to_string();
        let msg = if err.is_empty() { o } else { err };
        bail!("{prog} {} fehlgeschlagen: {msg}", args.first().copied().unwrap_or(""));
    }
    Ok(String::from_utf8_lossy(&out.stdout).into_owned())
}

pub fn git(cwd: &Path, args: &[&str]) -> Result<String> {
    run("git", cwd, args)
}

// ---------------------------------------------------------------- Typen

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct FileEntry {
    pub path: String,
    /// Urspruenglicher Pfad bei Umbenennung/Kopie.
    pub orig_path: Option<String>,
    /// Status im Index (X): 'M','A','D','R','C','T' oder '.' = unveraendert.
    pub index_status: char,
    /// Status im Arbeitsverzeichnis (Y), sonst '.'.
    pub worktree_status: char,
    pub untracked: bool,
    pub conflicted: bool,
}

impl FileEntry {
    pub fn is_staged(&self) -> bool {
        !self.untracked && !self.conflicted && self.index_status != '.'
    }
    pub fn is_unstaged(&self) -> bool {
        !self.untracked && !self.conflicted && self.worktree_status != '.'
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct GitStatus {
    pub branch: Option<String>, // None bei detached HEAD
    pub head_oid: Option<String>,
    pub upstream: Option<String>,
    pub ahead: u32,
    pub behind: u32,
    pub files: Vec<FileEntry>,
}

impl GitStatus {
    pub fn staged(&self) -> impl Iterator<Item = &FileEntry> {
        self.files.iter().filter(|f| f.is_staged())
    }
    pub fn unstaged(&self) -> impl Iterator<Item = &FileEntry> {
        self.files.iter().filter(|f| f.is_unstaged())
    }
    pub fn untracked(&self) -> impl Iterator<Item = &FileEntry> {
        self.files.iter().filter(|f| f.untracked)
    }
    #[allow(dead_code)]
    pub fn is_clean(&self) -> bool {
        self.files.is_empty()
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum DiffTarget {
    /// Gesamter Arbeitsbaum gegen Index.
    All,
    /// Alles Gestagte (Index gegen HEAD).
    Staged,
    /// Eine einzelne Datei; `staged` waehlt Index- oder Arbeitsbaum-Diff.
    File { path: String, staged: bool },
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LogEntry {
    pub hash: String,
    pub short_hash: String,
    pub author: String,
    /// ISO-8601 Autorendatum.
    pub date: String,
    pub subject: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Branch {
    pub name: String,
    pub current: bool,
    pub remote: bool,
    pub upstream: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StashEntry {
    pub index: usize,
    pub name: String,
    pub message: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Remote {
    pub name: String,
    pub url: String,
}

// ---------------------------------------------------------------- Repo

pub fn is_repo(cwd: &Path) -> bool {
    run_output("git", cwd, &["rev-parse", "--is-inside-work-tree"])
        .map(|o| o.status.success() && String::from_utf8_lossy(&o.stdout).trim() == "true")
        .unwrap_or(false)
}

pub fn init(cwd: &Path) -> Result<()> {
    std::fs::create_dir_all(cwd).ok();
    // Standardbranch main, falls git neu genug ist; sonst Fallback.
    if git(cwd, &["init", "-b", "main"]).is_err() {
        git(cwd, &["init"])?;
    }
    Ok(())
}

/// Hat das Repo mindestens einen Commit?
pub fn has_commits(cwd: &Path) -> bool {
    run_output("git", cwd, &["rev-parse", "--verify", "-q", "HEAD"])
        .map(|o| o.status.success())
        .unwrap_or(false)
}

// ---------------------------------------------------------------- Status

pub fn status(cwd: &Path) -> Result<GitStatus> {
    let out = git(cwd, &["status", "--porcelain=v2", "--branch", "-z", "--untracked-files=all"])?;
    Ok(parse_status(&out))
}

fn parse_status(out: &str) -> GitStatus {
    let mut st = GitStatus::default();
    let mut it = out.split('\0').filter(|s| !s.is_empty());
    while let Some(rec) = it.next() {
        if let Some(h) = rec.strip_prefix("# ") {
            if let Some(v) = h.strip_prefix("branch.oid ") {
                if v != "(initial)" {
                    st.head_oid = Some(v.to_string());
                }
            } else if let Some(v) = h.strip_prefix("branch.head ") {
                if v != "(detached)" {
                    st.branch = Some(v.to_string());
                }
            } else if let Some(v) = h.strip_prefix("branch.upstream ") {
                st.upstream = Some(v.to_string());
            } else if let Some(v) = h.strip_prefix("branch.ab ") {
                for p in v.split_whitespace() {
                    if let Some(a) = p.strip_prefix('+') {
                        st.ahead = a.parse().unwrap_or(0);
                    } else if let Some(b) = p.strip_prefix('-') {
                        st.behind = b.parse().unwrap_or(0);
                    }
                }
            }
            continue;
        }
        match rec.as_bytes()[0] {
            b'1' => {
                let p: Vec<&str> = rec.splitn(9, ' ').collect();
                if p.len() == 9 {
                    st.files.push(entry(p[1], p[8], None, false));
                }
            }
            b'2' => {
                let p: Vec<&str> = rec.splitn(10, ' ').collect();
                let orig = it.next().map(|s| s.to_string());
                if p.len() == 10 {
                    st.files.push(entry(p[1], p[9], orig, false));
                }
            }
            b'u' => {
                let p: Vec<&str> = rec.splitn(11, ' ').collect();
                if p.len() == 11 {
                    st.files.push(entry(p[1], p[10], None, true));
                }
            }
            b'?' => {
                if let Some(path) = rec.get(2..) {
                    st.files.push(FileEntry {
                        path: path.to_string(),
                        orig_path: None,
                        index_status: '.',
                        worktree_status: '?',
                        untracked: true,
                        conflicted: false,
                    });
                }
            }
            _ => {}
        }
    }
    st
}

fn entry(xy: &str, path: &str, orig: Option<String>, conflicted: bool) -> FileEntry {
    let mut c = xy.chars();
    FileEntry {
        path: path.to_string(),
        orig_path: orig,
        index_status: c.next().unwrap_or('.'),
        worktree_status: c.next().unwrap_or('.'),
        untracked: false,
        conflicted,
    }
}

// ---------------------------------------------------------------- Diff

fn is_tracked(cwd: &Path, path: &str) -> bool {
    run_output("git", cwd, &["ls-files", "--error-unmatch", "--", path])
        .map(|o| o.status.success())
        .unwrap_or(false)
}

pub fn diff(cwd: &Path, target: &DiffTarget) -> Result<String> {
    match target {
        DiffTarget::All => git(cwd, &["diff", "--no-color"]),
        DiffTarget::Staged => git(cwd, &["diff", "--no-color", "--cached"]),
        DiffTarget::File { path, staged: true } => {
            git(cwd, &["diff", "--no-color", "--cached", "--", path])
        }
        DiffTarget::File { path, staged: false } => {
            let d = git(cwd, &["diff", "--no-color", "--", path])?;
            if !d.is_empty() || is_tracked(cwd, path) {
                return Ok(d);
            }
            // Untracked: gegen /dev/null diffen (Exit-Code 1 ist hier normal).
            let o = run_output(
                "git",
                cwd,
                &["diff", "--no-color", "--no-index", "--", "/dev/null", path],
            )?;
            Ok(String::from_utf8_lossy(&o.stdout).into_owned())
        }
    }
}

// ---------------------------------------------------------------- Stage & Co.

pub fn stage(cwd: &Path, path: &str) -> Result<()> {
    git(cwd, &["add", "--", path]).map(|_| ())
}

pub fn stage_all(cwd: &Path) -> Result<()> {
    git(cwd, &["add", "-A"]).map(|_| ())
}

pub fn unstage(cwd: &Path, path: &str) -> Result<()> {
    if has_commits(cwd) {
        git(cwd, &["restore", "--staged", "--", path]).map(|_| ())
    } else {
        git(cwd, &["rm", "--cached", "-r", "-q", "--", path]).map(|_| ())
    }
}

/// Verwirft lokale Aenderungen einer Datei (untracked Dateien werden geloescht!).
pub fn discard(cwd: &Path, path: &str) -> Result<()> {
    if is_tracked(cwd, path) {
        if has_commits(cwd) {
            git(cwd, &["restore", "--source=HEAD", "--staged", "--worktree", "--", path])
                .map(|_| ())
        } else {
            git(cwd, &["rm", "--cached", "-f", "-q", "--", path]).map(|_| ())
        }
    } else {
        git(cwd, &["clean", "-f", "-q", "--", path]).map(|_| ())
    }
}

// ---------------------------------------------------------------- Commit / Log

/// Erstellt einen Commit aus dem Index. Bei amend und leerer Message wird die alte behalten.
pub fn commit(cwd: &Path, message: &str, amend: bool) -> Result<String> {
    let mut args: Vec<&str> = vec!["commit"];
    if amend {
        args.push("--amend");
    }
    if message.trim().is_empty() {
        if amend {
            args.push("--no-edit");
        } else {
            bail!("Commit-Nachricht darf nicht leer sein");
        }
    } else {
        args.extend(["-m", message]);
    }
    git(cwd, &args)
}

pub fn log(cwd: &Path, limit: usize) -> Result<Vec<LogEntry>> {
    if !has_commits(cwd) {
        return Ok(vec![]);
    }
    let n = format!("-n{}", limit.max(1));
    let out = git(
        cwd,
        &["log", &n, "--pretty=format:%H%x1f%h%x1f%an%x1f%aI%x1f%s%x1e"],
    )?;
    Ok(out
        .split('\x1e')
        .filter_map(|r| {
            let r = r.trim_matches(['\n', '\r']);
            let p: Vec<&str> = r.split('\x1f').collect();
            (p.len() == 5).then(|| LogEntry {
                hash: p[0].into(),
                short_hash: p[1].into(),
                author: p[2].into(),
                date: p[3].into(),
                subject: p[4].into(),
            })
        })
        .collect())
}

// ---------------------------------------------------------------- Branches

pub fn current_branch(cwd: &Path) -> Result<Option<String>> {
    let s = git(cwd, &["branch", "--show-current"])?;
    let s = s.trim();
    Ok((!s.is_empty()).then(|| s.to_string()))
}

pub fn branches(cwd: &Path) -> Result<Vec<Branch>> {
    let out = git(
        cwd,
        &[
            "for-each-ref",
            "--format=%(HEAD)%1f%(refname)%1f%(refname:short)%1f%(upstream:short)",
            "refs/heads",
            "refs/remotes",
        ],
    )?;
    let mut v = Vec::new();
    for l in out.lines() {
        let p: Vec<&str> = l.split('\x1f').collect();
        if p.len() < 4 {
            continue;
        }
        let remote = p[1].starts_with("refs/remotes/");
        if remote && p[1].ends_with("/HEAD") {
            continue;
        }
        v.push(Branch {
            name: p[2].to_string(),
            current: p[0].trim() == "*",
            remote,
            upstream: (!p[3].is_empty()).then(|| p[3].to_string()),
        });
    }
    // Fallback fuer frisches Repo ohne Commits: Branchname aus HEAD.
    if v.is_empty() {
        if let Ok(Some(b)) = current_branch(cwd) {
            v.push(Branch { name: b, current: true, remote: false, upstream: None });
        }
    }
    Ok(v)
}

fn check_ref(name: &str) -> Result<()> {
    if name.trim().is_empty() || name.starts_with('-') || name.contains(char::is_whitespace) || name.contains("..") {
        bail!("Invalid branch name: {name}");
    }
    Ok(())
}

pub fn checkout(cwd: &Path, name: &str) -> Result<()> {
    check_ref(name)?;
    git(cwd, &["checkout", name]).map(|_| ())
}

pub fn create_branch(cwd: &Path, name: &str, checkout_new: bool) -> Result<()> {
    check_ref(name)?;
    if checkout_new {
        git(cwd, &["checkout", "-b", name]).map(|_| ())
    } else {
        git(cwd, &["branch", name]).map(|_| ())
    }
}

pub fn delete_branch(cwd: &Path, name: &str, force: bool) -> Result<()> {
    check_ref(name)?;
    git(cwd, &["branch", if force { "-D" } else { "-d" }, name]).map(|_| ())
}

// ---------------------------------------------------------------- Remote-Sync

fn has_upstream(cwd: &Path) -> bool {
    run_output("git", cwd, &["rev-parse", "--abbrev-ref", "--symbolic-full-name", "@{u}"])
        .map(|o| o.status.success())
        .unwrap_or(false)
}

/// Push; setzt den Upstream automatisch (`-u <remote> <branch>`), falls keiner existiert.
pub fn push(cwd: &Path) -> Result<String> {
    if has_upstream(cwd) {
        return combined(run_output("git", cwd, &["push"])?, "push");
    }
    let branch = current_branch(cwd)?.context("Detached HEAD: kein Branch zum Pushen")?;
    let rs = remotes(cwd)?;
    let remote = rs
        .iter()
        .find(|r| r.name == "origin")
        .or_else(|| rs.first())
        .map(|r| r.name.clone())
        .context("Kein Remote konfiguriert (git remote add origin <url>)")?;
    combined(run_output("git", cwd, &["push", "-u", &remote, &branch])?, "push")
}

pub fn pull(cwd: &Path) -> Result<String> {
    combined(run_output("git", cwd, &["pull"])?, "pull")
}

pub fn fetch(cwd: &Path) -> Result<String> {
    combined(run_output("git", cwd, &["fetch", "--all", "--prune"])?, "fetch")
}

/// git schreibt Fortschritt nach stderr; bei Erfolg beides zusammenfuehren.
fn combined(o: Output, what: &str) -> Result<String> {
    let so = String::from_utf8_lossy(&o.stdout).trim().to_string();
    let se = String::from_utf8_lossy(&o.stderr).trim().to_string();
    if !o.status.success() {
        bail!("git {what} fehlgeschlagen: {}", if se.is_empty() { so } else { se });
    }
    Ok([so, se].into_iter().filter(|s| !s.is_empty()).collect::<Vec<_>>().join("\n"))
}

pub fn remotes(cwd: &Path) -> Result<Vec<Remote>> {
    let out = git(cwd, &["remote", "-v"])?;
    let mut v: Vec<Remote> = Vec::new();
    for l in out.lines() {
        if !l.ends_with("(fetch)") {
            continue;
        }
        let mut p = l.split_whitespace();
        if let (Some(n), Some(u)) = (p.next(), p.next()) {
            v.push(Remote { name: n.into(), url: u.into() });
        }
    }
    Ok(v)
}

// ---------------------------------------------------------------- Stash

pub fn stash_push(cwd: &Path, message: Option<&str>, include_untracked: bool) -> Result<String> {
    let mut args = vec!["stash", "push"];
    if include_untracked {
        args.push("-u");
    }
    if let Some(m) = message.filter(|m| !m.trim().is_empty()) {
        args.extend(["-m", m]);
    }
    git(cwd, &args)
}

pub fn stash_pop(cwd: &Path) -> Result<String> {
    git(cwd, &["stash", "pop"])
}

pub fn stash_list(cwd: &Path) -> Result<Vec<StashEntry>> {
    let out = git(cwd, &["stash", "list", "--format=%gd%x1f%s"])?;
    Ok(out
        .lines()
        .enumerate()
        .filter_map(|(i, l)| {
            let (n, m) = l.split_once('\x1f')?;
            Some(StashEntry { index: i, name: n.into(), message: m.into() })
        })
        .collect())
}

// ---------------------------------------------------------------- Commit-Message-Kontext

const MAX_CONTEXT_CHARS: usize = 12_000;

/// Liefert Diff-Stat + gekuerzten Diff (gestagt; falls nichts gestagt, alles) und die letzten
/// Commit-Betreffs als Stilvorlage - als Prompt-Kontext fuer ein Modell.
pub fn suggest_commit_message_context(cwd: &Path) -> Result<String> {
    let mut staged = true;
    let mut stat = git(cwd, &["diff", "--no-color", "--cached", "--stat"])?;
    if stat.trim().is_empty() {
        staged = false;
        stat = git(cwd, &["diff", "--no-color", "--stat"])?;
    }
    if stat.trim().is_empty() {
        bail!("Keine Aenderungen fuer eine Commit-Nachricht vorhanden");
    }
    let body = if staged {
        git(cwd, &["diff", "--no-color", "--cached", "-U2"])?
    } else {
        git(cwd, &["diff", "--no-color", "-U2"])?
    };
    let recent = log(cwd, 5).unwrap_or_default();
    let mut s = String::new();
    s.push_str(if staged {
        "Gestagte Aenderungen (Diff-Stat):\n"
    } else {
        "Ungestagte Aenderungen (Diff-Stat):\n"
    });
    s.push_str(stat.trim_end());
    s.push_str("\n\nDiff:\n");
    s.push_str(&truncate(&body, MAX_CONTEXT_CHARS));
    if !recent.is_empty() {
        s.push_str("\n\nLetzte Commits (Stil):\n");
        for e in recent {
            s.push_str(&format!("- {}\n", e.subject));
        }
    }
    Ok(s)
}

fn truncate(s: &str, max: usize) -> String {
    if s.len() <= max {
        return s.to_string();
    }
    let mut end = max;
    while !s.is_char_boundary(end) {
        end -= 1;
    }
    format!("{}\n... [Diff gekuerzt, {} Zeichen weggelassen]", &s[..end], s.len() - end)
}

// ---------------------------------------------------------------- Tests

#[cfg(test)]
pub(crate) mod testutil {
    use super::*;
    use std::path::PathBuf;
    use std::sync::atomic::{AtomicU32, Ordering};
    static N: AtomicU32 = AtomicU32::new(0);

    pub fn temp_dir() -> PathBuf {
        let t = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let p = std::env::temp_dir().join(format!(
            "kt-git-test-{}-{}-{}",
            std::process::id(),
            N.fetch_add(1, Ordering::SeqCst),
            t
        ));
        std::fs::create_dir_all(&p).unwrap();
        p
    }

    pub fn new_repo() -> PathBuf {
        let p = temp_dir();
        init(&p).unwrap();
        git(&p, &["config", "user.name", "Test"]).unwrap();
        git(&p, &["config", "user.email", "test@example.com"]).unwrap();
        git(&p, &["config", "commit.gpgsign", "false"]).unwrap();
        p
    }
}

#[cfg(test)]
mod tests {
    use super::testutil::*;
    use super::*;

    #[test]
    fn repo_flow() {
        let plain = temp_dir();
        assert!(!is_repo(&plain));
        let d = new_repo();
        assert!(is_repo(&d));

        std::fs::write(d.join("a.txt"), "hallo\n").unwrap();
        let st = status(&d).unwrap();
        assert_eq!(st.branch.as_deref(), Some("main"));
        assert_eq!(st.untracked().count(), 1);
        let ud = diff(&d, &DiffTarget::File { path: "a.txt".into(), staged: false }).unwrap();
        assert!(ud.contains("+hallo"));

        stage(&d, "a.txt").unwrap();
        assert_eq!(status(&d).unwrap().staged().count(), 1);
        assert!(suggest_commit_message_context(&d).unwrap().contains("a.txt"));
        unstage(&d, "a.txt").unwrap();
        assert_eq!(status(&d).unwrap().untracked().count(), 1);
        stage(&d, "a.txt").unwrap();

        assert!(commit(&d, "", false).is_err());
        commit(&d, "erster commit", false).unwrap();
        assert!(status(&d).unwrap().is_clean());
        let l = log(&d, 10).unwrap();
        assert_eq!(l.len(), 1);
        assert_eq!(l[0].subject, "erster commit");
        assert_eq!(l[0].author, "Test");

        commit(&d, "umbenannt", true).unwrap();
        assert_eq!(log(&d, 5).unwrap()[0].subject, "umbenannt");

        std::fs::write(d.join("a.txt"), "geaendert\n").unwrap();
        assert!(diff(&d, &DiffTarget::All).unwrap().contains("+geaendert"));
        discard(&d, "a.txt").unwrap();
        let back = std::fs::read_to_string(d.join("a.txt")).unwrap().replace("\r\n", "\n");
        assert_eq!(back, "hallo\n");
        std::fs::write(d.join("neu.txt"), "x").unwrap();
        discard(&d, "neu.txt").unwrap();
        assert!(!d.join("neu.txt").exists());

        std::fs::write(d.join("a.txt"), "stash me\n").unwrap();
        stash_push(&d, Some("meine notiz"), false).unwrap();
        let sl = stash_list(&d).unwrap();
        assert_eq!(sl.len(), 1);
        assert!(sl[0].message.contains("meine notiz"));
        stash_pop(&d).unwrap();
        assert!(stash_list(&d).unwrap().is_empty());
        discard(&d, "a.txt").unwrap();

        create_branch(&d, "feature", true).unwrap();
        assert_eq!(current_branch(&d).unwrap().as_deref(), Some("feature"));
        checkout(&d, "main").unwrap();
        let bs = branches(&d).unwrap();
        assert!(bs.iter().any(|b| b.name == "feature" && !b.current));
        assert!(bs.iter().any(|b| b.name == "main" && b.current));
        delete_branch(&d, "feature", false).unwrap();
        assert_eq!(branches(&d).unwrap().len(), 1);
        assert!(remotes(&d).unwrap().is_empty());
        assert!(push(&d).is_err()); // kein Remote
    }

    #[test]
    fn push_pull_with_local_remote() {
        let remote = temp_dir();
        git(&remote, &["init", "--bare", "-q"]).unwrap();
        let d = new_repo();
        git(&d, &["remote", "add", "origin", remote.to_str().unwrap()]).unwrap();
        std::fs::write(d.join("f"), "1").unwrap();
        stage_all(&d).unwrap();
        commit(&d, "c1", false).unwrap();
        push(&d).unwrap(); // setzt Upstream
        let st = status(&d).unwrap();
        assert_eq!(st.upstream.as_deref(), Some("origin/main"));
        assert_eq!((st.ahead, st.behind), (0, 0));
        fetch(&d).unwrap();
        pull(&d).unwrap();
        assert_eq!(remotes(&d).unwrap().len(), 1);
    }

    #[test]
    fn parse_rename_and_empty() {
        let s = parse_status(
            "# branch.oid abc\0# branch.head main\0# branch.ab +2 -1\02 R. N... 100644 100644 100644 a b R100 neu.txt\0alt.txt\0? x y.txt\0",
        );
        assert_eq!((s.ahead, s.behind), (2, 1));
        assert_eq!(s.files[0].orig_path.as_deref(), Some("alt.txt"));
        assert_eq!(s.files[1].path, "x y.txt");
        let d = new_repo();
        assert!(log(&d, 5).unwrap().is_empty());
        assert_eq!(status(&d).unwrap().branch.as_deref(), Some("main"));
    }
}

// change 001 - ops.rs: Git-Operationen via git-CLI (status, diff, stage, commit, log, branches, push/pull/fetch, stash, remotes, Commit-Kontext) inkl. Tests
// change 002 - Security: Branch-Namen validieren (keine Option-Injection)
