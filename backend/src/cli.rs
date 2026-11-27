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
        strout-eval compare <evaluation id> --json                 # which run is better, like for like\n  \
        strout-eval requests <evaluation id> --failed --json       # provider request ids, to report a problem\n  \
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
    /// List, set or remove the custom HTTP headers sent with every request to a provider.
    ///
    /// Values are saved as typed. For a secret, write ${NAME}: it is read from the environment when a request is
    /// sent and never saved. The headers that carry the API key cannot be replaced.
    Headers {
        #[command(subcommand)]
        cmd: Option<HeadersCmd>,
    },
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
    /// Compare the runs of an evaluation: coverage, results, latency, tokens and head to head.
    ///
    /// Results, latency and tokens are only comparable on the same work. By default they count the tests every run
    /// got an answer for, whenever the runs did not all answer the same tests; coverage always counts every test.
    Compare {
        /// One evaluation id (grp_...), or two or more run ids (run_...) from any evaluations.
        #[arg(required = true)]
        ids: Vec<String>,
        /// Tests that count: all, answered (every run got an answer), passed (every run passed every trial), or auto.
        #[arg(long, default_value = "auto", value_parser = ["auto", "all", "answered", "passed"])]
        basis: String,
        /// Also break the rates down: dataset, kind, or a tag family such as feature, task or stress.
        #[arg(long, value_name = "GROUPING")]
        by: Option<String>,
    },
    /// List the provider's request id of every call: what OpenAI or Anthropic ask for to look into a request.
    ///
    /// Each row is one trial with the id from the response (`x-request-id` from OpenAI, `request-id` from
    /// Anthropic), the id strout-eval sent to OpenAI as X-Client-Request-Id, and the ids of earlier requests
    /// for the same trial that were retried.
    Requests {
        /// One evaluation id (grp_...), or one or more run ids (run_...).
        #[arg(required = true)]
        ids: Vec<String>,
        /// Only trials that did not succeed.
        #[arg(long)]
        failed: bool,
        /// Only trials with this outcome, such as api_error or schema_rejected. Repeatable.
        #[arg(long = "outcome", value_name = "OUTCOME")]
        outcomes: Vec<String>,
        /// Only tests whose id contains this text.
        #[arg(long, value_name = "TEXT")]
        test: Option<String>,
    },
    /// Show one trial in detail.
    Result {
        /// Result id, as listed under "failures" by `show`.
        id: i64,
        /// Print only one part: verdict, output, test, request or response.
        #[arg(long, value_parser = ["verdict", "output", "test", "request", "response"])]
        part: Option<String>,
    },
    /// Name an evaluation. With no name it goes back to "Run at <when it started>".
    Rename {
        /// Evaluation id (grp_...).
        id: String,
        name: Option<String>,
    },
    /// Delete an evaluation (grp_...) or a single run (run_...) with its results.
    Delete { id: String },
    /// Write a complete copy of the database to one file. Safe while the web UI or a run is using it.
    ///
    /// Use it to keep a backup, or to move results between a database on this machine and the one in Docker.
    Backup {
        /// Where to write the copy. The file must not exist yet.
        file: String,
    },
}

