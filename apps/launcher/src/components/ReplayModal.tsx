import { useEffect, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { getLocale, t } from "../i18n";
import { openUrl, revealItemInDir } from "@tauri-apps/plugin-opener";
import { HUB_SITE } from "../hub/client";
import Dialog from "./Dialog";
import { Play } from "lucide-react";
import { replayMessage, useReplayPlayer } from "../launch/ReplayPlayer";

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
  const mib = bytes / (1024 * 1024);
  const locale = getLocale();
  const value = locale === "en" ? mib.toFixed(2) : mib.toLocaleString(locale, {
    useGrouping: false, minimumFractionDigits: 2, maximumFractionDigits: 2,
  });
  return value + " MiB";
}

export function BookmarkList({ items }: { items: ReplayBookmark[] }) {
  return (
    <ol className="mt-2 max-h-40 overflow-y-auto rounded-lg bg-surface-primary p-2 text-xs">
      {items.map((bookmark, i) => (
        <li key={i} className="flex items-baseline gap-3 px-2 py-1.5 text-text-primary">
          <span className="font-mono text-mjolnir-gold">{formatDuration(bookmark.t_ms)}</span>
          <span className="flex-1 min-w-0 break-words select-text">{bookmark.label}</span>
          <span className="text-text-secondary text-[11px] tabular-nums">{t("play.film.tick", "Tick {tick}", { tick: bookmark.tick })}</span>
        </li>
      ))}
    </ol>
  );
}

function downloadMessage(message: string): string {
  const offline = /^Replay (\S+) unavailable \(HTTP (\d+)\)$/.exec(message);
  if (offline) return t("play.film.download.offline", "Replay {id} unavailable (HTTP {status})", { id: offline[1], status: offline[2] });
  const failed = /^Download failed \(HTTP (\d+)\)$/.exec(message);
  if (failed) return t("play.film.download.http", "Download failed (HTTP {status})", { status: failed[1] });
  switch (message) {
    case "Invalid replay identifier": return t("play.film.download.id", "Invalid replay identifier");
    case "Invalid replay filename": return t("play.film.download.filename", "Invalid replay filename");
    case "Missing destination folder": return t("play.film.download.destination", "Missing destination folder");
    case "Downloaded size does not match the recording.": return t("play.film.download.size", "Downloaded size does not match the recording.");
    case "Downloaded replay exceeds size limits": return t("play.film.download.limit", "Downloaded replay exceeds size limits");
    case "Decompressed replay exceeds 256 MiB safety limit": return t("play.film.download.large", "Decompressed replay exceeds 256 MiB safety limit");
    case "Unsupported replay encoding.": return t("play.film.download.encoding", "Unsupported replay encoding.");
    case "Replay size does not match Hub metadata.": return t("play.film.download.metadata", "Replay size does not match Hub metadata.");
    case "The download is not a Halo saved film.": return t("play.film.download.format", "The download is not a Halo saved film.");
    case "This recording is already in Theater.": return t("play.film.download.installed", "This recording is already in Theater.");
    case "A recording with this name is already in Theater.": return t("play.film.download.exists", "A recording with this name is already in Theater.");
    case "The Hub returned a different recording.": return t("play.film.download.wrong", "The Hub returned a different recording.");
    case "Replay exceeds 24 MiB ceiling": return t("play.film.download.compressed", "Replay exceeds 24 MiB ceiling");
    default: return replayMessage(message);
  }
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
    <Dialog title={t("play.film.community", "Community recording")} busy={installing} onClose={onClose}>
      <div className="space-y-4 text-[13px] text-text-secondary">
        {!meta && !error && <p role="status">{t("play.film.loading", "Loading recording…")}</p>}
        {error && <p role="alert" className="text-accent-red">{downloadMessage(error)}</p>}
        {meta && (
          <>
            <div className="rounded-lg border border-border-subtle bg-surface-primary p-3">
              <p className="font-medium text-text-primary break-all">{meta.film_name}</p>
              <p className="mt-1">{t("play.film.sizes", "{duration} · {download} download · {installed} installed", {
                duration: formatDuration(meta.duration_ms), download: formatMib(meta.compressed_bytes), installed: formatMib(meta.raw_bytes),
              })}</p>
            </div>
            {meta.bookmarks.length > 0 && (
              <div>
                <h3 className="font-semibold text-text-primary">{t("play.film.bookmarks", "Bookmarks ({count})", { count: meta.bookmarks.length })}</h3>
                <BookmarkList items={meta.bookmarks} />
              </div>
            )}
            {installed ? (
              <div>
                <p role="status" className="text-accent-green break-all">{t("play.film.installed", "Installed {name} in Theater.", { name: installed.film_name })}</p>
                <button className="text-link mt-2"
                  onClick={() => void revealItemInDir(installed.film_path).catch((e) => setError(String(e)))}>
                  {t("play.film.explorer", "Show in Explorer")}
                </button>
              </div>
            ) : (
              <p>{t("play.film.how", "Install the recording for later or play it in Halo now. Playback needs the matching map and compatible game version and mods.")}</p>
            )}
            <div className="flex flex-wrap items-center justify-end gap-2">
              {installed ? (
                <button className="subtle-button" onClick={onClose} disabled={installing}>{t("play.done", "Done")}</button>
              ) : (
                <>
                  <button className="text-link mr-auto" disabled={installing} onClick={() =>
                    void openUrl(`${HUB_SITE}/api/v1/matches/replays/${encodeURIComponent(replayId)}/download`)
                      .catch((e) => setError(String(e)))}>
                    .film.gz ↗
                  </button>
                  <button className="subtle-button" disabled={installing} onClick={() => void installReplay(false)}>
                    {t("play.film.install", "Install in Theater")}
                  </button>
                </>
              )}
              <button className="gold-button" disabled={installing || player.busy} onClick={() => void installReplay(true)}>
                <Play size={14} fill="currentColor" /> {installing ? t("play.film.preparing", "Preparing…") : installed ? t("play.film.play", "Play") : t("play.film.install_play", "Install & play")}
              </button>
            </div>
          </>
        )}
      </div>
    </Dialog>
  );
}
