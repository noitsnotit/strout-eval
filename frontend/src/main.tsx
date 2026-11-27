import { StrictMode, useEffect, useState } from "react";
import { createRoot } from "react-dom/client";
import "@fontsource-variable/geist";
import "@fontsource-variable/geist-mono";
import "./styles.css";
import { api } from "./api";
import { Runs } from "./pages/Runs";
import { NewRun } from "./pages/NewRun";
import { Matrix } from "./pages/Compare";
import { Datasets } from "./pages/Datasets";
import { Providers } from "./pages/Providers";

function useRoute() {
  const read = () => window.location.hash.replace(/^#/, "") || "/runs";
  const [route, setRoute] = useState(read);
  useEffect(() => {
    const on = () => setRoute(read());
    window.addEventListener("hashchange", on);
    return () => window.removeEventListener("hashchange", on);
  }, []);
  return route;
}

const NAV = [
  { to: "/runs", label: "Evaluations", match: ["runs", "eval", "compare", "new"] },
  { to: "/datasets", label: "Datasets", match: ["datasets"] },
  { to: "/providers", label: "Providers", match: ["providers"] },
];

/** Which providers have a key, always visible so a missing key is never a surprise at launch time. */
function KeyStatus({ route }: { route: string }) {
  const [list, setList] = useState<any[]>([]);
  useEffect(() => {
    api.get("/providers").then(setList).catch(() => setList([]));
  }, [route]);
  return (
    <a className="keys" href="#/providers" title="API keys per provider. Open Providers to manage them.">
      {list.filter((p) => !p.mock).map((p) => (
        <span key={p.id} className={p.has_key ? "has" : ""}>
          <i />
          {p.id === "openai" ? "OpenAI" : "Anthropic"}
          {p.keys.length > 1 && <b>{p.keys.length}</b>}
        </span>
      ))}
    </a>
  );
}

function App() {
  const route = useRoute();
  const [path, query = ""] = route.split("?");
  const parts = path.split("/").filter(Boolean);
  const params = new URLSearchParams(query);
  const selected = params.get("r");

  let page;
  if (parts[0] === "new") page = <NewRun />;
  else if (parts[0] === "eval" && parts[1]) page = <Matrix key={parts[1]} group={parts[1]} selected={selected} view={params.get("view")} />;
  else if (parts[0] === "compare") page = <Matrix key={params.get("runs")} runs={(params.get("runs") ?? "").split(",").filter(Boolean)} selected={selected} view={params.get("view")} />;
  else if (parts[0] === "runs" && parts[1]) page = <Matrix key={parts[1]} runs={[parts[1]]} selected={selected} view={params.get("view")} />;
  else if (parts[0] === "datasets") page = <Datasets id={parts[1]} />;
  else if (parts[0] === "providers") page = <Providers />;
  else page = <Runs />;

  return (
    <>
      <header className="top">
        <a className="brand" href="#/runs">
          <span className="mark" aria-hidden="true">
            <i className="o-pass" />
            <i className="o-wrong_answer" />
            <i className="o-schema_violation" />
            <i className="o-schema_rejected" />
          </span>
          strout-eval
        </a>
        <nav aria-label="Main">
          {NAV.map((n) => (
            <a key={n.to} href={`#${n.to}`} className={n.match.includes(parts[0] ?? "runs") ? "on" : ""}>
              {n.label}
            </a>
          ))}
        </nav>
        <KeyStatus route={route} />
        <a className="btn primary" href="#/new">
          New evaluation
        </a>
      </header>
      <main>{page}</main>
    </>
  );
}

createRoot(document.getElementById("root")!).render(
  <StrictMode>
    <App />
  </StrictMode>,
);
