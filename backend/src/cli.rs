//! Command-line interface. Every command calls the same functions the HTTP API uses, on the same
//! database, so the CLI and the web UI always see and produce the same things.

use super::*;
use clap::{Args, Parser, Subcommand};

#[derive(Parser)]
#[command(
    name = "strout-eval",
    version,
    about = "Evaluate how model APIs handle structured outputs.",
    long_about = "Evaluate how model APIs handle structured outputs.\n\n\
        With no command, starts the web UI. The other commands do the same work from the shell and share the UI's database.\n\
        Add --json to any command for machine-readable output on stdout; progress and errors go to stderr.\n\
        API keys are read from the environment: OPENAI_API_KEY, ANTHROPIC_API_KEY, and OPENAI_API_KEY_<NAME> for extra named keys.",
    after_help = "Typical agent flow:\n  \
        strout-eval models --json                                  # what can be run\n  \
        strout-eval run -d strout-example -m openai/gpt-6-luna:low,high -m anthropic/claude-haiku-5-5 --json\n  \
        strout-eval show <evaluation id> --json                    # runs, per-test results, failures\n  \
        strout-eval result <result id> --part output --json        # one trial in detail"
)]
pub struct Cli {
    /// Print JSON on stdout instead of tables.
    #[arg(long, global = true)]
    pub json: bool,
    /// Database file. Default: $STROUT_DB, else ~/.strout-eval/strout-eval.sqlite.
    #[arg(long, global = true, value_name = "FILE")]
    pub db: Option<String>,
    #[command(subcommand)]
    pub cmd: Option<Cmd>,
}

#[derive(Subcommand)]
pub enum Cmd {
    /// Start the web UI and HTTP API (the default).
    Serve {
        /// Address to listen on. Default: $STROUT_ADDR, else 127.0.0.1:8787.
        #[arg(long)]
        addr: Option<String>,
    },
    /// Show which API keys were found in the environment.
    Providers,
    /// Show the model catalog, or switch models on and off.
    Models {
        /// Only this provider: openai or anthropic.
        #[arg(long, short)]
        provider: Option<String>,
        #[command(subcommand)]
        cmd: Option<ModelsCmd>,
    },
    /// List, add or remove request templates.
    Templates {
        #[command(subcommand)]
        cmd: Option<TemplatesCmd>,
    },
    /// List, inspect or add datasets.
    Datasets {
        #[command(subcommand)]
        cmd: Option<DatasetsCmd>,
    },
    /// Run an evaluation and wait until it finishes.
    Run(RunArgs),
    /// List evaluations, newest first.
    Evals,
    /// Show one evaluation: its runs, per-test results and failures.
    Show {
        /// Evaluation id (grp_...) or a single run id (run_...).
        id: String,
        /// Include every trial of every test, not just the failures.
        #[arg(long)]
        full: bool,
    },
    /// Show one trial in detail.
    Result {
        /// Result id, as listed under "failures" by `show`.
        id: i64,
        /// Print only one part: verdict, output, test, request or response.
        #[arg(long, value_parser = ["verdict", "output", "test", "request", "response"])]
        part: Option<String>,
    },
    /// Delete an evaluation (grp_...) or a single run (run_...) with its results.
    Delete { id: String },
}

#[derive(Subcommand)]
pub enum ModelsCmd {
    /// Offer a model when starting evaluations.
    Enable { provider: String, model: String },
    /// Stop offering a model.
    Disable { provider: String, model: String },
    /// Add a model id that is not in the catalog.
    Add { provider: String, model: String },
}

#[derive(Subcommand)]
pub enum TemplatesCmd {
    /// Add a template: provider-native request parameters that models can share.
    Add {
        #[arg(long, short)]
        provider: String,
        #[arg(long, short)]
        name: String,
        /// JSON object merged into every request, e.g. '{"max_output_tokens": 25000}'.
        #[arg(long)]
        params: String,
        /// Offer it only for this model. Repeatable. Default: every model of the provider.
        #[arg(long = "model", short)]
        models: Vec<String>,
    },
    /// Remove a template by id.
    Remove { id: String },
}

#[derive(Subcommand)]
pub enum DatasetsCmd {
    /// Show a dataset's tests.
    Show { dataset: String },
    /// Validate a YAML or JSON dataset file and save it.
    Add { file: String },
    /// Validate a dataset file without saving it, and grade answers offline. No model is called.
    ///
    /// By default every test is graded against its own known-good answer: `metadata.example`
    /// ({output | text | tool_calls}) when the test has one, otherwise the expected value of its
    /// checks. A test whose own answer does not produce its expected outcome is a broken test.
    Check {
        file: String,
        /// Grade these recorded answers instead: a JSON object {test id: {output | text | tool_calls | class}}.
        #[arg(long, value_name = "FILE")]
        answers: Option<String>,
    },
}

