import { useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { plural, t } from "../i18n";
import { ErrorNote } from "@mjolnir/hub-kit";
import type { EacRestoreResult } from "../launch/preflight";

/** Local state of the selected copy of Halo, independent of the map catalog. */
export type MultiplayerStatus =
  | { kind: "noGame" | "setup" | "setAside" | "paused" | "ready" }
  | { kind: "repair"; detail: string; loader_missing: boolean };

/** Restoring protected files and resuming scripts are explicit player choices.
 * Checking for updates or visiting Multiplayer must never change either. */
export default function MultiplayerNotice({ status, onChanged }: {
  status: MultiplayerStatus;
  onChanged: () => Promise<void>;
}) {
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | string[]>("");
  const problem = typeof error === "string" ? error
    : plural("play.notice.failed", error.length, "Error: Could not restore {count} item. {reason}", "Error: Could not restore {count} items. {reason}", { reason: error[0] });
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
