import { useCallback, useEffect, useRef, useState, type ReactNode } from "react";
import { invoke } from "@tauri-apps/api/core";
import { getLocale, modeName, plural, t } from "../i18n";
import { listen } from "@tauri-apps/api/event";
import { Badge, GAME_TYPE_NAMES, HubError, RefreshIcon, type Lobby, type MapListing } from "@mjolnir/hub-kit";
import { HUB_SITE, hubClient } from "../hub/client";
import { usePreflight } from "../launch/preflight";
import type { Library } from "../hub/library";
import type { HubPulse } from "../hub/useHubPulse";
import { LiveLobbyCard } from "./Home";
import MultiplayerNotice, { multiplayerMessage, multiplayerNeeds, type MultiplayerStatus } from "./MultiplayerNotice";
import LookPanel, { type LookRequest } from "./LookPanel";
import { MapTile, isHaloCeMap, mapGame, mapStatus, type MapStatus } from "./hub/MapTile";

interface InstallProgress {
  stage: string;
  message: string;
  percent: number;
}

interface MultiplayerInstall {
  installed: string[];
  current: string[];
  failed: string[];
}

function progressLabel(message: string) {
  switch (message) {
    case "Checking multiplayer requirements…":
      return t("play.progress.checking", "Checking multiplayer requirements…");
    case "Installing UE4SS and MJOLNIR Core…":
      return t("play.progress.core", "Installing UE4SS and MJOLNIR Core…");
    case "Installing the multiplayer mods and CE runtime…":
      return t("play.progress.setup", "Installing the multiplayer mods and CE runtime…");
    case "Checking the multiplayer mods":
      return t("play.progress.mods", "Checking the multiplayer mods");
    case "Registering the maps with the game":
      return t("play.progress.register", "Registering the maps with the game");
    case "Done":
      return t("play.done", "Done");
  }
  return message.startsWith("Installing ")
    ? t("play.progress.install", "Installing {title}", { title: message.slice("Installing ".length) }) : message;
}

function installFailure(message: string) {
  const suffix = ": no published release";
  return message.endsWith(suffix)
    ? t("play.progress.unpublished", "{title}: no published release", { title: message.slice(0, -suffix.length) }) : message;
}

function humanSize(bytes: number): string {
  const mb = Math.round(bytes / 1_048_576);
  return (getLocale() === "en" ? mb : mb.toLocaleString(getLocale())) + " MB";
}

/**
 * One run of an install-everything command (`hub_install_multiplayer`, or
 * `hub_install_halo2_maps` for the Halo 2 pack), its progress heard on
 * `install-progress` under that command's stage.
 */
function usePackInstall(command: string, stage: string, after: () => Promise<void>) {
  const [running, setRunning] = useState(false);
  const [progress, setProgress] = useState<InstallProgress | null>(null);
  const [result, setResult] = useState<MultiplayerInstall | null>(null);
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    const stop = listen<InstallProgress>("install-progress", (event) => {
      if (event.payload.stage === stage) setProgress(event.payload);
    });
    return () => {
      void stop.then((unlisten) => unlisten());
    };
  }, [stage]);

  /** True when everything installed; the join panel waits on this. */
  async function install(): Promise<boolean> {
    setRunning(true);
    setError(null);
    setResult(null);
    try {
      const done = await invoke<MultiplayerInstall>(command);
      setResult(done);
      return done.failed.length === 0;
    } catch (e) {
      setError(String(e));
      return false;
    } finally {
      setProgress(null);
      try {
        await after();
      } finally {
        setRunning(false);
      }
    }
  }

  return { running, progress, result, error, install };
}

/**
 * The classic maps, and the one button that installs everything they need:
 * every official CE map pack, the CE runtime pack they share, and the code
 * mods that put MULTIPLAYER on the main menu (hub::install_multiplayer).
 * Running it again updates what moved on and skips the rest.
 *
 * The official Halo 2 maps are a second, optional pack with a button of its
 * own (hub::install_halo2_maps); Install multiplayer never takes them.
 * Community maps are never part of either: they install one at a time from
 * Browse Hub's Maps tab, or in game when a lobby needs one.
 */
