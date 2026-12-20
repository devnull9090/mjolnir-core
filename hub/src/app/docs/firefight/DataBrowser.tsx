import { useState } from "react";
import { ArrowRight, Check, ChevronDown, Copy, Download, Search, X } from "lucide-react";
import { characterNames, csvPath, datasets, mapNames, medalPreviews, relatedRows, searchRows, tables, taskHash, type Dataset, type Row } from "@/lib/firefight";
import { buttonClass, caption, inputClass, panel, pretty, Select } from "./Fields";

type View = {
  filter: string;
  example: string;
  hint: string;
  title: (row: Row) => string;
  context: (row: Row) => string;
};

const views: Record<Dataset, View> = {
  "wave-pools": {
    filter: "wave_key", example: "initial_wave covenant",
    hint: "Each specification is a candidate. Pool numbers distinguish alternatives. Zero spawn bounds are raw values.",
    title: (r) => r.squad_tag,
    context: (r) => `${r.wave_key} · row ${r.row} · ${r.team} · ${r.placement}${r.blocks_dropship === "1" ? " · no dropships" : ""}`,
  },
  "squad-cells": {
    filter: "player_bounds", example: "grunt_specops",
    hint: "Normal and swarm counts are quantities. Each xN beside a choice is a weight. Open a cell to see all gates.",
    title: (r) => r.cell_label || `Cell ${r.cell}`,
    context: (r) => `${r.squad_tag} · cell ${r.cell} · ${r.normal_count} bodies · ${r.character_weights}`,
  },
  characters: {
    filter: "class", example: "zealot",
    hint: "Empty local fields can be inherited. Unit family, behavior style and point bucket can differ.",
    title: (r) => r.character,
    context: (r) => `${r.biped || "Inherited body"} · ${r.style || "Inherited style"} · ${r.base_points || "Unspecified"} base points`,
  },
  scenarios: {
    filter: "team_mask", example: "sur_cesspool",
    hint: "Mode columns use 1 for a local pairing and 0 for no pairing. The default faction mask is a separate setting.",
    title: (r) => `${mapNames[r.scenario]} · ${r.scenario}`,
    context: (r) => `${r.team_mask} · ${r.tasks} tasks · ${r.areas} areas · ${r.firing_positions} firing positions`,
  },
  "ai-tasks": {
    filter: "scenario", example: "main_follow",
    hint: "Task and parent indices are local to each objective. Search for a follow mode, flag, group or callback.",
    title: (r) => r.task || `Task ${r.task_index}`,
    context: (r) => `${mapNames[r.scenario]} · ${r.objective} #${r.task_index} · priority ${r.priority} · ${r.area_refs} area refs`,
  },
  incidents: {
    filter: "source", example: "multikill_x2",
    hint: "Includes explicitly Firefight-enabled responses and definitions without a response. Check mode and match flags before reusing a route.",
    title: (r) => r.incident,
    context: (r) => r.response === "" ? `${r.source} · no response defined` :
      [r.match_flags === "none" ? "No match flags" : r.match_flags, r.engine_event, r.medal].filter(Boolean).join(" · "),
  },
  "hud-lookup": {
    filter: "kind", example: "Jackel",
    hint: "Exact cooked unit, damage and medal keys. Labels or textures can be shared. The files contain reference names only.",
    title: (r) => r.row_key,
    context: (r) => `${r.kind} · ${r.label_key_or_literal} · ${r.texture_asset_name}`,
  },
};

const pageSize = 12;

