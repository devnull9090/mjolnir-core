import { useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { ChevronDown, Shield, ShieldAlert, ShieldCheck } from "lucide-react";
import { ErrorNote } from "@mjolnir/hub-kit";
import type { EacStatus, EacRestoreResult, EacSetAsideResult } from "../launch/preflight";
import AffectedFiles from "./AffectedFiles";
import Dialog from "./Dialog";

/** Display Rust's resolved launch route, including automatic store selection
 * after a set-aside. Preflight still verifies the actual folder on every launch. */
export default function PlayOptions({
  status, onChanged, onSettings,
}: {
  status: EacStatus;
  onChanged: () => Promise<void>;
  onSettings: () => void;
}) {
  const [open, setOpen] = useState(false);
  const [busy, setBusy] = useState(false);
  const [notice, setNotice] = useState("");
  const [error, setError] = useState("");
  const protectedRoute = !status.direct_launch;
  const blocked = protectedRoute && !status.safe_for_online;
  const restore = status.safe_for_online && status.set_aside_active;
  const Icon = blocked ? ShieldAlert : protectedRoute ? ShieldCheck : Shield;
  const mode = blocked ? "Mods need attention" : protectedRoute ? "Protected play"
    : status.ue4ss_paused ? "Scripts paused" : "Modded play";
  const changeFiles = async () => {
    setBusy(true);
    setError("");
    setNotice("");
    try {
      if (await invoke<boolean>("game_is_running")) {
        throw new Error("Close the game before moving mods.");
      }
      if (restore) {
        const result = await invoke<EacRestoreResult>("eac_restore_mods");
        setNotice(`Restored ${result.restored} items. ` + (result.kept.length
          ? `Kept ${result.kept.length} backups because the files already exist.` : ""));
        if (result.failed.length) setError(`${result.failed.length} failed to restore. ${result.failed[0]}`);
      } else {
        const result = await invoke<EacSetAsideResult>("eac_set_aside_all_mods");
        setNotice(`Moved ${result.moved} items outside the game folder.`);
        if (result.failed.length) setError(`${result.failed.length} failed to move. ${result.failed[0]}`);
      }
      await onChanged();
    } catch (e) {
      setError(String(e));
    } finally {
      setBusy(false);
    }
  };

  return (
    <>
      <button
        className="mode-button" aria-haspopup="dialog" title="Play options"
        onClick={() => { setOpen(true); setNotice(""); setError(""); }}
      >
        <Icon size={18} className={protectedRoute && !blocked ? "text-accent-green" : "text-mjolnir-gold"} aria-hidden />
        <span>{mode}</span>
        <ChevronDown size={14} aria-hidden />
      </button>
      {open && (
        <Dialog title="Play options" busy={busy} onClose={() => setOpen(false)}>
          <div className="space-y-4 text-[13px] leading-relaxed text-text-secondary">
            <div>
              <h3 className="mb-1 flex items-center gap-2 text-sm font-semibold text-text-primary">
                <Icon size={17} aria-hidden /> {mode}
              </h3>
              {protectedRoute ? (
                <p>{blocked
                  ? "The store launch is blocked while mod files are in the game folder. Set them aside to use Easy Anti-Cheat."
                  : "Launch Game starts through the store with Easy Anti-Cheat. No active mod files were found in the game folder."}</p>
              ) : status.ue4ss_paused ? (
                <p>UE4SS is paused. Turn it on in My Mods to use Multiplayer and script mods. Set aside all mods before protected play.</p>
              ) : (
                <p>Launch Game starts with Easy Anti-Cheat off (<code>-noeac</code>) for MJOLNIR lobbies. For Firefight and other protected modes, set aside your mods.</p>
              )}
            </div>
            {!status.safe_for_online && <AffectedFiles status={status} />}
            {status.set_aside_active && (
              <div>
                <p>{status.set_aside_count.toLocaleString()} items set aside. Restore them for MJOLNIR lobbies.</p>
                <p className="select-text break-all font-mono text-xs">{status.set_aside_dir}</p>
              </div>
            )}
            {notice && <p role="status" className="text-accent-green">{notice}</p>}
            {error && <ErrorNote>{error}</ErrorNote>}
            <div className="flex flex-wrap items-center justify-between gap-2">
              <button disabled={busy} onClick={onSettings} className="subtle-button">Launch method</button>
              {(!status.safe_for_online || restore) && (
                <button className="gold-button" disabled={busy} onClick={() => void changeFiles()}>
                  {busy ? "Moving files…" : restore ? "Restore Mods" : "Set Aside Mods for Protected Play"}
                </button>
              )}
            </div>
          </div>
        </Dialog>
      )}
    </>
  );
}
