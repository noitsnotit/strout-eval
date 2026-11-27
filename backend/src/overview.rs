//! The comparison of an evaluation's runs: one computation, read by the web UI and by `strout-eval compare`.
//!
//! The question it has to answer fairly is "which run is better". Two things make the naive answer wrong:
//! - Coverage and quality are different questions. A run that was refused a schema did not fail the task, it never
//!   got to try. Coverage is therefore always counted over every test.
//! - Speed is only comparable on the same work. A run that was refused the hard schemas only timed the easy ones,
//!   which makes it look fast. `basis` restricts results, latency and tokens to tests every run answered (or passed).

use serde_json::{json, Map, Value};

/// The model produced something: the schema was accepted and the request did not fail.
pub fn answered(outcome: &str) -> bool {
    outcome != "schema_rejected" && outcome != "api_error"
}

fn trials<'a>(row: &'a Value, run: &str) -> &'a [Value] {
    row["cells"][run]["trials"].as_array().map(|v| v.as_slice()).unwrap_or(&[])
}

fn outcome(t: &Value) -> &str {
    t["outcome"].as_str().unwrap_or("")
}

fn cell_answered(row: &Value, run: &str) -> bool {
    trials(row, run).iter().any(|t| answered(outcome(t)))
}

fn cell_passed(row: &Value, run: &str) -> bool {
    let ts = trials(row, run);
    !ts.is_empty() && ts.iter().all(|t| t["success"] == true && answered(outcome(t)))
}

/// Does this test count under `basis` ("all", "answered" or "passed") for these runs?
pub fn in_basis(row: &Value, ids: &[String], basis: &str) -> bool {
    match basis {
        "answered" => ids.iter().all(|id| cell_answered(row, id)),
        "passed" => ids.iter().all(|id| cell_passed(row, id)),
        _ => true,
    }
}

/// Nearest-rank percentile of a sorted list, the same rule the run summaries use.
fn rank<T: Copy>(sorted: &[T], p: f64) -> Option<T> {
    if sorted.is_empty() {
        return None;
    }
    Some(sorted[((sorted.len() - 1) as f64 * p).round() as usize])
}

fn share(part: i64, of: i64) -> Option<f64> {
    (of > 0).then(|| part as f64 / of as f64)
}

fn millis(v: &Value) -> Option<i64> {
    v.as_str().and_then(|t| chrono::DateTime::parse_from_rfc3339(t).ok()).map(|d| d.timestamp_millis())
}

/// A run's name as one line of text: model, then whatever sets it apart from its siblings.
pub fn label(run: &Value, runs: &[Value]) -> String {
    let c = &run["config"];
    let key = c["key_name"].as_str().filter(|k| {
        *k != "default" || runs.iter().any(|o| o["provider"] == run["provider"] && o["config"]["key_name"] != c["key_name"])
    });
    [run["model"].as_str(), c["effort"].as_str(), c["template"]["name"].as_str(), key].into_iter().flatten().collect::<Vec<_>>().join(" ")
}