#[derive(Subcommand)]
pub enum HeadersCmd {
    /// Add a header, or replace the one with the same name.
    Set {
        /// openai or anthropic.
        provider: String,
        name: String,
        value: String,
    },
    /// Remove a header.
    Remove { provider: String, name: String },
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
    /// Add a template: provider-native request parameters and headers that models can share.
    Add {
        #[arg(long, short)]
        provider: String,
        #[arg(long, short)]
        name: String,
        /// JSON object merged into every request, e.g. '{"max_output_tokens": 25000}'.
        #[arg(long, default_value = "{}")]
        params: String,
        /// HTTP header added to every request, as 'Name: value'. Repeatable. Replaces the provider's header of that name.
        #[arg(long = "header", short = 'H', value_name = "NAME: VALUE")]
        headers: Vec<String>,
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
    /// What to call the evaluation. Default: "Run at <when it started>".
    #[arg(long, value_name = "NAME")]
    pub name: Option<String>,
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

/// The comparison as text: one column per run, the same figures as the Overview tab of the web UI.
fn print_comparison(o: &Value, by: Option<&str>) {
    let list = |k: &str| o[k].as_array().cloned().unwrap_or_default();
    let (runs, stats, cover) = (list("runs"), list("stats"), list("coverage"));
    let names: Vec<String> = runs.iter().map(|r| text(&r["label"])).collect();
    let n = |v: &Value| v.as_i64().unwrap_or(0);
    let p1 = |v: &Value| v.as_f64().map_or("-".into(), |x| format!("{:.1}%", x * 100.0));
    let ms = |v: &Value| v.as_f64().map_or("-".into(), |x| format!("{x:.0} ms"));
    let whole = |v: &Value| v.as_f64().map_or("-".into(), |x| format!("{x:.0}"));
    let (all, basis) = (n(&o["counts"]["all"]), text(&o["basis"]));
    let counted = n(&o["counts"][basis.as_str()]);
    match basis.as_str() {
        "answered" => println!("Results, latency and tokens count the {counted} of {all} tests every run got an answer for. Coverage counts all {all}."),
        "passed" => println!("Results, latency and tokens count the {counted} of {all} tests every run passed on every trial. Coverage counts all {all}."),
        _ if runs.len() > 1 && n(&o["counts"]["answered"]) < all => println!(
            "Every figure counts all {all} tests. The runs did not all answer the same ones ({} in common), so latency and tokens cover different work for each. Use --basis answered to compare like for like.",
            n(&o["counts"]["answered"])
        ),
        _ => println!("Every figure counts all {all} tests."),
    }
    println!();

    let mut rows: Vec<Vec<String>> = Vec::new();
    let mut line = |label: &str, cells: Vec<String>, diff: String| {
        let mut r = vec![label.to_string()];
        r.extend(cells);
        if runs.len() == 2 {
            r.push(diff);
        }
        rows.push(r);
    };
    // The difference of two runs: points for shares, a plain count for counts, percent for everything else.
    let diff = |vals: &[&Value], kind: &str| -> String {
        match (vals.first().and_then(|v| v.as_f64()), vals.get(1).and_then(|v| v.as_f64())) {
            (Some(a), Some(b)) if a == b => "same".into(),
            (Some(a), Some(b)) => match kind {
                "pts" => format!("{:+.1} pts", (a - b) * 100.0),
                "count" => format!("{:+.0}", a - b),
                _ if b != 0.0 => format!("{:+.0}%", (a - b) / b * 100.0).replace("-0%", "0%").replace("+0%", "0%"),
                _ => "-".into(),
            },
            _ => "-".into(),
        }
    };
    let col = |src: &[Value], key: &str| -> Vec<Value> { src.iter().map(|s| s[key].clone()).collect() };
    let mut add = |label: &str, vals: Vec<Value>, show: &dyn Fn(usize, &Value) -> String, kind: &str| {
        let cells = vals.iter().enumerate().map(|(i, v)| show(i, v)).collect();
        line(label, cells, diff(&vals.iter().collect::<Vec<_>>(), kind));
    };
    add("COVERAGE, all tests", vec![Value::Null; runs.len()], &|_, _| String::new(), "");
    add("  tests answered", col(&cover, "answered_share"), &|i, _| format!("{} of {}", n(&cover[i]["answered"]), n(&cover[i]["tests"])), "pts");
    add("  schemas rejected", col(&cover, "rejected"), &|_, v| whole(v), "count");
    if runs.len() > 1 {
        add("  answered by this run only", col(&cover, "only"), &|_, v| whole(v), "count");
    }
    add("RESULTS", vec![Value::Null; runs.len()], &|_, _| String::new(), "");
    add("  success", col(&stats, "success"), &|_, v| p1(v), "pts");
    add("  conformant output", col(&stats, "conformant"), &|_, v| p1(v), "pts");
    add("  tests passing every trial", col(&stats, "clean_share"), &|i, _| format!("{} of {}", n(&stats[i]["clean"]), n(&stats[i]["tests"])), "pts");
    add("LATENCY, answered calls", vec![Value::Null; runs.len()], &|_, _| String::new(), "");
    for (label, key) in [("  p50", "p50"), ("  p90", "p90"), ("  p99", "p99"), ("  first call per schema, p50", "cold_p50"), ("  repeat calls, p50", "warm_p50")] {
        add(label, col(&stats, key), &|_, v| ms(v), "pct");
    }
    for (title, side) in [("OUTPUT TOKENS, per answered call", "output"), ("INPUT TOKENS, per answered call", "input")] {
        add(title, vec![Value::Null; runs.len()], &|_, _| String::new(), "");
        add("  mean", col(&stats, &format!("{side}_per_call")), &|_, v| whole(v), "pct");
        for p in ["p50", "p90", "p99"] {
            add(&format!("  {p}"), col(&stats, &format!("{side}_{p}")), &|_, v| whole(v), "pct");
        }
    }
    add("TOTALS", vec![Value::Null; runs.len()], &|_, _| String::new(), "");
    add("  tokens, input and output", col(&stats, "tokens"), &|_, v| whole(v), "pct");
    add("  run time, every test", col(&stats, "run_ms"), &|_, v| v.as_f64().map_or("-".into(), |x| format!("{:.1} s", x / 1000.0)), "pct");
    let mut headers: Vec<&str> = vec![""];
    headers.extend(names.iter().map(String::as_str));
    if runs.len() == 2 {
        headers.push("DIFFERENCE");
    }
    for r in rows.iter_mut().filter(|r| !r[0].starts_with(' ')) {
        r.last_mut().unwrap().clear();
    }
    table(&headers, &rows);

    let pairs = list("pairs");
    if !pairs.is_empty() {
        println!("\nHEAD TO HEAD, the same test in both runs");
        for d in &pairs {
            let (a, b) = (&names[n(&d["a"]) as usize], &names[n(&d["b"]) as usize]);
            let p = d["p_value"].as_f64().map_or(String::new(), |p| if p < 0.001 { ", sign test p < 0.001".into() } else { format!(", sign test p = {p:.3}") });
            println!(
                "  {a} vs {b}\n    better result: {} vs {}, the same on {} ({} both always succeed, {} both always fail, {} mixed){p}",
                n(&d["a_better"]), n(&d["b_better"]), n(&d["both_pass"]) + n(&d["both_fail"]) + n(&d["mixed"]), n(&d["both_pass"]), n(&d["both_fail"]), n(&d["mixed"])
            );
            if n(&d["paired"]) > 0 {
                println!(
                    "    faster: {} vs {} over {} tests both answered; on a typical test {a} takes {:.2}x as long as {b}",
                    n(&d["a_faster"]), n(&d["b_faster"]), n(&d["paired"]), d["latency_ratio"].as_f64().unwrap_or(0.0)
                );
            }
        }
    }

    if let Some(by) = by {
        for (metric, title) in [("success", "SUCCESS, share of calls"), ("coverage", "COVERAGE, share of tests answered (all tests)")] {
            println!("\n{title}, by {by}");
            let mut headers: Vec<&str> = vec!["", "TESTS"];
            headers.extend(names.iter().map(String::as_str));
            let rows: Vec<Vec<String>> = o["breakdown"][metric][by]
                .as_array()
                .into_iter()
                .flatten()
                .map(|g| {
                    let mut r = vec![text(&g["name"]), text(&g["tests"])];
                    r.extend(g["rates"].as_array().into_iter().flatten().map(pct));
                    r
                })
                .collect();
            table(&headers, &rows);
        }
    }

    let limits = list("limits");
    if !limits.is_empty() {
        println!("\nLIMITS, largest value that passed every trial");
        let mut headers: Vec<&str> = vec!["", "LARGEST TRIED"];
        headers.extend(names.iter().map(String::as_str));
        let rows: Vec<Vec<String>> = limits
            .iter()
            .map(|l| {
                let mut r = vec![text(&l["dimension"]), l["rungs"].as_array().and_then(|r| r.last()).map_or("-".into(), text)];
                r.extend(l["runs"].as_array().into_iter().flatten().map(|x| {
                    if x["states"].as_array().is_some_and(|s| s.iter().all(Value::is_null)) { "-".into() } else if x["best"].is_null() { "none".into() } else { text(&x["best"]) }
                }));
                r
            })
            .collect();
        table(&headers, &rows);
    }
    if by.is_none() {
        let dims: Vec<String> = list("dimensions").iter().map(|d| text(&d["value"])).collect();
        if !dims.is_empty() {
            println!("\nAdd --by {} for the rates per group, or --json for everything including the curves over the run.", dims.join(" | "));
        }
    }
}

/// What an evaluation is called, from any of its runs: the name it was given, else when it started.
fn named(run: &Value) -> String {
    run["evaluation_name"].as_str().map(String::from).unwrap_or_else(|| default_evaluation_name(run["created_at"].as_str().unwrap_or("")))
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
                    "outcome": t["outcome"], "expected_outcome": row["expected_outcome"], "request_id": t["request_id"],
                }));
            }
        }
        tests.push(json!({ "test_id": row["test_id"], "dataset": row["dataset"], "kind": row["kind"], "family": row["family"], "variant": row["variant"],
                           "expected_outcome": row["expected_outcome"], "results": results }));
    }
    json!({ "evaluation_id": m["runs"][0]["group_id"], "name": named(&m["runs"][0]), "created_at": m["runs"][0]["created_at"],
            "dataset": m["runs"][0]["dataset_name"], "runs": runs, "tests": tests, "failures": failures })
}

