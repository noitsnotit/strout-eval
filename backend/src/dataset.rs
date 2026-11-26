//! Dataset loading: parse, validate shape, merge defaults, resolve references, hash.
//! Implements docs/dataset-spec.md sections 2-4, 9, 10 and the main lint rules of section 11.

use serde_json::{json, Map, Value};
use sha2::{Digest, Sha256};
use std::collections::{HashMap, HashSet};
use std::sync::OnceLock;

const DATASET_SCHEMA: &str = include_str!("../../spec/dataset.schema.json");

pub struct Loaded {
    pub name: String,
    pub version: String,
    pub description: String,
    pub content_hash: String,
    pub tests: Vec<Value>,
    pub warnings: Vec<String>,
}

/// A JSON number as an exact decimal: (mantissa, digits after the point).
fn decimal(n: &serde_json::Number) -> Option<(i128, u32)> {
    let text = n.to_string();
    let (body, exp) = match text.split_once(['e', 'E']) {
        Some((b, e)) => (b, e.parse::<i32>().ok()?),
        None => (text.as_str(), 0),
    };
    let (int, frac) = body.split_once('.').unwrap_or((body, ""));
    let mantissa: i128 = format!("{int}{frac}").parse().ok()?;
    let scale = frac.len() as i32 - exp;
    if scale >= 0 {
        (scale <= 30).then_some((mantissa, scale as u32))
    } else {
        Some((mantissa.checked_mul(10i128.checked_pow((-scale) as u32)?)?, 0))
    }
}

/// `multipleOf` in decimal arithmetic. The library divides floats, which makes 19.99 fail
/// `multipleOf: 0.01`, the most common use of the keyword.
struct DecimalMultipleOf {
    divisor: serde_json::Number,
    location: jsonschema::paths::Location,
}

impl DecimalMultipleOf {
    fn holds(&self, instance: &Value) -> bool {
        let Value::Number(n) = instance else { return true };
        let exact = (|| {
            let ((a, sa), (b, sb)) = (decimal(n)?, decimal(&self.divisor)?);
            let scale = sa.max(sb);
            let a = a.checked_mul(10i128.checked_pow(scale - sa)?)?;
            let b = b.checked_mul(10i128.checked_pow(scale - sb)?)?;
            (b != 0).then(|| a % b == 0)
        })();
        exact.unwrap_or_else(|| {
            let q = n.as_f64().unwrap_or(0.0) / self.divisor.as_f64().unwrap_or(1.0);
            (q - q.round()).abs() < 1e-9
        })
    }
}

impl jsonschema::Keyword for DecimalMultipleOf {
    fn validate<'i>(&self, instance: &'i Value, location: &jsonschema::paths::LazyLocation) -> Result<(), jsonschema::ValidationError<'i>> {
        if self.holds(instance) {
            Ok(())
        } else {
            Err(jsonschema::ValidationError::custom(
                self.location.clone(),
                location.into(),
                instance,
                format!("{instance} is not a multiple of {}", self.divisor),
            ))
        }
    }
    fn is_valid(&self, instance: &Value) -> bool {
        self.holds(instance)
    }
}

/// Validate `instance` against `schema` (JSON Schema 2020-12, format assertions on).
/// `Err` means the schema itself could not be compiled.
pub fn validate(schema: &Value, instance: &Value) -> Result<Vec<String>, String> {
    let v = jsonschema::options()
        .with_draft(jsonschema::Draft::Draft202012)
        .should_validate_formats(true)
        .with_keyword("multipleOf", |_, value, location| match value {
            Value::Number(d) if d.as_f64().map_or(false, |x| x > 0.0) => {
                Ok(Box::new(DecimalMultipleOf { divisor: d.clone(), location }) as Box<dyn jsonschema::Keyword>)
            }
            other => Err(jsonschema::ValidationError::custom(location, jsonschema::paths::Location::new(), other, "multipleOf must be a number greater than 0")),
        })
        .build(schema)
        .map_err(|e| e.to_string())?;
    Ok(v.iter_errors(instance)
        .take(20)
        .map(|e| {
            let p = e.instance_path.to_string();
            format!("{}: {}", if p.is_empty() { "$".into() } else { p }, e)
        })
        .collect())
}