function Related({ dataset, row }: { dataset: Dataset; row: Row }) {
  const links: [Dataset, string, string, string][] = [];
  if (dataset === "scenarios") links.push(["ai-tasks", "scenario", row.scenario, "Inspect tasks"]);
  if (dataset === "ai-tasks") links.push(["scenarios", "scenario", row.scenario, "Map details"]);
  if (dataset === "wave-pools") links.push(["squad-cells", "squad_tag", row.squad_tag, "Find cells"]);
  if (dataset === "squad-cells") {
    links.push(["wave-pools", "squad_tag", row.squad_tag, "Find pools"]);
    for (const name of characterNames(row.character_weights)) {
      links.push(["characters", "character", name, name]);
    }
  }
  if (dataset === "characters") links.push(["squad-cells", "character_weights", row.character, "Find cells"]);
  if (dataset === "incidents" && row.medal) links.push(["hud-lookup", "row_key", row.medal, "Look up medal"]);
  if (dataset === "hud-lookup" && row.kind === "medal") links.push(["incidents", "medal", row.row_key, "Search incident responses"]);
  if (!links.length) return null;
  return (
    <div className="flex flex-wrap gap-x-5 gap-y-2 pb-4 text-sm">
      {dataset === "ai-tasks" && (
        <a className="inline-flex items-center gap-1 text-gold hover:underline" href={taskHash(row)}>
          Trace task <ArrowRight size={14} aria-hidden />
        </a>
      )}
      {links.map(([key, field, value, title]) => (
        <a key={key + value} href={`#${key}?field=${field}&value=${encodeURIComponent(value)}`}
          className="inline-flex min-w-0 items-center gap-1 text-gold hover:underline">
          <span className="break-all">{title}</span> <ArrowRight size={14} aria-hidden />
        </a>
      ))}
    </div>
  );
}

function MedalPreview({ command }: { command: string }) {
  const [result, setResult] = useState<"idle" | "copied" | "manual">("idle");
  async function copy() {
    try {
      await navigator.clipboard.writeText(command);
      setResult("copied");
    } catch {
      setResult("manual");
    }
  }
  return (
    <div className="mb-4 rounded-lg border border-border-bright bg-surface p-3">
      <div className="flex flex-wrap items-center justify-between gap-2">
        <span className={caption}>Preview in a MJOLNIR match</span>
        <button type="button" className={buttonClass} onClick={copy} aria-live="polite">
          {result === "copied" ? <><Check size={14} aria-hidden /> Copied</> : <><Copy size={14} aria-hidden /> Copy command</>}
        </button>
      </div>
      <code className="mt-2 block select-all break-all text-sm text-gold">{command}</code>
      {result === "manual" && <p className="mt-2 text-xs" role="status">Select the command and copy it manually.</p>}
      <p className="mt-2 text-xs leading-5 text-text-muted">
        Run this in the game console during a MJOLNIR match. Use HUD 0.33.1 or later for asynchronous image loading. Previews stay local and leave scores unchanged.
      </p>
    </div>
  );
}

function RecordDetails({ dataset, row, preview }: { dataset: Dataset; row: Row; preview?: string }) {
  const view = views[dataset];
  return (
    <details className="group min-w-0 px-4 open:bg-surface-raised">
      <summary className="flex cursor-pointer list-none items-center justify-between gap-3 py-3">
        <span className="min-w-0">
          <span className="block break-all font-mono text-sm font-semibold group-open:text-gold">{view.title(row)}</span>
          <span className="mt-1 block break-words text-xs leading-5 text-text-muted">{view.context(row)}</span>
        </span>
        <ChevronDown size={16} className="shrink-0 text-text-muted group-open:rotate-180" aria-hidden />
      </summary>
      <dl className="mb-4 divide-y divide-border-bright border-y border-border-bright text-sm">
        {Object.entries(row).map(([key, value]) => (
          <div key={key} className="grid min-w-0 gap-1 py-2 sm:grid-cols-[12rem_1fr] sm:gap-4">
            <dt className="break-words text-silver">{pretty(key)}</dt>
            <dd className="min-w-0 break-words font-mono text-xs leading-5">{value || "—"}</dd>
          </div>
        ))}
      </dl>
      {preview && <MedalPreview command={preview} />}
      <Related dataset={dataset} row={row} />
    </details>
  );
}

