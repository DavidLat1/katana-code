//! Windows: Tray-Symbol mit Status-Tooltip und Benachrichtigungen (Shell_NotifyIcon).
//! Benachrichtigungen erscheinen unter Windows 10/11 als Toast im Info-Center.
//! Ein Klick auf das Symbol oder die Benachrichtigung holt das Fenster nach vorn.

/// App-Symbol als RGBA (Kreis in Akzentfarbe mit hellem Funken), für Fenster und Tray.
pub fn icon_rgba(size: u32) -> Vec<u8> {
    let mut px = vec![0u8; (size * size * 4) as usize];
    let c = size as f32 / 2.0;
    let r = c - 0.5;
    for y in 0..size {
        for x in 0..size {
            let (fx, fy) = (x as f32 + 0.5 - c, y as f32 + 0.5 - c);
            let d = (fx * fx + fy * fy).sqrt();
            // Kantenglättung am Kreisrand
            let a = (r - d + 0.5).clamp(0.0, 1.0);
            if a <= 0.0 { continue; }
            // vierzackiger Funke: |x|^0.5 + |y|^0.5 <= k
            let (nx, ny) = (fx.abs() / c, fy.abs() / c);
            let s = nx.sqrt() + ny.sqrt();
            let spark = ((0.78 - s) * c * 0.9).clamp(0.0, 1.0);
            let (br, bg, bb) = (0xD9u8 as f32, 0x77u8 as f32, 0x57u8 as f32);
            let mix = |base: f32| base + (255.0 - base) * spark;
            let i = ((y * size + x) * 4) as usize;
            px[i] = mix(br) as u8;
            px[i + 1] = mix(bg) as u8;
            px[i + 2] = mix(bb) as u8;
            px[i + 3] = (a * 255.0) as u8;
        }
    }
    px
}

#[cfg(windows)]
mod imp {
    use std::sync::atomic::{AtomicBool, AtomicIsize, Ordering};
    use std::sync::Mutex;
    use windows_sys::Win32::Foundation::HWND;
    use windows_sys::Win32::UI::Shell::{Shell_NotifyIconW, NIF_ICON, NIF_INFO, NIF_MESSAGE, NIF_TIP, NIIF_INFO, NIM_ADD, NIM_DELETE, NIM_MODIFY, NOTIFYICONDATAW};
    use windows_sys::Win32::UI::WindowsAndMessaging::{CreateIcon, WM_APP};

    /// Nachricht, die das Tray-Symbol an das Fenster schickt (siehe win_fix::subclass_proc).
    pub const MSG: u32 = WM_APP + 0x4B;
    const ID: u32 = 0x4B41;
    static HWND_: AtomicIsize = AtomicIsize::new(0);
    static ICON: AtomicIsize = AtomicIsize::new(0);
    static ADDED: AtomicBool = AtomicBool::new(false);
    static LAST_TIP: Mutex<String> = Mutex::new(String::new());

    pub fn set_hwnd(h: HWND) { HWND_.store(h as isize, Ordering::Relaxed); }

    fn icon() -> isize {
        let cur = ICON.load(Ordering::Relaxed);
        if cur != 0 { return cur; }
        let n = 32u32;
        let rgba = super::icon_rgba(n);
        // 32-bpp-Icon: XOR-Daten als BGRA, AND-Maske leer (Alpha regelt die Transparenz)
        let mut bgra = Vec::with_capacity(rgba.len());
        for p in rgba.chunks(4) { bgra.extend_from_slice(&[p[2], p[1], p[0], p[3]]); }
        let and = vec![0u8; (n * n / 8) as usize];
        let h = unsafe { CreateIcon(std::ptr::null_mut(), n as i32, n as i32, 1, 32, and.as_ptr(), bgra.as_ptr()) } as isize;
        ICON.store(h, Ordering::Relaxed);
        h
    }