/// Everything the scorecard says about one run, over the given tests.
fn measure(run: &Value, rows: &[&Value]) -> Value {
    let id = run["id"].as_str().unwrap_or("");
    let (mut lat, mut cold, mut warm) = (Vec::new(), Vec::new(), Vec::new());
    // Token counts of each answered call, for their spread: the mean hides the few calls that cost the most.
    let (mut ins, mut outs): (Vec<i64>, Vec<i64>) = (Vec::new(), Vec::new());
    let mut outcomes: Map<String, Value> = Map::new();
    let (mut tests, mut clean, mut calls, mut ok, mut ans, mut conf, mut tin, mut tout) = (0i64, 0i64, 0i64, 0i64, 0i64, 0i64, 0i64, 0i64);
    for row in rows {
        let ts = trials(row, id);
        if ts.is_empty() {
            continue;
        }
        tests += 1;
        clean += ts.iter().all(|t| t["success"] == true) as i64;
        for t in ts {
            let o = outcome(t);
            calls += 1;
            ok += (t["success"] == true) as i64;
            let n = outcomes.get(o).and_then(Value::as_i64).unwrap_or(0);
            outcomes.insert(o.to_string(), json!(n + 1));
            tin += t["in"].as_i64().unwrap_or(0);
            tout += t["out"].as_i64().unwrap_or(0);
            if !answered(o) {
                continue;
            }
            ans += 1;
            conf += matches!(o, "pass" | "wrong_answer" | "constraint_violation") as i64;
            let l = t["latency_ms"].as_i64().unwrap_or(0);
            lat.push(l);
            if t["cold"] == true { cold.push(l) } else { warm.push(l) }
            ins.extend(t["in"].as_i64());
            outs.extend(t["out"].as_i64());
        }
    }
    lat.sort();
    cold.sort();
    warm.sort();
    ins.sort();
    outs.sort();
    json!({
        "tests": tests, "clean": clean, "calls": calls, "answered_calls": ans, "outcomes": outcomes,
        "success": share(ok, calls), "conformant": share(conf, ans), "clean_share": share(clean, tests),
        "p50": rank(&lat, 0.5), "p90": rank(&lat, 0.9), "p99": rank(&lat, 0.99),
        "cold_p50": rank(&cold, 0.5), "warm_p50": rank(&warm, 0.5),
        "output_per_call": (ans > 0).then(|| tout as f64 / ans as f64), "input_per_call": (ans > 0).then(|| tin as f64 / ans as f64),
        "output_p50": rank(&outs, 0.5), "output_p90": rank(&outs, 0.9), "output_p99": rank(&outs, 0.99),
        "input_p50": rank(&ins, 0.5), "input_p90": rank(&ins, 0.9), "input_p99": rank(&ins, 0.99),
        "input_tokens": tin, "output_tokens": tout, "tokens": (calls > 0).then_some(tin + tout),
        "run_ms": millis(&run["started_at"]).zip(millis(&run["finished_at"])).map(|(s, f)| f - s),
    })
}

/// Two-sided exact sign test: how likely is a split at least this lopsided if neither run were better?
fn sign_test(a: i64, b: i64) -> Option<f64> {
    let n = a + b;
    if n == 0 {
        return None;
    }
    let mut term = -(n as f64) * std::f64::consts::LN_2;
    let mut sum = term.exp();
    for i in 1..=a.min(b) {
        term += ((n - i + 1) as f64 / i as f64).ln();
        sum += term.exp();
    }
    Some((2.0 * sum).min(1.0))
}

/// Two runs on the tests both have results for: who did better and who was faster, test by test.
fn duel(a: usize, b: usize, ids: &[String], rows: &[&Value]) -> Value {
    let (mut aw, mut bw, mut both_pass, mut both_fail, mut mixed, mut af, mut bf) = (0i64, 0i64, 0i64, 0i64, 0i64, 0i64, 0i64);
    let mut ratios: Vec<f64> = Vec::new();
    let median = |ts: &[Value]| {
        let mut l: Vec<i64> = ts.iter().filter(|t| answered(outcome(t))).filter_map(|t| t["latency_ms"].as_i64()).collect();
        l.sort();
        rank(&l, 0.5).filter(|x| *x > 0)
    };
    for row in rows {
        let (ta, tb) = (trials(row, &ids[a]), trials(row, &ids[b]));
        if ta.is_empty() || tb.is_empty() {
            continue;
        }
        let rate = |ts: &[Value]| ts.iter().filter(|t| t["success"] == true).count() as f64 / ts.len() as f64;
        let (ra, rb) = (rate(ta), rate(tb));
        if ra > rb {
            aw += 1
        } else if rb > ra {
            bw += 1
        } else if ra == 1.0 {
            both_pass += 1
        } else if ra == 0.0 {
            both_fail += 1
        } else {
            mixed += 1
        }
        if let (Some(la), Some(lb)) = (median(ta), median(tb)) {
            af += (la < lb) as i64;
            bf += (lb < la) as i64;
            ratios.push(la as f64 / lb as f64);
        }
    }
    ratios.sort_by(|x, y| x.partial_cmp(y).unwrap());
    json!({
        "a": a, "b": b,
        "a_better": aw, "b_better": bw, "both_pass": both_pass, "both_fail": both_fail, "mixed": mixed, "p_value": sign_test(aw, bw),
        "a_faster": af, "b_faster": bf, "paired": ratios.len(), "latency_ratio": rank(&ratios, 0.5),
    })
}

