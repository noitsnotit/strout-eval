import { Fragment, useMemo, useState } from "react";
import { api, evalName, isActive, ms, OUTCOMES, OUTCOME_LABEL, pct, stamp } from "../api";
import { Dot, keyMatters, navigate, Notice, RunName, Segmented, Status, Strip, Tabs, Toggle, usePolling } from "../ui";
import { Basis, BASIS_LABEL, Filters, inBasis, Overview } from "./Overview";
import { Inspector } from "./RunDetail";

type Cell = { n: number; success: number; outcomes: Record<string, number>; trials: any[] };

const rate = (c?: Cell) => (c && c.n ? c.success / c.n : null);

/**
 * One evaluation, in two views.
 * Overview: how the runs compare. Tests: tests down the side, runs across the top, every trial a square.
 * Used for a batch of runs started together (`group`) and for any hand-picked runs (`runs`).
 */
export function Matrix({ group, runs: runIds, selected, view }: { group?: string; runs?: string[]; selected: string | null; view?: string | null }) {
  const query = group ? `group=${group}` : `runs=${(runIds ?? []).join(",")}`;
  const link = (p: { view?: string; r?: number | null } = {}) => {
    const qs = [group ? "" : query, p.view ? `view=${p.view}` : "", p.r !== undefined && p.r !== null ? `r=${p.r}` : ""].filter(Boolean).join("&");
    return `${group ? `/eval/${group}` : "/compare"}${qs ? `?${qs}` : ""}`;
  };
  // An open trial belongs to the Tests view, whatever the address says.
  const tab = view === "tests" || selected ? "tests" : "overview";
  const open = (id: number | null) => navigate(link({ view: "tests", r: id }));

  const { data, error, reload } = usePolling<any>(
    () => api.get(`/compare?${query}`),
    (d) => !!d?.runs.some((r: any) => isActive(r.status)),
    [query],
  );
  const [q, setQ] = useState("");
  const [kind, setKind] = useState("all");
  const [diffOnly, setDiffOnly] = useState(false);
  const [outcome, setOutcome] = useState<string | null>(null);
  const [dataset, setDataset] = useState("all");
  const [basis, setBasis] = useState<Basis>("all");
  /** The name being typed while renaming; null when not renaming. */
  const [draft, setDraft] = useState<string | null>(null);
  /** Open the Tests view on the tests behind a figure of the overview. */
  const show = (f: Filters) => {
    setQ(f.q ?? "");
    setKind(f.kind ?? "all");
    setDataset(f.dataset ?? "all");
    setDiffOnly(!!f.diffOnly);
    setBasis(f.basis ?? "all");
    setOutcome(null);
    navigate(link({ view: "tests" }));
    window.scrollTo(0, 0);
  };

  const runs: any[] = data?.runs ?? [];
  const all: any[] = data?.rows ?? [];

  const differs = (row: any) => {
    const rates = runs.map((r) => rate(row.cells[r.id])).filter((x) => x !== null) as number[];
    return rates.length > 1 && Math.max(...rates) !== Math.min(...rates);
  };

  const famKey = (r: any) => `${r.dataset}|${r.family}`;
  const { rows, families, totals, kinds, nDiff, datasetNames } = useMemo(() => {
    const needle = q.trim().toLowerCase();
    const fam: Record<string, any[]> = {};
    for (const r of all) if (r.kind === "task") (fam[famKey(r)] ??= []).push(r);
    const totals: Record<string, number> = {};
    for (const r of runs) for (const [o, n] of Object.entries(r.summary.outcomes as Record<string, number>)) totals[o] = (totals[o] ?? 0) + n;
    const rows = all
      .filter((r) => inBasis(r, basis))
      .filter((r) => dataset === "all" || r.dataset === dataset)
      .filter((r) => kind === "all" || r.kind === kind)
      .filter((r) => !diffOnly || differs(r))
      .filter((r) => !outcome || runs.some((run) => r.cells[run.id]?.outcomes[outcome]))
      .filter((r) => !needle || r.test_id.includes(needle) || r.tags.some((t: string) => t.includes(needle)));
    return {
      rows,
      families: Object.fromEntries(Object.entries(fam).filter(([, v]) => v.length > 1)),
      totals,
      kinds: [...new Set(all.map((r) => r.kind))] as string[],
      nDiff: all.filter(differs).length,
      datasetNames: [...new Set(all.map((r) => r.dataset))] as string[],
    };
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [data, q, kind, diffOnly, outcome, dataset, basis]);

  // Which cell holds the selected trial?
  let sel: { run: any; trials: any[]; testId: string } | null = null;
  if (selected) {
    for (const row of all) {
      for (const run of runs) {
        const cell: Cell | undefined = row.cells[run.id];
        if (cell?.trials.some((t) => String(t.id) === selected)) sel = { run, trials: cell.trials, testId: row.test_id };
      }
    }
  }

  if (error && !data) {
    return (
      <div className="page">
        <a className="crumb" href="#/runs">Evaluations</a>
        <Notice>{error}</Notice>
      </div>
    );
  }
  if (!data) return <div className="page dim">Loading…</div>;

  const live = runs.some((r) => isActive(r.status));
  const settings = runs[0].config?.settings ?? {};
  const datasets = [...new Set(runs.map((r) => r.dataset_name))].join(", ");
  /** The evaluation these runs belong to; null when runs from different evaluations were picked by hand. */
  const ev: { id: string; name: string | null; created_at: string } | null = data.evaluation;
  const title = ev ? evalName(ev.name, ev.created_at) : `Comparison of ${runs.length} runs`;
  const rename = async () => {
    if (!ev || draft === null) return;
    await api.put(`/evaluations/${ev.id}`, { name: draft.trim() || null });
    setDraft(null);
    reload();
  };
  const seenFamily = new Set<string>();
  const seenDataset = new Set<string>();
  const grouped = datasetNames.length > 1;
  /** Trials that succeeded, over all trials, for one run within one dataset. */
  const datasetRate = (name: string, runId: string) => {
    let ok = 0;
    let n = 0;
    for (const r of all) {
      const c: Cell | undefined = r.dataset === name ? r.cells[runId] : undefined;
      if (c) {
        ok += c.success;
        n += c.n;
      }
    }
    return n ? ok / n : null;
  };

  const removeRun = async (r: any) => {
    if (!window.confirm(`Delete the ${r.model} run and its results?`)) return;
    await api.del(`/runs/${r.id}`);
    if (runs.length === 1) navigate("/runs");
    else if (group) reload();
    else navigate(`/compare?runs=${runs.filter((x) => x.id !== r.id).map((x) => x.id).join(",")}`);
  };

  return (
    <div className={`page wide${sel ? " with-panel" : ""}`}>
      <a className="crumb" href="#/runs">Evaluations</a>
      <div className="head">
        {draft === null ? (
          <>
            <h1>{title}</h1>
            {ev && <button className="btn quiet tiny" onClick={() => setDraft(ev.name ?? "")}>Rename</button>}
          </>
        ) : (
          <form className="rename" onSubmit={(e) => { e.preventDefault(); rename(); }}>
            <input
              className="input"
              autoFocus
              maxLength={80}
              aria-label="Name of the evaluation"
              placeholder={ev ? evalName(null, ev.created_at) : ""}
              value={draft}
              onChange={(e) => setDraft(e.target.value)}
              onKeyDown={(e) => e.key === "Escape" && setDraft(null)}
            />
            <button className="btn primary" type="submit">Save</button>
            <button className="btn quiet" type="button" onClick={() => setDraft(null)}>Cancel</button>
            <small className="dim">Leave it empty to go back to the start time.</small>
          </form>
        )}
        <span className="grow" />
        {live && (
          <button className="btn" onClick={() => Promise.all(runs.filter((r) => isActive(r.status)).map((r) => api.post(`/runs/${r.id}/cancel`))).then(reload)}>
            Cancel
          </button>
        )}
      </div>
      <p className="dim eval-sub">
        {ev && <>Started {stamp(ev.created_at)}. </>}
        {datasets.includes(",") ? "Datasets" : "Dataset"}: {datasets}. {runs.length} {runs.length === 1 ? "run" : "runs"}, {all.length} tests, up to {settings.trials} trials,{" "}
        {settings.concurrency} parallel, {settings.rps ? `${settings.rps} req/s` : "no rate limit"}
        {settings.strict === false ? ", non-strict baseline" : ""}
        {runs[0].config?.judge ? `, judged by ${runs[0].config.judge.model}` : ", no judge"}.
      </p>
      {runs.some((r) => r.provider === "mock") && <Notice kind="info">Mock runs call no API. Their outputs are fabricated and say nothing about real models.</Notice>}

      <Tabs tabs={["Overview", "Tests"]} value={tab === "tests" ? "Tests" : "Overview"} onChange={(t) => navigate(link({ view: t === "Tests" ? "tests" : undefined }))} />

      {tab === "overview" ? (
        <Overview query={query} runs={runs} show={show} />
      ) : (
      <>
      <div className="bar">
        <input className="input search" placeholder="Filter tests by id or tag" aria-label="Filter tests" value={q} onChange={(e) => setQ(e.target.value)} />
        {grouped && (
          <Segmented label="Dataset" value={dataset} onChange={setDataset} options={[{ value: "all", label: "All datasets" }, ...datasetNames.map((d) => ({ value: d, label: d }))]} />
        )}
        {kinds.length > 1 && (
          <Segmented label="Kind" value={kind} onChange={setKind} options={[{ value: "all", label: "All" }, ...kinds.map((k) => ({ value: k, label: k }))]} />
        )}
        {runs.length > 1 && (
          <Segmented
            label="Which tests to list"
            value={basis}
            onChange={setBasis}
            options={(["all", "answered", "passed"] as Basis[]).map((b) => ({ value: b, label: <>{BASIS_LABEL[b]}<b>{all.filter((r) => inBasis(r, b)).length}</b></> }))}
          />
        )}
        {runs.length > 1 && (
          <Toggle on={diffOnly} onClick={() => setDiffOnly(!diffOnly)}>
            Differences only <b>{nDiff}</b>
          </Toggle>
        )}
        <span className="grow" />
        <div className="outcome-filter" role="group" aria-label="Filter by outcome">
          {OUTCOMES.filter((o) => totals[o]).map((o) => (
            <Toggle key={o} on={outcome === o} onClick={() => setOutcome(outcome === o ? null : o)}>
              <Dot outcome={o} />
              {OUTCOME_LABEL[o]} <b>{totals[o]}</b>
            </Toggle>
          ))}
        </div>
      </div>

      <table className="matrix" style={{ ["--cols" as any]: runs.length }}>
        {/* Three header rows, not one tall cell per run, so every line stays level across runs. */}
        <thead>
          <tr className="h-name">
            <th className="c-test" rowSpan={3}>
              <span className="dim">{rows.length === all.length ? `${all.length} tests` : `${rows.length} of ${all.length} tests`}</span>
            </th>
            {runs.map((r) => (
              <th key={r.id} className="c-run">
                <div className="rh-top">
                  <RunName run={r} showKey={keyMatters(r, runs)} />
                  {r.status !== "completed" && <Status status={r.status} done={r.summary.done} total={r.total} />}
                  <button className="btn quiet tiny rh-del" onClick={() => removeRun(r)}>Delete</button>
                </div>
              </th>
            ))}
          </tr>
          <tr className="h-big">
            {runs.map((r) => (
              <th key={r.id} className="c-run">
                <div className="rh-big">
                  <b>{pct(r.summary.success_rate)}</b>
                  <span>success</span>
                  <Strip outcomes={r.summary.outcomes} total={r.total} />
                </div>
              </th>
            ))}
          </tr>
          <tr className="h-facts">
            {runs.map((r) => {
              const s = r.summary;
              return (
                <th key={r.id} className="c-run">
                  <dl className="rh-facts">
                    <div><dt>Accepted</dt><dd>{pct(s.acceptance_rate)}</dd></div>
                    <div><dt>Conformant</dt><dd>{pct(s.conformance_rate)}</dd></div>
                    <div title="Median latency of repeat calls, and of the first call with each schema."><dt>p50 warm / cold</dt><dd>{ms(s.latency_warm_p50)} / {ms(s.latency_cold_p50)}</dd></div>
                  </dl>
                  <div className="rh-notes">
                    {r.config?.extra && (
                      <span className="mono" title={`Request parameters added to every call: ${JSON.stringify(r.config.extra)}`}>
                        {JSON.stringify(r.config.extra)}
                      </span>
                    )}
                    {r.config?.headers && (
                      <span className="mono" title={`Headers added to every request: ${Object.entries(r.config.headers).map(([n, v]) => `${n}: ${v}`).join(", ")}`}>
                        {Object.entries(r.config.headers).map(([n, v]) => `${n}: ${v}`).join(", ")}
                      </span>
                    )}
                    {r.summary.dropped_params?.length > 0 && (
                      <span title="A test or setting asked for this parameter, but the model refuses it, so it was left out.">
                        {r.summary.dropped_params.join(", ")} not sent: refused by this model
                      </span>
                    )}
                  </div>
                </th>
              );
            })}
          </tr>
        </thead>
        <tbody>
          {rows.map((row) => {
            const fam = families[famKey(row)];
            const famHead = fam && !seenFamily.has(famKey(row));
            if (fam) seenFamily.add(famKey(row));
            const dsHead = grouped && !seenDataset.has(row.dataset);
            seenDataset.add(row.dataset);
            return (
              <Fragment key={row.test_id}>
                {dsHead && (
                  <tr className="dsrow">
                    <td className="c-test">
                      <div className="tcell">
                        <b>{row.dataset}</b>
                        <span className="dim">{all.filter((r) => r.dataset === row.dataset).length} tests</span>
                      </div>
                    </td>
                    {runs.map((r) => (
                      <td key={r.id}>
                        <b className="num">{pct(datasetRate(row.dataset, r.id))}</b> <span className="dim">success</span>
                      </td>
                    ))}
                  </tr>
                )}
                {famHead && (
                  <tr className="fam">
                    <td className="c-test">
                      <div className="tcell">
                        <span className="mono">{row.family}</span>
                        <span className="dim">{fam.length} schema variants of one task</span>
                      </div>
                    </td>
                    {runs.map((r) => {
                      const canonical = fam.find((v) => v.variant === "canonical");
                      const best = fam
                        .map((v) => ({ v, x: rate(v.cells[r.id]) }))
                        .filter((b) => b.x !== null)
                        .sort((a, b) => (b.x as number) - (a.x as number))[0];
                      return (
                        <td key={r.id} className="fam-cell">
                          <span className="fam-stat">
                            canonical <b>{pct(canonical ? rate(canonical.cells[r.id]) : null)}</b>
                          </span>
                          <span className="fam-stat dim">
                            best <b>{pct(best?.x)}</b>
                            {best && best.v.variant !== "canonical" ? ` with ${best.v.variant}` : ""}
                          </span>
                        </td>
                      );
                    })}
                  </tr>
                )}
                <tr className={differs(row) ? "diff" : ""}>
                  <td className={`c-test${fam ? " indent" : ""}`}>
                    <div className="tcell">
                    <span className="mono" title={row.test_id}>{fam ? row.variant : row.local_id ?? row.test_id}</span>
                    <span className="tags">
                      {!fam && row.kind !== "task" && <em>{row.kind}</em>}
                      {row.probe && <em>{row.probe.dimension} = {row.probe.value}</em>}
                      {row.expected_outcome !== "pass" && <em>expects {OUTCOME_LABEL[row.expected_outcome].toLowerCase()}</em>}
                      {!row.comparable && runs.length > 1 && (
                        <em className="warn" title="These runs used different versions of this test, or one of them did not include it.">not comparable</em>
                      )}
                      {row.tags.map((t: string) => <em key={t}>{t}</em>)}
                    </span>
                    </div>
                  </td>
                  {runs.map((r) => {
                    const cell: Cell | undefined = row.cells[r.id];
                    const planned: number = row.planned?.[r.id] ?? cell?.n ?? 0;
                    // Trials that have not come back yet: still to run while the run is live, never run if it was cancelled.
                    const todo = Array.from({ length: Math.max(0, planned - (cell?.n ?? 0)) }, (_, k) => <i key={`todo${k}`} className="d todo" />);
                    if (!cell) {
                      return (
                        <td key={r.id}>
                          <span className="cell idle">
                            <span className="dots">{todo}</span>
                            <span className="cell-label">{isActive(r.status) ? "" : "not run"}</span>
                          </span>
                        </td>
                      );
                    }
                    const isSel = sel?.run.id === r.id && sel?.testId === row.test_id;
                    const first = cell.trials.find((t) => !t.success) ?? cell.trials[0];
                    const mixed = new Set(cell.trials.map((t) => t.outcome)).size > 1;
                    return (
                      <td key={r.id}>
                        <button className={`cell${isSel ? " sel" : ""}`} onClick={() => open(first.id)} aria-label={`${row.test_id} on ${r.model}: ${cell.success} of ${cell.n} trials succeeded`}>
                          <span className="dots">
                            {cell.trials.map((t) => (
                              <Dot key={t.id} outcome={t.outcome} title={`Trial ${t.trial + 1}: ${OUTCOME_LABEL[t.outcome]}, ${ms(t.latency_ms)}`} />
                            ))}
                            {todo}
                          </span>
                          <span className={`cell-label${cell.success === cell.n ? "" : " off"}`}>
                            {OUTCOME_LABEL[first.outcome]}
                            {mixed && <small>{cell.success} of {cell.n} succeeded</small>}
                          </span>
                          <span className="cell-ms">{ms(cell.trials.reduce((a, t) => a + t.latency_ms, 0) / cell.n)}</span>
                        </button>
                      </td>
                    );
                  })}
                </tr>
              </Fragment>
            );
          })}
          {rows.length === 0 && (
            <tr>
              <td colSpan={runs.length + 1} className="none">No tests match these filters.</td>
            </tr>
          )}
        </tbody>
      </table>
      </>
      )}

      {selected && sel && <Inspector resultId={selected} trials={sel.trials} run={sel.run} onSelect={open} onClose={() => navigate(link({ view: "tests" }))} />}
    </div>
  );
}
