import { useEffect, useState } from "react";
import { api, PROVIDER_NAME } from "../api";
import { Notice, Segmented, Toggle } from "../ui";

type Msg = { kind: "error" | "info"; text: string };

const TEMPERATURE: Record<string, string> = {
  never: "Refused",
  effort_none: "Only at effort none",
  always: "Accepted",
  unknown: "Not known",
};

const TEMPLATE_HINT: Record<string, string> = {
  openai: '{"max_output_tokens": 25000}',
  anthropic: '{"thinking": {"type": "adaptive"}, "max_tokens": 32000}',
  mock: '{"max_output_tokens": 25000}',
};

// ------------------------------------------------------------------------------- keys

function KeyLine({ k, reload }: { k: any; reload: () => void }) {
  const [msg, setMsg] = useState<Msg | null>(null);
  const [busy, setBusy] = useState(false);
  const test = async () => {
    setBusy(true);
    setMsg(null);
    try {
      const r = await api.get(`/keys/${k.id}/models`);
      setMsg({ kind: "info", text: `Works: the provider lists ${r.models.length} models for this key.` });
    } catch (e: any) {
      setMsg({ kind: "error", text: e.message });
    }
    setBusy(false);
  };
  return (
    <li>
      <div className="key-line">
        <b>{k.name}</b>
        <span className="mono">{k.hint}</span>
        <span className="dim">{k.source === "env" ? "from the environment" : "added this session"}</span>
        {k.base_url && <span className="mono dim key-url">{k.base_url}</span>}
        <span className="grow" />
        <button className="btn quiet tiny" disabled={busy} onClick={test}>Test</button>
        <button className="btn quiet tiny" onClick={() => api.del(`/keys/${k.id}`).then(reload)}>Remove</button>
      </div>
      {msg && <Notice kind={msg.kind}>{msg.text}</Notice>}
    </li>
  );
}

function Keys({ p, reload }: { p: any; reload: () => void }) {
  const [name, setName] = useState("");
  const [key, setKey] = useState("");
  const [baseUrl, setBaseUrl] = useState("");
  const [msg, setMsg] = useState<Msg | null>(null);
  const [busy, setBusy] = useState(false);
  const first = p.keys.length === 0;

  const add = async () => {
    setBusy(true);
    setMsg(null);
    try {
      const created = await api.post(`/providers/${p.id}/keys`, { name: name || null, api_key: key, base_url: baseUrl || null });
      setName("");
      setKey("");
      setBaseUrl("");
      reload();
      try {
        const r = await api.get(`/keys/${created.id}/models`);
        setMsg({ kind: "info", text: `Saved. The key works: the provider lists ${r.models.length} models for it.` });
      } catch (e: any) {
        setMsg({ kind: "error", text: `Saved, but the test call failed. ${e.message}` });
      }
    } catch (e: any) {
      setMsg({ kind: "error", text: e.message });
    }
    setBusy(false);
  };

  return (
    <section className="row">
      <div className="row-label">
        <h2>API keys</h2>
        <p>{first ? "No key yet" : `${p.keys.length} ${p.keys.length === 1 ? "key" : "keys"}`}. You pick one per evaluation.</p>
      </div>
      <div className="row-body">
        {p.keys.length > 0 && (
          <ul className="key-list">
            {p.keys.map((k: any) => <KeyLine key={k.id} k={k} reload={reload} />)}
          </ul>
        )}
        <div className="key-form">
          <h3>{first ? "Add a key" : "Add another key"}</h3>
          <div className="key-fields">
            <label className="field">
              <span>Name</span>
              <input className="input" placeholder={first ? "default" : "work, project-a, staging"} value={name} onChange={(e) => setName(e.target.value)} />
            </label>
            <label className="field">
              <span>API key</span>
              <input className="input mono" type="password" autoComplete="off" placeholder="Paste the key" value={key} onChange={(e) => setKey(e.target.value)} />
            </label>
            <label className="field span-all">
              <span>Base URL</span>
              <input className="input mono" placeholder={p.default_base_url} value={baseUrl} onChange={(e) => setBaseUrl(e.target.value)} />
              <small>Each key can point at its own endpoint. Leave empty for the default.</small>
            </label>
          </div>
          <div className="inline">
            <button className="btn primary" disabled={busy || !key.trim() || (!first && !name.trim())} onClick={add}>
              Save key and test it
            </button>
          </div>
          {msg && <Notice kind={msg.kind}>{msg.text}</Notice>}
          <small className="dim prose">
            Keys stay in the backend's memory until it restarts and are never written to the database, to stored requests or to logs. To keep keys across
            restarts, set them before starting the backend: <span className="mono">{p.env_var}</span> becomes the key named default, and{" "}
            <span className="mono">{p.env_var}_WORK</span> becomes one named work.
          </small>
        </div>
      </div>
    </section>
  );
}

