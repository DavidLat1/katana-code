//! OpenAI-kompatibles Format (`/chat/completions`): Verlauf und Tools übersetzen, Stream zusammensetzen.
//! Der Agent-Loop in `api.rs` arbeitet intern mit dem Anthropic-Format; hier wird hin und zurück übersetzt.
use crate::backend::api::Usage;
use crate::core::UiEvent;
use serde_json::{Value, json};

/// Verbindung zu einem OpenAI-kompatiblen Anbieter.
#[derive(Clone)]
pub struct Wire {
    pub provider: String,
    pub base: String,
    pub key: Option<String>,
}

/// Anthropic-Tooldefinitionen (`name`, `description`, `input_schema`) → OpenAI `tools`.
pub fn tools_to_openai(defs: &[Value]) -> Vec<Value> {
    defs.iter().map(|d| json!({
        "type": "function",
        "function": { "name": d["name"], "description": d["description"], "parameters": d["input_schema"] }
    })).collect()
}

/// Verlauf im Anthropic-Format → OpenAI-Nachrichten (mit Systemprompt vorn).
pub fn to_openai_messages(system: &str, history: &[Value]) -> Vec<Value> {
    let mut out = vec![json!({"role":"system","content":system})];
    for m in history {
        let role = m["role"].as_str().unwrap_or("user");
        if let Some(s) = m["content"].as_str() { out.push(json!({"role":role,"content":s})); continue; }
        let Some(parts) = m["content"].as_array() else { continue };
        if role == "assistant" {
            let text: String = parts.iter().filter(|b| b["type"] == "text").filter_map(|b| b["text"].as_str()).collect::<Vec<_>>().join("\n");
            let calls: Vec<Value> = parts.iter().filter(|b| b["type"] == "tool_use").map(|b| json!({
                "id": b["id"], "type": "function",
                "function": { "name": b["name"], "arguments": b["input"].to_string() }
            })).collect();
            let mut msg = json!({"role":"assistant","content": if text.is_empty() && !calls.is_empty() { Value::Null } else { json!(text) }});
            if !calls.is_empty() { msg["tool_calls"] = json!(calls); }
            out.push(msg);
        } else {
            // Tool-Ergebnisse werden eigene `tool`-Nachrichten, der Rest eine User-Nachricht
            let mut rest: Vec<Value> = vec![];
            for b in parts {
                match b["type"].as_str() {
                    Some("tool_result") => {
                        let content = b["content"].as_str().map(String::from).unwrap_or_else(|| b["content"].to_string());
                        out.push(json!({"role":"tool","tool_call_id":b["tool_use_id"],"content":content}));
                    }
                    Some("text") => rest.push(json!({"type":"text","text":b["text"]})),
                    Some("image") => {
                        let url = format!("data:{};base64,{}", b["source"]["media_type"].as_str().unwrap_or("image/png"), b["source"]["data"].as_str().unwrap_or(""));
                        rest.push(json!({"type":"image_url","image_url":{"url":url}}));
                    }
                    _ => {}
                }
            }
            if rest.len() == 1 && rest[0]["type"] == "text" { out.push(json!({"role":"user","content":rest[0]["text"]})); }
            else if !rest.is_empty() { out.push(json!({"role":"user","content":rest})); }
        }
    }
    out
}

/// Sammelt einen `/chat/completions`-Stream.
#[derive(Default)]
pub struct Acc {
    text: String,
    /// Tool-Aufrufe je `index`: (id, name, Argumente als Text).
    calls: Vec<(String, String, String)>,
    finish: Option<String>,
    pub usage: Usage,
    /// Kosten laut Anbieter (OpenRouter meldet sie mit).
    pub cost: Option<f64>,
    pub done: bool,
}