/// The run cut into equal windows of elapsed time, per run: what the latency and token curves are drawn from.
fn timeline(ids: &[String], rows: &[&Value]) -> Value {
    let calls: Vec<Vec<&Value>> = ids.iter().map(|id| rows.iter().flat_map(|r| trials(r, id)).filter(|t| t["at"].is_i64()).collect()).collect();
    let most = calls.iter().map(Vec::len).max().unwrap_or(0);
    let span = calls.iter().flatten().filter_map(|t| t["at"].as_i64()).max().unwrap_or(0);
    if most == 0 || span <= 0 {
        return Value::Null;
    }
    let n = if most < 16 { most.div_ceil(2).max(1) } else { ((most as f64 / 30.0).round() as usize).clamp(8, 36) };
    let width = span as f64 / n as f64;
    let per: Vec<Value> = calls
        .iter()
        .map(|list| {
            let mut lat: Vec<Vec<i64>> = vec![Vec::new(); n];
            let mut sums = vec![(0i64, 0i64, 0i64, 0i64); n]; // calls, answered, input, output
            let mut last: i64 = -1;
            for t in list {
                let i = ((t["at"].as_i64().unwrap_or(0) as f64 / width) as usize).min(n - 1);
                sums[i].0 += 1;
                sums[i].2 += t["in"].as_i64().unwrap_or(0);
                sums[i].3 += t["out"].as_i64().unwrap_or(0);
                if answered(outcome(t)) {
                    sums[i].1 += 1;
                    lat[i].push(t["latency_ms"].as_i64().unwrap_or(0));
                }
                last = last.max(i as i64);
            }
            let windows: Vec<Value> = (0..n)
                .map(|i| {
                    lat[i].sort();
                    json!({ "calls": sums[i].0, "answered": sums[i].1, "input_tokens": sums[i].2, "output_tokens": sums[i].3,
                            "p50": rank(&lat[i], 0.5), "p90": rank(&lat[i], 0.9), "p99": rank(&lat[i], 0.99) })
                })
                .collect();
            json!({ "last": last, "windows": windows })
        })
        .collect();
    json!({ "n": n, "width_ms": width, "span_ms": span, "runs": per })
}

const TAG_GROUPS: [(&str, &str); 6] = [("feature", "Feature"), ("task", "Task"), ("stress", "Stress"), ("path", "Path"), ("probe", "Probe"), ("strict", "Strict")];

/// The ways the tests can be grouped: by dataset, by kind, and by each family of tags that is present.
fn dimensions(rows: &[Value]) -> Vec<(String, String)> {
    let distinct = |key: &str| rows.iter().filter_map(|r| r[key].as_str()).collect::<std::collections::BTreeSet<_>>().len();
    let mut out = Vec::new();
    if distinct("dataset") > 1 {
        out.push(("dataset".to_string(), "Dataset".to_string()));
    }
    if distinct("kind") > 1 {
        out.push(("kind".to_string(), "Kind".to_string()));
    }
    for (prefix, name) in TAG_GROUPS {
        let lead = format!("{prefix}:");
        if rows.iter().any(|r| r["tags"].as_array().into_iter().flatten().any(|t| t.as_str().is_some_and(|t| t.starts_with(&lead)))) {
            out.push((prefix.to_string(), name.to_string()));
        }
    }
    out
}

