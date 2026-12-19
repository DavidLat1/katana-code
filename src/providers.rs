//! Anbieter-Registry: alle OpenAI-kompatiblen Anbieter mit Basis-URL, Key-Herkunft und Link zum Key.
//! Keys liegen nur im Windows-Schlüsselbund (`KatanaCode` / `provider:<id>`) oder kommen aus Umgebungsvariablen.
use serde_json::Value;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Auth { Key, None }

#[derive(Clone, Copy, Debug)]
pub struct Provider {
    pub id: &'static str,
    pub name: &'static str,
    /// Kürzel für den Modell-Chip im Composer.
    pub short: &'static str,
    pub base_url: &'static str,
    pub auth: Auth,
    /// Umgebungsvariable mit dem Key (wird erkannt, wenn kein Key gespeichert ist).
    pub env: &'static str,
    /// Seite, auf der man einen Key bekommt.
    pub key_url: &'static str,
    pub local: bool,
}

pub const CUSTOM: &str = "custom";

pub const ALL: &[Provider] = &[
    Provider { id: "openrouter", name: "OpenRouter", short: "OR", base_url: "https://openrouter.ai/api/v1", auth: Auth::Key, env: "OPENROUTER_API_KEY", key_url: "https://openrouter.ai/keys", local: false },
    Provider { id: "openai", name: "OpenAI", short: "GPT", base_url: "https://api.openai.com/v1", auth: Auth::Key, env: "OPENAI_API_KEY", key_url: "https://platform.openai.com/api-keys", local: false },
    Provider { id: "gemini", name: "Google Gemini", short: "Gem", base_url: "https://generativelanguage.googleapis.com/v1beta/openai", auth: Auth::Key, env: "GEMINI_API_KEY", key_url: "https://aistudio.google.com/apikey", local: false },
    Provider { id: "groq", name: "Groq", short: "Groq", base_url: "https://api.groq.com/openai/v1", auth: Auth::Key, env: "GROQ_API_KEY", key_url: "https://console.groq.com/keys", local: false },
    Provider { id: "mistral", name: "Mistral", short: "Mis", base_url: "https://api.mistral.ai/v1", auth: Auth::Key, env: "MISTRAL_API_KEY", key_url: "https://console.mistral.ai/api-keys", local: false },
    Provider { id: "deepseek", name: "DeepSeek", short: "DS", base_url: "https://api.deepseek.com/v1", auth: Auth::Key, env: "DEEPSEEK_API_KEY", key_url: "https://platform.deepseek.com/api_keys", local: false },
    Provider { id: "xai", name: "xAI", short: "xAI", base_url: "https://api.x.ai/v1", auth: Auth::Key, env: "XAI_API_KEY", key_url: "https://console.x.ai", local: false },
    Provider { id: "together", name: "Together AI", short: "Tog", base_url: "https://api.together.xyz/v1", auth: Auth::Key, env: "TOGETHER_API_KEY", key_url: "https://api.together.ai/settings/api-keys", local: false },
    Provider { id: "fireworks", name: "Fireworks", short: "FW", base_url: "https://api.fireworks.ai/inference/v1", auth: Auth::Key, env: "FIREWORKS_API_KEY", key_url: "https://fireworks.ai/account/api-keys", local: false },
    Provider { id: "cerebras", name: "Cerebras", short: "Cer", base_url: "https://api.cerebras.ai/v1", auth: Auth::Key, env: "CEREBRAS_API_KEY", key_url: "https://cloud.cerebras.ai", local: false },
    Provider { id: "ollama", name: "Ollama", short: "Lokal", base_url: "http://localhost:11434/v1", auth: Auth::None, env: "", key_url: "https://ollama.com/download", local: true },
    Provider { id: "lmstudio", name: "LM Studio", short: "Lokal", base_url: "http://localhost:1234/v1", auth: Auth::None, env: "", key_url: "https://lmstudio.ai", local: true },
    Provider { id: CUSTOM, name: "Eigener Anbieter", short: "API", base_url: "", auth: Auth::Key, env: "", key_url: "", local: false },
];

pub fn get(id: &str) -> Option<&'static Provider> { ALL.iter().find(|p| p.id == id) }

