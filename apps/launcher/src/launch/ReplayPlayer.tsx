import { createContext, useCallback, useContext, useEffect, useRef, useState, type ReactNode } from "react";
import { invoke } from "@tauri-apps/api/core";
import { t } from "../i18n";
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

// Keep protocol status codes in state and translate only while rendering.
const errors = new Map<string, () => string>([
  ["missing_map", () => t("play.playback.missing_map", "This map is unavailable. Check that the matching map is installed and enabled in My Mods.")],
  ["changed", () => t("play.playback.changed", "The recording changed or is no longer available. Refresh Theater and try again.")],
  ["incompatible", () => t("play.playback.incompatible", "Halo couldn’t open this film. It may require a different game build, map or set of mods.")],
  ["unavailable", () => t("play.playback.unavailable", "The game couldn’t start Theater. Check the Lobby, Level Loader and Theater mods in My Mods.")],
  ["busy", () => t("play.playback.busy", "Another match or recording is starting. Return to Halo’s main menu, then try again.")],
  ["fireteam", () => t("play.playback.fireteam", "Leave your fireteam before playing a recording. Playback is solo.")],
  ["map_failed", () => t("play.playback.map_failed", "Halo couldn’t load the map for this recording. Check your installed map and mods.")],
  ["expired", () => t("play.playback.expired", "The request expired before Halo was ready. Open the main menu in modded play and try again.")],
  ["timed_out", () => t("play.playback.timed_out", "Halo didn’t confirm playback. Return to its main menu and check the game version and map.")],
]);

// These messages come from the native replay reader and playback checks.
// Preserve filenames, IDs and any unfamiliar diagnostic verbatim.
export function replayMessage(message: string): string {
  const version = /^This (CU\d+) recording needs a matching game build\. You have (CU\d+)\.$/.exec(message);
  if (version) return t("play.film.version", "This {recorded} recording needs a matching game build. You have {installed}.", {
    recorded: version[1], installed: version[2],
  });
  const required = /^Install or enable (MJOLNIR\w+) in My Mods before playing recordings\.$/.exec(message);
  if (required) return t("play.film.dependency", "Install or enable {mod} in My Mods before playing recordings.", { mod: required[1] });
  switch (message) {
    case "The original film exceeds the Hub’s 256 MiB limit.":
      return t("play.film.error.large", "The original film exceeds the Hub’s 256 MiB limit.");
    case "This recording is incomplete or uses an unsupported film format.":
      return t("play.film.error.incomplete", "This recording is incomplete or uses an unsupported film format.");
    case "The Hub accepts recordings up to six hours long.":
      return t("play.film.error.duration", "The Hub accepts recordings up to six hours long.");
    case "Recording not found. Refresh Theater and select a local film.":
      return t("play.film.error.select", "Recording not found. Refresh Theater and select a local film.");
    case "Theater needs a film name under 128 bytes.":
      return t("play.film.error.name_length", "Theater needs a film name under 128 bytes.");
    case "This recording changed. Refresh Theater and select it again.":
      return t("play.film.error.changed", "This recording changed. Refresh Theater and select it again.");
    case "This recording has no playable frames.":
      return t("play.film.error.frames", "This recording has no playable frames.");
    case "Halo could not identify the map in this recording.":
      return t("play.film.error.map", "Halo could not identify the map in this recording.");
    case "Missing film engine.":
      return t("play.film.error.engine", "Missing film engine.");
    case "This saved film engine is unsupported.":
      return t("play.film.error.unsupported", "This saved film engine is unsupported.");
    case "Install the MJOLNIR runtime before playing recordings.":
      return t("play.film.error.runtime", "Install the MJOLNIR runtime before playing recordings.");
    case "The MJOLNIRReplay folder contains a different version or local changes. Back it up and remove it before enabling this helper.":
      return t("play.film.error.helper_conflict", "The MJOLNIRReplay folder contains a different version or local changes. Back it up and remove it before enabling this helper.");
    case "Select Play again to enable the replay helper.":
      return t("play.film.error.enable", "Select Play again to enable the replay helper.");
    case "Playback needs modded play. Restore your mods and choose modded play in Launch method first.":
      return t("play.film.error.mods", "Playback needs modded play. Restore your mods and choose modded play in Launch method first.");
    case "Install UE4SS before playing a recording.":
      return t("play.film.error.loader", "Install UE4SS before playing a recording.");
    case "Enable UE4SS in My Mods before playing a recording.":
      return t("play.film.error.activate", "Enable UE4SS in My Mods before playing a recording.");
    case "Close Halo once to enable direct replay playback, then select Play again.":
      return t("play.film.error.restart", "Close Halo once to enable direct replay playback, then select Play again.");
    case "The recording changed while opening. Refresh Theater and try again.":
      return t("play.film.error.opening", "The recording changed while opening. Refresh Theater and try again.");
    case "Another recording is waiting for Halo. Cancel it first or wait for it to expire.":
      return t("play.film.error.pending", "Another recording is waiting for Halo. Cancel it first or wait for it to expire.");
    case "Another recording is already starting.":
      return t("play.film.error.busy", "Another recording is already starting.");
    case "Recording request replaced.":
      return t("play.film.error.replaced", "Recording request replaced.");
    case "Cannot find game data.":
      return t("play.film.error.data", "Cannot find game data.");
    default: return message;
  }
}