/// A rate per group, one figure per run, widest gap between runs first.
/// `coverage` counts tests that got an answer; otherwise it counts calls that succeeded.
fn breakdown(dim: &str, coverage: bool, ids: &[String], rows: &[&Value]) -> Vec<Value> {
    let mut groups: std::collections::BTreeMap<String, (i64, Vec<(i64, i64)>)> = Default::default();
    let lead = format!("{dim}:");
    for row in rows {
        let keys: Vec<String> = match dim {
            "dataset" | "kind" => row[dim].as_str().map(String::from).into_iter().collect(),
            _ => row["tags"].as_array().into_iter().flatten().filter_map(Value::as_str).filter(|t| t.starts_with(&lead)).map(String::from).collect(),
        };
        for k in keys {
            let g = groups.entry(k).or_insert_with(|| (0, vec![(0, 0); ids.len()]));
            g.0 += 1;
            for (i, id) in ids.iter().enumerate() {
                let ts = trials(row, id);
                if ts.is_empty() {
                    continue;
                }
                if coverage {
                    g.1[i].0 += 1;
                    g.1[i].1 += cell_answered(row, id) as i64;
                } else {
                    g.1[i].0 += ts.len() as i64;
                    g.1[i].1 += ts.iter().filter(|t| t["success"] == true).count() as i64;
                }
            }
        }
    }
    let mut out: Vec<(f64, f64, Value)> = groups
        .into_iter()
        .map(|(name, (tests, per))| {
            let rates: Vec<Option<f64>> = per.iter().map(|(n, ok)| share(*ok, *n)).collect();
            let seen: Vec<f64> = rates.iter().flatten().copied().collect();
            let (lo, hi) = seen.iter().fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), x| (lo.min(*x), hi.max(*x)));
            let gap = if seen.len() > 1 { hi - lo } else { 0.0 };
            let lead = (gap > 0.0).then(|| rates.iter().position(|r| *r == Some(hi))).flatten();
            let short = if matches!(dim, "dataset" | "kind") { name.clone() } else { name[lead_len(&name)..].to_string() };
            (gap, if seen.is_empty() { 1.0 } else { lo }, json!({ "name": name, "short": short, "tests": tests, "rates": rates, "gap": gap, "lead": lead }))
        })
        .collect();
    if ids.len() > 1 {
        out.sort_by(|a, b| b.0.partial_cmp(&a.0).unwrap());
    } else {
        out.sort_by(|a, b| a.1.partial_cmp(&b.1).unwrap());
    }
    out.into_iter().map(|x| x.2).collect()
}

fn lead_len(tag: &str) -> usize {
    tag.find(':').map_or(0, |i| i + 1)
}

/// For each limit a dataset probes with a ladder of growing schemas: how far up each run got.
fn limits(ids: &[String], rows: &[Value]) -> Vec<Value> {
    let mut ladders: Vec<(String, Vec<&Value>)> = Vec::new();
    for r in rows.iter().filter(|r| r["kind"] == "limit" && !r["probe"]["dimension"].is_null()) {
        let dim = r["probe"]["dimension"].as_str().map(String::from).unwrap_or_else(|| r["probe"]["dimension"].to_string());
        match ladders.iter_mut().find(|(d, _)| *d == dim) {
            Some((_, l)) => l.push(r),
            None => ladders.push((dim, vec![r])),
        }
    }
    ladders
        .into_iter()
        .map(|(dim, mut rungs)| {
            rungs.sort_by(|a, b| a["probe"]["value"].as_f64().partial_cmp(&b["probe"]["value"].as_f64()).unwrap_or(std::cmp::Ordering::Equal));
            let per: Vec<Value> = ids
                .iter()
                .map(|id| {
                    let mut best = Value::Null;
                    let states: Vec<Value> = rungs
                        .iter()
                        .map(|row| {
                            let ts = trials(row, id);
                            if !ts.is_empty() && ts.iter().all(|t| t["success"] == true) {
                                best = row["probe"]["value"].clone();
                            }
                            // The outcome that describes the rung: the first trial that failed, else what all of them did.
                            ts.iter().find(|t| t["success"] != true).or(ts.first()).map_or(Value::Null, |t| t["outcome"].clone())
                        })
                        .collect();
                    json!({ "best": best, "states": states })
                })
                .collect();
            json!({ "dimension": dim, "rungs": rungs.iter().map(|r| r["probe"]["value"].clone()).collect::<Vec<_>>(), "runs": per })
        })
        .collect()
}

