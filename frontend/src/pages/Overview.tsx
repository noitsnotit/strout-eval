import { Fragment, ReactNode, useState } from "react";
import { api, compact, isActive, ms, OUTCOMES, OUTCOME_HELP, OUTCOME_LABEL, pct } from "../api";
import { axisCount, axisMs, Line, LineChart, MAX_SERIES, runColor, Swatch } from "../charts";
import { Dot, Empty, keyMatters, Notice, RunName, Segmented, Status, Strip, usePolling } from "../ui";

/**
 * Which tests a comparison counts.
 * - all: everything each run was given. Honest about coverage, unfair for speed: a run that was refused the
 *   hard schemas only timed the easy ones.
 * - answered: only tests where every run got an answer from the model. Same work for every run.
 * - passed: only tests every run got right on every trial. Speed and tokens at equal quality.
 * The numbers come from /api/overview (backend/src/overview.rs), the same ones `strout-eval compare` prints.
 */
export type Basis = "all" | "answered" | "passed";
export type Filters = { q?: string; kind?: string; dataset?: string; diffOnly?: boolean; basis?: Basis };

export const BASIS_LABEL: Record<Basis, string> = { all: "All tests", answered: "Answered by every run", passed: "Passed by every run" };

/** Does a row of /api/compare belong to this basis? */
export const inBasis = (row: any, basis: Basis) => basis === "all" || (basis === "answered" ? row.answered_by_all : row.passed_by_all);

type Window = { calls: number; answered: number; input_tokens: number; output_tokens: number; p50: number | null; p90: number | null; p99: number | null };

const whole = (x: number) => Math.round(x).toLocaleString("en-US");
/** A number with its sign, where a value that rounds to zero carries none. */
const signed = (x: number, digits = 0) => {
  const shown = Math.abs(x).toFixed(digits);
  return `${Number(shown) === 0 ? "" : x > 0 ? "+" : "−"}${shown}`;
};
const dur = (x: number | null) =>
  x === null
    ? "–"
    : x < 60_000
      ? `${(x / 1000).toFixed(1)} s`
      : x < 3_600_000
        ? `${Math.floor(x / 60_000)} min ${Math.round((x % 60_000) / 1000)} s`
        : `${Math.floor(x / 3_600_000)} h ${Math.round((x % 3_600_000) / 60_000)} min`;

function Section({ title, note, right, children }: { title: string; note?: ReactNode; right?: ReactNode; children: ReactNode }) {
  return (
    <section className="ov-sec">
      <div className="ov-head">
        <h2>{title}</h2>
        {note && <p>{note}</p>}
        {right && <span className="grow" />}
        {right}
      </div>
      {children}
    </section>
  );
}

type ScoreRow = {
  label: string;
  hint: string;
  values: (number | null)[];
  text: (v: number, i: number) => string;
  better: "high" | "low" | null;
  /** unit: the value is a share of 1. max: bars are scaled to the largest value in the row. */
  scale: "unit" | "max";
  diff: "pts" | "pct" | "count";
};

/**
 * The evaluation at a glance: how the runs compare, on what, and how they behaved while running.
 * `show` opens the Tests tab with a filter, so every figure here leads to the tests behind it.
 */
