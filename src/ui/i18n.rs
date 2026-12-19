//! Minimal i18n: every UI string is written as t(german, english). The language is a global switch.
use std::sync::atomic::{AtomicBool, Ordering};

static EN: AtomicBool = AtomicBool::new(false);

pub fn set_english(on: bool) { EN.store(on, Ordering::Relaxed); }

pub fn en() -> bool { EN.load(Ordering::Relaxed) }

/// Picks the string for the active language.
pub fn t(de: &'static str, en_s: &'static str) -> &'static str { if en() { en_s } else { de } }

/// Compact token count: 950, 12.3k, 1.2M.
pub fn tokens(n: u64) -> String {
    match n {
        0..=999 => n.to_string(),
        1_000..=999_999 => format!("{:.1}k", n as f64 / 1_000.0).replace(".0k", "k"),
        _ => format!("{:.1}M", n as f64 / 1_000_000.0).replace(".0M", "M"),
    }
}

pub fn time_ago(unix: u64) -> String {
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(unix);
    let d = now.saturating_sub(unix);
    let (n, de, en_s) = match d {
        0..=59 => return t("gerade eben", "just now").into(),
        60..=3599 => (d / 60, "Min", "min"),
        3600..=86399 => (d / 3600, "Std", "h"),
        _ => (d / 86400, "T", "d"),
    };
    if en() { format!("{n} {en_s} ago") } else { format!("vor {n} {de}") }
}

fn now_unix() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}

/// Abstand lokale Zeit – UTC in Sekunden (inkl. Sommerzeit), unter Windows über die System-API.
pub fn local_offset_secs() -> i64 {
    #[cfg(windows)]
    {
        use windows_sys::Win32::System::SystemInformation::{GetLocalTime, GetSystemTime};
        let (mut l, mut u) = unsafe { (std::mem::zeroed(), std::mem::zeroed()) };
        unsafe { GetLocalTime(&mut l); GetSystemTime(&mut u); }
        let mut dd = l.wDay as i64 - u.wDay as i64;
        // Monatswechsel zwischen lokal und UTC (z. B. lokal 31., UTC 1.)
        if dd > 1 { dd = -1; } else if dd < -1 { dd = 1; }
        let d = dd * 1440 + (l.wHour as i64 * 60 + l.wMinute as i64) - (u.wHour as i64 * 60 + u.wMinute as i64);
        d.clamp(-14 * 60, 14 * 60) * 60
    }
    #[cfg(not(windows))]
    { 0 }
}

/// Lokale Stunde (0–23).
pub fn local_hour() -> u32 {
    (((now_unix() as i64 + local_offset_secs()).rem_euclid(86400)) / 3600) as u32
}

/// Lokale Uhrzeit eines Unix-Zeitpunkts („18:00“); bei einem anderen Tag mit Wochentag/Datum.
pub fn clock(unix: u64) -> String {
    let off = local_offset_secs();
    let l = unix as i64 + off;
    let (h, m) = ((l.rem_euclid(86400)) / 3600, (l.rem_euclid(86400) % 3600) / 60);
    let day = l.div_euclid(86400);
    let today = (now_unix() as i64 + off).div_euclid(86400);
    match day - today {
        0 => format!("{h:02}:{m:02}"),
        1 => format!("{} {h:02}:{m:02}", t("morgen", "tomorrow")),
        _ => {
            const DE: [&str; 7] = ["Do", "Fr", "Sa", "So", "Mo", "Di", "Mi"];
            const EN: [&str; 7] = ["Thu", "Fri", "Sat", "Sun", "Mon", "Tue", "Wed"];
            let wd = day.rem_euclid(7) as usize;
            format!("{} {h:02}:{m:02}", if en() { EN[wd] } else { DE[wd] })
        }
    }
}

/// Restzeit bis zu einem Unix-Zeitpunkt („2 Std 14 Min“).
pub fn until(unix: u64) -> String {
    let d = unix.saturating_sub(now_unix());
    let (dd, h, m) = (d / 86400, (d % 86400) / 3600, (d % 3600) / 60);
    if dd > 0 { if en() { format!("{dd} d {h} h") } else { format!("{dd} T {h} Std") } }
    else if h > 0 { if en() { format!("{h} h {m} min") } else { format!("{h} Std {m} Min") } }
    else if en() { format!("{} min", m.max(1)) } else { format!("{} Min", m.max(1)) }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn token_format() {
        assert_eq!(tokens(950), "950");
        assert_eq!(tokens(12_345), "12.3k");
        assert_eq!(tokens(2_000), "2k");
        assert_eq!(tokens(1_250_000), "1.2M");
    }
}

// change 001 - i18n.rs: globale Sprachumschaltung Deutsch/Englisch, Token- und Zeitformat
// change 002 - Lokale Uhrzeit ueber die Windows-API, Uhrzeit und Restzeit fuer Limit-Resets