function describe(session: Session) {
  switch (session.status) {
    case "playing": return t("play.playback.playing", "Playing in Halo");
    case "loading": return t("play.playback.loading", "Loading the map and recording in Halo…");
    case "shaders": return t("play.playback.shaders", "Waiting for Halo to finish compiling shaders…");
    case "waiting_menu": return t("play.playback.menu", "Return to Halo’s main menu to begin playback.");
    default: return session.launched
      ? t("play.playback.start", "Starting Halo. Finish signing in to begin playback.")
      : t("play.playback.wait", "Waiting for Halo’s main menu. Finish signing in if prompted.");
  }
}

/** The player outlives Theater, including a deep link or a trip to My Mods. */
export function ReplayPlayer({ children, resume }: { children: ReactNode; resume: ReplaySelection | null }) {
  const preflight = usePreflight();
  const [busy, setBusy] = useState(false);
  const [prompt, setPrompt] = useState<{ film: Selection; setup: Setup } | null>(null);
  const [error, setError] = useState<string | { status: string }>("");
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
        if (errors.has(status)) {
          setError({ status });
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
        <Dialog title={t("play.playback.direct", "Enable direct replay playback?")} onClose={release}>
          <div className="space-y-4 text-[13px] leading-relaxed text-text-secondary">
            <div className="flex items-center gap-2 text-text-primary font-semibold">
              <Play size={15} fill="currentColor" className="shrink-0 text-mjolnir-gold" />
              <span className="break-all">{prompt.film.title}</span>
            </div>
            <p>{prompt.setup === "install"
              ? t("play.playback.install", "This installs MJOLNIRReplay, a small UE4SS script bundled with the launcher, and enables it for modded play.")
              : t("play.playback.enable", "This turns MJOLNIRReplay back on for modded play.")}{" "}
              {t("play.playback.disable", "You can turn it off in My Mods → Script mods.")}</p>
            <p>{t("play.playback.info", "Playback begins after sign-in and shader compilation. CU5 playback is enabled for this replay only. Your save folder stays the same. Nothing is uploaded.")}</p>
            <div className="flex justify-end gap-2">
              <button className="subtle-button" onClick={release}>{t("play.cancel", "Cancel")}</button>
              <button className="gold-button" onClick={() => void start(prompt.film, true)}>{t("play.playback.confirm", "Enable & play")}</button>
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
            ? <button className="icon-button" onClick={release} aria-label={t("play.playback.dismiss", "Dismiss playback status")}><X size={16} /></button>
            : session.status !== "loading" && <button className="subtle-button" onClick={() => void cancel()}>{t("play.cancel", "Cancel")}</button>}
        </div>
      )}
      {error && (
        <Dialog title={t("play.playback.failed", "Playback unavailable")} onClose={() => setError("")}>
          <p role="alert" className="text-sm text-text-secondary leading-relaxed">
            {typeof error === "string" ? replayMessage(error) : errors.get(error.status)?.()}
          </p>
          <div className="flex justify-end mt-5">
            <button className="subtle-button" onClick={() => setError("")}>{t("play.done", "Done")}</button>
          </div>
        </Dialog>
      )}
    </Context.Provider>
  );
}
