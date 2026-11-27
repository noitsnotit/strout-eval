import { ReactNode, useEffect, useMemo, useRef, useState } from "react";
import { OUTCOMES, OUTCOME_HELP, OUTCOME_LABEL, PROVIDER_NAME } from "./api";

export function navigate(to: string) {
  window.location.hash = to;
}

/** Load once, then keep polling while `active` says the data is still changing. */
export function usePolling<T>(load: () => Promise<T>, active: (data: T | null) => boolean, deps: unknown[] = []) {
  const [data, setData] = useState<T | null>(null);
  const [error, setError] = useState<string | null>(null);
  const latest = useRef(load);
  latest.current = load;
  useEffect(() => {
    let stop = false;
    let timer: number | undefined;
    const tick = async () => {
      try {
        const d = await latest.current();
        if (stop) return;
        setData(d);
        setError(null);
        if (active(d)) timer = window.setTimeout(tick, 1000);
      } catch (e: any) {
        if (stop) return;
        setError(e.message);
        timer = window.setTimeout(tick, 3000);
      }
    };
    tick();
    return () => {
      stop = true;
      window.clearTimeout(timer);
    };
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, deps);
  const reload = () => latest.current().then(setData).catch((e) => setError(e.message));
  return { data, error, reload };
}

/** A small square in the outcome's colour. Colour is used for outcomes and nothing else. */
export function Dot({ outcome, title }: { outcome: string; title?: string }) {
  return <i className={`d o-${outcome}`} title={title} />;
}

/** One segment per outcome, in pipeline order. */
export function Strip({ outcomes, total }: { outcomes: Record<string, number>; total?: number }) {
  const done = Object.values(outcomes ?? {}).reduce((a, b) => a + b, 0);
  const all = Math.max(total ?? done, done, 1);
  const label = OUTCOMES.filter((o) => outcomes?.[o])
    .map((o) => `${outcomes[o]} ${OUTCOME_LABEL[o].toLowerCase()}`)
    .join(", ");
  return (
    <div className="strip" role="img" aria-label={label || "No results yet"}>
      {OUTCOMES.filter((o) => outcomes?.[o]).map((o) => (
        <span key={o} className={`o-${o}`} style={{ width: `${(outcomes[o] / all) * 100}%` }} title={`${OUTCOME_LABEL[o]}: ${outcomes[o]}`} />
      ))}
    </div>
  );
}

export function OutcomeName({ outcome }: { outcome: string }) {
  return (
    <span className="oname" title={OUTCOME_HELP[outcome]}>
      <Dot outcome={outcome} />
      {OUTCOME_LABEL[outcome] ?? outcome}
    </span>
  );
}

export function Status({ status, done, total }: { status: string; done?: number; total?: number }) {
  const live = status === "running" || status === "queued";
  return (
    <span className={`status st-${status}`}>
      <i />
      {live && total ? `${done ?? 0} / ${total}` : status}
    </span>
  );
}

/** How a run is named everywhere: model, then the effort and template that set it apart, then the provider. */
/** True when `runs` use more than one API key of this run's provider, so the key is part of what tells them apart. */
export function keyMatters(run: any, runs: any[]) {
  return runs.some((o) => o.provider === run.provider && (o.config?.key_name ?? "") !== (run.config?.key_name ?? ""));
}

export function RunName({ run, showKey = false }: { run: any; showKey?: boolean }) {
  const c = run.config ?? {};
  return (
    <span className="model">
      <b>{run.model}</b>
      {c.effort && <em title="Reasoning effort">{c.effort}</em>}
      {c.template?.name && <em title="Request template">{c.template.name}</em>}
      {c.key_name && (showKey || c.key_name !== "default") && <em className="key" title="API key"><i>key</i>{c.key_name}</em>}
      <small>{PROVIDER_NAME[run.provider] ?? run.provider}</small>
    </span>
  );
}

export function Notice({ kind = "error", children }: { kind?: "error" | "warn" | "info"; children: ReactNode }) {
  return (
    <div className={`notice n-${kind}`} role={kind === "error" ? "alert" : "status"}>
      {children}
    </div>
  );
}

export function Empty({ title, children }: { title: string; children?: ReactNode }) {
  return (
    <div className="empty">
      <h2>{title}</h2>
      {children}
    </div>
  );
}

function highlight(text: string): ReactNode[] {
  const out: ReactNode[] = [];
  const re = /("(?:\\.|[^"\\])*")(\s*:)?|\b(true|false|null)\b|-?\d+(?:\.\d+)?(?:[eE][+-]?\d+)?/g;
  let last = 0;
  let m: RegExpExecArray | null;
  let i = 0;
  while ((m = re.exec(text))) {
    if (m.index > last) out.push(text.slice(last, m.index));
    if (m[1] && m[2]) out.push(<span key={i++} className="j-key">{m[1]}</span>, m[2]);
    else if (m[1]) out.push(<span key={i++} className="j-str">{m[1]}</span>);
    else out.push(<span key={i++} className="j-lit">{m[0]}</span>);
    last = re.lastIndex;
  }
  if (last < text.length) out.push(text.slice(last));
  return out;
}

export function Code({ value, label, empty = "Nothing here." }: { value: unknown; label?: string; empty?: string }) {
  const [copied, setCopied] = useState(false);
  const text = useMemo(() => (typeof value === "string" ? value : JSON.stringify(value, null, 2)), [value]);
  const missing = value === null || value === undefined;
  return (
    <div className="code">
      {(label || !missing) && (
        <div className="code-head">
          <span>{label}</span>
          {!missing && (
            <button
              className="btn quiet tiny"
              onClick={() => navigator.clipboard?.writeText(text).then(() => { setCopied(true); window.setTimeout(() => setCopied(false), 1200); })}
            >
              {copied ? "Copied" : "Copy"}
            </button>
          )}
        </div>
      )}
      {missing ? <p className="dim code-empty">{empty}</p> : <pre>{typeof value === "string" ? text : highlight(text)}</pre>}
    </div>
  );
}

export function Tabs({ tabs, value, onChange }: { tabs: string[]; value: string; onChange: (t: string) => void }) {
  return (
    <div className="tabs" role="tablist">
      {tabs.map((t) => (
        <button key={t} role="tab" aria-selected={t === value} className={t === value ? "on" : ""} onClick={() => onChange(t)}>
          {t}
        </button>
      ))}
    </div>
  );
}

/** Segmented control: pick one, or none when `allowNone` is set. */
export function Segmented<T extends string>({ options, value, onChange, label }: { options: { value: T; label: ReactNode }[]; value: T; onChange: (v: T) => void; label: string }) {
  return (
    <div className="seg" role="group" aria-label={label}>
      {options.map((o) => (
        <button key={o.value} type="button" aria-pressed={o.value === value} className={o.value === value ? "on" : ""} onClick={() => onChange(o.value)}>
          {o.label}
        </button>
      ))}
    </div>
  );
}

export function Toggle({ on, onClick, children }: { on: boolean; onClick: () => void; children: ReactNode }) {
  return (
    <button type="button" className={`toggle${on ? " on" : ""}`} aria-pressed={on} onClick={onClick}>
      {children}
    </button>
  );
}

export function useEscape(onClose: () => void) {
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => e.key === "Escape" && onClose();
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [onClose]);
}
