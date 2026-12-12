import { useEffect, useMemo, useState } from "react";
import { api, type BatchFieldHit } from "../lib/api";
import { useEditor } from "../stores/editor-store";

type EditMode = "exact" | "multiply" | "add";

/**
 * Guerilla-style batch field search & bulk replace across tags in a group.
 * All applied edits flow through `set_field_inner`, so validation, undo, and
 * mod project persistence work identically to single-field edits.
 */
export function BatchEditDialog() {
  const open = useEditor((s) => s.batchEditOpen);
  const close = useEditor((s) => s.closeBatchEdit);
  const groups = useEditor((s) => s.groups);
  const selectedGroup = useEditor((s) => s.selectedGroup);
  const reloadOpenTag = useEditor((s) => s.reloadOpenTag);

  const [group, setGroup] = useState<string>(selectedGroup ?? "*");
  useEffect(() => {
    if (open && selectedGroup) setGroup(selectedGroup);
  }, [open, selectedGroup]);
  const [fieldPattern, setFieldPattern] = useState("");
  const [valueFilter, setValueFilter] = useState("");
  const [hits, setHits] = useState<BatchFieldHit[]>([]);
  const [selected, setSelected] = useState<Set<number>>(new Set());
  const [searching, setSearching] = useState(false);
  const [applying, setApplying] = useState(false);
  const [mode, setMode] = useState<EditMode>("exact");
  const [operand, setOperand] = useState("");
  const [status, setStatus] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);

  const computedEdits = useMemo(() => {
    const out = new Map<number, string>();
    const raw = operand.trim();
    if (!raw) return out;
    const factor = Number(raw);
    hits.forEach((h, i) => {
      if (!selected.has(i)) return;
      if (mode === "exact") {
        out.set(i, raw);
      } else if (h.numeric && Number.isFinite(factor)) {
        const cur = Number(h.edit_value ?? h.value);
        if (!Number.isFinite(cur)) return;
        const next = mode === "multiply" ? cur * factor : cur + factor;
        const formatted = h.field_kind.includes("integer")
          ? String(Math.round(next))
          : Number(next.toFixed(6)).toString();
        out.set(i, formatted);
      }
    });
    return out;
  }, [hits, selected, mode, operand]);

  if (!open) return null;

  async function onSearch() {
    if (!fieldPattern.trim()) return;
    setSearching(true);
    setError(null);
    setStatus(null);
    try {
      const res = await api.batchSearchFields(
        group,
        fieldPattern,
        valueFilter.trim() || null,
        500,
      );
      setHits(res);
      setSelected(new Set(res.map((_, i) => i)));
      setStatus(`Found ${res.length} matching field${res.length === 1 ? "" : "s"}.`);
    } catch (e) {
      setError(String(e));
    } finally {
      setSearching(false);
    }
  }

  async function onApply() {
    const batch = hits
      .map((h, i) => {
        const nv = computedEdits.get(i);
        return nv !== undefined
          ? { tag_index: h.tag_index, field_path: h.field_path, new_value: nv }
          : null;
      })
      .filter((x): x is NonNullable<typeof x> => x !== null);
    if (batch.length === 0) return;
    setApplying(true);
    setError(null);
    try {
      const rep = await api.batchApplyFieldEdits(batch);
      await reloadOpenTag();
      setStatus(
        `Applied ${rep.applied} edit${rep.applied === 1 ? "" : "s"}${
          rep.failed.length ? ` (${rep.failed.length} failed: ${rep.failed[0].error})` : ""
        }.`,
      );
      await onSearch();
    } catch (e) {
      setError(String(e));
    } finally {
      setApplying(false);
    }
  }

  const allSelected = hits.length > 0 && selected.size === hits.length;

  return (
    <div
      className="fixed inset-0 z-40 bg-black/50"
      onPointerDown={(e) => {
        if (e.target === e.currentTarget) close();
      }}
      onKeyDown={(e) => {
        if (e.key === "Escape") close();
      }}
    >
      <div className="mx-auto mt-[6vh] flex h-[84vh] w-[68rem] max-w-[95vw] flex-col border border-border-subtle bg-surface-card shadow-2xl">
        <div className="flex items-center gap-3 border-b border-border-subtle px-4 py-2.5">
          <h2 className="text-xs uppercase tracking-wider text-mjolnir-gold">
            Batch Field Search &amp; Edit
          </h2>
          <span className="font-mono text-[10px] text-text-dim">
            Search &amp; bulk-patch fields across tag groups
          </span>
          <button
            type="button"
            className="ml-auto text-[10px] text-text-dim hover:text-text-secondary"
            onClick={close}
          >
            close
          </button>
        </div>

        <form
          className="flex flex-wrap items-center gap-2 border-b border-border-subtle px-4 py-2.5 font-mono text-xs"
          onSubmit={(e) => {
            e.preventDefault();
            void onSearch();
          }}
        >
          <select
            value={group}
            onChange={(e) => setGroup(e.target.value)}
            className="border border-border-subtle bg-surface-secondary px-2 py-1 text-text-primary outline-none focus:border-mjolnir-gold"
          >
            <option value="*">All groups (*)</option>
            {groups.map((g) => (
              <option key={g.group} value={g.group}>
                {g.group} ({g.count})
              </option>
            ))}
          </select>
          <input
            autoFocus
            value={fieldPattern}
            onChange={(e) => setFieldPattern(e.target.value)}
            placeholder="Field path substring (e.g. damage, rounds per second, bounding radius)…"
            className="min-w-[16rem] flex-1 border border-border-subtle bg-surface-secondary px-2.5 py-1 text-text-primary outline-none placeholder:text-text-dim focus:border-mjolnir-gold"
          />
          <input
            value={valueFilter}
            onChange={(e) => setValueFilter(e.target.value)}
            placeholder="Current value filter (optional)…"
            className="w-48 border border-border-subtle bg-surface-secondary px-2.5 py-1 text-text-primary outline-none placeholder:text-text-dim focus:border-mjolnir-gold"
          />
          <button
            type="submit"
            disabled={searching || !fieldPattern.trim()}
            className="border border-mjolnir-gold/60 bg-mjolnir-gold/10 px-3 py-1 text-mjolnir-gold hover:bg-mjolnir-gold/20 disabled:opacity-40"
          >
            {searching ? "Searching…" : "Search"}
          </button>
        </form>

        <div className="flex flex-wrap items-center gap-2 border-b border-border-subtle bg-surface-secondary/40 px-4 py-2 font-mono text-[11px]">
          <button
            type="button"
            disabled={hits.length === 0}
            onClick={() =>
              setSelected(allSelected ? new Set() : new Set(hits.map((_, i) => i)))
            }
            className="border border-border-subtle px-2 py-0.5 text-text-secondary hover:bg-surface-hover disabled:opacity-40"
          >
            {allSelected ? "Unselect all" : "Select all"}
          </button>
          <span className="text-text-dim">{selected.size} selected</span>
          <span className="mx-1 text-text-dim">·</span>
          <select
            value={mode}
            onChange={(e) => setMode(e.target.value as EditMode)}
            className="border border-border-subtle bg-surface-card px-2 py-0.5 text-text-primary outline-none"
          >
            <option value="exact">Set exact value</option>
            <option value="multiply">Multiply numeric ×</option>
            <option value="add">Add numeric +</option>
          </select>
          <input
            value={operand}
            onChange={(e) => setOperand(e.target.value)}
            placeholder={
              mode === "exact"
                ? "New value for selected fields…"
                : mode === "multiply"
                  ? "Factor (e.g. 1.5)"
                  : "Delta (e.g. 10 or -2.5)"
            }
            className="w-56 border border-border-subtle bg-surface-card px-2 py-0.5 text-text-primary outline-none placeholder:text-text-dim focus:border-mjolnir-gold"
          />
          <button
            type="button"
            disabled={applying || computedEdits.size === 0}
            onClick={() => void onApply()}
            className="ml-auto border border-accent-green/60 bg-accent-green/10 px-3 py-0.5 text-accent-green hover:bg-accent-green/20 disabled:opacity-40"
          >
            {applying ? "Applying…" : `Apply ${computedEdits.size} edits to mod`}
          </button>
        </div>

        {(error || status) && (
          <div className="border-b border-border-subtle px-4 py-1.5 font-mono text-[11px]">
            {error && <span className="text-accent-red">{error}</span>}
            {!error && status && <span className="text-text-secondary">{status}</span>}
          </div>
        )}

        <div className="min-h-0 flex-1 overflow-auto">
          {hits.length === 0 ? (
            <p className="px-4 py-8 text-center font-mono text-xs text-text-dim">
              Choose a group, enter a field path substring, and press Search.
            </p>
          ) : (
            <table className="w-full border-collapse font-mono text-[11px]">
              <thead className="sticky top-0 bg-surface-card text-[10px] uppercase tracking-wider text-text-dim">
                <tr>
                  <th className="w-8 px-3 py-1.5 text-left font-normal">✓</th>
                  <th className="px-2 py-1.5 text-left font-normal">tag</th>
                  <th className="px-2 py-1.5 text-left font-normal">field</th>
                  <th className="px-2 py-1.5 text-left font-normal">type</th>
                  <th className="px-2 py-1.5 text-left font-normal">current</th>
                  <th className="px-2 py-1.5 text-left font-normal">preview</th>
                </tr>
              </thead>
              <tbody>
                {hits.map((h, i) => {
                  const preview = computedEdits.get(i);
                  return (
                    <tr
                      key={`${h.tag_index}-${h.field_path}-${i}`}
                      className="border-t border-border-subtle/40 hover:bg-surface-hover/50"
                    >
                      <td className="px-3 py-1">
                        <input
                          type="checkbox"
                          checked={selected.has(i)}
                          onChange={(e) => {
                            const next = new Set(selected);
                            if (e.target.checked) next.add(i);
                            else next.delete(i);
                            setSelected(next);
                          }}
                        />
                      </td>
                      <td className="max-w-[16rem] truncate px-2 py-1 text-text-dim" title={`${h.tag_path}.${h.group}`}>
                        {h.tag_path}.{h.group}
                      </td>
                      <td className="max-w-[18rem] break-all px-2 py-1 text-text-secondary">
                        {h.field_path}
                      </td>
                      <td className="px-2 py-1 text-text-dim">{h.field_kind}</td>
                      <td className="max-w-[12rem] break-all px-2 py-1 text-text-primary">
                        {h.value}
                      </td>
                      <td className="max-w-[12rem] break-all px-2 py-1 text-mjolnir-gold">
                        {preview ?? "—"}
                      </td>
                    </tr>
                  );
                })}
              </tbody>
            </table>
          )}
        </div>
      </div>
    </div>
  );
}