    fn copy(dst: &mut [u16], s: &str) {
        let w: Vec<u16> = s.encode_utf16().take(dst.len() - 1).collect();
        dst[..w.len()].copy_from_slice(&w);
        dst[w.len()] = 0;
    }

    fn base() -> Option<NOTIFYICONDATAW> {
        let h = HWND_.load(Ordering::Relaxed);
        if h == 0 { return None; }
        let mut d: NOTIFYICONDATAW = unsafe { std::mem::zeroed() };
        d.cbSize = std::mem::size_of::<NOTIFYICONDATAW>() as u32;
        d.hWnd = h as HWND;
        d.uID = ID;
        Some(d)
    }

    fn ensure(tip: &str) -> bool {
        if ADDED.load(Ordering::Relaxed) { return true; }
        let Some(mut d) = base() else { return false };
        d.uFlags = NIF_ICON | NIF_TIP | NIF_MESSAGE;
        d.uCallbackMessage = MSG;
        d.hIcon = icon() as _;
        copy(&mut d.szTip, tip);
        let ok = unsafe { Shell_NotifyIconW(NIM_ADD, &d) } != 0;
        ADDED.store(ok, Ordering::Relaxed);
        if ok { *LAST_TIP.lock().unwrap() = tip.to_string(); }
        ok
    }

    /// Tooltip des Tray-Symbols setzen (legt das Symbol bei Bedarf an).
    pub fn set_status(tip: &str) {
        if !ensure(tip) { return; }
        let mut last = LAST_TIP.lock().unwrap();
        if *last == tip { return; }
        let Some(mut d) = base() else { return };
        d.uFlags = NIF_TIP;
        copy(&mut d.szTip, tip);
        unsafe { Shell_NotifyIconW(NIM_MODIFY, &d) };
        *last = tip.to_string();
    }

    /// Benachrichtigung zeigen (Toast im Info-Center).
    pub fn notify(title: &str, body: &str) {
        if !ensure("Katana Code") { return; }
        let Some(mut d) = base() else { return };
        d.uFlags = NIF_INFO;
        copy(&mut d.szInfoTitle, title);
        copy(&mut d.szInfo, if body.is_empty() { " " } else { body });
        d.dwInfoFlags = NIIF_INFO;
        unsafe { Shell_NotifyIconW(NIM_MODIFY, &d) };
    }

    pub fn remove() {
        if !ADDED.swap(false, Ordering::Relaxed) { return; }
        if let Some(d) = base() { unsafe { Shell_NotifyIconW(NIM_DELETE, &d) }; }
        LAST_TIP.lock().unwrap().clear();
    }
}

#[cfg(windows)]
pub use imp::*;

#[cfg(not(windows))]
mod imp_none {
    pub fn set_status(_tip: &str) {}
    pub fn notify(_title: &str, _body: &str) {}
    pub fn remove() {}
}
#[cfg(not(windows))]
pub use imp_none::*;

/// Text für eine Benachrichtigung kürzen (eine Zeile, ohne Markdown-Zeichen).
pub fn short(s: &str, n: usize) -> String {
    let line = s.lines().map(str::trim).find(|l| !l.is_empty() && !l.starts_with("```")).unwrap_or("");
    let clean: String = line.trim_start_matches(['#', '>', '-', '*', ' ']).replace("**", "").replace('`', "");
    if clean.chars().count() > n { clean.chars().take(n - 1).collect::<String>() + "…" } else { clean }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn icon_and_short_text() {
        let px = icon_rgba(32);
        assert_eq!(px.len(), 32 * 32 * 4);
        assert_eq!(px[3], 0); // Ecke transparent
        let mid = ((16 * 32 + 16) * 4) as usize;
        assert_eq!(px[mid + 3], 255);
        assert_eq!(short("\n## **Fertig** mit `x`\nmehr", 50), "Fertig mit x");
        assert_eq!(short("abcdef", 4), "abc…");
    }
}

// change 001 - Tray-Symbol mit Status-Tooltip, Windows-Benachrichtigungen, gezeichnetes App-Symbol
