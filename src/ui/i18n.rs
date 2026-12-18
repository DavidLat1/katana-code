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
