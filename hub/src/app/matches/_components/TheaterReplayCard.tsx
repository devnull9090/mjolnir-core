"use client";

import { useState } from "react";
import { Check, ChevronDown, ChevronUp, Copy, Download, Film, Sparkles } from "lucide-react";

import type { MatchDetail } from "@/lib/api/matches";
import { Pill, SectionHeading } from "../../components/ui";
import { duration } from "./format";

type Replay = NonNullable<MatchDetail["replay"]>;

const KIND_LABELS: Record<string, string> = {
  kill: "Kill",
  kill_multikill: "Multi-kill",
  medal: "Medal",
  objective: "Objective",
  round: "Round",
};

/**
 * Interactive Theater Saved Film replay card on match detail pages:
 * displays raw->gzip size savings, auto vs optional share badge, highlight
 * bookmarks (with copyable tick markers), download, and `mjolnir://replay/<id>`.
 */
export function TheaterReplayCard({ replay }: { replay: Replay }) {
  const [expanded, setExpanded] = useState(replay.bookmarks.length > 0 && replay.bookmarks.length <= 12);
  const [copiedTick, setCopiedTick] = useState<number | null>(null);

  const mib = (b: number) => `${(b / (1024 * 1024)).toFixed(2)} MiB`;
  const ratio =
    replay.raw_bytes > replay.compressed_bytes && replay.compressed_bytes > 0
      ? `${(replay.raw_bytes / replay.compressed_bytes).toFixed(1)}x smaller`
      : null;

  function copyTick(tick: number) {
    void navigator.clipboard?.writeText(String(tick));
    setCopiedTick(tick);
    setTimeout(() => setCopiedTick((cur) => (cur === tick ? null : cur)), 1500);
  }

  return (
    <section aria-labelledby="theater-replay" className="my-12">
      <SectionHeading id="theater-replay">Theater Replay</SectionHeading>
      <div className="rounded-2xl border border-border bg-surface p-5">
        <div className="flex flex-col gap-4 sm:flex-row sm:items-center sm:justify-between">
          <div className="min-w-0">
            <div className="mb-1.5 flex flex-wrap items-center gap-2">
              <Film aria-hidden className="h-4 w-4 text-gold" />
              <span className="truncate font-bold text-foreground">{replay.film_name}</span>
              <Pill tone={replay.auto_uploaded ? "gold" : "neutral"}>
                {replay.auto_uploaded ? "Auto-attached" : "Shared replay"}
              </Pill>
              {ratio && <Pill tone="green">{ratio}</Pill>}
            </div>
            <p className="text-sm text-text-muted tabular-nums">
              {mib(replay.compressed_bytes)} ({replay.encoding}
              {replay.raw_bytes > replay.compressed_bytes ? ` from ${mib(replay.raw_bytes)} raw` : ""}) ·{" "}
              {replay.tick_rate} Hz · {replay.bookmarks.length} highlight{replay.bookmarks.length === 1 ? "" : "s"} ·{" "}
              {replay.downloads} download{replay.downloads === 1 ? "" : "s"}
            </p>
          </div>
          <div className="flex flex-wrap gap-2.5 shrink-0">
            <a
              href={replay.download_url}
              className="inline-flex items-center gap-2 rounded-lg border border-border bg-surface-raised px-4 py-2 text-sm font-semibold text-foreground transition-colors hover:border-gold/50 hover:text-gold"
            >
              <Download aria-hidden className="h-4 w-4" />
              Download .{replay.encoding === "gzip" ? "film.gz" : "film"}
            </a>
            <a
              href={`mjolnir://replay/${replay.id}`}
              className="inline-flex items-center gap-2 rounded-lg bg-gold px-4 py-2 text-sm font-bold text-background transition-opacity hover:opacity-90"
            >
              Open in Theater
            </a>
          </div>
        </div>

        {replay.bookmarks.length > 0 && (
          <div className="mt-4 border-t border-border pt-3">
            <button
              type="button"
              onClick={() => setExpanded((v) => !v)}
              className="inline-flex items-center gap-1.5 text-xs font-semibold uppercase tracking-wider text-text-muted hover:text-gold cursor-pointer"
            >
              <Sparkles aria-hidden className="h-3.5 w-3.5 text-gold" />
              Highlight bookmarks ({replay.bookmarks.length})
              {expanded ? <ChevronUp className="h-3.5 w-3.5" /> : <ChevronDown className="h-3.5 w-3.5" />}
            </button>
            {expanded && (
              <ol className="mt-3 grid gap-2 sm:grid-cols-2 lg:grid-cols-3 max-h-64 overflow-y-auto pr-1">
                {replay.bookmarks.map((bm, i) => (
                  <li
                    key={`${bm.tick}-${i}`}
                    className="flex items-center justify-between gap-2 rounded-lg border border-border bg-surface-raised/60 px-3 py-2 text-xs"
                  >
                    <div className="min-w-0">
                      <div className="flex items-center gap-2">
                        <span className="font-mono font-bold text-gold tabular-nums">{duration(bm.t_ms)}</span>
                        <span className="rounded bg-border/60 px-1.5 py-0.5 text-[10px] uppercase tracking-wide text-text-muted">
                          {KIND_LABELS[bm.kind] ?? bm.kind}
                        </span>
                      </div>
                      <p className="mt-0.5 truncate font-medium text-foreground">{bm.label}</p>
                    </div>
                    <button
                      type="button"
                      onClick={() => copyTick(bm.tick)}
                      title={`Copy seek tick ${bm.tick}`}
                      className="inline-flex shrink-0 items-center gap-1 rounded border border-border px-2 py-1 font-mono text-[11px] text-text-muted hover:border-gold/50 hover:text-gold cursor-pointer"
                    >
                      {copiedTick === bm.tick ? <Check className="h-3 w-3 text-accent-green" /> : <Copy className="h-3 w-3" />}
                      {bm.tick}
                    </button>
                  </li>
                ))}
              </ol>
            )}
          </div>
        )}
      </div>
    </section>
  );
}