export function Overview({ query, runs: every, show }: { query: string; runs: any[]; show: (f: Filters) => void }) {
  const runs = every.slice(0, MAX_SERIES);
  const many = runs.length > 1;
  const two = runs.length === 2;
  const live = runs.some((r) => isActive(r.status));

  // Until someone chooses, the backend compares like for like whenever the runs did not all answer the same tests.
  const [choice, setChoice] = useState<Basis | null>(null);
  const scope = every.length > runs.length ? `runs=${runs.map((r) => r.id).join(",")}` : query;
  const { data: o, error } = usePolling<any>(() => api.get(`/overview?${scope}&basis=${choice ?? "auto"}`), () => live, [scope, choice, live]);
  const [hover, setHover] = useState<number | null>(null);
  const [asTable, setAsTable] = useState(false);

  if (error && !o) return <Notice>{error}</Notice>;
  if (!o || o.runs.length !== runs.length) return <p className="dim">Loading…</p>;
  if (!o.stats.some((s: any) => s.calls) && !o.coverage.some((c: any) => c.tests)) {
    return (
      <Empty title="No results yet">
        <p className="dim">The comparison fills in as calls finish. The Tests tab shows each test as it runs.</p>
      </Empty>
    );
  }

  const basis: Basis = o.basis;
  const counts: Record<Basis, number> = o.counts;
  const stats: any[] = o.stats;
  const cover: any[] = o.coverage;
  const names: string[] = o.runs.map((r: any) => r.label);
  const time: { n: number; width_ms: number; span_ms: number; runs: { last: number; windows: Window[] }[] } | null = o.time;
  const scopedCount = counts[basis];

  const RunKey = ({ i }: { i: number }) => (
    <span className="rk">
      <Swatch i={i} />
      <RunName run={runs[i]} showKey={keyMatters(runs[i], runs)} />
    </span>
  );

  const groups: { label: string; note?: string; rows: ScoreRow[] }[] = [
    {
      label: "Coverage",
      note: basis === "all" ? undefined : "always counts every test",
      rows: [
        {
          label: "Tests answered",
          hint: "Tests where the provider accepted the schema and the model produced an output, out of the tests that expect one.",
          values: cover.map((c) => c.answered_share),
          text: (_, i) => `${cover[i].answered} of ${cover[i].tests}`,
          better: "high", scale: "unit", diff: "pts",
        },
        {
          label: "Schemas rejected",
          hint: "Tests the provider refused before generating anything, on every trial.",
          values: cover.map((c) => (c.tests ? c.rejected : null)),
          text: (v) => whole(v),
          better: "low", scale: "max", diff: "count",
        },
        ...(many
          ? [{
              label: "Answered by this run only",
              hint: "Tests this run answered and no other run did.",
              values: cover.map((c) => (c.tests ? c.only : null)),
              text: (v: number) => whole(v),
              better: "high" as const, scale: "max" as const, diff: "count" as const,
            }]
          : []),
      ],
    },
    {
      label: "Results",
      rows: [
        {
          label: "Success",
          hint: "Calls that ended in the outcome their test expects.",
          values: stats.map((s) => s.success),
          text: (v) => pct(v, 1),
          better: "high", scale: "unit", diff: "pts",
        },
        {
          label: "Conformant output",
          hint: "Of the calls that were answered: the output parsed and matched the schema that was sent.",
          values: stats.map((s) => s.conformant),
          text: (v) => pct(v, 1),
          better: "high", scale: "unit", diff: "pts",
        },
        {
          label: "Tests passing every trial",
          hint: "Tests where no trial failed.",
          values: stats.map((s) => s.clean_share),
          text: (_, i) => `${stats[i].clean} of ${stats[i].tests}`,
          better: "high", scale: "unit", diff: "pts",
        },
      ],
    },
    {
      label: "Latency",
      note: "answered calls",
      rows: [
        { label: "p50", hint: "Half of the answered calls finished within this time.", values: stats.map((s) => s.p50), text: ms, better: "low", scale: "max", diff: "pct" },
        { label: "p90", hint: "Nine in ten answered calls finished within this time.", values: stats.map((s) => s.p90), text: ms, better: "low", scale: "max", diff: "pct" },
        { label: "p99", hint: "All but one in a hundred answered calls finished within this time.", values: stats.map((s) => s.p99), text: ms, better: "low", scale: "max", diff: "pct" },
        { label: "First call per schema, p50", hint: "The first trial of each test, when the provider has not seen the schema yet.", values: stats.map((s) => s.cold_p50), text: ms, better: "low", scale: "max", diff: "pct" },
        { label: "Repeat calls, p50", hint: "Later trials of each test, when the provider may have the schema cached.", values: stats.map((s) => s.warm_p50), text: ms, better: "low", scale: "max", diff: "pct" },
      ],
    },
    ...(["output", "input"] as const).map((side) => ({
      label: side === "output" ? "Output tokens" : "Input tokens",
      note: "per answered call",
      rows: [
        { label: "Mean", hint: side === "output" ? "Mean output tokens of an answered call." : "Mean input tokens of an answered call. Providers count the schema differently.", key: `${side}_per_call` },
        { label: "p50", hint: "Half of the answered calls used this many tokens or fewer.", key: `${side}_p50` },
        { label: "p90", hint: "Nine in ten answered calls used this many tokens or fewer.", key: `${side}_p90` },
        { label: "p99", hint: "All but one in a hundred answered calls used this many tokens or fewer.", key: `${side}_p99` },
      ].map((r): ScoreRow => ({ label: r.label, hint: r.hint, values: stats.map((s) => s[r.key]), text: whole, better: null, scale: "max", diff: "pct" })),
    })),
    {
      label: "Totals",
      rows: [
        { label: "Tokens, input and output", hint: "Input and output tokens of every call counted here.", values: stats.map((s) => s.tokens), text: compact, better: null, scale: "max", diff: "pct" },
        { label: "Run time", hint: "From the first request to the last result, over every test, with the parallelism and rate limit of this evaluation.", values: stats.map((s) => s.run_ms), text: dur, better: null, scale: "max", diff: "pct" },
      ],
    },
  ];

  const difference = (row: ScoreRow) => {
    const [a, b] = row.values;
    if (a === null || b === null) return "–";
    if (a === b) return "same";
    if (row.diff === "pts") return `${signed((a - b) * 100, 1)} pts`;
    if (row.diff === "count") return signed(a - b);
    return b ? `${signed(((a - b) / b) * 100)}%` : "–";
  };

  const left = counts.all - scopedCount;
  const stamp = (t: number) => (time && time.span_ms >= 120_000 ? `${Math.floor(t / 60_000)}:${String(Math.floor((t % 60_000) / 1000)).padStart(2, "0")}` : `${(t / 1000).toFixed(1)}s`);
  const windowLabel = (i: number) => (time ? `${stamp(i * time.width_ms)} to ${stamp((i + 1) * time.width_ms)}` : "");
  const mids = time ? Array.from({ length: time.n }, (_, i) => (i + 0.5) * time.width_ms) : [];
  const ends = time ? Array.from({ length: time.n }, (_, i) => (i + 1) * time.width_ms) : [];
  const perWindow = (pick: (w: Window) => number | null, summary: (i: number) => string): Line[] =>
    time
      ? runs.map((r, i) => ({
          id: r.id, label: names[i], slot: i, summary: summary(i),
          ys: time.runs[i].windows.map(pick),
          notes: time.runs[i].windows.map((w) => (w.answered ? `${w.answered} ${w.answered === 1 ? "call" : "calls"}` : null)),
        }))
      : [];
  const running = (pick: (w: Window) => number): Line[] =>
    time
      ? runs.map((r, i) => {
          let sum = 0;
          const ys = time.runs[i].windows.map((w, k) => ((sum += pick(w)), k <= time.runs[i].last ? sum : null));
          return { id: r.id, label: names[i], slot: i, summary: compact(sum), ys };
        })
      : [];
  const chart = { xMax: time?.span_ms ?? 0, windowLabel, hover, onHover: setHover };

  return (
    <div className="ov">
      {every.length > runs.length && (
        <Notice kind="info">This overview compares the first {runs.length} of {every.length} runs. The Tests tab lists all of them.</Notice>
      )}

      {many && (
        <div className="basis">
          <div className="bar">
            <span className="dim">Compare on</span>
            <Segmented
              label="Which tests the comparison counts"
              value={basis}
              onChange={(b) => setChoice(b)}
              options={(["all", "answered", "passed"] as Basis[]).map((b) => ({ value: b, label: <>{BASIS_LABEL[b]}<b>{counts[b]}</b></> }))}
            />
          </div>
          <p className="dim prose">
            {basis === "all" &&
              (counts.answered < counts.all
                ? `Each run is measured on everything it ran. The runs did not all answer the same tests, so results, latency and tokens cover different work for each: a run that was refused a hard schema never had to time it. Pick "${BASIS_LABEL.answered}" to compare like for like.`
                : "Every run answered the same tests, so all figures cover the same work.")}
            {basis === "answered" &&
              `Results, latency and tokens count only the ${counts.answered} tests where every run got an answer from the model, so each run is measured on the same work. `}
            {basis === "passed" &&
              `Results, latency and tokens count only the ${counts.passed} tests every run passed on every trial: speed and token use at equal quality. `}
            {basis !== "all" &&
              (live
                ? `${left} ${left === 1 ? "test is" : "tests are"} left out for now, most of them because a run has not reached them yet.`
                : `${left} ${left === 1 ? "test is" : "tests are"} left out, and still ${left === 1 ? "counts" : "count"} under Coverage.`)}
          </p>
        </div>
      )}

      <section className="ov-sec">
        <table className={`score${many ? "" : " solo"}`}>
          <thead>
            <tr>
              <th className="sc-m">
                <h2>Scorecard</h2>
              </th>
              {runs.map((r, i) => (
                <th key={r.id}>
                  <div className="sc-run">
                    <RunKey i={i} />
                    {r.status !== "completed" && <Status status={r.status} done={r.summary.done} total={r.total} />}
                  </div>
                </th>
              ))}
              {two && <th className="sc-d" title={`${names[0]} minus ${names[1]}`}>Difference</th>}
            </tr>
          </thead>
          <tbody>
            {groups.map((g) => (
              <Fragment key={g.label}>
                <tr className="sc-g">
                  <th colSpan={runs.length + (two ? 2 : 1)}>
                    {g.label}
                    {g.note && <span>{g.note}</span>}
                  </th>
                </tr>
                {g.rows.map((row) => {
                  const present = row.values.filter((v): v is number => v !== null && v !== undefined);
                  const max = Math.max(0, ...present);
                  // Only call a winner when the gap is worth the name: a point for shares, a twentieth for the rest.
                  const spread = present.length > 1 ? Math.max(...present) - Math.min(...present) : 0;
                  const clear = row.scale === "unit" ? spread >= 0.01 : row.diff === "count" ? spread > 0 : max > 0 && spread / max >= 0.05;
                  const best = row.better && clear ? (row.better === "high" ? Math.max(...present) : Math.min(...present)) : null;
                  return (
                    <tr key={row.label}>
                      <th scope="row" title={row.hint}>{row.label}</th>
                      {row.values.map((v, i) => (
                        <td key={runs[i].id} className={v !== null && v === best ? "best" : ""}>
                          {v === null || v === undefined ? (
                            <span className="dim">–</span>
                          ) : (
                            <div className="sc-cell">
                              <span className="num">{row.text(v, i)}</span>
                              {/* A lone run has nothing to be measured against, so only shares of a whole get a bar. */}
                              <span className={`sc-track ${row.scale}`} hidden={!many && row.scale === "max"}>
                                <i style={{ width: `${Math.min(1, Math.max(0, row.scale === "unit" ? v : max ? v / max : 0)) * 100}%`, background: runColor(i) }} />
                              </span>
                            </div>
                          )}
                        </td>
                      ))}
                      {two && <td className="sc-d num">{difference(row)}</td>}
                    </tr>
                  );
                })}
              </Fragment>
            ))}
          </tbody>
        </table>
        {many && (
          <p className="dim sc-foot">
            The better figure in a row is in white when the gap is at least one point for shares or 5% for times. Token rows are not ranked: fewer tokens is cheaper, not better.
          </p>
        )}
      </section>

      {scopedCount === 0 ? (
        <Empty title="No test fits this comparison yet">
          <p className="dim">No test has {basis === "passed" ? "been passed by" : "an answer from"} every run so far.</p>
        </Empty>
      ) : (
        <>
          <div className={`ov-two${many ? "" : " one"}`}>
            {many && (
              <Section title="Head to head" note="The same test, run against run.">
                <div className="duels">
                  {(o.pairs as any[]).map((d) => {
                    const [i, j] = [d.a as number, d.b as number];
                    const tied = d.both_pass + d.both_fail + d.mixed;
                    const p: number | null = d.p_value;
                    return (
                      <div className="duel" key={`${i}-${j}`}>
                        <div className="duel-row">
                          <span className="duel-what">Better result</span>
                          <span className="duel-side"><Swatch i={i} /><b className="num">{d.a_better}</b><span className="dim">{names[i]}</span></span>
                          <Tug left={d.a_better} mid={tied} right={d.b_better} li={i} ri={j} label={`${names[i]} ahead on ${d.a_better} tests, ${names[j]} ahead on ${d.b_better}, ${tied} the same`} />
                          <span className="duel-side r"><span className="dim">{names[j]}</span><b className="num">{d.b_better}</b><Swatch i={j} /></span>
                        </div>
                        <p className="duel-note dim">
                          {tied} {tied === 1 ? "test" : "tests"} the same ({d.both_pass} both always succeed, {d.both_fail} both always fail{d.mixed ? `, ${d.mixed} mixed` : ""}).{" "}
                          {p !== null && (p < 0.05 ? "A split this lopsided is unlikely to be chance" : "A split like this could be chance")}
                          {p !== null && ` (sign test, p ${p < 0.001 ? "< 0.001" : `= ${p.toFixed(p < 0.1 ? 3 : 2)}`}).`}
                        </p>
                        {d.paired > 0 && (
                          <>
                            <div className="duel-row">
                              <span className="duel-what">Faster</span>
                              <span className="duel-side"><Swatch i={i} /><b className="num">{d.a_faster}</b><span className="dim">{names[i]}</span></span>
                              <Tug left={d.a_faster} mid={d.paired - d.a_faster - d.b_faster} right={d.b_faster} li={i} ri={j} label={`${names[i]} faster on ${d.a_faster} tests, ${names[j]} faster on ${d.b_faster}`} />
                              <span className="duel-side r"><span className="dim">{names[j]}</span><b className="num">{d.b_faster}</b><Swatch i={j} /></span>
                            </div>
                            <p className="duel-note dim">
                              Median latency of each test, over the {d.paired} tests both answered.{" "}
                              {d.latency_ratio !== null && (
                                <>
                                  On a typical test {names[i]} takes <b className="num">{d.latency_ratio.toFixed(2)}×</b> as long as {names[j]}.
                                </>
                              )}
                            </p>
                          </>
                        )}
                      </div>
                    );
                  })}
                </div>
                <button className="btn" onClick={() => show({ diffOnly: true, basis })}>Show the tests where results differ</button>
              </Section>
            )}

            <Section title="Where calls stopped" note="Each call ends at the first stage of the pipeline that fails.">
              <table className="stops">
                <thead>
                  <tr>
                    <th />
                    {runs.map((r, i) => (
                      <th key={r.id}>
                        <span className="rk" title={names[i]}><Swatch i={i} /><span className="mono">{r.model}</span></span>
                        <Strip outcomes={stats[i].outcomes} />
                      </th>
                    ))}
                  </tr>
                </thead>
                <tbody>
                  {OUTCOMES.filter((oc) => stats.some((s) => s.outcomes[oc])).map((oc) => (
                    <tr key={oc}>
                      <th scope="row" title={OUTCOME_HELP[oc]}><Dot outcome={oc} />{OUTCOME_LABEL[oc]}</th>
                      {runs.map((r, i) => {
                        const n = stats[i].outcomes[oc] ?? 0;
                        return (
                          <td key={r.id} className="num">
                            {n ? <><b>{whole(n)}</b><span className="dim">{pct(n / (stats[i].calls || 1), 1)}</span></> : <span className="dim">–</span>}
                          </td>
                        );
                      })}
                    </tr>
                  ))}
                </tbody>
              </table>
            </Section>
          </div>

          {time && (
            <>
              <Section
                title="Latency over the run"
                note={`Percentiles of the answered calls that finished in each of ${time.n} equal windows. Time counts from each run's own start. The first trial of every test runs first, so the early part of a run is the calls with no cached schema.`}
                right={<Segmented label="Show as" value={asTable ? "table" : "charts"} onChange={(v) => setAsTable(v === "table")} options={[{ value: "charts", label: "Charts" }, { value: "table", label: "Table" }]} />}
              >
                {many && (
                  <div className="ov-legend">
                    {runs.map((r, i) => <RunKey key={r.id} i={i} />)}
                  </div>
                )}
                {asTable ? (
                  <div className="scroll-x">
                    <table className="windows">
                      <thead>
                        <tr>
                          <th rowSpan={2}>Window</th>
                          {runs.map((r, i) => <th key={r.id} colSpan={6} className="grp"><RunKey i={i} /></th>)}
                        </tr>
                        <tr>
                          {runs.map((r) => (
                            <Fragment key={r.id}>
                              <th className="grp num">Calls</th><th className="num">p50</th><th className="num">p90</th><th className="num">p99</th><th className="num">Output tokens</th><th className="num">Input tokens</th>
                            </Fragment>
                          ))}
                        </tr>
                      </thead>
                      <tbody>
                        {Array.from({ length: time.n }, (_, k) => (
                          <tr key={k}>
                            <th scope="row" className="num">{windowLabel(k)}</th>
                            {runs.map((r, i) => {
                              const w = time.runs[i].windows[k];
                              return (
                                <Fragment key={r.id}>
                                  <td className="num grp">{w.calls || "–"}</td>
                                  <td className="num">{ms(w.p50)}</td>
                                  <td className="num">{ms(w.p90)}</td>
                                  <td className="num">{ms(w.p99)}</td>
                                  <td className="num">{w.calls ? whole(w.output_tokens) : "–"}</td>
                                  <td className="num">{w.calls ? whole(w.input_tokens) : "–"}</td>
                                </Fragment>
                              );
                            })}
                          </tr>
                        ))}
                      </tbody>
                    </table>
                  </div>
                ) : (
                  <div className="charts">
                    <LineChart title="p50" hint="The median call in each window." {...chart} xs={mids} lines={perWindow((w) => w.p50, (i) => ms(stats[i].p50))} axis={axisMs} format={ms} />
                    <LineChart title="p90" hint="Nine in ten calls of the window finished within this time." {...chart} xs={mids} lines={perWindow((w) => w.p90, (i) => ms(stats[i].p90))} axis={axisMs} format={ms} />
                    <LineChart title="p99" hint="Close to the slowest call of each window, since a window holds few calls." {...chart} xs={mids} lines={perWindow((w) => w.p99, (i) => ms(stats[i].p99))} axis={axisMs} format={ms} />
                  </div>
                )}
              </Section>

              {!asTable && (
                <Section title="Tokens over the run" note="Running totals climb as calls finish, and a line stops where its run ended. The third chart is the mean of each window.">
                  <div className="charts">
                    <LineChart title="Output tokens, running total" {...chart} xs={ends} fromZero lines={running((w) => w.output_tokens)} axis={axisCount} format={whole} />
                    <LineChart title="Input tokens, running total" {...chart} xs={ends} fromZero lines={running((w) => w.input_tokens)} axis={axisCount} format={whole} />
                    <LineChart
                      title="Output tokens per call"
                      {...chart}
                      xs={mids}
                      lines={perWindow((w) => (w.answered ? w.output_tokens / w.answered : null), (i) => (stats[i].output_per_call === null ? "–" : whole(stats[i].output_per_call)))}
                      axis={axisCount}
                      format={whole}
                    />
                  </div>
                </Section>
              )}
            </>
          )}

          <Breakdown o={o} runs={runs} names={names} basis={basis} show={show} />
        </>
      )}

      <Limits o={o} runs={runs} show={show} RunKey={RunKey} />
    </div>
  );
}