export default function Multiplayer({
  status,
  library,
  pulse,
  onInstalled,
  onBrowseMaps,
  onOpenMod,
  onJoinLobby,
  joinLobby,
  onJoinDismiss,
  look,
  onLookDone,
}: {
  library: Library;
  pulse?: HubPulse;
  /** Lets the Updates tab drop what this run just installed. */
  onInstalled: () => Promise<void>;
  status: MultiplayerStatus | null;
  /** Browse Hub's Maps tab, where community maps are found. */
  onBrowseMaps?: () => void;
  /** Opens a map's mod detail page inside the launcher. */
  onOpenMod?: (slug: string) => void;
  /** Selects a live lobby from the list below to join now. */
  onJoinLobby?: (lobbyId: string) => void;
  /** A lobby id from a `mjolnir://join/<id>` link, to join now. */
  joinLobby?: string | null;
  onJoinDismiss?: () => void;
  /** A shared look from a `mjolnir://look/<code>` link, to open now. */
  look?: LookRequest | null;
  onLookDone?: () => void;
}) {
  const [official, setOfficial] = useState<MapListing[] | null>(null);
  const [loadError, setLoadError] = useState<string | null>(null);

  const load = useCallback(async () => {
    try {
      setOfficial(await hubClient.listMaps({ official: true }));
      setLoadError(null);
    } catch (e) {
      setLoadError(String(e));
    }
  }, []);

  useEffect(() => {
    void load();
  }, [load]);

  // One listing, split by game here the way the installs split theirs, so a
  // hub that predates `game` lists everything as CE.
  const maps = official && official.filter(isHaloCeMap);
  const halo2 = official && official.filter((m) => mapGame(m) === "halo2");
  const halo2Size = (halo2 ?? []).reduce((sum, m) => sum + (m.release?.file_size ?? 0), 0);

  const after = async () => {
    await Promise.all([library.refresh(), onInstalled()]);
  };
  const ce = usePackInstall("hub_install_multiplayer", "multiplayer", after);
  const h2 = usePackInstall("hub_install_halo2_maps", "halo2-maps", after);
  const [lookInstalling, setLookInstalling] = useState(false);
  const installForLook = async () => {
    setLookInstalling(true);
    try {
      await invoke("hub_prepare_look");
    } finally {
      setLookInstalling(false);
      await after();
    }
  };
  // All write the same install state: one run at a time.
  const busy = ce.running || h2.running || lookInstalling;

  // The state file is a record of what was installed, not proof it is still
  // on disk: a map whose files were deleted reads as not installed, so the
  // button offers it again (hub::missing_files).
  const [missingFiles, setMissingFiles] = useState<Set<string>>(new Set());
  useEffect(() => {
    invoke<string[]>("hub_missing_files").then(
      (slugs) => setMissingFiles(new Set(slugs)),
      () => setMissingFiles(new Set()),
    );
  }, [library.state]);

  const installedBySlug = new Map((library.state?.installed ?? []).map((m) => [m.slug, m]));
  const statusOf = (m: MapListing) =>
    mapStatus(m, installedBySlug.get(m.slug), missingFiles.has(m.slug));
  const tiles = (list: MapListing[]) => (
    <div className="grid grid-cols-2 xl:grid-cols-3 gap-3.5">
      {list.map((m) => (
        <MapTile
          key={m.code}
          map={m}
          have={installedBySlug.get(m.slug)}
          status={statusOf(m)}
          onSelect={onOpenMod ? () => onOpenMod(m.slug) : undefined}
        />
      ))}
    </div>
  );

  if (!status || status.kind === "noGame" || status.kind === "setAside" || status.kind === "paused") {
    return (
      <div className="collection-page">
        <h1 className="page-title">{t("play.multiplayer", "Multiplayer")}</h1>
        {!status ? (
          <button className="text-link" onClick={() => void onInstalled()}>{t("play.requirements.retry", "Check multiplayer requirements again")}</button>
        ) : status.kind === "noGame" ? (
          <p>{t("play.requirements.choose", "Choose your Halo folder in Launcher settings → Installation first.")}</p>
        ) : (
          <MultiplayerNotice status={status} onChanged={after} />
        )}
      </div>
    );
  }

  const resolveCover = (code: string) => {
    const raw = pulse?.coversByCode.get(code) ?? null;
    if (!raw) return null;
    return raw.startsWith("/") ? `${HUB_SITE}${raw}` : raw;
  };

  return (
    <div className="collection-page">
      <div className="view-top">
        <h1 className="page-title">{t("play.multiplayer", "Multiplayer")}</h1>
        {onBrowseMaps && (
          <button
            onClick={onBrowseMaps}
            className="text-link"
          >
            {t("play.maps.community", "Community maps")} →
          </button>
        )}
      </div>

      {joinLobby && (
        <JoinPanel
          lobby={joinLobby}
          installing={busy}
          onInstallMultiplayer={ce.install}
          onDismiss={() => onJoinDismiss?.()}
        />
      )}

      {look && (
        <LookPanel
          key={look.n}
          look={look}
          installing={busy}
          onInstall={installForLook}
          onDismiss={() => onLookDone?.()}
        />
      )}

      {pulse && !pulse.loading && pulse.lobbies.length === 0 && (
        <div className="flex items-center gap-3 px-4 py-3 text-[13px] text-text-secondary bg-surface-secondary border border-border-subtle rounded-lg">
          {pulse.lobbiesUnavailable ? t("play.lobby.offline", "Couldn’t refresh public lobbies.") : t("play.lobby.empty", "No public lobbies right now.")}
          <button className="ml-auto text-link" onClick={() => void pulse.refresh()} disabled={pulse.refreshing}>
            <RefreshIcon className={`w-3.5 h-3.5 ${pulse.refreshing ? "animate-spin" : ""}`} /> {t("play.refresh", "Refresh")}
          </button>
        </div>
      )}

      {pulse && pulse.lobbies.length > 0 && (
        <section className="space-y-2.5">
          <div className="flex items-center justify-between gap-3">
            <div className="flex items-center gap-2">
              <span className="h-2 w-2 rounded-full bg-accent-green animate-pulse" />
              <h3 className="text-xs font-bold uppercase tracking-[0.14em] text-text-secondary">
                {t("play.lobby.live", "Live lobbies right now")}
              </h3>
              <Badge tone="green">
                {plural("play.lobby.available", pulse.lobbies.length,
                  "{count} open",
                  "{count} open")} · {t("play.lobby.online", "{count} playing", { count: pulse.livePlayers })}
              </Badge>
            </div>
            <button
              type="button"
              onClick={() => void pulse.refresh()}
              disabled={pulse.refreshing}
              className="inline-flex items-center gap-1.5 text-xs text-text-secondary hover:text-text-primary cursor-pointer disabled:opacity-50"
            >
              <RefreshIcon className={`w-3.5 h-3.5 ${pulse.refreshing ? "animate-spin" : ""}`} />
              {t("play.refresh", "Refresh")}
            </button>
          </div>
          <div className="grid grid-cols-1 lg:grid-cols-2 gap-3">
            {pulse.lobbies.map((lobby) => (
              <LiveLobbyCard
                key={lobby.id}
                lobby={lobby}
                coverUrl={resolveCover(lobby.map_code)}
                onJoin={() => onJoinLobby?.(lobby.id)}
              />
            ))}
          </div>
        </section>
      )}

      <h2 className="font-semibold text-lg">{t("play.maps.ce", "Halo CE maps")}</h2>
      {loadError && <button className="text-link" onClick={() => void load()}>{t("play.maps.retry", "Retry map list")}</button>}
      <PackPanel
        maps={maps}
        loadError={loadError}
        statusOf={statusOf}
        run={ce}
        busy={busy}
        installLabel={t("play.maps.install", "Install multiplayer")}
        updateLabel={t("play.maps.update", "Update maps")}
        repair={status.kind === "repair" || status.kind === "setup"}
        missingNote={t("play.maps.includes", "Also installs UE4SS, Core, Lobby, HUD, Level Loader and the shared CE runtime as needed.")}
      />

      {maps && maps.length > 0 && tiles(maps)}

      {halo2 && halo2.length > 0 && (
        <>
          <div className="pt-2">
            <h3 className="text-lg font-bold">{t("play.maps.halo2", "Halo 2 maps")}</h3>
            <p className="text-sm text-text-secondary mt-0.5">
              {halo2Size
                ? plural("play.maps.optional_size", halo2.length,
                  "An optional pack with {count} Halo 2 multiplayer map, about {size}. Install multiplayer does not include it.",
                  "An optional pack of the {count} Halo 2 multiplayer maps, about {size}. Install multiplayer does not include them.", { size: humanSize(halo2Size) })
                : plural("play.maps.optional", halo2.length,
                  "An optional pack with {count} Halo 2 multiplayer map. Install multiplayer does not include it.",
                  "An optional pack of the {count} Halo 2 multiplayer maps. Install multiplayer does not include them.")}
            </p>
          </div>
          <PackPanel
            maps={halo2}
            loadError={loadError}
            statusOf={statusOf}
            run={h2}
            busy={busy}
            installLabel={t("play.maps.install_halo2", "Install Halo 2 maps")}
            updateLabel={t("play.maps.update_halo2", "Update Halo 2 maps")}
          />
          {tiles(halo2)}
        </>
      )}
    </div>
  );
}

