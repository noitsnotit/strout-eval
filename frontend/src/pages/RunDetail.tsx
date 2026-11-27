import { useEffect, useState } from "react";
import { api, compact, ms, OUTCOME_HELP, OUTCOME_LABEL } from "../api";
import { Code, Dot, Notice, OutcomeName, RunName, Tabs, useEscape } from "../ui";

type Trial = { id: number; trial: number; outcome: string; success: boolean; latency_ms: number; cold: boolean };

function Step({ state, title, note, children }: { state: "ok" | "fail" | "skip"; title: React.ReactNode; note: string; children?: React.ReactNode }) {
  return (
    <li className={`step ${state}`}>
      <i aria-hidden="true" />
      <div>
        <b>{title}</b>
        <span>{note}</span>
        {children}
      </div>
    </li>
  );
}

/** The right-hand panel: everything about one trial of one test on one model. */
export function Inspector({ resultId, trials, run, onSelect, onClose }: { resultId: string; trials: Trial[]; run: any; onSelect: (id: number) => void; onClose: () => void }) {
  const [data, setData] = useState<any>(null);
  const [error, setError] = useState<string | null>(null);
  const [tab, setTab] = useState("Verdict");
  useEscape(onClose);
  useEffect(() => {
    setError(null);
    api.get(`/results/${resultId}`).then(setData).catch((e) => setError(e.message));
  }, [resultId]);

  const r = data?.result;
  const t = data?.test;
  const stages = r?.stages ?? {};
  const stage = (s: any): "ok" | "fail" | "skip" => (s ? (s.ok ? "ok" : "fail") : "skip");

  return (
    <aside className="panel" aria-label="Trial details">
      <header className="panel-head">
        <div className="panel-title">
          <span className="mono">{r?.test_id ?? "…"}</span>
          {run && <RunName run={run} />}
        </div>
        <button className="btn quiet tiny" onClick={onClose} title="Close (Esc)">
          Close
        </button>
      </header>

      <div className="trial-pick" role="group" aria-label="Trials">
        {trials.map((x) => (
          <button key={x.id} className={String(x.id) === resultId ? "on" : ""} aria-pressed={String(x.id) === resultId} onClick={() => onSelect(x.id)}>
            <Dot outcome={x.outcome} />
            Trial {x.trial + 1}
            {x.cold && <small>cold</small>}
          </button>
        ))}
      </div>

      <div className="panel-body">
        {error && <Notice>{error}</Notice>}
        {r && (
          <>
            <div className="verdict">
              <OutcomeName outcome={r.outcome} />
              <span className="dim">
                {r.expected_outcome === "pass"
                  ? OUTCOME_HELP[r.outcome]
                  : `This test expects ${OUTCOME_LABEL[r.expected_outcome].toLowerCase()}, so this ${r.success ? "counts as a success" : "is a failure"}.`}
              </span>
            </div>
            <dl className="facts">
              <div><dt>Latency</dt><dd>{ms(r.latency_ms)}</dd></div>
              <div><dt>Tokens in</dt><dd>{compact(r.input_tokens)}</dd></div>
              <div><dt>Tokens out</dt><dd>{compact(r.output_tokens)}</dd></div>
              <div><dt>Retries</dt><dd>{r.retries}</dd></div>
              <div><dt>HTTP</dt><dd>{r.http_status || "–"}</dd></div>
              <div><dt>Score</dt><dd>{r.score.toFixed(2)}</dd></div>
            </dl>
            {(r.request_id || r.client_request_id || r.earlier_attempts?.length > 0) && (
              <dl className="ids">
                {r.request_id && <Id label="Request ID" hint="The provider's id for this request. Quote it when asking them to look into it." value={r.request_id} />}
                {r.client_request_id && (
                  <Id label="Client request ID" hint="Sent as X-Client-Request-Id. OpenAI can look a request up by it even when no response came back." value={r.client_request_id} />
                )}
                {(r.earlier_attempts ?? []).map((a: any, i: number) => (
                  <Id
                    key={i}
                    label={`Attempt ${i + 1}`}
                    hint={`An earlier request for this trial that was not kept${a.error ? `: ${a.error}` : "."}`}
                    value={a.request_id ?? a.client_request_id}
                    note={`HTTP ${a.http_status || "none"}${a.request_id ? "" : a.client_request_id ? ", client id" : ", no id returned"}`}
                  />
                ))}
              </dl>
            )}
            {r.error && <Notice kind="warn">{r.error}</Notice>}
            {r.dropped_params?.length > 0 && (
              <Notice kind="info">
                {r.dropped_params.join(", ")} was asked for but not sent, because this model refuses it.
              </Notice>
            )}

            <Tabs tabs={["Verdict", "Output", "Test", "Request", "Response"]} value={tab} onChange={setTab} />

            {tab === "Verdict" && (
              <ol className="steps-v">
                <Step state={stage(stages.parse)} title="Parse" note={stages.parse ? (stages.parse.ok ? "The output is JSON." : stages.parse.error) : "Not reached."} />
                <Step
                  state={stage(stages.schema)}
                  title="Sent schema"
                  note={stages.schema ? (stages.schema.ok ? "The output matches the schema that was sent." : `${stages.schema.errors.length} violation(s).`) : "Not reached."}
                >
                  {stages.schema?.errors?.length > 0 && <Code value={stages.schema.errors.join("\n")} />}
                </Step>
                {t?.grading?.validate_against && (
                  <Step
                    state={stage(stages.constraints)}
                    title="Original constraints"
                    note={
                      stages.constraints
                        ? stages.constraints.ok
                          ? "The output also honours the constraints the sent schema dropped."
                          : `${stages.constraints.errors.length} violation(s).`
                        : "Not reached."
                    }
                  >
                    {stages.constraints?.errors?.length > 0 && <Code value={stages.constraints.errors.join("\n")} />}
                  </Step>
                )}
                {(stages.checks ?? []).map((c: any) => (
                  <Step
                    key={c.id}
                    state={c.status ? "skip" : c.passed ? "ok" : "fail"}
                    title={<>{c.id} <small>{c.type}</small></>}
                    note={c.status ? c.reason ?? c.judge?.reason ?? "Skipped." : `${c.passed ? "Passed" : "Failed"}, score ${Number(c.score).toFixed(2)}.`}
                  >
                    {c.type === "exact" && !c.passed && !c.status && (
                      <div className="pair">
                        <Code label="Expected" value={c.expected} />
                        <Code label="Actual" value={c.actual} empty="Missing." />
                      </div>
                    )}
                    {c.diffs?.length > 0 && (
                      <table className="diffs">
                        <thead>
                          <tr><th>Path</th><th>Expected</th><th>Actual</th><th>Rule</th></tr>
                        </thead>
                        <tbody>
                          {c.diffs.map((d: any, i: number) => (
                            <tr key={i}>
                              <td>{d.path}</td>
                              <td>{JSON.stringify(d.expected) ?? "absent"}</td>
                              <td>{JSON.stringify(d.actual) ?? "absent"}</td>
                              <td>{d.match}</td>
                            </tr>
                          ))}
                        </tbody>
                      </table>
                    )}
                    {c.detail && !c.passed && <Code value={c.detail} />}
                    {c.judge?.verdict && (
                      <blockquote className="judge">
                        <p>{c.judge.verdict.explanation ?? c.judge.verdict.reasoning}</p>
                        <footer>
                          {c.judge.judge}: {c.judge.verdict.verdict ?? `score ${c.judge.verdict.score}`}
                        </footer>
                      </blockquote>
                    )}
                  </Step>
                ))}
              </ol>
            )}
            {tab === "Output" && (
              <div className="stack">
                <Code label="Parsed output" value={r.output?.output} empty="No structured output." />
                {r.output?.tool_calls?.length > 0 && <Code label="Tool calls" value={r.output.tool_calls} />}
                <Code label="Raw text" value={r.output?.text} empty="The response had no text." />
              </div>
            )}
            {tab === "Test" && t && (
              <div className="stack">
                <Code label="Input" value={t.input} />
                {t.output_schema && <Code label="Output schema, as sent" value={t.output_schema} />}
                {t.tools && <Code label="Tools, as sent" value={t.tools} />}
                <Code label="Grading" value={t.grading} empty="Conformance only: this test has no checks." />
              </div>
            )}
            {tab === "Request" && <Code label="What was sent (the API key is not stored)" value={r.request} />}
            {tab === "Response" && <Code label="Raw provider response" value={r.response} />}
          </>
        )}
      </div>
    </aside>
  );
}

/** An id to copy and hand to the provider. */
function Id({ label, hint, value, note }: { label: string; hint: string; value?: string | null; note?: string }) {
  const [copied, setCopied] = useState(false);
  return (
    <div title={hint}>
      <dt>{label}</dt>
      <dd>
        {value ? <span className="mono">{value}</span> : <span className="dim">–</span>}
        {note && <small>{note}</small>}
        {value && (
          <button
            className="btn quiet tiny"
            onClick={() => navigator.clipboard?.writeText(value).then(() => { setCopied(true); window.setTimeout(() => setCopied(false), 1200); })}
          >
            {copied ? "Copied" : "Copy"}
          </button>
        )}
      </dd>
    </div>
  );
}
