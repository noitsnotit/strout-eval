//! Executes one run: every selected test x trial against one provider/model, with a
//! concurrency cap, a requests-per-second cap, retries with backoff, and cancellation.

use crate::grader::{self, JudgeCtx};
use crate::providers::{self, CallSpec, Class, Target};
use crate::{mock, AppState};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::{Mutex, Semaphore};
use tokio::time::Instant;

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    /// Upper bound on trials per test; tests without their own `trials` use it as is.
    pub trials: u32,
    pub concurrency: usize,
    /// Requests per second across the whole run. 0 means no limit.
    pub rps: f64,
    pub max_retries: u32,
    pub timeout_s: u64,
    /// Used when a test does not set `request.max_output_tokens`.
    pub max_output_tokens: u64,
    /// `Some(false)` runs the non-strict baseline; `None` keeps what each test asks for.
    pub strict: Option<bool>,
    pub temperature: Option<f64>,
    /// What to do when a model rejects a portable sampling parameter: "drop" it and report, or "fail" the call.
    pub on_unsupported: String,
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            trials: 3,
            concurrency: 4,
            rps: 2.0,
            max_retries: 3,
            timeout_s: 120,
            max_output_tokens: 4096,
            strict: None,
            temperature: None,
            on_unsupported: "drop".into(),
        }
    }
}

struct Limiter {
    next: Mutex<Instant>,
    gap: Duration,
}

impl Limiter {
    async fn wait(&self) {
        if self.gap.is_zero() {
            return;
        }
        let at = {
            let mut next = self.next.lock().await;
            let at = (*next).max(Instant::now());
            *next = at + self.gap;
            at
        };
        tokio::time::sleep_until(at).await;
    }
}

pub fn call_spec(test: &Value, s: &Settings) -> CallSpec {
    let req = test.get("request");
    let get = |k: &str| req.and_then(|r| r.get(k));
    CallSpec {
        system: test["input"].get("system").and_then(Value::as_str).map(String::from),
        messages: test["input"]["messages"].as_array().cloned().unwrap_or_default(),
        output_schema: test.get("output_schema").cloned(),
        tools: test.get("tools").and_then(Value::as_array).cloned().unwrap_or_default(),
        tool_choice: test.get("tool_choice").cloned(),
        parallel_tool_calls: test.get("parallel_tool_calls").and_then(Value::as_bool),
        max_output_tokens: get("max_output_tokens").and_then(Value::as_u64).unwrap_or(s.max_output_tokens),
        temperature: get("temperature").and_then(Value::as_f64).or(s.temperature),
        strict: s.strict.unwrap_or_else(|| get("strict").and_then(Value::as_bool).unwrap_or(true)),
        extra: None,
    }
}

