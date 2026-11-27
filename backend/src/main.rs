mod cli;
mod dataset;
mod grader;
mod mock;
mod overview;
mod providers;
mod runner;

use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use axum::routing::{delete, get, post, put};
use axum::{Json, Router};
use rusqlite::{params, Connection};
use serde::Deserialize;
use serde_json::{json, Map, Value};
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

/// Datasets that ship with the program and are loaded into a new database: the format example and the test suite.
const BUILTIN_DATASETS: &[(&str, &str)] = &[
    ("keywords.yaml", include_str!("../../datasets/suite/keywords.yaml")),
    ("limits.json", include_str!("../../datasets/suite/limits.json")),
    ("spellings.yaml", include_str!("../../datasets/suite/spellings.yaml")),
    ("documents.yaml", include_str!("../../datasets/suite/documents.yaml")),
    ("records.yaml", include_str!("../../datasets/suite/records.yaml")),
    ("transform.yaml", include_str!("../../datasets/suite/transform.yaml")),
    ("reasoning.yaml", include_str!("../../datasets/suite/reasoning.yaml")),
    ("tools.yaml", include_str!("../../datasets/suite/tools.yaml")),
    ("robustness.yaml", include_str!("../../datasets/suite/robustness.yaml")),
    ("observe.yaml", include_str!("../../datasets/suite/observe.yaml")),
    // Last, so that it is the newest dataset and therefore the one a new evaluation starts with: nine cheap tests.
    ("minimal.yaml", include_str!("../../datasets/examples/minimal.yaml")),
];
const CATALOG: &str = include_str!("../../catalog/models.json");

/// The mock provider calls nothing and fabricates responses. It exists to exercise the pipeline without
/// a key (development, tests, demos) and stays out of the product unless STROUT_MOCK is set.
pub fn mock_enabled() -> bool {
    std::env::var("STROUT_MOCK").map_or(false, |v| !v.is_empty() && v != "0")
}

/// The model catalog: what each current model accepts, read from the providers' documentation.
fn catalog() -> &'static Value {
    static C: std::sync::OnceLock<Value> = std::sync::OnceLock::new();
    C.get_or_init(|| {
        let mut c: Value = serde_json::from_str(CATALOG).expect("catalog/models.json is valid JSON");
        if !mock_enabled() {
            return c;
        }
        c["providers"]["mock"] = json!({
            "effort_path": ["reasoning", "effort"],
            "caveats": ["Mock models call nothing. Their capabilities are invented so the interface can be tried without a key."],
            "models": [
                { "id": "mock-strong", "name": "Mock, strong", "blurb": "Mostly right", "efforts": [], "default_effort": null, "temperature": "always", "notes": [] },
                { "id": "mock-weak", "name": "Mock, weak", "blurb": "Often wrong", "efforts": [], "default_effort": null, "temperature": "always",
                  "notes": ["Rejects schemas with numeric bounds."] },
                { "id": "mock-reasoning", "name": "Mock, reasoning", "blurb": "Has effort levels", "efforts": ["low", "medium", "high"], "default_effort": "medium",
                  "temperature": "never", "notes": ["Rejects temperature, like a reasoning model."] },
            ],
        });
        c
    })
}

fn catalog_model(provider: &str, model: &str) -> Option<&'static Value> {
    catalog()["providers"][provider]["models"].as_array()?.iter().find(|m| m["id"] == model)
}
/// (id, label, API key variable, base URL variable)
const PROVIDERS: [(&str, &str, &str, &str); 2] = [
    ("openai", "OpenAI · Responses API", "OPENAI_API_KEY", "OPENAI_BASE_URL"),
    ("anthropic", "Anthropic · Messages API", "ANTHROPIC_API_KEY", "ANTHROPIC_BASE_URL"),
];

/// One named API key for a provider. A provider can have several, each with its own base URL.
#[derive(Clone)]
struct Credential {
    id: String,
    provider: String,
    name: String,
    key: String,
    base_url: Option<String>,
    source: &'static str,
}

#[derive(Clone)]
pub struct AppState {
    db: Arc<Mutex<Connection>>,
    pub http: reqwest::Client,
    /// API keys live in memory only. They are never written to the database or to logs.
    keys: Arc<Mutex<Vec<Credential>>>,
    cancels: Arc<Mutex<HashMap<String, Arc<AtomicBool>>>>,
}

type ApiError = (StatusCode, Json<Value>);
type ApiResult = Result<Json<Value>, ApiError>;

fn fail(status: StatusCode, msg: impl Into<String>) -> ApiError {
    (status, Json(json!({ "error": msg.into() })))
}

fn now() -> String {
    chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Millis, true)
}

fn parse(s: String) -> Value {
    serde_json::from_str(&s).unwrap_or(Value::Null)
}

impl AppState {
    fn init(conn: &Connection) {
        conn.execute_batch(
            "PRAGMA journal_mode = WAL;
             CREATE TABLE IF NOT EXISTS datasets (
               id TEXT PRIMARY KEY, name TEXT, version TEXT, description TEXT, content_hash TEXT UNIQUE,
               n_tests INTEGER, warnings TEXT, tests TEXT, created_at TEXT);
             CREATE TABLE IF NOT EXISTS runs (
               id TEXT PRIMARY KEY, group_id TEXT, dataset_id TEXT, dataset_name TEXT, provider TEXT, model TEXT,
               config TEXT, tests TEXT, status TEXT, total INTEGER DEFAULT 0, created_at TEXT, started_at TEXT, finished_at TEXT);
             CREATE TABLE IF NOT EXISTS results (
               id INTEGER PRIMARY KEY AUTOINCREMENT, run_id TEXT, test_id TEXT, trial INTEGER, outcome TEXT,
               success INTEGER, score REAL, latency_ms INTEGER, cold INTEGER, input_tokens INTEGER,
               output_tokens INTEGER, retries INTEGER, detail TEXT, created_at TEXT);
             CREATE INDEX IF NOT EXISTS results_run ON results(run_id);
             CREATE TABLE IF NOT EXISTS builtin_datasets (file TEXT PRIMARY KEY, text_sha TEXT);",
        )
        .expect("create tables");
        conn.execute_batch(
            "CREATE TABLE IF NOT EXISTS model_prefs (
               provider TEXT, model TEXT, enabled INTEGER NOT NULL DEFAULT 1, custom INTEGER NOT NULL DEFAULT 0,
               PRIMARY KEY (provider, model));
             CREATE TABLE IF NOT EXISTS templates (
               id TEXT PRIMARY KEY, provider TEXT, name TEXT, params TEXT, models TEXT, created_at TEXT);
             CREATE TABLE IF NOT EXISTS provider_headers (
               provider TEXT, name TEXT, value TEXT, PRIMARY KEY (provider, name));
             CREATE TABLE IF NOT EXISTS evaluations (id TEXT PRIMARY KEY, name TEXT);",
        )
        .expect("create tables");
        let _ = conn.execute("ALTER TABLE templates ADD COLUMN headers TEXT", []);
        // Added after the first version; fails harmlessly when the column is already there.
        let _ = conn.execute("ALTER TABLE results ADD COLUMN dropped TEXT", []);
        let _ = conn.execute("ALTER TABLE results ADD COLUMN request_id TEXT", []);
        let _ = conn.execute("ALTER TABLE runs ADD COLUMN heartbeat TEXT", []);
        // The web server and CLI commands can use this database at the same time. A run is only called
        // interrupted when the process that owned it has stopped reporting in.
        let stale = (chrono::Utc::now() - chrono::Duration::seconds(60)).to_rfc3339_opts(chrono::SecondsFormat::Millis, true);
        let _ = conn.execute(
            "UPDATE runs SET status = 'interrupted' WHERE status IN ('queued', 'running') AND (heartbeat IS NULL OR heartbeat < ?1)",
            [stale],
        );
    }

    fn set_run_started(&self, id: &str, total: usize) {
        let db = self.db.lock().unwrap();
        let _ = db.execute("UPDATE runs SET status='running', total=?2, started_at=?3, heartbeat=?3 WHERE id=?1", params![id, total as i64, now()]);
    }

    /// Called every few seconds while a run is alive, so other processes can tell it has not been abandoned.
    pub fn heartbeat(&self, id: &str) {
        let db = self.db.lock().unwrap();
        let _ = db.execute("UPDATE runs SET heartbeat=?2 WHERE id=?1", params![id, now()]);
    }

    fn set_run_finished(&self, id: &str, status: &str) {
        let db = self.db.lock().unwrap();
        let _ = db.execute("UPDATE runs SET status=?2, finished_at=?3 WHERE id=?1", params![id, status, now()]);
        self.cancels.lock().unwrap().remove(id);
    }

    fn insert_result(&self, run_id: &str, r: Value) {
        let db = self.db.lock().unwrap();
        let _ = db.execute(
            "INSERT INTO results (run_id, test_id, trial, outcome, success, score, latency_ms, cold, input_tokens, output_tokens, retries, detail, created_at, dropped, request_id)
             VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13,?14,?15)",
            params![
                run_id,
                r["test_id"].as_str(),
                r["trial"].as_i64(),
                r["outcome"].as_str(),
                r["success"].as_bool(),
                r["score"].as_f64(),
                r["latency_ms"].as_i64(),
                r["cold"].as_bool(),
                r["input_tokens"].as_i64(),
                r["output_tokens"].as_i64(),
                r["retries"].as_i64(),
                r.to_string(),
                now(),
                r["dropped_params"].as_array().map(|a| a.iter().filter_map(Value::as_str).collect::<Vec<_>>().join(",")).filter(|d| !d.is_empty()),
                r["request_id"].as_str(),
            ],
        );
    }

    fn store_dataset(&self, d: &dataset::Loaded) -> String {
        let db = self.db.lock().unwrap();
        if let Ok(id) = db.query_row("SELECT id FROM datasets WHERE content_hash=?1", [&d.content_hash], |r| r.get::<_, String>(0)) {
            // Same fingerprint, so the same dataset as far as results go. What the fingerprint leaves out
            // (tags, descriptions, kinds, metadata) may still have been edited: keep the stored copy current.
            let _ = db.execute(
                "UPDATE datasets SET name=?2, version=?3, description=?4, n_tests=?5, warnings=?6, tests=?7 WHERE id=?1",
                params![id, d.name, d.version, d.description, d.tests.len() as i64, json!(d.warnings).to_string(), Value::Array(d.tests.clone()).to_string()],
            );
            return id;
        }
        let id = format!("ds_{}", &d.content_hash[..10]);
        let _ = db.execute(
            "INSERT INTO datasets VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9)",
            params![id, d.name, d.version, d.description, d.content_hash, d.tests.len() as i64,
                    json!(d.warnings).to_string(), Value::Array(d.tests.clone()).to_string(), now()],
        );
        id
    }

    /// Loads the built-in datasets that this database has not seen yet. Each file is remembered by the hash of
    /// its text, so later starts skip the parsing and validation, which takes a few seconds for the whole suite.
    fn seed_builtin_datasets(&self) {
        for (file, text) in BUILTIN_DATASETS {
            let text_sha = dataset::sha(&Value::String(text.to_string()));
            let seen: Option<String> = self
                .db
                .lock()
                .unwrap()
                .query_row("SELECT text_sha FROM builtin_datasets WHERE file=?1", [file], |r| r.get(0))
                .ok();
            if seen.as_deref() == Some(text_sha.as_str()) {
                continue;
            }
            match dataset::load(text, file) {
                Ok(d) => {
                    self.store_dataset(&d);
                    let _ = self.db.lock().unwrap().execute(
                        "INSERT INTO builtin_datasets VALUES (?1,?2) ON CONFLICT(file) DO UPDATE SET text_sha=excluded.text_sha",
                        params![file, text_sha],
                    );
                }
                Err(e) => eprintln!("built-in dataset {file} failed to load: {e:?}"),
            }
        }
    }

    /// The named key if `id` is given, otherwise the provider's first key.
    fn credential(&self, provider: &str, id: Option<&str>) -> Option<Credential> {
        let keys = self.keys.lock().unwrap();
        match id {
            Some(id) => keys.iter().find(|k| k.id == id && k.provider == provider).cloned(),
            None => keys.iter().find(|k| k.provider == provider).cloned(),
        }
    }
}