/**
 * Where one pack of official maps stands, with its install button: how many
 * maps are missing or out of date and how big they are, the run's progress
 * and what it did.
 */
function PackPanel({
  maps,
  loadError,
  statusOf,
  run,
  busy,
  installLabel,
  updateLabel,
  missingNote,
  repair = false,
}: {
  maps: MapListing[] | null;
  loadError: string | null;
  statusOf: (m: MapListing) => MapStatus;
  run: ReturnType<typeof usePackInstall>;
  /** Some pack is installing, so this button waits. */
  busy: boolean;
  installLabel: string;
  updateLabel: string;
  missingNote?: ReactNode;
  repair?: boolean;
}) {
  const missing = (maps ?? []).filter((m) => statusOf(m) !== "installed");
  const download = missing.reduce((sum, m) => sum + (m.release?.file_size ?? 0), 0);
  const { running, progress, result, error } = run;

  return (
    <div className="bg-surface-secondary border border-border-subtle rounded-xl p-4">
      <div className="flex items-center gap-4">
        <div className="flex-1 min-w-0">
          {maps === null ? (
            <p className="text-sm text-text-secondary">
              {loadError ? t("play.maps.error", "Cannot reach the hub: {reason}", { reason: loadError }) : t("play.maps.check", "Checking the hub…")}
            </p>
          ) : !missing.length && repair ? (
            <p className="text-sm">{t("play.maps.ready_repair", "Your maps are installed. Repair multiplayer to play them.")}</p>
          ) : missing.length === 0 ? (
            <p className="text-sm">{plural("play.maps.current", maps.length,
              "{count} map is installed and up to date.",
              "All {count} maps are installed and up to date.")}</p>
          ) : (
            <p className="text-sm">
              {download
                ? plural("play.maps.missing_size", maps.length,
                  "{missing} of {count} map to install or update · about {size}.",
                  "{missing} of {count} maps to install or update · about {size}.", { missing: missing.length, size: humanSize(download) })
                : plural("play.maps.missing", maps.length,
                  "{missing} of {count} map to install or update.",
                  "{missing} of {count} maps to install or update.", { missing: missing.length })}
              {missingNote ? <> {missingNote}</> : null}
            </p>
          )}
          {progress && (
            <div className="mt-2">
              <div className="h-1.5 rounded bg-surface-hover overflow-hidden">
                <div
                  className="h-full bg-mjolnir-gold transition-all"
                  style={{ width: `${Math.round(progress.percent)}%` }}
                />
              </div>
              <p className="text-xs text-text-secondary mt-1">{progressLabel(progress.message)}</p>
            </div>
          )}
          {error && <p className="text-xs text-red-400 mt-1">{multiplayerMessage(error)}</p>}
          {result && (
            <p className="text-xs text-text-secondary mt-1">
              {result.failed.length
                ? t("play.maps.partial", "{installed} installed, {current} already current, {failed} failed.", {
                  installed: result.installed.length, current: result.current.length, failed: result.failed.length,
                })
                : t("play.maps.complete", "{installed} installed, {current} already current.", {
                  installed: result.installed.length, current: result.current.length,
                })}
            </p>
          )}
          {result?.failed.map((f) => (
            <p key={f} className="text-xs text-red-400 mt-0.5">
              {installFailure(f)}
            </p>
          ))}
        </div>
        {(running || (maps && (repair || missing.length > 0))) && (
          <button onClick={() => void run.install()} disabled={busy || !maps} className="gold-button shrink-0">
            {running ? t("play.installing", "Installing…") : !missing.length && repair ? t("play.maps.repair", "Repair multiplayer")
              : maps && missing.length < maps.length ? updateLabel : installLabel}
          </button>
        )}
      </div>
    </div>
  );
}