pub fn name(id: &str) -> &str {
    if id == CUSTOM { return crate::ui::i18n::t("Eigener Anbieter", "Custom provider"); }
    get(id).map_or(id, |p| p.name)
}

/// Basis-URL (beim eigenen Anbieter aus den Einstellungen).
pub fn base_url(id: &str, custom_url: &str) -> String {
    if id == CUSTOM { return custom_url.trim().trim_end_matches('/').to_string(); }
    get(id).map(|p| p.base_url.to_string()).unwrap_or_default()
}

// ---------- Keys ----------

const KEYRING_SERVICE: &str = "KatanaCode";

fn entry(id: &str) -> Option<keyring::Entry> { keyring::Entry::new(KEYRING_SERVICE, &format!("provider:{id}")).ok() }

#[cfg(test)]
fn test_path(id: &str) -> std::path::PathBuf { std::env::temp_dir().join(format!("katana-prov-{}-{id}.test", std::process::id())) }

/// Woher kommt der Key?
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum KeySource { Stored, Env, Missing }

pub fn key_source(id: &str) -> KeySource {
    if stored_key(id).is_some() { return KeySource::Stored; }
    if env_key(id).is_some() { return KeySource::Env; }
    KeySource::Missing
}

fn stored_key(id: &str) -> Option<String> {
    #[cfg(test)]
    { return std::fs::read_to_string(test_path(id)).ok().filter(|k| !k.is_empty()); }
    #[cfg(not(test))]
    { entry(id).and_then(|e| e.get_password().ok()).filter(|k| !k.is_empty()) }
}

fn env_key(id: &str) -> Option<String> {
    let p = get(id)?;
    if p.env.is_empty() { return None; }
    std::env::var(p.env).ok().map(|k| k.trim().to_string()).filter(|k| !k.is_empty())
}

/// Key für Anfragen: gespeichert, sonst aus der Umgebung.
pub fn key(id: &str) -> Option<String> { stored_key(id).or_else(|| env_key(id)) }

pub fn set_key(id: &str, key: &str) -> anyhow::Result<()> {
    let key = key.trim();
    anyhow::ensure!(!key.is_empty(), "leerer Key");
    #[cfg(test)]
    { crate::store::settings::atomic_write(&test_path(id), key.as_bytes())?; let _ = entry; return Ok(()); }
    #[cfg(not(test))]
    {
        let e = entry(id).ok_or_else(|| anyhow::anyhow!("Windows Credential Manager not available - key NOT saved"))?;
        e.set_password(key).map_err(|e| anyhow::anyhow!("Could not store key securely: {e}"))
    }
}

pub fn delete_key(id: &str) {
    #[cfg(test)]
    { let _ = std::fs::remove_file(test_path(id)); }
    #[cfg(not(test))]
    { if let Some(e) = entry(id) { let _ = e.delete_credential(); } }
}

/// Ist der Anbieter nutzbar (Key vorhanden bzw. lokal/eigene URL)?
pub fn configured(id: &str, custom_url: &str) -> bool {
    match get(id) {
        Some(p) if p.id == CUSTOM => !custom_url.trim().is_empty(),
        Some(p) if p.auth == Auth::None => true,
        Some(_) => key(id).is_some(),
        None => false,
    }
}

// ---------- Modelle ----------

/// Modell-IDs aus einer `/models`-Antwort (OpenAI-Format `data[].id`, Gemini mit Präfix `models/`).
pub fn parse_models(v: &Value) -> Vec<String> {
    let arr = v["data"].as_array().or_else(|| v["models"].as_array());
    let mut out: Vec<String> = arr.map(|a| a.iter().filter_map(|m| m["id"].as_str().or_else(|| m["name"].as_str()))
        .map(|s| s.strip_prefix("models/").unwrap_or(s).to_string()).collect()).unwrap_or_default();
    out.sort();
    out.dedup();
    out
}