fn print_digest(d: &Value) {
    println!("Evaluation {}  \"{}\"  started {}", text(&d["evaluation_id"]), text(&d["name"]), text(&d["created_at"]));
    println!("Datasets: {}", text(&d["dataset"]));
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
            &["RESULT", "TEST", "RUN", "TRIAL", "OUTCOME", "EXPECTED", "REQUEST ID"],
            &failures
                .iter()
                .map(|f| {
                    vec![text(&f["result_id"]), text(&f["test_id"]), text(&f["run"]), (f["trial"].as_i64().unwrap_or(0) + 1).to_string(),
                         text(&f["outcome"]), text(&f["expected_outcome"]), text(&f["request_id"])]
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
        "name": a.name,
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
        request_id: None,
        client_request_id: None,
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

        Cmd::Headers { cmd } => {
            // Read what the provider has now, change one entry, and save the whole set the way the web UI does.
            let current = |v: &Value, provider: &str| -> Result<Vec<(String, String)>, String> {
                let p = v.as_array().into_iter().flatten().find(|p| p["id"] == provider && p["mock"] != true).ok_or(format!("Unknown provider '{provider}'. Use openai or anthropic."))?;
                Ok(p["headers"].as_array().into_iter().flatten().map(|h| (text(&h["name"]), text(&h["value"]))).collect())
            };
            if let Some(cmd) = cmd {
                let Json(v) = list_providers(State(state.clone())).await;
                let (provider, mut set) = match &cmd {
                    HeadersCmd::Set { provider, .. } | HeadersCmd::Remove { provider, .. } => (provider.clone(), current(&v, provider)?),
                };
                match cmd {
                    HeadersCmd::Set { name, value, .. } => {
                        set.retain(|(n, _)| !n.eq_ignore_ascii_case(&name));
                        set.push((name, value));
                    }
                    HeadersCmd::Remove { name, .. } => {
                        let before = set.len();
                        set.retain(|(n, _)| !n.eq_ignore_ascii_case(&name));
                        if set.len() == before {
                            return Err(format!("{provider} has no header named '{name}'."));
                        }
                    }
                }
                let headers: Vec<Value> = set.iter().map(|(n, v)| json!({ "name": n, "value": v })).collect();
                let _ = set_provider_headers(State(state.clone()), Path(provider), Json(body(json!({ "headers": headers }))?)).await.map_err(api_err)?;
            }
            let Json(v) = list_providers(State(state.clone())).await;
            let listed: Vec<Value> = v.as_array().into_iter().flatten().filter(|p| p["mock"] != true).map(|p| json!({ "provider": p["id"], "headers": p["headers"] })).collect();
            if json_out {
                emit(&json!(listed));
            } else {
                let rows: Vec<Vec<String>> = listed
                    .iter()
                    .flat_map(|p| {
                        p["headers"].as_array().into_iter().flatten().map(move |h| {
                            let unset: Vec<&str> = h["unset"].as_array().into_iter().flatten().filter_map(Value::as_str).collect();
                            vec![text(&p["provider"]), text(&h["name"]), text(&h["value"]), if unset.is_empty() { String::new() } else { format!("{} is not set here", unset.join(", ")) }]
                        })
                    })
                    .collect();
                if rows.is_empty() {
                    println!("No custom headers. Add one with: strout-eval headers set anthropic anthropic-beta some-flag-2026-01-01");
                } else {
                    table(&["PROVIDER", "HEADER", "VALUE", ""], &rows);
                }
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
                Some(TemplatesCmd::Add { provider, name, params, headers, models }) => {
                    let params: Value = serde_json::from_str(&params).map_err(|e| format!("--params is not valid JSON: {e}"))?;
                    let mut map = Map::new();
                    for h in &headers {
                        let (n, v) = h.split_once(':').ok_or(format!("--header '{h}' must look like 'Name: value'."))?;
                        map.insert(n.trim().to_string(), json!(v.trim()));
                    }
                    let _ = add_template(State(state.clone()), Json(body(json!({ "provider": provider, "name": name, "params": params, "headers": map, "models": models }))?))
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
                        let headers: Vec<String> = t["headers"].as_object().into_iter().flatten().map(|(n, v)| format!("{n}: {}", text(v))).collect();
                        vec![text(&t["id"]), text(&t["provider"]), text(&t["name"]), text(&t["params"]),
                             if headers.is_empty() { "-".into() } else { headers.join("; ") }, if models.is_empty() { "all".into() } else { models.join(",") }]
                    })
                    .collect();
                table(&["ID", "PROVIDER", "NAME", "PARAMS", "HEADERS", "MODELS"], &rows);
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
                        "evaluation_id": g, "name": named(&runs[0]), "dataset": runs[0]["dataset_name"], "created_at": runs[0]["created_at"],
                        "runs": runs.iter().map(|r| json!({ "id": r["id"], "label": run_label(r), "status": r["status"],
                                                             "success_rate": r["summary"]["success_rate"] })).collect::<Vec<_>>(),
                    }))
                    .collect::<Vec<_>>()));
            } else {
                let rows: Vec<Vec<String>> = groups
                    .iter()
                    .flat_map(|(g, runs)| {
                        runs.iter().map(move |r| vec![g.clone(), named(r), run_label(r), text(&r["status"]), pct(&r["summary"]["success_rate"]), text(&r["dataset_name"])])
                    })
                    .collect();
                table(&["EVALUATION", "NAME", "RUN", "STATUS", "SUCCESS", "DATASETS"], &rows);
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

        Cmd::Requests { ids, failed, outcomes, test } => {
            let key = if ids[0].starts_with("run_") { "runs" } else { "group" };
            let mut q = HashMap::from([(key.to_string(), ids.join(","))]);
            if failed {
                q.insert("failed".into(), "1".into());
            }
            if !outcomes.is_empty() {
                q.insert("outcome".into(), outcomes.join(","));
            }
            if let Some(t) = test {
                q.insert("test".into(), t);
            }
            let Json(v) = request_ids(State(state.clone()), Query(q)).await.map_err(api_err)?;
            if json_out {
                emit(&v);
            } else {
                let list = v.as_array().cloned().unwrap_or_default();
                let mut rows = Vec::new();
                for r in &list {
                    // The same spelling as a model spec, so two efforts or keys of one model can be told apart.
                    let run = run_label(&json!({ "provider": r["provider"], "model": r["model"],
                                                 "config": { "effort": r["effort"], "template": { "name": r["template"] }, "key_name": r["key"] } }));
                    let trial = (r["trial"].as_i64().unwrap_or(0) + 1).to_string();
                    rows.push(vec![text(&r["result_id"]), text(&r["test_id"]), run.clone(), trial.clone(), text(&r["outcome"]), text(&r["http_status"]),
                                   text(&r["request_id"]), text(&r["client_request_id"])]);
                    // Requests for the same trial that were retried, under the one that was kept.
                    for a in r["earlier_attempts"].as_array().into_iter().flatten() {
                        rows.push(vec![String::new(), "  earlier attempt".into(), String::new(), String::new(), String::new(), text(&a["http_status"]),
                                       text(&a["request_id"]), text(&a["client_request_id"])]);
                    }
                }
                if rows.is_empty() {
                    println!("No trials match.");
                } else {
                    table(&["RESULT", "TEST", "RUN", "TRIAL", "OUTCOME", "HTTP", "REQUEST ID", "CLIENT REQUEST ID"], &rows);
                    if list.iter().all(|r| r["request_id"].is_null() && r["client_request_id"].is_null()) {
                        println!("\nNo ids here: these results were stored before strout-eval kept request ids, or come from the mock provider.");
                    }
                }
            }
        }

        Cmd::Result { id, part } => {
            let Json(v) = get_result(State(state.clone()), Path(id)).await.map_err(api_err)?;
            let r = &v["result"];
            let chosen = match part.as_deref() {
                Some("verdict") => json!({ "outcome": r["outcome"], "expected_outcome": r["expected_outcome"], "success": r["success"], "score": r["score"],
                                           "request_id": r["request_id"], "client_request_id": r["client_request_id"], "earlier_attempts": r["earlier_attempts"],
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
                if let Some(id) = r["request_id"].as_str() {
                    println!("request id {id}");
                }
                if let Some(id) = r["client_request_id"].as_str() {
                    println!("client request id {id} (sent as X-Client-Request-Id)");
                }
                for a in r["earlier_attempts"].as_array().into_iter().flatten() {
                    println!("earlier attempt: http {}, request id {}, client request id {}", text(&a["http_status"]), text(&a["request_id"]), text(&a["client_request_id"]));
                }
                if let Some(e) = r["error"].as_str() {
                    println!("error: {e}");
                }
                println!("\nstages:\n{}", serde_json::to_string_pretty(&r["stages"]).unwrap());
                println!("\noutput:\n{}", serde_json::to_string_pretty(&r["output"]).unwrap());
                println!("\nMore: --part test | request | response");
            }
        }

        Cmd::Compare { ids, basis, by } => {
            let key = if ids[0].starts_with("run_") { "runs" } else { "group" };
            let q = HashMap::from([(key.to_string(), ids.join(",")), ("basis".to_string(), basis)]);
            let Json(o) = overview(State(state.clone()), Query(q)).await.map_err(api_err)?;
            if let Some(b) = &by {
                if o["breakdown"]["success"].get(b).is_none() {
                    let known: Vec<String> = o["dimensions"].as_array().into_iter().flatten().map(|d| text(&d["value"])).collect();
                    return Err(format!("Cannot group by \"{b}\". This evaluation can be grouped by: {}.", known.join(", ")));
                }
            }
            if json_out {
                emit(&o);
            } else {
                print_comparison(&o, by.as_deref());
            }
        }

        Cmd::Rename { id, name } => {
            let Json(v) = rename_evaluation(State(state.clone()), Path(id.clone()), Json(body(json!({ "name": name }))?)).await.map_err(api_err)?;
            if json_out {
                emit(&v);
            } else {
                match v["name"].as_str() {
                    Some(n) => println!("{id} is now called \"{n}\"."),
                    None => println!("{id} goes by its start time again."),
                }
            }
        }

        Cmd::Backup { file } => {
            if std::path::Path::new(&file).exists() {
                return Err(format!("{file} already exists. Choose another name, or remove it first."));
            }
            // VACUUM INTO writes one consistent file, including what is still in the write-ahead log.
            let db = state.db.lock().unwrap();
            db.execute("VACUUM INTO ?1", [&file]).map_err(|e| format!("Could not write {file}: {e}"))?;
            let bytes = std::fs::metadata(&file).map(|m| m.len()).unwrap_or(0);
            if json_out {
                emit(&json!({ "file": file, "bytes": bytes }));
            } else {
                println!("Wrote {file} ({:.1} MB).", bytes as f64 / 1_048_576.0);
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
