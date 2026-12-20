import { Box, CodeXml, Map } from "lucide-react";
import Sections from "./Sections";
import type { Library } from "../hub/library";
import { ModBrowser } from "./hub/ModBrowser";
import { MapBrowser } from "./hub/MapBrowser";
import { CodeModsPanel } from "./hub/CodeModsPanel";

export type BrowseTab = "content" | "maps" | "code";

/**
 * The tab is the caller's, not this view's: a `mjolnir://map/...` link opens
 * the Maps tab, and Back from a map's page has to land there again.
 */
export default function Browse({
  library,
  onOpenMod,
  tab,
  onTab,
}: {
  library: Library;
  onOpenMod: (slug: string) => void;
  tab: BrowseTab;
  onTab: (tab: BrowseTab) => void;
}) {
  return (
    <div className="collection-page">
      <h1 className="page-title">Browse Hub</h1>
      <Sections<BrowseTab>
        label="Browse category" value={tab} onSelect={onTab}
        options={[
          { id: "content", label: "Content mods", icon: Box },
          { id: "maps", label: "Maps", icon: Map },
          { id: "code", label: "Script mods", icon: CodeXml },
        ]}
      />

      <div key={tab} className="launcher-view">
        {tab === "content" && <ModBrowser library={library} onSelect={onOpenMod} />}
        {tab === "maps" && <MapBrowser library={library} onSelect={onOpenMod} />}
        {tab === "code" && <CodeModsPanel />}
      </div>
    </div>
  );
}