#[derive(Args)]
pub struct RunArgs {
    /// Dataset id or name. Repeat to run several datasets together in one evaluation.
    #[arg(long = "dataset", short, required = true, value_name = "DATASET")]
    pub datasets: Vec<String>,
    /// What to run, repeatable: provider/model[:effort[,effort...]][@template][#key[,key...]].
    /// Each effort and each key becomes its own run. Example: openai/gpt-6-luna:low,high@roomy#default,work
    #[arg(long = "model", short, required = true, value_name = "SPEC")]
    pub models: Vec<String>,
    /// Model that scores judge checks, as provider/model[#key-name]. Without it those checks are skipped.
    #[arg(long, value_name = "SPEC")]
    pub judge: Option<String>,
    /// Only tests of this kind: limit, feature or task. Repeatable.
    #[arg(long = "kind")]
    pub kinds: Vec<String>,
    /// Only tests with this tag. Repeatable.
    #[arg(long = "tag")]
    pub tags: Vec<String>,
    /// Upper bound on trials per test.
    #[arg(long, default_value_t = 3)]
    pub trials: u32,
    /// Requests in flight at once, per run.
    #[arg(long, default_value_t = 4)]
    pub concurrency: usize,
    /// Requests per second, per run. 0 removes the limit.
    #[arg(long, default_value_t = 2.0)]
    pub rps: f64,
    /// Retries on 429, 5xx and network errors.
    #[arg(long, default_value_t = 3)]
    pub retries: u32,
    /// Per-request timeout in seconds.
    #[arg(long, default_value_t = 120)]
    pub timeout: u64,
    /// Used when a test does not set its own. Includes reasoning tokens.
    #[arg(long, default_value_t = 4096)]
    pub max_output_tokens: u64,
    /// Sent when a test does not set its own. Left out for models that refuse it.
    #[arg(long)]
    pub temperature: Option<f64>,
    /// Run the non-strict baseline instead of what each test asks for.
    #[arg(long)]
    pub non_strict: bool,
    /// Fail a call when the model rejects temperature, instead of dropping it.
    #[arg(long)]
    pub fail_on_unsupported: bool,
    /// Exit with status 2 if any run's success rate is below this (0 to 1).
    #[arg(long, value_name = "RATE")]
    pub fail_under: Option<f64>,
}

type Outcome = Result<Value, String>;

fn api_err((status, Json(body)): ApiError) -> String {
    let mut msg = body["error"].as_str().unwrap_or("request failed").to_string();
    for d in body["errors"].as_array().into_iter().flatten().filter_map(Value::as_str) {
        msg.push_str(&format!("\n  {d}"));
    }
    if status == StatusCode::INTERNAL_SERVER_ERROR {
        msg.push_str(" (internal error)");
    }
    msg
}

fn body<T: serde::de::DeserializeOwned>(v: Value) -> Result<T, String> {
    serde_json::from_value(v).map_err(|e| e.to_string())
}

fn table(headers: &[&str], rows: &[Vec<String>]) {
    let mut w: Vec<usize> = headers.iter().map(|h| h.chars().count()).collect();
    for r in rows {
        for (i, c) in r.iter().enumerate() {
            w[i] = w[i].max(c.chars().count());
        }
    }
    let line = |cells: Vec<String>| {
        let out: Vec<String> = cells.iter().enumerate().map(|(i, c)| format!("{c}{}", " ".repeat(w[i] - c.chars().count()))).collect();
        println!("{}", out.join("  ").trim_end());
    };
    line(headers.iter().map(|h| h.to_string()).collect());
    for r in rows {
        line(r.clone());
    }
}

fn pct(v: &Value) -> String {
    v.as_f64().map_or("-".into(), |x| format!("{:.0}%", x * 100.0))
}

fn text(v: &Value) -> String {
    match v {
        Value::Null => "-".into(),
        Value::String(s) => s.clone(),
        other => other.to_string(),
    }
}

/// model[:effort][@template], the same shape `run --model` takes.
fn run_label(r: &Value) -> String {
    let mut s = format!("{}/{}", r["provider"].as_str().unwrap_or(""), r["model"].as_str().unwrap_or(""));
    if let Some(e) = r["config"]["effort"].as_str() {
        s.push_str(&format!(":{e}"));
    }
    if let Some(t) = r["config"]["template"]["name"].as_str() {
        s.push_str(&format!("@{t}"));
    }
    if let Some(k) = r["config"]["key_name"].as_str().filter(|k| *k != "default") {
        s.push_str(&format!("#{k}"));
    }
    s
}

