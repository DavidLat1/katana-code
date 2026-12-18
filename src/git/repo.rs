//! GitHub-Funktionen ueber die `gh`-CLI: Repo erstellen (Skill Create_Repo), PRs.
use super::ops::{self, git, run_output};
use anyhow::{Context, Result, bail};
use serde::{Deserialize, Serialize};
use std::path::Path;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Visibility {
    Public,
    Private,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct GhAuth {
    pub installed: bool,
    pub logged_in: bool,
    pub user: Option<String>,
    pub message: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct PullRequest {
    pub number: u64,
    pub title: String,
    pub state: String,
    pub url: String,
    pub branch: String,
    pub author: String,
}

const GITIGNORE_DEFAULT: &str = "target/\nnode_modules/\n.env\n.env.*\n.claude/\n*.pem\n*.key\nid_rsa*\n*.pfx\napikey.txt\n.credentials.json\n";

/// Saeubert einen Repo-Namen: Leerzeichen -> '-', Umlaute transliterieren, nur [A-Za-z0-9-_].
pub fn sanitize_repo_name(name: &str) -> String {
    let mut s = String::new();
    for c in name.trim().chars() {
        match c {
            'ä' => s.push_str("ae"),
            'ö' => s.push_str("oe"),
            'ü' => s.push_str("ue"),
            'Ä' => s.push_str("Ae"),
            'Ö' => s.push_str("Oe"),
            'Ü' => s.push_str("Ue"),
            'ß' => s.push_str("ss"),
            'é' | 'è' | 'ê' => s.push('e'),
            'á' | 'à' | 'â' => s.push('a'),
            'í' | 'ì' => s.push('i'),
            'ó' | 'ò' | 'ô' => s.push('o'),
            'ú' | 'ù' | 'û' => s.push('u'),
            c if c.is_whitespace() => s.push('-'),
            c if c.is_ascii_alphanumeric() || c == '-' || c == '_' => s.push(c),
            _ => {}
        }
    }
    let mut out = String::new();
    for c in s.chars() {
        if c == '-' && out.ends_with('-') {
            continue;
        }
        out.push(c);
    }
    out.trim_matches('-').to_string()
}

/// Prueft, ob gh installiert und eingeloggt ist (wirft nie, Ergebnis steckt im Struct).
pub fn gh_auth_status() -> GhAuth {
    let cwd = std::env::temp_dir();
    match run_output("gh", &cwd, &["auth", "status"]) {
        Err(e) => GhAuth { installed: false, logged_in: false, user: None, message: e.to_string() },
        Ok(o) => {
            let text = format!(
                "{}\n{}",
                String::from_utf8_lossy(&o.stdout),
                String::from_utf8_lossy(&o.stderr)
            );
            let user = text.lines().find_map(|l| {
                let rest = l.trim().split("account ").nth(1)?;
                Some(rest.split_whitespace().next()?.to_string())
            });
            if o.status.success() {
                GhAuth { installed: true, logged_in: true, user, message: text.trim().into() }
            } else {
                GhAuth {
                    installed: true,
                    logged_in: false,
                    user: None,
                    message: "Nicht bei GitHub angemeldet. Bitte ausfuehren: gh auth login".into(),
                }
            }
        }
    }
}

fn require_gh() -> Result<GhAuth> {
    let a = gh_auth_status();
    if !a.installed {
        bail!("GitHub CLI (gh) ist nicht installiert. Installation: winget install GitHub.cli");
    }
    if !a.logged_in {
        bail!("Nicht bei GitHub angemeldet. Bitte ausfuehren: gh auth login");
    }
    Ok(a)
}

/// Erstellt ein GitHub-Repo aus dem Projektordner und pusht (wie Skill Create_Repo).
/// Gibt die Repo-URL zurueck.
pub fn create_repo(
    cwd: &Path,
    name: &str,
    visibility: Visibility,
    description: &str,
) -> Result<String> {
    require_gh()?;
    let name = sanitize_repo_name(name);
    if name.is_empty() {
        bail!("Ungueltiger Repo-Name: nach dem Saeubern ist nichts uebrig");
    }

    if !ops::is_repo(cwd) {
        ops::init(cwd)?;
    }
    if ops::remotes(cwd)?.iter().any(|r| r.name == "origin") {
        bail!("Das Repo hat bereits einen Remote 'origin'. Es wird nichts ueberschrieben.");
    }

    let gi = cwd.join(".gitignore");
    if !gi.exists() {
        std::fs::write(&gi, GITIGNORE_DEFAULT)
            .context(".gitignore konnte nicht geschrieben werden")?;
    }

    ops::stage_all(cwd)?;
    if ops::status(cwd)?.staged().next().is_some() {
        ops::commit(cwd, "Initial commit", false)?;
    } else if !ops::has_commits(cwd) {
        bail!("Der Ordner enthaelt keine Dateien, die committet werden koennten");
    }

    let vis = match visibility {
        Visibility::Public => "--public",
        Visibility::Private => "--private",
    };
    let mut args =
        vec!["repo", "create", name.as_str(), vis, "--source=.", "--remote=origin", "--push"];
    if !description.trim().is_empty() {
        args.extend(["--description", description]);
    }
    let o = run_output("gh", cwd, &args)?;
    let so = String::from_utf8_lossy(&o.stdout).into_owned();
    let se = String::from_utf8_lossy(&o.stderr).into_owned();
    if !o.status.success() {
        bail!("gh repo create fehlgeschlagen: {}", se.trim());
    }
    if let Some(u) = so
        .lines()
        .chain(se.lines())
        .map(str::trim)
        .find(|l| l.starts_with("https://github.com/"))
    {
        return Ok(u.to_string());
    }
    git(cwd, &["remote", "get-url", "origin"]).map(|s| s.trim().to_string())
}

/// Erstellt einen Pull Request fuer den aktuellen Branch; gibt die PR-URL zurueck.
pub fn create_pr(cwd: &Path, title: &str, body: &str) -> Result<String> {
    require_gh()?;
    if title.trim().is_empty() {
        bail!("PR-Titel darf nicht leer sein");
    }
    let o = run_output("gh", cwd, &["pr", "create", "--title", title, "--body", body])?;
    if !o.status.success() {
        bail!("gh pr create fehlgeschlagen: {}", String::from_utf8_lossy(&o.stderr).trim());
    }
    let so = String::from_utf8_lossy(&o.stdout);
    Ok(so
        .lines()
        .rev()
        .map(str::trim)
        .find(|l| l.starts_with("http"))
        .unwrap_or(so.trim())
        .to_string())
}

pub fn list_prs(cwd: &Path) -> Result<Vec<PullRequest>> {
    require_gh()?;
    let o = run_output(
        "gh",
        cwd,
        &["pr", "list", "--limit", "30", "--json", "number,title,state,url,headRefName,author"],
    )?;
    if !o.status.success() {
        bail!("gh pr list fehlgeschlagen: {}", String::from_utf8_lossy(&o.stderr).trim());
    }
    parse_prs(&String::from_utf8_lossy(&o.stdout))
}

fn parse_prs(json: &str) -> Result<Vec<PullRequest>> {
    let v: serde_json::Value = serde_json::from_str(json).context("Ungueltige gh-Ausgabe")?;
    Ok(v.as_array()
        .map(|a| {
            a.iter()
                .map(|p| PullRequest {
                    number: p["number"].as_u64().unwrap_or(0),
                    title: p["title"].as_str().unwrap_or("").into(),
                    state: p["state"].as_str().unwrap_or("").into(),
                    url: p["url"].as_str().unwrap_or("").into(),
                    branch: p["headRefName"].as_str().unwrap_or("").into(),
                    author: p["author"]["login"].as_str().unwrap_or("").into(),
                })
                .collect()
        })
        .unwrap_or_default())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sanitize() {
        assert_eq!(sanitize_repo_name("Katana Code"), "Katana-Code");
        assert_eq!(sanitize_repo_name("  Müller's  Größe!! "), "Muellers-Groesse");
        assert_eq!(sanitize_repo_name("a_b-c.d"), "a_b-cd");
        assert_eq!(sanitize_repo_name("???"), "");
    }

    #[test]
    fn prs_parse() {
        let p = parse_prs(
            r#"[{"number":3,"title":"T","state":"OPEN","url":"https://x/3","headRefName":"f","author":{"login":"me"}}]"#,
        )
        .unwrap();
        assert_eq!(p[0].number, 3);
        assert_eq!(p[0].author, "me");
        assert!(parse_prs("[]").unwrap().is_empty());
    }

    #[test]
    fn gh_status_never_panics() {
        let _ = gh_auth_status();
    }
}

// change 001 - repo.rs: create_repo, gh_auth_status, create_pr, list_prs, Namens-Saeuberung mit Tests
// change 002 - Security: breitere Default-.gitignore fuer Geheimnisse
// change 003 - PullRequest Default fuer die UI