export function DataBrowser({ dataset, rows, incidents, params }: {
  dataset: Dataset; rows: Row[]; incidents: Row[]; params: URLSearchParams;
}) {
  const [query, setQuery] = useState(params.get("q") ?? "");
  const field = params.get("field");
  const value = params.get("value");
  const [filter, setFilter] = useState("");
  const [page, setPage] = useState(0);
  const view = views[dataset];
  const options = Array.from(new Set(rows.map((row) => row[view.filter])));
  const subset = field && value ? relatedRows(rows, field, value) : rows;
  const matches = searchRows(filter ? subset.filter((r) => r[view.filter] === filter) : subset, query);
  const start = page * pageSize;
  const shown = matches.slice(start, start + pageSize);
  const previews = medalPreviews(incidents);

  return (
    <section>
      <div className={panel}>
        <div className="grid gap-3 sm:grid-cols-2">
          <Select label="Table" value={dataset} onChange={(key) => { window.location.hash = key; }}>
            {datasets.map((key) => <option key={key} value={key}>{tables[key]}</option>)}
          </Select>
          <Select label={pretty(view.filter)} value={filter} onChange={(v) => { setFilter(v); setPage(0); }}>
            <option value="">All</option>
            {options.map((v) => <option key={v} value={v}>{view.filter === "scenario" ? mapNames[v] : v}</option>)}
          </Select>
        </div>
        <label className="mt-3 grid min-w-0 gap-1.5">
          <span className={caption}>Search every column</span>
          <span className="relative">
            <Search size={16} className="absolute left-3 top-3 text-text-muted" aria-hidden />
            <input type="search" className={`${inputClass} pl-10`} placeholder={`Try ${view.example}`} value={query}
              onChange={(e) => { setQuery(e.target.value); setPage(0); }} />
          </span>
        </label>
        {field && value && (
          <a className="mt-3 inline-flex max-w-full items-center gap-2 rounded-lg bg-gold/10 px-3 py-2 text-xs text-gold"
            href={`#${dataset}`} aria-label="Clear related record filter">
            <span className="min-w-0 break-all">{pretty(field)} · {value}</span><X size={14} className="shrink-0" aria-hidden />
          </a>
        )}
        <p className="mt-3 text-sm leading-relaxed text-text-muted">{view.hint}</p>
      </div>
      <div className="my-4 flex flex-wrap items-center justify-between gap-3">
        <h2 className="font-semibold" aria-live="polite">{tables[dataset]} <span className="ml-2 font-mono text-sm text-gold">
          {matches.length} / {rows.length}
        </span></h2>
        <a href={csvPath(dataset)} className={buttonClass} download>
          <Download size={15} aria-hidden /> Full CSV
        </a>
      </div>
      {matches.length === 0 ? (
        <div className={panel}>
          <p className="mb-3 text-sm">No matching rows. Try a shorter name or clear the filters.</p>
          <button className={buttonClass} onClick={() => { setQuery(""); setFilter(""); window.location.hash = dataset; }}>Clear filters</button>
        </div>
      ) : (
        <div className="divide-y divide-border overflow-hidden rounded-xl border border-border bg-surface">
          {shown.map((row) => <RecordDetails key={rows.indexOf(row)} dataset={dataset} row={row}
            preview={previews.get(row.kind === "medal" ? row.row_key : row.medal)} />)}
        </div>
      )}
      {matches.length > pageSize && (
        <div className="mt-4 flex flex-wrap items-center justify-between gap-2 text-sm">
          <button className={buttonClass} disabled={!page} onClick={() => setPage(page - 1)}>Previous</button>
          <span className="font-mono text-xs text-text-muted" role="status">{start + 1}–{start + shown.length} of {matches.length}</span>
          <button className={buttonClass} disabled={start + pageSize >= matches.length} onClick={() => setPage(page + 1)}>Next</button>
        </div>
      )}
    </section>
  );
}
