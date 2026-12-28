import { useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { plural, t } from "../i18n";
import { ErrorNote } from "@mjolnir/hub-kit";
import type { EacRestoreResult } from "../launch/preflight";

/** Local state of the selected copy of Halo, independent of the map catalog. */
export type MultiplayerStatus =
  | { kind: "noGame" | "setup" | "setAside" | "paused" | "ready" }
  | { kind: "repair"; detail: string; loader_missing: boolean };

// Commands currently return English diagnostics. Match only the messages
// from multiplayer setup and restoring mods. Preserve IDs and unknown details.
export function multiplayerMessage(message: string): string {
  switch (message) {
    case "Close Halo before restoring mods.":
      return t("play.requirements.restore_running", "Close Halo before restoring mods.");
    case "Close Halo before changing the UE4SS setting.":
      return t("play.requirements.enable_running", "Close Halo before changing the UE4SS setting.");
    case "Game not found":
      return t("play.requirements.not_found", "Game not found");
    case "dwmapi.dll not found. Try reinstalling the modpack.":
      return t("play.requirements.dll", "dwmapi.dll not found. Try reinstalling the modpack.");
    case "The game was not found.":
      return t("play.requirements.missing", "The game was not found.");
    case "Choose the game folder in Launcher settings first.":
      return t("play.requirements.folder", "Choose the game folder in Launcher settings first.");
    case "Close Halo before installing multiplayer.":
      return t("play.requirements.running", "Close Halo before installing multiplayer.");
    case "Mods are set aside for protected play. Restore Mods before installing.":
      return t("play.requirements.aside", "Mods are set aside for protected play. Restore Mods before installing.");
    case "UE4SS is paused. Enable it in My Mods before installing multiplayer.":
      return t("play.requirements.paused", "UE4SS is paused. Enable it in My Mods before installing multiplayer.");
    case "UE4SS setup did not finish. Retry the installation.":
      return t("play.requirements.setup", "UE4SS setup did not finish. Retry the installation.");
    case "The game folder changed. Try again.":
      return t("play.requirements.changed", "The game folder changed. Try again.");
    case "The hub lists no official maps yet.":
      return t("play.requirements.maps", "The hub lists no official maps yet.");
    case "The hub lists no official Halo 2 maps yet.":
      return t("play.requirements.halo2", "The hub lists no official Halo 2 maps yet.");
    case "Close Halo before repairing multiplayer.":
      return t("play.requirements.repair", "Close Halo before repairing multiplayer.");
    case "Multiplayer repair requires modded play with UE4SS enabled.":
      return t("play.requirements.mods", "Multiplayer repair requires modded play with UE4SS enabled.");
    case "The multiplayer mod manifest signature did not verify.":
      return t("play.requirements.signature", "The multiplayer mod manifest signature did not verify.");
    case "Halo could not load the CE runtime. Check your free space and try again.":
      return t("play.requirements.runtime", "Halo could not load the CE runtime. Check your free space and try again.");
  }
  if (message.startsWith("Failed to enable modpack: ")) {
    return t("play.requirements.failed", "Failed to enable modpack: {reason}", { reason: message.slice("Failed to enable modpack: ".length) });
  }
  const signed = /^(MJOLNIR\w+) is not in the signed set yet$/.exec(message);
  if (signed) return t("play.requirements.unsigned", "{mod} is not in the signed set yet", { mod: signed[1] });
  const missing = /^(MJOLNIR\w+) is missing from the signed release\.$/.exec(message);
  if (missing) return t("play.requirements.unavailable", "{mod} is missing from the signed release.", { mod: missing[1] });
  return message;
}

// Needs::check reports one or both actions with the exact missing mod IDs.
export function multiplayerNeeds(message: string): string {
  const actions = /^(?:Install ([^.]+)\. ?)?(?:Enable ([^.]+)\.)?$/.exec(message);
  if (!actions) return multiplayerMessage(message);
  const mods = (list: string) => list.split(", ").map((id) =>
    id === "CE runtime" ? t("play.requirements.ce", "CE runtime") : id).join(", ");
  return [
    actions[1] && t("play.requirements.install", "Install {mods}.", { mods: mods(actions[1]) }),
    actions[2] && t("play.requirements.enable", "Enable {mods}.", { mods: mods(actions[2]) }),
  ].filter(Boolean).join(" ");
}

/** Restoring protected files and resuming scripts are explicit player choices.
 * Checking for updates or visiting Multiplayer must never change either. */
export default function MultiplayerNotice({ status, onChanged }: {
  status: MultiplayerStatus;
  onChanged: () => Promise<void>;
}) {
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | string[]>("");
  const problem = typeof error === "string" ? multiplayerMessage(error)
    : plural("play.notice.failed", error.length,
      "Error: Could not restore {count} item. {reason}",
      "Error: Could not restore {count} items. {reason}", { reason: error[0] });
  const restore = status.kind === "setAside";
  const resume = async () => {
    setBusy(true);
    setError("");
    try {
      if (restore) {
        const result = await invoke<EacRestoreResult>("eac_restore_mods");
        if (result.failed.length) {
          setError(result.failed);
          return;
        }
      } else {
        await invoke("set_modpack_enabled", { enabled: true });
      }
      await onChanged();
    } catch (e) {
      setError(String(e));
    } finally {
      setBusy(false);
    }
  };
  return (
    <section className="rounded-xl border border-border-subtle bg-surface-secondary p-4 space-y-2">
      <h2 className="font-semibold">{restore ? t("play.notice.aside", "Mods set aside for protected play") : t("play.notice.paused", "UE4SS is paused")}</h2>
      <p className="text-sm text-text-secondary">
        {restore
          ? t("play.notice.restore", "Restore your existing files to return to MJOLNIR multiplayer. You can keep playing protected modes by leaving them set aside.")
          : t("play.notice.enable", "Enable UE4SS to load Multiplayer, the HUD and your other script mods.")}
      </p>
      {problem && <ErrorNote>{problem}</ErrorNote>}
      <button className="gold-button" disabled={busy} onClick={() => void resume()}>
        {busy ? t("play.notice.working", "Working…") : restore ? t("play.restore", "Restore Mods") : t("play.notice.action", "Enable UE4SS")}
      </button>
    </section>
  );
}
