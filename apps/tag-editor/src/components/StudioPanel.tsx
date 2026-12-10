import { useEffect, useState } from "react";
import { api } from "../lib/api";
import { useEditor } from "../stores/editor-store";

/**
 * Left-sidebar Studio tab: launches Megalo gametype editor, Custom Level /
 * Radiosity / Classic `.map` Studio, and searches cooked Unreal packages to
 * inspect or edit directly via `ue-asset::edit`.
 */
export function StudioPanel() {
  const openTab = useEditor((s) => s.openTab);
  const [pkgQuery, setPkgQuery] = useState("");
  const [packages, setPackages] = useState<string[]>([]);
  const [loading, setLoading] = useState(false);

  useEffect(() => {
    let stale = false;
    setLoading(true);
    const id = window.setTimeout(() => {
      void api
        .ueListPackages(pkgQuery)
        .then((rows) => {
          if (!stale) setPackages(rows);
        })
        .catch(() => {
          if (!stale) setPackages([]);
        })
        .finally(() => {
          if (!stale) setLoading(false);
        });
    }, 150);
    return () => {
      stale = true;
      window.clearTimeout(id);
    };
  }, [pkgQuery]);

  return (
    <div className="flex min-h-0 flex-1 flex-col">
      <div className="flex flex-col gap-1.5 border-b border-border-subtle p-3 font-mono text-xs">
        <span className="text-[10px] uppercase tracking-wider text-text-dim">Sapien &amp; Forge Tools</span>
        <button
          type="button"
          onClick={() =>
            void openTab("level_studio", -1, "Level & Radiosity Studio", {
              path: "studio://level",
            })
          }
          className="border border-mjolnir-gold/50 bg-mjolnir-gold/10 px-2.5 py-1.5 text-left text-mjolnir-gold hover:bg-mjolnir-gold/20"
        >
          Level Studio · Radiosity · .map…
        </button>
        <button
          type="button"
          onClick={() =>
            void openTab("megalo", -1, "Megalo Gametype", {
              path: "studio://megalo",
            })
          }
          className="border border-accent-green/50 bg-accent-green/10 px-2.5 py-1.5 text-left text-accent-green hover:bg-accent-green/20"
        >
          Megalo Gametype Editor…
        </button>
      </div>

      <div className="flex flex-col gap-1.5 border-b border-border-subtle p-3">
        <span className="font-mono text-[10px] uppercase tracking-wider text-text-dim">
          Cooked Unreal Packages (Zen)
        </span>
        <input
          value={pkgQuery}
          onChange={(e) => setPkgQuery(e.target.value)}
          placeholder="Search UE package path (e.g. BP_, music, material)…"
          className="w-full border border-border-subtle bg-surface-card px-2 py-1 font-mono text-xs text-text-primary outline-none placeholder:text-text-dim focus:border-mjolnir-gold"
        />
      </div>

      <div className="min-h-0 flex-1 overflow-y-auto font-mono text-[11px]">
        {loading && packages.length === 0 ? (
          <p className="p-3 text-text-dim">Searching packages…</p>
        ) : packages.length === 0 ? (
          <p className="p-3 text-text-dim">No matching Unreal packages.</p>
        ) : (
          packages.map((pkg) => {
            const label = pkg.split("/").pop() || pkg;
            return (
              <button
                key={pkg}
                type="button"
                title={pkg}
                onClick={() => void openTab("ue_asset", -1, label, { path: pkg })}
                className="flex w-full items-center gap-2 border-b border-border-subtle/40 px-3 py-1.5 text-left hover:bg-surface-hover"
              >
                <span className="shrink-0 text-[9px] uppercase text-accent-purple">ue</span>
                <span className="min-w-0 flex-1 truncate text-text-secondary">{pkg}</span>
              </button>
            );
          })
        )}
      </div>
    </div>
  );
}
