import { useEffect, useMemo, useState } from "react";
import { evalName, api, PROVIDER_NAME } from "../api";
import { navigate, Notice, Segmented, Toggle } from "../ui";

/** What is chosen for one model: every effort x template x key combination becomes its own run.
 *  "" means the default effort, no template, or the provider's first key. */
type Pick = { efforts: string[]; templates: string[]; keys: string[] };

const DEFAULTS = { trials: 3, concurrency: 4, rps: 2, max_retries: 3, timeout_s: 120, max_output_tokens: 4096 };
/** Providers in display order. The mock provider is listed by the backend only when it is switched on. */
const ORDER = ["openai", "anthropic", "mock"];
const id = (provider: string, model: string) => `${provider}|${model}`;

export function NewRun() {
  const [datasets, setDatasets] = useState<any[]>([]);
  /** Tests of each dataset that has been ticked at least once, by dataset id. */
  const [testsOf, setTestsOf] = useState<Record<string, any[]>>({});
  const [providers, setProviders] = useState<any[]>([]);
  const [catalog, setCatalog] = useState<any>(null);
  const [name, setName] = useState("");
  const [templates, setTemplates] = useState<any[]>([]);
  const [datasetIds, setDatasetIds] = useState<string[]>([]);
  const [kinds, setKinds] = useState<string[]>([]);
  const [tags, setTags] = useState<string[]>([]);
  const [tagsOpen, setTagsOpen] = useState(false);
  const [tagQuery, setTagQuery] = useState("");
  const [tagGroup, setTagGroup] = useState("");
  const [picks, setPicks] = useState<Record<string, Pick>>({});
  /** The keys last chosen for a model of each provider: the next model ticked there starts with the same ones. */
  const [lastKeys, setLastKeys] = useState<Record<string, string[]>>({});
  const [judge, setJudge] = useState("");
  const [judgeKey, setJudgeKey] = useState("");
  const [s, setS] = useState<Record<string, number>>(DEFAULTS);
  const [strict, setStrict] = useState("as-written");
  const [onUnsupported, setOnUnsupported] = useState("drop");
  const [temperature, setTemperature] = useState("");
  const [advanced, setAdvanced] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);

  useEffect(() => {
    const fail = (e: any) => setError(e.message);
    api.get("/datasets").then((d) => {
      setDatasets(d);
      if (d[0]) setDatasetIds([d[0].id]);
    }).catch(fail);
    api.get("/providers").then(setProviders).catch(fail);
    api.get("/catalog").then(setCatalog).catch(fail);
    api.get("/templates").then(setTemplates).catch(fail);
  }, []);

  useEffect(() => {
    for (const did of datasetIds) {
      if (testsOf[did]) continue;
      api.get(`/datasets/${did}`).then((d) => setTestsOf((t) => ({ ...t, [did]: d.tests }))).catch((e) => setError(e.message));
    }
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [datasetIds]);

  // A kind or tag that none of the ticked datasets has would silently filter everything out.
  useEffect(() => {
    const ticked = datasets.filter((d) => datasetIds.includes(d.id));
    const keep = (cur: string[], ok: (v: string) => boolean) => (cur.every(ok) ? cur : cur.filter(ok));
    setTags((cur) => keep(cur, (t) => ticked.some((d) => d.tags.includes(t))));
    setKinds((cur) => keep(cur, (k) => ticked.some((d) => k in d.kinds)));
  }, [datasetIds, datasets]);

  const flip = (list: string[], v: string) => (list.includes(v) ? list.filter((x) => x !== v) : [...list, v]);
  const chosen = datasets.filter((d) => datasetIds.includes(d.id));
  const tests = chosen.flatMap((d) => testsOf[d.id] ?? []);
  // Kinds and tags across every chosen dataset, so one filter narrows all of them.
  const kindCounts: Record<string, number> = {};
  for (const d of chosen) for (const [k, n] of Object.entries(d.kinds as Record<string, number>)) kindCounts[k] = (kindCounts[k] ?? 0) + n;
  const allTags = [...new Set(chosen.flatMap((d) => d.tags as string[]))].sort();
  const sameName = chosen.find((d) => chosen.some((o) => o.id !== d.id && o.name === d.name))?.name;
  // The list is alphabetical so a dataset is always in the same place; the API returns newest first.
  const listed = [...datasets].sort((a, b) => a.name.localeCompare(b.name));
  const repeated = new Set(datasets.filter((d) => datasets.some((o) => o.id !== d.id && o.name === d.name)).map((d) => d.name));
  /** The newest version of every dataset name. */
  const newestOfEach = datasets.filter((d, i) => datasets.findIndex((o) => o.name === d.name) === i).map((d) => d.id);
  // Tags come in groups ("feature:enum" is in "feature"). With many datasets there are well over a hundred,
  // so the picker shows one group at a time, or the matches of a search.
  const groupOf = (t: string) => (t.includes(":") ? t.slice(0, t.indexOf(":")) : "other");
  const groups = [...new Set(allTags.map(groupOf))].sort((a, b) => Number(a === "other") - Number(b === "other") || a.localeCompare(b));
  const group = groups.includes(tagGroup) ? tagGroup : groups[0] ?? "";
  const query = tagQuery.trim().toLowerCase();
  const shownTags = query ? allTags.filter((t) => t.toLowerCase().includes(query)) : allTags.filter((t) => groupOf(t) === group);
  const tagCounts: Record<string, number> = {};
  for (const t of tests) for (const x of (t.tags ?? []) as string[]) tagCounts[x] = (tagCounts[x] ?? 0) + 1;
  const provider = (pid: string) => providers.find((p) => p.id === pid);
  const order = ORDER.filter((pid) => providers.some((p) => p.id === pid));
  const usable = (pid: string) => !!provider(pid)?.has_key;
  const keysOf = (pid: string): any[] => provider(pid)?.keys ?? [];
  const keyName = (pid: string, kid: string) => keysOf(pid).find((k) => k.id === kid)?.name ?? keysOf(pid)[0]?.name ?? "";
  const enabledModels = (pid: string): any[] => (catalog?.providers?.[pid]?.models ?? []).filter((m: any) => m.enabled);
  const templatesFor = (pid: string, model: string) => templates.filter((t) => t.provider === pid && (t.models.length === 0 || t.models.includes(model)));

  const toggleModel = (pid: string, k: string) =>
    setPicks((p) => {
      const next = { ...p };
      if (next[k]) delete next[k];
      else {
        const known = keysOf(pid).map((x) => x.id);
        const keys = (lastKeys[pid] ?? []).filter((x) => known.includes(x));
        next[k] = { efforts: [""], templates: [""], keys: keys.length ? keys : [known[0] ?? ""] };
      }
      return next;
    });
  /** Toggle one effort, template or key for a model. A model always keeps at least one of each. */
  const toggleOption = (pid: string, k: string, field: keyof Pick, v: string) => {
    const list = flip(picks[k][field], v);
    const next = list.length ? list : [field === "keys" ? keysOf(pid)[0]?.id ?? "" : ""];
    setPicks({ ...picks, [k]: { ...picks[k], [field]: next } });
    if (field === "keys") setLastKeys({ ...lastKeys, [pid]: next });
  };

  // One run per chosen model x effort x template x key, in catalog order.
  const runs = useMemo(() => {
    const out: any[] = [];
    for (const pid of order) {
      const known = keysOf(pid).map((x) => x.id);
      for (const m of enabledModels(pid)) {
        const pick = picks[id(pid, m.id)];
        if (!pick || !usable(pid)) continue;
        // A key that was removed under Providers since it was ticked falls back to the first one.
        const keys = [...new Set(pick.keys.map((x) => (known.includes(x) ? x : known[0] ?? "")))];
        for (const effort of m.efforts.length ? pick.efforts : [""]) {
          for (const tpl of pick.templates) {
            if (tpl && !templatesFor(pid, m.id).some((t) => t.id === tpl)) continue;
            for (const key of keys) out.push({ provider: pid, model: m.id, key: key || null, effort: effort || null, template: tpl || null });
          }
        }
      }
    }
    return out;
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [picks, catalog, providers, templates]);

  const plan = useMemo(() => {
    const picked = tests
      .filter((t) => kinds.length === 0 || kinds.includes(t.kind))
      .filter((t) => tags.length === 0 || (t.tags ?? []).some((x: string) => tags.includes(x)));
    const cap = Math.max(1, s.trials || 1);
    return {
      tests: picked.length,
      calls: picked.reduce((a, t) => a + Math.min(t.trials ?? cap, cap), 0),
      judged: picked.filter((t) => (t.grading?.checks ?? []).some((c: any) => c.type === "judge")).length,
    };
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [testsOf, datasetIds, datasets, kinds, tags, s.trials]);
  const totalTests = chosen.reduce((a, d) => a + d.n_tests, 0);

  const start = async () => {
    setBusy(true);
    setError(null);
    try {
      const [jp, jm] = judge.split("|");
      const r = await api.post("/runs", {
        name: name.trim() || null,
        dataset_ids: datasetIds,
        targets: runs,
        filter: { kinds, tags },
        judge: judge ? { provider: jp, model: jm, key: (keysOf(jp).some((k) => k.id === judgeKey) ? judgeKey : keysOf(jp)[0]?.id) ?? null } : null,
        settings: {
          ...s,
          strict: strict === "non-strict" ? false : null,
          temperature: temperature.trim() === "" ? null : Number(temperature),
          on_unsupported: onUnsupported,
        },
      });
      navigate(`/eval/${r.group_id}`);
    } catch (e: any) {
      setError(e.message);
      setBusy(false);
    }
  };

  const num = (key: string, label: string, hint: string, step = 1, min = 0) => (
    <label className="field">
      <span>{label}</span>
      <input className="input" type="number" min={min} step={step} value={s[key]} onChange={(e) => setS({ ...s, [key]: Number(e.target.value) })} />
      <small>{hint}</small>
    </label>
  );

  const tplName = (tid: string) => templates.find((t) => t.id === tid)?.name ?? tid;

  return (
    <div className="page roomy">
      <a className="crumb" href="#/runs">Evaluations</a>
      <div className="head">
        <h1>New evaluation</h1>
      </div>

      <div className="compose">
        <div className="form">
          <section className="row">
            <div className="row-label">
              <h2>Name</h2>
              <p>What this evaluation is called in the list. You can change it later.</p>
            </div>
            <div className="row-body">
              <label className="field name-field">
                <input className="input" maxLength={80} placeholder={evalName(null, new Date().toISOString())} aria-label="Name of the evaluation" value={name} onChange={(e) => setName(e.target.value)} />
                <small>Optional. Left empty, it is named after the time it starts.</small>
              </label>
            </div>
          </section>
          <section className="row">
            <div className="row-label">
              <h2>Datasets</h2>
              <p>What to test and how each test is graded. Tick several to run them together; results stay grouped by dataset.</p>
            </div>
            <div className="row-body">
              {datasets.length === 0 ? (
                <p className="dim">No datasets yet. <a href="#/datasets">Upload one</a>.</p>
              ) : (
                <>
                  <div className="ds-bar">
                    <span>
                      {chosen.length} of {datasets.length} selected
                      {chosen.length > 0 && <>, {totalTests.toLocaleString()} tests</>}
                    </span>
                    <span className="ds-actions">
                      <button type="button" className="btn quiet tiny" onClick={() => setDatasetIds(newestOfEach)}>Select all</button>
                      <button type="button" className="btn quiet tiny" disabled={datasetIds.length === 0} onClick={() => setDatasetIds([])}>Clear</button>
                    </span>
                  </div>
                  <div className="ds-list">
                    {listed.map((d) => {
                      const on = datasetIds.includes(d.id);
                      return (
                        <label key={d.id} className={`ds${on ? " on" : ""}`} title={`${d.name}${d.version ? ` v${d.version}` : ""}${d.description ? `\n\n${d.description}` : ""}`}>
                          <input type="checkbox" checked={on} onChange={() => setDatasetIds(flip(datasetIds, d.id))} />
                          <span className="mono">{d.name}</span>
                          {repeated.has(d.name) && <small>v{d.version || "?"}</small>}
                          <b>{d.n_tests}</b>
                        </label>
                      );
                    })}
                  </div>
                </>
              )}
              {sameName && <Notice kind="warn">Two versions of {sameName} are ticked. Run them as separate evaluations and compare those.</Notice>}
              {chosen.length > 0 && (
                <div className="narrow">
                  <div className="narrow-row">
                    <span>Kinds</span>
                    {Object.entries(kindCounts).map(([k, n]) => (
                      <Toggle key={k} on={kinds.includes(k)} onClick={() => setKinds(flip(kinds, k))}>
                        {k} <b>{n}</b>
                      </Toggle>
                    ))}
                  </div>
                  {allTags.length > 0 && (
                    <div className="narrow-row">
                      <span>Tags</span>
                      {tags.map((t) => (
                        <button key={t} type="button" className="toggle on" aria-label={`Remove tag ${t}`} onClick={() => setTags(flip(tags, t))}>
                          {t} <i aria-hidden="true">×</i>
                        </button>
                      ))}
                      <button type="button" className={`toggle${tagsOpen ? "" : " add"}`} aria-expanded={tagsOpen} onClick={() => setTagsOpen(!tagsOpen)}>
                        {tagsOpen ? "Done" : tags.length > 0 ? "+ Add" : "+ Filter by tag"}
                      </button>
                    </div>
                  )}
                  {tagsOpen && allTags.length > 0 && (
                    <div className="tagpick">
                      <div className="tagpick-head">
                        <input className="input" type="search" placeholder={`Search ${allTags.length} tags`} aria-label="Search tags" value={tagQuery} onChange={(e) => setTagQuery(e.target.value)} />
                        {!query && groups.length > 1 && (
                          <Segmented
                            label="Tag group"
                            value={group}
                            onChange={setTagGroup}
                            options={groups.map((g) => ({ value: g, label: <>{g} <b>{allTags.filter((t) => groupOf(t) === g).length}</b></> }))}
                          />
                        )}
                      </div>
                      <div className="tagpick-list">
                        {shownTags.length === 0 && <span className="dim">No tag contains "{tagQuery.trim()}".</span>}
                        {shownTags.map((t) => (
                          <Toggle key={t} on={tags.includes(t)} onClick={() => setTags(flip(tags, t))}>
                            {query || !t.includes(":") ? t : t.slice(t.indexOf(":") + 1)} {tagCounts[t] !== undefined && <b>{tagCounts[t]}</b>}
                          </Toggle>
                        ))}
                      </div>
                    </div>
                  )}
                  <small className="dim">
                    {kinds.length + tags.length === 0
                      ? "No filter: every test of the selected datasets runs."
                      : `${plan.tests.toLocaleString()} of ${totalTests.toLocaleString()} tests match${kinds.length > 0 && tags.length > 0 ? ": a selected kind and at least one selected tag" : ""}.`}
                  </small>
                </div>
              )}
            </div>
          </section>

          <section className="row">
            <div className="row-label">
              <h2>Models</h2>
              <p>
                Tick the models to run. Each reasoning effort, template and API key you select for a model becomes its own run, so one model can be
                compared against itself. <a href="#/providers">Choose which models appear here</a>.
              </p>
            </div>
            <div className="row-body">
              {order.map((pid) => {
                const models = enabledModels(pid);
                const keys = keysOf(pid);
                return (
                  <div className="prov" key={pid}>
                    <div className="prov-head">
                      <b>{PROVIDER_NAME[pid]}</b>
                      {!usable(pid) && (
                        <span className="dim">
                          No API key. <a href="#/providers">Add one</a> to use these models.
                        </span>
                      )}
                      {keys.length > 1 && <span className="dim">{keys.length} keys: choose per model.</span>}
                    </div>
                    {models.length === 0 && <p className="dim prov-empty">No models switched on. Turn some on under Providers.</p>}
                    {models.map((m) => {
                      const k = id(pid, m.id);
                      const pick = picks[k];
                      const tpls = templatesFor(pid, m.id);
                      return (
                        <div className={`pick${pick ? " on" : ""}`} key={m.id}>
                          <label className="pick-main">
                            <input type="checkbox" disabled={!usable(pid)} checked={!!pick} onChange={() => toggleModel(pid, k)} />
                            <span className="mono">{m.id}</span>
                            <span className="dim">{m.blurb}</span>
                          </label>
                          {pick && (m.efforts.length > 0 || tpls.length > 0 || keys.length > 1) && (
                            <div className="pick-opts">
                              {m.efforts.length > 0 && (
                                <div className="narrow-row" role="group" aria-label={`Reasoning effort for ${m.id}`}>
                                  <span>Effort</span>
                                  <Toggle on={pick.efforts.includes("")} onClick={() => toggleOption(pid, k, "efforts", "")}>
                                    default{m.default_effort ? ` (${m.default_effort})` : ""}
                                  </Toggle>
                                  {m.efforts.map((e: string) => (
                                    <Toggle key={e} on={pick.efforts.includes(e)} onClick={() => toggleOption(pid, k, "efforts", e)}>
                                      {e}
                                    </Toggle>
                                  ))}
                                </div>
                              )}
                              {tpls.length > 0 && (
                                <div className="narrow-row" role="group" aria-label={`Request template for ${m.id}`}>
                                  <span>Template</span>
                                  <Toggle on={pick.templates.includes("")} onClick={() => toggleOption(pid, k, "templates", "")}>
                                    none
                                  </Toggle>
                                  {tpls.map((t) => (
                                    <Toggle key={t.id} on={pick.templates.includes(t.id)} onClick={() => toggleOption(pid, k, "templates", t.id)}>
                                      <span title={JSON.stringify(t.params)}>{t.name}</span>
                                    </Toggle>
                                  ))}
                                </div>
                              )}
                              {keys.length > 1 && (
                                <div className="narrow-row" role="group" aria-label={`API key for ${m.id}`}>
                                  <span>Key</span>
                                  {keys.map((key) => (
                                    <Toggle key={key.id} on={pick.keys.includes(key.id)} onClick={() => toggleOption(pid, k, "keys", key.id)}>
                                      <span title={`Ends in ${key.hint}${key.base_url ? `, sent to ${key.base_url}` : ""}`}>{key.name}</span>
                                    </Toggle>
                                  ))}
                                </div>
                              )}
                            </div>
                          )}
                        </div>
                      );
                    })}
                  </div>
                );
              })}
            </div>
          </section>

          <section className="row">
            <div className="row-label">
              <h2>Judge</h2>
              <p>The model that scores judge checks. Without one, those checks are skipped, not failed.</p>
            </div>
            <div className="row-body">
              <div className="judge-row">
              <select className="input judge-select" aria-label="Judge model" value={judge} onChange={(e) => setJudge(e.target.value)}>
                <option value="">No judge</option>
                {order.filter(usable).map((pid) => (
                  <optgroup key={pid} label={PROVIDER_NAME[pid]}>
                    {enabledModels(pid).map((m) => (
                      <option key={m.id} value={id(pid, m.id)}>
                        {m.id}
                      </option>
                    ))}
                  </optgroup>
                ))}
              </select>
              {judge && keysOf(judge.split("|")[0]).length > 1 && (
                <select className="input judge-key" aria-label="API key for the judge" value={keysOf(judge.split("|")[0]).some((k) => k.id === judgeKey) ? judgeKey : keysOf(judge.split("|")[0])[0].id} onChange={(e) => setJudgeKey(e.target.value)}>
                  {keysOf(judge.split("|")[0]).map((k) => <option key={k.id} value={k.id}>key: {k.name}</option>)}
                </select>
              )}
              </div>
            </div>
          </section>

          <section className="row">
            <div className="row-label">
              <h2>Limits</h2>
              <p>Rate, retries and defaults. These apply to each run separately.</p>
            </div>
            <div className="row-body">
              <div className="fields">
                {num("trials", "Trials per test", "Upper bound. Probes that ask for one still run once.", 1, 1)}
                {num("concurrency", "Parallel requests", "In flight at once.", 1, 1)}
                {num("rps", "Requests per second", "0 removes the limit.", 0.5)}
              </div>
              <button className="btn quiet disclosure" aria-expanded={advanced} onClick={() => setAdvanced(!advanced)}>
                {advanced ? "Hide" : "Show"} retries, timeout, token and strictness settings
              </button>
              {advanced && (
                <div className="fields">
                  {num("max_retries", "Retries", "On 429, 5xx and network errors, with backoff.")}
                  {num("timeout_s", "Timeout, seconds", "Leave room for first-time schema compilation.", 10, 1)}
                  {num("max_output_tokens", "Max output tokens", "When a test does not set its own. Includes reasoning tokens.", 64, 1)}
                  <label className="field">
                    <span>Temperature</span>
                    <input className="input" type="number" min={0} max={2} step={0.1} placeholder="Not sent" value={temperature} onChange={(e) => setTemperature(e.target.value)} />
                    <small>When a test does not set its own. Left out for models the catalog says refuse it.</small>
                  </label>
                  <div className="field span2">
                    <span>If a model rejects temperature</span>
                    <Segmented
                      label="If a model rejects temperature"
                      value={onUnsupported}
                      onChange={setOnUnsupported}
                      options={[{ value: "drop", label: "Drop it and report" }, { value: "fail", label: "Fail the call" }]}
                    />
                    <small>Applies to models the catalog does not cover. Dropping retries without it and marks the run.</small>
                  </div>
                  <div className="field span2">
                    <span>Schema enforcement</span>
                    <Segmented
                      label="Schema enforcement"
                      value={strict}
                      onChange={setStrict}
                      options={[{ value: "as-written", label: "As each test asks" }, { value: "non-strict", label: "Non-strict baseline" }]}
                    />
                    <small>The baseline shows what constrained decoding buys you. Tests are strict unless they say otherwise.</small>
                  </div>
                </div>
              )}
            </div>
          </section>
        </div>

        <aside className="plan">
          <h2>What will run</h2>
          <dl>
            <div><dt>{chosen.length === 1 ? "Dataset" : "Datasets"}</dt><dd>{chosen.length === 0 ? "–" : chosen.length === 1 ? chosen[0].name : chosen.length}</dd></div>
            <div><dt>Tests</dt><dd>{plan.tests}{plan.tests !== totalTests ? ` of ${totalTests}` : ""}</dd></div>
            <div><dt>Calls per run</dt><dd>{plan.calls}</dd></div>
            <div><dt>Runs</dt><dd>{runs.length}</dd></div>
            <div className="total"><dt>Total calls</dt><dd>{plan.calls * runs.length}</dd></div>
          </dl>
          {runs.length > 0 && (
            <ul className="plan-models">
              {runs.map((r, i) => (
                <li key={i}>
                  <span className="model">
                    <b>{r.model}</b>
                    {r.effort && <em>{r.effort}</em>}
                    {r.template && <em>{tplName(r.template)}</em>}
                    {keysOf(r.provider).length > 1 && <em className="key"><i>key</i>{keyName(r.provider, r.key)}</em>}
                  </span>
                </li>
              ))}
            </ul>
          )}
          {plan.judged > 0 && !judge && (
            <p className="plan-note">{plan.judged} {plan.judged === 1 ? "test has" : "tests have"} a judge check that will be skipped.</p>
          )}
          {error && <Notice>{error}</Notice>}
          <button className="btn primary big" disabled={busy || datasetIds.length === 0 || !!sameName || runs.length === 0 || plan.tests === 0} onClick={start}>
            {runs.length > 1 ? `Start ${runs.length} runs` : "Start run"}
          </button>
          {runs.length === 0 && <p className="plan-note">Tick at least one model to continue.</p>}
          {datasetIds.length === 0 && <p className="plan-note">Tick at least one dataset to continue.</p>}
        </aside>
      </div>
    </div>
  );
}