// ---------------------------------------------------------------------------- headers

/** "Name: value" lines to an object, and back. Used where a template carries headers. */
const parseHeaders = (text: string) => {
  const out: Record<string, string> = {};
  for (const line of text.split("\n").map((l) => l.trim()).filter(Boolean)) {
    const at = line.indexOf(":");
    if (at < 1) return { error: `"${line}" must look like Name: value.` };
    out[line.slice(0, at).trim()] = line.slice(at + 1).trim();
  }
  return { headers: out };
};
const headerLines = (h: Record<string, string> | undefined) => Object.entries(h ?? {}).map(([n, v]) => `${n}: ${v}`).join("\n");

/** HTTP headers the backend adds to every request it sends to this provider. */
function Headers({ p, reload }: { p: any; reload: () => void }) {
  const [name, setName] = useState("");
  const [value, setValue] = useState("");
  const [error, setError] = useState<string | null>(null);
  const list: { name: string; value: string; unset: string[] }[] = p.headers ?? [];

  const save = async (next: { name: string; value: string }[]) => {
    setError(null);
    try {
      await api.put(`/providers/${p.id}/headers`, { headers: next.map((h) => ({ name: h.name, value: h.value })) });
      setName("");
      setValue("");
      reload();
    } catch (e: any) {
      setError(e.message);
    }
  };
  const add = () => save([...list.filter((h) => h.name.toLowerCase() !== name.trim().toLowerCase()), { name, value }]);

  return (
    <section className="row">
      <div className="row-label">
        <h2>Request headers</h2>
        <p>Extra HTTP headers sent with every request to this provider: evaluation calls, judge calls and key tests.</p>
      </div>
      <div className="row-body">
        {list.length > 0 && (
          <ul className="key-list">
            {list.map((h) => (
              <li key={h.name}>
                <div className="key-line">
                  <b className="mono nowrap">{h.name}</b>
                  <span className="mono dim key-url">{h.value}</span>
                  <span className="grow" />
                  <button className="btn quiet tiny" onClick={() => save(list.filter((x) => x.name !== h.name))}>Remove</button>
                </div>
                {h.unset.length > 0 && (
                  <small className="dim">
                    {h.unset.join(", ")} is not set in the backend's environment. Runs for this provider are refused until it is.
                  </small>
                )}
              </li>
            ))}
          </ul>
        )}
        <div className="key-form">
          <h3>{list.length ? "Add another header" : "Add a header"}</h3>
          <div className="key-fields">
            <label className="field">
              <span>Name</span>
              <input className="input mono" spellCheck={false} placeholder={p.id === "anthropic" ? "anthropic-beta" : "OpenAI-Project"} value={name} onChange={(e) => setName(e.target.value)} />
            </label>
            <label className="field">
              <span>Value</span>
              <input className="input mono" spellCheck={false} placeholder="value, or ${ENV_NAME} for a secret" value={value} onChange={(e) => setValue(e.target.value)} onKeyDown={(e) => e.key === "Enter" && name.trim() && value.trim() && add()} />
            </label>
          </div>
          <div className="inline">
            <button className="btn primary" disabled={!name.trim() || !value.trim()} onClick={add}>
              Save header
            </button>
          </div>
          {error && <Notice>{error}</Notice>}
          <small className="dim prose">
            Values are saved in the database as typed and shown with each run, so do not type a secret here. Write{" "}
            <span className="mono">{"${ENV_NAME}"}</span> instead: the backend fills it in from its environment when it sends a request and never saves it.
            A header set here replaces a default of the same name{p.id === "anthropic" ? <>, such as <span className="mono">anthropic-version</span></> : ""}. The
            headers that carry the API key cannot be replaced. A request template can add headers for single runs.
          </small>
        </div>
      </div>
    </section>
  );
}

// ----------------------------------------------------------------------------- models

