import { useCallback, useEffect, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { openUrl, revealItemInDir } from "@tauri-apps/plugin-opener";
import { ActionButton, ErrorNote, RefreshIcon, Spinner } from "@mjolnir/hub-kit";

interface ToolStatus {
  id: string;
  name: string;
  description: string;
  installed_version: string | null;
  latest_version: string | null;
  update_available: boolean;
  size: number;
  /** Why the latest version is unknown, when it is. */
  error: string | null;
}

interface ToolProgress {
  id: string;
  stage: string;
  message: string;
  percent: number;
}

interface LocalReplayEntry {
  film_name: string;
  path: string;
  bytes: number;
  has_bookmarks: boolean;
  map_code?: string | null;
  game_type?: string | null;
  duration_ms?: number | null;
  tick_count?: number | null;
  recorded_label?: string | null;
  uploaded_url?: string | null;
  bookmark_count?: number;
}

function replayDuration(ms?: number | null): string | null {
  if (!ms || ms <= 0) return null;
  const totalSec = Math.floor(ms / 1000);
  const h = Math.floor(totalSec / 3600);
  const m = Math.floor((totalSec % 3600) / 60);
  const s = totalSec % 60;
  if (h > 0) return `${h}:${String(m).padStart(2, "0")}:${String(s).padStart(2, "0")}`;
  return `${m}:${String(s).padStart(2, "0")}`;
}

function humanSize(bytes: number): string {
  if (!bytes) return "";
  return `${(bytes / 1_048_576).toFixed(1)} MB`;
}

function replaySize(bytes: number): string {
  if (bytes >= 1_048_576) return `${(bytes / 1_048_576).toFixed(2)} MiB`;
  return `${Math.max(1, Math.round(bytes / 1024))} KiB`;
}

export default function Tools() {
  const [tools, setTools] = useState<ToolStatus[]>([]);
  const [loading, setLoading] = useState(true);
  const [loadError, setLoadError] = useState<string | null>(null);
  const [progress, setProgress] = useState<Record<string, ToolProgress>>({});
  const [errors, setErrors] = useState<Record<string, string>>({});
  const [replays, setReplays] = useState<LocalReplayEntry[]>([]);

  const refresh = useCallback(async () => {
    setLoading(true);
    try {
      const [toolList, localReplays] = await Promise.all([
        invoke<ToolStatus[]>("get_tools"),
        invoke<LocalReplayEntry[]>("list_local_replays").catch(() => [] as LocalReplayEntry[]),
      ]);
      setTools(toolList);
      setReplays(localReplays);
      setLoadError(null);
    } catch (e) {
      console.error(e);
      setLoadError(e instanceof Error ? e.message : String(e));
    } finally {
      setLoading(false);
    }
  }, []);

  useEffect(() => {
    void refresh();
  }, [refresh]);

  useEffect(() => {
    const stop = listen<ToolProgress>("tool-progress", (event) => {
      setProgress((p) => ({ ...p, [event.payload.id]: event.payload }));
    });
    return () => {
      void stop.then((unlisten) => unlisten());
    };
  }, []);

  async function install(id: string) {
    setErrors((e) => ({ ...e, [id]: "" }));
    try {
      await invoke("install_tool", { id });
      await refresh();
    } catch (e) {
      setErrors((prev) => ({ ...prev, [id]: String(e) }));
    } finally {
      setProgress((p) => {
        const next = { ...p };
        delete next[id];
        return next;
      });
    }
  }

  async function launch(id: string) {
    setErrors((e) => ({ ...e, [id]: "" }));
    try {
      await invoke("launch_tool", { id });
    } catch (e) {
      setErrors((prev) => ({ ...prev, [id]: String(e) }));
    }
  }

  async function uninstall(id: string) {
    try {
      await invoke("uninstall_tool", { id });
      await refresh();
    } catch (e) {
      setErrors((prev) => ({ ...prev, [id]: String(e) }));
    }
  }

  if (loading && tools.length === 0) {
    return (
      <div className="max-w-5xl mx-auto flex items-center gap-2 text-sm text-text-secondary">
        <Spinner className="w-4 h-4" /> Checking for tools…
      </div>
    );
  }

  return (
    <div className="space-y-4 max-w-5xl mx-auto">
      <div className="flex flex-wrap items-center justify-between gap-3">
        <div>
          <h2 className="text-xl font-bold">Tools</h2>
          <p className="text-sm text-text-secondary mt-0.5">
            Companion apps, downloaded and kept up to date by the launcher.
          </p>
        </div>
        <ActionButton
          tone="neutral"
          size="sm"
          onClick={() => void refresh()}
          disabled={loading}
        >
          <RefreshIcon className={`w-3.5 h-3.5 ${loading ? "animate-spin" : ""}`} />
          Refresh
        </ActionButton>
      </div>

      {loadError && (
        <ErrorNote>Could not load companion tools ({loadError}).</ErrorNote>
      )}

      {!loadError && tools.length === 0 && (
        <div className="rounded-xl border border-dashed border-border-subtle bg-surface-secondary/50 p-6 text-center text-sm text-text-secondary">
          No companion tools are available right now.
        </div>
      )}

      {tools.map((tool) => {
        const busy = progress[tool.id];
        const installed = tool.installed_version !== null;
        return (
          <div
            key={tool.id}
            className="launcher-card bg-surface-secondary border border-border-subtle rounded-xl p-5 hover:border-mjolnir-gold/40"
          >
            <div className="flex items-start gap-4">
              <div className="flex-1 min-w-0">
                <div className="flex items-center gap-2 flex-wrap">
                  <h3 className="font-semibold">{tool.name}</h3>
                  {installed && (
                    <span className="text-[11px] px-1.5 py-0.5 rounded bg-surface-hover text-text-secondary">
                      v{tool.installed_version}
                    </span>
                  )}
                  {tool.update_available && (
                    <span className="text-[11px] px-1.5 py-0.5 rounded bg-mjolnir-gold/15 text-mjolnir-gold">
                      v{tool.latest_version} available
                    </span>
                  )}
                </div>
                <p className="text-sm text-text-secondary mt-1">{tool.description}</p>

                {!installed && tool.latest_version && (
                  <p className="text-xs text-text-secondary mt-1">
                    v{tool.latest_version}
                    {tool.size ? ` · ${humanSize(tool.size)}` : ""}
                  </p>
                )}
                {tool.error && (
                  <p className="text-xs text-amber-400/80 mt-1">
                    Could not check for updates: {tool.error}
                  </p>
                )}
                {errors[tool.id] && (
                  <p className="text-xs text-red-400 mt-1">{errors[tool.id]}</p>
                )}
              </div>

              <div className="flex items-center gap-2 shrink-0">
                {installed && (
                  <button
                    onClick={() => void launch(tool.id)}
                    disabled={!!busy}
                    className="px-3 py-2 rounded-lg text-sm font-semibold
                      bg-gradient-to-r from-mjolnir-gold to-mjolnir-gold-dim text-surface-primary
                      hover:brightness-110 disabled:opacity-50 cursor-pointer transition-all"
                  >
                    Open
                  </button>
                )}
                {(!installed || tool.update_available) && (
                  <button
                    onClick={() => void install(tool.id)}
                    disabled={!!busy || !tool.latest_version}
                    className="px-3 py-2 rounded-lg text-sm font-medium
                      border border-mjolnir-gold/40 text-mjolnir-gold
                      hover:bg-mjolnir-gold/10 disabled:opacity-40 cursor-pointer transition-all"
                  >
                    {busy ? "Working…" : installed ? "Update" : "Install"}
                  </button>
                )}
                {installed && !busy && (
                  <button
                    onClick={() => void uninstall(tool.id)}
                    className="px-2 py-2 rounded-lg text-xs text-text-secondary
                      hover:text-red-400 hover:bg-surface-hover cursor-pointer transition-all"
                    title="Remove this tool"
                  >
                    Remove
                  </button>
                )}
              </div>
            </div>

            {busy && (
              <div className="mt-3">
                <div className="h-1.5 rounded-full bg-surface-hover overflow-hidden">
                  <div
                    className="h-full bg-mjolnir-gold transition-all duration-200"
                    style={{ width: `${busy.percent}%` }}
                  />
                </div>
                <p className="text-xs text-text-secondary mt-1">{busy.message}</p>
              </div>
            )}
          </div>
        );
      })}

      <div className="pt-4 border-t border-border-subtle space-y-3">
        <div>
          <h3 className="text-lg font-bold">Saved Theater Replays</h3>
          <p className="text-sm text-text-secondary mt-0.5">
            Local `.film` files stored in Halo&apos;s SavedFilms directory (recorded matches and Hub installs).
          </p>
        </div>

        {replays.length === 0 ? (
          <div className="rounded-xl border border-dashed border-border-subtle bg-surface-secondary/50 p-5 text-sm text-text-secondary">
            No local `.film` replays found yet. Recorded multiplayer matches and replays opened via Hub links appear here automatically.
          </div>
        ) : (
          <div className="space-y-2">
            {replays.map((entry) => {
              const duration = replayDuration(entry.duration_ms);
              const bmCount = entry.bookmark_count ?? 0;
              return (
                <div
                  key={entry.path}
                  className="flex items-center justify-between gap-4 rounded-xl border border-border-subtle bg-surface-secondary px-4 py-3"
                >
                  <div className="min-w-0">
                    <div className="flex items-center gap-2 flex-wrap">
                      {entry.map_code && (
                        <span className="text-[11px] px-1.5 py-0.5 rounded bg-accent/15 text-accent font-mono font-semibold">
                          {entry.map_code}
                        </span>
                      )}
                      {entry.game_type && (
                        <span className="text-[11px] px-1.5 py-0.5 rounded border border-border-subtle text-text-secondary font-medium">
                          {entry.game_type}
                        </span>
                      )}
                      <span className="truncate font-semibold text-sm text-text-primary">{entry.film_name}</span>
                      {(entry.has_bookmarks || bmCount > 0) && (
                        <span className="text-[11px] px-1.5 py-0.5 rounded bg-mjolnir-gold/15 text-mjolnir-gold font-medium">
                          {bmCount > 0 ? `${bmCount} Bookmark${bmCount === 1 ? "" : "s"}` : "Bookmarks"}
                        </span>
                      )}
                      {entry.uploaded_url && (
                        <span className="text-[11px] px-1.5 py-0.5 rounded bg-emerald-500/15 text-emerald-300 font-medium">
                          On Hub
                        </span>
                      )}
                    </div>
                    <p className="text-xs text-text-secondary mt-0.5 tabular-nums truncate">
                      {[duration, replaySize(entry.bytes), entry.recorded_label].filter(Boolean).join(" · ")}
                    </p>
                  </div>
                  <div className="flex items-center gap-2 shrink-0">
                    {entry.uploaded_url && (
                      <button
                        type="button"
                        onClick={() => void openUrl(entry.uploaded_url!)}
                        className="px-3 py-1.5 rounded-lg text-xs font-medium border border-emerald-500/40 text-emerald-300 hover:bg-emerald-500/10 cursor-pointer"
                      >
                        View on Hub
                      </button>
                    )}
                    <button
                      type="button"
                      onClick={() => void revealItemInDir(entry.path)}
                      className="px-3 py-1.5 rounded-lg text-xs font-medium border border-border-subtle text-text-secondary hover:text-text-primary hover:border-mjolnir-gold/40 cursor-pointer"
                    >
                      Reveal
                    </button>
                  </div>
                </div>
              );
            })}
          </div>
        )}
      </div>
    </div>
  );
}
