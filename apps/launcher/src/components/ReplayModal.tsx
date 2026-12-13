import { useEffect, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { openUrl, revealItemInDir } from "@tauri-apps/plugin-opener";
import { HUB_SITE } from "../hub/client";
import { usePreflight } from "../launch/preflight";

type ReplayBookmark = {
  t_ms: number;
  tick: number;
  kind: string;
  label: string;
  player_index: number;
};

type HubReplayMeta = {
  id: string;
  host_match_id: string;
  film_name: string;
  encoding: string;
  raw_bytes: number;
  compressed_bytes: number;
  sha256: string;
  duration_ms: number;
  tick_count: number;
  tick_rate: number;
  auto_uploaded: boolean;
  downloads: number;
  bookmarks: ReplayBookmark[];
  download_url: string;
  created_at: string;
};

type InstalledReplayResult = {
  id: string;
  film_name: string;
  film_path: string;
  bookmarks_path: string;
  bytes: number;
  bookmark_count: number;
};

function formatDuration(ms: number): string {
  const sec = Math.max(0, Math.floor(ms / 1000));
  const m = Math.floor(sec / 60);
  const s = sec % 60;
  return `${m}:${String(s).padStart(2, "0")}`;
}

function formatMib(bytes: number): string {
  return `${(bytes / (1024 * 1024)).toFixed(2)} MiB`;
}

export default function ReplayModal({
  replayId,
  onClose,
}: {
  replayId: string | null;
  onClose: () => void;
}) {
  const preflight = usePreflight();
  const [meta, setMeta] = useState<HubReplayMeta | null>(null);
  const [loading, setLoading] = useState(false);
  const [installing, setInstalling] = useState(false);
  const [installed, setInstalled] = useState<InstalledReplayResult | null>(null);
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    if (!replayId) {
      setMeta(null);
      setInstalled(null);
      setError(null);
      return;
    }
    let cancelled = false;
    setLoading(true);
    setError(null);
    setInstalled(null);
    invoke<HubReplayMeta>("fetch_hub_replay", { id: replayId })
      .then((res) => {
        if (!cancelled) setMeta(res);
      })
      .catch((e) => {
        if (!cancelled) setError(String(e));
      })
      .finally(() => {
        if (!cancelled) setLoading(false);
      });
    return () => {
      cancelled = true;
    };
  }, [replayId]);

  if (!replayId) return null;

  const installReplay = async (andLaunch: boolean) => {
    setInstalling(true);
    setError(null);
    try {
      const res = await invoke<InstalledReplayResult>("install_hub_replay", { id: replayId });
      setInstalled(res);
      if (andLaunch) {
        await preflight.run({ launch: () => invoke("launch_game") });
      }
    } catch (e) {
      setError(String(e));
    } finally {
      setInstalling(false);
    }
  };

  return (
    <div
      className="fixed inset-0 z-50 flex items-center justify-center bg-black/70 p-4 backdrop-blur-xs"
      role="dialog"
      aria-modal="true"
      aria-labelledby="replay-modal-title"
    >
      <div className="w-full max-w-xl rounded-2xl border border-border bg-surface-secondary p-6 shadow-2xl">
        <div className="flex items-start justify-between gap-4">
          <div className="min-w-0">
            <p className="text-xs font-bold uppercase tracking-widest text-mjolnir-gold">
              MJOLNIR Theater Replay
            </p>
            <h2 id="replay-modal-title" className="mt-1 truncate text-xl font-bold text-text-primary">
              {meta ? meta.film_name : `Replay ${replayId}`}
            </h2>
          </div>
          <button
            type="button"
            onClick={onClose}
            className="rounded px-2 py-1 text-xs text-text-secondary hover:bg-surface-hover hover:text-text-primary cursor-pointer"
          >
            Close
          </button>
        </div>

        {loading && (
          <p className="mt-4 text-sm text-text-secondary">Loading replay metadata from Hub...</p>
        )}

        {error && (
          <p className="mt-4 rounded-lg border border-red-500/40 bg-red-950/30 px-3 py-2 text-sm text-red-200">
            {error}
          </p>
        )}

        {meta && (
          <div className="mt-4 space-y-4">
            <div className="grid grid-cols-2 gap-2.5 rounded-xl border border-border bg-surface-primary/60 p-3.5 text-xs sm:grid-cols-4">
              <div>
                <p className="text-text-secondary">Download</p>
                <p className="mt-0.5 font-semibold text-text-primary tabular-nums">
                  {formatMib(meta.compressed_bytes)}
                </p>
              </div>
              <div>
                <p className="text-text-secondary">Uncompressed</p>
                <p className="mt-0.5 font-semibold text-text-primary tabular-nums">
                  {formatMib(meta.raw_bytes)}
                </p>
              </div>
              <div>
                <p className="text-text-secondary">Duration</p>
                <p className="mt-0.5 font-semibold text-text-primary tabular-nums">
                  {formatDuration(meta.duration_ms)}
                </p>
              </div>
              <div>
                <p className="text-text-secondary">Highlights</p>
                <p className="mt-0.5 font-semibold text-text-primary tabular-nums">
                  {meta.bookmarks.length}
                </p>
              </div>
            </div>

            {meta.bookmarks.length > 0 && (
              <div>
                <p className="mb-1.5 text-xs font-semibold uppercase tracking-wider text-text-secondary">
                  Highlight Bookmarks
                </p>
                <ul className="max-h-36 space-y-1 overflow-y-auto rounded-lg border border-border bg-surface-primary/40 p-2 text-xs">
                  {meta.bookmarks.slice(0, 12).map((b, i) => (
                    <li key={`${b.tick}-${i}`} className="flex items-center justify-between gap-2 px-1.5 py-0.5">
                      <span className="truncate text-text-primary">
                        <span className="mr-2 font-mono text-mjolnir-gold">{formatDuration(b.t_ms)}</span>
                        {b.label}
                      </span>
                      <span className="shrink-0 font-mono text-[11px] text-text-secondary">
                        tick {b.tick}
                      </span>
                    </li>
                  ))}
                </ul>
              </div>
            )}

            {installed && (
              <div className="rounded-lg border border-emerald-500/40 bg-emerald-950/25 px-3 py-2 text-xs text-emerald-200">
                <p className="font-semibold">
                  Installed {installed.film_name} ({formatMib(installed.bytes)}) to SavedFilms
                </p>
                <button
                  type="button"
                  onClick={() => void revealItemInDir(installed.film_path)}
                  className="mt-1 underline hover:text-white cursor-pointer"
                >
                  Open in Explorer
                </button>
              </div>
            )}
          </div>
        )}

        <div className="mt-6 flex flex-wrap items-center justify-end gap-2.5">
          <button
            type="button"
            onClick={() =>
              void openUrl(`${HUB_SITE}/api/v1/matches/replays/${encodeURIComponent(replayId)}/download`)
            }
            className="rounded-lg border border-border px-3 py-2 text-xs font-semibold text-text-secondary hover:border-mjolnir-gold/50 hover:text-text-primary cursor-pointer"
          >
            Download .film.gz
          </button>
          <button
            type="button"
            disabled={loading || installing}
            onClick={() => void installReplay(false)}
            className="rounded-lg border border-border bg-surface-primary px-3.5 py-2 text-xs font-semibold text-text-primary hover:border-mjolnir-gold/60 disabled:opacity-50 cursor-pointer"
          >
            {installing ? "Installing..." : "Install to SavedFilms"}
          </button>
          <button
            type="button"
            disabled={loading || installing}
            onClick={() => void installReplay(true)}
            className="rounded-lg bg-mjolnir-gold px-4 py-2 text-xs font-bold text-surface-primary hover:brightness-110 disabled:opacity-50 cursor-pointer"
          >
            {installing ? "Preparing..." : "Install & Launch Game"}
          </button>
        </div>
      </div>
    </div>
  );
}
