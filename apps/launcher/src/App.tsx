import { useCallback, useEffect, useRef, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { openUrl } from "@tauri-apps/plugin-opener";
import { WhatsNew } from "@mjolnir/hub-kit";
import Sidebar from "./components/Sidebar";
import Home from "./components/Home";
import Library from "./components/Library";
import Header from "./components/Header";
import UpdaterBanner, { useUpdater } from "./components/UpdaterBanner";
import SignInBanner from "./components/SignInBanner";
import CrashBanner from "./components/CrashBanner";
import ReplayModal from "./components/ReplayModal";
import Settings from "./components/Settings";
import Tools from "./components/Tools";
import Multiplayer from "./components/Multiplayer";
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
import { usePreflight } from "./launch/preflight";

/**
 * Home is the live hub command deck (live games, recent matches, newest mods,
 * quick play). My Mods is what is installed, Browse Hub is what exists, and
 * Updates is what is out of date. Multiplayer, Tools and Settings sit beside
 * them.
 */
export type View = "home" | "mods" | "multiplayer" | "tools" | "browse" | "updates" | "settings";

/**
 * A `mjolnir://` link, as the Rust side parsed it (src-tauri/src/links.rs):
 * a mod's page, a map's page, a lobby to join, a match replay to download/open,
 * or the game's out-of-date prompt asking for an update and a restart. Discord's
 * separate launch protocol starts the game; the game receives the join over Discord IPC.
 */
type HubLink =
  | { kind: "mod"; slug: string }
  | { kind: "map"; code: string }
  | { kind: "join"; lobby: string }
  | { kind: "replay"; id: string }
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
    preflight.run({ update: true, launch: () => invoke("launch_game") }).catch(console.error);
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
    preflight.run({ launch: () => invoke("discord_launch_game") }).catch(console.error);
    // Only a new Discord launch request starts a run.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [request]);
  return null;
}

function App() {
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
  const [openMod, setOpenMod] = useState<string | null>(null);
  const [browseTab, setBrowseTab] = useState<BrowseTab>("content");
  const [joinLobby, setJoinLobby] = useState<string | null>(null);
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
  const [resumeKeys, setResumeKeys] = useState<string[] | null>(null);
  useEffect(() => {
    invoke<{ launch: boolean; keys: string[] } | null>("resume_after_update_take").then(
      (resume) => {
        if (!resume) return;
        if (resume.launch) {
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
  const announceInstalled = () => {
    void updates.refresh();
    void refreshLibrary().then(checkLibraryUpdates);
  };

  // A profile opens over whatever is already there, so Back from it reveals
  // the mod you clicked the author on rather than dumping you at a list.
  // Opening a mod from a profile replaces it, which is the direction people
  // are actually travelling.
  const showMod = (slug: string) => {
    setOpenProfile(null);
    setOpenMod(slug);
  };
  const goTo = (view: View) => {
    setOpenProfile(null);
    setOpenMod(null);
    setActiveView(view);
  };

  // Links arrive two ways: one that started the launcher waits in Rust until
  // asked for, and one sent to a launcher already open comes as an event.
  // Either way the event only says "there is one"; taking it clears it, so
  // the same link is never acted on twice.
  const followLink = useRef<(link: HubLink) => void>(() => {});
  followLink.current = (link: HubLink) => {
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
        setActiveView("multiplayer");
        setReplayId(link.id);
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

  const viewKey = openProfile
    ? `profile:${openProfile}`
    : openMod
      ? `mod:${openMod}`
      : activeView;

  return (
    <PreflightProvider onApplied={() => announceInstalled()} installLauncher={updater.handleInstall}>
    <UpdateLinkRunner request={updateRequest} />
    <DiscordLinkRunner request={discordRequest} />
    <div className="flex h-screen w-screen bg-surface-primary">
      <Sidebar
        activeView={activeView}
        onNavigate={goTo}
        updater={updater}
        updateCount={updates.items.length}
        liveLobbies={pulse.lobbies.length}
      />
      <div className="flex flex-col flex-1 overflow-hidden">
        <UpdaterBanner updater={updater} onOpenUpdates={() => goTo("updates")} />
        <SignInBanner />
        <CrashBanner />
        <Header
          liveLobbies={pulse.lobbies.length}
          livePlayers={pulse.livePlayers}
          onOpenMultiplayer={() => goTo("multiplayer")}
        />
        <main className="flex-1 overflow-y-auto p-6 bg-[radial-gradient(ellipse_70%_40%_at_50%_-10%,rgba(212,168,67,0.06),transparent_65%)]">
          <div key={viewKey} className="launcher-view">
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
                    library={library}
                    pulse={pulse}
                    updateCount={updates.items.length}
                    onOpenMod={showMod}
                    onJoinLobby={joinLobbyNow}
                    onGoToMods={() => goTo("mods")}
                    onGoToMultiplayer={() => goTo("multiplayer")}
                    onGoToBrowse={() => goTo("browse")}
                    onGoToUpdates={() => goTo("updates")}
                  />
                )}
                {activeView === "mods" && (
                  <Library
                    library={library}
                    updateCount={updates.items.length}
                    onOpenMod={showMod}
                    onGoToUpdates={() => goTo("updates")}
                    onGoToBrowse={() => goTo("browse")}
                  />
                )}
                {activeView === "multiplayer" && (
                  <Multiplayer
                    library={library}
                    pulse={pulse}
                    onInstalled={() => void updates.refresh()}
                    onBrowseMaps={() => {
                      setBrowseTab("maps");
                      goTo("browse");
                    }}
                    onOpenMod={showMod}
                    onJoinLobby={joinLobbyNow}
                    joinLobby={joinLobby}
                    onJoinDismiss={() => setJoinLobby(null)}
                  />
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
                {activeView === "updates" && <Updates updates={updates} />}
                {activeView === "settings" && <Settings />}
              </>
            )}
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
      <ReplayModal replayId={replayId} onClose={() => setReplayId(null)} />
    </div>
    </PreflightProvider>
  );
}

export default App;
