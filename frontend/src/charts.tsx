import { KeyboardEvent, useLayoutEffect, useRef, useState } from "react";

/*
  Charts for the evaluation overview. Hand-rolled SVG: the app has no chart library and needs only lines.

  Rules these follow:
  - A run keeps one identity colour everywhere on the page, taken in a fixed order from --s1..--s8 (styles.css).
    Only marks wear it (lines, bars, keys). Text stays in the text colours.
  - One y axis per chart. Two measures of different scale get two charts.
  - Every chart answers the pointer and the keyboard: a crosshair snaps to the nearest window and one
    tooltip lists every run. The same numbers are in the table view of the section.
*/

/** How many runs can be told apart by colour. Past this the overview shows the first ones only. */
export const MAX_SERIES = 8;
export const runColor = (i: number) => `var(--s${(i % MAX_SERIES) + 1})`;

/** The colour key that names a run next to text. */
export function Swatch({ i }: { i: number }) {
  return <i className="swatch" style={{ background: runColor(i) }} aria-hidden="true" />;
}

export function useWidth<T extends HTMLElement>() {
  const ref = useRef<T>(null);
  const [width, setWidth] = useState(0);
  useLayoutEffect(() => {
    const el = ref.current;
    if (!el) return;
    const measure = () => setWidth(el.clientWidth);
    measure();
    const ro = new ResizeObserver(measure);
    ro.observe(el);
    return () => ro.disconnect();
  }, []);
  return [ref, width] as const;
}

/** Round tick values from zero up to the first one at or above `max`. */
export function niceTicks(max: number, target = 4): number[] {
  if (!(max > 0)) return [0, 1];
  const raw = max / target;
  const pow = Math.pow(10, Math.floor(Math.log10(raw)));
  const step = [1, 2, 2.5, 5, 10].map((m) => m * pow).find((s) => s >= raw * 0.999) ?? 10 * pow;
  const out: number[] = [];
  for (let v = 0; v < max + step * 0.999; v += step) out.push(+v.toPrecision(12));
  return out;
}

const TIME_STEPS = [0.1, 0.2, 0.5, 1, 2, 5, 10, 15, 30, 60, 120, 300, 600, 900, 1800, 3600, 7200, 14400];

/** Tick positions (ms) along an elapsed-time axis that ends at `max` ms. */
export function timeTicks(max: number, target = 5): number[] {
  const seconds = max / 1000;
  const step = TIME_STEPS.find((s) => seconds / s <= target) ?? 28800;
  const out: number[] = [];
  for (let v = 0; v <= seconds + 1e-9; v += step) out.push(Math.round(v * 1000));
  return out;
}

/** Elapsed time, in one style for the whole axis: seconds under two minutes, m:ss above. */
export const clock = (t: number, max: number) => {
  const s = t / 1000;
  if (max < 120_000) return `${+s.toFixed(max < 5000 ? 1 : 0)}s`;
  if (max < 7_200_000) return `${Math.floor(s / 60)}:${String(Math.round(s % 60)).padStart(2, "0")}`;
  return `${Math.floor(s / 3600)}h${String(Math.round((s % 3600) / 60)).padStart(2, "0")}`;
};

/** Axis labels for milliseconds: one unit per axis. */
export const axisMs = (v: number, max: number) => (max >= 2000 ? `${+(v / 1000).toFixed(2)} s` : `${v} ms`);
/** Axis labels for counts: one style per axis. */
export const axisCount = (v: number, max: number) =>
  max >= 1e6 ? `${+(v / 1e6).toFixed(2)}M` : max >= 1e4 ? `${+(v / 1e3).toFixed(1)}k` : v.toLocaleString("en-US");

export type Line = {
  id: string;
  label: string;
  /** Index of the run, which fixes its colour. */
  slot: number;
  ys: (number | null)[];
  /** The figure for the whole run, shown next to the chart title. */
  summary?: string;
  /** A short remark per window for the tooltip, such as how many calls it holds. */
  notes?: (string | null)[];
};

