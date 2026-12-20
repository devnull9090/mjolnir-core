import { createContext, useCallback, useContext, useEffect, useRef, useState, type ReactNode } from "react";
import { invoke } from "@tauri-apps/api/core";
import { CheckCircle2, Play, X } from "lucide-react";
import { Spinner } from "@mjolnir/hub-kit";
import { usePreflight, type ReplaySelection } from "./preflight";
import Dialog from "../components/Dialog";

type Selection = ReplaySelection & { title: string };
type Setup = "install" | "enable" | "ready";
type Session = { id: string; launched: boolean; title: string; status: string };
type Player = {
  play: (film: ReplaySelection, title: string) => void;
  busy: boolean;
};
const Context = createContext<Player | null>(null);
export const useReplayPlayer = () => useContext(Context)!;

const errors: Record<string, string> = {
  missing_map: "This map is unavailable. Check that the matching map is installed and enabled in My Mods.",
  changed: "The recording changed or is no longer available. Refresh Theater and try again.",
  incompatible: "Halo couldn’t open this film. It may require a different game build, map or set of mods.",
  unavailable: "The game couldn’t start Theater. Check the Lobby, Level Loader and Theater mods in My Mods.",
  busy: "Another match or recording is starting. Return to Halo’s main menu, then try again.",
  fireteam: "Leave your fireteam before playing a recording. Playback is solo.",
  map_failed: "Halo couldn’t load the map for this recording. Check your installed map and mods.",
  expired: "The request expired before Halo was ready. Open the main menu in modded play and try again.",
  timed_out: "Halo didn’t confirm playback. Return to its main menu and check the game version and map.",
};

function describe(session: Session) {
  switch (session.status) {
    case "playing": return "Playing in Halo";
    case "loading": return "Loading the map and recording in Halo…";
    case "shaders": return "Waiting for Halo to finish compiling shaders…";
    case "waiting_menu": return "Return to Halo’s main menu to begin playback.";
    default: return session.launched
      ? "Starting Halo. Finish signing in to begin playback."
      : "Waiting for Halo’s main menu. Finish signing in if prompted.";
  }
}

/** The player outlives Theater, including a deep link or a trip to My Mods. */
export function ReplayPlayer({ children, resume }: { children: ReactNode; resume: ReplaySelection | null }) {
  const preflight = usePreflight();
  const [busy, setBusy] = useState(false);
  const [prompt, setPrompt] = useState<{ film: Selection; setup: Setup } | null>(null);
  const [error, setError] = useState("");
  const [session, setSession] = useState<Session | null>(null);
  const lastResume = useRef<ReplaySelection | null>(null);
  const locked = useRef(false);

  const release = useCallback(() => {
    setPrompt(null);
    setSession(null);
    setBusy(false);
    locked.current = false;
  }, []);

  const start = useCallback(async (film: Selection, enableHelper: boolean) => {
    setPrompt(null);
    const { title, ...selection } = film;
    try {
      const ok = await preflight.run({
        replay: selection,
        launch: async () => {
          const result = await invoke<{ id: string; launched: boolean }>("play_local_replay", { selection, enableHelper });
          setSession({ ...result, title, status: "waiting" });
        },
      });
      if (!ok) release();
    } catch {
      // The normal preflight dialog already displays launch errors.
      release();
    }
  }, [preflight, release]);

  const play = useCallback(async (target: ReplaySelection, title: string) => {
    if (locked.current) return;
    locked.current = true;
    setBusy(true);
    setError("");
    const selection = { film_name: target.film_name, profile: target.profile ?? null, revision: target.revision };
    try {
      const setup = await invoke<Setup>("check_replay_playback", { selection });
      const film = { ...selection, title };
      if (setup !== "ready") setPrompt({ film, setup });
      else await start(film, false);
    } catch (reason) {
      setError(String(reason));
      release();
    }
  }, [release, start]);

  useEffect(() => {
    if (resume && resume !== lastResume.current) {
      lastResume.current = resume;
      void play(resume, resume.film_name);
    }
  }, [resume, play]);

  const id = session?.id;
  useEffect(() => {
    if (!id) return;
    let active = true;
    let timer: number;
    const poll = async () => {
      try {
        const status = await invoke<string>("replay_playback_status", { id });
        if (!active) return;
        if (errors[status]) {
          setError(errors[status]);
          release();
          return;
        }
        setSession((s) => s && s.id === id && s.status !== status ? { ...s, status } : s);
        if (status === "playing") {
          timer = window.setTimeout(release, 3500);
          return;
        }
        timer = window.setTimeout(poll, 1200);
      } catch (reason) {
        if (active) { setError(String(reason)); release(); }
      }
    };
    void poll();
    return () => { active = false; window.clearTimeout(timer); };
  }, [id, release]);

  const cancel = async () => {
    if (!session) return;
    try {
      if (await invoke<boolean>("cancel_replay_playback", { id: session.id })) release();
    } catch (reason) {
      setError(String(reason));
    }
  };

  return (
    <Context.Provider value={{ play, busy }}>
      {children}
      {prompt && (
        <Dialog title="Enable direct replay playback?" onClose={release}>
          <div className="space-y-4 text-[13px] leading-relaxed text-text-secondary">
            <div className="flex items-center gap-2 text-text-primary font-semibold">
              <Play size={15} fill="currentColor" className="shrink-0 text-mjolnir-gold" />
              <span className="break-all">{prompt.film.title}</span>
            </div>
            <p>{prompt.setup === "install"
              ? "This installs MJOLNIRReplay, a small UE4SS script bundled with the launcher, and enables it for modded play."
              : "This turns MJOLNIRReplay back on for modded play."} You can turn it off in My Mods → Script mods.</p>
            <p>Playback begins after sign-in and shader compilation. CU5 playback is enabled for this replay only. Your save folder stays the same. Nothing is uploaded.</p>
            <div className="flex justify-end gap-2">
              <button className="subtle-button" onClick={release}>Cancel</button>
              <button className="gold-button" onClick={() => void start(prompt.film, true)}>Enable &amp; play</button>
            </div>
          </div>
        </Dialog>
      )}
      {session && (
        <div className="replay-status" role="status">
          {session.status === "playing"
            ? <CheckCircle2 size={18} className="shrink-0 text-accent-green" />
            : <Spinner className="h-4 w-4 shrink-0 text-mjolnir-gold" />}
          <div className="min-w-0 flex-1">
            <p className="truncate font-semibold text-text-primary">{session.title}</p>
            <p>{describe(session)}</p>
          </div>
          {session.status === "playing"
            ? <button className="icon-button" onClick={release} aria-label="Dismiss playback status"><X size={16} /></button>
            : session.status !== "loading" && <button className="subtle-button" onClick={() => void cancel()}>Cancel</button>}
        </div>
      )}
      {error && (
        <Dialog title="Playback unavailable" onClose={() => setError("")}>
          <p role="alert" className="text-sm text-text-secondary leading-relaxed">{error}</p>
          <div className="flex justify-end mt-5">
            <button className="subtle-button" onClick={() => setError("")}>Done</button>
          </div>
        </Dialog>
      )}
    </Context.Provider>
  );
}
