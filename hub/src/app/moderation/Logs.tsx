"use client";

/**
 * Developer logs players sent from the launcher (docs/log_reports.md, #499).
 *
 * Admins only, like crash reports: the zips carry a player's own IDs and the
 * names of the players they played with. Each row is one send, newest first,
 * with the player's note and their clock, since the mods' logs are in the
 * sender's local time with no date or zone.
 */
import { useCallback, useEffect, useState } from "react";
import { Download } from "lucide-react";

import type { HubClient, LogReport } from "@mjolnir/hub-kit";
import { formatBytes } from "@mjolnir/hub-kit";

const PAGE = 100;

function when(iso: string): string {
  return iso.slice(0, 16).replace("T", " ");
}

/** `-300` → `UTC-05:00`. */
function zone(offset: number | null): string | null {
  if (offset === null) return null;
  const abs = Math.abs(offset);
  return `UTC${offset < 0 ? "-" : "+"}${String(Math.floor(abs / 60)).padStart(2, "0")}:${String(abs % 60).padStart(2, "0")}`;
}

export function Logs({ client, onError }: { client: HubClient; onError: (message: string | null) => void }) {
  const [reports, setReports] = useState<LogReport[] | null>(null);
  const [more, setMore] = useState(false);

  const fail = useCallback((e: unknown) => onError(e instanceof Error ? e.message : String(e)), [onError]);

  useEffect(() => {
    client
      .listLogReports({ limit: PAGE })
      .then((r) => {
        setReports(r);
        setMore(r.length === PAGE);
      })
      .catch(fail);
  }, [client, fail]);

  const older = () => {
    const last = reports?.[reports.length - 1];
    if (!last) return;
    client
      .listLogReports({ before: last.created_at, limit: PAGE })
      .then((r) => {
        setReports((prev) => [...(prev ?? []), ...r]);
        setMore(r.length === PAGE);
      })
      .catch(fail);
  };

  return (
    <section>
      <h2 className="text-sm font-bold uppercase text-text-dim mb-3">
        Developer logs{reports ? ` · ${reports.length}${more ? "+" : ""}` : ""}
      </h2>
      {reports === null ? (
        <p className="text-text-dim text-sm">Loading…</p>
      ) : reports.length === 0 ? (
        <p className="text-text-dim text-sm">No logs sent yet.</p>
      ) : (
        <div className="space-y-2">
          {reports.map((r) => (
            <div key={r.id} className="rounded-lg border border-border p-3">
              <div className="flex flex-wrap items-center gap-x-4 gap-y-1 text-xs">
                <span className="text-sm text-foreground">{r.user.name}</span>
                {r.user.username !== r.user.name && <span className="text-text-dim">@{r.user.username}</span>}
                <span className="text-text-dim">{when(r.created_at)} UTC</span>
                {(r.sent_local || r.utc_offset_minutes !== null) && (
                  <span className="text-text-muted" title="The sender's clock: their logs are in this local time">
                    their clock {[r.sent_local, zone(r.utc_offset_minutes)].filter(Boolean).join(" · ")}
                  </span>
                )}
                <span className="text-text-dim">
                  {r.file_count} file{r.file_count === 1 ? "" : "s"}
                  {r.raw_bytes !== null ? ` · ${formatBytes(r.raw_bytes)}` : ""}
                </span>
                {r.launcher_version && <span className="text-text-dim">launcher {r.launcher_version}</span>}
                <span className="ml-auto">
                  {r.has_bundle ? (
                    <a href={client.logReportFileUrl(r.id)} className="flex items-center gap-1 text-gold hover:underline">
                      <Download className="w-3 h-3" />
                      Zip{r.bundle_bytes ? ` (${formatBytes(r.bundle_bytes)})` : ""}
                    </a>
                  ) : (
                    <span className="text-text-dim">upload did not finish</span>
                  )}
                </span>
              </div>
              {r.note && <p className="mt-2 text-sm text-text-muted whitespace-pre-wrap break-words">{r.note}</p>}
            </div>
          ))}
          {more && (
            <button onClick={older} className="text-xs text-gold hover:underline cursor-pointer">
              Older
            </button>
          )}
        </div>
      )}
    </section>
  );
}