/// The compact view of an evaluation that `run` and `show` print: runs, one line per test, and every failure.
fn digest(m: &Value, full: bool) -> Value {
    let runs: Vec<Value> = m["runs"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|r| {
            json!({
                "id": r["id"], "label": run_label(r), "provider": r["provider"], "model": r["model"],
                "effort": r["config"]["effort"], "template": r["config"]["template"]["name"], "key": r["config"]["key_name"],
                "request_params": r["config"]["extra"], "status": r["status"], "calls": r["total"], "summary": r["summary"],
            })
        })
        .collect();
    let mut tests = Vec::new();
    let mut failures = Vec::new();
    for row in m["rows"].as_array().into_iter().flatten() {
        let mut results = Map::new();
        for r in m["runs"].as_array().into_iter().flatten() {
            let rid = r["id"].as_str().unwrap_or("");
            let cell = &row["cells"][rid];
            if cell.is_null() {
                continue;
            }
            let mut entry = json!({ "success": cell["success"], "trials": cell["n"], "outcomes": cell["outcomes"] });
            if full {
                entry["each"] = cell["trials"].clone();
            }
            results.insert(rid.to_string(), entry);
            for t in cell["trials"].as_array().into_iter().flatten().filter(|t| t["success"] == false) {
                failures.push(json!({
                    "result_id": t["id"], "test_id": row["test_id"], "run_id": rid, "run": run_label(r), "trial": t["trial"],
                    "outcome": t["outcome"], "expected_outcome": row["expected_outcome"],
                }));
            }
        }
        tests.push(json!({ "test_id": row["test_id"], "dataset": row["dataset"], "kind": row["kind"], "family": row["family"], "variant": row["variant"],
                           "expected_outcome": row["expected_outcome"], "results": results }));
    }
    json!({ "evaluation_id": m["runs"][0]["group_id"], "dataset": m["runs"][0]["dataset_name"], "runs": runs, "tests": tests, "failures": failures })
}

fn print_digest(d: &Value) {
    println!("Evaluation {}  dataset {}", text(&d["evaluation_id"]), text(&d["dataset"]));
    println!();
    let runs = d["runs"].as_array().cloned().unwrap_or_default();
    table(
        &["RUN", "STATUS", "SUCCESS", "ACCEPTED", "CONFORMANT", "WARM P50", "COLD P50", "TOKENS", "NOTES"],
        &runs
            .iter()
            .map(|r| {
                let s = &r["summary"];
                let dropped: Vec<&str> = s["dropped_params"].as_array().into_iter().flatten().filter_map(Value::as_str).collect();
                vec![
                    text(&r["label"]),
                    text(&r["status"]),
                    pct(&s["success_rate"]),
                    pct(&s["acceptance_rate"]),
                    pct(&s["conformance_rate"]),
                    s["latency_warm_p50"].as_i64().map_or("-".into(), |x| format!("{x} ms")),
                    s["latency_cold_p50"].as_i64().map_or("-".into(), |x| format!("{x} ms")),
                    (s["input_tokens"].as_i64().unwrap_or(0) + s["output_tokens"].as_i64().unwrap_or(0)).to_string(),
                    if dropped.is_empty() { String::new() } else { format!("{} not sent", dropped.join(", ")) },
                ]
            })
            .collect::<Vec<_>>(),
    );
    println!();
    let mut headers = vec!["TEST".to_string()];
    headers.extend(runs.iter().map(|r| text(&r["label"])));
    let rows: Vec<Vec<String>> = d["tests"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|t| {
            let mut row = vec![text(&t["test_id"])];
            for r in &runs {
                let c = &t["results"][r["id"].as_str().unwrap_or("")];
                row.push(if c.is_null() {
                    "-".into()
                } else {
                    let outcomes: Vec<String> = c["outcomes"].as_object().into_iter().flatten().map(|(k, n)| format!("{k} {n}")).collect();
                    format!("{}/{} {}", c["success"], c["trials"], outcomes.join(", "))
                });
            }
            row
        })
        .collect();
    table(&headers.iter().map(String::as_str).collect::<Vec<_>>(), &rows);
    let failures = d["failures"].as_array().cloned().unwrap_or_default();
    println!();
    if failures.is_empty() {
        println!("No failures.");
    } else {
        println!("{} failed trial(s). Inspect one with: strout-eval result <RESULT>", failures.len());
        table(
            &["RESULT", "TEST", "RUN", "TRIAL", "OUTCOME", "EXPECTED"],
            &failures
                .iter()
                .map(|f| {
                    vec![text(&f["result_id"]), text(&f["test_id"]), text(&f["run"]), (f["trial"].as_i64().unwrap_or(0) + 1).to_string(),
                         text(&f["outcome"]), text(&f["expected_outcome"])]
                })
                .collect::<Vec<_>>(),
        );
    }
}

