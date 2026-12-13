import { useEffect, useRef, useState } from "react";
import { api, type DepSummary } from "../lib/api";
import { useEditor } from "../stores/editor-store";

/**
 * "New Tag": clone a shipped tag under a new path in the same group, with
 * optional "Clone with Dependencies" to also clone selected child tags and
 * auto-repoint references inside the new tag hierarchy.
 */
export function NewTagDialog() {
  const from = useEditor((s) => s.newTagFrom);
  const close = useEditor((s) => s.closeNewTag);
  const create = useEditor((s) => s.createNewTag);
  const cloneWithDeps = useEditor((s) => s.cloneWithDeps);
  const [path, setPath] = useState("");
  const [assetReference, setAssetReference] = useState("");
  const [deps, setDeps] = useState<DepSummary[]>([]);
  const [selectedDeps, setSelectedDeps] = useState<Set<number>>(new Set());
  const [showDeps, setShowDeps] = useState(false);
  const [depSuffix, setDepSuffix] = useState("_new");
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const inputRef = useRef<HTMLInputElement | null>(null);

  useEffect(() => {
    if (!from) return;
    setPath(`${from.short}_new`);
    setAssetReference("");
    setShowDeps(false);
    setDepSuffix("_new");
    setSelectedDeps(new Set());
    setDeps([]);
    setError(null);
    setBusy(false);
    let stale = false;
    void api
      .tagDirectDependencies(from.index)
      .then((rows) => {
        if (!stale) setDeps(rows);
      })
      .catch(() => {});
    const t = window.setTimeout(() => {
      inputRef.current?.focus();
      const at = from.short.length;
      inputRef.current?.setSelectionRange(at, at + 4);
    }, 0);
    return () => {
      stale = true;
      window.clearTimeout(t);
    };
  }, [from]);

  if (!from) return null;

  const submit = async () => {
    if (busy) return;
    setBusy(true);
    setError(null);
    if (showDeps && selectedDeps.size > 0) {
      const res = await cloneWithDeps(
        path,
        assetReference,
        [...selectedDeps],
        depSuffix,
      );
      setBusy(false);
      if (!res.ok) setError(res.error);
      return;
    }
    const problem = await create(path, assetReference);
    setBusy(false);
    if (problem) setError(problem);
  };

  const leaf = path.split("/").pop() ?? path;

  return (
    <div
      className="fixed inset-0 z-40 bg-black/50"
      onPointerDown={(e) => {
        if (e.target === e.currentTarget) close();
      }}
    >
      <form
        className="mx-auto mt-[10vh] flex max-h-[82vh] w-[38rem] max-w-[92vw] flex-col gap-3 overflow-y-auto border border-border-subtle bg-surface-card p-4 shadow-2xl"
        onSubmit={(e) => {
          e.preventDefault();
          void submit();
        }}
        onKeyDown={(e) => {
          if (e.key === "Escape") {
            e.preventDefault();
            close();
          }
        }}
      >
        <div className="flex items-baseline gap-2">
          <h2 className="text-xs uppercase tracking-wider text-text-dim">New tag</h2>
          <span className="min-w-0 truncate font-mono text-xs text-text-secondary" title={from.short}>
            from {from.short.split("/").pop()}.{from.group}
          </span>
        </div>

        <label className="flex flex-col gap-1">
          <span className="text-[11px] text-text-secondary">
            Path, without the group — the group stays <span className="font-mono">{from.group}</span>
          </span>
          <input
            ref={inputRef}
            className="w-full border border-border-subtle bg-surface-secondary px-3 py-2 font-mono text-sm text-text-primary outline-none placeholder:text-text-dim focus:border-mjolnir-gold"
            value={path}
            onChange={(e) => setPath(e.target.value)}
            placeholder="objects/weapons/pistol/pistol_mk2"
            spellCheck={false}
          />
          <span className="font-mono text-[10px] text-text-dim">
            {leaf ? `${leaf}.${from.group}` : " "}
          </span>
        </label>

        <label className="flex flex-col gap-1">
          <span className="text-[11px] text-text-secondary">
            Unreal asset to bind to <span className="text-text-dim">(optional)</span>
          </span>
          <input
            className="w-full border border-border-subtle bg-surface-secondary px-3 py-2 font-mono text-sm text-text-primary outline-none placeholder:text-text-dim focus:border-mjolnir-gold"
            value={assetReference}
            onChange={(e) => setAssetReference(e.target.value)}
            placeholder="Keep the donor's — or /Game/Blueprints/…/BP_Thing"
            spellCheck={false}
          />
          <span className="text-[10px] text-text-dim">
            Only groups with an Unreal side (objects, effects, sounds) have one. Leave it empty
            to share the donor's Blueprint or asset.
          </span>
        </label>

        {deps.length > 0 && (
          <div className="border border-border-subtle bg-surface-secondary/40 p-2.5">
            <div className="flex items-center justify-between gap-2">
              <button
                type="button"
                onClick={() => setShowDeps((v) => !v)}
                className="font-mono text-[11px] text-mjolnir-gold hover:underline"
              >
                {showDeps ? "▾" : "▸"} Clone with Dependencies ({deps.length} referenced tags)
              </button>
              {showDeps && selectedDeps.size > 0 && (
                <span className="font-mono text-[10px] text-accent-green">
                  {selectedDeps.size} selected (auto-repoints refs)
                </span>
              )}
            </div>
            {showDeps && (
              <div className="mt-2 space-y-2">
                <div className="flex items-center gap-2 font-mono text-[11px]">
                  <span className="text-text-dim">Dependency suffix:</span>
                  <input
                    value={depSuffix}
                    onChange={(e) => setDepSuffix(e.target.value)}
                    className="w-36 border border-border-subtle bg-surface-card px-2 py-0.5 text-text-primary outline-none focus:border-mjolnir-gold"
                    spellCheck={false}
                  />
                  <button
                    type="button"
                    onClick={() =>
                      setSelectedDeps(
                        selectedDeps.size === deps.length
                          ? new Set()
                          : new Set(deps.map((d) => d.index)),
                      )
                    }
                    className="ml-auto border border-border-subtle px-2 py-0.5 text-[10px] text-text-secondary hover:bg-surface-hover"
                  >
                    {selectedDeps.size === deps.length ? "Clear all" : "Select all"}
                  </button>
                </div>
                <div className="max-h-40 overflow-y-auto border border-border-subtle/70 bg-surface-card p-1.5 font-mono text-[11px]">
                  {deps.map((d) => (
                    <label
                      key={d.index}
                      className="flex cursor-pointer items-center gap-2 px-1 py-0.5 hover:bg-surface-hover"
                    >
                      <input
                        type="checkbox"
                        checked={selectedDeps.has(d.index)}
                        onChange={(e) => {
                          const next = new Set(selectedDeps);
                          if (e.target.checked) next.add(d.index);
                          else next.delete(d.index);
                          setSelectedDeps(next);
                        }}
                      />
                      <span className="w-24 shrink-0 truncate text-mjolnir-gold">{d.group}</span>
                      <span className="min-w-0 flex-1 truncate text-text-secondary" title={d.short_path}>
                        {d.short_path}
                      </span>
                    </label>
                  ))}
                </div>
              </div>
            )}
          </div>
        )}

        <p className="text-[11px] text-text-dim">
          The clone starts as the donor is in this mod, and its own edits are recorded under the
          new name. Nothing references it yet: point a tag at{" "}
          <span className="font-mono text-text-secondary">
            {from.group}:{path.replace(/\//g, "\\")}
          </span>{" "}
          for the game to load it.
        </p>

        {error && (
          <p className="border border-accent-red/40 bg-accent-red/5 px-3 py-2 font-mono text-[11px] text-accent-red">
            {error}
          </p>
        )}

        <div className="flex justify-end gap-2">
          <button
            type="button"
            className="border border-border-subtle px-3 py-1 text-xs text-text-secondary hover:bg-surface-hover"
            onClick={close}
          >
            Cancel
          </button>
          <button
            type="submit"
            disabled={busy || !path.trim()}
            className="border border-mjolnir-gold/60 px-3 py-1 text-xs text-mjolnir-gold hover:bg-mjolnir-gold/10 disabled:opacity-40"
          >
            {busy
              ? "Creating…"
              : showDeps && selectedDeps.size > 0
                ? `Clone + ${selectedDeps.size} Deps`
                : "Create"}
          </button>
        </div>
      </form>
    </div>
  );
}