/// Keys from the environment: `OPENAI_API_KEY` is named "default", `OPENAI_API_KEY_WORK` is named "work".
/// A matching `OPENAI_BASE_URL` / `OPENAI_BASE_URL_WORK` sets that key's base URL.
fn keys_from_env() -> Vec<Credential> {
    let mut out = Vec::new();
    for (provider, _, key_var, url_var) in PROVIDERS {
        let mut found: Vec<(String, String, String)> = std::env::vars()
            .filter(|(_, v)| !v.trim().is_empty())
            .filter_map(|(k, v)| {
                if k == key_var {
                    Some(("default".to_string(), String::new(), v))
                } else {
                    k.strip_prefix(&format!("{key_var}_")).map(|suffix| (suffix.to_lowercase().replace('_', "-"), format!("_{suffix}"), v))
                }
            })
            .collect();
        found.sort();
        for (name, suffix, key) in found {
            out.push(Credential {
                id: format!("env-{provider}-{name}"),
                provider: provider.to_string(),
                name,
                key: key.trim().to_string(),
                base_url: std::env::var(format!("{url_var}{suffix}")).ok().map(|u| u.trim().to_string()).filter(|u| !u.is_empty()),
                source: "env",
            });
        }
    }
    out
}

// ------------------------------------------------------------------------------ providers

fn key_json(k: &Credential) -> Value {
    json!({
        "id": k.id, "name": k.name, "source": k.source, "base_url": k.base_url,
        // Only the last four characters ever leave the backend.
        "hint": format!("…{}", k.key.chars().rev().take(4).collect::<Vec<_>>().into_iter().rev().collect::<String>()),
    })
}

/// The custom headers saved for a provider, as typed, in name order.
fn stored_headers(db: &Connection, provider: &str) -> Vec<(String, String)> {
    let Ok(mut st) = db.prepare("SELECT name, value FROM provider_headers WHERE provider=?1 ORDER BY lower(name)") else { return vec![] };
    let rows = st.query_map([provider], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)));
    rows.map(|r| r.flatten().collect()).unwrap_or_default()
}

/// Checks a set of headers as typed and fills in their environment references. With `sending`, a reference to a
/// variable that is not set is an error; without it the headers are only being saved.
fn checked_headers<'a>(pairs: impl IntoIterator<Item = (&'a str, &'a str)>, sending: bool) -> Result<Vec<providers::Header>, ApiError> {
    let mut out: Vec<providers::Header> = Vec::new();
    for (name, value) in pairs {
        let h = providers::header(name, value, sending).map_err(|e| fail(StatusCode::BAD_REQUEST, e))?;
        if out.iter().any(|o| o.name.eq_ignore_ascii_case(&h.name)) {
            return Err(fail(StatusCode::BAD_REQUEST, format!("Header '{}' is listed twice.", h.name)));
        }
        out.push(h);
    }
    if out.len() > 30 {
        return Err(fail(StatusCode::BAD_REQUEST, "That is more than 30 headers."));
    }
    Ok(out)
}

async fn list_providers(State(s): State<AppState>) -> Json<Value> {
    let db = s.db.lock().unwrap();
    let keys = s.keys.lock().unwrap();
    let mut out: Vec<Value> = PROVIDERS
        .iter()
        .map(|(id, label, key_var, _)| {
            let mine: Vec<Value> = keys.iter().filter(|k| k.provider == *id).map(key_json).collect();
            // `unset` names the environment variables a value refers to that this process does not have.
            let headers: Vec<Value> = stored_headers(&db, id).into_iter().map(|(n, v)| json!({ "name": n, "unset": providers::missing_env(&v), "value": v })).collect();
            json!({
                "id": id, "label": label, "env_var": key_var, "has_key": !mine.is_empty(), "keys": mine,
                "default_base_url": providers::default_base(id), "headers": headers,
            })
        })
        .collect();
    if mock_enabled() {
        out.push(json!({ "id": "mock", "label": "Mock · no API calls", "has_key": true, "mock": true, "keys": [] }));
    }
    Json(json!(out))
}

#[derive(Deserialize)]
struct HeaderBody {
    name: String,
    value: String,
}

#[derive(Deserialize)]
struct HeadersBody {
    headers: Vec<HeaderBody>,
}