/// provider/model[:effort,...][@template][#key,...] into one target per effort and key.
fn parse_spec(state: &AppState, spec: &str) -> Result<Vec<Value>, String> {
    let (rest, key_name) = match spec.rsplit_once('#') {
        Some((r, k)) => (r, Some(k)),
        None => (spec, None),
    };
    let (rest, template) = match rest.rsplit_once('@') {
        Some((r, t)) => (r, Some(t)),
        None => (rest, None),
    };
    let (rest, efforts) = match rest.rsplit_once(':') {
        Some((r, e)) => (r, e.split(',').map(str::trim).filter(|e| !e.is_empty()).collect::<Vec<_>>()),
        None => (rest, vec![]),
    };
    let Some((provider, model)) = rest.split_once('/') else {
        return Err(format!("'{spec}' is not provider/model. Example: openai/gpt-6-luna:low"));
    };
    // Key names, like efforts, may be a comma-separated list: every key becomes its own run.
    let mut keys: Vec<Value> = Vec::new();
    for name in key_name.into_iter().flat_map(|k| k.split(',')).map(str::trim).filter(|k| !k.is_empty()) {
        let known = state.keys.lock().unwrap();
        match known.iter().find(|k| k.provider == provider && k.name.eq_ignore_ascii_case(name)) {
            Some(k) => keys.push(json!(k.id)),
            None => {
                let have: Vec<&str> = known.iter().filter(|k| k.provider == provider).map(|k| k.name.as_str()).collect();
                return Err(format!("No {provider} key named '{name}' in the environment. Found: {}.", if have.is_empty() { "none".into() } else { have.join(", ") }));
            }
        }
    }
    if keys.is_empty() {
        keys.push(Value::Null);
    }
    let efforts: Vec<Option<&str>> = if efforts.is_empty() { vec![None] } else { efforts.into_iter().map(Some).collect() };
    let mut out = Vec::new();
    for effort in &efforts {
        for key in &keys {
            out.push(json!({ "provider": provider, "model": model, "key": key, "effort": effort, "template": template }));
        }
    }
    Ok(out)
}

async fn find_dataset(state: &AppState, wanted: &str) -> Result<String, String> {
    let Json(list) = list_datasets(State(state.clone())).await;
    let list = list.as_array().cloned().unwrap_or_default();
    // Newest first, so a name resolves to its latest version.
    if let Some(d) = list.iter().find(|d| d["id"] == wanted).or_else(|| list.iter().find(|d| d["name"] == wanted)) {
        return Ok(d["id"].as_str().unwrap_or("").to_string());
    }
    let names: Vec<String> = list.iter().map(|d| format!("{} ({})", text(&d["name"]), text(&d["id"]))).collect();
    Err(format!("No dataset '{wanted}'. Available: {}.", names.join(", ")))
}

async fn evaluation(state: &AppState, id: &str) -> Outcome {
    let key = if id.starts_with("run_") { "runs" } else { "group" };
    let q = HashMap::from([(key.to_string(), id.to_string())]);
    compare(State(state.clone()), Query(q)).await.map(|Json(v)| v).map_err(api_err)
}

async fn run_eval(state: &AppState, a: RunArgs, json_out: bool) -> Result<i32, String> {
    let mut dataset_ids = Vec::new();
    for d in &a.datasets {
        dataset_ids.push(find_dataset(state, d).await?);
    }
    let mut targets = Vec::new();
    for spec in &a.models {
        targets.extend(parse_spec(state, spec)?);
    }
    let judge = match &a.judge {
        Some(spec) => Some(parse_spec(state, spec)?.remove(0)),
        None => None,
    };
    let request = json!({
        "dataset_ids": dataset_ids, "targets": targets, "judge": judge,
        "filter": { "kinds": a.kinds, "tags": a.tags },
        "settings": {
            "trials": a.trials, "concurrency": a.concurrency, "rps": a.rps, "max_retries": a.retries, "timeout_s": a.timeout,
            "max_output_tokens": a.max_output_tokens, "temperature": a.temperature,
            "strict": if a.non_strict { json!(false) } else { Value::Null },
            "on_unsupported": if a.fail_on_unsupported { "fail" } else { "drop" },
        },
    });
    let Json(created) = create_runs(State(state.clone()), Json(body(request)?)).await.map_err(api_err)?;
    let group = created["group_id"].as_str().unwrap_or("").to_string();
    eprintln!("Started evaluation {group} with {} run(s).", created["run_ids"].as_array().map_or(0, |a| a.len()));

    let mut interrupted = false;
    let mut last = String::new();
    let matrix = loop {
        let m = evaluation(state, &group).await?;
        let runs = m["runs"].as_array().cloned().unwrap_or_default();
        let progress: Vec<String> = runs.iter().map(|r| format!("{} {}/{}", run_label(r), r["summary"]["done"], r["total"])).collect();
        let line = progress.join("   ");
        if line != last {
            eprintln!("{line}");
            last = line;
        }
        if runs.iter().all(|r| !matches!(r["status"].as_str(), Some("queued") | Some("running"))) {
            break m;
        }
        tokio::select! {
            _ = tokio::time::sleep(std::time::Duration::from_millis(700)) => {}
            _ = tokio::signal::ctrl_c(), if !interrupted => {
                interrupted = true;
                eprintln!("Cancelling: waiting for requests in flight to finish.");
                for c in state.cancels.lock().unwrap().values() {
                    c.store(true, Ordering::Relaxed);
                }
            }
        }
    };

    let d = digest(&matrix, false);
    if json_out {
        println!("{}", serde_json::to_string_pretty(&d).unwrap());
    } else {
        print_digest(&d);
    }
    if interrupted {
        return Ok(130);
    }
    if let Some(bar) = a.fail_under {
        let below = d["runs"].as_array().into_iter().flatten().any(|r| r["summary"]["success_rate"].as_f64().unwrap_or(0.0) < bar);
        if below {
            eprintln!("At least one run is below the required success rate of {bar}.");
            return Ok(2);
        }
    }
    Ok(0)
}