fn shape_validator() -> &'static jsonschema::Validator {
    static V: OnceLock<jsonschema::Validator> = OnceLock::new();
    V.get_or_init(|| {
        let schema: Value = serde_json::from_str(DATASET_SCHEMA).expect("dataset schema is JSON");
        jsonschema::options()
            .with_draft(jsonschema::Draft::Draft202012)
            .build(&schema)
            .expect("dataset schema compiles")
    })
}

pub fn sha(v: &Value) -> String {
    // serde_json with preserve_order keeps the authored key order, which the spec requires.
    hex::encode(Sha256::digest(serde_json::to_vec(v).unwrap()))
}

fn deep_merge(base: &Value, over: &Value) -> Value {
    match (base, over) {
        (Value::Object(a), Value::Object(b)) => {
            let mut out = a.clone();
            for (k, v) in b {
                let merged = match out.get(k) {
                    Some(existing) => deep_merge(existing, v),
                    None => v.clone(),
                };
                out.insert(k.clone(), merged);
            }
            Value::Object(out)
        }
        _ => over.clone(),
    }
}

pub fn load(text: &str, filename: &str) -> Result<Loaded, Vec<String>> {
    let doc: Value = if filename.ends_with(".json") {
        serde_json::from_str(text).map_err(|e| vec![format!("E01 not valid JSON: {e}")])?
    } else {
        serde_yaml::from_str(text).map_err(|e| vec![format!("E02 not valid YAML: {e}")])?
    };

    let shape: Vec<String> = shape_validator()
        .iter_errors(&doc)
        .take(30)
        .map(|e| format!("E01 {}: {}", e.instance_path, e))
        .collect();
    if !shape.is_empty() {
        return Err(shape);
    }

    let empty = Map::new();
    let obj = doc.as_object().unwrap();
    let defaults = obj.get("defaults").cloned().unwrap_or(json!({}));
    let schemas = obj.get("schemas").and_then(Value::as_object).unwrap_or(&empty);
    let tools = obj.get("tools").and_then(Value::as_object).unwrap_or(&empty);
    let judges = obj.get("judges").and_then(Value::as_object).unwrap_or(&empty);
    let raw_tests = obj.get("tests").and_then(Value::as_array).cloned().unwrap_or_default();

    let mut errors = Vec::new();
    let mut warnings = Vec::new();
    if raw_tests.is_empty() {
        errors.push("E05 dataset has no tests".to_string());
    }

    let mut seen = HashSet::new();
    let mut tests: Vec<Value> = Vec::new();

    for raw in &raw_tests {
        let id = raw["id"].as_str().unwrap().to_string();
        if !seen.insert(id.clone()) {
            errors.push(format!("E03 duplicate test id '{id}'"));
            continue;
        }
        let mut t = deep_merge(&defaults, raw);
        let m = t.as_object_mut().unwrap();

        // Paired slots: what the test writes replaces the other half coming from defaults.
        if raw.get("output_schema").is_some() {
            m.remove("output_schema_ref");
        }
        if raw.get("output_schema_ref").is_some() {
            m.remove("output_schema");
        }
        if let Some(name) = m.remove("output_schema_ref") {
            match schemas.get(name.as_str().unwrap_or("")) {
                Some(s) => {
                    m.insert("output_schema".into(), s.clone());
                }
                None => errors.push(format!("E04 {id}: unknown output_schema_ref {name}")),
            }
        }

        // Tools: names become inline definitions.
        if let Some(Value::Array(list)) = m.get("tools").cloned() {
            let mut resolved = Vec::new();
            for item in list {
                match item {
                    Value::String(name) => match tools.get(&name) {
                        Some(body) => {
                            let mut o = Map::new();
                            o.insert("name".into(), json!(name));
                            for (k, v) in body.as_object().unwrap() {
                                o.insert(k.clone(), v.clone());
                            }
                            resolved.push(Value::Object(o));
                        }
                        None => errors.push(format!("E04 {id}: unknown tool '{name}'")),
                    },
                    other => resolved.push(other),
                }
            }
            m.insert("tools".into(), Value::Array(resolved));
        }

        // Input: prompt shorthand becomes messages.
        let mut input = m.get("input").cloned().unwrap_or(json!({}));
        if raw.get("input").and_then(|i| i.get("messages")).is_some() {
            input.as_object_mut().unwrap().remove("prompt");
        }
        if let Some(p) = input.as_object_mut().unwrap().remove("prompt") {
            input["messages"] = json!([{ "role": "user", "content": p }]);
        }
        if input.get("messages").is_none() {
            errors.push(format!("E05 {id}: no input"));
        }
        m.insert("input".into(), input);

        if m.get("output_schema").is_none() && m.get("tools").is_none() {
            errors.push(format!("E05 {id}: needs output_schema or tools"));
        }

        if !m.contains_key("family") {
            m.insert("family".into(), json!(id));
        }
        if !m.contains_key("variant") {
            m.insert("variant".into(), json!("canonical"));
        }
        if !m.contains_key("kind") {
            m.insert("kind".into(), json!("task"));
        }
        if (m["kind"] == "limit") != m.contains_key("probe") {
            errors.push(format!("E06 {id}: kind 'limit' and probe must come together"));
        }

        // Judge checks: inline the rubric, check fields override it.
        let tool_names: Vec<String> = m
            .get("tools")
            .and_then(Value::as_array)
            .map(|a| a.iter().filter_map(|x| x["name"].as_str().map(String::from)).collect())
            .unwrap_or_default();
        let has_schema = m.contains_key("output_schema");
        let has_tools = m.contains_key("tools");
        if let Some(checks) = m.get_mut("grading").and_then(|g| g.get_mut("checks")).and_then(Value::as_array_mut) {
            for c in checks.iter_mut() {
                let ty = c["type"].as_str().unwrap_or("").to_string();
                match ty.as_str() {
                    "exact" | "fields" if !has_schema => errors.push(format!("E07 {id}: '{ty}' check needs output_schema")),
                    "tool_calls" => {
                        if !has_tools {
                            errors.push(format!("E07 {id}: tool_calls check needs tools"));
                        }
                        for e in c["expected"].as_array().cloned().unwrap_or_default() {
                            let n = e["name"].as_str().unwrap_or("");
                            if !tool_names.iter().any(|t| t == n) {
                                errors.push(format!("E07 {id}: expected call to unknown tool '{n}'"));
                            }
                        }
                    }
                    "judge" => {
                        let mut merged = Map::new();
                        if let Some(name) = c.get("rubric").and_then(Value::as_str) {
                            match judges.get(name) {
                                Some(r) => merged = r.as_object().unwrap().clone(),
                                None => errors.push(format!("E04 {id}: unknown rubric '{name}'")),
                            }
                        }
                        merged.remove("calibration");
                        merged.remove("description");
                        for (k, v) in c.as_object().unwrap() {
                            merged.insert(k.clone(), v.clone());
                        }
                        if let Some(scale) = merged.get("scale").filter(|s| s.is_object()) {
                            let (lo, hi) = (scale["min"].as_f64().unwrap_or(0.0), scale["max"].as_f64().unwrap_or(0.0));
                            match merged.get("pass_threshold").and_then(Value::as_f64) {
                                Some(th) if th >= lo && th <= hi => {}
                                _ => errors.push(format!("E10 {id}: numeric scale needs pass_threshold within range")),
                            }
                        }
                        *c = Value::Object(merged);
                    }
                    _ => {}
                }
            }
        }
        tests.push(t);
    }

    // Second pass: validate_against and derived_from point at other tests.
    let by_id: HashMap<String, Value> = tests
        .iter()
        .map(|t| (t["id"].as_str().unwrap().to_string(), t.clone()))
        .collect();
    for t in tests.iter_mut() {
        let id = t["id"].as_str().unwrap().to_string();
        if let Some(src) = t.get("derived_from").and_then(|d| d["test"].as_str()) {
            if !by_id.contains_key(src) {
                errors.push(format!("E04 {id}: derived_from unknown test '{src}'"));
            }
        }
        let va = t.get("grading").and_then(|g| g.get("validate_against")).cloned();
        if let Some(va) = va {
            let mut conf = json!({});
            if let Some(other) = va.get("test").and_then(Value::as_str) {
                match by_id.get(other) {
                    Some(o) => {
                        if let Some(s) = o.get("output_schema") {
                            conf["output_schema"] = s.clone();
                        }
                        let mut tm = Map::new();
                        for tool in o.get("tools").and_then(Value::as_array).cloned().unwrap_or_default() {
                            tm.insert(tool["name"].as_str().unwrap_or("").into(), tool["parameters"].clone());
                        }
                        conf["tools"] = Value::Object(tm);
                    }
                    None => errors.push(format!("E04 {id}: validate_against unknown test '{other}'")),
                }
            } else if let Some(name) = va.get("schema_ref").and_then(Value::as_str) {
                match schemas.get(name) {
                    Some(s) => conf["output_schema"] = s.clone(),
                    None => errors.push(format!("E04 {id}: validate_against unknown schema '{name}'")),
                }
            } else if let Some(s) = va.get("schema") {
                conf["output_schema"] = s.clone();
            }
            t["grading"]["validate_against"] = conf;
        }

        // E08 / W01 / W04: expected answers and schemas should agree.
        let expected_pass = t.pointer("/grading/expected_outcome").and_then(Value::as_str).unwrap_or("pass") == "pass";
        let conf_schema = t
            .pointer("/grading/validate_against/output_schema")
            .or_else(|| t.get("output_schema"))
            .cloned();
        if let Some(schema) = t.get("output_schema") {
            if validate(schema, &json!(null)).is_err()
                && t.pointer("/grading/expected_outcome").and_then(Value::as_str) != Some("schema_rejected")
            {
                warnings.push(format!("W01 {id}: output_schema is not a valid JSON Schema 2020-12"));
            }
        }
        for c in t.pointer("/grading/checks").and_then(Value::as_array).cloned().unwrap_or_default() {
            let ty = c["type"].as_str().unwrap_or("");
            if (ty == "exact" || ty == "fields") && c.get("path").is_none() && expected_pass {
                if let Some(schema) = &conf_schema {
                    if let Ok(errs) = validate(schema, &c["expected"]) {
                        if let Some(first) = errs.first() {
                            if ty == "exact" {
                                errors.push(format!("E08 {id}: expected violates the schema ({first})"));
                            } else {
                                warnings.push(format!("W04 {id}: expected violates the schema ({first})"));
                            }
                        }
                    }
                }
            }
        }

        let gen = json!({
            "input": t.get("input"),
            "output_schema": t.get("output_schema"),
            "tools": t.get("tools"),
            "tool_choice": t.get("tool_choice"),
            "parallel_tool_calls": t.get("parallel_tool_calls"),
            "request": t.get("request"),
        });
        t["gen_hash"] = json!(sha(&gen));
        t["grade_hash"] = json!(sha(t.get("grading").unwrap_or(&Value::Null)));
    }

    // W02 / W03: families.
    let mut fam: HashMap<String, Vec<&Value>> = HashMap::new();
    for t in &tests {
        fam.entry(t["family"].as_str().unwrap().to_string()).or_default().push(t);
    }
    for (f, ts) in &fam {
        if ts.len() > 1 && !ts.iter().all(|t| t["kind"] == "limit") {
            if ts.iter().filter(|t| t["variant"] == "canonical").count() != 1 {
                warnings.push(format!("W02 family '{f}' should have exactly one canonical variant"));
            }
            if ts.iter().map(|t| sha(&t["input"])).collect::<HashSet<_>>().len() > 1 {
                warnings.push(format!("W03 family '{f}': variants have different inputs"));
            }
        }
    }
    for (name, r) in judges {
        if r.get("calibration").and_then(Value::as_array).map_or(true, |a| a.is_empty()) {
            warnings.push(format!("W06 judge '{name}' has no calibration examples"));
        }
    }

    if !errors.is_empty() {
        return Err(errors);
    }

    let mut fingerprint: Vec<Value> = tests.iter().map(|t| json!([t["id"], t["gen_hash"], t["grade_hash"]])).collect();
    fingerprint.sort_by(|a, b| a[0].as_str().cmp(&b[0].as_str()));
    Ok(Loaded {
        name: obj["name"].as_str().unwrap().to_string(),
        version: obj.get("version").and_then(Value::as_str).unwrap_or("").to_string(),
        description: obj.get("description").and_then(Value::as_str).unwrap_or("").to_string(),
        content_hash: sha(&Value::Array(fingerprint)),
        tests,
        warnings,
    })
}
