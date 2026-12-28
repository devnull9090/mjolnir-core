import { plural, t } from "../i18n";
import { invoke } from "@tauri-apps/api/core";
import { openUrl } from "@tauri-apps/plugin-opener";
import {
  Box, Clapperboard, Compass, Download, Globe, House, MonitorCog,
  Play, Settings, UsersRound, Wrench, type LucideIcon,
} from "lucide-react";
import { usePreflight } from "../launch/preflight";
import { HUB_SITE } from "../hub/client";

export const destinations = {
  home: { get label() { return t("shell.nav.home", "Home"); }, icon: House },
  multiplayer: { get label() { return t("shell.nav.multiplayer", "Multiplayer"); }, icon: UsersRound },
  theater: { get label() { return t("shell.nav.theater", "Theater"); }, icon: Clapperboard },
  mods: { get label() { return t("shell.nav.mods", "My Mods"); }, icon: Box },
  browse: { get label() { return t("shell.nav.browse", "Browse Hub"); }, icon: Compass },
  tools: { get label() { return t("shell.nav.tools", "Tools"); }, icon: Wrench },
  game: { get label() { return t("shell.nav.game", "Game settings"); }, icon: MonitorCog },
  updates: { get label() { return t("shell.nav.updates", "Updates"); }, icon: Download },
  settings: { get label() { return t("shell.nav.settings", "Launcher settings"); }, icon: Settings },
} satisfies Record<string, { label: string; icon: LucideIcon }>;

export type View = keyof typeof destinations;

const groups: { name: string; views: View[] }[] = [
  { get name() { return t("shell.nav.play", "Play"); }, views: ["home", "multiplayer", "theater"] },
  { get name() { return t("shell.nav.modding", "Modding"); }, views: ["mods", "browse", "tools"] },
  { get name() { return t("shell.nav.manage", "Manage"); }, views: ["game", "updates", "settings"] },
];

interface SidebarProps {
  activeView: View;
  onNavigate: (view: View) => void;
  showLaunch: boolean;
  updateCount: number;
  liveLobbies: number;
}

export function LaunchButton({ compact, disabled }: { compact?: boolean; disabled?: boolean }) {
  const preflight = usePreflight();
  return (
    <button
      type="button"
      className={compact ? "launch-button compact" : "launch-button"}
      title={t("shell.nav.launch", "Launch Game")}
      aria-label={t("shell.nav.launch", "Launch Game")}
      disabled={disabled}
      onClick={() => void preflight.run({ launch: (setAside) => invoke("launch_game", { setAside }) }).catch(console.error)}
    >
      <Play size={17} fill="currentColor" aria-hidden />
      <span>{t("shell.nav.launch", "Launch Game")}</span>
    </button>
  );
}

export default function Sidebar({
  activeView, onNavigate, showLaunch, updateCount, liveLobbies,
}: SidebarProps) {
  return (
    <aside className="sidebar">
      <button type="button" onClick={() => onNavigate("home")} className="brand" aria-label={t("shell.nav.brand", "MJOLNIR Core Launcher home")}>
        <img src="/logo-64.webp" alt="" width={40} height={40} />
        <span>MJOLNIR<small>Core Launcher</small></span>
      </button>

      <nav aria-label={t("shell.nav.views", "Launcher views")}>
        {groups.map(({ name, views }) => (
          <div key={views[0]} className="nav-group">
            <p className="eyebrow">{name}</p>
            {views.map((id) => {
              const { label, icon: Icon } = destinations[id];
              return (
                <button
                  key={id}
                  type="button"
                  className="destination"
                  data-launcher-nav={id}
                  onClick={() => onNavigate(id)}
                  aria-current={activeView === id ? "page" : undefined}
                  aria-label={label}
                  title={label}
                >
                  <Icon size={18} aria-hidden />
                  <span className="nav-label">{label}</span>
                  {id === "multiplayer" && liveLobbies > 0 && (
                    <span className="nav-badge live" title={plural("shell.nav.live", liveLobbies, "{count} live public game", "{count} live public games")}>{liveLobbies}</span>
                  )}
                  {id === "updates" && updateCount > 0 && (
                    <span className="nav-badge" title={plural("shell.nav.available", updateCount, "{count} update available", "{count} updates available")}>{updateCount}</span>
                  )}
                </button>
              );
            })}
          </div>
        ))}
      </nav>

      {showLaunch && <div className="rail-launch"><LaunchButton compact /></div>}
      <div className="sidebar-footer">
        <button type="button" onClick={() => void openUrl(HUB_SITE)} title={t("shell.nav.site", "Open the Hub website")} aria-label={t("shell.nav.website", "Open Hub website")}>
          <Globe size={16} aria-hidden /><span>{t("shell.nav.hub", "Hub web")}</span>
        </button>
        <button type="button" onClick={() => void openUrl("https://discord.gg/9gxYZsByW9")} title={t("shell.nav.discord", "Open Discord")} aria-label={t("shell.nav.discord", "Open Discord")}>
          <svg width="17" height="17" viewBox="0 0 24 24" fill="currentColor" aria-hidden>
            <path d="M20 4.5a19 19 0 0 0-5-1.6l-.6 1.3a18 18 0 0 0-4.8 0L9 2.9a19 19 0 0 0-5 1.6A19 19 0 0 0 .4 18.2 20 20 0 0 0 6.5 21l1.2-2a13 13 0 0 1-2-1l.5-.4a14 14 0 0 0 11.6 0l.5.4-2 1 1.2 2a20 20 0 0 0 6.1-2.8A19 19 0 0 0 20 4.5ZM8 15.3c-1.2 0-2.1-1.1-2.1-2.5s.9-2.5 2.1-2.5 2.2 1.1 2.2 2.5-.9 2.5-2.2 2.5Zm8 0c-1.2 0-2.2-1.1-2.2-2.5s1-2.5 2.2-2.5 2.1 1.1 2.1 2.5-.9 2.5-2.1 2.5Z" />
          </svg>
          <span>Discord</span>
        </button>
      </div>
    </aside>
  );
}
