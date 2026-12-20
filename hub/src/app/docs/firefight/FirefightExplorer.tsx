"use client";

import { Activity, useEffect, useRef, useState, useSyncExternalStore, type ReactNode } from "react";
import { Database, Gauge, GitBranch, Layers, ListFilter, LoaderCircle } from "lucide-react";
import { csvPath, datasets, readTable, tables, type Dataset, type Row } from "@/lib/firefight";
import { publicMatchId } from "@/lib/firefight-events";
import { DataBrowser } from "./DataBrowser";
import { MatchReview } from "./MatchReview";
import { ProgressCalculator } from "./ProgressCalculator";
import { TaskTree } from "./TaskTree";
import { WavePlanner } from "./WavePlanner";
import { buttonClass, panel } from "./Fields";

// Only the requested tables are fetched. The CSV download and the planner
// use the very same file. Failed requests are retryable.
const cache = new Map<Dataset, Promise<Row[]>>();

function load(key: Dataset) {
  let data = cache.get(key);
  if (!data) {
    data = fetch(csvPath(key))
      .then((response) => {
        if (!response.ok) throw new Error(String(response.status));
        return response.text();
      })
      .then(readTable)
      .catch((error) => { cache.delete(key); throw error; });
    cache.set(key, data);
  }
  return data;
}

function TableData({ first, second, children }: {
  first: Dataset; second?: Dataset; children: (rows: Row[], more: Row[]) => ReactNode;
}) {
  const [result, setResult] = useState<[Row[], Row[]] | "error" | null>(null);
  const [attempt, setAttempt] = useState(0);
  useEffect(() => {
    let active = true;
    Promise.all([load(first), second ? load(second) : []]).then(
      (rows) => { if (active) setResult(rows); },
      () => { if (active) setResult("error"); },
    );
    return () => { active = false; };
  }, [first, second, attempt]);
  if (result === "error") {
    return (
      <div className={panel} role="alert">
        <p className="mb-3">Couldn’t load {tables[first]}{second && ` and ${tables[second]}`}.</p>
        <button className={buttonClass} onClick={() => { setResult(null); setAttempt(attempt + 1); }}>Try again</button>
      </div>
    );
  }
  if (!result) return (
    <p className="flex items-center gap-2 py-12 text-sm text-text-muted" role="status">
      <LoaderCircle className="motion-safe:animate-spin" size={18} aria-hidden /> Loading {tables[first]}…
    </p>
  );
  return children(...result);
}

function subscribe(handler: () => void) {
  window.addEventListener("hashchange", handler);
  return () => window.removeEventListener("hashchange", handler);
}

export function FirefightExplorer() {
  // The server cannot see the fragment. Wait for the browser before
  // requesting tables, so a link to incidents never fetches wave data.
  const hash = useSyncExternalStore(subscribe, () => window.location.hash, () => null);
  const [tab, params] = (hash ?? "").slice(1).split("?");
  const dataset = datasets.find((key) => key === tab);
  const nav = useRef<HTMLElement>(null);
  const [previous, setPrevious] = useState<Record<string, string>>({});
  useEffect(() => {
    const remember = (event: HashChangeEvent) => {
      const before = new URL(event.oldURL).hash;
      const key = before.split("?")[0];
      if (key !== new URL(event.newURL).hash.split("?")[0] && ["#planner", "#tasks", "#review"].includes(key)) {
        setPrevious((last) => ({ ...last, [key]: before }));
      }
    };
    window.addEventListener("hashchange", remember);
    return () => window.removeEventListener("hashchange", remember);
  }, []);
  const planning = !dataset && tab !== "progress" && tab !== "review" && tab !== "tasks";
  const resume = (name: string) => hash && tab === name ? hash : previous["#" + name] || "#" + name;
  const reviewHref = resume("review");
  const publicId = hash && window.location.protocol !== "file:"
    ? publicMatchId(new URLSearchParams(reviewHref.split("?")[1]).get("match")) : null;
  const view = planning ? "planner" : dataset || tab === "tasks" ? hash : tab;
  useEffect(() => {
    const el = nav.current;
    if (el && el.getBoundingClientRect().top < 100) el.scrollIntoView({ block: "start" });
  }, [view]);
  const links = [
    { href: resume("planner"), label: "Wave planner", icon: Layers, active: planning },
    { href: resume("tasks"), label: "AI tasks", icon: GitBranch, active: tab === "tasks" },
    { href: "#progress", label: "Progress", icon: Gauge, active: tab === "progress" },
    { href: "#incidents", label: "Data browser", icon: Database, active: !!dataset },
    { href: reviewHref, label: "Match review", icon: ListFilter, active: tab === "review" },
  ];
  return (
    <div className="min-w-0">
      <nav ref={nav} aria-label="Firefight tools" className="mb-5 grid scroll-mt-28 grid-cols-6 border-b border-border sm:grid-cols-5">
        {links.map(({ href, label, icon: Icon, active }, i) => (
          <a key={label} href={href} aria-current={active ? "page" : undefined}
            className={`${i < 3 ? "col-span-2" : "col-span-3"} flex flex-col items-center justify-center gap-1 border-b-2 py-3 text-center text-xs font-semibold sm:col-span-1 sm:text-sm md:flex-row md:gap-2 ${
              active ? "border-gold bg-gold/5 text-gold" : "border-transparent text-text-muted hover:text-foreground"
            }`}>
            <Icon size={16} aria-hidden /> {label}
          </a>
        ))}
      </nav>
      <Activity mode={tab === "progress" ? "visible" : "hidden"}>
        <ProgressCalculator />
      </Activity>
      <Activity mode={tab === "review" ? "visible" : "hidden"}>
        <MatchReview key={publicId} publicId={publicId} />
      </Activity>
      {hash === null ? <p className="py-12 text-sm text-text-muted" role="status">Loading tools…</p> : dataset ? (
        <TableData key={dataset} first={dataset} second={dataset === "hud-lookup" ? "incidents" : undefined}>
          {(rows, related) => <DataBrowser key={hash} dataset={dataset} rows={rows}
            incidents={dataset === "incidents" ? rows : related} params={new URLSearchParams(params)} />}
        </TableData>
      ) : tab === "tasks" ? (
        <TableData key="tasks" first="ai-tasks">
          {(rows) => <TaskTree rows={rows} params={new URLSearchParams(params)} />}
        </TableData>
      ) : planning && (
        <TableData key="planner" first="wave-pools" second="squad-cells">
          {(specs, cells) => <WavePlanner specs={specs} cells={cells} params={new URLSearchParams(params)} />}
        </TableData>
      )}
    </div>
  );
}
