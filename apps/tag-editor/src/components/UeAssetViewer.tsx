import { useEffect, useState } from "react";
import { api, type UeAssetView } from "../lib/api";
import { useEditor } from "../stores/editor-store";

/**
 * Cooked Unreal package property inspector & editor (`ue-asset::edit`).
 * Changes validate round-trip immediately against the cooked Zen package and
 * save into the active mod's `ue_edits` for `_P` override baking.
 */
export function UeAssetViewer({ packagePath }: { packagePath: string }) {
  const refreshProject = useEditor((s) => s.refreshProject);
  const project = useEditor((s) => s.project);
  const [view, setView] = useState<UeAssetView | null>(null);
  const [selectedExport, setSelectedExport] = useState<number | undefined>(undefined);
  const [loading, setLoading] = useState(true);
  const [error, setError] = useState<string | null>(null);
  const [drafts, setDrafts] = useState<Record<string, string>>({});
  const [filter, setFilter] = useState("");
  const [busyPath, setBusyPath] = useState<string | null>(null);
  const [statusMsg, setStatusMsg] = useState<string | null>(null);

  useEffect(() => {
    setSelectedExport(undefined);
  }, [packagePath]);

  useEffect(() => {
    let stale = false;
    setLoading(true);
    setError(null);
    api
      .ueReadAsset(packagePath, selectedExport)
      .then((res) => {
        if (stale) return;
        setView(res);
        setDrafts({});
      })
      .catch((e) => {
        if (!stale) setError(String(e));
      })
      .finally(() => {
        if (!stale) setLoading(false);
      });
    return () => {
      stale = true;
    };
  }, [packagePath, selectedExport]);

  async function applyProperty(path: string, value: string) {
    if (!view) return;
    setBusyPath(path);
    setError(null);
    setStatusMsg(null);
    try {
      const updated = await api.ueSetProperty(
        packagePath,
        view.selected_export,
        path,
        value,
      );
      setView(updated);
      setDrafts((prev) => {
        const next = { ...prev };
        delete next[path];
        return next;
      });
      setStatusMsg(
        project
          ? `Validated & queued '${path}' in ${project.meta.name}`
          : `Validated '${path}' (open/create a mod project to persist & bake)`,
      );
      if (project) await refreshProject();
    } catch (e) {
      setError(String(e));
    } finally {
      setBusyPath(null);
    }
  }

  async function revertProperty(path: string) {
    if (!view) return;
    setBusyPath(path);
    setError(null);
    try {
      const updated = await api.ueRevertProperty(packagePath, view.selected_export, path);
      setView(updated);
      if (project) await refreshProject();
    } catch (e) {
      setError(String(e));
    } finally {
      setBusyPath(null);
    }
  }

  async function revertAllAsset() {
    setError(null);
    await api.ueRevertAsset(packagePath);
    const reloaded = await api.ueReadAsset(packagePath, view?.selected_export);
    setView(reloaded);
    setDrafts({});
    if (project) await refreshProject();
    setStatusMsg("Reverted all pending edits on this Unreal package");
  }

  const q = filter.trim().toLowerCase();
  const rows = (view?.properties ?? []).filter(
    (r) =>
      !q ||
      r.path.toLowerCase().includes(q) ||
      r.kind.toLowerCase().includes(q) ||
      r.value.toLowerCase().includes(q),
  );

  return (
    <div className="flex min-h-0 flex-1 flex-col">
      <div className="border-b border-border-subtle px-6 py-4">
        <div className="flex flex-wrap items-center gap-3">
          <span className="font-mono text-[10px] uppercase tracking-wider text-accent-purple">
            unreal zen package
          </span>
          <h2 className="min-w-0 flex-1 truncate font-mono text-sm text-text-primary">
            {packagePath}
          </h2>
          {view && view.properties.some((p) => p.edited) && (
            <button
              type="button"
              onClick={() => void revertAllAsset()}
              className="border border-accent-red/50 px-2 py-0.5 font-mono text-[10px] text-accent-red hover:bg-accent-red/10"
            >
              revert asset
            </button>
          )}
        </div>

        {view && (
          <div className="mt-3 flex flex-wrap items-center gap-2 font-mono text-xs">
            <span className="text-[10px] uppercase tracking-wider text-text-dim">export:</span>
            <select
              value={view.selected_export}
              onChange={(e) => setSelectedExport(Number(e.target.value))}
              className="max-w-md border border-border-subtle bg-surface-card px-2 py-1 text-text-primary outline-none focus:border-mjolnir-gold"
            >
              {view.exports.map((ex) => (
                <option key={ex.index} value={ex.index}>
                  [{ex.index}] {ex.name} ({ex.class})
                </option>
              ))}
            </select>
            <span className="text-[11px] text-mjolnir-gold">{view.class_name}</span>
            <input
              value={filter}
              onChange={(e) => setFilter(e.target.value)}
              placeholder="Filter property path or value…"
              className="ml-auto w-64 border border-border-subtle bg-surface-card px-2 py-1 text-xs text-text-primary outline-none placeholder:text-text-dim focus:border-mjolnir-gold"
            />
          </div>
        )}
        {statusMsg && (
          <p className="mt-2 font-mono text-[11px] text-accent-green">{statusMsg}</p>
        )}
        {error && <p className="mt-2 font-mono text-[11px] text-accent-red">{error}</p>}
      </div>

      <div className="min-h-0 flex-1 overflow-y-auto px-6 py-4">
        {loading ? (
          <p className="font-mono text-xs text-text-dim">Decoding cooked Zen export via usmap…</p>
        ) : rows.length === 0 ? (
          <p className="font-mono text-xs text-text-dim">No matching properties in this export.</p>
        ) : (
          <div className="divide-y divide-border-subtle/50 border border-border-subtle">
            {rows.map((r) => {
              const draft = drafts[r.path];
              const val = draft ?? r.value;
              const dirty = draft !== undefined && draft !== r.value;
              return (
                <div
                  key={r.path}
                  className="flex flex-wrap items-center gap-3 px-3 py-2 font-mono text-xs hover:bg-surface-hover/40"
                >
                  <div className="min-w-0 flex-1">
                    <div className="flex items-center gap-2">
                      <span className={r.edited ? "text-mjolnir-gold" : "text-text-primary"}>
                        {r.path}
                      </span>
                      <span className="text-[10px] text-text-dim">{r.kind}</span>
                      {r.edited && (
                        <span className="text-[10px] uppercase tracking-wider text-mjolnir-gold">
                          edited
                        </span>
                      )}
                    </div>
                  </div>
                  <div className="flex w-96 max-w-full items-center gap-1.5">
                    <input
                      disabled={!r.editable || busyPath === r.path}
                      value={val}
                      onChange={(e) =>
                        setDrafts((prev) => ({ ...prev, [r.path]: e.target.value }))
                      }
                      onKeyDown={(e) => {
                        if (e.key === "Enter" && dirty) {
                          void applyProperty(r.path, val);
                        }
                      }}
                      className="min-w-0 flex-1 border border-border-subtle bg-surface-card px-2 py-1 text-xs text-text-primary outline-none focus:border-mjolnir-gold disabled:opacity-50"
                    />
                    {r.editable && dirty && (
                      <button
                        type="button"
                        disabled={busyPath === r.path}
                        onClick={() => void applyProperty(r.path, val)}
                        className="border border-mjolnir-gold/60 bg-mjolnir-gold/10 px-2 py-1 text-[10px] text-mjolnir-gold hover:bg-mjolnir-gold/20"
                      >
                        set
                      </button>
                    )}
                    {r.edited && (
                      <button
                        type="button"
                        disabled={busyPath === r.path}
                        onClick={() => void revertProperty(r.path)}
                        className="border border-border-subtle px-2 py-1 text-[10px] text-text-dim hover:text-accent-red"
                      >
                        revert
                      </button>
                    )}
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
