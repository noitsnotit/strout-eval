import { useState } from "react";
import { api, ago, compact, isActive, ms, pct } from "../api";
import { Empty, keyMatters, navigate, Notice, RunName, Status, Strip, usePolling } from "../ui";

/** Home: every evaluation (one dataset, one or more models started together), newest first. */
export function Runs() {
  const { data: runs, error, reload } = usePolling<any[]>(
    () => api.get("/runs"),
    (d) => !!d?.some((r) => isActive(r.status)),
  );
  const [picked, setPicked] = useState<string[]>([]);
  const toggle = (id: string) => setPicked((p) => (p.includes(id) ? p.filter((x) => x !== id) : [...p, id]));

  const groups: { id: string; runs: any[] }[] = [];
  for (const r of runs ?? []) {
    const g = groups.find((x) => x.id === r.group_id);
    if (g) g.runs.push(r);
    else groups.push({ id: r.group_id, runs: [r] });
  }

  const removeGroup = async (g: { id: string; runs: any[] }) => {
    if (!window.confirm(`Delete this evaluation and its ${g.runs.length} ${g.runs.length === 1 ? "run" : "runs"}?`)) return;
    await Promise.all(g.runs.map((r) => api.del(`/runs/${r.id}`)));
    setPicked((p) => p.filter((id) => !g.runs.some((r) => r.id === id)));
    reload();
  };

  return (
    <div className="page">
      <div className="head">
        <h1>Evaluations</h1>
        <span className="dim">{groups.length > 0 && `${groups.length} total`}</span>
      </div>
      {error && <Notice>{error}</Notice>}

      {runs && groups.length === 0 && (
        <Empty title="No evaluations yet">
          <p>An evaluation runs one dataset against one or more models and grades every response.</p>
          <ol className="steps">
            <li>
              <a href="#/providers">Add an API key</a> for OpenAI or Anthropic.
            </li>
            <li>
              <a href="#/new">Start an evaluation</a> with the built-in example dataset.
            </li>
          </ol>
        </Empty>
      )}

      {groups.length > 0 && (
        <div className="evals">
          <div className="evals-cols" aria-hidden="true">
            <span />
            <span>Model</span>
            <span>Outcomes</span>
            <span className="r">Success</span>
            <span className="r">Accepted</span>
            <span className="r">Warm p50</span>
            <span className="r">Tokens</span>
            <span />
          </div>
          {groups.map((g) => {
            const first = g.runs[0];
            const live = g.runs.some((r) => isActive(r.status));
            return (
              <section className="eval" key={g.id}>
                <div className="eval-head">
                  <a href={`#/eval/${g.id}`}>
                    <b>{first.dataset_name}</b>
                    <span className="dim">
                      {g.runs.length} {g.runs.length === 1 ? "run" : "runs"}, {first.config?.settings?.trials ?? "?"} trials, {ago(first.created_at)}
                    </span>
                  </a>
                  {live && <span className="status st-running"><i />running</span>}
                  <button className="btn quiet tiny" onClick={() => removeGroup(g)}>
                    Delete
                  </button>
                </div>
                {g.runs.map((r) => {
                  const s = r.summary;
                  return (
                    <div className="eval-run" key={r.id} onClick={() => navigate(`/eval/${g.id}`)}>
                      <span onClick={(e) => e.stopPropagation()}>
                        <input type="checkbox" aria-label={`Select ${r.model} to compare`} checked={picked.includes(r.id)} onChange={() => toggle(r.id)} />
                      </span>
                      <span className="eval-model">
                        <RunName run={r} showKey={keyMatters(r, g.runs)} />
                        {r.status !== "completed" && <Status status={r.status} done={s.done} total={r.total} />}
                      </span>
                      <Strip outcomes={s.outcomes} total={r.total} />
                      <span className="r num strong">{pct(s.success_rate)}</span>
                      <span className="r num">{pct(s.acceptance_rate)}</span>
                      <span className="r num">{ms(s.latency_warm_p50)}</span>
                      <span className="r num dim">{compact(s.input_tokens + s.output_tokens)}</span>
                      <span className="r" onClick={(e) => e.stopPropagation()}>
                        {isActive(r.status) && (
                          <button className="btn quiet tiny" onClick={() => api.post(`/runs/${r.id}/cancel`).then(reload)}>
                            Cancel
                          </button>
                        )}
                      </span>
                    </div>
                  );
                })}
              </section>
            );
          })}
        </div>
      )}

      {picked.length > 0 && (
        <div className="floatbar" role="status">
          <span>
            {picked.length} {picked.length === 1 ? "run" : "runs"} selected
          </span>
          <button className="btn quiet" onClick={() => setPicked([])}>
            Clear
          </button>
          <button className="btn primary" disabled={picked.length < 2} onClick={() => navigate(`/compare?runs=${picked.join(",")}`)}>
            Compare side by side
          </button>
        </div>
      )}
    </div>
  );
}