impl Acc {
    /// Ein `data:`-Feld verarbeiten.
    pub fn handle(&mut self, data: &str, emit: &mut dyn FnMut(UiEvent)) -> Result<(), String> {
        let data = data.trim();
        if data == "[DONE]" { self.done = true; return Ok(()); }
        if data.is_empty() { return Ok(()); }
        let v: Value = serde_json::from_str(data).map_err(|e| format!("Stream-JSON ungültig: {e}"))?;
        if let Some(e) = v.get("error").filter(|e| !e.is_null()) {
            return Err(e["message"].as_str().map(String::from).unwrap_or_else(|| e.to_string()));
        }
        if let Some(u) = v.get("usage").filter(|u| u.is_object()) {
            let cached = u["prompt_tokens_details"]["cached_tokens"].as_u64().unwrap_or(0);
            if let Some(n) = u["prompt_tokens"].as_u64() { self.usage.input = n.saturating_sub(cached); self.usage.cache_read = cached; }
            if let Some(n) = u["completion_tokens"].as_u64() { self.usage.output = n; }
            if let Some(c) = u["cost"].as_f64() { self.cost = Some(c); }
        }
        let Some(ch) = v["choices"].get(0) else { return Ok(()) };
        let d = &ch["delta"];
        if let Some(t) = d["content"].as_str().filter(|t| !t.is_empty()) {
            self.text.push_str(t);
            emit(UiEvent::TextDelta(t.to_string()));
        }
        for key in ["reasoning_content", "reasoning"] {
            if let Some(t) = d[key].as_str().filter(|t| !t.is_empty()) { emit(UiEvent::ThinkingDelta(t.to_string())); break; }
        }
        if let Some(calls) = d["tool_calls"].as_array() {
            for (n, c) in calls.iter().enumerate() {
                let idx = c["index"].as_u64().map(|i| i as usize).unwrap_or(n);
                while self.calls.len() <= idx { self.calls.push(Default::default()); }
                let slot = &mut self.calls[idx];
                if let Some(id) = c["id"].as_str().filter(|s| !s.is_empty()) { slot.0 = id.to_string(); }
                if let Some(nm) = c["function"]["name"].as_str().filter(|s| !s.is_empty()) { slot.1.push_str(nm); }
                if let Some(a) = c["function"]["arguments"].as_str() { slot.2.push_str(a); }
            }
        }
        if let Some(f) = ch["finish_reason"].as_str() { self.finish = Some(f.to_string()); }
        Ok(())
    }

    /// Hat der Stream ein Ende gemeldet?
    pub fn finished(&self) -> bool { self.done || self.finish.is_some() }

    /// Ergebnis als Anthropic-Inhaltsblöcke plus Stop-Grund (`end_turn`, `tool_use`, `max_tokens`, `refusal`).
    pub fn into_content(self) -> Result<(Vec<Value>, String), String> {
        let mut content = vec![];
        if !self.text.is_empty() { content.push(json!({"type":"text","text":self.text})); }
        let mut tools = 0;
        for (n, (id, name, args)) in self.calls.into_iter().enumerate() {
            if name.is_empty() { continue; }
            let input: Value = if args.trim().is_empty() { json!({}) } else {
                serde_json::from_str(&args).map_err(|e| format!("Tool-Argumente von {name} ungültig: {e}"))?
            };
            let id = if id.is_empty() { format!("call_{n}") } else { id };
            content.push(json!({"type":"tool_use","id":id,"name":name,"input":input}));
            tools += 1;
        }
        // manche Anbieter melden "stop", obwohl Tool-Aufrufe da sind
        let stop = match self.finish.as_deref() {
            _ if tools > 0 => "tool_use",
            Some("length") => "max_tokens",
            Some("content_filter") => "refusal",
            _ => "end_turn",
        };
        Ok((content, stop.to_string()))
    }
}

/// Header `x-ratelimit-*` sind je Anbieter verschieden; Fehlertexte vereinheitlichen.
pub fn error_hint(status: u16) -> &'static str {
    match status {
        401 | 403 => crate::ui::i18n::t(" (API-Key prüfen)", " (check the API key)"),
        402 => crate::ui::i18n::t(" (kein Guthaben)", " (no credits left)"),
        404 => crate::ui::i18n::t(" (Modell nicht gefunden)", " (model not found)"),
        _ => "",
    }
}

