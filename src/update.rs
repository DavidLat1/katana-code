//! Updates from GitHub releases: check once at startup, list releases under Settings → About,
//! and update in place: download the new EXE, swap it with the running one, restart.

use std::path::{Path, PathBuf};

pub const REPO: &str = "DavidLat1/katana-code";
const USER_AGENT: &str = "katana-code-updater";

#[derive(Clone, Debug)]
pub struct Release {
    pub tag: String,
    /// Changelog of this version (Markdown from the release page).
    pub notes: String,
    /// Date as YYYY-MM-DD.
    pub date: String,
    pub url: String,
    /// Windows EXE of this release: download URL and size.
    pub asset: Option<(String, u64)>,
}

impl Release {
    pub fn version(&self) -> Option<(u64, u64, u64)> { parse_version(&self.tag) }
}

/// "v0.3.2" or "0.3.2" → (0, 3, 2)
pub fn parse_version(s: &str) -> Option<(u64, u64, u64)> {
    let s = s.trim().trim_start_matches('v');
    let core = s.split(['-', '+']).next()?;
    let mut it = core.split('.').map(|p| p.parse::<u64>().ok());
    Some((it.next()??, it.next().flatten().unwrap_or(0), it.next().flatten().unwrap_or(0)))
}

pub fn current() -> (u64, u64, u64) { parse_version(env!("CARGO_PKG_VERSION")).unwrap_or((0, 0, 0)) }

/// Newest published release that is newer than this build.
pub fn newer(releases: &[Release]) -> Option<&Release> {
    releases.iter().filter(|r| r.version().is_some_and(|v| v > current()) && r.asset.is_some()).max_by_key(|r| r.version())
}

fn client() -> reqwest::Client {
    reqwest::Client::builder().user_agent(USER_AGENT).timeout(std::time::Duration::from_secs(20)).build().unwrap_or_default()
}

/// Latest releases (no drafts or pre-releases), newest first.
pub async fn fetch_releases() -> Result<Vec<Release>, String> {
    let url = format!("https://api.github.com/repos/{REPO}/releases?per_page=20");
    let resp = client().get(url).header("Accept", "application/vnd.github+json").send().await.map_err(|e| e.to_string())?;
    if !resp.status().is_success() { return Err(format!("GitHub: {}", resp.status())); }
    let v: serde_json::Value = resp.json().await.map_err(|e| e.to_string())?;
    Ok(parse_releases(&v))
}

pub fn parse_releases(v: &serde_json::Value) -> Vec<Release> {
    let mut out: Vec<Release> = v.as_array().map(|a| a.iter().filter(|r| r["draft"] != true && r["prerelease"] != true).map(|r| {
        let asset = r["assets"].as_array().and_then(|a| a.iter().find(|x| x["name"].as_str().is_some_and(|n| n.ends_with("-windows-x64.exe"))))
            .and_then(|x| Some((x["browser_download_url"].as_str()?.to_string(), x["size"].as_u64().unwrap_or(0))));
        Release {
            tag: r["tag_name"].as_str().unwrap_or("").to_string(),
            notes: r["body"].as_str().unwrap_or("").replace("\r\n", "\n").trim().to_string(),
            date: r["published_at"].as_str().unwrap_or("").chars().take(10).collect(),
            url: r["html_url"].as_str().unwrap_or("").to_string(),
            asset,
        }
    }).collect()).unwrap_or_default();
    out.sort_by(|a, b| b.version().cmp(&a.version()));
    out
}

/// Path of the running EXE and the side files used while updating.
fn paths() -> Result<(PathBuf, PathBuf, PathBuf), String> {
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let exe = std::fs::canonicalize(&exe).unwrap_or(exe);
    let new = exe.with_extension("exe.new");
    let old = exe.with_extension("exe.old");
    Ok((exe, new, old))
}

/// Downloads the new EXE next to the running one. `progress` gets 0.0 … 1.0.
pub async fn download(url: &str, size: u64, progress: impl Fn(f32)) -> Result<PathBuf, String> {
    use tokio::io::AsyncWriteExt;
    let (_, new, _) = paths()?;
    let resp = client().get(url).timeout(std::time::Duration::from_secs(600)).send().await.map_err(|e| e.to_string())?;
    if !resp.status().is_success() { return Err(format!("Download: {}", resp.status())); }
    let total = resp.content_length().unwrap_or(size).max(1);
    let mut file = tokio::fs::File::create(&new).await.map_err(|e| format!("{}: {e}", new.display()))?;
    let mut done: u64 = 0;
    let mut stream = resp.bytes_stream();
    use futures_util::StreamExt;
    while let Some(chunk) = stream.next().await {
        let chunk = chunk.map_err(|e| e.to_string())?;
        file.write_all(&chunk).await.map_err(|e| e.to_string())?;
        done += chunk.len() as u64;
        progress((done as f32 / total as f32).min(1.0));
    }
    file.flush().await.map_err(|e| e.to_string())?;
    drop(file);
    // sanity checks: complete and a Windows program
    if size > 0 && done != size { let _ = std::fs::remove_file(&new); return Err(format!("Download incomplete ({done} of {size} bytes)")); }
    let head = std::fs::read(&new).map(|b| b.get(..2) == Some(b"MZ")).unwrap_or(false);
    if !head { let _ = std::fs::remove_file(&new); return Err("Download is not a Windows program".into()); }
    Ok(new)
}