/** One whole split three ways: the left run's share, the undecided middle, the right run's share. */
function Tug({ left, mid, right, li, ri, label }: { left: number; mid: number; right: number; li: number; ri: number; label: string }) {
  return (
    <span className="tug" role="img" aria-label={label} title={label}>
      {left > 0 && <i style={{ flexGrow: left, background: runColor(li) }} />}
      {mid > 0 && <i className="same" style={{ flexGrow: mid }} />}
      {right > 0 && <i style={{ flexGrow: right, background: runColor(ri) }} />}
    </span>
  );
}

/** A rate per dataset, kind or tag, one bar per run, widest gap first: where the runs part ways. */
function Breakdown({ o, runs, names, basis, show }: { o: any; runs: any[]; names: string[]; basis: Basis; show: (f: Filters) => void }) {
  const many = runs.length > 1;
  const dims: { value: string; label: string }[] = o.dimensions;
  const [metric, setMetric] = useState<"success" | "coverage">("success");
  const [byChoice, setBy] = useState<string | null>(null);
  const [open, setOpen] = useState(false);
  const by = byChoice && dims.some((d) => d.value === byChoice) ? byChoice : dims[0]?.value;
  if (!by) return null;

  const list: { name: string; short: string; tests: number; rates: (number | null)[]; gap: number; lead: number | null }[] = o.breakdown[metric][by] ?? [];
  const shown = open ? list : list.slice(0, 12);
  const pick = (name: string) => show({ ...(by === "dataset" ? { dataset: name } : by === "kind" ? { kind: name } : { q: name }), basis: metric === "success" ? basis : "all" });
  const order = many ? "Widest gap first." : "Lowest first.";

  return (
    <Section
      title={many ? "Where the runs differ" : "Where it does worst"}
      note={
        metric === "success"
          ? `Share of calls that succeeded${basis === "all" ? "" : `, on the tests every run ${basis === "answered" ? "answered" : "passed"}`}. ${order}`
          : `Share of tests that got an answer, over every test that expects one. ${order}`
      }
    >
      <div className="bar">
        <Segmented label="Measure" value={metric} onChange={setMetric} options={[{ value: "success", label: "Success" }, { value: "coverage", label: "Coverage" }]} />
        <Segmented label="Group by" value={by} onChange={(v) => { setBy(v); setOpen(false); }} options={dims} />
      </div>
      <table className="brk">
        <thead>
          <tr>
            <th>{dims.find((d) => d.value === by)?.label}</th>
            <th className="num">Tests</th>
            <th />
            {runs.map((r, i) => (
              <th key={r.id} className="num" title={names[i]}>
                <span className="rk"><Swatch i={i} /><span className="mono">{r.model}</span></span>
              </th>
            ))}
            {many && <th className="num">Gap</th>}
          </tr>
        </thead>
        <tbody>
          {shown.map((g) => (
            <tr key={g.name} onClick={() => pick(g.name)}>
              <th scope="row">
                <button className="plain mono" onClick={(e) => { e.stopPropagation(); pick(g.name); }} title="Show these tests">{g.short}</button>
              </th>
              <td className="num dim">{g.tests}</td>
              <td className="brk-bars">
                <span className="bars" role="img" aria-label={g.rates.map((x, i) => `${names[i]} ${pct(x)}`).join(", ")}>
                  {g.rates.map((x, i) => <i key={i} style={{ width: `${(x ?? 0) * 100}%`, background: runColor(i) }} />)}
                </span>
              </td>
              {g.rates.map((x, i) => <td key={i} className={`num${g.lead === i ? " best" : ""}`}>{pct(x)}</td>)}
              {many && (
                <td className="num brk-gap">
                  {g.lead !== null ? <><Swatch i={g.lead} />{`+${(g.gap * 100).toFixed(0)}`}</> : <span className="dim">–</span>}
                </td>
              )}
            </tr>
          ))}
        </tbody>
      </table>
      {list.length > 12 && (
        <button className="btn quiet disclosure" onClick={() => setOpen(!open)}>{open ? "Show the first 12" : `Show all ${list.length}`}</button>
      )}
    </Section>
  );
}