/// Replaces the custom headers of a provider. They go out with every request to it: evaluation calls, judge calls
/// and key tests. Values are stored as typed; write ${NAME} to have a secret read from the environment instead.
async fn set_provider_headers(State(s): State<AppState>, Path(provider): Path<String>, Json(b): Json<HeadersBody>) -> ApiResult {
    if !PROVIDERS.iter().any(|p| p.0 == provider) {
        return Err(fail(StatusCode::NOT_FOUND, "Unknown provider."));
    }
    let checked = checked_headers(b.headers.iter().map(|h| (h.name.as_str(), h.value.as_str())), false)?;
    let db = s.db.lock().unwrap();
    let _ = db.execute("DELETE FROM provider_headers WHERE provider=?1", [&provider]);
    for h in &checked {
        db.execute("INSERT INTO provider_headers VALUES (?1,?2,?3)", params![provider, h.name, h.shown])
            .map_err(|e| fail(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
    }
    Ok(Json(json!({ "headers": checked.iter().map(|h| json!({ "name": h.name, "value": h.shown })).collect::<Vec<_>>() })))
}

#[derive(Deserialize)]
struct KeyBody {
    name: Option<String>,
    api_key: String,
    base_url: Option<String>,
}

async fn add_key(State(s): State<AppState>, Path(provider): Path<String>, Json(b): Json<KeyBody>) -> ApiResult {
    if !PROVIDERS.iter().any(|p| p.0 == provider) {
        return Err(fail(StatusCode::NOT_FOUND, "Unknown provider."));
    }
    let key = b.api_key.trim().to_string();
    if key.is_empty() {
        return Err(fail(StatusCode::BAD_REQUEST, "Enter an API key."));
    }
    let mut keys = s.keys.lock().unwrap();
    let name = match b.name.map(|n| n.trim().to_string()).filter(|n| !n.is_empty()) {
        Some(n) => n,
        None if !keys.iter().any(|k| k.provider == provider) => "default".to_string(),
        None => return Err(fail(StatusCode::BAD_REQUEST, "Give this key a name so you can tell it apart from the others.")),
    };
    if name.chars().count() > 40 {
        return Err(fail(StatusCode::BAD_REQUEST, "Keep the name under 40 characters."));
    }
    if keys.iter().any(|k| k.provider == provider && k.name.eq_ignore_ascii_case(&name)) {
        return Err(fail(StatusCode::CONFLICT, format!("This provider already has a key named '{name}'. Remove it first or pick another name.")));
    }
    let id = format!("key_{}", &uuid::Uuid::new_v4().simple().to_string()[..8]);
    keys.push(Credential {
        id: id.clone(),
        provider,
        name,
        key,
        base_url: b.base_url.map(|u| u.trim().to_string()).filter(|u| !u.is_empty()),
        source: "session",
    });
    Ok(Json(json!({ "id": id })))
}

async fn remove_key(State(s): State<AppState>, Path(id): Path<String>) -> Json<Value> {
    s.keys.lock().unwrap().retain(|k| k.id != id);
    Json(json!({ "ok": true }))
}

async fn key_models(State(s): State<AppState>, Path(id): Path<String>) -> ApiResult {
    let found = s.keys.lock().unwrap().iter().find(|k| k.id == id).cloned();
    let Some(k) = found else {
        return Err(fail(StatusCode::NOT_FOUND, "That key no longer exists. It may have been removed, or the backend restarted."));
    };
    let headers = {
        let db = s.db.lock().unwrap();
        checked_headers(stored_headers(&db, &k.provider).iter().map(|(n, v)| (n.as_str(), v.as_str())), true)?
    };
    match providers::list_models(&s.http, &k.provider, &k.key, k.base_url.as_deref(), &headers).await {
        Ok(models) => Ok(Json(json!({ "models": models }))),
        Err(e) => Err(fail(StatusCode::BAD_GATEWAY, format!("The provider did not return its model list: {e}"))),
    }
}


// --------------------------------------------------------------------- catalog and templates

/// The catalog merged with what this installation has switched on or added.
async fn get_catalog(State(s): State<AppState>) -> Json<Value> {
    let db = s.db.lock().unwrap();
    let mut prefs: HashMap<(String, String), (bool, bool)> = HashMap::new();
    if let Ok(mut st) = db.prepare("SELECT provider, model, enabled, custom FROM model_prefs") {
        if let Ok(rows) = st.query_map([], |r| Ok(((r.get::<_, String>(0)?, r.get::<_, String>(1)?), (r.get::<_, bool>(2)?, r.get::<_, bool>(3)?)))) {
            prefs = rows.flatten().collect();
        };
    }
    let mut providers = Map::new();
    for (pid, p) in catalog()["providers"].as_object().unwrap() {
        let mut models: Vec<Value> = p["models"]
            .as_array()
            .unwrap()
            .iter()
            .map(|m| {
                let mut m = m.clone();
                let on = prefs.get(&(pid.clone(), m["id"].as_str().unwrap_or("").to_string())).map_or(true, |p| p.0);
                m["enabled"] = json!(on);
                m["custom"] = json!(false);
                m
            })
            .collect();
        let mut custom: Vec<&(String, String)> = prefs.iter().filter(|(k, v)| &k.0 == pid && v.1).map(|(k, _)| k).collect();
        custom.sort();
        for key in custom {
            models.push(json!({
                "id": key.1, "name": key.1, "blurb": "Added by you", "efforts": [], "default_effort": null, "temperature": "unknown",
                "notes": ["Not in the catalog, so nothing is known about what it accepts."], "enabled": prefs[key].0, "custom": true,
            }));
        }
        providers.insert(pid.clone(), json!({ "effort_path": p["effort_path"], "caveats": p["caveats"], "models": models }));
    }
    Json(json!({ "checked": catalog()["checked"], "providers": providers }))
}

#[derive(Deserialize)]
struct EnableBody {
    enabled: bool,
}

async fn set_model_enabled(State(s): State<AppState>, Path((provider, model)): Path<(String, String)>, Json(b): Json<EnableBody>) -> ApiResult {
    let db = s.db.lock().unwrap();
    db.execute(
        "INSERT INTO model_prefs (provider, model, enabled, custom) VALUES (?1, ?2, ?3, 0)
         ON CONFLICT (provider, model) DO UPDATE SET enabled = excluded.enabled",
        params![provider, model, b.enabled],
    )
    .map_err(|e| fail(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
    Ok(Json(json!({ "ok": true })))
}

#[derive(Deserialize)]
struct CustomModelBody {
    id: String,
}

async fn add_custom_model(State(s): State<AppState>, Path(provider): Path<String>, Json(b): Json<CustomModelBody>) -> ApiResult {
    let id = b.id.trim().to_string();
    if !PROVIDERS.iter().any(|p| p.0 == provider) {
        return Err(fail(StatusCode::NOT_FOUND, "Unknown provider."));
    }
    if id.is_empty() || id.contains(char::is_whitespace) {
        return Err(fail(StatusCode::BAD_REQUEST, "Enter a model id without spaces."));
    }
    if catalog_model(&provider, &id).is_some() {
        return Err(fail(StatusCode::CONFLICT, format!("{id} is already in the catalog.")));
    }
    let db = s.db.lock().unwrap();
    db.execute(
        "INSERT INTO model_prefs (provider, model, enabled, custom) VALUES (?1, ?2, 1, 1)
         ON CONFLICT (provider, model) DO UPDATE SET enabled = 1, custom = 1",
        params![provider, id],
    )
    .map_err(|e| fail(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
    Ok(Json(json!({ "ok": true })))
}

async fn remove_custom_model(State(s): State<AppState>, Path((provider, model)): Path<(String, String)>) -> Json<Value> {
    let db = s.db.lock().unwrap();
    let _ = db.execute("DELETE FROM model_prefs WHERE provider=?1 AND model=?2 AND custom=1", params![provider, model]);
    Json(json!({ "ok": true }))
}

fn template_row(r: &rusqlite::Row) -> rusqlite::Result<Value> {
    Ok(json!({
        "id": r.get::<_, String>(0)?, "provider": r.get::<_, String>(1)?, "name": r.get::<_, String>(2)?,
        "params": parse(r.get(3)?), "models": parse(r.get(4)?), "created_at": r.get::<_, String>(5)?,
        "headers": r.get::<_, Option<String>>(6)?.map(parse).filter(Value::is_object).unwrap_or(json!({})),
    }))
}

async fn list_templates(State(s): State<AppState>) -> Json<Value> {
    let db = s.db.lock().unwrap();
    let mut st = db.prepare("SELECT id, provider, name, params, models, created_at, headers FROM templates ORDER BY provider, name").unwrap();
    let rows: Vec<Value> = st.query_map([], template_row).unwrap().flatten().collect();
    Json(json!(rows))
}

/// A request template: provider-native parameters that several models can share.
#[derive(Deserialize)]
struct TemplateBody {
    provider: String,
    name: String,
    params: Value,
    /// Models it is offered for. Empty means every model of the provider.
    #[serde(default)]
    models: Vec<String>,
    /// HTTP headers this template adds to every request, by name. They replace the provider's headers of the same name.
    #[serde(default)]
    headers: Map<String, Value>,
}

fn template_headers(b: &TemplateBody) -> Result<String, ApiError> {
    let pairs: Vec<(&str, &str)> = b.headers.iter().map(|(n, v)| (n.as_str(), v.as_str().unwrap_or(""))).collect();
    let checked = checked_headers(pairs, false)?;
    Ok(providers::headers_shown(&checked).unwrap_or(json!({})).to_string())
}

fn check_template(db: &Connection, b: &TemplateBody, own_id: Option<&str>) -> Result<String, ApiError> {
    let name = b.name.trim().to_string();
    if catalog()["providers"].get(&b.provider).is_none() {
        return Err(fail(StatusCode::BAD_REQUEST, "Unknown provider."));
    }
    if name.is_empty() || name.chars().count() > 40 {
        return Err(fail(StatusCode::BAD_REQUEST, "Give the template a name of up to 40 characters."));
    }
    if !b.params.is_object() {
        return Err(fail(StatusCode::BAD_REQUEST, "Parameters must be a JSON object."));
    }
    let clash: Option<String> = db
        .query_row("SELECT id FROM templates WHERE provider=?1 AND lower(name)=lower(?2)", params![b.provider, name], |r| r.get(0))
        .ok();
    if clash.is_some() && clash.as_deref() != own_id {
        return Err(fail(StatusCode::CONFLICT, format!("This provider already has a template named '{name}'.")));
    }
    Ok(name)
}

async fn add_template(State(s): State<AppState>, Json(b): Json<TemplateBody>) -> ApiResult {
    let db = s.db.lock().unwrap();
    let name = check_template(&db, &b, None)?;
    let headers = template_headers(&b)?;
    let id = format!("tpl_{}", &uuid::Uuid::new_v4().simple().to_string()[..8]);
    db.execute(
        "INSERT INTO templates (id, provider, name, params, models, created_at, headers) VALUES (?1,?2,?3,?4,?5,?6,?7)",
        params![id, b.provider, name, b.params.to_string(), json!(b.models).to_string(), now(), headers],
    )
    .map_err(|e| fail(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
    Ok(Json(json!({ "id": id })))
}

async fn update_template(State(s): State<AppState>, Path(id): Path<String>, Json(b): Json<TemplateBody>) -> ApiResult {
    let db = s.db.lock().unwrap();
    let name = check_template(&db, &b, Some(&id))?;
    let headers = template_headers(&b)?;
    let n = db
        .execute(
            "UPDATE templates SET provider=?2, name=?3, params=?4, models=?5, headers=?6 WHERE id=?1",
            params![id, b.provider, name, b.params.to_string(), json!(b.models).to_string(), headers],
        )
        .map_err(|e| fail(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
    if n == 0 {
        return Err(fail(StatusCode::NOT_FOUND, "Template not found."));
    }
    Ok(Json(json!({ "id": id })))
}

async fn remove_template(State(s): State<AppState>, Path(id): Path<String>) -> Json<Value> {
    let db = s.db.lock().unwrap();
    let _ = db.execute("DELETE FROM templates WHERE id=?1", [&id]);
    Json(json!({ "ok": true }))
}

// ------------------------------------------------------------------------------- datasets

fn dataset_row(r: &rusqlite::Row, with_tests: bool) -> rusqlite::Result<Value> {
    let mut v = json!({
        "id": r.get::<_, String>(0)?, "name": r.get::<_, String>(1)?, "version": r.get::<_, String>(2)?,
        "description": r.get::<_, String>(3)?, "content_hash": r.get::<_, String>(4)?,
        "n_tests": r.get::<_, i64>(5)?, "warnings": parse(r.get(6)?), "created_at": r.get::<_, String>(8)?,
    });
    let tests = parse(r.get(7)?);
    if with_tests {
        v["tests"] = tests;
    } else {
        let mut kinds: Map<String, Value> = Map::new();
        for t in tests.as_array().into_iter().flatten() {
            let k = t["kind"].as_str().unwrap_or("task").to_string();
            let n = kinds.get(&k).and_then(Value::as_i64).unwrap_or(0);
            kinds.insert(k, json!(n + 1));
        }
        v["kinds"] = Value::Object(kinds);
        v["tags"] = json!(tests
            .as_array()
            .into_iter()
            .flatten()
            .flat_map(|t| t["tags"].as_array().cloned().unwrap_or_default())
            .filter_map(|x| x.as_str().map(String::from))
            .collect::<std::collections::BTreeSet<String>>());
    }
    Ok(v)
}

async fn list_datasets(State(s): State<AppState>) -> Json<Value> {
    let db = s.db.lock().unwrap();
    let mut st = db.prepare("SELECT * FROM datasets ORDER BY created_at DESC").unwrap();
    let rows: Vec<Value> = st.query_map([], |r| dataset_row(r, false)).unwrap().flatten().collect();
    Json(json!(rows))
}

async fn get_dataset(State(s): State<AppState>, Path(id): Path<String>) -> ApiResult {
    let db = s.db.lock().unwrap();
    db.query_row("SELECT * FROM datasets WHERE id=?1", [&id], |r| dataset_row(r, true))
        .map(Json)
        .map_err(|_| fail(StatusCode::NOT_FOUND, "Dataset not found."))
}

#[derive(Deserialize)]
struct UploadBody {
    filename: String,
    content: String,
}

async fn upload_dataset(State(s): State<AppState>, Json(b): Json<UploadBody>) -> (StatusCode, Json<Value>) {
    match dataset::load(&b.content, &b.filename) {
        Ok(d) => {
            let id = s.store_dataset(&d);
            (StatusCode::OK, Json(json!({ "id": id, "name": d.name, "n_tests": d.tests.len(), "warnings": d.warnings })))
        }
        Err(errors) => (StatusCode::UNPROCESSABLE_ENTITY, Json(json!({ "error": "The dataset did not pass validation.", "errors": errors }))),
    }
}

// ----------------------------------------------------------------------------------- runs

#[derive(Deserialize)]
struct TargetBody {
    provider: String,
    model: String,
    /// Id of the API key to use. Omitted means the provider's first key.
    key: Option<String>,
    /// Provider-native request parameters for this model, merged into every request body.
    extra: Option<Value>,
    /// Reasoning effort, written to the provider's own field. Omitted means the model's default.
    effort: Option<String>,
    /// Id or name of a request template to apply.
    template: Option<String>,
}

struct Resolved {
    target: providers::Target,
    key_name: Option<String>,
    effort: Option<String>,
    template: Option<Value>,
    /// Sampling parameters the catalog says this model refuses at this effort.
    refused: Vec<String>,
}

fn set_path(root: &mut Value, path: &Value, value: Value) {
    let mut cur = root;
    for seg in path.as_array().into_iter().flatten().filter_map(Value::as_str) {
        if !cur.is_object() {
            *cur = json!({});
        }
        cur = &mut cur[seg];
    }
    *cur = value;
}

#[derive(Deserialize, Default)]
struct FilterBody {
    #[serde(default)]
    kinds: Vec<String>,
    #[serde(default)]
    tags: Vec<String>,
}

#[derive(Deserialize)]
struct CreateRuns {
    /// One dataset. Kept so older callers keep working; `dataset_ids` is the general form.
    dataset_id: Option<String>,
    /// One or more datasets to run together. Their tests are pooled into each run.
    #[serde(default)]
    dataset_ids: Vec<String>,
    targets: Vec<TargetBody>,
    #[serde(default)]
    settings: runner::Settings,
    #[serde(default)]
    filter: FilterBody,
    judge: Option<TargetBody>,
    /// What to call the evaluation. Without one it is shown as "Run at <when it started>".
    name: Option<String>,
}

/// Turns one requested row into what the runner needs: the key, and the request parameters composed from
/// the template, then the reasoning effort, then any row-level extras (later ones win).
fn resolve_target(s: &AppState, t: &TargetBody) -> Result<Resolved, ApiError> {
    let model = t.model.trim().to_string();
    if model.is_empty() {
        return Err(fail(StatusCode::BAD_REQUEST, "Every target needs a model."));
    }
    let known = catalog_model(&t.provider, &model);
    let effort = t.effort.clone().map(|e| e.trim().to_string()).filter(|e| !e.is_empty());
    if let (Some(e), Some(m)) = (&effort, known) {
        let allowed: Vec<&str> = m["efforts"].as_array().map(|a| a.iter().filter_map(Value::as_str).collect()).unwrap_or_default();
        if !allowed.contains(&e.as_str()) {
            return Err(fail(
                StatusCode::BAD_REQUEST,
                if allowed.is_empty() {
                    format!("{model} does not take a reasoning effort.")
                } else {
                    format!("{model} does not accept reasoning effort '{e}'. The catalog lists: {}.", allowed.join(", "))
                },
            ));
        }
    }

    let mut extra = json!({});
    let mut template = None;
    // The provider's own headers first; a template's headers replace those of the same name.
    let mut headers = {
        let db = s.db.lock().unwrap();
        checked_headers(stored_headers(&db, &t.provider).iter().map(|(n, v)| (n.as_str(), v.as_str())), true)?
    };
    if let Some(wanted) = t.template.as_deref().map(str::trim).filter(|w| !w.is_empty()) {
        let db = s.db.lock().unwrap();
        let found: Option<(String, String, Value, Value)> = db
            .query_row(
                "SELECT id, name, params, headers FROM templates WHERE provider=?1 AND (id=?2 OR lower(name)=lower(?2))",
                params![t.provider, wanted],
                |r| Ok((r.get(0)?, r.get(1)?, parse(r.get(2)?), parse(r.get::<_, Option<String>>(3)?.unwrap_or_default()))),
            )
            .ok();
        let Some((id, name, params, mine)) = found else {
            return Err(fail(StatusCode::BAD_REQUEST, format!("No template '{wanted}' exists for {}.", t.provider)));
        };
        providers::deep_merge(&mut extra, &params);
        let pairs: Vec<(&str, &str)> = mine.as_object().into_iter().flatten().map(|(n, v)| (n.as_str(), v.as_str().unwrap_or(""))).collect();
        headers = providers::merge_headers(headers, checked_headers(pairs, true)?);
        template = Some(json!({ "id": id, "name": name }));
    }
    if let Some(e) = &effort {
        set_path(&mut extra, &catalog()["providers"][&t.provider]["effort_path"], json!(e));
    }
    match &t.extra {
        None | Some(Value::Null) => {}
        Some(v) if v.is_object() => providers::deep_merge(&mut extra, v),
        Some(_) => return Err(fail(StatusCode::BAD_REQUEST, format!("Extra parameters for {model} must be a JSON object."))),
    }
    let extra = Some(extra).filter(|e| e.as_object().map_or(false, |o| !o.is_empty()));

    // What the catalog says about temperature at the effort that will actually apply.
    let effective = effort.clone().or_else(|| known.and_then(|m| m["default_effort"].as_str().map(String::from)));
    let refuses_temperature = match known.and_then(|m| m["temperature"].as_str()) {
        Some("never") => true,
        Some("effort_none") => effective.as_deref().map_or(false, |e| e != "none"),
        _ => false,
    };
    let refused = if refuses_temperature { vec!["temperature".to_string()] } else { vec![] };

    if t.provider == "mock" {
        if !mock_enabled() {
            return Err(fail(StatusCode::BAD_REQUEST, "The mock provider is switched off. Start with STROUT_MOCK=1 to use it."));
        }
        let target = providers::Target { provider: "mock".into(), model, api_key: String::new(), base_url: None, extra, headers: vec![] };
        return Ok(Resolved { target, key_name: None, effort, template, refused });
    }
    let k = s.credential(&t.provider, t.key.as_deref()).ok_or_else(|| {
        fail(
            StatusCode::BAD_REQUEST,
            match &t.key {
                Some(_) => format!("The key chosen for {model} no longer exists. Pick another one."),
                None => format!("No API key for '{}'. Add one under Providers, or set it in the environment.", t.provider),
            },
        )
    })?;
    let target = providers::Target { provider: t.provider.clone(), model, api_key: k.key, base_url: k.base_url, extra, headers };
    Ok(Resolved { target, key_name: Some(k.name), effort, template, refused })
}

async fn create_runs(State(s): State<AppState>, Json(b): Json<CreateRuns>) -> ApiResult {
    if b.targets.is_empty() {
        return Err(fail(StatusCode::BAD_REQUEST, "Add at least one provider and model."));
    }
    let mut wanted: Vec<String> = b.dataset_ids.clone();
    if let Some(one) = &b.dataset_id {
        wanted.insert(0, one.clone());
    }
    let mut seen_ids = std::collections::HashSet::new();
    wanted.retain(|id| seen_ids.insert(id.clone()));
    if wanted.is_empty() {
        return Err(fail(StatusCode::BAD_REQUEST, "Choose at least one dataset."));
    }
    // Pool the tests of every chosen dataset. Each test is addressed as <dataset name>/<test id>, so two
    // datasets can use the same test ids, and a test keeps the same address whichever datasets it runs beside.
    let mut datasets_meta: Vec<Value> = Vec::new();
    let mut all_tests: Vec<Value> = Vec::new();
    {
        let db = s.db.lock().unwrap();
        for id in &wanted {
            let (name, version, tests): (String, String, Value) = db
                .query_row("SELECT name, version, tests FROM datasets WHERE id=?1", [id], |r| Ok((r.get(0)?, r.get(1)?, parse(r.get(2)?))))
                .map_err(|_| fail(StatusCode::NOT_FOUND, format!("Dataset {id} not found.")))?;
            if datasets_meta.iter().any(|d| d["name"] == name.as_str()) {
                return Err(fail(
                    StatusCode::BAD_REQUEST,
                    format!("Two versions of '{name}' were chosen. Run them as separate evaluations and compare those."),
                ));
            }
            let list = tests.as_array().cloned().unwrap_or_default();
            datasets_meta.push(json!({ "id": id, "name": name, "version": version, "n_tests": list.len() }));
            for mut t in list {
                t["dataset"] = json!(name);
                t["uid"] = json!(format!("{name}/{}", t["id"].as_str().unwrap_or("")));
                all_tests.push(t);
            }
        }
    }
    let ds_ids = wanted.join(",");
    let ds_name = datasets_meta.iter().filter_map(|d| d["name"].as_str()).collect::<Vec<_>>().join(", ");
    let tests: Vec<Value> = all_tests
        .into_iter()
        .filter(|t| b.filter.kinds.is_empty() || b.filter.kinds.iter().any(|k| t["kind"] == k.as_str()))
        .filter(|t| {
            b.filter.tags.is_empty()
                || t["tags"].as_array().map_or(false, |tags| tags.iter().any(|x| b.filter.tags.iter().any(|f| x == f.as_str())))
        })
        .collect();
    if tests.is_empty() {
        return Err(fail(StatusCode::BAD_REQUEST, "The filters leave no tests to run."));
    }
    let (judge, judge_key) = match &b.judge {
        Some(j) if !j.model.trim().is_empty() => {
            let r = resolve_target(&s, j)?;
            (Some(r.target), r.key_name)
        }
        _ => (None, None),
    };
    let targets: Vec<Resolved> = b.targets.iter().map(|t| resolve_target(&s, t)).collect::<Result<_, _>>()?;

    let name = clean_name(b.name.as_deref())?;
    let group_id = format!("grp_{}", &uuid::Uuid::new_v4().simple().to_string()[..8]);
    if let Some(n) = &name {
        let db = s.db.lock().unwrap();
        let _ = db.execute("INSERT INTO evaluations (id, name) VALUES (?1, ?2)", params![group_id, n]);
    }
    let mut ids = Vec::new();
    for Resolved { target, key_name, effort, template, refused } in targets {
        let id = format!("run_{}", &uuid::Uuid::new_v4().simple().to_string()[..10]);
        let config = json!({
            "settings": b.settings,
            "filter": { "kinds": b.filter.kinds, "tags": b.filter.tags },
            "datasets": datasets_meta,
            "judge": judge.as_ref().map(|j| json!({ "provider": j.provider, "model": j.model, "key_name": judge_key })),
            "key_name": key_name,
            "base_url": target.base_url,
            "effort": effort,
            "template": template,
            "extra": target.extra,
            // As typed: a ${NAME} reference is recorded as the reference, never as what it stood for.
            "headers": providers::headers_shown(&target.headers),
        });
        // The run keeps its own copy of the resolved tests, so later dataset edits cannot change what it means.
        let slim: Vec<Value> = tests.clone();
        {
            let db = s.db.lock().unwrap();
            db.execute(
                "INSERT INTO runs (id, group_id, dataset_id, dataset_name, provider, model, config, tests, status, created_at, heartbeat) VALUES (?1,?2,?3,?4,?5,?6,?7,?8,'queued',?9,?9)",
                params![id, group_id, ds_ids, ds_name, target.provider, target.model, config.to_string(), Value::Array(slim).to_string(), now()],
            )
            .map_err(|e| fail(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
        }
        let cancel = Arc::new(AtomicBool::new(false));
        s.cancels.lock().unwrap().insert(id.clone(), cancel.clone());
        tokio::spawn(runner::execute(s.clone(), id.clone(), target, judge.clone(), tests.clone(), b.settings.clone(), cancel, refused));
        ids.push(id);
    }
    Ok(Json(json!({ "group_id": group_id, "name": name, "run_ids": ids })))
}

fn percentile(sorted: &[i64], p: f64) -> Option<i64> {
    if sorted.is_empty() {
        return None;
    }
    Some(sorted[((sorted.len() - 1) as f64 * p).round() as usize])
}

fn summarize(db: &Connection, run_id: &str) -> Value {
    let mut st = db
        .prepare("SELECT outcome, success, latency_ms, cold, input_tokens, output_tokens, score FROM results WHERE run_id=?1")
        .unwrap();
    let mut outcomes: Map<String, Value> = Map::new();
    let (mut done, mut success, mut tin, mut tout, mut score) = (0i64, 0i64, 0i64, 0i64, 0f64);
    let (mut warm, mut cold) = (Vec::new(), Vec::new());
    let rows = st
        .query_map([run_id], |r| {
            Ok((r.get::<_, String>(0)?, r.get::<_, bool>(1)?, r.get::<_, i64>(2)?, r.get::<_, bool>(3)?,
                r.get::<_, Option<i64>>(4)?, r.get::<_, Option<i64>>(5)?, r.get::<_, f64>(6)?))
        })
        .unwrap();
    for (outcome, ok, lat, is_cold, i, o, sc) in rows.flatten() {
        done += 1;
        success += ok as i64;
        score += sc;
        tin += i.unwrap_or(0);
        tout += o.unwrap_or(0);
        if outcome != "schema_rejected" && outcome != "api_error" {
            if is_cold { cold.push(lat) } else { warm.push(lat) }
        }
        let n = outcomes.get(&outcome).and_then(Value::as_i64).unwrap_or(0);
        outcomes.insert(outcome, json!(n + 1));
    }
    warm.sort();
    cold.sort();
    let mut dropped: std::collections::BTreeSet<String> = Default::default();
    if let Ok(mut st) = db.prepare("SELECT DISTINCT dropped FROM results WHERE run_id=?1 AND dropped IS NOT NULL") {
        if let Ok(found) = st.query_map([run_id], |r| r.get::<_, String>(0)) {
            for d in found.flatten() {
                dropped.extend(d.split(',').map(String::from));
            }
        };
    }
    let accepted = done - outcomes.get("schema_rejected").and_then(Value::as_i64).unwrap_or(0) - outcomes.get("api_error").and_then(Value::as_i64).unwrap_or(0);
    let conformant = outcomes.get("pass").and_then(Value::as_i64).unwrap_or(0)
        + outcomes.get("wrong_answer").and_then(Value::as_i64).unwrap_or(0)
        + outcomes.get("constraint_violation").and_then(Value::as_i64).unwrap_or(0);
    json!({
        "done": done, "success": success, "outcomes": outcomes,
        "success_rate": if done > 0 { Some(success as f64 / done as f64) } else { None },
        "acceptance_rate": if done > 0 { Some(accepted as f64 / done as f64) } else { None },
        "conformance_rate": if accepted > 0 { Some(conformant as f64 / accepted as f64) } else { None },
        "mean_score": if done > 0 { Some(score / done as f64) } else { None },
        "latency_warm_p50": percentile(&warm, 0.5), "latency_warm_p95": percentile(&warm, 0.95),
        "latency_cold_p50": percentile(&cold, 0.5),
        "input_tokens": tin, "output_tokens": tout,
        "dropped_params": dropped,
    })
}

/// The name someone gave an evaluation, if they did.
fn evaluation_name(db: &Connection, group: &str) -> Option<String> {
    db.query_row("SELECT name FROM evaluations WHERE id=?1", [group], |r| r.get::<_, Option<String>>(0)).ok().flatten()
}

/// What an evaluation is called when nobody named it: when it was started, in local time.
pub fn default_evaluation_name(created_at: &str) -> String {
    match chrono::DateTime::parse_from_rfc3339(created_at) {
        Ok(t) => format!("Run at {}", t.with_timezone(&chrono::Local).format("%Y-%m-%d %H:%M")),
        Err(_) => "Run".to_string(),
    }
}

fn clean_name(name: Option<&str>) -> Result<Option<String>, ApiError> {
    let name = name.map(str::trim).filter(|n| !n.is_empty());
    if name.is_some_and(|n| n.chars().count() > 80) {
        return Err(fail(StatusCode::BAD_REQUEST, "Keep the name to 80 characters."));
    }
    Ok(name.map(String::from))
}

#[derive(Deserialize)]
struct RenameBody {
    /// Empty or missing goes back to the default name.
    name: Option<String>,
}

/// Names an evaluation, or with an empty name goes back to "Run at <when it started>".
async fn rename_evaluation(State(s): State<AppState>, Path(id): Path<String>, Json(b): Json<RenameBody>) -> ApiResult {
    let name = clean_name(b.name.as_deref())?;
    let db = s.db.lock().unwrap();
    let known: i64 = db.query_row("SELECT count(*) FROM runs WHERE group_id=?1", [&id], |r| r.get(0)).unwrap_or(0);
    if known == 0 {
        return Err(fail(StatusCode::NOT_FOUND, "No evaluation with that id."));
    }
    db.execute("INSERT INTO evaluations (id, name) VALUES (?1, ?2) ON CONFLICT(id) DO UPDATE SET name=excluded.name", params![id, name])
        .map_err(|e| fail(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
    Ok(Json(json!({ "id": id, "name": name })))
}

fn run_row(db: &Connection, r: &rusqlite::Row) -> rusqlite::Result<Value> {
    let id: String = r.get("id")?;
    let group: String = r.get("group_id")?;
    Ok(json!({
        "id": id, "evaluation_name": evaluation_name(db, &group),
        "group_id": group, "dataset_id": r.get::<_, String>("dataset_id")?,
        "dataset_name": r.get::<_, String>("dataset_name")?, "provider": r.get::<_, String>("provider")?,
        "model": r.get::<_, String>("model")?, "config": parse(r.get("config")?), "status": r.get::<_, String>("status")?,
        "total": r.get::<_, i64>("total")?, "created_at": r.get::<_, String>("created_at")?,
        "started_at": r.get::<_, Option<String>>("started_at")?, "finished_at": r.get::<_, Option<String>>("finished_at")?,
        "summary": summarize(db, &id),
    }))
}

async fn list_runs(State(s): State<AppState>) -> Json<Value> {
    let db = s.db.lock().unwrap();
    let mut st = db.prepare("SELECT * FROM runs ORDER BY created_at DESC LIMIT 200").unwrap();
    let rows: Vec<Value> = st.query_map([], |r| run_row(&db, r)).unwrap().flatten().collect();
    Json(json!(rows))
}

async fn get_run(State(s): State<AppState>, Path(id): Path<String>) -> ApiResult {
    let db = s.db.lock().unwrap();
    let mut run = db
        .query_row("SELECT * FROM runs WHERE id=?1", [&id], |r| run_row(&db, r))
        .map_err(|_| fail(StatusCode::NOT_FOUND, "Run not found."))?;
    let tests: Value = db.query_row("SELECT tests FROM runs WHERE id=?1", [&id], |r| Ok(parse(r.get(0)?))).unwrap_or(Value::Null);
    run["tests"] = json!(tests
        .as_array()
        .into_iter()
        .flatten()
        .map(|t| json!({ "id": t.get("uid").unwrap_or(&t["id"]), "dataset": t.get("dataset"), "family": t["family"], "variant": t["variant"], "kind": t["kind"],
                         "tags": t.get("tags").cloned().unwrap_or(json!([])), "probe": t.get("probe"),
                         "gen_hash": t["gen_hash"], "grade_hash": t["grade_hash"] }))
        .collect::<Vec<_>>());
    let mut st = db
        .prepare("SELECT id, test_id, trial, outcome, success, score, latency_ms, cold, input_tokens, output_tokens, retries FROM results WHERE run_id=?1 ORDER BY test_id, trial")
        .unwrap();
    let results: Vec<Value> = st
        .query_map([&id], |r| {
            Ok(json!({
                "id": r.get::<_, i64>(0)?, "test_id": r.get::<_, String>(1)?, "trial": r.get::<_, i64>(2)?,
                "outcome": r.get::<_, String>(3)?, "success": r.get::<_, bool>(4)?, "score": r.get::<_, f64>(5)?,
                "latency_ms": r.get::<_, i64>(6)?, "cold": r.get::<_, bool>(7)?,
                "input_tokens": r.get::<_, Option<i64>>(8)?, "output_tokens": r.get::<_, Option<i64>>(9)?,
                "retries": r.get::<_, i64>(10)?,
            }))
        })
        .unwrap()
        .flatten()
        .collect();
    run["results"] = json!(results);
    Ok(Json(run))
}

async fn get_result(State(s): State<AppState>, Path(id): Path<i64>) -> ApiResult {
    let db = s.db.lock().unwrap();
    let (run_id, detail): (String, Value) = db
        .query_row("SELECT run_id, detail FROM results WHERE id=?1", [id], |r| Ok((r.get(0)?, parse(r.get(1)?))))
        .map_err(|_| fail(StatusCode::NOT_FOUND, "Result not found."))?;
    let tests: Value = db.query_row("SELECT tests FROM runs WHERE id=?1", [&run_id], |r| Ok(parse(r.get(0)?))).unwrap_or(Value::Null);
    let test = tests.as_array().into_iter().flatten().find(|t| t.get("uid").unwrap_or(&t["id"]) == &detail["test_id"]).cloned();
    Ok(Json(json!({ "id": id, "run_id": run_id, "result": detail, "test": test })))
}

async fn cancel_run(State(s): State<AppState>, Path(id): Path<String>) -> Json<Value> {
    if let Some(c) = s.cancels.lock().unwrap().get(&id) {
        c.store(true, Ordering::Relaxed);
    }
    Json(json!({ "ok": true }))
}

async fn delete_run(State(s): State<AppState>, Path(id): Path<String>) -> Json<Value> {
    if let Some(c) = s.cancels.lock().unwrap().get(&id) {
        c.store(true, Ordering::Relaxed);
    }
    let db = s.db.lock().unwrap();
    let _ = db.execute("DELETE FROM results WHERE run_id=?1", [&id]);
    let _ = db.execute("DELETE FROM runs WHERE id=?1", [&id]);
    Json(json!({ "ok": true }))
}

/// The provider's request id of every call in an evaluation or in chosen runs, with the ids of calls that were
/// retried: what to hand to OpenAI or Anthropic when a request needs looking into.
/// `?group=` or `?runs=a,b` picks the runs. `?failed=1` keeps trials that did not succeed, `?outcome=a,b` keeps
/// those outcomes, `?test=text` keeps tests whose id contains the text.
async fn request_ids(State(s): State<AppState>, Query(q): Query<HashMap<String, String>>) -> ApiResult {
    let db = s.db.lock().unwrap();
    let mut ids: Vec<String> = q.get("runs").map(|r| r.split(',').filter(|x| !x.is_empty()).map(String::from).collect()).unwrap_or_default();
    if let Some(g) = q.get("group") {
        let mut st = db.prepare("SELECT id FROM runs WHERE group_id=?1 ORDER BY rowid").unwrap();
        ids = st.query_map([g], |r| r.get::<_, String>(0)).unwrap().flatten().collect();
    }
    if ids.is_empty() {
        return Err(fail(StatusCode::NOT_FOUND, "No runs found for this evaluation."));
    }
    let wanted: Vec<&str> = q.get("outcome").map(|o| o.split(',').filter(|x| !x.is_empty()).collect()).unwrap_or_default();
    let failed_only = q.get("failed").is_some_and(|f| f != "0" && f != "false");
    let needle = q.get("test").map(|t| t.to_lowercase());
    let mut out = Vec::new();
    for id in &ids {
        let run = db
            .query_row("SELECT * FROM runs WHERE id=?1", [id], |r| run_row(&db, r))
            .map_err(|_| fail(StatusCode::NOT_FOUND, format!("Run {id} not found.")))?;
        // Only the small fields are pulled out of the stored detail, which also holds the whole request and response.
        let mut st = db
            .prepare(
                "SELECT id, test_id, trial, outcome, success, latency_ms, request_id, created_at,
                        json_extract(detail, '$.http_status'), json_extract(detail, '$.client_request_id'),
                        json_extract(detail, '$.earlier_attempts'), json_extract(detail, '$.error')
                 FROM results WHERE run_id=?1 ORDER BY test_id, trial",
            )
            .map_err(|e| fail(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
        let rows = st
            .query_map([id], |r| {
                Ok(json!({
                    "result_id": r.get::<_, i64>(0)?, "test_id": r.get::<_, String>(1)?, "trial": r.get::<_, i64>(2)?,
                    "outcome": r.get::<_, String>(3)?, "success": r.get::<_, bool>(4)?, "latency_ms": r.get::<_, i64>(5)?,
                    "request_id": r.get::<_, Option<String>>(6)?, "finished_at": r.get::<_, Option<String>>(7)?,
                    "http_status": r.get::<_, Option<i64>>(8)?, "client_request_id": r.get::<_, Option<String>>(9)?,
                    "earlier_attempts": r.get::<_, Option<String>>(10)?.map(parse).filter(Value::is_array).unwrap_or(json!([])),
                    "error": r.get::<_, Option<String>>(11)?,
                    "run_id": id, "provider": run["provider"], "model": run["model"],
                    "effort": run["config"]["effort"], "template": run["config"]["template"]["name"], "key": run["config"]["key_name"],
                }))
            })
            .map_err(|e| fail(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
        out.extend(rows.flatten().filter(|r| {
            (!failed_only || r["success"] == false)
                && (wanted.is_empty() || wanted.contains(&r["outcome"].as_str().unwrap_or("")))
                && needle.as_ref().is_none_or(|n| r["test_id"].as_str().unwrap_or("").to_lowercase().contains(n))
        }));
    }
    Ok(Json(json!(out)))
}

/// One row per test, one cell per run, with every trial in the cell.
/// `?group=<id>` selects the runs that were started together; `?runs=a,b` picks any runs.
async fn compare(State(s): State<AppState>, Query(q): Query<HashMap<String, String>>) -> ApiResult {
    let (runs, rows) = load_comparison(&s, &q)?;
    Ok(Json(json!({ "evaluation": evaluation_of(&runs), "runs": runs, "rows": rows })))
}

/// The evaluation a set of runs belongs to, when they all belong to the same one.
fn evaluation_of(runs: &[Value]) -> Value {
    let first = &runs[0];
    if runs.iter().any(|r| r["group_id"] != first["group_id"]) {
        return Value::Null;
    }
    let started = runs.iter().filter_map(|r| r["created_at"].as_str()).min().unwrap_or("");
    json!({ "id": first["group_id"], "name": first["evaluation_name"], "default_name": default_evaluation_name(started), "created_at": started })
}

/// The comparison of the same runs, worked out: coverage, scorecard, head to head, curves over the run, breakdowns
/// and limit ladders. `?basis=all|answered|passed` picks the tests that count; the default compares like for like
/// whenever the runs did not all answer the same tests. See overview.rs.
async fn overview(State(s): State<AppState>, Query(q): Query<HashMap<String, String>>) -> ApiResult {
    let (runs, rows) = load_comparison(&s, &q)?;
    let mut o = overview::build(&runs, &rows, q.get("basis").map_or("auto", String::as_str));
    o["evaluation"] = evaluation_of(&runs);
    Ok(Json(o))
}

fn load_comparison(s: &AppState, q: &HashMap<String, String>) -> Result<(Vec<Value>, Vec<Value>), ApiError> {
    let db = s.db.lock().unwrap();
    let mut ids: Vec<String> = q.get("runs").map(|r| r.split(',').filter(|x| !x.is_empty()).map(String::from).collect()).unwrap_or_default();
    if let Some(g) = q.get("group") {
        let mut st = db.prepare("SELECT id FROM runs WHERE group_id=?1 ORDER BY rowid").unwrap();
        ids = st.query_map([g], |r| r.get::<_, String>(0)).unwrap().flatten().collect();
    }
    if ids.is_empty() {
        return Err(fail(StatusCode::NOT_FOUND, "No runs found for this evaluation."));
    }
    let mut runs = Vec::new();
    let mut rows: Map<String, Value> = Map::new();
    for id in &ids {
        let run = db
            .query_row("SELECT * FROM runs WHERE id=?1", [id], |r| run_row(&db, r))
            .map_err(|_| fail(StatusCode::NOT_FOUND, format!("Run {id} not found.")))?;
        let tests: Value = db.query_row("SELECT tests FROM runs WHERE id=?1", [id], |r| Ok(parse(r.get(0)?))).unwrap_or(Value::Null);
        for t in tests.as_array().into_iter().flatten() {
            // Runs made before datasets could be pooled have no uid; their plain id still lines them up with each other.
            let tid = t.get("uid").unwrap_or(&t["id"]).as_str().unwrap_or("").to_string();
            let row = rows.entry(tid.clone()).or_insert_with(|| {
                json!({ "test_id": tid, "local_id": t["id"], "dataset": t.get("dataset").unwrap_or(&run["dataset_name"]),
                        "family": t["family"], "variant": t["variant"], "kind": t["kind"],
                        "probe": t.get("probe"), "tags": t.get("tags").cloned().unwrap_or(json!([])),
                        "expected_outcome": t.pointer("/grading/expected_outcome").cloned().unwrap_or(json!("pass")),
                        "cells": {}, "planned": {}, "hashes": {} })
            });
            // How many trials this run gives the test, so a cell can show the ones still to come.
            let cap = run.pointer("/config/settings/trials").and_then(Value::as_u64).unwrap_or(1).max(1);
            row["planned"][id] = json!(t.get("trials").and_then(Value::as_u64).map_or(cap, |x| x.min(cap)));
            row["hashes"][id] = json!(format!("{}:{}", t["gen_hash"].as_str().unwrap_or(""), t["grade_hash"].as_str().unwrap_or("")));
        }
        let mut st = db
            .prepare("SELECT id, test_id, trial, outcome, success, latency_ms, cold, input_tokens, output_tokens, created_at, request_id FROM results WHERE run_id=?1 ORDER BY trial")
            .unwrap();
        let res: Vec<_> = st
            .query_map([id], |r| {
                Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?, r.get::<_, i64>(2)?, r.get::<_, String>(3)?,
                    r.get::<_, bool>(4)?, r.get::<_, i64>(5)?, r.get::<_, bool>(6)?,
                    r.get::<_, Option<i64>>(7)?, r.get::<_, Option<i64>>(8)?, r.get::<_, Option<String>>(9)?, r.get::<_, Option<String>>(10)?))
            })
            .unwrap()
            .flatten()
            .collect();
        // When each call finished, in milliseconds since the run started: the time axis of the overview charts.
        let millis = |t: &str| chrono::DateTime::parse_from_rfc3339(t).ok().map(|d| d.timestamp_millis());
        let origin = run["started_at"].as_str().and_then(millis).or_else(|| res.iter().filter_map(|r| r.9.as_deref().and_then(millis)).min());
        for (rid, tid, trial, outcome, ok, lat, cold, tin, tout, created, request_id) in res {
            let at = created.as_deref().and_then(millis).zip(origin).map(|(c, o)| (c - o).max(0));
            if let Some(row) = rows.get_mut(&tid) {
                let cell = &mut row["cells"][id];
                if cell.is_null() {
                    *cell = json!({ "n": 0, "success": 0, "outcomes": {}, "trials": [] });
                }
                cell["n"] = json!(cell["n"].as_i64().unwrap_or(0) + 1);
                cell["success"] = json!(cell["success"].as_i64().unwrap_or(0) + ok as i64);
                let n = cell["outcomes"][&outcome].as_i64().unwrap_or(0);
                cell["outcomes"][&outcome] = json!(n + 1);
                cell["trials"].as_array_mut().unwrap().push(
                    json!({ "id": rid, "trial": trial, "outcome": outcome, "success": ok, "latency_ms": lat, "cold": cold,
                            "in": tin, "out": tout, "at": at, "request_id": request_id }),
                );
            }
        }
        runs.push(run);
    }
    let mut list: Vec<Value> = rows.into_iter().map(|(_, v)| v).collect();
    for row in list.iter_mut() {
        let hashes: std::collections::HashSet<String> =
            row["hashes"].as_object().into_iter().flatten().filter_map(|(_, h)| h.as_str().map(String::from)).collect();
        row["comparable"] = json!(hashes.len() <= 1 && row["hashes"].as_object().map_or(0, |h| h.len()) == ids.len());
        row.as_object_mut().unwrap().remove("hashes");
        // Whether the test belongs to a like-for-like comparison of these runs.
        row["answered_by_all"] = json!(overview::in_basis(row, &ids, "answered"));
        row["passed_by_all"] = json!(overview::in_basis(row, &ids, "passed"));
    }
    list.sort_by(|a, b| (a["dataset"].as_str(), a["local_id"].as_str()).cmp(&(b["dataset"].as_str(), b["local_id"].as_str())));
    Ok((runs, list))
}

/// --db, then $STROUT_DB, then one file in the home directory so the server and the CLI agree from any folder.
fn db_path(flag: Option<String>) -> String {
    if let Some(p) = flag.or_else(|| std::env::var("STROUT_DB").ok()).filter(|p| !p.trim().is_empty()) {
        return p;
    }
    let home = std::env::var("HOME").or_else(|_| std::env::var("USERPROFILE")).unwrap_or_else(|_| ".".into());
    let dir = std::path::Path::new(&home).join(".strout-eval");
    let file = dir.join("strout-eval.sqlite");
    let _ = std::fs::create_dir_all(&dir);
    // Earlier versions kept the database next to where the server was started. Carry it over once.
    let old = std::path::Path::new("strout-eval.sqlite");
    if !file.exists() && old.exists() && std::fs::copy(old, &file).is_ok() {
        eprintln!("Copied the existing database from ./strout-eval.sqlite to {}.", file.display());
    }
    file.to_string_lossy().into_owned()
}

fn open_state(path: &str) -> AppState {
    let conn = Connection::open(path).unwrap_or_else(|e| {
        eprintln!("error: cannot open the database at {path}: {e}");
        std::process::exit(1)
    });
    let _ = conn.busy_timeout(std::time::Duration::from_secs(10));
    AppState::init(&conn);
    let state = AppState {
        db: Arc::new(Mutex::new(conn)),
        http: reqwest::Client::new(),
        keys: Arc::new(Mutex::new(keys_from_env())),
        cancels: Arc::new(Mutex::new(HashMap::new())),
    };
    state.seed_builtin_datasets();
    state
}

async fn serve(state: AppState, addr: Option<String>, db: &str) {
    let api = Router::new()
        .route("/health", get(|| async { Json(json!({ "ok": true })) }))
        .route("/providers", get(list_providers))
        .route("/providers/:id/keys", post(add_key))
        .route("/providers/:id/headers", put(set_provider_headers))
        .route("/keys/:id", delete(remove_key))
        .route("/keys/:id/models", get(key_models))
        .route("/catalog", get(get_catalog))
        .route("/catalog/:provider/models", post(add_custom_model))
        .route("/catalog/:provider/models/:model", put(set_model_enabled).delete(remove_custom_model))
        .route("/templates", get(list_templates).post(add_template))
        .route("/templates/:id", put(update_template).delete(remove_template))
        .route("/datasets", get(list_datasets).post(upload_dataset))
        .route("/datasets/:id", get(get_dataset))
        .route("/runs", get(list_runs).post(create_runs))
        .route("/runs/:id", get(get_run).delete(delete_run))
        .route("/runs/:id/cancel", post(cancel_run))
        .route("/results/:id", get(get_result))
        .route("/compare", get(compare))
        .route("/overview", get(overview))
        .route("/requests", get(request_ids))
        .route("/evaluations/:id", put(rename_evaluation))
        .with_state(state);

    // The built UI lives next to the source it was compiled from, so `serve` works from any folder.
    let dist = std::env::var("STROUT_FRONTEND").unwrap_or_else(|_| concat!(env!("CARGO_MANIFEST_DIR"), "/../frontend/dist").into());
    if !std::path::Path::new(&dist).join("index.html").exists() {
        eprintln!("The web UI has not been built yet ({dist}). Run `npm install && npm run build` in frontend/. The API still works.");
    }
    let spa = tower_http::services::ServeDir::new(&dist)
        .fallback(tower_http::services::ServeFile::new(format!("{dist}/index.html")));
    let app = Router::new()
        .nest("/api", api)
        .fallback_service(spa)
        .layer(axum::extract::DefaultBodyLimit::max(32 * 1024 * 1024));

    let addr = addr.or_else(|| std::env::var("STROUT_ADDR").ok()).unwrap_or_else(|| "127.0.0.1:8787".into());
    let listener = match tokio::net::TcpListener::bind(&addr).await {
        Ok(l) => l,
        Err(e) => {
            eprintln!("error: cannot listen on {addr}: {e}. Is another strout-eval already running? Pass --addr to use a different port.");
            std::process::exit(1)
        }
    };
    println!("strout-eval listening on http://{addr}  (database: {db})");
    axum::serve(listener, app).await.expect("server");
}

#[tokio::main]
async fn main() {
    use clap::Parser;
    let args = cli::Cli::parse();
    let path = db_path(args.db.clone());
    let state = open_state(&path);
    match args.cmd {
        None => serve(state, None, &path).await,
        Some(cli::Cmd::Serve { addr }) => serve(state, addr, &path).await,
        Some(cmd) => {
            // Let `strout-eval ... | head` end quietly instead of panicking on a closed pipe.
            #[cfg(unix)]
            unsafe {
                libc::signal(libc::SIGPIPE, libc::SIG_DFL);
            }
            let code = cli::run(state, cmd, args.json).await;
            std::process::exit(code)
        }
    }
}
