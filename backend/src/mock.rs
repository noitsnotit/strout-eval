//! A provider that calls nothing. It fabricates plausible responses so the whole pipeline and
//! the UI can be exercised without an API key. Runs against it are labelled as mock everywhere.

use crate::providers::{CallSpec, Class, Normalized};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::time::Duration;

fn roll(parts: &[&str]) -> u64 {
    let d = Sha256::digest(parts.join("|"));
    u64::from_be_bytes(d[..8].try_into().unwrap())
}

fn sample(schema: &Value) -> Value {
    if let Some(e) = schema.get("enum").and_then(Value::as_array) {
        return e.first().cloned().unwrap_or(Value::Null);
    }
    let ty = match schema.get("type") {
        Some(Value::String(s)) => s.as_str(),
        Some(Value::Array(a)) => a.first().and_then(Value::as_str).unwrap_or("string"),
        _ => "object",
    };
    match ty {
        "object" => {
            let mut o = serde_json::Map::new();
            let required: Vec<&str> = schema
                .get("required")
                .and_then(Value::as_array)
                .map(|a| a.iter().filter_map(Value::as_str).collect())
                .unwrap_or_default();
            for (k, v) in schema.get("properties").and_then(Value::as_object).into_iter().flatten() {
                if required.contains(&k.as_str()) {
                    o.insert(k.clone(), sample(v));
                }
            }
            Value::Object(o)
        }
        "array" => json!([sample(schema.get("items").unwrap_or(&json!({ "type": "string" })))]),
        "integer" => json!(schema.get("minimum").and_then(Value::as_i64).unwrap_or(1)),
        "number" => json!(schema.get("minimum").and_then(Value::as_f64).unwrap_or(0.5)),
        "boolean" => json!(true),
        "null" => Value::Null,
        _ => {
            if schema.get("pattern").is_some() {
                json!("10001")
            } else if schema.get("format").and_then(Value::as_str) == Some("date") {
                json!("2026-01-01")
            } else {
                json!("ok")
            }
        }
    }
}

fn set_path(root: &mut Value, path: &str, value: Value) {
    let mut cur = root;
    for seg in path.trim_start_matches('$').split('.').filter(|s| !s.is_empty()) {
        if !cur.is_object() {
            return;
        }
        cur = &mut cur[seg];
    }
    *cur = value;
}

fn spoil(v: &mut Value) -> bool {
    match v {
        Value::String(s) => {
            s.push_str(" (wrong)");
            true
        }
        Value::Number(n) => {
            *v = json!(n.as_f64().unwrap_or(0.0) + 1.0);
            true
        }
        Value::Object(o) => o.values_mut().any(spoil),
        Value::Array(a) => a.iter_mut().any(spoil),
        _ => false,
    }
}

pub async fn call(test: &Value, model: &str, trial: u32, spec: &CallSpec) -> Normalized {
    let id = test["id"].as_str().unwrap_or("");
    let weak = model.contains("weak");
    let effort = spec.extra.as_ref().and_then(|e| e.pointer("/reasoning/effort")).and_then(Value::as_str).unwrap_or("");
    let r = roll(&[model, id, &trial.to_string(), effort]);
    let (speed, skill) = match effort {
        "low" => (0.6, -9),
        "high" => (1.9, 5),
        _ => (1.0, 0),
    };
    let latency = ((250 + (r % 900) as i64) as f64 * speed) as i64 + if trial == 0 { 1400 } else { 0 };
    tokio::time::sleep(Duration::from_millis((latency / 12) as u64)).await;

    let mut n = Normalized {
        class: Class::Ok,
        http_status: 200,
        text: None,
        tool_calls: vec![],
        error: None,
        input_tokens: Some(120 + (r % 200) as i64),
        output_tokens: Some(30 + (r % 90) as i64),
        latency_ms: latency,
        retry_after_s: None,
        unsupported_param: None,
        // Made up, like everything else here, so the places that show a request id have something to show.
        request_id: Some(format!("req_mock_{:012x}", r)),
        client_request_id: None,
        request: json!({ "url": "mock://no-network", "body": { "model": model, "note": "Mock provider: nothing was sent." } }),
        response: json!({ "mock": true }),
    };

    // "mock-reasoning" behaves like a model that refuses sampling parameters.
    if model.contains("reasoning") && spec.temperature.is_some() {
        n.class = Class::ApiError;
        n.http_status = 400;
        n.error = Some("Unsupported parameter: 'temperature' is not supported with this model.".into());
        n.unsupported_param = Some("temperature".into());
        n.input_tokens = None;
        n.output_tokens = None;
        return n;
    }

    let tags: Vec<&str> = test["tags"].as_array().map(|a| a.iter().filter_map(Value::as_str).collect()).unwrap_or_default();
    if weak && spec.strict && tags.contains(&"feature:numeric-bounds") {
        n.class = Class::SchemaRejected;
        n.http_status = 400;
        n.error = Some("Mock: this model rejects schemas that use 'minimum' / 'maximum'.".into());
        n.input_tokens = None;
        n.output_tokens = None;
        return n;
    }
    if spec.max_output_tokens < 64 {
        n.class = Class::Truncated;
        n.text = Some("{\"states\":[{\"state\":\"Alabama\",\"capital\":\"Montgo".into());
        return n;
    }

    let checks = test.pointer("/grading/checks").and_then(Value::as_array).cloned().unwrap_or_default();
    let bar: i64 = if weak { 62 } else { 93 };
    let good = ((r % 100) as i64) < bar + skill;

    if let Some(tc) = checks.iter().find(|c| c["type"] == "tool_calls") {
        for e in tc["expected"].as_array().cloned().unwrap_or_default() {
            let params = spec.tools.iter().find(|t| t["name"] == e["name"]).map(|t| t["parameters"].clone());
            let mut args = e.get("arguments").cloned().unwrap_or_else(|| sample(&params.unwrap_or(json!({}))));
            if !good {
                spoil(&mut args);
            }
            n.tool_calls.push(json!({ "name": e["name"], "arguments": args }));
        }
        if !good && n.tool_calls.is_empty() {
            if let Some(t) = spec.tools.first() {
                n.tool_calls.push(json!({ "name": t["name"], "arguments": sample(&t["parameters"]) }));
            }
        }
        if spec.output_schema.is_none() {
            return n;
        }
    }

    if let Some(schema) = &spec.output_schema {
        if n.tool_calls.is_empty() {
            let mut out = checks
                .iter()
                .find(|c| (c["type"] == "exact" || c["type"] == "fields") && c.get("path").is_none())
                .map(|c| c["expected"].clone())
                .unwrap_or_else(|| sample(schema));
            for c in checks.iter().filter(|c| c["type"] == "exact" && c.get("path").is_some()) {
                set_path(&mut out, c["path"].as_str().unwrap_or("$"), c["expected"].clone());
            }
            if !good {
                if weak && !spec.strict && r % 3 == 0 {
                    n.text = Some(format!("Here is the JSON you asked for:\n{out}"));
                    return n;
                }
                spoil(&mut out);
            }
            n.text = Some(out.to_string());
        }
    }
    n
}