/// `want` is "all", "answered", "passed", or "auto": like for like whenever the runs did not all answer the same tests.
pub fn build(runs: &[Value], rows: &[Value], want: &str) -> Value {
    let ids: Vec<String> = runs.iter().filter_map(|r| r["id"].as_str().map(String::from)).collect();
    let count = |b: &str| rows.iter().filter(|r| in_basis(r, &ids, b)).count();
    let (n_answered, n_passed) = (count("answered"), count("passed"));
    let basis = match want {
        "all" | "answered" | "passed" => want,
        _ if ids.len() > 1 && n_answered > 0 && n_answered < rows.len() => "answered",
        _ => "all",
    };
    let scoped: Vec<&Value> = rows.iter().filter(|r| in_basis(r, &ids, basis)).collect();
    // Coverage is about tests that are meant to be answered; a schema that is expected to be refused is not a gap.
    let wanted: Vec<&Value> = rows.iter().filter(|r| r["expected_outcome"] != "schema_rejected").collect();

    let cover: Vec<Value> = ids
        .iter()
        .map(|id| {
            let (mut have, mut ans, mut rejected, mut only) = (0i64, 0i64, 0i64, 0i64);
            for row in &wanted {
                let ts = trials(row, id);
                if ts.is_empty() {
                    continue;
                }
                have += 1;
                if cell_answered(row, id) {
                    ans += 1;
                    only += (ids.len() > 1 && ids.iter().all(|o| o == id || (!trials(row, o).is_empty() && !cell_answered(row, o)))) as i64;
                } else if ts.iter().all(|t| outcome(t) == "schema_rejected") {
                    rejected += 1;
                }
            }
            json!({ "tests": have, "answered": ans, "answered_share": share(ans, have), "rejected": rejected, "only": only })
        })
        .collect();

    let stats: Vec<Value> = runs.iter().map(|r| measure(r, &scoped)).collect();
    // Every pair up to four runs; past that, the run with the highest success against each of the others.
    let mut pairs = Vec::new();
    if ids.len() <= 4 {
        for a in 0..ids.len() {
            for b in a + 1..ids.len() {
                pairs.push(duel(a, b, &ids, &scoped));
            }
        }
    } else {
        let rate = |i: usize| stats[i]["success"].as_f64().unwrap_or(-1.0);
        let lead = (0..ids.len()).fold(0, |best, i| if rate(i) > rate(best) { i } else { best });
        pairs.extend((0..ids.len()).filter(|b| *b != lead).map(|b| duel(lead, b, &ids, &scoped)));
    }

    let dims = dimensions(rows);
    let by = |coverage: bool| -> Value {
        let source = if coverage { &wanted } else { &scoped };
        Value::Object(dims.iter().map(|(d, _)| (d.clone(), json!(breakdown(d, coverage, &ids, source)))).collect())
    };
    json!({
        "basis": basis,
        "counts": { "all": rows.len(), "answered": n_answered, "passed": n_passed },
        "runs": runs.iter().map(|r| {
            json!({ "id": r["id"], "label": label(r, runs), "provider": r["provider"], "model": r["model"], "status": r["status"],
                    "done": r["summary"]["done"], "total": r["total"] })
        }).collect::<Vec<_>>(),
        "coverage": cover,
        "stats": stats,
        "pairs": pairs,
        "time": timeline(&ids, &scoped),
        "dimensions": dims.iter().map(|(v, l)| json!({ "value": v, "label": l })).collect::<Vec<_>>(),
        "breakdown": { "success": by(false), "coverage": by(true) },
        "limits": limits(&ids, rows),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn trial(outcome: &str, success: bool, ms: i64) -> Value {
        json!({ "outcome": outcome, "success": success, "latency_ms": ms, "cold": false, "in": 10, "out": 5, "at": ms })
    }

    fn row(id: &str, a: Vec<Value>, b: Vec<Value>) -> Value {
        json!({ "test_id": id, "dataset": "d", "kind": "task", "tags": ["feature:enum"], "expected_outcome": "pass",
                "probe": null, "cells": { "a": { "trials": a }, "b": { "trials": b } } })
    }

    fn runs() -> Vec<Value> {
        vec![json!({ "id": "a", "model": "a", "provider": "p", "config": {}, "summary": {} }), json!({ "id": "b", "model": "b", "provider": "p", "config": {}, "summary": {} })]
    }

    /// The case the basis exists for: `b` is refused the slow test, so over all tests it looks faster than it is.
    #[test]
    fn like_for_like_drops_what_one_run_never_answered() {
        let rows = vec![
            row("easy", vec![trial("pass", true, 100)], vec![trial("pass", true, 120)]),
            row("hard", vec![trial("pass", true, 900)], vec![trial("schema_rejected", false, 20)]),
        ];
        let all = build(&runs(), &rows, "all");
        assert_eq!(all["stats"][0]["p50"], 900);
        assert_eq!(all["stats"][1]["p50"], 120);

        let fair = build(&runs(), &rows, "auto");
        assert_eq!(fair["basis"], "answered");
        assert_eq!(fair["counts"], json!({ "all": 2, "answered": 1, "passed": 1 }));
        assert_eq!(fair["stats"][0]["p50"], 100);
        assert_eq!(fair["stats"][1]["p50"], 120);
        assert_eq!(fair["stats"][1]["success"], 1.0);
        // Coverage still counts the test that was refused.
        assert_eq!(fair["coverage"][1]["answered"], 1);
        assert_eq!(fair["coverage"][1]["rejected"], 1);
        assert_eq!(fair["coverage"][0]["only"], 1);
    }

    #[test]
    fn head_to_head_counts_tests_not_calls() {
        let rows = vec![
            row("t1", vec![trial("pass", true, 100), trial("pass", true, 100)], vec![trial("pass", true, 200), trial("wrong_answer", false, 200)]),
            row("t2", vec![trial("pass", true, 100)], vec![trial("pass", true, 50)]),
            row("t3", vec![trial("wrong_answer", false, 100)], vec![trial("wrong_answer", false, 100)]),
        ];
        let o = build(&runs(), &rows, "all");
        let p = &o["pairs"][0];
        assert_eq!((p["a_better"].as_i64(), p["b_better"].as_i64(), p["both_pass"].as_i64(), p["both_fail"].as_i64()), (Some(1), Some(0), Some(1), Some(1)));
        assert_eq!((p["a_faster"].as_i64(), p["b_faster"].as_i64(), p["paired"].as_i64()), (Some(1), Some(1), Some(3)));
        assert_eq!(o["basis"], "all");
    }

    #[test]
    fn sign_test_matches_known_values() {
        assert_eq!(sign_test(0, 0), None);
        assert!((sign_test(5, 5).unwrap() - 1.0).abs() < 1e-9);
        // 0 of 10: 2 * 0.5^10
        assert!((sign_test(10, 0).unwrap() - 2.0 / 1024.0).abs() < 1e-12);
        // 2 of 12: 2 * (1 + 12 + 66) / 4096
        assert!((sign_test(2, 10).unwrap() - 2.0 * 79.0 / 4096.0).abs() < 1e-12);
        assert!(sign_test(900, 1100).unwrap() < 0.001);
    }
}