pub async fn execute(
    state: AppState,
    run_id: String,
    target: Target,
    judge: Option<Target>,
    tests: Vec<Value>,
    settings: Settings,
    cancel: Arc<AtomicBool>,
    // Parameters the catalog already says this model refuses, so no call is wasted finding out.
    refused_up_front: Vec<String>,
) {
    let limiter = Arc::new(Limiter {
        next: Mutex::new(Instant::now()),
        gap: if settings.rps > 0.0 && target.provider != "mock" { Duration::from_secs_f64(1.0 / settings.rps) } else { Duration::ZERO },
    });
    let sem = Arc::new(Semaphore::new(settings.concurrency.max(1)));
    // Parameters this model has refused so far. Once one is refused it is left out for the rest of the run.
    let refused: Arc<std::sync::Mutex<std::collections::BTreeSet<String>>> = Arc::new(std::sync::Mutex::new(refused_up_front.into_iter().collect()));
    let timeout = Duration::from_secs(settings.timeout_s.max(1));

    // Trial 0 of every test goes first, so the first call per schema is the cold one.
    let mut jobs: Vec<(Arc<Value>, u32)> = Vec::new();
    let tests: Vec<Arc<Value>> = tests.into_iter().map(Arc::new).collect();
    let cap = settings.trials.max(1);
    for trial in 0..cap {
        for t in &tests {
            let n = t.get("trials").and_then(Value::as_u64).map_or(cap, |x| (x as u32).min(cap));
            if trial < n {
                jobs.push((t.clone(), trial));
            }
        }
    }
    state.set_run_started(&run_id, jobs.len());
    let pulse = {
        let (state, run_id) = (state.clone(), run_id.clone());
        tokio::spawn(async move {
            loop {
                tokio::time::sleep(Duration::from_secs(10)).await;
                state.heartbeat(&run_id);
            }
        })
    };

    let mut handles = Vec::new();
    for (test, trial) in jobs {
        if cancel.load(Ordering::Relaxed) {
            break;
        }
        let permit = sem.clone().acquire_owned().await.unwrap();
        if cancel.load(Ordering::Relaxed) {
            break;
        }
        let (state, run_id, target, judge, settings, limiter, cancel, refused) =
            (state.clone(), run_id.clone(), target.clone(), judge.clone(), settings.clone(), limiter.clone(), cancel.clone(), refused.clone());
        handles.push(tokio::spawn(async move {
            let _permit = permit;
            let mut spec = call_spec(&test, &settings);
            spec.extra = target.extra.clone();
            let asked_temperature = spec.temperature.is_some();
            if refused.lock().unwrap().contains("temperature") {
                spec.temperature = None;
            }
            let mut retries = 0u32;
            // Requests that were made for this trial before the one whose answer is kept: retried ones, and one
            // that was refused for a parameter. Their ids are kept so a provider can be asked about them too.
            let mut earlier: Vec<Value> = Vec::new();
            let attempt = |n: &providers::Normalized| json!({ "request_id": n.request_id, "client_request_id": n.client_request_id, "http_status": n.http_status, "error": n.error });
            let n = loop {
                limiter.wait().await;
                let n = if target.provider == "mock" {
                    mock::call(&test, &target.model, trial, &spec).await
                } else {
                    providers::call(&state.http, &target, &spec, timeout).await
                };
                // The model refused a sampling parameter: leave it out and try again. This is not counted as a retry.
                if settings.on_unsupported != "fail" && n.unsupported_param.as_deref() == Some("temperature") && spec.temperature.is_some() {
                    refused.lock().unwrap().insert("temperature".into());
                    spec.temperature = None;
                    earlier.push(attempt(&n));
                    continue;
                }
                if n.class != Class::Retryable || retries >= settings.max_retries || cancel.load(Ordering::Relaxed) {
                    break n;
                }
                let backoff = n.retry_after_s.unwrap_or(0.0).max(0.5 * 2f64.powi(retries as i32)).min(30.0);
                earlier.push(attempt(&n));
                retries += 1;
                tokio::time::sleep(Duration::from_secs_f64(backoff)).await;
            };
            let ctx = JudgeCtx { http: &state.http, target: judge, timeout };
            let g = grader::grade(&test, &n, &ctx).await;
            let expected = test.pointer("/grading/expected_outcome").and_then(Value::as_str).unwrap_or("pass");
            state.insert_result(
                &run_id,
                json!({
                    "test_id": test.get("uid").unwrap_or(&test["id"]),
                    "trial": trial,
                    "outcome": g.outcome,
                    "expected_outcome": expected,
                    "success": g.outcome == expected,
                    "score": g.score,
                    "latency_ms": n.latency_ms,
                    "cold": trial == 0,
                    "input_tokens": n.input_tokens,
                    "output_tokens": n.output_tokens,
                    "retries": retries,
                    "dropped_params": if asked_temperature && spec.temperature.is_none() { json!(["temperature"]) } else { json!([]) },
                    "http_status": n.http_status,
                    "request_id": n.request_id,
                    "client_request_id": n.client_request_id,
                    "earlier_attempts": earlier,
                    "error": n.error,
                    "request": n.request,
                    "response": n.response,
                    "output": g.output,
                    "stages": g.stages,
                }),
            );
        }));
    }
    for h in handles {
        let _ = h.await;
    }
    pulse.abort();
    state.set_run_finished(&run_id, if cancel.load(Ordering::Relaxed) { "cancelled" } else { "completed" });
}
