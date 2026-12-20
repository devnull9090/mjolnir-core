import { useRef, useState } from "react";
import { ChevronDown, Download, FileJson, RotateCcw } from "lucide-react";
import { readCheck, type HudSnapshot } from "@/lib/firefight-check";
import {
  exampleReview, maxReportBytes, patterns, reviewMatch, reviewSummary, type Candidate, type Hint, type Review,
} from "@/lib/firefight-events";
import { buttonClass, eyebrow, Metric, panel, Select } from "./Fields";
import { HudCheck } from "./HudCheck";
import checkExample from "./check-example.json";

const labels = { grunt: "Grunt", elite: "Elite", specialist: "Specialist", none: "No hint" };
const pageSize = 8;

function count(n: number, noun: string) {
  return `${n} ${noun}${n === 1 ? "" : "s"}`;
}

function elapsed(ms: number) {
  return `${Math.floor(ms / 60000)}:${String(Math.floor(ms / 1000) % 60).padStart(2, "0")}.${String(ms % 1000).padStart(3, "0")}`;
}

function saveSummary(report: Review) {
  const content = JSON.stringify(reviewSummary(report), null, 2);
  const link = document.createElement("a");
  link.href = URL.createObjectURL(new Blob([content], { type: "application/json" }));
  link.download = "firefight-event-totals.json";
  link.click();
  setTimeout(() => URL.revokeObjectURL(link.href), 1000);
}

function EventRow({ item }: { item: Candidate }) {
  const { kill, hint, reason, number } = item;
  return (
    <details className="group rounded-lg border border-border bg-background/50">
      <summary className="flex cursor-pointer list-none items-center justify-between gap-2 px-3 py-3 text-sm">
        <span className="min-w-0">
          <span className="flex flex-wrap items-baseline gap-x-2">
            <span className="font-mono tabular-nums">{elapsed(kill.t_ms)}</span>
            <span className="text-xs text-text-muted">#{number} · Seat {kill.cause}</span>
          </span>
          <span className="block break-all text-silver">{kill.weapon ?? "No damage type"}{kill.modifier > 0 && ` · mod ${kill.modifier}`}</span>
        </span>
        <span className={`ml-auto text-xs font-semibold ${hint ? "text-gold" : "text-text-muted"}`}>
          {labels[hint ?? "none"]}
        </span>
        <ChevronDown size={15} className="shrink-0 text-silver group-open:rotate-180" aria-hidden />
      </summary>
      <div className="border-t border-border px-3 py-3 text-xs leading-relaxed text-text-muted">
        <p className="mb-2 font-medium text-foreground">{reason}</p>
        {item.window.length ? (
          <ol className="space-y-1.5">
            {item.window.map(({ type, elapsed, label }, i) => (
              <li key={i} className="flex items-start gap-3">
                <span className="w-12 shrink-0 tabular-nums">+{elapsed} ms</span>
                <span className={`min-w-0 break-all font-mono ${label === "Marker" ? "text-gold" : ""}`}>{type}</span>
                <span className="ml-auto shrink-0">{label}</span>
              </li>
            ))}
          </ol>
        ) : <p>No following events inside the review window.</p>}
        {hint && (
          <a href={`#incidents?field=incident&value=${patterns[hint][0]}`} className="mt-3 inline-block text-gold underline">
            Look up {patterns[hint][0]}
          </a>
        )}
      </div>
    </details>
  );
}

function Results({ report, source }: { report: Review; source: string }) {
  const [seat, setSeat] = useState("");
  const [kind, setKind] = useState<Hint | "none" | "">("");
  const [page, setPage] = useState(0);
  const { totals: t, candidates } = report;
  const seats = Array.from(new Set(candidates.map((row) => row.kill.cause))).sort((a, b) => a - b);
  const rows = candidates.filter((row) => (seat === "" || String(row.kill.cause) === seat)
    && (!kind || (row.hint ?? "none") === kind));
  const start = page * pageSize;
  return (
    <>
      <section className={panel} aria-label="Report totals">
        <div className="flex flex-wrap items-center justify-between gap-3">
          <div>
            <p className={eyebrow}>{source}</p>
            <h2 className="mt-1 text-lg font-bold">{count(t.events, "event")} · {count(t.kills, "kill")}</h2>
          </div>
          <button className={buttonClass} onClick={() => saveSummary(report)}>
            <Download size={15} aria-hidden /> Save totals
          </button>
        </div>
        <dl className="mt-5 grid grid-cols-2 gap-4 sm:grid-cols-4">
          <Metric label="Seat → −1" value={t.candidates} primary />
          <Metric label="Grunt hints" value={t.grunt} />
          <Metric label="Elite hints" value={t.elite} />
          <Metric label="Specialist hints" value={t.specialist} />
        </dl>
        <p className="mt-4 text-sm leading-relaxed text-silver">
          {t.noHint} without a complete hint. {t.sharedTime} with the same timestamp as another candidate.
          {" "}The recorder can also write −1 for a named bot. These events alone can’t confirm an AI kill.
        </p>
        <div className="mt-4 flex flex-wrap gap-x-4 gap-y-1 border-t border-border pt-3 text-xs text-text-muted">
          <span>{count(t.seatedTargets, "kill")} with a seated victim</span>
          <span>{count(t.bothUnseated, "kill")} with both seats missing</span>
          <span>{count(t.unseatedAttackerDeaths, "player death")} from seat −1</span>
        </div>
      </section>
      {candidates.length ? (
        <section className={panel} aria-label="Candidate kills">
          <h2 className="text-lg font-bold">Candidate kills</h2>
          <p className="mt-1 text-sm leading-relaxed text-text-muted">
            Open a kill to inspect up to ten following events within 10 ms. Markers must agree on both seats,
            damage type and modifier. Filters affect this list only.
          </p>
          <div className="my-4 grid grid-cols-2 gap-3">
            <Select label="Attacker" value={seat} onChange={(v) => { setSeat(v); setPage(0); }}>
              <option value="">All seats</option>
              {seats.map((s) => <option key={s} value={s}>Seat {s}</option>)}
            </Select>
            <Select label="Enemy hint" value={kind} onChange={(v) => { setKind(v as typeof kind); setPage(0); }}>
              <option value="">All hints</option>
              {Object.entries(labels).map(([key, label]) => <option key={key} value={key}>{label}</option>)}
            </Select>
          </div>
          <div className="mb-3 flex flex-wrap items-center justify-between gap-2 text-xs text-text-muted">
            <span role="status">{rows.length ? `${start + 1}–${Math.min(start + pageSize, rows.length)} of ${rows.length}` : "No kills match these filters."}</span>
            {rows.length > pageSize && <div className="flex gap-2">
              <button className={buttonClass} disabled={!page} onClick={() => setPage(page - 1)}>Previous</button>
              <button className={buttonClass} disabled={start + pageSize >= rows.length} onClick={() => setPage(page + 1)}>Next</button>
            </div>}
          </div>
          <div className="grid gap-2">
            {rows.slice(start, start + pageSize).map((item) => <EventRow key={item.number} item={item} />)}
          </div>
        </section>
      ) : (
        <p className={panel}>No kill has an attacker in seats 0–15 and a victim of −1 in this report.</p>
      )}
    </>
  );
}