/// Darf ein Key an diese Adresse? Nur verschlüsselt (https) oder an den eigenen Rechner.
pub fn key_allowed(base: &str) -> bool {
    let b = base.trim().to_ascii_lowercase();
    if b.starts_with("https://") { return true; }
    let Some(rest) = b.strip_prefix("http://") else { return false };
    let host = rest.split([char::from(47), char::from(63), char::from(35)]).next().unwrap_or("");
    let host = if host.starts_with(char::from(91)) { host.split(char::from(93)).next().unwrap_or("").trim_start_matches(char::from(91)) } else { host.rsplit_once(char::from(58)).map_or(host, |(h, _)| h) };
    host == "localhost" || host == "::1" || host.starts_with("127.")
}

pub const INSECURE_URL: (&str, &str) = ("Aus Sicherheitsgründen wird der Key nur über https oder an localhost gesendet.", "For security the key is only sent over https or to localhost.");

/// Modellliste abrufen (auch als Verbindungstest).
pub async fn fetch_models(base: String, key: Option<String>) -> Result<Vec<String>, String> {
    if base.is_empty() { return Err(crate::ui::i18n::t("Keine Basis-URL", "No base URL").into()); }
    let client = reqwest::Client::builder().connect_timeout(std::time::Duration::from_secs(5)).timeout(std::time::Duration::from_secs(20))
        .user_agent("katana-code").build().map_err(|e| e.to_string())?;
    let mut req = client.get(format!("{base}/models"));
    if let Some(k) = key {
        if !key_allowed(&base) { return Err(crate::ui::i18n::t(INSECURE_URL.0, INSECURE_URL.1).into()); }
        req = req.bearer_auth(k);
    }
    let r = req.send().await.map_err(|e| if e.is_connect() { crate::ui::i18n::t("Nicht erreichbar (läuft der Dienst?)", "Not reachable (is it running?)").to_string() } else { e.to_string() })?;
    let status = r.status();
    let text = r.text().await.unwrap_or_default();
    if !status.is_success() {
        return Err(match status.as_u16() {
            401 | 403 => crate::ui::i18n::t("Key ungültig oder ohne Berechtigung", "Key invalid or not permitted").to_string(),
            s => format!("HTTP {s}: {}", text.chars().take(160).collect::<String>()),
        });
    }
    let v: Value = serde_json::from_str(&text).map_err(|e| e.to_string())?;
    Ok(parse_models(&v))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn key_only_over_https_or_localhost() {
        assert!(key_allowed("https://openrouter.ai/api/v1"));
        assert!(key_allowed("http://localhost:11434/v1"));
        assert!(key_allowed("http://127.0.0.1:1234/v1"));
        assert!(key_allowed("http://[::1]:8080/v1"));
        assert!(!key_allowed("http://example.com/v1"));
        assert!(!key_allowed("http://localhost.evil.com/v1"));
        assert!(!key_allowed("ftp://x"));
    }

    #[test]
    fn registry_is_consistent() {
        for p in ALL {
            assert!(p.id == CUSTOM || p.base_url.starts_with("http"), "{}", p.id);
            assert!(!p.base_url.ends_with('/'), "{}", p.id);
            assert_eq!(get(p.id).map(|x| x.id), Some(p.id));
        }
        assert_eq!(base_url(CUSTOM, " http://x/v1/ "), "http://x/v1");
        assert!(configured("ollama", ""));
        assert!(!configured(CUSTOM, ""));
    }

    #[test]
    fn models_from_openai_and_gemini() {
        assert_eq!(parse_models(&json!({"data":[{"id":"b"},{"id":"a"},{"id":"a"}]})), vec!["a", "b"]);
        assert_eq!(parse_models(&json!({"data":[{"id":"models/gemini-2.5-flash"}]})), vec!["gemini-2.5-flash"]);
        assert!(parse_models(&json!({})).is_empty());
    }

    #[test]
    fn key_store_round_trip() {
        delete_key("groq");
        set_key("groq", " gsk_test ").unwrap();
        assert_eq!(key("groq").as_deref(), Some("gsk_test"));
        assert_eq!(key_source("groq"), KeySource::Stored);
        delete_key("groq");
        assert_eq!(stored_key("groq"), None);
    }
}

// change 001 - Neu: Anbieter-Registry, Keys im Schluesselbund oder aus Umgebungsvariablen, Modellliste abrufen
// change 002 - Key nur ueber https oder an localhost senden