function Models({ pid, entry, checked, reload }: { pid: string; entry: any; checked: string; reload: () => void }) {
  const [custom, setCustom] = useState("");
  const [error, setError] = useState<string | null>(null);
  const on = entry.models.filter((m: any) => m.enabled).length;

  const setEnabled = (m: any, enabled: boolean) =>
    api.put(`/catalog/${pid}/models/${encodeURIComponent(m.id)}`, { enabled }).then(reload).catch((e) => setError(e.message));
  const add = async () => {
    setError(null);
    try {
      await api.post(`/catalog/${pid}/models`, { id: custom });
      setCustom("");
      reload();
    } catch (e: any) {
      setError(e.message);
    }
  };

  return (
    <section className="row">
      <div className="row-label">
        <h2>Models</h2>
        <p>
          {on} of {entry.models.length} switched on. Only these are offered when you start an evaluation.
        </p>
      </div>
      <div className="row-body">
        <table className="mtable">
          <thead>
            <tr>
              <th />
              <th>Model</th>
              <th>Reasoning effort</th>
              <th>Temperature</th>
            </tr>
          </thead>
          <tbody>
            {entry.models.map((m: any) => (
              <tr key={m.id} className={m.enabled ? "" : "off"}>
                <td>
                  <input type="checkbox" aria-label={`Use ${m.id}`} checked={m.enabled} onChange={(e) => setEnabled(m, e.target.checked)} />
                </td>
                <td>
                  <span className="mono">{m.id}</span>
                  <small>{m.blurb}</small>
                  {m.notes.map((n: string) => <small key={n}>{n}</small>)}
                  {m.custom && (
                    <button className="btn quiet tiny" onClick={() => api.del(`/catalog/${pid}/models/${encodeURIComponent(m.id)}`).then(reload)}>
                      Remove from list
                    </button>
                  )}
                </td>
                <td>
                  {m.efforts.length === 0 ? (
                    <span className="dim">{m.custom ? "Not known" : "None"}</span>
                  ) : (
                    <span className="tags">
                      {m.efforts.map((e: string) => (
                        <em key={e} className={e === m.default_effort ? "def" : ""} title={e === m.default_effort ? "Default when none is sent" : undefined}>
                          {e}
                        </em>
                      ))}
                    </span>
                  )}
                  {m.efforts.length > 0 && !m.default_effort && <small>Default not documented</small>}
                </td>
                <td>
                  <span className={m.temperature === "always" ? "" : "dim"}>{TEMPERATURE[m.temperature] ?? m.temperature}</span>
                </td>
              </tr>
            ))}
          </tbody>
        </table>
        {pid !== "mock" && (
          <div className="inline">
            <input className="input mono custom-model" placeholder="Another model id" aria-label="Model id to add" value={custom} onChange={(e) => setCustom(e.target.value)} />
            <button className="btn" disabled={!custom.trim()} onClick={add}>
              Add to list
            </button>
          </div>
        )}
        {error && <Notice>{error}</Notice>}
        <small className="dim prose">
          {pid === "mock"
            ? entry.caveats?.[0]
            : `Read from the provider's documentation on ${checked}, not measured. The outlined effort is the default. `}
          {pid !== "mock" && entry.caveats?.join(" ")}
          {pid !== "mock" && " To change this list, edit catalog/models.json and rebuild."}
        </small>
      </div>
    </section>
  );
}

// -------------------------------------------------------------------------- templates