/// Swaps the EXE (a running EXE may be renamed on Windows) and starts the new version.
/// The new instance waits until this one has exited (`--wait-pid`) so settings and tabs are saved first.
pub fn install_and_restart(new: &Path) -> Result<(), String> {
    let (exe, _, old) = paths()?;
    swap(&exe, new, &old)?;
    std::process::Command::new(&exe).arg("--wait-pid").arg(std::process::id().to_string()).spawn().map_err(|e| e.to_string())?;
    Ok(())
}

/// exe → old, new → exe; on failure the original EXE is put back.
fn swap(exe: &Path, new: &Path, old: &Path) -> Result<(), String> {
    let _ = std::fs::remove_file(old);
    std::fs::rename(exe, old).map_err(|e| format!("{}: {e}", exe.display()))?;
    if let Err(e) = std::fs::rename(new, exe) {
        let _ = std::fs::rename(old, exe); // roll back
        return Err(format!("{}: {e}", exe.display()));
    }
    Ok(())
}

/// At startup: wait for the previous instance after an update and remove its old EXE.
pub fn after_start() {
    let args: Vec<String> = std::env::args().collect();
    if let Some(pid) = args.iter().position(|a| a == "--wait-pid").and_then(|i| args.get(i + 1)).and_then(|p| p.parse::<u32>().ok()) {
        wait_for_exit(pid);
    }
    if let Ok((_, new, old)) = paths() {
        let _ = std::fs::remove_file(old);
        let _ = std::fs::remove_file(new);
    }
}

#[cfg(windows)]
fn wait_for_exit(pid: u32) {
    use windows_sys::Win32::Foundation::CloseHandle;
    use windows_sys::Win32::System::Threading::{OpenProcess, WaitForSingleObject, PROCESS_SYNCHRONIZE};
    unsafe {
        let h = OpenProcess(PROCESS_SYNCHRONIZE, 0, pid);
        if h.is_null() { return; }
        WaitForSingleObject(h, 15_000);
        CloseHandle(h);
    }
}

#[cfg(not(windows))]
fn wait_for_exit(_pid: u32) { std::thread::sleep(std::time::Duration::from_secs(2)); }

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn versions() {
        assert_eq!(parse_version("v0.3.2"), Some((0, 3, 2)));
        assert_eq!(parse_version("1.2"), Some((1, 2, 0)));
        assert_eq!(parse_version("v1.0.0-beta"), Some((1, 0, 0)));
        assert_eq!(parse_version("latest"), None);
        assert!(parse_version("v0.10.0") > parse_version("v0.9.9"));
    }

    #[test]
    fn releases_from_api() {
        let v = serde_json::json!([
            {"tag_name": "v0.3.1", "name": "Katana Code v0.3.1", "body": "old", "published_at": "2026-12-19T20:40:00Z", "html_url": "u1", "draft": false, "prerelease": false,
             "assets": [{"name": "katana-code-v0.3.1-windows-x64.exe", "browser_download_url": "d1", "size": 10}]},
            {"tag_name": "v99.0.0", "name": "next", "body": "new\r\nline", "published_at": "2027-01-01T00:00:00Z", "html_url": "u2", "draft": false, "prerelease": false,
             "assets": [{"name": "katana-code-v99.0.0-windows-x64.exe", "browser_download_url": "d2", "size": 20}]},
            {"tag_name": "v100.0.0", "draft": true, "assets": []}
        ]);
        let r = parse_releases(&v);
        assert_eq!(r.len(), 2);
        assert_eq!(r[0].tag, "v99.0.0");
        assert_eq!(r[0].notes, "new\nline");
        assert_eq!(r[0].date, "2027-01-01");
        assert_eq!(newer(&r).map(|x| x.tag.as_str()), Some("v99.0.0"));
    }

    #[test]
    fn swap_running_exe_and_roll_back() {
        let d = std::env::temp_dir().join(format!("katana_swap_{}", std::process::id()));
        let _ = std::fs::create_dir_all(&d);
        let (exe, new, old) = (d.join("app.exe"), d.join("app.exe.new"), d.join("app.exe.old"));
        std::fs::write(&exe, b"old").unwrap();
        std::fs::write(&new, b"new").unwrap();
        swap(&exe, &new, &old).unwrap();
        assert_eq!(std::fs::read(&exe).unwrap(), b"new");
        assert_eq!(std::fs::read(&old).unwrap(), b"old");
        // missing download: original EXE stays in place
        assert!(swap(&exe, &d.join("missing.exe"), &old).is_err());
        assert_eq!(std::fs::read(&exe).unwrap(), b"new");
        let _ = std::fs::remove_dir_all(&d);
    }

    /// Real download of the latest release asset from GitHub (network).
    #[test]
    #[ignore]
    fn download_latest_release() {
        let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
        let list = rt.block_on(fetch_releases()).unwrap();
        let r = list.iter().find(|r| r.asset.is_some()).expect("release with exe");
        let (url, size) = r.asset.clone().unwrap();
        let p = rt.block_on(download(&url, size, |_| {})).unwrap();
        assert_eq!(std::fs::metadata(&p).unwrap().len(), size);
        println!("{} -> {} bytes", r.tag, size);
        let _ = std::fs::remove_file(p);
    }
}


// change 001 - Updates ueber GitHub-Releases: Pruefung beim Start, Release-Liste, Download, EXE tauschen und neu starten