/// Runs one command. Returns the process exit status.
/// The answer a test vouches for: `metadata.example`, else what its own checks expect.
fn example_of(test: &Value) -> Option<Value> {
    if let Some(e) = test.pointer("/metadata/example") {
        return Some(e.clone());
    }
    let checks = test.pointer("/grading/checks").and_then(Value::as_array)?;
    let mut ans = serde_json::Map::new();
    if let Some(c) = checks.iter().find(|c| (c["type"] == "exact" || c["type"] == "fields") && c.get("path").is_none()) {
        ans.insert("output".into(), c["expected"].clone());
    }
    if let Some(c) = checks.iter().find(|c| c["type"] == "tool_calls") {
        let expected = c["expected"].as_array().cloned().unwrap_or_default();
        if expected.iter().any(|e| e.get("arguments").is_none()) {
            return None;
        }
        ans.insert("tool_calls".into(), json!(expected.iter().map(|e| json!({ "name": e["name"], "arguments": e["arguments"] })).collect::<Vec<_>>()));
    }
    if ans.is_empty() || (test.get("output_schema").is_some() && !ans.contains_key("output") && ans.get("tool_calls").map_or(true, |t| t.as_array().map_or(true, |a| a.is_empty()))) {
        return None;
    }
    Some(Value::Object(ans))
}

fn recorded(answer: &Value) -> crate::providers::Normalized {
    use crate::providers::{Class, Normalized};
    Normalized {
        class: match answer.get("class").and_then(Value::as_str) {
            Some("schema_rejected") => Class::SchemaRejected,
            Some("api_error") => Class::ApiError,
            Some("refusal") => Class::Refusal,
            Some("truncated") => Class::Truncated,
            _ => Class::Ok,
        },
        http_status: 200,
        text: match (answer.get("text").and_then(Value::as_str), answer.get("output")) {
            (Some(t), _) => Some(t.to_string()),
            (None, Some(o)) => Some(o.to_string()),
            _ => None,
        },
        tool_calls: answer.get("tool_calls").and_then(Value::as_array).cloned().unwrap_or_default(),
        error: None,
        input_tokens: None,
        output_tokens: None,
        latency_ms: 0,
        retry_after_s: None,
        unsupported_param: None,
        request: Value::Null,
        response: Value::Null,
    }
}

/// First concrete reason a graded answer did not pass, for the report.
fn why(stages: &Value) -> String {
    if let Some(e) = stages.pointer("/parse/error").and_then(Value::as_str) {
        return e.to_string();
    }
    for key in ["schema", "constraints"] {
        if let Some(e) = stages.pointer(&format!("/{key}/errors/0")).and_then(Value::as_str) {
            return format!("{key}: {e}");
        }
    }
    for c in stages["checks"].as_array().into_iter().flatten() {
        if c["passed"] == false {
            let detail = c.pointer("/diffs/0").or_else(|| c.get("detail")).or_else(|| c.get("actual")).map(|d| d.to_string()).unwrap_or_default();
            return format!("check {}: {}", text(&c["id"]), detail.chars().take(220).collect::<String>());
        }
    }
    String::new()
}

