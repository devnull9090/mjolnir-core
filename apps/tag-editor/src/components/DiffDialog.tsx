import { useEffect, useMemo, useState } from "react";
import { api, type TagSummary } from "../lib/api";
import { useEditor } from "../stores/editor-store";
import { copyText } from "../lib/clipboard";

/**
 * Two tags side by side, field by field: what differs, with the values on
 * each side. Supports switching the right-hand comparison tag across any
 * sibling in the same group and copying differing scalar values across.
 */
export function DiffDialog() {
  const diff = useEditor((s) => s.diff);
  const loading = useEditor((s) => s.diffLoading);
  const openDiff = useEditor((s) => s.openDiff);
  const close = useEditor((s) => s.closeDiff);
  const reloadOpenTag = useEditor((s) => s.reloadOpenTag);
  const [filter, setFilter] = useState("");
  const [peers, setPeers] = useState<TagSummary[]>([]);
  const [peerQuery, setPeerQuery] = useState("");
  const [copyStatus, setCopyStatus] = useState<string | null>(null);

  useEffect(() => {
    setCopyStatus(null);
  }, [diff]);

  useEffect(() => {
    const group = diff?.group;
    if (!group) {
      setPeers([]);
      return;
    }
    let stale = false;
    void api
      .listTags(group)
      .then((rows) => {
        if (!stale) setPeers(rows);
      })
      .catch(() => {
        if (!stale) setPeers([]);
      });
    return () => {
      stale = true;
    };
  }, [diff?.group]);

  const rows = useMemo(() => {
    if (!diff) return [];
    const q = filter.trim().toLowerCase();
    return q ? diff.fields.filter((f) => f.path.toLowerCase().includes(q)) : diff.fields;
  }, [diff, filter]);

  const filteredPeers = useMemo(() => {
    const q = peerQuery.trim().toLowerCase();
    if (!q) return peers;
    return peers.filter((p) => p.short.toLowerCase().includes(q));
  }, [peers, peerQuery]);

  if (!diff && !loading) return null;

  const asText = () =>
    diff
      ? [
          `A: ${diff.a}`,
          `B: ${diff.b}`,
          "",
          ...diff.fields.map((f) => `${f.path}\t${f.a ?? "—"}\t${f.b ?? "—"}`),
        ].join("\n")
      : "";

  const leftIdx = diff?.a_index ?? null;
  const rightIdx = diff?.b_index ?? null;
  const canSwapRight = leftIdx !== null && peers.length > 0;

  async function applyCopy(targetIdx: number, patchPath: string, value: string, side: string) {
    if (!diff || leftIdx === null && rightIdx === null) return;
    try {
      await api.setField(targetIdx, patchPath, value);
      await reloadOpenTag();
      if (leftIdx !== null && rightIdx !== null) {
        await openDiff(leftIdx, rightIdx);
      }
      setCopyStatus(`Copied ${patchPath} → ${side}`);
    } catch (e) {
      setCopyStatus(`Failed (${side}): ${String(e)}`);
    }
  }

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
      <div className="mx-auto mt-[6vh] flex h-[84vh] w-[66rem] max-w-[95vw] flex-col border border-border-subtle bg-surface-card shadow-2xl">
        <div className="flex flex-wrap items-center gap-3 border-b border-border-subtle px-4 py-2">
          <h2 className="text-xs uppercase tracking-wider text-text-dim">Diff</h2>
          {diff && (
            <span className="min-w-0 truncate font-mono text-xs text-text-secondary">
              <span className="text-mjolnir-gold">A</span> {diff.a}
              <span className="mx-2 text-text-dim">·</span>
              <span className="text-mjolnir-gold">B</span> {diff.b}
            </span>
          )}
          <button
            type="button"
            className="ml-auto text-[10px] text-text-dim hover:text-text-secondary"
            onClick={close}
          >
            close
          </button>
        </div>

        {canSwapRight && diff && (
          <div className="flex flex-wrap items-center gap-2 border-b border-border-subtle bg-surface-secondary/40 px-4 py-1.5 font-mono text-[11px]">
            <span className="text-text-dim">Compare A against:</span>
            <input
              value={peerQuery}
              onChange={(e) => setPeerQuery(e.target.value)}
              placeholder={`Filter ${diff.group} tags…`}
              className="w-44 border border-border-subtle bg-surface-card px-2 py-0.5 text-text-primary outline-none placeholder:text-text-dim focus:border-mjolnir-gold"
            />
            <select
              value={rightIdx ?? ""}
              onChange={(e) => {
                const b = Number(e.target.value);
                if (leftIdx !== null && Number.isFinite(b) && b !== leftIdx) {
                  void openDiff(leftIdx, b);
                }
              }}
              className="max-w-md flex-1 border border-border-subtle bg-surface-card px-2 py-0.5 text-text-primary outline-none focus:border-mjolnir-gold"
            >
              {filteredPeers.slice(0, 200).map((p) => (
                <option key={p.index} value={p.index} disabled={p.index === leftIdx}>
                  {p.short}
                </option>
              ))}
            </select>
          </div>
        )}

        {loading ? (
          <p className="px-4 py-6 text-xs text-text-dim">Comparing…</p>
        ) : diff?.error ? (
          <p className="px-4 py-6 font-mono text-xs text-accent-red">{diff.error}</p>
        ) : diff ? (
          <>
            <div className="flex flex-wrap items-center gap-3 border-b border-border-subtle px-4 py-2">
              <input
                type="search"
                autoFocus
                value={filter}
                onChange={(e) => setFilter(e.target.value)}
                placeholder="Filter by field path…"
                className="w-72 border border-border-subtle bg-surface-secondary px-2 py-1 font-mono text-xs outline-none placeholder:text-text-dim focus:border-mjolnir-gold"
              />
              <span className="font-mono text-[10px] text-text-dim">
                {diff.fields.length} differ · {diff.same} same
                {filter && ` · ${rows.length} shown`}
              </span>
              {copyStatus && (
                <span className="font-mono text-[10px] text-accent-green">{copyStatus}</span>
              )}
              <button
                type="button"
                className="ml-auto border border-border-subtle px-2 py-0.5 text-[10px] text-text-secondary hover:bg-surface-hover"
                onClick={() => void copyText(asText())}
                title="Copy every difference as tab-separated text"
              >
                copy
              </button>
            </div>
            <div className="min-h-0 flex-1 overflow-auto">
              {rows.length === 0 ? (
                <p className="px-4 py-6 text-xs text-text-dim">
                  {diff.fields.length === 0
                    ? "Every materialised field agrees."
                    : "No differing field matches the filter."}
                </p>
              ) : (
                <table className="w-full border-collapse font-mono text-[11px]">
                  <thead className="sticky top-0 bg-surface-card text-[10px] uppercase tracking-wider text-text-dim">
                    <tr>
                      <th className="px-4 py-1 text-left font-normal">field</th>
                      <th className="px-2 py-1 text-left font-normal">A</th>
                      <th className="px-2 py-1 text-left font-normal">B</th>
                      {(leftIdx !== null || rightIdx !== null) && (
                        <th className="px-2 py-1 text-right font-normal">copy</th>
                      )}
                    </tr>
                  </thead>
                  <tbody>
                    {rows.map((f) => (
                      <tr key={f.path} className="border-t border-border-subtle/40 align-top">
                        <td className="max-w-[22rem] break-all px-4 py-1 text-text-secondary">
                          {f.path}
                        </td>
                        <td
                          className={`max-w-[15rem] break-all px-2 py-1 ${
                            f.a === null ? "text-text-dim" : "text-text-primary"
                          }`}
                        >
                          {f.a ?? "—"}
                        </td>
                        <td
                          className={`max-w-[15rem] break-all px-2 py-1 ${
                            f.b === null ? "text-text-dim" : "text-mjolnir-gold"
                          }`}
                        >
                          {f.b ?? "—"}
                        </td>
                        {(leftIdx !== null || rightIdx !== null) && (
                          <td className="whitespace-nowrap px-2 py-1 text-right">
                            {leftIdx !== null && f.b_edit !== null && (
                              <button
                                type="button"
                                onClick={() => void applyCopy(leftIdx, f.patch_path, f.b_edit!, "A")}
                                title={`Copy B into A (${f.patch_path} = ${f.b_edit})`}
                                className="mr-1 border border-border-subtle px-1.5 py-0.5 text-[10px] text-text-secondary hover:border-mjolnir-gold hover:text-mjolnir-gold"
                              >
                                ← A
                              </button>
                            )}
                            {rightIdx !== null && f.a_edit !== null && (
                              <button
                                type="button"
                                onClick={() => void applyCopy(rightIdx, f.patch_path, f.a_edit!, "B")}
                                title={`Copy A into B (${f.patch_path} = ${f.a_edit})`}
                                className="border border-border-subtle px-1.5 py-0.5 text-[10px] text-text-secondary hover:border-mjolnir-gold hover:text-mjolnir-gold"
                              >
                                B →
                              </button>
                            )}
                          </td>
                        )}
                      </tr>
                    ))}
                  </tbody>
                </table>
              )}
            </div>
            <p className="border-t border-border-subtle px-4 py-1 text-[10px] text-text-dim">
              Blocks are compared element by element up to 64 elements, then by count. A field
              on one side only means the block sizes differ there.
            </p>
          </>
        ) : null}
      </div>
    </div>
  );
}