export function LineChart({
  title,
  hint,
  lines,
  xs,
  xMax,
  fromZero = false,
  axis,
  format,
  windowLabel,
  hover,
  onHover,
  height = 170,
}: {
  title: string;
  hint?: string;
  lines: Line[];
  /** The x position (ms since the run started) of each window. */
  xs: number[];
  xMax: number;
  /** Start every line at the origin: for running totals. */
  fromZero?: boolean;
  axis: (v: number, max: number) => string;
  format: (v: number) => string;
  windowLabel: (i: number) => string;
  /** The window under the pointer, shared by the charts of a section so their crosshairs move together. */
  hover: number | null;
  onHover: (i: number | null) => void;
  height?: number;
}) {
  const [ref, width] = useWidth<HTMLDivElement>();
  const [inside, setInside] = useState(false);

  const top = Math.max(0, ...lines.flatMap((l) => l.ys.map((y) => y ?? 0)));
  const ticks = niceTicks(top);
  const yMax = ticks[ticks.length - 1];
  const labels = ticks.map((t) => axis(t, yMax));
  const m = { l: Math.max(30, Math.max(...labels.map((s) => s.length)) * 6.2 + 12), r: 10, t: 8, b: 22 };
  const w = Math.max(width - m.l - m.r, 10);
  const h = height - m.t - m.b;
  const px = (x: number) => m.l + (xMax > 0 ? (x / xMax) * w : 0);
  const py = (y: number) => m.t + h - (y / yMax) * h;

  /** Each line as runs of consecutive points, so a window without data breaks the line instead of bridging it. */
  const segments = (l: Line) => {
    const out: [number, number][][] = [];
    let cur: [number, number][] = fromZero && l.ys[0] !== null && l.ys[0] !== undefined ? [[px(0), py(0)]] : [];
    l.ys.forEach((y, i) => {
      if (y === null || y === undefined) {
        if (cur.length) out.push(cur);
        cur = [];
      } else cur.push([px(xs[i]), py(y)]);
    });
    if (cur.length) out.push(cur);
    return out;
  };
  const lastPoint = (l: Line) => {
    for (let i = l.ys.length - 1; i >= 0; i--) if (l.ys[i] !== null && l.ys[i] !== undefined) return i;
    return -1;
  };

  const nearest = (clientX: number, box: DOMRect) => {
    const x = ((clientX - box.left - m.l) / w) * xMax;
    let best = 0;
    for (let i = 1; i < xs.length; i++) if (Math.abs(xs[i] - x) < Math.abs(xs[best] - x)) best = i;
    return best;
  };
  const onKey = (e: KeyboardEvent) => {
    if (e.key !== "ArrowLeft" && e.key !== "ArrowRight") return;
    e.preventDefault();
    const cur = hover ?? (e.key === "ArrowLeft" ? xs.length : -1);
    onHover(Math.min(xs.length - 1, Math.max(0, cur + (e.key === "ArrowLeft" ? -1 : 1))));
  };

  const shown = hover !== null && hover < xs.length ? hover : null;
  const tipX = shown !== null ? px(xs[shown]) : 0;
  const described = lines.map((l) => `${l.label} ${l.summary ?? ""}`.trim()).join(", ");

  return (
    <figure className="chart">
      <figcaption className="chart-head">
        <h3 title={hint}>{title}</h3>
        {lines.map((l) => (
          <span key={l.id} className="ro" title={l.label}>
            <Swatch i={l.slot} />
            {l.summary ?? "–"}
          </span>
        ))}
      </figcaption>
      <div className="plot" ref={ref}>
        {width > 0 && (
          <svg
            width={width}
            height={height}
            role="img"
            aria-label={`${title}. ${described}. Use the left and right arrow keys to read each window.`}
            tabIndex={0}
            onKeyDown={onKey}
            onFocus={() => setInside(true)}
            onBlur={() => {
              setInside(false);
              onHover(null);
            }}
            onPointerMove={(e) => {
              setInside(true);
              onHover(nearest(e.clientX, e.currentTarget.getBoundingClientRect()));
            }}
            onPointerLeave={() => {
              setInside(false);
              onHover(null);
            }}
          >
            {ticks.map((t, i) => (
              <g key={t}>
                <line x1={m.l} x2={m.l + w} y1={py(t)} y2={py(t)} className={i === 0 ? "base" : "grid"} />
                <text x={m.l - 8} y={py(t) + 3.5} textAnchor="end">{labels[i]}</text>
              </g>
            ))}
            {timeTicks(xMax).map((t) => (
              <text key={t} x={px(t)} y={height - 5} textAnchor={t === 0 ? "start" : "middle"}>{clock(t, xMax)}</text>
            ))}
            {shown !== null && <line className="cross" x1={tipX} x2={tipX} y1={m.t} y2={m.t + h} />}
            {lines.map((l) => {
              const end = lastPoint(l);
              return (
                <g key={l.id}>
                  {segments(l).map((seg, i) =>
                    seg.length === 1 ? (
                      <circle key={i} cx={seg[0][0]} cy={seg[0][1]} r={2.5} fill={runColor(l.slot)} />
                    ) : (
                      <polyline key={i} points={seg.map((p) => p.join(",")).join(" ")} fill="none" stroke={runColor(l.slot)} strokeWidth={2} strokeLinejoin="round" strokeLinecap="round" />
                    ),
                  )}
                  {end >= 0 && shown === null && <circle className="ring" cx={px(xs[end])} cy={py(l.ys[end] as number)} r={4} fill={runColor(l.slot)} />}
                </g>
              );
            })}
            {shown !== null &&
              lines.map((l) => {
                const y = l.ys[shown];
                return y === null || y === undefined ? null : <circle key={l.id} className="ring" cx={tipX} cy={py(y)} r={4} fill={runColor(l.slot)} />;
              })}
          </svg>
        )}
        {shown !== null && inside && (
          <div className="tip" style={tipX > m.l + w / 2 ? { right: width - tipX + 12 } : { left: tipX + 12 }}>
            <span className="tip-title">{windowLabel(shown)}</span>
            {lines.map((l) => {
              const y = l.ys[shown];
              return (
                <span key={l.id} className="tip-row">
                  <Swatch i={l.slot} />
                  <b>{y === null || y === undefined ? "–" : format(y)}</b>
                  <span>{l.label}</span>
                  <small>{l.notes?.[shown] ?? ""}</small>
                </span>
              );
            })}
          </div>
        )}
      </div>
    </figure>
  );
}