async fn check_dataset(state: &AppState, file: &str, answers: Option<&str>, json_out: bool) -> Result<i32, String> {
    let content = std::fs::read_to_string(file).map_err(|e| format!("Cannot read {file}: {e}"))?;
    let loaded = crate::dataset::load(&content, file).map_err(|errs| errs.join("\n"))?;
    let answers: Option<Value> = match answers {
        Some(p) => Some(serde_json::from_str(&std::fs::read_to_string(p).map_err(|e| format!("Cannot read {p}: {e}"))?).map_err(|e| format!("{p} is not JSON: {e}"))?),
        None => None,
    };
    let ctx = crate::grader::JudgeCtx { http: &state.http, target: None, timeout: std::time::Duration::from_secs(1) };
    let (mut rows, mut failed, mut unverified) = (Vec::new(), 0, 0);
    for t in &loaded.tests {
        let id = text(&t["id"]);
        let expected = t.pointer("/grading/expected_outcome").and_then(Value::as_str).unwrap_or("pass").to_string();
        let answer = match &answers {
            Some(a) => a.get(&id).cloned(),
            // These outcomes are decided by the provider, so there is nothing to grade offline.
            None if ["schema_rejected", "refusal", "truncated"].contains(&expected.as_str()) => None,
            None => example_of(t),
        };
        let row = match answer {
            None => {
                unverified += 1;
                json!({ "test": id, "expected": expected, "outcome": null, "ok": null, "why": if answers.is_some() { "no answer recorded" } else { "no example to grade" } })
            }
            Some(a) => {
                let g = crate::grader::grade(t, &recorded(&a), &ctx).await;
                let ok = g.outcome == expected;
                if !ok {
                    failed += 1;
                }
                json!({ "test": id, "expected": expected, "outcome": g.outcome, "ok": ok, "score": g.score, "why": if ok { String::new() } else { why(&g.stages) } })
            }
        };
        rows.push(row);
    }
    let report = json!({
        "name": loaded.name, "version": loaded.version, "n_tests": loaded.tests.len(), "content_hash": loaded.content_hash,
        "warnings": loaded.warnings, "failed": failed, "unverified": unverified, "results": rows,
    });
    if json_out {
        println!("{}", serde_json::to_string_pretty(&report).unwrap());
    } else {
        println!("{} {}: {} tests, {} graded, {} failed, {} not graded.", loaded.name, loaded.version, loaded.tests.len(),
                 loaded.tests.len() - unverified, failed, unverified);
        for w in &loaded.warnings {
            println!("  warning: {w}");
        }
        let shown: Vec<Vec<String>> = report["results"].as_array().unwrap().iter().filter(|r| r["ok"] != true)
            .map(|r| vec![text(&r["test"]), text(&r["expected"]), if r["outcome"].is_null() { "-".into() } else { text(&r["outcome"]) }, text(&r["why"])])
            .collect();
        if !shown.is_empty() {
            table(&["TEST", "EXPECTS", "GOT", "WHY"], &shown);
        }
    }
    Ok(if failed > 0 { 1 } else { 0 })
}

pub async fn run(state: AppState, cmd: Cmd, json_out: bool) -> i32 {
    match dispatch(&state, cmd, json_out).await {
        Ok(code) => code,
        Err(msg) => {
            if json_out {
                println!("{}", json!({ "error": msg }));
            }
            eprintln!("error: {msg}");
            1
        }
    }
}