type Loaded = { report: Review; source: string; key: number } | { check: HudSnapshot; source: string };
const example = { report: exampleReview(), source: "Synthetic example", key: 0 };
const hudExample = { check: readCheck(checkExample), source: "Synthetic HUD check" };

export function MatchReview({ publicId }: { publicId: string | null }) {
  const [data, setData] = useState<Loaded | null>(publicId ? null : example);
  const [error, setError] = useState("");
  const [busy, setBusy] = useState(false);
  const file = useRef<HTMLInputElement>(null);
  const request = useRef(0);

  function reset(next: Loaded | null) {
    request.current++;
    setError("");
    setData(next);
    setBusy(false);
  }

  async function open(local?: File) {
    reset(null);
    const id = request.current;
    setBusy(true);
    try {
      let json: Blob;
      if (local) json = local;
      else {
        if (!publicId || window.location.protocol === "file:") throw new Error();
        const res = await fetch(`/api/v1/matches/${publicId}`, {
          credentials: "omit", redirect: "error", cache: "no-store", signal: AbortSignal.timeout(15000),
        });
        if (!res.ok) throw new Error();
        json = await res.blob();
      }
      if (id !== request.current) return;
      if (json.size > maxReportBytes) { setError("Choose a report under 12 MiB."); return; }
      const raw: unknown = JSON.parse((await json.text()).replace(/^\uFEFF/, ""));
      if (id !== request.current) return;
      try {
        if (local && raw && typeof raw === "object" && "format" in raw && raw.format === "mjolnir-pve-check-v1") {
          setData({ check: readCheck(raw), source: "Local HUD check" });
        } else {
          setData({ report: reviewMatch(raw), source: local ? "Local report" : "Public match", key: id });
        }
      } catch (e) {
        setError(e instanceof Error ? e.message : "Couldn’t read these events.");
      }
    } catch {
      if (id === request.current) setError(local ? "Couldn’t read the file. Choose a valid JSON match report."
        : "Couldn’t read this public match. Try again or open a saved report.");
    } finally {
      if (id === request.current) setBusy(false);
    }
  }

  return (
    <div className="grid min-w-0 grid-cols-1 gap-4">
      <section className={panel}>
        <h2 className="text-lg font-bold">Review a match</h2>
        <p className="mt-1 text-sm leading-relaxed text-silver">
          Open a MJOLNIR match JSON file to inspect kills with no victim seat, or load
          {" "}<code>pve_check.json</code> from <code>/pve save</code> to compare bodies and hints.
          Files stay in this tab. Saved totals omit names, seats and raw events.
        </p>
        {publicId && (
          <div className="mt-3 flex flex-wrap items-center gap-3 text-sm">
            <button className={buttonClass} disabled={busy} onClick={() => open()}>Read public events</button>
            <a className="break-all text-gold underline" href={`/matches/${publicId}`}>View match {publicId.slice(0, 8)}</a>
          </div>
        )}
        <div className="mt-4 flex flex-wrap items-center gap-2">
          <input hidden ref={file} type="file" accept=".json,application/json" aria-label="Match JSON" onChange={(e) => {
            const chosen = e.target.files?.[0];
            e.target.value = "";
            if (chosen) void open(chosen);
          }} />
          <button className={buttonClass} onClick={() => file.current?.click()}>
            <FileJson size={16} aria-hidden /> Open JSON
          </button>
          {data !== example && <button className={buttonClass} onClick={() => reset(example)}>Try match example</button>}
          {data !== hudExample && <button className={buttonClass} onClick={() => reset(hudExample)}>Try HUD example</button>}
          {(data || busy || error) && <button className={buttonClass} onClick={() => reset(null)}>
            <RotateCcw size={15} aria-hidden /> Clear report
          </button>}
        </div>
        {busy && <p role="status" className="mt-3 text-sm text-silver">Reading events…</p>}
        {error && <p role="alert" className="mt-3 text-sm text-gold">{error}</p>}
      </section>
      {data && ("report" in data
        ? <Results key={data.key} report={data.report} source={data.source} />
        : <HudCheck data={data.check} source={data.source} />)}
    </div>
  );
}
