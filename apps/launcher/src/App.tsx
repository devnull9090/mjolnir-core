import { lazy, Suspense, useCallback, useEffect, useLayoutEffect, useRef, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { openUrl } from "@tauri-apps/plugin-opener";
import { WhatsNew } from "@mjolnir/hub-kit";
import { t, useLocale } from "./i18n";
import Sidebar, { type View } from "./components/Sidebar";
import Home from "./components/Home";
import Library from "./components/Library";
import Header from "./components/Header";
import { useUpdater } from "./components/UpdaterBanner";
import QuickSearch from "./components/QuickSearch";
import GameSettings from "./components/GameSettings";
import type { SettingsTab } from "./components/Settings";
import ReplayModal from "./components/ReplayModal";
import Tools from "./components/Tools";
import Multiplayer from "./components/Multiplayer";
import type { LookRequest } from "./components/LookPanel";
import Browse, { type BrowseTab } from "./components/Browse";
import Updates from "./components/Updates";
import { ModDetail } from "./components/hub/ModDetail";
import { UserProfile } from "./components/hub/UserProfile";
import { HubShell } from "./hub/HubShell";
import { hubClient } from "./hub/client";
import { useHubLibrary } from "./hub/library";
import { useHubPulse } from "./hub/useHubPulse";
import { useUpdates } from "./updates/useUpdates";
import { useWhatsNew } from "./updates/useWhatsNew";
import { PreflightProvider } from "./launch/PreflightProvider";
import { usePreflight, type ReplaySelection } from "./launch/preflight";
import { ReplayPlayer } from "./launch/ReplayPlayer";

const Settings = lazy(() => import("./components/Settings"));
const Theater = lazy(() => import("./components/Theater"));

/**
 * A `mjolnir://` link, as the Rust side parsed it (src-tauri/src/links.rs):
 * a mod's page, a map's page, a lobby to join, a match replay to download/open,
 * a shared look to preview in the game,
 * or the game's out-of-date prompt asking for an update and a restart. Discord's
 * separate launch protocol starts the game; the game receives the join over Discord IPC.
 */
type HubLink =
  | { kind: "mod"; slug: string }
  | { kind: "map"; code: string }
  | { kind: "join"; lobby: string }
  | { kind: "replay"; id: string }
  | { kind: "look"; code: string }
  | { kind: "update" }
  | { kind: "discordlaunch" };

/**
 * Runs the update a `mjolnir://update` link asked for, each time `request`
 * changes: wait for the game to close, update, start it again
 * (launch/PreflightProvider.tsx). Rendered inside the provider so it can
 * reach it.
 */
function UpdateLinkRunner({ request }: { request: number }) {
  const preflight = usePreflight();
  useEffect(() => {
    if (request === 0) return;
    preflight.run({ update: true, launch: (setAside) => invoke("launch_game", { setAside }) }).catch(console.error);
    // Only a new request starts a run; `preflight` is stable.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [request]);
  return null;
}

/** Start the game for Discord, keeping the normal installation checks.
 * The command rechecks whether the game started while preflight was open.
 */
function DiscordLinkRunner({ request }: { request: number }) {
  const preflight = usePreflight();
  useEffect(() => {
    if (request === 0) return;
    preflight.run({ multiplayer: true, launch: (setAside) => invoke("discord_launch_game", { setAside }) }).catch(console.error);
    // Only a new Discord launch request starts a run.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [request]);
  return null;
}

function App() {
  // Re-render the existing tree so changing language preserves dialogs,
  // unsaved edits, pairing, transfers, and the current view.
  useLocale();
  const updater = useUpdater();
  // Lifted out of AppBody because the provider needs it too: author names
  // anywhere in the kit — a comment, a review, a mod byline — open a profile
  // through the context, and the provider sits above the body.
  const [openProfile, setOpenProfile] = useState<string | null>(null);

  return (
    // One hub session for the whole app: the account, the pairing dialog and
    // the API client are shared by My Mods and Browse Hub alike.
    <HubShell onOpenProfile={setOpenProfile}>
      <AppBody updater={updater} openProfile={openProfile} setOpenProfile={setOpenProfile} />
    </HubShell>
  );
}

function AppBody({
  updater,
  openProfile,
  setOpenProfile,
}: {
  updater: ReturnType<typeof useUpdater>;
  openProfile: string | null;
  setOpenProfile: (id: string | null) => void;
}) {
  const [activeView, setActiveView] = useState<View>("home");
  const [searching, setSearching] = useState(false);
  const [filmsRevision, setFilmsRevision] = useState(0);
  const [openMod, setOpenMod] = useState<string | null>(null);
  const [browseTab, setBrowseTab] = useState<BrowseTab>("content");
  const [settingsTab, setSettingsTab] = useState<SettingsTab>("launch");
  const [joinLobby, setJoinLobby] = useState<string | null>(null);
  const [look, setLook] = useState<LookRequest | null>(null);
  const [replayId, setReplayId] = useState<string | null>(null);
  const [updateRequest, setUpdateRequest] = useState(0);
  const [discordRequest, setDiscordRequest] = useState(0);
  // Both the library and the update manager read this; keeping one instance
  // means one set of hub calls and no disagreement about what is installed.
  const library = useHubLibrary();
  const pulse = useHubPulse();
  const whatsNew = useWhatsNew();
  // Keyed on the callback rather than on the hook's return value, which is a
  // fresh object every render: `useUpdates` keys its apply callback on this.
  const { announce: announceWhatsNew } = whatsNew;
  const { refresh: refreshLibrary, checkUpdates: checkLibraryUpdates } = library;
  const announce = useCallback(
    (completed: Parameters<typeof announceWhatsNew>[0]) => {
      void announceWhatsNew(completed);
      // The update manager installs through its own commands, so the library
      // would otherwise keep the pre-update state and the Multiplayer and My
      // Mods screens would go on offering what was just installed.
      void refreshLibrary().then(checkLibraryUpdates);
    },
    [announceWhatsNew, refreshLibrary, checkLibraryUpdates],
  );
  const updates = useUpdates(updater, announce);

  // A launcher update interrupted a run and restarted us into this launcher:
  // pick it up. A launch (or the game's update link) runs the launch check
  // again, which installs what is still out of date and starts the game; the
  // Updates screen applies what was selected there and is still offered.
  // Either way it is checked afresh, by this launcher's code.
  const [resumeReplay, setResumeReplay] = useState<ReplaySelection | null>(null);
  const [resumeKeys, setResumeKeys] = useState<string[] | null>(null);
  useEffect(() => {
    invoke<{ launch: boolean; keys: string[]; replay?: ReplaySelection } | null>("resume_after_update_take").then(
      (resume) => {
        if (!resume) return;
        if (resume.launch && resume.replay) {
          setActiveView("theater");
          setResumeReplay(resume.replay);
        } else if (resume.launch) {
          followLink.current({ kind: "update" });
        } else {
          setActiveView("updates");
          setResumeKeys(resume.keys);
        }
      },
      () => {},
    );
  }, []);
  const { loading: updatesLoading, items: updateItems, apply: applyUpdates } = updates;
  useEffect(() => {
    if (!resumeKeys || updatesLoading) return;
    setResumeKeys(null);
    const keys = resumeKeys.filter((k) => updateItems.some((i) => i.key === k));
    if (keys.length > 0) void applyUpdates(keys);
  }, [resumeKeys, updatesLoading, updateItems, applyUpdates]);
  // A launch's own updates (launch/PreflightProvider.tsx) install outside
  // the update manager: the same refreshes it would make.
  const announceInstalled = async () => {
    await Promise.all([updates.refresh(), refreshLibrary().then(checkLibraryUpdates)]);
  };

  // A profile opens over whatever is already there, so Back from it reveals
  // the mod you clicked the author on rather than dumping you at a list.
  // Opening a mod from a profile replaces it, which is the direction people
  // are actually travelling.
  const showMod = (slug: string) => {
    setOpenProfile(null);
    setOpenMod(slug);
  };
  const main = useRef<HTMLElement>(null);
  const goTo = (view: View) => {
    setOpenProfile(null);
    setOpenMod(null);
    // Returning to Settings through search can leave the view key unchanged,
    // even when the language selector is on another tab or off screen.
    if (view === "settings") {
      setSettingsTab("launch");
      main.current?.scrollTo(0, 0);
    }
    setActiveView(view);
  };

  // Links arrive two ways: one that started the launcher waits in Rust until
  // asked for, and one sent to a launcher already open comes as an event.
  // Either way the event only says "there is one"; taking it clears it, so
  // the same link is never acted on twice.
  const followLink = useRef<(link: HubLink) => void>(() => {});
  followLink.current = (link: HubLink) => {
    setSearching(false);
    setOpenProfile(null);
    switch (link.kind) {
      case "mod":
        setActiveView("browse");
        setOpenMod(link.slug);
        break;
      case "map":
        setActiveView("browse");
        setBrowseTab("maps");
        setOpenMod(null);
        // The page is the map's mod; the link names the map by its code.
        hubClient.getMap(link.code).then(
          (m) => setOpenMod(m.slug),
          () => {},
        );
        break;
      case "join":
        setOpenMod(null);
        setActiveView("multiplayer");
        setJoinLobby(link.lobby);
        break;
      case "replay":
        setOpenMod(null);
        setActiveView("theater");
        setReplayId(link.id);
        break;
      case "look":
        setOpenMod(null);
        setActiveView("multiplayer");
        setLook((last) => ({ code: link.code, n: (last?.n ?? 0) + 1 }));
        break;
      case "update":
        setOpenMod(null);
        setActiveView("updates");
        setUpdateRequest((n) => n + 1);
        break;
      case "discordlaunch":
        setOpenMod(null);
        setActiveView("multiplayer");
        setDiscordRequest((n) => n + 1);
        break;
    }
  };
  useEffect(() => {
    const take = () =>
      invoke<HubLink | null>("take_pending_link").then(
        (link) => {
          if (link) followLink.current(link);
        },
        () => {},
      );
    void take();
    const stop = listen("mjolnir-link", () => void take());
    return () => {
      void stop.then((unlisten) => unlisten());
    };
  }, []);

  const joinLobbyNow = (lobbyId: string) => {
    setOpenProfile(null);
    setOpenMod(null);
    setActiveView("multiplayer");
    setJoinLobby(lobbyId);
  };

  useLayoutEffect(() => {
    const shortcut = (e: KeyboardEvent) => {
      if ((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === "k") {
        e.preventDefault();
        if (!document.querySelector("dialog[open], [aria-modal='true']")) {
          document.querySelector<HTMLElement>("#notices:popover-open")?.hidePopover();
          setSearching(true);
        }
      }
    };
    window.addEventListener("keydown", shortcut);
    return () => window.removeEventListener("keydown", shortcut);
  }, []);

  const viewKey = openProfile
    ? `profile:${openProfile}`
    : openMod
      ? `mod:${openMod}`
      : activeView;

  // A look is handed over when its panel opens, so leaving the page ends it:
  // coming back must not write it, or start the game, again.
  useEffect(() => {
    if (viewKey !== "multiplayer") setLook(null);
  }, [viewKey]);

  useEffect(() => { main.current?.scrollTo(0, 0); }, [viewKey]);

  return (
    <PreflightProvider onApplied={() => announceInstalled()} installLauncher={updater.handleInstall}>
      <ReplayPlayer resume={resumeReplay}>
        <UpdateLinkRunner request={updateRequest} />
        <DiscordLinkRunner request={discordRequest} />
        <div className="launcher-shell">
          <Sidebar
            activeView={activeView}
            onNavigate={goTo}
            showLaunch={viewKey !== "home"}
            updateCount={updates.items.length}
            liveLobbies={pulse.lobbies.length}
          />
          <div className="flex flex-col flex-1 overflow-hidden">
            <Header
              pulse={pulse}
              updater={updater}
              onOpenUpdates={() => goTo("updates")}
              onSearch={() => setSearching(true)}
            />
            <main ref={main} className="launcher-main">
              <GameSettings visible={viewKey === "game"} />
              <div key={viewKey} className="launcher-view">
                <Suspense fallback={<div className="launcher-skeleton h-40 rounded-xl" role="status" aria-label={t("shell.loading", "Loading")} />}>
                  {openProfile ? (
                    <UserProfile
                      userId={openProfile}
                      onBack={() => setOpenProfile(null)}
                      onOpenMod={showMod}
                    />
                  ) : openMod ? (
                    <ModDetail slug={openMod} library={library} onBack={() => setOpenMod(null)} />
                  ) : (
                    <>
                      {activeView === "home" && (
                        <Home
                          onModsChanged={updates.refresh}
                          library={library}
                          pulse={pulse}
                          onOpenMod={showMod}
                          onJoinLobby={joinLobbyNow}
                          onNavigate={goTo}
                        />
                      )}
                      {activeView === "mods" && (
                        <Library
                          onModsChanged={updates.refresh}
                          library={library}
                          updateCount={updates.items.length}
                          onOpenMod={showMod}
                          onGoToUpdates={() => goTo("updates")}
                          onGoToBrowse={() => goTo("browse")}
                          onGoToSettings={() => goTo("settings")}
                        />
                      )}
                      {activeView === "multiplayer" && (
                        <Multiplayer
                          status={updates.multiplayer}
                          library={library}
                          pulse={pulse}
                          onInstalled={updates.refresh}
                          onBrowseMaps={() => {
                            setBrowseTab("maps");
                            goTo("browse");
                          }}
                          onOpenMod={showMod}
                          onJoinLobby={joinLobbyNow}
                          joinLobby={joinLobby}
                          onJoinDismiss={() => setJoinLobby(null)}
                          look={look}
                          onLookDone={() => setLook(null)}
                        />
                      )}
                      {activeView === "theater" && (
                        <Theater maps={pulse.maps} installed={library.state?.installed ?? []} onOpenReplay={setReplayId} revision={filmsRevision} />
                      )}
                      {activeView === "tools" && <Tools />}
                      {activeView === "browse" && (
                        <Browse
                          library={library}
                          onOpenMod={showMod}
                          tab={browseTab}
                          onTab={setBrowseTab}
                        />
                      )}
                      {activeView === "updates" && <Updates updates={updates} onChanged={announceInstalled} />}
                      {activeView === "settings" && (
                        <Settings tab={settingsTab} onTab={setSettingsTab} onModsChanged={announceInstalled} />
                      )}
                    </>
                  )}
                </Suspense>
              </div>
            </main>
          </div>

          {/* Above everything, because it is the account of a change that has
              already happened to the app the player is looking at. */}
          <WhatsNew
            releases={whatsNew.releases}
            onClose={whatsNew.dismiss}
            onOpenLink={(url) => void openUrl(url)}
          />
          {searching && (
            <QuickSearch library={library.state} maps={pulse.maps} mods={pulse.latestMods}
              onNavigate={goTo} onOpenMod={showMod} onClose={() => setSearching(false)} />
          )}
          {replayId && (
            <ReplayModal
              key={replayId}
              replayId={replayId}
              onInstalled={() => setFilmsRevision((n) => n + 1)}
              onClose={() => setReplayId(null)}
            />
          )}
        </div>
      </ReplayPlayer>
    </PreflightProvider>
  );
}

export default App;