async fn dispatch(state: &AppState, cmd: Cmd, json_out: bool) -> Result<i32, String> {
    let emit = |v: &Value| println!("{}", serde_json::to_string_pretty(v).unwrap());
    match cmd {
        Cmd::Serve { .. } => unreachable!("serve is handled in main"),

        Cmd::Providers => {
            let Json(v) = list_providers(State(state.clone())).await;
            if json_out {
                emit(&v);
            } else {
                let mut rows = Vec::new();
                for p in v.as_array().into_iter().flatten().filter(|p| p["mock"] != true) {
                    if p["keys"].as_array().map_or(true, |k| k.is_empty()) {
                        rows.push(vec![text(&p["id"]), "-".into(), "-".into(), format!("no key: set {}", text(&p["env_var"]))]);
                    }
                    for k in p["keys"].as_array().into_iter().flatten() {
                        rows.push(vec![text(&p["id"]), text(&k["name"]), text(&k["hint"]), text(&k["base_url"]).replace('-', "default endpoint")]);
                    }
                }
                if mock_enabled() {
                    rows.push(vec!["mock".into(), "-".into(), "-".into(), "STROUT_MOCK is set: calls nothing".into()]);
                }
                table(&["PROVIDER", "KEY", "ENDS IN", "ENDPOINT"], &rows);
            }
        }

        Cmd::Models { provider, cmd } => {
            match cmd {
                Some(ModelsCmd::Enable { provider, model }) => {
                    let _ = set_model_enabled(State(state.clone()), Path((provider, model)), Json(body(json!({ "enabled": true }))?)).await.map_err(api_err)?;
                }
                Some(ModelsCmd::Disable { provider, model }) => {
                    let _ = set_model_enabled(State(state.clone()), Path((provider, model)), Json(body(json!({ "enabled": false }))?)).await.map_err(api_err)?;
                }
                Some(ModelsCmd::Add { provider, model }) => {
                    let _ = add_custom_model(State(state.clone()), Path(provider), Json(body(json!({ "id": model }))?)).await.map_err(api_err)?;
                }
                None => {}
            }
            let Json(mut v) = get_catalog(State(state.clone())).await;
            if let Some(p) = &provider {
                if v["providers"].get(p).is_none() {
                    return Err(format!("Unknown provider '{p}'. Use openai or anthropic."));
                }
                v["providers"].as_object_mut().unwrap().retain(|k, _| k == p);
            }
            if json_out {
                emit(&v);
            } else {
                let mut rows = Vec::new();
                for (pid, p) in v["providers"].as_object().unwrap() {
                    for m in p["models"].as_array().into_iter().flatten() {
                        let efforts: Vec<&str> = m["efforts"].as_array().into_iter().flatten().filter_map(Value::as_str).collect();
                        rows.push(vec![
                            format!("{pid}/{}", text(&m["id"])),
                            if m["enabled"] == true { "on".into() } else { "off".into() },
                            if efforts.is_empty() { "-".into() } else { efforts.join(",") },
                            text(&m["default_effort"]),
                            text(&m["temperature"]),
                        ]);
                    }
                }
                table(&["MODEL", "USE", "EFFORTS", "DEFAULT", "TEMPERATURE"], &rows);
                println!("\nFrom the providers' documentation as of {}. temperature: never = refused, effort_none = only at effort none.", text(&v["checked"]));
            }
        }

        Cmd::Templates { cmd } => {
            match cmd {
                Some(TemplatesCmd::Add { provider, name, params, models }) => {
                    let params: Value = serde_json::from_str(&params).map_err(|e| format!("--params is not valid JSON: {e}"))?;
                    let _ = add_template(State(state.clone()), Json(body(json!({ "provider": provider, "name": name, "params": params, "models": models }))?))
                        .await
                        .map_err(api_err)?;
                }
                Some(TemplatesCmd::Remove { id }) => {
                    let _ = remove_template(State(state.clone()), Path(id)).await;
                }
                None => {}
            }
            let Json(v) = list_templates(State(state.clone())).await;
            if json_out {
                emit(&v);
            } else if v.as_array().map_or(true, |a| a.is_empty()) {
                println!("No templates. Add one with: strout-eval templates add --provider openai --name roomy --params '{{\"max_output_tokens\": 25000}}'");
            } else {
                let rows: Vec<Vec<String>> = v
                    .as_array()
                    .into_iter()
                    .flatten()
                    .map(|t| {
                        let models: Vec<&str> = t["models"].as_array().into_iter().flatten().filter_map(Value::as_str).collect();
                        vec![text(&t["id"]), text(&t["provider"]), text(&t["name"]), text(&t["params"]), if models.is_empty() { "all".into() } else { models.join(",") }]
                    })
                    .collect();
                table(&["ID", "PROVIDER", "NAME", "PARAMS", "MODELS"], &rows);
            }
        }

        Cmd::Datasets { cmd } => match cmd {
            Some(DatasetsCmd::Check { file, answers }) => return check_dataset(state, &file, answers.as_deref(), json_out).await,
            Some(DatasetsCmd::Add { file }) => {
                let content = std::fs::read_to_string(&file).map_err(|e| format!("Cannot read {file}: {e}"))?;
                let (status, Json(v)) = upload_dataset(State(state.clone()), Json(body(json!({ "filename": file, "content": content }))?)).await;
                if !status.is_success() {
                    return Err(api_err((status, Json(v))));
                }
                if json_out {
                    emit(&v);
                } else {
                    println!("Saved {} as {} with {} tests.", text(&v["name"]), text(&v["id"]), text(&v["n_tests"]));
                    for w in v["warnings"].as_array().into_iter().flatten() {
                        println!("  warning: {}", text(w));
                    }
                }
            }
            Some(DatasetsCmd::Show { dataset }) => {
                let id = find_dataset(state, &dataset).await?;
                let Json(v) = get_dataset(State(state.clone()), Path(id)).await.map_err(api_err)?;
                if json_out {
                    emit(&v);
                } else {
                    println!("{} {}  {} tests  fingerprint {}\n", text(&v["name"]), text(&v["version"]), text(&v["n_tests"]), &text(&v["content_hash"])[..12]);
                    let rows: Vec<Vec<String>> = v["tests"]
                        .as_array()
                        .into_iter()
                        .flatten()
                        .map(|t| {
                            let checks: Vec<&str> = t.pointer("/grading/checks").and_then(Value::as_array).into_iter().flatten().filter_map(|c| c["type"].as_str()).collect();
                            let tags: Vec<&str> = t["tags"].as_array().into_iter().flatten().filter_map(Value::as_str).collect();
                            vec![text(&t["id"]), text(&t["kind"]), if checks.is_empty() { "conformance".into() } else { checks.join(",") },
                                 text(t.pointer("/grading/expected_outcome").unwrap_or(&json!("pass"))), tags.join(",")]
                        })
                        .collect();
                    table(&["TEST", "KIND", "GRADING", "EXPECTS", "TAGS"], &rows);
                }
            }
            None => {
                let Json(v) = list_datasets(State(state.clone())).await;
                if json_out {
                    emit(&v);
                } else {
                    let rows: Vec<Vec<String>> = v
                        .as_array()
                        .into_iter()
                        .flatten()
                        .map(|d| vec![text(&d["id"]), text(&d["name"]), text(&d["version"]), text(&d["n_tests"]), text(&d["created_at"])])
                        .collect();
                    table(&["ID", "NAME", "VERSION", "TESTS", "ADDED"], &rows);
                }
            }
        },

        Cmd::Run(args) => return run_eval(state, args, json_out).await,

        Cmd::Evals => {
            let Json(v) = list_runs(State(state.clone())).await;
            let mut groups: Vec<(String, Vec<Value>)> = Vec::new();
            for r in v.as_array().into_iter().flatten() {
                let g = r["group_id"].as_str().unwrap_or("").to_string();
                match groups.iter_mut().find(|x| x.0 == g) {
                    Some(x) => x.1.push(r.clone()),
                    None => groups.push((g, vec![r.clone()])),
                }
            }
            if json_out {
                emit(&json!(groups
                    .iter()
                    .map(|(g, runs)| json!({
                        "evaluation_id": g, "dataset": runs[0]["dataset_name"], "created_at": runs[0]["created_at"],
                        "runs": runs.iter().map(|r| json!({ "id": r["id"], "label": run_label(r), "status": r["status"],
                                                             "success_rate": r["summary"]["success_rate"] })).collect::<Vec<_>>(),
                    }))
                    .collect::<Vec<_>>()));
            } else {
                let rows: Vec<Vec<String>> = groups
                    .iter()
                    .flat_map(|(g, runs)| {
                        runs.iter().map(move |r| vec![g.clone(), text(&r["dataset_name"]), run_label(r), text(&r["status"]), pct(&r["summary"]["success_rate"]), text(&r["created_at"])])
                    })
                    .collect();
                table(&["EVALUATION", "DATASET", "RUN", "STATUS", "SUCCESS", "STARTED"], &rows);
            }
        }

        Cmd::Show { id, full } => {
            let m = evaluation(state, &id).await?;
            let d = digest(&m, full);
            if json_out {
                emit(&d);
            } else {
                print_digest(&d);
            }
        }

        Cmd::Result { id, part } => {
            let Json(v) = get_result(State(state.clone()), Path(id)).await.map_err(api_err)?;
            let r = &v["result"];
            let chosen = match part.as_deref() {
                Some("verdict") => json!({ "outcome": r["outcome"], "expected_outcome": r["expected_outcome"], "success": r["success"], "score": r["score"],
                                           "error": r["error"], "dropped_params": r["dropped_params"], "stages": r["stages"] }),
                Some("output") => r["output"].clone(),
                Some("test") => v["test"].clone(),
                Some("request") => r["request"].clone(),
                Some("response") => r["response"].clone(),
                _ => v.clone(),
            };
            if json_out || part.is_some() {
                emit(&chosen);
            } else {
                println!("{}  trial {}  run {}", text(&r["test_id"]), r["trial"].as_i64().unwrap_or(0) + 1, text(&v["run_id"]));
                println!("outcome {} (expected {}), score {:.2}, {} ms, http {}", text(&r["outcome"]), text(&r["expected_outcome"]),
                         r["score"].as_f64().unwrap_or(0.0), text(&r["latency_ms"]), text(&r["http_status"]));
                if let Some(e) = r["error"].as_str() {
                    println!("error: {e}");
                }
                println!("\nstages:\n{}", serde_json::to_string_pretty(&r["stages"]).unwrap());
                println!("\noutput:\n{}", serde_json::to_string_pretty(&r["output"]).unwrap());
                println!("\nMore: --part test | request | response");
            }
        }

        Cmd::Delete { id } => {
            let ids: Vec<String> = if id.starts_with("run_") {
                vec![id.clone()]
            } else {
                evaluation(state, &id).await?["runs"].as_array().into_iter().flatten().filter_map(|r| r["id"].as_str().map(String::from)).collect()
            };
            for rid in &ids {
                let _ = delete_run(State(state.clone()), Path(rid.clone())).await;
            }
            if json_out {
                emit(&json!({ "deleted_runs": ids }));
            } else {
                println!("Deleted {} run(s).", ids.len());
            }
        }
    }
    Ok(0)
}
