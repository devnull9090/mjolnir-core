import { useEffect, useState } from "react";
import { Box, CornerDownLeft, Map, Search, type LucideIcon } from "lucide-react";
import { type MapListing, type Mod } from "@mjolnir/hub-kit";
import type { HubState } from "../hub/library";
import { destinations, type View } from "./Sidebar";
import Dialog from "./Dialog";

interface Result {
  id: string;
  label: string;
  detail: string;
  icon: LucideIcon;
  open: () => void;
}

export default function QuickSearch({
  library, maps, mods, onNavigate, onOpenMod, onClose,
}: {
  library: HubState | null;
  maps: MapListing[];
  mods: Mod[];
  onNavigate: (view: View) => void;
  onOpenMod: (slug: string) => void;
  onClose: () => void;
}) {
  const [query, setQuery] = useState("");
  const [index, setIndex] = useState(0);
  const term = query.trim().toLowerCase();
  const results: Result[] = [];
  const seen = new Set<string>();
  const add = (result: Result, keywords = "") => {
    if (seen.has(result.id)) return;
    const text = [result.label, result.id, keywords].join(" ").toLowerCase();
    if (!text.includes(term)) return;
    seen.add(result.id);
    results.push(result);
  };
  const keywords: Partial<Record<View, string>> = {
    game: "video resolution graphics display window size audio fps vsync volume",
    settings: "install location launch crash verify console",
    theater: "recordings films replays upload",
    mods: "library profiles load order scripts",
  };
  for (const id of Object.keys(destinations) as View[]) {
    add({ id, ...destinations[id], detail: "Launcher", open: () => onNavigate(id) }, keywords[id]);
  }
  for (const mod of library?.installed ?? []) {
    add({
      id: "mod/" + mod.slug, label: mod.name, icon: mod.map_code ? Map : Box,
      detail: "Installed", open: () => onOpenMod(mod.slug),
    }, mod.map_code ?? "");
  }
  for (const map of maps) {
    add({
      id: "mod/" + map.slug, label: map.title, icon: Map,
      detail: "Map · " + map.code, open: () => onOpenMod(map.slug),
    }, map.code);
  }
  for (const mod of mods) {
    add({
      id: "mod/" + mod.slug, label: mod.name, icon: Box, detail: "Hub",
      open: () => onOpenMod(mod.slug),
    });
  }
  const selected = Math.max(0, Math.min(index, results.length - 1));

  useEffect(() => {
    document.getElementById("result-" + selected)?.scrollIntoView({ block: "nearest" });
  }, [selected, query]);

  return (
    <Dialog title="Quick search" onClose={onClose}>
      <div className="search-input">
        <Search size={16} aria-hidden />
        <input
          data-initial-focus
          placeholder="Installed mods, maps, recent releases and pages"
          aria-label="Search"
          role="combobox"
          aria-autocomplete="list"
          aria-controls="quick-results"
          aria-expanded
          aria-activedescendant={results.length ? "result-" + selected : undefined}
          value={query}
          onChange={(e) => { setQuery(e.target.value); setIndex(0); }}
          onKeyDown={(e) => {
            if (e.nativeEvent.isComposing || !results.length) return;
            if (e.key === "ArrowDown" || e.key === "ArrowUp") {
              e.preventDefault();
              setIndex((selected + (e.key === "ArrowDown" ? 1 : -1) + results.length) % results.length);
            } else if (e.key === "Enter") {
              e.preventDefault();
              results[selected].open();
              onClose();
            }
          }}
        />
      </div>
      <div id="quick-results" role="listbox" aria-label="Results" className="mt-3 max-h-[50vh] overflow-y-auto">
        {results.map(({ id, label, detail, icon: Icon, open }, i) => (
          <button
            key={id} id={"result-" + i} type="button"
            role="option" aria-selected={selected === i} tabIndex={-1}
            onClick={() => { open(); onClose(); }}
            className="flex w-full items-center gap-3 rounded-md p-2.5 text-sm hover:bg-surface-card aria-selected:bg-surface-hover"
          >
            <Icon size={16} className="text-text-secondary" aria-hidden />
            <span className="truncate">{label}</span>
            <span className="ml-auto shrink-0 text-xs text-text-secondary">{detail}</span>
            {selected === i && <CornerDownLeft size={14} aria-hidden className="text-mjolnir-gold" />}
          </button>
        ))}
      </div>
      {!results.length && <p className="px-2 py-4 text-sm text-text-secondary">No matches here. Try searching the full catalog in Browse Hub.</p>}
    </Dialog>
  );
}