/// Lehnt das Modell Werkzeuge ab? Dann geht es als reiner Chat weiter.
pub fn tools_unsupported(msg: &str) -> bool {
    let m = msg.to_lowercase();
    (m.contains("tool") || m.contains("function")) && (m.contains("not support") || m.contains("unsupported") || m.contains("does not support"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn history_converts_tool_round_trip() {
        let h = vec![
            json!({"role":"user","content":"lies a.rs"}),
            json!({"role":"assistant","content":[{"type":"text","text":"Mache ich."},{"type":"tool_use","id":"t1","name":"Read","input":{"file_path":"a.rs"}}]}),
            json!({"role":"user","content":[{"type":"tool_result","tool_use_id":"t1","content":"fn main(){}","is_error":false}]}),
            json!({"role":"user","content":[{"type":"image","source":{"type":"base64","media_type":"image/png","data":"AAA"}},{"type":"text","text":"und das?"}]}),
        ];
        let m = to_openai_messages("sys", &h);
        assert_eq!(m[0]["role"], "system");
        assert_eq!(m[1]["content"], "lies a.rs");
        assert_eq!(m[2]["tool_calls"][0]["function"]["name"], "Read");
        let args: Value = serde_json::from_str(m[2]["tool_calls"][0]["function"]["arguments"].as_str().unwrap()).unwrap();
        assert_eq!(args["file_path"], "a.rs");
        assert_eq!(m[3]["role"], "tool");
        assert_eq!(m[3]["tool_call_id"], "t1");
        assert_eq!(m[4]["content"][0]["image_url"]["url"], "data:image/png;base64,AAA");
    }

    #[test]
    fn tools_translate() {
        let t = tools_to_openai(&[json!({"name":"Read","description":"d","input_schema":{"type":"object"}})]);
        assert_eq!(t[0]["function"]["parameters"]["type"], "object");
        assert_eq!(t[0]["type"], "function");
    }

    #[test]
    fn stream_text_reasoning_and_split_tool_calls() {
        let mut acc = Acc::default();
        let mut evs = vec![];
        let mut emit = |e: UiEvent| evs.push(e);
        for d in [
            r#"{"choices":[{"delta":{"reasoning_content":"denke"}}]}"#,
            r#"{"choices":[{"delta":{"content":"Hal"}}]}"#,
            r#"{"choices":[{"delta":{"content":"lo"}}]}"#,
            r#"{"choices":[{"delta":{"tool_calls":[{"index":0,"id":"c1","function":{"name":"Read","arguments":"{\"file_"}}]}}]}"#,
            r#"{"choices":[{"delta":{"tool_calls":[{"index":1,"id":"c2","function":{"name":"Glob","arguments":"{}"}}]}}]}"#,
            r#"{"choices":[{"delta":{"tool_calls":[{"index":0,"function":{"arguments":"path\":\"a.rs\"}"}}]}}]}"#,
            r#"{"choices":[{"delta":{},"finish_reason":"tool_calls"}]}"#,
            r#"{"choices":[],"usage":{"prompt_tokens":100,"completion_tokens":7,"prompt_tokens_details":{"cached_tokens":40},"cost":0.0012}}"#,
            "[DONE]",
        ] { acc.handle(d, &mut emit).unwrap(); }
        assert!(acc.finished());
        assert_eq!(acc.usage, Usage { input: 60, output: 7, cache_read: 40, cache_write: 0 });
        assert_eq!(acc.cost, Some(0.0012));
        let (c, stop) = acc.into_content().unwrap();
        assert_eq!(stop, "tool_use");
        assert_eq!(c[0]["text"], "Hallo");
        assert_eq!(c[1]["input"]["file_path"], "a.rs");
        assert_eq!(c[2]["name"], "Glob");
        assert_eq!(evs.len(), 3);
    }

    #[test]
    fn stream_errors_and_broken_json() {
        let mut acc = Acc::default();
        let mut emit = |_e: UiEvent| {};
        assert_eq!(acc.handle(r#"{"error":{"message":"rate limited"}}"#, &mut emit).unwrap_err(), "rate limited");
        let mut acc = Acc::default();
        acc.handle(r#"{"choices":[{"delta":{"tool_calls":[{"index":0,"id":"x","function":{"name":"Read","arguments":"{oops"}}]},"finish_reason":"stop"}]}"#, &mut emit).unwrap();
        assert!(acc.into_content().is_err());
        let mut acc = Acc::default();
        acc.handle(r#"{"choices":[{"delta":{"content":"x"},"finish_reason":"length"}]}"#, &mut emit).unwrap();
        assert_eq!(acc.into_content().unwrap().1, "max_tokens");
        assert!(tools_unsupported("This model does not support tools"));
        assert!(!tools_unsupported("rate limit"));
    }
}

// change 001 - Neu: OpenAI-kompatibles Format - Verlauf und Tools uebersetzen, Stream mit Text, Reasoning, gestueckelten Tool-Aufrufen und Usage
