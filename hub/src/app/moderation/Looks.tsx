"use client";

/**
 * Shared looks awaiting a moderator (docs/armory.md): pictures to review,
 * looks hidden by reports, and open reports.
 *
 * The picture and its thumbnail are shown side by side because the game
 * makes and sends them separately, so one says nothing about the other. A
 * decision carries the exact pair on screen; the server refuses it when the
 * owner has replaced either since.
 */
import { useCallback, useEffect, useState } from "react";
import Link from "next/link";

import type { HubClient, LookAction, LookQueue, QueuedLook } from "@mjolnir/hub-kit";

const QUEUES: { key: LookQueue; label: string; empty: string }[] = [
  { key: "images", label: "Pictures", empty: "No pictures to review." },
  { key: "hidden", label: "Hidden", empty: "Nothing is hidden." },
  { key: "reports", label: "Reported", empty: "Nothing reported." },
];

const ACTIONS: Record<LookAction, { label: string; tone: string }> = {
  approve_image: { label: "Approve picture", tone: "bg-green-500/15 text-green-400 hover:bg-green-500/25" },
  reject_image: { label: "Reject picture", tone: "bg-red-500/15 text-red-400 hover:bg-red-500/25" },
  restore: { label: "Restore", tone: "bg-green-500/15 text-green-400 hover:bg-green-500/25" },
  dismiss_reports: { label: "Dismiss reports", tone: "bg-surface-card text-text-muted hover:text-foreground" },
  hide: { label: "Hide look", tone: "bg-red-500/15 text-red-400 hover:bg-red-500/25" },
  remove: { label: "Remove for good", tone: "bg-red-500/15 text-red-400 hover:bg-red-500/25" },
};

function actionsFor(l: QueuedLook): LookAction[] {
  return [
    ...(l.image_status === "pending" ? (["approve_image", "reject_image"] as const) : []),
    ...(l.status === "hidden" ? (["restore"] as const) : l.reports.length ? (["dismiss_reports"] as const) : []),
    ...(l.status === "published" ? (["hide"] as const) : []),
    "remove",
  ];
}

export function Looks({
  client,
  onError,
  onPending,
}: {
  client: HubClient;
  onError: (message: string | null) => void;
  onPending: (count: number) => void;
}) {
  const [queue, setQueue] = useState<LookQueue>("images");
  const [looks, setLooks] = useState<QueuedLook[] | null>(null);
  const [busy, setBusy] = useState<string | null>(null);

  const load = useCallback(
    () =>
      client
        .listModerationLooks(queue)
        .then((r) => {
          setLooks(r);
          if (queue === "images") onPending(r.length);
        })
        .catch((e) => onError(e instanceof Error ? e.message : String(e))),
    [client, queue, onError, onPending],
  );
  useEffect(() => void load(), [load]);

  const decide = async (look: QueuedLook, action: LookAction) => {
    if (action === "remove" && !window.confirm(`Remove "${look.name}" and its picture for good?`)) return;
    setBusy(look.id);
    onError(null);
    try {
      await client.decideLook(look, action);
    } catch (e) {
      onError(e instanceof Error ? e.message : String(e));
    } finally {
      await load();
      setBusy(null);
    }
  };

  return (
    <section>
      <div className="mb-4 flex flex-wrap items-center gap-2">
        {QUEUES.map((q) => (
          <button
            key={q.key}
            type="button"
            aria-pressed={queue === q.key}
            onClick={() => {
              if (q.key === queue) return;
              setLooks(null);
              setQueue(q.key);
            }}
            className={`rounded-lg border px-3 py-1.5 text-xs font-semibold cursor-pointer ${
              queue === q.key ? "border-gold/60 text-gold" : "border-border text-text-muted hover:text-foreground"
            }`}
          >
            {q.label}
          </button>
        ))}
      </div>

      {looks === null ? (
        <p className="text-text-dim text-sm">Loading…</p>
      ) : looks.length === 0 ? (
        <p className="text-text-dim text-sm">{QUEUES.find((q) => q.key === queue)!.empty}</p>
      ) : (
        <div className="space-y-4">
          {looks.map((l) => (
            <div key={l.id} className="rounded-lg border border-border p-4">
              <p className="mb-1 text-sm break-words">
                <Link href={`/looks/${l.code}`} className="font-semibold text-gold hover:underline">
                  {l.name}
                </Link>{" "}
                <span className="text-text-dim">
                  by{" "}
                  <Link href={`/users/${l.owner.id}`} className="text-text-muted hover:underline">
                    {l.owner.name}
                  </Link>{" "}
                  · {l.visibility} · {l.status} · picture {l.image_status}
                </span>
              </p>
              {l.description && <p className="mb-2 text-sm text-text-muted break-words">{l.description}</p>}
              {(l.image_url || l.thumb_url) && (
                <div className="my-3 grid gap-3 sm:grid-cols-2">
                  {(["image_url", "thumb_url"] as const).map((k) => (
                    <figure key={k}>
                      {l[k] ? (
                        <a href={l[k]} target="_blank" rel="noreferrer">
                          {/* eslint-disable-next-line @next/next/no-img-element */}
                          <img src={l[k]} alt="" className="aspect-video w-full rounded-lg border border-border object-contain" />
                        </a>
                      ) : (
                        <div className="aspect-video rounded-lg border border-dashed border-border" />
                      )}
                      <figcaption className="mt-1 text-xs text-text-dim">
                        {k === "image_url" ? "Picture" : "Thumbnail"}
                        {l[k] ? "" : " (not sent)"}
                      </figcaption>
                    </figure>
                  ))}
                </div>
              )}
              {l.reports.length > 0 && (
                <ul className="my-2 space-y-1 text-sm text-text-muted">
                  {l.reports.map((r) => (
                    <li key={r.id} className="break-words">
                      <span className="font-semibold text-red-400">{r.reason}</span> from {r.reporter}
                      {r.detail && `: ${r.detail}`}
                    </li>
                  ))}
                </ul>
              )}
              <div className="mt-3 flex flex-wrap gap-2">
                {actionsFor(l).map((a) => (
                  <button
                    key={a}
                    type="button"
                    onClick={() => void decide(l, a)}
                    disabled={busy === l.id}
                    className={`px-3 py-1.5 text-xs font-semibold rounded-lg disabled:opacity-40 transition-colors cursor-pointer ${ACTIONS[a].tone}`}
                  >
                    {ACTIONS[a].label}
                  </button>
                ))}
              </div>
            </div>
          ))}
        </div>
      )}
    </section>
  );
}
