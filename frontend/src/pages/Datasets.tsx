import { useEffect, useRef, useState } from "react";
import { api, ApiError, ago } from "../api";
import { Code, Empty, navigate, Notice, useEscape } from "../ui";

function TestPanel({ test, onClose }: { test: any; onClose: () => void }) {
  useEscape(onClose);
  return (
    <aside className="panel" aria-label="Test definition">
      <header className="panel-head">
        <div className="panel-title">
          <span className="mono">{test.id}</span>
        </div>
        <button className="btn quiet tiny" onClick={onClose} title="Close (Esc)">Close</button>
      </header>
      <div className="panel-body">
        <p className="dim">The test after defaults were merged and references resolved. Schemas are sent exactly as shown.</p>
        <div className="stack">
          <Code label="Input" value={test.input} />
          {test.output_schema && <Code label="Output schema" value={test.output_schema} />}
          {test.tools && <Code label="Tools" value={test.tools} />}
          <Code label="Grading" value={test.grading} empty="Conformance only: this test has no checks." />
          {test.request && <Code label="Request settings" value={test.request} />}
        </div>
      </div>
    </aside>
  );
}

function DatasetDetail({ id }: { id: string }) {
  const [d, setD] = useState<any>(null);
  const [open, setOpen] = useState<any>(null);
  const [error, setError] = useState<string | null>(null);
  useEffect(() => {
    api.get(`/datasets/${id}`).then(setD).catch((e) => setError(e.message));
  }, [id]);
  if (error) return <div className="page"><Notice>{error}</Notice></div>;
  if (!d) return <div className="page dim">Loading…</div>;
  const mode = (t: any) => [t.output_schema && "output", t.tools && "tools"].filter(Boolean).join(" + ");
  const grading = (t: any) => {
    const checks = (t.grading?.checks ?? []).map((c: any) => c.type);
    const base = checks.length ? checks.join(", ") : "conformance only";
    const exp = t.grading?.expected_outcome;
    return exp && exp !== "pass" ? `${base}; expects ${exp}` : base;
  };
  return (
    <div className={`page wide${open ? " with-panel" : ""}`}>
      <a className="crumb" href="#/datasets">Datasets</a>
      <div className="head">
        <h1>{d.name}</h1>
        <span className="dim">
          {d.n_tests} tests{d.version ? `, v${d.version}` : ""}, fingerprint <span className="mono">{d.content_hash.slice(0, 12)}</span>
        </span>
      </div>
      {d.description && <p className="dim prose">{d.description}</p>}
      {d.warnings.length > 0 && (
        <Notice kind="warn">
          <b>{d.warnings.length} validation {d.warnings.length === 1 ? "warning" : "warnings"}</b>
          <ul>{d.warnings.map((w: string) => <li key={w}>{w}</li>)}</ul>
        </Notice>
      )}
      <table className="list">
        <thead>
          <tr><th>Test</th><th>Kind</th><th>Variant</th><th>Mode</th><th>Grading</th><th>Tags</th></tr>
        </thead>
        <tbody>
          {d.tests.map((t: any) => (
            <tr key={t.id} className={open?.id === t.id ? "sel" : ""} onClick={() => setOpen(t)}>
              <td className="mono">{t.id}</td>
              <td>{t.kind}</td>
              <td className="dim">{t.family === t.id ? "–" : t.variant}</td>
              <td>{mode(t)}</td>
              <td>{grading(t)}</td>
              <td><span className="tags">{(t.tags ?? []).map((x: string) => <em key={x}>{x}</em>)}</span></td>
            </tr>
          ))}
        </tbody>
      </table>
      {open && <TestPanel test={open} onClose={() => setOpen(null)} />}
    </div>
  );
}

export function Datasets({ id }: { id?: string }) {
  const [list, setList] = useState<any[] | null>(null);
  const [error, setError] = useState<ApiError | null>(null);
  const [done, setDone] = useState<any>(null);
  const [over, setOver] = useState(false);
  const input = useRef<HTMLInputElement>(null);
  const load = () => api.get("/datasets").then(setList).catch((e) => setError(e));
  useEffect(() => {
    load();
  }, []);

  if (id) return <DatasetDetail key={id} id={id} />;

  const upload = async (file: File | undefined) => {
    if (!file) return;
    setError(null);
    setDone(null);
    try {
      setDone(await api.post("/datasets", { filename: file.name, content: await file.text() }));
      load();
    } catch (e: any) {
      setError(e);
    }
  };

  return (
    <div className="page">
      <div className="head">
        <h1>Datasets</h1>
        <span className="dim">Tests, their schemas and how each is graded. Format: docs/dataset-spec.md</span>
        <span className="grow" />
        <button className="btn" onClick={() => input.current?.click()}>Upload dataset</button>
        <input ref={input} type="file" accept=".yaml,.yml,.json" hidden onChange={(e) => { upload(e.target.files?.[0]); e.target.value = ""; }} />
      </div>

      {error && (
        <Notice>
          <b>{error.message}</b>
          {error.details && <ul>{error.details.map((d) => <li key={d} className="mono">{d}</li>)}</ul>}
        </Notice>
      )}
      {done && (
        <Notice kind="info">
          Saved {done.name} with {done.n_tests} tests{done.warnings.length ? ` and ${done.warnings.length} warning(s)` : ""}. <a href={`#/datasets/${done.id}`}>Open it</a>
        </Notice>
      )}

      {list && list.length === 0 && <Empty title="No datasets yet"><p>Upload a YAML or JSON file to get started.</p></Empty>}
      {list && list.length > 0 && (
        <table className="list">
          <thead>
            <tr><th>Dataset</th><th className="r">Tests</th><th>Kinds</th><th>Fingerprint</th><th>Added</th></tr>
          </thead>
          <tbody>
            {list.map((d) => (
              <tr key={d.id} onClick={() => navigate(`/datasets/${d.id}`)}>
                <td>
                  <b>{d.name}</b>
                  {d.version && <span className="dim"> v{d.version}</span>}
                  {d.description && <div className="dim">{d.description}</div>}
                </td>
                <td className="r num">{d.n_tests}</td>
                <td><span className="tags">{Object.entries(d.kinds).map(([k, n]) => <em key={k}>{k} {String(n)}</em>)}</span></td>
                <td className="mono dim">{d.content_hash.slice(0, 12)}</td>
                <td className="dim">{ago(d.created_at)}</td>
              </tr>
            ))}
          </tbody>
        </table>
      )}

      <div
        className={`drop${over ? " over" : ""}`}
        onDragOver={(e) => { e.preventDefault(); setOver(true); }}
        onDragLeave={() => setOver(false)}
        onDrop={(e) => { e.preventDefault(); setOver(false); upload(e.dataTransfer.files[0]); }}
      >
        Drop a YAML or JSON dataset here. It is validated before anything is saved.
      </div>
    </div>
  );
}