function Templates({ pid, models, templates, reload }: { pid: string; models: any[]; templates: any[]; reload: () => void }) {
  const blank = { id: "", name: "", params: "", headers: "", models: [] as string[] };
  const [form, setForm] = useState(blank);
  const [error, setError] = useState<string | null>(null);
  const mine = templates.filter((t) => t.provider === pid);

  let parsed: any = null;
  let parseError: string | null = null;
  if (form.params.trim()) {
    try {
      parsed = JSON.parse(form.params);
      if (parsed === null || typeof parsed !== "object" || Array.isArray(parsed)) parseError = 'This must be a JSON object, like {"key": "value"}.';
    } catch (e: any) {
      parseError = `Not valid JSON: ${e.message}`;
    }
  }

  const heads = parseHeaders(form.headers);

  const save = async () => {
    setError(null);
    const body = { provider: pid, name: form.name, params: parsed ?? {}, headers: heads.headers ?? {}, models: form.models };
    try {
      if (form.id) await api.put(`/templates/${form.id}`, body);
      else await api.post("/templates", body);
      setForm(blank);
      reload();
    } catch (e: any) {
      setError(e.message);
    }
  };
  const flip = (m: string) => setForm({ ...form, models: form.models.includes(m) ? form.models.filter((x) => x !== m) : [...form.models, m] });

  return (
    <section className="row">
      <div className="row-label">
        <h2>Request templates</h2>
        <p>Named sets of request parameters and headers that several models can share. Reasoning effort is chosen separately, per model, when you start an evaluation.</p>
      </div>
      <div className="row-body">
        {mine.length > 0 && (
          <ul className="key-list">
            {mine.map((t) => (
              <li key={t.id}>
                <div className="key-line">
                  <b>{t.name}</b>
                  <span className="mono dim key-url">
                    {JSON.stringify(t.params)}
                    {Object.keys(t.headers ?? {}).length > 0 && `  headers: ${headerLines(t.headers).replace(/\n/g, "; ")}`}
                  </span>
                  <span className="grow" />
                  <span className="dim">{t.models.length === 0 ? "all models" : t.models.join(", ")}</span>
                  <button className="btn quiet tiny" onClick={() => setForm({ id: t.id, name: t.name, params: JSON.stringify(t.params), headers: headerLines(t.headers), models: t.models })}>Edit</button>
                  <button className="btn quiet tiny" onClick={() => api.del(`/templates/${t.id}`).then(reload)}>Delete</button>
                </div>
              </li>
            ))}
          </ul>
        )}
        <div className="key-form">
          <h3>{form.id ? `Edit ${form.name}` : mine.length ? "Add another template" : "Add a template"}</h3>
          <div className="key-fields">
            <label className="field">
              <span>Name</span>
              <input className="input" placeholder="roomy, adaptive, terse" value={form.name} onChange={(e) => setForm({ ...form, name: e.target.value })} />
            </label>
            <label className="field">
              <span>Parameters</span>
              <input className="input mono" spellCheck={false} placeholder={TEMPLATE_HINT[pid]} value={form.params} onChange={(e) => setForm({ ...form, params: e.target.value })} />
              <small className={parseError ? "err" : ""}>
                {parseError ?? "JSON in the provider's own format, merged into every request. It wins over what a test sets, and is never dropped."}
              </small>
            </label>
            <label className="field span-all">
              <span>Headers</span>
              <textarea className="input mono" rows={2} spellCheck={false} placeholder={pid === "anthropic" ? "anthropic-beta: some-flag-2026-01-01" : "OpenAI-Beta: some-flag"} value={form.headers} onChange={(e) => setForm({ ...form, headers: e.target.value })} />
              <small className={heads.error ? "err" : ""}>
                {heads.error ?? "Optional. One per line, as Name: value. Sent only by runs that use this template, and replaces a provider header of the same name."}
              </small>
            </label>
            <div className="field span-all">
              <span>Offer for</span>
              <div className="narrow-row">
                {models.filter((m) => m.enabled).map((m) => (
                  <Toggle key={m.id} on={form.models.includes(m.id)} onClick={() => flip(m.id)}>
                    {m.id}
                  </Toggle>
                ))}
              </div>
              <small>{form.models.length === 0 ? "Nothing selected offers it for every model of this provider." : "Only the selected models."}</small>
            </div>
          </div>
          <div className="inline">
            <button className="btn primary" disabled={!form.name.trim() || !!parseError || !!heads.error} onClick={save}>
              {form.id ? "Save changes" : "Save template"}
            </button>
            {form.id && <button className="btn quiet" onClick={() => setForm(blank)}>Cancel</button>}
          </div>
          {error && <Notice>{error}</Notice>}
        </div>
      </div>
    </section>
  );
}

export function Providers() {
  const [providers, setProviders] = useState<any[]>([]);
  const [catalog, setCatalog] = useState<any>(null);
  const [templates, setTemplates] = useState<any[]>([]);
  const [pid, setPid] = useState("openai");
  const [error, setError] = useState<string | null>(null);
  const load = () => {
    const fail = (e: any) => setError(e.message);
    api.get("/providers").then(setProviders).catch(fail);
    api.get("/catalog").then(setCatalog).catch(fail);
    api.get("/templates").then(setTemplates).catch(fail);
  };
  useEffect(load, []);

  const p = providers.find((x) => x.id === pid);
  const entry = catalog?.providers?.[pid];
  return (
    <div className="page">
      <div className="head">
        <h1>Providers</h1>
        <Segmented label="Provider" value={pid} onChange={setPid} options={["openai", "anthropic", "mock"].filter((x) => providers.some((q: any) => q.id === x)).map((x) => ({ value: x, label: PROVIDER_NAME[x] }))} />
        <span className="dim">{p?.label}</span>
      </div>
      {error && <Notice>{error}</Notice>}
      <div className="form solo">
        {p && !p.mock && <Keys key={pid} p={p} reload={load} />}
        {p && !p.mock && <Headers key={`h-${pid}`} p={p} reload={load} />}
        {p?.mock && (
          <section className="row">
            <div className="row-label">
              <h2>No key needed</h2>
            </div>
            <div className="row-body">
              <p className="dim prose">
                The Mock provider calls nothing and fabricates responses, so the whole flow can be tried without spending tokens. Mock runs are labelled
                wherever they appear and say nothing about real models.
              </p>
            </div>
          </section>
        )}
        {entry && <Models key={`m-${pid}`} pid={pid} entry={entry} checked={catalog.checked} reload={load} />}
        {entry && <Templates key={`t-${pid}`} pid={pid} models={entry.models} templates={templates} reload={load} />}
      </div>
    </div>
  );
}
