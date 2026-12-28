/**
 * A look shared on the Hub (`mjolnir://look/<code>`). The launcher only hands
 * it over: `hub_open_look` leaves the code where the game looks for it and
 * starts the game when it is not running; the game fetches the look, checks
 * it and previews it in the Armory, equipping nothing (docs/armory.md).
 */
import { useCallback, useEffect, useRef, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { t } from "../i18n";
import { usePreflight } from "../launch/preflight";
import { multiplayerMessage, multiplayerNeeds } from "./MultiplayerNotice";

export interface LookRequest {
  code: string;
  /** Counts the links, so the same look clicked again opens again. */
  n: number;
}

type LookPhase =
  | { kind: "opening" }
  | { kind: "installing" }
  | { kind: "not-ready"; message: string }
  | { kind: "started"; launched: boolean }
  | { kind: "error"; message?: string };

export default function LookPanel({
  look,
  installing,
  onInstall,
  onDismiss,
}: {
  look: LookRequest;
  /** Something is installing on this page, so the button waits. */
  installing: boolean;
  /** Installs or switches on what `hub_open_look` found missing. */
  onInstall: () => Promise<void>;
  onDismiss: () => void;
}) {
  const { code } = look;
  const [phase, setPhase] = useState<LookPhase>({ kind: "opening" });
  const preflight = usePreflight();
  // One automatic hand-over per link: React runs effects twice in development.
  const handedOver = useRef(false);
  // An install outlives the panel: once dismissed, it must not start the game.
  const live = useRef(false);
  useEffect(() => {
    live.current = true;
    return () => {
      live.current = false;
    };
  }, []);

  const open = useCallback(async () => {
    setPhase({ kind: "opening" });
    try {
      const running = await invoke<boolean>("game_is_running").catch(() => false);
      if (!live.current) return;
      let launched = false;
      let notReady: string | null = null;
      const hand = async (setAside?: boolean) => {
        try {
          launched = (await invoke<{ launched: boolean }>("hub_open_look", { code, setAside })).launched;
        } catch (e) {
          // Answered here with a button, not by the launch dialog's error.
          const message = String(e);
          if (!message.startsWith("not_ready:")) throw e;
          notReady = message.slice("not_ready:".length).trim();
        }
      };
      // Starting the game runs a launch's checks first, as a join does.
      if (running) await hand();
      else if (!(await preflight.run({ launch: hand }))) {
        setPhase({ kind: "error" });
        return;
      }
      setPhase(notReady !== null ? { kind: "not-ready", message: notReady } : { kind: "started", launched });
    } catch (e) {
      setPhase({ kind: "error", message: String(e) });
    }
  }, [code, preflight]);

  useEffect(() => {
    if (handedOver.current) return;
    handedOver.current = true;
    void open();
  }, [open]);

  const install = async () => {
    setPhase({ kind: "installing" });
    try {
      await onInstall();
    } catch (e) {
      setPhase({ kind: "error", message: String(e) });
      return;
    }
    if (live.current) await open();
  };

  const line = (() => {
    switch (phase.kind) {
      case "opening":
        return t("play.look.open", "Handing the look to Halo…");
      case "installing":
        return t("play.look.preparing", "Installing what the Armory needs…");
      case "not-ready":
        return multiplayerNeeds(phase.message);
      case "started":
        return phase.launched
          ? t("play.look.start", "Starting Halo. Press start at the title screen and the Armory previews the look. Nothing is equipped until you press Equip.")
          : t("play.look.running", "Halo is already running: switch to it and the Armory previews the look from the main menu. Nothing is equipped until you press Equip.");
      case "error":
        return t("play.look.failed", "Could not open the look: {reason}", { reason: phase.message === undefined
          ? t("play.cancelled", "Cancelled before the game started.") : multiplayerMessage(phase.message) });
    }
  })();

  return (
    <div className="bg-surface-secondary border border-mjolnir-gold/40 rounded-xl p-4">
      <div className="flex items-start gap-4">
        <div className="flex-1 min-w-0">
          <p className="text-xs uppercase tracking-wide text-mjolnir-gold">{t("play.look.title", "Shared look")}</p>
          <p className="font-semibold mt-1">
            {code.slice(0, 4)}-{code.slice(4)}
          </p>
          <p
            className={`text-sm mt-1 ${phase.kind === "error" ? "text-red-400" : "text-text-secondary"}`}
            role="status"
          >
            {line}
          </p>
        </div>
        <div className="flex items-center gap-2 shrink-0">
          {phase.kind === "not-ready" && (
            <button onClick={() => void install()} disabled={installing} className="gold-button">
              {t("play.look.install", "Install and open")}
            </button>
          )}
          {phase.kind === "error" && (
            <button
              onClick={() => void open()}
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
