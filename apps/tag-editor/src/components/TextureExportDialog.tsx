import { useEffect, useState } from "react";
import { open } from "@tauri-apps/plugin-dialog";
import { revealItemInDir } from "@tauri-apps/plugin-opener";
import { api, type TextureFormat } from "../lib/api";
import { isTauri } from "../lib/mock";
import { useEditor } from "../stores/editor-store";

const FORMATS: { id: TextureFormat; label: string; hint: string }[] = [
  { id: "png", label: "PNG", hint: "Opens in any image editor. The one to pick if you are not sure." },
  { id: "tif", label: "TIFF", hint: "Uncompressed, so the files are much larger than PNG." },
  { id: "dds", label: "DDS", hint: "The game's own compressed format, with every smaller size included." },
];

/** Each step down halves the width and height: a texture's next mip. */
const SIZES = ["Full size", "Half size", "Quarter size", "Eighth size"];

/**
 * Save every texture a search matches to a folder. Closing the dialog leaves a
 * running export going; the button that opened it shows the progress.
 */
export function TextureExportDialog({ onClose }: { onClose: () => void }) {
  const run = useEditor((s) => s.textureExport);
  const exportTextures = useEditor((s) => s.exportTextures);
  const cancel = useEditor((s) => s.cancelTextureExport);
  const clear = useEditor((s) => s.clearTextureExport);
  const [query, setQuery] = useState(useEditor.getState().textureQuery);
  const [format, setFormat] = useState<TextureFormat>("png");
  const [mip, setMip] = useState(0);
  const [count, setCount] = useState<number | null>(null);
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    let stale = false;
    setCount(null);
    api
      .countTextures(query)
      .then((n) => !stale && setCount(n))
      .catch((e) => !stale && setError(String(e)));
    return () => {
      stale = true;
    };
  }, [query]);

  function close() {
    clear();
    onClose();
  }

  async function start() {
    setError(null);
    const dest = isTauri
      ? await open({ directory: true, title: "Choose a folder for the textures" })
      : "(mock folder)";
    if (typeof dest === "string") await exportTextures(query, dest, format, mip);
  }

  async function showFolder(dest: string) {
    try {
      await revealItemInDir(dest);
    } catch (e) {
      setError(String(e));
    }
  }

  const summary = run?.summary;
  const problem = error ?? run?.error;

  return (
    <div
      className="fixed inset-0 z-40 bg-black/50"
      onPointerDown={(e) => {
        if (e.target === e.currentTarget) close();
      }}
    >
      <div
        role="dialog"
        aria-label="Export textures"
        className="mx-auto mt-[10vh] flex max-h-[82vh] w-[34rem] max-w-[92vw] flex-col gap-3 overflow-y-auto border border-border-subtle bg-surface-card p-4 shadow-2xl"
        onKeyDown={(e) => {
          if (e.key === "Escape") close();
        }}
      >
        <h2 className="text-xs uppercase tracking-wider text-text-dim">Export textures</h2>

        {!run && (
          <>
            <label className="flex flex-col gap-1">
              <span className="text-[11px] text-text-secondary">
                Only textures whose path contains
              </span>
              <input
                autoFocus
                value={query}
                onChange={(e) => setQuery(e.target.value)}
                placeholder="Leave empty for every texture"
                spellCheck={false}
                className="w-full border border-border-subtle bg-surface-secondary px-3 py-2 font-mono text-sm text-text-primary outline-none placeholder:text-text-dim focus:border-mjolnir-gold"
              />
            </label>

            <div className="flex gap-3">
              <label className="flex flex-1 flex-col gap-1">
                <span className="text-[11px] text-text-secondary">Format</span>
                <select
                  value={format}
                  onChange={(e) => setFormat(e.target.value as TextureFormat)}
                  className="border border-border-subtle bg-surface-secondary px-2 py-1.5 text-sm text-text-primary outline-none focus:border-mjolnir-gold"
                >
                  {FORMATS.map((f) => (
                    <option key={f.id} value={f.id}>
                      {f.label}
                    </option>
                  ))}
                </select>
              </label>
              <label className="flex flex-1 flex-col gap-1">
                <span className="text-[11px] text-text-secondary">Size</span>
                <select
                  value={format === "dds" ? 0 : mip}
                  onChange={(e) => setMip(Number(e.target.value))}
                  disabled={format === "dds"}
                  className="border border-border-subtle bg-surface-secondary px-2 py-1.5 text-sm text-text-primary outline-none focus:border-mjolnir-gold disabled:text-text-dim"
                >
                  {SIZES.map((label, i) => (
                    <option key={label} value={i}>
                      {label}
                    </option>
                  ))}
                </select>
              </label>
            </div>
            <p className="text-[11px] text-text-dim">
              {FORMATS.find((f) => f.id === format)?.hint}
            </p>
            {count !== null && count > 1000 && (
              <p className="border-l-2 border-mjolnir-gold-dim bg-surface-secondary px-3 py-1.5 text-[11px] text-text-secondary">
                This many textures can take several minutes and a lot of disk space. A smaller size
                or a narrower search needs less.
              </p>
            )}
            <p className="text-[11px] text-text-dim">
              Your game files are not changed. Exported textures are copyrighted game content, so
              keep them to yourself.
            </p>
          </>
        )}

        {run?.running && (
          <>
            <p className="text-sm text-text-primary">
              Exporting {run.done.toLocaleString()} of {run.total.toLocaleString()}…
            </p>
            <progress
              className="h-2 w-full accent-mjolnir-gold"
              max={Math.max(1, run.total)}
              value={run.done}
            />
            <p className="text-[11px] text-text-dim">
              You can close this window and keep working. The export carries on.
            </p>
          </>
        )}

        {run && summary && (
          <>
            <p className="text-sm text-text-primary">
              {summary.cancelled ? "Stopped. " : ""}
              {summary.written.toLocaleString()} {summary.written === 1 ? "texture" : "textures"}{" "}
              saved ({(summary.bytes / 1e6).toFixed(1)} MB).
            </p>
            <p className="break-all font-mono text-[11px] text-text-secondary">{run.dest}</p>
            {summary.other > 0 && (
              <p className="text-[11px] text-text-dim">
                {summary.other.toLocaleString()} matching{" "}
                {summary.other === 1 ? "asset was not a texture" : "assets were not textures"}.
              </p>
            )}
            {summary.skipped.length > 0 && (
              <details className="text-[11px] text-text-secondary">
                <summary className="cursor-pointer">
                  {summary.skipped.length.toLocaleString()} could not be exported
                </summary>
                <ul className="mt-1 max-h-48 overflow-y-auto font-mono text-[10px]">
                  {summary.skipped.map(([path, reason]) => (
                    <li key={path} className="break-all py-0.5">
                      {path} <span className="text-text-dim">— {reason}</span>
                    </li>
                  ))}
                </ul>
              </details>
            )}
          </>
        )}

        {problem && <p className="break-all font-mono text-[11px] text-accent-red">{problem}</p>}

        <div className="flex items-center justify-end gap-2">
          {!run && (
            <span className="mr-auto text-[11px] text-text-secondary">
              {count === null ? "Counting…" : `${count.toLocaleString()} found`}
            </span>
          )}
          {run?.running && (
            <button type="button" onClick={() => void cancel()} className={PLAIN}>
              Stop
            </button>
          )}
          {run && summary && summary.written > 0 && isTauri && (
            <button type="button" onClick={() => void showFolder(run.dest)} className={PLAIN}>
              Show folder
            </button>
          )}
          <button type="button" onClick={close} className={PLAIN}>
            Close
          </button>
          {!run && (
            <button
              type="button"
              onClick={() => void start()}
              disabled={!count}
              className="border border-mjolnir-gold/60 px-3 py-1 text-xs text-mjolnir-gold hover:bg-mjolnir-gold/10 disabled:cursor-not-allowed disabled:border-border-subtle disabled:text-text-dim"
            >
              Choose folder…
            </button>
          )}
        </div>
      </div>
    </div>
  );
}

const PLAIN =
  "border border-border-subtle px-3 py-1 text-xs text-text-secondary hover:bg-surface-hover";