/** What `hub_join_lobby` answers: whether it had to start the game. */
interface JoinStart {
  launched: boolean;
}

type JoinPhase =
  | { kind: "looking" }
  | { kind: "gone" }
  | { kind: "joining" }
  | { kind: "not-ready"; message: string }
  | { kind: "started"; launched: boolean }
  | { kind: "error"; message?: string };

/**
 * A game picked on the website (`mjolnir://join/<id>`). The launcher only
 * hands it over: `hub_join_lobby` leaves the lobby id where MJOLNIR Lobby
 * looks for it and starts the game when it is not running; the game then
 * joins from the main menu through FIND GAMES, downloading the map first
 * when it has to, exactly as a join picked in game would.
 */
function JoinPanel({
  lobby,
  installing,
  onInstallMultiplayer,
  onDismiss,
}: {
  lobby: string;
  installing: boolean;
  onInstallMultiplayer: () => Promise<boolean>;
  onDismiss: () => void;
}) {
  const [game, setGame] = useState<Lobby | null>(null);
  const [phase, setPhase] = useState<JoinPhase>({ kind: "looking" });
  // One automatic hand-over per link: a second would start the game twice
  // (React runs effects twice in development, and the lookup may rerun).
  const handedOver = useRef<string | null>(null);

  const preflight = usePreflight();
  const join = useCallback(async () => {
    setPhase({ kind: "joining" });
    try {
      // A join that starts the game runs a launch's checks first
      // (launch/PreflightProvider.tsx); one the running game picks up
      // cannot change anything under it.
      const running = await invoke<boolean>("game_is_running").catch(() => false);
      let started: JoinStart | null = null;
      const hand = async (setAside?: boolean) => {
        started = await invoke<JoinStart>("hub_join_lobby", { lobby, setAside });
      };
      if (running) await hand();
      else if (!(await preflight.run({ multiplayer: true, launch: hand }))) {
        setPhase({ kind: "error" });
        return;
      }
      const r = started as JoinStart | null;
      setPhase({ kind: "started", launched: r?.launched ?? !running });
    } catch (e) {
      const message = String(e);
      setPhase(
        message.startsWith("not_ready:")
          ? { kind: "not-ready", message: message.slice("not_ready:".length).trim() }
          : { kind: "error", message },
      );
    }
  }, [lobby, preflight]);

  // Look the game up first: a link can outlive its lobby, and starting the
  // game for one that has already ended only to be told so in game is worse
  // than saying it here. A hub that cannot be reached is no reason to stop,
  // the game checks again anyway.
  useEffect(() => {
    let live = true;
    setGame(null);
    setPhase({ kind: "looking" });
    hubClient
      .listLobbies()
      // A private game is in no list: only its own lookup finds it, by the
      // id or join code the link carries. One the hub does not know (404) has
      // ended; any other failure there is no reason to stop.
      .then(async (lobbies) => {
        const listed = lobbies.find((l) => l.id === lobby);
        if (listed) return listed;
        try {
          return await hubClient.getLobby(lobby);
        } catch (e) {
          if (e instanceof HubError && e.status === 404) return null;
          throw e;
        }
      })
      .then(
      (found) => {
        if (!live) return;
        setGame(found);
        if (!found) setPhase({ kind: "gone" });
        else if (handedOver.current !== lobby) {
          handedOver.current = lobby;
          void join();
        }
      },
      () => {
        if (!live || handedOver.current === lobby) return;
        handedOver.current = lobby;
        void join();
      },
    );
    return () => {
      live = false;
    };
  }, [lobby, join]);

  const who = game ? t("play.join.host", "{host}'s game", { host: game.host }) : t("play.join.game", "the game");
  const line = (() => {
    switch (phase.kind) {
      case "looking":
        return t("play.join.looking", "Looking up the game…");
      case "gone":
        return t("play.join.ended", "That game has ended or is no longer listed.");
      case "joining":
        return t("play.join.joining", "Handing {who} to Halo…", { who });
      case "not-ready":
        return multiplayerNeeds(phase.message) || t("play.join.missing", "Multiplayer is not installed yet.");
      case "started":
        return phase.launched
          ? t("play.join.start", "Starting Halo. Press start at the title screen and it joins {who} from the main menu.", { who })
          : t("play.join.running", "Halo is already running: switch to it and it joins {who} from the main menu.", { who });
      case "error":
        return t("play.join.failed", "Could not join: {reason}", { reason: phase.message === undefined
          ? t("play.cancelled", "Cancelled before the game started.") : multiplayerMessage(phase.message) });
    }
  })();

  return (
    <div className="bg-surface-secondary border border-mjolnir-gold/40 rounded-xl p-4">
      <div className="flex items-start gap-4">
        <div className="flex-1 min-w-0">
          <p className="text-xs uppercase tracking-wide text-mjolnir-gold">{t("play.join.website", "Join from the website")}</p>
          {game ? (
            <p className="font-semibold mt-1 truncate">
              {game.name}
              <span className="font-normal text-text-secondary">
                {" "}
                · {game.map_title ?? game.map_code} · {modeName(game.game_type, GAME_TYPE_NAMES[game.game_type] ?? game.game_type)} ·{" "}
                {game.players}/{game.max_players}
              </span>
            </p>
          ) : null}
          <p
            className={`text-sm mt-1 ${
              phase.kind === "error" || phase.kind === "gone" ? "text-red-400" : "text-text-secondary"
            }`}
          >
            {line}
          </p>
        </div>
        <div className="flex items-center gap-2 shrink-0">
          {phase.kind === "not-ready" && (
            <button
              onClick={() =>
                void onInstallMultiplayer().then((ok) => {
                  if (ok) void join();
                })
              }
              disabled={installing}
              className="px-3 py-1.5 rounded-lg text-sm font-semibold
                bg-gradient-to-r from-mjolnir-gold to-mjolnir-gold-dim text-surface-primary
                hover:brightness-110 disabled:opacity-50 cursor-pointer transition-all"
            >
              {installing ? t("play.installing", "Installing…") : t("play.join.install", "Install multiplayer and join")}
            </button>
          )}
          {phase.kind === "error" && (
            <button
              onClick={() => void join()}
              className="px-3 py-1.5 rounded-lg text-sm border border-border-subtle hover:border-mjolnir-gold/40 cursor-pointer"
            >
              {t("play.try_again", "Try again")}
            </button>
          )}
          <button
            onClick={onDismiss}
            className="px-3 py-1.5 rounded-lg text-sm text-text-secondary hover:text-text-primary cursor-pointer"
          >
            {phase.kind === "started" ? t("play.done", "Done") : t("play.dismiss", "Dismiss")}
          </button>
        </div>
      </div>
    </div>
  );
}
