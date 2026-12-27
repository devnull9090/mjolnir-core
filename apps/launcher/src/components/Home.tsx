import { useCallback, useEffect, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import {
  ActionButton, Badge, GAME_TYPE_NAMES, formatCount, timeAgo, useHub,
  type Lobby, type MatchSummary, type Mod,
} from "@mjolnir/hub-kit";
import {
  ArrowRight, ArrowUpRight, Box, Check, ChevronLeft, ChevronRight,
  Download, Map, RefreshCw, SlidersHorizontal, UsersRound,
} from "lucide-react";
import { HUB_SITE } from "../hub/client";
import type { Library } from "../hub/library";
import type { HubPulse } from "../hub/useHubPulse";
import type { EacStatus } from "../launch/preflight";
import type { InstallStatus } from "./GameLocation";
import { isHaloCeMap } from "./hub/MapTile";
import { LaunchButton, type View } from "./Sidebar";
import PlayOptions from "./PlayOptions";

function formatDuration(ms: number): string {
  const totalSec = Math.max(0, Math.round(ms / 1000));
  const m = Math.floor(totalSec / 60);
  const s = totalSec % 60;
  return `${m}:${String(s).padStart(2, "0")}`;
}

function resolveMedia(url: string | null): string | null {
  if (!url) return null;
  return url.startsWith("/") ? `${HUB_SITE}${url}` : url;
}

export default function Home({
  library, pulse, onOpenMod, onJoinLobby, onNavigate, onModsChanged,
}: {
  library: Library;
  pulse: HubPulse;
  onOpenMod: (slug: string) => void;
  onJoinLobby: (lobbyId: string) => void;
  onNavigate: (view: View) => void;
  onModsChanged: () => Promise<void>;
}) {
  const { openUrl } = useHub();
  const [install, setInstall] = useState<InstallStatus | null>(null);
  const [eac, setEac] = useState<EacStatus | null>(null);
  const [problem, setProblem] = useState("");
  const refreshInstall = useCallback(async () => {
    try {
      const [current, route] = await Promise.all([
        invoke<InstallStatus>("get_install_status"),
        invoke<EacStatus>("get_eac_status"),
      ]);
      setInstall(current);
      setEac(route);
      setProblem("");
    } catch (e) {
      setProblem(String(e));
      setEac(null);
    }
  }, []);

  useEffect(() => {
    void refreshInstall();
  }, [library.state, refreshInstall]);

  const installed = new Set(library.state?.installed.map((mod) => mod.slug));
  const maps = pulse.maps.filter((map) => map.official && isHaloCeMap(map));
  const loaded = maps.filter((map) => installed.has(map.slug)).length;
  const profile = library.state?.profiles.find((p) => p.name === library.state?.active);
  const count = profile?.entries.filter((entry) => entry.enabled).length;
  const missing = install && !install.game_found;
  const setAside = eac?.set_aside_active && eac.safe_for_online;
  const needsSetup = install && !install.ue4ss_installed && !setAside;
  const engineActive = install?.ue4ss_installed && install.modpack_enabled;
  const protectedRoute = eac?.eac_present && !eac.direct_launch;
  const platform = install?.platform === "gamepass" ? "Game Pass" : install?.platform === "steam" ? "Steam" : "";
  const refresh = () => {
    void refreshInstall();
    void pulse.refresh();
  };

  return (
    <div className="home-layout">
      <section className="game-panel" aria-label="Halo Campaign Evolved">
        <div className="game-art">
          <h1 className="game-title">
            <span>Halo</span>
            <small>Campaign Evolved</small>
          </h1>
          <div className="hero-actions">
            {missing ? (
              <button className="launch-button" onClick={() => onNavigate("mods")}>Find game <ArrowRight size={16} /></button>
            ) : (
              <LaunchButton />
            )}
            {needsSetup && !missing ? (
              <button className="hero-secondary" onClick={() => onNavigate("mods")}><Box size={16} /> Set up mods</button>
            ) : (
              <button className="hero-secondary" onClick={() => onNavigate("multiplayer")}><UsersRound size={17} /> Multiplayer</button>
            )}
          </div>
          <button className="art-settings" onClick={() => onNavigate("game")} aria-label="Edit game settings" title="Game settings">
            <SlidersHorizontal size={17} />
          </button>
        </div>
        <div className="game-status">
          {problem ? (
            <button title={problem} onClick={refresh}>Couldn’t check the game. Retry <RefreshCw size={14} /></button>
          ) : missing ? (
            <button onClick={() => onNavigate("settings")}>Choose your game folder <ArrowRight size={14} /></button>
          ) : !install || !eac ? (
            <span role="status">Checking game files…</span>
          ) : (
            <>
              {eac.eac_present ? (
                <div className="mode-info">
                  <PlayOptions status={eac} onSettings={() => onNavigate("settings")} onChanged={async () => {
                    await Promise.all([refreshInstall(), library.refresh(), onModsChanged()]);
                  }} />
                  <span className="mode-hint">{eac.direct_launch
                    ? "Easy Anti-Cheat off"
                    : eac.safe_for_online ? "Easy Anti-Cheat on" : "Launch blocked"}</span>
                </div>
              ) : (
                <button onClick={() => onNavigate("settings")}>{platform || "Launch options"} <ChevronRight size={14} /></button>
              )}
              <div className="game-stats">
                {setAside || protectedRoute ? (
                  <span>{setAside ? "Mods set aside" : "Store launch"}</span>
                ) : (
                  <>
                    {count !== undefined && (
                      <button onClick={() => onNavigate("mods")} title={`Content mods enabled in ${profile?.name}`}>
                        <Box size={16} /> {count} mod{count === 1 ? "" : "s"} enabled
                      </button>
                    )}
                    {maps.length > 0 && (
                      <button onClick={() => onNavigate("multiplayer")} title="Installed classic Halo CE maps">
                        <Map size={16} /> {loaded}/{maps.length} CE maps
                      </button>
                    )}
                    <button onClick={() => onNavigate("mods")} title={install.ue4ss_version ? `UE4SS v${install.ue4ss_version}` : "Manage UE4SS"}>
                      <span className={engineActive ? "status-dot online" : "status-dot"} />
                      {needsSetup ? "Set up UE4SS" : engineActive ? "UE4SS active" : "UE4SS paused"}
                    </button>
                  </>
                )}
              </div>
            </>
          )}
        </div>
      </section>

      <Spotlight pulse={pulse} installed={installed} onOpen={onOpenMod} onBrowse={() => onNavigate("browse")} />

      <section>
        <div className="section-heading">
          <h2>Multiplayer</h2>
          <button className="icon-button" onClick={refresh} disabled={pulse.refreshing} title="Refresh Hub" aria-label="Refresh Hub">
            <RefreshCw size={14} className={pulse.refreshing ? "animate-spin" : ""} />
          </button>
          <button className="text-link ml-auto" onClick={() => onNavigate("multiplayer")}>
            View lobbies <ArrowRight size={15} />
          </button>
        </div>
        {pulse.loading ? (
          <div className="launcher-skeleton h-16 rounded-lg" />
        ) : pulse.lobbies.length ? (
          <div className="grid grid-cols-1 gap-3 lg:grid-cols-2">
            {pulse.lobbies.slice(0, 4).map((lobby) => (
              <LiveLobbyCard
                key={lobby.id} lobby={lobby}
                coverUrl={resolveMedia(pulse.coversByCode.get(lobby.map_code) ?? null)}
                onJoin={() => onJoinLobby(lobby.id)}
              />
            ))}
          </div>
        ) : (
          <div className="flex flex-wrap items-center gap-3 rounded-lg border border-border-subtle bg-surface-secondary px-4 py-3 text-[13px] text-text-secondary">
            <UsersRound size={18} />
            {pulse.lobbiesUnavailable ? "Couldn’t refresh public lobbies." : "No public lobbies right now."}
            <button className="ml-auto text-link" onClick={() => openUrl(`${HUB_SITE}/games`)}>Games on the web <ArrowUpRight size={14} /></button>
          </div>
        )}
      </section>

      {pulse.matches.length > 0 && (
        <section>
          <div className="section-heading">
            <h2>Recent matches</h2>
            <button className="ml-auto text-link" onClick={() => openUrl(`${HUB_SITE}/matches`)}>Match history <ArrowUpRight size={15} /></button>
          </div>
          <div className="grid gap-3 lg:grid-cols-2">
            {pulse.matches.map((match) => (
              <RecentMatchRow key={match.id} match={match} onOpen={() => openUrl(`${HUB_SITE}/matches/${match.id}`)} />
            ))}
          </div>
        </section>
      )}
    </div>
  );
}

const pageSize = 3;

function Spotlight({ pulse, installed, onOpen, onBrowse }: {
  pulse: HubPulse;
  installed: Set<string>;
  onOpen: (slug: string) => void;
  onBrowse: () => void;
}) {
  const [page, setPage] = useState(0);
  const mods = pulse.latestMods.filter((mod) => !mod.nsfw);
  // Show recent releases with approved artwork first. Every item still opens
  // the real Hub listing, including those without a screenshot.
  const ordered = [...mods.filter((m) => m.cover_url), ...mods.filter((m) => !m.cover_url)];
  const pages = Math.ceil(ordered.length / pageSize);
  const current = Math.min(page, Math.max(0, pages - 1));
  const start = current * pageSize;
  return (
    <section aria-label="Community spotlight">
      <div className="section-heading">
        <h2>Community spotlight</h2>
        <button className="ml-auto text-link" onClick={onBrowse}>Browse Hub <ArrowRight size={15} /></button>
        {pages > 1 && (
          <div className="spotlight-pages">
            <button className="icon-button" aria-label="Previous releases" onClick={() => setPage((current + pages - 1) % pages)}>
              <ChevronLeft size={17} />
            </button>
            <button className="icon-button" aria-label="Next releases" onClick={() => setPage((current + 1) % pages)}>
              <ChevronRight size={17} />
            </button>
          </div>
        )}
      </div>
      {pulse.loading ? (
        <div className="release-grid">{[0,1,2].map((n) => <div key={n} className="launcher-skeleton h-44 rounded-lg" />)}</div>
      ) : pulse.modsUnavailable && !mods.length ? (
        <div className="flex items-center gap-3 rounded-lg border border-border-subtle bg-surface-secondary px-4 py-3 text-[13px] text-text-secondary">
          <Box size={17} /> Community releases unavailable.
          <button className="text-link ml-auto" disabled={pulse.refreshing} onClick={() => void pulse.refresh()}>
            {pulse.refreshing ? "Checking…" : "Try again"}
          </button>
        </div>
      ) : mods.length ? (
        <div className="release-grid" aria-live="polite">
          {ordered.slice(start, start + pageSize).map((mod) => (
            <ReleaseCard key={mod.id} mod={mod} installed={installed.has(mod.slug)} onClick={() => onOpen(mod.slug)} />
          ))}
        </div>
      ) : <p className="text-sm text-text-secondary">No recent releases to show.</p>}
    </section>
  );
}

function ReleaseCard({ mod, installed, onClick }: { mod: Mod; installed: boolean; onClick: () => void }) {
  const [failed, setFailed] = useState(false);
  const cover = resolveMedia(mod.cover_url);
  return (
    <button className="release-card" onClick={onClick} title={mod.summary ?? mod.name}>
      <span className="release-photo">
        {cover && !failed ? <img src={cover} alt="" onError={() => setFailed(true)} /> : <Box size={30} aria-hidden />}
        <span className="release-type">{mod.map_code ? "Map" : (mod.category || "Mod").replace(/_/g, " ")}</span>
        {installed && <span className="installed-check" title="Installed"><Check size={13} aria-label="Installed" /></span>}
      </span>
      <span className="release-name">{mod.name}</span>
      <span className="release-byline">
        <span className="truncate">{mod.author}</span>
        <span className="flex shrink-0 items-center gap-1" title={`${mod.download_count} downloads`}>
          <Download size={13} aria-hidden />{formatCount(mod.download_count)}
        </span>
      </span>
    </button>
  );
}

export function LiveLobbyCard({
  lobby,
  coverUrl,
  onJoin,
}: {
  lobby: Lobby;
  coverUrl: string | null;
  onJoin: () => void;
}) {
  const full = lobby.state === "full" || lobby.players >= lobby.max_players;
  const fill = Math.min(100, Math.round((lobby.players / Math.max(1, lobby.max_players)) * 100));

  return (
    <article className="group launcher-card flex overflow-hidden rounded-xl border border-border-subtle bg-surface-secondary hover:border-mjolnir-gold/45">
      <div className="relative w-28 shrink-0 bg-surface-card overflow-hidden">
        {coverUrl ? (
          <img
            src={coverUrl}
            alt=""
            loading="lazy"
            className="h-full w-full object-cover transition-transform duration-500 group-hover:scale-105"
          />
        ) : (
          <div className="flex h-full w-full items-center justify-center bg-gradient-to-br from-surface-card to-surface-primary">
            <span className="font-mono text-sm font-bold tracking-widest text-text-secondary/50">
              {lobby.map_code}
            </span>
          </div>
        )}
      </div>

      <div className="flex flex-1 min-w-0 flex-col gap-2 p-3">
        <div className="flex items-start justify-between gap-2">
          <div className="min-w-0">
            <h4 className="truncate text-sm font-bold text-text-primary">{lobby.name}</h4>
            <p className="truncate text-xs text-text-secondary">
              {lobby.map_title ?? lobby.map_code} ·{" "}
              {GAME_TYPE_NAMES[lobby.game_type] ?? lobby.game_type}
            </p>
          </div>
          {full ? (
            <Badge>Full</Badge>
          ) : lobby.state === "in_game" ? (
            <Badge tone="gold">In game</Badge>
          ) : (
            <Badge tone="green">Open</Badge>
          )}
        </div>

        <div className="mt-auto flex items-end justify-between gap-3">
          <div className="min-w-0 flex-1">
            <div className="flex items-center gap-2.5 text-[11px] text-text-secondary tabular-nums">
              <span className="font-semibold text-text-primary">
                {lobby.players}/{lobby.max_players} players
              </span>
              {lobby.ping_ms !== null && <span>~{lobby.ping_ms} ms</span>}
              <span className="truncate">by {lobby.host}</span>
            </div>
            <div className="mt-1.5 h-1 w-full max-w-36 overflow-hidden rounded-full bg-surface-hover">
              <div
                className={`h-full rounded-full ${full ? "bg-text-secondary" : "bg-mjolnir-gold"}`}
                style={{ width: `${fill}%` }}
              />
            </div>
          </div>
          <ActionButton size="sm" tone="gold" disabled={full} onClick={onJoin}>
            {full ? "Full" : "Join"}
          </ActionButton>
        </div>
      </div>
    </article>
  );
}

function RecentMatchRow({ match, onOpen }: { match: MatchSummary; onOpen: () => void }) {
  const cover = resolveMedia(match.map_cover_url);
  const mode = GAME_TYPE_NAMES[match.game_type] ?? match.game_type;
  const winnerSeat = match.podium.find((p) => p.outcome === "win");
  const isTeam = match.team_game && match.red_score !== null && match.blue_score !== null;
  const totalTeamScore = (match.red_score ?? 0) + (match.blue_score ?? 0);
  const redPct = totalTeamScore === 0 ? 50 : Math.round(((match.red_score ?? 0) / totalTeamScore) * 100);

  return (
    <button
      type="button"
      onClick={onOpen}
      className="group launcher-card w-full text-left flex items-center gap-3.5 rounded-xl border border-border-subtle bg-surface-secondary p-2.5 hover:border-mjolnir-gold/45 cursor-pointer"
    >
      <div className="relative h-16 w-24 shrink-0 overflow-hidden rounded-lg border border-border-subtle/70 bg-surface-card">
        {cover ? (
          <img
            src={cover}
            alt=""
            loading="lazy"
            className="h-full w-full object-cover transition-transform duration-500 group-hover:scale-105"
          />
        ) : (
          <div className="flex h-full w-full items-center justify-center font-mono text-xs font-bold text-text-secondary/50">
            {match.map_code}
          </div>
        )}
        <span className="absolute bottom-1 right-1 rounded bg-surface-primary/85 px-1 py-0.5 font-mono text-[10px] text-text-secondary tabular-nums">
          {formatDuration(match.duration_ms)}
        </span>
      </div>

      <div className="min-w-0 flex-1">
        <div className="flex items-center justify-between gap-2">
          <p className="truncate text-sm font-bold text-text-primary group-hover:text-mjolnir-gold transition-colors">
            {match.map_title ?? match.map_code}
          </p>
          <span className="shrink-0 text-[11px] text-text-secondary">
            {timeAgo(match.ended_at.replace(" ", "T") + "Z")}
          </span>
        </div>

        <p className="mt-0.5 text-xs text-text-secondary">
          {mode} · {match.player_count} players
        </p>

        {isTeam ? (
          <div className="mt-1.5 flex items-center gap-2 text-[11px] font-bold tabular-nums">
            <span className="text-red-400">RED {match.red_score}</span>
            <div className="flex h-1.5 flex-1 max-w-28 overflow-hidden rounded-full bg-surface-hover">
              <span className="bg-red-400" style={{ width: `${redPct}%` }} />
              <span className="bg-sky-400 flex-1" />
            </div>
            <span className="text-sky-400">{match.blue_score} BLUE</span>
          </div>
        ) : winnerSeat ? (
          <p className="mt-1 text-xs text-text-secondary truncate">
            <span className="text-mjolnir-gold font-semibold">Winner</span> {winnerSeat.name}{" "}
            <span className="tabular-nums text-text-secondary/80">({winnerSeat.score})</span>
          </p>
        ) : (
          <p className="mt-1 text-xs text-text-secondary truncate">
            {match.end_reason === "abandoned" ? "Ended early" : "Draw"} · Hosted by {match.host}
          </p>
        )}
      </div>

      <span
        aria-hidden="true"
        className="pr-1 text-xs text-text-secondary group-hover:text-mjolnir-gold transition-colors shrink-0"
      >
        ↗
      </span>
    </button>
  );
}
