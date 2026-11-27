export type Json = any;

export class ApiError extends Error {
  details?: string[];
  constructor(message: string, details?: string[]) {
    super(message);
    this.details = details;
  }
}

async function request(method: string, path: string, body?: unknown): Promise<Json> {
  let res: Response;
  try {
    res = await fetch(`/api${path}`, {
      method,
      headers: body === undefined ? undefined : { "content-type": "application/json" },
      body: body === undefined ? undefined : JSON.stringify(body),
    });
  } catch {
    throw new ApiError("The backend is not reachable. Start it with `cargo run` in backend/.");
  }
  const text = await res.text();
  let data: Json = null;
  try {
    data = text ? JSON.parse(text) : null;
  } catch {
    /* a proxy error page, not JSON */
  }
  if (!res.ok) {
    throw new ApiError(
      data?.error ?? (res.status >= 500 ? "The backend is not reachable. Start it with `cargo run` in backend/." : `Request failed (${res.status}).`),
      data?.errors,
    );
  }
  return data;
}

export const api = {
  get: (p: string) => request("GET", p),
  post: (p: string, b?: unknown) => request("POST", p, b ?? {}),
  put: (p: string, b: unknown) => request("PUT", p, b),
  del: (p: string) => request("DELETE", p),
};

/** Pipeline order: where in the pipeline a call stopped. */
export const OUTCOMES = [
  "pass",
  "wrong_answer",
  "constraint_violation",
  "schema_violation",
  "invalid_json",
  "truncated",
  "refusal",
  "api_error",
  "schema_rejected",
] as const;

export const OUTCOME_LABEL: Record<string, string> = {
  pass: "Pass",
  wrong_answer: "Wrong answer",
  constraint_violation: "Constraint violation",
  schema_violation: "Schema violation",
  invalid_json: "Invalid JSON",
  truncated: "Truncated",
  refusal: "Refusal",
  api_error: "API error",
  schema_rejected: "Schema rejected",
};

export const OUTCOME_HELP: Record<string, string> = {
  pass: "Conforms to the schema and every check passed.",
  wrong_answer: "Conforms to the schema, but a check failed.",
  constraint_violation: "Valid for the schema that was sent, but breaks the original constraints.",
  schema_violation: "The output does not match the schema that was sent.",
  invalid_json: "The output could not be parsed as JSON.",
  truncated: "The provider cut the output at the token limit.",
  refusal: "The provider flagged a refusal.",
  api_error: "The request failed after retries.",
  schema_rejected: "The provider refused the schema before generating anything.",
};

export const pct = (x: number | null | undefined, digits = 0) =>
  x === null || x === undefined ? "–" : `${(x * 100).toFixed(digits)}%`;

export const ms = (x: number | null | undefined) =>
  x === null || x === undefined ? "–" : x >= 10000 ? `${(x / 1000).toFixed(1)} s` : `${Math.round(x)} ms`;

export const compact = (n: number | null | undefined) =>
  n === null || n === undefined ? "–" : n >= 1e6 ? `${(n / 1e6).toFixed(1)}M` : n >= 1e3 ? `${(n / 1e3).toFixed(1)}k` : `${n}`;

/** A moment in local time, as YYYY-MM-DD HH:MM. */
export function stamp(iso?: string | null) {
  if (!iso) return "";
  const d = new Date(iso);
  const two = (n: number) => String(n).padStart(2, "0");
  return `${d.getFullYear()}-${two(d.getMonth() + 1)}-${two(d.getDate())} ${two(d.getHours())}:${two(d.getMinutes())}`;
}

/** What an evaluation is called: the name it was given, else when it started. The CLI spells the default the same way. */
export const evalName = (name: string | null | undefined, startedAt?: string | null) => name?.trim() || `Run at ${stamp(startedAt)}`;

export function ago(iso?: string | null) {
  if (!iso) return "";
  const s = Math.max(0, (Date.now() - new Date(iso).getTime()) / 1000);
  if (s < 60) return "just now";
  if (s < 3600) return `${Math.floor(s / 60)} min ago`;
  if (s < 86400) return `${Math.floor(s / 3600)} h ago`;
  return new Date(iso).toLocaleDateString();
}

export const PROVIDER_NAME: Record<string, string> = { openai: "OpenAI", anthropic: "Anthropic", mock: "Mock" };
export const isActive = (status: string) => status === "queued" || status === "running";