/** For each limit a dataset probes: how far up the ladder each run got. */
function Limits({ o, runs, show, RunKey }: { o: any; runs: any[]; show: (f: Filters) => void; RunKey: (p: { i: number }) => JSX.Element }) {
  const ladders: { dimension: string; rungs: unknown[]; runs: { best: unknown; states: (string | null)[] }[] }[] = o.limits;
  if (!ladders.length) return null;
  const say = (v: unknown) => (typeof v === "number" ? v.toLocaleString("en-US") : String(v));

  return (
    <Section title="Limits" note="Each limit is probed with a ladder of growing schemas. The number is the largest value that passed every trial; the squares are the rungs from smallest to largest.">
      <table className="limits">
        <thead>
          <tr>
            <th>Limit</th>
            <th className="num">Largest tried</th>
            {runs.map((r, i) => <th key={r.id}><RunKey i={i} /></th>)}
          </tr>
        </thead>
        <tbody>
          {ladders.map((l) => (
            <tr key={l.dimension} onClick={() => show({ q: `limit/${l.dimension}/` })}>
              <th scope="row">
                <button className="plain mono" onClick={(e) => { e.stopPropagation(); show({ q: `limit/${l.dimension}/` }); }} title="Show these tests">{l.dimension}</button>
              </th>
              <td className="num dim">{say(l.rungs[l.rungs.length - 1])}</td>
              {runs.map((run, i) => {
                const mine = l.runs[i];
                const any = mine.states.some((s) => s !== null);
                return (
                  <td key={run.id}>
                    <span className="lim">
                      <b className="num">{!any ? "–" : mine.best === null ? "none" : say(mine.best)}</b>
                      <span className="dots">
                        {mine.states.map((s, k) =>
                          s ? <Dot key={k} outcome={s} title={`${say(l.rungs[k])}: ${OUTCOME_LABEL[s]}`} /> : <i key={k} className="d todo" title={`${say(l.rungs[k])}: ${isActive(run.status) ? "waiting" : "not run"}`} />,
                        )}
                      </span>
                    </span>
                  </td>
                );
              })}
            </tr>
          ))}
        </tbody>
      </table>
    </Section>
  );
}
