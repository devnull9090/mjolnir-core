import { useEffect, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { openUrl, revealItemInDir } from "@tauri-apps/plugin-opener";
import { HUB_SITE } from "../hub/client";
import Dialog from "./Dialog";
import { Play } from "lucide-react";
import { useReplayPlayer } from "../launch/ReplayPlayer";

export type ReplayBookmark = {
  t_ms: number;
  tick: number;
  kind: string;
  label: string;
  player_index: number;
};

export type HubReplayMeta = {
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
  revision: string;
  film_path: string;
  bookmarks_path: string;
  bytes: number;
  bookmark_count: number;
};

export function formatDuration(ms: number): string {
  const sec = Math.max(0, Math.floor(ms / 1000));
  const h = Math.floor(sec / 3600);
  const m = Math.floor((sec % 3600) / 60);
  return [h || null, h ? String(m).padStart(2, "0") : m, String(sec % 60).padStart(2, "0")]
    .filter((n) => n !== null).join(":");
}

export function formatMib(bytes: number): string {
  return `${(bytes / (1024 * 1024)).toFixed(2)} MiB`;
}

export function BookmarkList({ items }: { items: ReplayBookmark[] }) {
  return (
    <ol className="mt-2 max-h-40 overflow-y-auto rounded-lg bg-surface-primary p-2 text-xs">
      {items.map((bookmark, i) => (
        <li key={i} className="flex items-baseline gap-3 px-2 py-1.5 text-text-primary">
          <span className="font-mono text-mjolnir-gold">{formatDuration(bookmark.t_ms)}</span>
          <span className="flex-1 min-w-0 break-words select-text">{bookmark.label}</span>
          <span className="text-text-secondary text-[11px] tabular-nums">Tick {bookmark.tick}</span>
        </li>
      ))}
    </ol>
  );
}

export default function ReplayModal({
  replayId, onClose, onInstalled,
}: {
  replayId: string;
  onClose: () => void;
  onInstalled: () => void;
}) {
  const player = useReplayPlayer();
  const [meta, setMeta] = useState<HubReplayMeta | null>(null);
  const [installing, setInstalling] = useState(false);
  const [installed, setInstalled] = useState<InstalledReplayResult | null>(null);
  const [error, setError] = useState("");

  useEffect(() => {
    let cancelled = false;
    invoke<HubReplayMeta>("fetch_hub_replay", { id: replayId })
      .then((res) => { if (!cancelled) setMeta(res); })
      .catch((e) => { if (!cancelled) setError(String(e)); });
    return () => { cancelled = true; };
  }, [replayId]);

  const installReplay = async (andLaunch: boolean) => {
    if (!meta || installing) return;
    setInstalling(true);
    setError("");
    try {
      const result = installed ?? await invoke<InstalledReplayResult>("install_hub_replay", { id: replayId });
      if (!installed) {
        setInstalled(result);
        onInstalled();
      }
      if (andLaunch) {
        // Close the native modal so the launch checks are accessible.
        onClose();
        player.play({ film_name: result.film_name, profile: null, revision: result.revision }, result.film_name);
      }
    } catch (e) {
      setError(String(e));
    } finally {
      setInstalling(false);
    }
  };

  return (
    <Dialog title="Community recording" busy={installing} onClose={onClose}>
      <div className="space-y-4 text-[13px] text-text-secondary">
        {!meta && !error && <p role="status">Loading recording…</p>}
        {error && <p role="alert" className="text-accent-red">{error}</p>}
        {meta && (
          <>
            <div className="rounded-lg border border-border-subtle bg-surface-primary p-3">
              <p className="font-medium text-text-primary break-all">{meta.film_name}</p>
              <p className="mt-1">{formatDuration(meta.duration_ms)} · {formatMib(meta.compressed_bytes)} download · {formatMib(meta.raw_bytes)} installed</p>
            </div>
            {meta.bookmarks.length > 0 && (
              <div>
                <h3 className="font-semibold text-text-primary">Bookmarks ({meta.bookmarks.length})</h3>
                <BookmarkList items={meta.bookmarks} />
              </div>
            )}
            {installed ? (
              <div>
                <p role="status" className="text-accent-green break-all">Installed {installed.film_name} in Theater.</p>
                <button className="text-link mt-2"
                  onClick={() => void revealItemInDir(installed.film_path).catch((e) => setError(String(e)))}>
                  Show in Explorer
                </button>
              </div>
            ) : (
              <p>Install the recording for later or play it in Halo now. Playback needs the matching map and compatible game version and mods.</p>
            )}
            <div className="flex flex-wrap items-center justify-end gap-2">
              {installed ? (
                <button className="subtle-button" onClick={onClose} disabled={installing}>Done</button>
              ) : (
                <>
                  <button className="text-link mr-auto" disabled={installing} onClick={() =>
                    void openUrl(`${HUB_SITE}/api/v1/matches/replays/${encodeURIComponent(replayId)}/download`)
                      .catch((e) => setError(String(e)))}>
                    .film.gz ↗
                  </button>
                  <button className="subtle-button" disabled={installing} onClick={() => void installReplay(false)}>
                    Install in Theater
                  </button>
                </>
              )}
              <button className="gold-button" disabled={installing || player.busy} onClick={() => void installReplay(true)}>
                <Play size={14} fill="currentColor" /> {installing ? "Preparing…" : installed ? "Play" : "Install & play"}
              </button>
            </div>
          </>
        )}
      </div>
    </Dialog>
  );
}
