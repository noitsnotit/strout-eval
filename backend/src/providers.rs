//! Provider adapters. Each one turns a provider-neutral `CallSpec` into a request, sends it
//! as written (no schema rewriting), and normalises the response.

use serde_json::{json, Value};
use std::time::{Duration, Instant};

#[derive(Clone, Debug)]
pub struct CallSpec {
    pub system: Option<String>,
    pub messages: Vec<Value>,
    pub output_schema: Option<Value>,
    pub tools: Vec<Value>,
    pub tool_choice: Option<Value>,
    pub parallel_tool_calls: Option<bool>,
    pub max_output_tokens: u64,
    pub temperature: Option<f64>,
    pub strict: bool,
    /// Provider-native parameters chosen for this model, deep-merged into the request body last.
    pub extra: Option<Value>,
}

/// Portable parameters that are dropped (and reported) when a model rejects them.
/// Schemas, tools and anything from `extra` are never dropped: those are what the user asked to test.
pub const DROPPABLE: [&str; 1] = ["temperature"];

pub fn deep_merge(base: &mut Value, over: &Value) {
    match (base, over) {
        (Value::Object(a), Value::Object(b)) => {
            for (k, v) in b {
                deep_merge(a.entry(k.clone()).or_insert(Value::Null), v);
            }
        }
        (slot, v) => *slot = v.clone(),
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Class {
    Ok,
    Refusal,
    Truncated,
    SchemaRejected,
    ApiError,
    /// 429, 5xx, network errors: worth retrying.
    Retryable,
}

#[derive(Clone, Debug)]
pub struct Normalized {
    pub class: Class,
    pub http_status: u16,
    pub text: Option<String>,
    /// `{name, arguments}`; arguments is a string when the provider returned one.
    pub tool_calls: Vec<Value>,
    pub error: Option<String>,
    pub input_tokens: Option<i64>,
    pub output_tokens: Option<i64>,
    pub latency_ms: i64,
    pub retry_after_s: Option<f64>,
    /// Set when the provider rejected the request because the model does not accept this parameter.
    pub unsupported_param: Option<String>,
    /// The id the provider gave this request, from the `x-request-id` (OpenAI) or `request-id` (Anthropic) response
    /// header. It is what their support asks for when they look into a request.
    pub request_id: Option<String>,
    /// The id this runner gave the request, sent to OpenAI as `X-Client-Request-Id`. OpenAI can look a request up
    /// by it even when no response came back, as after a timeout.
    pub client_request_id: Option<String>,
    pub request: Value,
    pub response: Value,
}

#[derive(Clone, Debug)]
pub struct Target {
    pub provider: String,
    pub model: String,
    pub api_key: String,
    pub base_url: Option<String>,
    pub extra: Option<Value>,
    /// Extra HTTP headers for every request: set for the provider, then by the run's template.
    pub headers: Vec<Header>,
}

/// One custom request header. `shown` is what the user typed and is what gets stored and displayed.
/// `value` is what is sent: the same text with every `${NAME}` replaced from the environment, so a secret can be
/// referenced without ever being written down.
#[derive(Clone, Debug)]
pub struct Header {
    pub name: String,
    pub shown: String,
    pub value: String,
}

/// Headers the runner owns. The first two carry the API key; the rest describe the body it builds.
const RESERVED_HEADERS: [&str; 6] = ["authorization", "x-api-key", "content-type", "content-length", "host", "transfer-encoding"];

/// The environment variables a header value refers to that are not set where this process runs.
pub fn missing_env(shown: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut rest = shown;
    while let Some(start) = rest.find("${") {
        let Some(len) = rest[start..].find('}') else { break };
        let var = &rest[start + 2..start + len];
        if std::env::var(var).is_err() && !out.iter().any(|o| o == var) {
            out.push(var.to_string());
        }
        rest = &rest[start + len + 1..];
    }
    out
}

/// Checks a header as typed and fills in its `${NAME}` references. Errors are written for the person who typed it.
/// `sending` is false when a header is only being saved: the database is shared by processes with different
/// environments, so a reference that cannot be filled in here is not an error until a request needs it.
pub fn header(name: &str, shown: &str, sending: bool) -> Result<Header, String> {
    let name = name.trim();
    let shown = shown.trim();
    if name.is_empty() {
        return Err("A header needs a name.".into());
    }
    if reqwest::header::HeaderName::from_bytes(name.as_bytes()).is_err() {
        return Err(format!("'{name}' is not a valid header name. Use letters, digits and hyphens."));
    }
    if RESERVED_HEADERS.contains(&name.to_ascii_lowercase().as_str()) {
        return Err(format!("'{name}' is set by strout-eval itself and cannot be replaced. API keys belong under API keys."));
    }
    if shown.is_empty() {
        return Err(format!("Header '{name}' needs a value."));
    }
    let mut value = String::new();
    let mut rest = shown;
    while let Some(start) = rest.find("${") {
        let Some(len) = rest[start..].find('}') else { break };
        let var = &rest[start + 2..start + len];
        value.push_str(&rest[..start]);
        match std::env::var(var) {
            Ok(v) => value.push_str(v.trim()),
            Err(_) if sending => return Err(format!("Header '{name}' refers to ${{{var}}}, but {var} is not set in the environment of this process. Set it and start again.")),
            Err(_) => value.push_str("unset"),
        }
        rest = &rest[start + len + 1..];
    }
    value.push_str(rest);
    if reqwest::header::HeaderValue::from_str(&value).is_err() {
        return Err(format!("The value of header '{name}' has characters HTTP does not allow. Use plain ASCII without line breaks."));
    }
    Ok(Header { name: name.to_string(), shown: shown.to_string(), value })
}

/// Later headers replace earlier ones of the same name, whatever the case.
pub fn merge_headers(base: Vec<Header>, over: Vec<Header>) -> Vec<Header> {
    let mut out: Vec<Header> = base.into_iter().filter(|b| !over.iter().any(|o| o.name.eq_ignore_ascii_case(&b.name))).collect();
    out.extend(over);
    out
}

/// What was typed, by name: safe to store and to show.
pub fn headers_shown(headers: &[Header]) -> Option<Value> {
    (!headers.is_empty()).then(|| Value::Object(headers.iter().map(|h| (h.name.clone(), json!(h.shown))).collect()))
}

/// Adds the custom headers to a request. A custom header replaces a default of the same name, such as anthropic-version.
fn with_headers(req: reqwest::RequestBuilder, headers: &[Header]) -> reqwest::RequestBuilder {
    let mut map = reqwest::header::HeaderMap::new();
    for h in headers {
        if let (Ok(n), Ok(v)) = (reqwest::header::HeaderName::from_bytes(h.name.as_bytes()), reqwest::header::HeaderValue::from_str(&h.value)) {
            map.insert(n, v);
        }
    }
    req.headers(map)
}

pub fn default_base(provider: &str) -> &'static str {
    match provider {
        "anthropic" => "https://api.anthropic.com",
        _ => "https://api.openai.com",
    }
}

fn looks_like_schema_error(msg: &str, param: &str, code: &str) -> bool {
    let m = msg.to_lowercase();
    param.starts_with("text.format")
        || param.starts_with("tools")
        || code.contains("schema")
        || code == "invalid_function_parameters"
        || m.contains("schema")
        || m.contains("output_config")
        || m.contains("input_schema")
        || m.contains("grammar")
        // Anthropic names the offending tool by path ("tools.3.custom.name: ...") and has its own wording
        // for the strict-tool and compilation limits. "tool_choice: ..." errors are not about the definition.
        || m.contains("tools.")
        || m.contains("strict tool")
        || m.contains("too complex")
}

// ------------------------------------------------------------------ OpenAI Responses API

pub fn openai_request(spec: &CallSpec, model: &str) -> Value {
    let mut input = Vec::new();
    for m in &spec.messages {
        match m["role"].as_str().unwrap_or("") {
            "tool" => input.push(json!({
                "type": "function_call_output",
                "call_id": m["tool_call_id"],
                "output": m["content"],
            })),
            role => {
                if let Some(c) = m.get("content").filter(|c| !c.is_null()) {
                    input.push(json!({ "role": role, "content": c }));
                }
                for tc in m.get("tool_calls").and_then(Value::as_array).cloned().unwrap_or_default() {
                    input.push(json!({
                        "type": "function_call",
                        "call_id": tc["id"],
                        "name": tc["name"],
                        "arguments": tc["arguments"].to_string(),
                    }));
                }
            }
        }
    }
    let mut body = json!({ "model": model, "input": input, "max_output_tokens": spec.max_output_tokens });
    if let Some(s) = &spec.system {
        body["instructions"] = json!(s);
    }
    if let Some(t) = spec.temperature {
        body["temperature"] = json!(t);
    }
    if let Some(schema) = &spec.output_schema {
        body["text"] = json!({ "format": {
            "type": "json_schema", "name": "output", "schema": schema, "strict": spec.strict,
        }});
    }
    if !spec.tools.is_empty() {
        let tools: Vec<Value> = spec
            .tools
            .iter()
            .map(|t| {
                let mut o = json!({
                    "type": "function",
                    "name": t["name"],
                    "parameters": t["parameters"],
                    "strict": t.get("strict").and_then(Value::as_bool).unwrap_or(spec.strict),
                });
                if let Some(d) = t.get("description") {
                    o["description"] = d.clone();
                }
                o
            })
            .collect();
        body["tools"] = json!(tools);
        if let Some(tc) = &spec.tool_choice {
            body["tool_choice"] = match tc {
                Value::String(_) => tc.clone(),
                other => json!({ "type": "function", "name": other["name"] }),
            };
        }
        if let Some(p) = spec.parallel_tool_calls {
            body["parallel_tool_calls"] = json!(p);
        }
    }
    if let Some(extra) = &spec.extra {
        deep_merge(&mut body, extra);
    }
    body
}

fn openai_parse(status: u16, body: &Value, n: &mut Normalized) {
    if status != 200 {
        let e = &body["error"];
        let msg = e["message"].as_str().unwrap_or("").to_string();
        if status == 400 && (e["code"] == "unsupported_parameter" || msg.starts_with("Unsupported parameter")) {
            n.unsupported_param = e["param"].as_str().map(String::from);
        }
        n.class = if status == 429 || status >= 500 {
            Class::Retryable
        } else if status == 400
            && looks_like_schema_error(&msg, e["param"].as_str().unwrap_or(""), e["code"].as_str().unwrap_or(""))
        {
            Class::SchemaRejected
        } else {
            Class::ApiError
        };
        n.error = Some(if msg.is_empty() { body.to_string() } else { msg });
        return;
    }
    n.input_tokens = body["usage"]["input_tokens"].as_i64();
    n.output_tokens = body["usage"]["output_tokens"].as_i64();
    let mut text = String::new();
    let mut refused = false;
    for item in body["output"].as_array().cloned().unwrap_or_default() {
        match item["type"].as_str().unwrap_or("") {
            "message" => {
                for part in item["content"].as_array().cloned().unwrap_or_default() {
                    match part["type"].as_str().unwrap_or("") {
                        "output_text" => text.push_str(part["text"].as_str().unwrap_or("")),
                        "refusal" => {
                            refused = true;
                            n.error = part["refusal"].as_str().map(String::from);
                        }
                        _ => {}
                    }
                }
            }
            "function_call" => n.tool_calls.push(json!({ "name": item["name"], "arguments": item["arguments"] })),
            _ => {}
        }
    }
    if !text.is_empty() {
        n.text = Some(text);
    }
    let reason = body["incomplete_details"]["reason"].as_str().unwrap_or("");
    n.class = if refused || reason == "content_filter" {
        Class::Refusal
    } else if body["status"] == "incomplete" {
        Class::Truncated
    } else {
        Class::Ok
    };
}

// --------------------------------------------------------------- Anthropic Messages API

pub fn anthropic_request(spec: &CallSpec, model: &str) -> Value {
    let mut messages = Vec::new();
    for m in &spec.messages {
        match m["role"].as_str().unwrap_or("") {
            "tool" => {
                let block = json!({ "type": "tool_result", "tool_use_id": m["tool_call_id"], "content": m["content"] });
                // The results of one parallel batch go into a single user message.
                let joined = messages.last_mut().and_then(|last: &mut Value| {
                    let only_results = last["role"] == "user"
                        && last["content"].as_array().map_or(false, |a| a.iter().all(|b| b["type"] == "tool_result"));
                    if only_results { last["content"].as_array_mut() } else { None }
                });
                match joined {
                    Some(blocks) => blocks.push(block),
                    None => messages.push(json!({ "role": "user", "content": [block] })),
                }
            }
            "assistant" => {
                let mut blocks = Vec::new();
                if let Some(c) = m.get("content").and_then(Value::as_str) {
                    blocks.push(json!({ "type": "text", "text": c }));
                }
                for tc in m.get("tool_calls").and_then(Value::as_array).cloned().unwrap_or_default() {
                    blocks.push(json!({ "type": "tool_use", "id": tc["id"], "name": tc["name"], "input": tc["arguments"] }));
                }
                messages.push(json!({ "role": "assistant", "content": blocks }));
            }
            role => messages.push(json!({ "role": role, "content": m["content"] })),
        }
    }
    let mut body = json!({ "model": model, "max_tokens": spec.max_output_tokens, "messages": messages });
    let mut system = spec.system.clone();
    if let Some(t) = spec.temperature {
        body["temperature"] = json!(t);
    }
    if let Some(schema) = &spec.output_schema {
        if spec.strict {
            body["output_config"] = json!({ "format": { "type": "json_schema", "schema": schema } });
        } else {
            // The Messages API has no best-effort JSON mode, so the non-strict baseline is prompt-only.
            let hint = format!("Respond with a single JSON value that matches this JSON Schema, and nothing else:\n{schema}");
            system = Some(match system {
                Some(s) => format!("{s}\n\n{hint}"),
                None => hint,
            });
        }
    }
    if let Some(s) = system {
        body["system"] = json!(s);
    }
    if !spec.tools.is_empty() {
        let tools: Vec<Value> = spec
            .tools
            .iter()
            .map(|t| {
                let mut o = json!({ "name": t["name"], "input_schema": t["parameters"] });
                if let Some(d) = t.get("description") {
                    o["description"] = d.clone();
                }
                if t.get("strict").and_then(Value::as_bool).unwrap_or(spec.strict) {
                    o["strict"] = json!(true);
                }
                o
            })
            .collect();
        body["tools"] = json!(tools);
        let mut choice = spec.tool_choice.as_ref().map(|tc| match tc.as_str() {
            Some("required") => json!({ "type": "any" }),
            Some(other) => json!({ "type": other }),
            None => json!({ "type": "tool", "name": tc["name"] }),
        });
        if spec.parallel_tool_calls == Some(false) {
            let c = choice.get_or_insert(json!({ "type": "auto" }));
            if c["type"] != "none" {
                c["disable_parallel_tool_use"] = json!(true);
            }
        }
        if let Some(c) = choice {
            body["tool_choice"] = c;
        }
    }
    if let Some(extra) = &spec.extra {
        deep_merge(&mut body, extra);
    }
    body
}

fn anthropic_parse(status: u16, body: &Value, n: &mut Normalized) {
    if status != 200 {
        let msg = body["error"]["message"].as_str().unwrap_or("").to_string();
        // No machine-readable code here, so recognise the message: it names the parameter and says it is not accepted.
        let low = msg.to_lowercase();
        if status == 400 && ["not supported", "unsupported", "deprecated", "not allowed", "not permitted"].iter().any(|w| low.contains(w)) {
            n.unsupported_param = DROPPABLE.iter().find(|p| low.contains(**p)).map(|p| p.to_string());
        }
        n.class = if status == 429 || status >= 500 {
            Class::Retryable
        } else if status == 400 && looks_like_schema_error(&msg, "", "") {
            Class::SchemaRejected
        } else {
            Class::ApiError
        };
        n.error = Some(if msg.is_empty() { body.to_string() } else { msg });
        return;
    }
    n.input_tokens = body["usage"]["input_tokens"].as_i64();
    n.output_tokens = body["usage"]["output_tokens"].as_i64();
    let mut text = String::new();
    for block in body["content"].as_array().cloned().unwrap_or_default() {
        match block["type"].as_str().unwrap_or("") {
            "text" => text.push_str(block["text"].as_str().unwrap_or("")),
            "tool_use" => n.tool_calls.push(json!({ "name": block["name"], "arguments": block["input"] })),
            _ => {}
        }
    }
    if !text.is_empty() {
        n.text = Some(text);
    }
    n.class = match body["stop_reason"].as_str().unwrap_or("") {
        "refusal" => Class::Refusal,
        "max_tokens" | "model_context_window_exceeded" => Class::Truncated,
        _ => Class::Ok,
    };
}

// ----------------------------------------------------------------------------- transport

pub async fn call(http: &reqwest::Client, target: &Target, spec: &CallSpec, timeout: Duration) -> Normalized {
    let base = target.base_url.clone().unwrap_or_else(|| default_base(&target.provider).to_string());
    let base = base.trim_end_matches('/');
    let (url, body, req) = if target.provider == "anthropic" {
        let body = anthropic_request(spec, &target.model);
        let req = http
            .post(format!("{base}/v1/messages"))
            .header("x-api-key", &target.api_key)
            .header("anthropic-version", "2023-06-01");
        (format!("{base}/v1/messages"), body, req)
    } else {
        let body = openai_request(spec, &target.model);
        let req = http.post(format!("{base}/v1/responses")).bearer_auth(&target.api_key);
        (format!("{base}/v1/responses"), body, req)
    };
    // Name the request for OpenAI, unless a custom header already does.
    let client_request_id = (target.provider != "anthropic" && !target.headers.iter().any(|h| h.name.eq_ignore_ascii_case("x-client-request-id")))
        .then(|| format!("strout-{}", uuid::Uuid::new_v4()));
    let req = match &client_request_id {
        Some(id) => req.header("X-Client-Request-Id", id),
        None => req,
    };
    let req = with_headers(req, &target.headers);
    let mut n = Normalized {
        class: Class::ApiError,
        http_status: 0,
        text: None,
        tool_calls: vec![],
        error: None,
        input_tokens: None,
        output_tokens: None,
        latency_ms: 0,
        retry_after_s: None,
        unsupported_param: None,
        request_id: None,
        client_request_id,
        // The key travels in a header and is never part of what gets stored. Custom headers are stored as typed,
        // with ${NAME} references left as references.
        request: match headers_shown(&target.headers) {
            Some(h) => json!({ "url": url, "headers": h, "body": body }),
            None => json!({ "url": url, "body": body }),
        },
        response: Value::Null,
    };
    let started = Instant::now();
    let sent = req.json(&body).timeout(timeout).send().await;
    match sent {
        Err(e) => {
            n.class = Class::Retryable;
            n.error = Some(format!("network error: {e}"));
        }
        Ok(resp) => {
            n.http_status = resp.status().as_u16();
            // Each provider has its own header for it; a gateway in front may use the other one.
            let header = |name: &str| resp.headers().get(name).and_then(|v| v.to_str().ok()).map(String::from);
            n.request_id = match target.provider.as_str() {
                "anthropic" => header("request-id").or_else(|| header("x-request-id")),
                _ => header("x-request-id").or_else(|| header("request-id")),
            };
            n.retry_after_s = resp
                .headers()
                .get("retry-after")
                .and_then(|v| v.to_str().ok())
                .and_then(|v| v.parse().ok());
            match resp.text().await {
                Err(e) => {
                    n.class = Class::Retryable;
                    n.error = Some(format!("network error while reading the response: {e}"));
                }
                Ok(text) => {
                    let parsed: Value = serde_json::from_str(&text).unwrap_or(json!({ "non_json_body": text }));
                    // Anthropic repeats the id in the body of an error.
                    if n.request_id.is_none() {
                        n.request_id = parsed["request_id"].as_str().map(String::from);
                    }
                    if target.provider == "anthropic" {
                        anthropic_parse(n.http_status, &parsed, &mut n);
                    } else {
                        openai_parse(n.http_status, &parsed, &mut n);
                    }
                    n.response = parsed;
                }
            }
        }
    }
    n.latency_ms = started.elapsed().as_millis() as i64;
    n
}

/// List model ids the key can use.
pub async fn list_models(http: &reqwest::Client, provider: &str, key: &str, base_url: Option<&str>, headers: &[Header]) -> Result<Vec<String>, String> {
    let base = base_url.unwrap_or(default_base(provider)).trim_end_matches('/').to_string();
    let req = if provider == "anthropic" {
        http.get(format!("{base}/v1/models?limit=1000"))
            .header("x-api-key", key)
            .header("anthropic-version", "2023-06-01")
    } else {
        http.get(format!("{base}/v1/models")).bearer_auth(key)
    };
    let req = with_headers(req, headers);
    let resp = req.timeout(Duration::from_secs(20)).send().await.map_err(|e| format!("network error: {e}"))?;
    let status = resp.status();
    let body: Value = resp.json().await.map_err(|e| format!("unreadable response: {e}"))?;
    if !status.is_success() {
        return Err(body["error"]["message"].as_str().unwrap_or("request failed").to_string());
    }
    const NOT_TEXT: [&str; 12] = [
        "embedding", "whisper", "tts", "dall-e", "moderation", "image", "audio", "realtime", "transcribe", "sora", "babbage", "davinci",
    ];
    let mut ids: Vec<String> = body["data"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .filter_map(|m| m["id"].as_str().map(String::from))
        .filter(|id| !NOT_TEXT.iter().any(|x| id.contains(x)))
        .collect();
    ids.sort();
    Ok(ids)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn spec() -> CallSpec {
        CallSpec {
            system: None,
            messages: vec![json!({ "role": "user", "content": "hi" })],
            output_schema: Some(json!({ "type": "object" })),
            tools: vec![],
            tool_choice: None,
            parallel_tool_calls: None,
            max_output_tokens: 100,
            temperature: Some(0.0),
            strict: true,
            extra: Some(json!({ "reasoning": { "effort": "low" }, "text": { "verbosity": "low" } })),
        }
    }

    fn blank() -> Normalized {
        Normalized {
            class: Class::Ok, http_status: 0, text: None, tool_calls: vec![], error: None, input_tokens: None, output_tokens: None,
            latency_ms: 0, retry_after_s: None, unsupported_param: None, request_id: None, client_request_id: None,
            request: Value::Null, response: Value::Null,
        }
    }

    #[test]
    fn extra_params_merge_without_clobbering_the_schema() {
        let body = openai_request(&spec(), "m");
        assert_eq!(body["reasoning"]["effort"], "low");
        assert_eq!(body["text"]["verbosity"], "low");
        assert_eq!(body["text"]["format"]["type"], "json_schema");
        assert_eq!(body["temperature"], 0.0);
        let body = anthropic_request(&spec(), "m");
        assert_eq!(body["reasoning"]["effort"], "low");
        assert_eq!(body["output_config"]["format"]["type"], "json_schema");
    }

    #[test]
    fn openai_unsupported_parameter_is_recognised() {
        let mut n = blank();
        let body = json!({ "error": { "message": "Unsupported parameter: 'temperature' is not supported with this model.",
            "type": "invalid_request_error", "param": "temperature", "code": "unsupported_parameter" } });
        openai_parse(400, &body, &mut n);
        assert_eq!(n.unsupported_param.as_deref(), Some("temperature"));
        assert_eq!(n.class, Class::ApiError);
    }

    #[test]
    fn a_rejected_schema_is_not_mistaken_for_an_unsupported_sampling_parameter() {
        let mut n = blank();
        let body = json!({ "error": { "message": "Invalid schema for response_format 'output'", "param": "text.format.schema", "code": "invalid_json_schema" } });
        openai_parse(400, &body, &mut n);
        assert_eq!(n.unsupported_param, None);
        assert_eq!(n.class, Class::SchemaRejected);
    }

    #[test]
    fn anthropic_message_naming_temperature_is_recognised() {
        let mut n = blank();
        anthropic_parse(400, &json!({ "error": { "type": "invalid_request_error", "message": "temperature is not supported for this model" } }), &mut n);
        assert_eq!(n.unsupported_param.as_deref(), Some("temperature"));
        let mut n = blank();
        anthropic_parse(400, &json!({ "error": { "type": "invalid_request_error", "message": "max_tokens: field required" } }), &mut n);
        assert_eq!(n.unsupported_param, None);
    }
}
