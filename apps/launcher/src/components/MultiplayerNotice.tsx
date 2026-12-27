import { useState } from "react";
import { invoke } from "@tauri-apps/api/core";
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
  const [error, setError] = useState("");
  const restore = status.kind === "setAside";
  const resume = async () => {
    setBusy(true);
    setError("");
    try {
      if (restore) {
        const result = await invoke<EacRestoreResult>("eac_restore_mods");
        if (result.failed.length) throw new Error(`Could not restore ${result.failed.length} items. ${result.failed[0]}`);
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
      <h2 className="font-semibold">{restore ? "Mods set aside for protected play" : "UE4SS is paused"}</h2>
      <p className="text-sm text-text-secondary">
        {restore
          ? "Restore your existing files to return to MJOLNIR multiplayer. You can keep playing protected modes by leaving them set aside."
          : "Enable UE4SS to load Multiplayer, the HUD and your other script mods."}
      </p>
      {error && <ErrorNote>{error}</ErrorNote>}
      <button className="gold-button" disabled={busy} onClick={() => void resume()}>
        {busy ? "Working…" : restore ? "Restore Mods" : "Enable UE4SS"}
      </button>
    </section>
  );
}
