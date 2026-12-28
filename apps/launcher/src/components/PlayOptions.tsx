import { useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { getLocale, plural, rich, t } from "../i18n";
import { ChevronDown, Shield, ShieldAlert, ShieldCheck } from "lucide-react";
import { ErrorNote } from "@mjolnir/hub-kit";
import type { EacStatus, EacRestoreResult, EacSetAsideResult } from "../launch/preflight";
import AffectedFiles from "./AffectedFiles";
import Dialog from "./Dialog";
import { multiplayerMessage } from "./MultiplayerNotice";

// Keep file counts and paths in state so the result can be read in the
// selected language even after a settings change.
function fileChange(result: EacRestoreResult | EacSetAsideResult | null) {
  if (!result) return { notice: "", failure: "" };
  const { failed } = result;
  if ("restored" in result) {
    const restored = plural("play.options.restored", result.restored, "Restored {count} item.", "Restored {count} items.");
    const kept = plural("play.options.kept", result.kept.length,
      "Kept {count} backup because the file already exists.",
      "Kept {count} backups because the files already exist.");
    return {
      notice: result.kept.length ? [restored, kept].join(" ") : restored,
      failure: failed.length ? plural("play.options.restore_failed", failed.length,
        "{count} failed to restore. {reason}",
        "{count} failed to restore. {reason}", { reason: failed[0] }) : "",
    };
  }
  return {
    notice: plural("play.options.moved", result.moved, "Moved {count} item outside the game folder.", "Moved {count} items outside the game folder."),
    failure: failed.length ? plural("play.options.move_failed", failed.length,
      "{count} failed to move. {reason}",
      "{count} failed to move. {reason}", { reason: failed[0] }) : "",
  };
}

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
  const [result, setResult] = useState<EacRestoreResult | EacSetAsideResult | null>(null);
  const [error, setError] = useState<string | { running: true }>("");
  const { notice, failure } = fileChange(result);
  const problem = typeof error === "string" ? multiplayerMessage(error) || failure
    : t("play.options.close", "Error: Close the game before moving mods.");
  const protectedRoute = !status.direct_launch;
  const blocked = protectedRoute && !status.safe_for_online;
  const restore = status.safe_for_online && status.set_aside_active;
  const Icon = blocked ? ShieldAlert : protectedRoute ? ShieldCheck : Shield;
  const mode = blocked ? t("play.options.attention", "Mods need attention") : protectedRoute ? t("play.options.protected", "Protected play")
    : status.ue4ss_paused ? t("play.options.paused", "Scripts paused") : t("play.options.modded", "Modded play");
  const changeFiles = async () => {
    setBusy(true);
    setError("");
    setResult(null);
    try {
      if (await invoke<boolean>("game_is_running")) {
        setError({ running: true });
        return;
      }
      setResult(restore
        ? await invoke<EacRestoreResult>("eac_restore_mods")
        : await invoke<EacSetAsideResult>("eac_set_aside_all_mods"));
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
        className="mode-button" aria-haspopup="dialog" title={t("play.options.title", "Play options")}
        onClick={() => { setOpen(true); setResult(null); setError(""); }}
      >
        <Icon size={18} className={protectedRoute && !blocked ? "text-accent-green" : "text-mjolnir-gold"} aria-hidden />
        <span>{mode}</span>
        <ChevronDown size={14} aria-hidden />
      </button>
      {open && (
        <Dialog title={t("play.options.title", "Play options")} busy={busy} onClose={() => setOpen(false)}>
          <div className="space-y-4 text-[13px] leading-relaxed text-text-secondary">
            <div>
              <h3 className="mb-1 flex items-center gap-2 text-sm font-semibold text-text-primary">
                <Icon size={17} aria-hidden /> {mode}
              </h3>
              {protectedRoute ? (
                <p>{blocked
                  ? t("play.options.blocked", "The store launch is blocked while mod files are in the game folder. Set them aside to use Easy Anti-Cheat.")
                  : t("play.options.clear", "Launch Game starts through the store with Easy Anti-Cheat. No active mod files were found in the game folder.")}</p>
              ) : status.ue4ss_paused ? (
                <p>{t("play.options.scripts", "UE4SS is paused. Turn it on in My Mods to use Multiplayer and script mods. Set aside all mods before protected play.")}</p>
              ) : (
                <p>{rich("play.options.direct", "Launch Game starts with Easy Anti-Cheat off ({flag}) for MJOLNIR lobbies. For Firefight and other protected modes, set aside your mods.", {
                  flag: <code>-noeac</code>,
                })}</p>
              )}
            </div>
            {!status.safe_for_online && <AffectedFiles status={status} />}
            {status.set_aside_active && (
              <div>
                <p>{plural("play.options.set_aside", status.set_aside_count,
                  "{total} item set aside. Restore it for MJOLNIR lobbies.",
                  "{total} items set aside. Restore them for MJOLNIR lobbies.", { total: status.set_aside_count.toLocaleString(getLocale()) })}</p>
                <p className="select-text break-all font-mono text-xs">{status.set_aside_dir}</p>
              </div>
            )}
            {notice && <p role="status" className="text-accent-green">{notice}</p>}
            {problem && <ErrorNote>{problem}</ErrorNote>}
            <div className="flex flex-wrap items-center justify-between gap-2">
              <button disabled={busy} onClick={onSettings} className="subtle-button">{t("play.options.method", "Launch method")}</button>
              {(!status.safe_for_online || restore) && (
                <button className="gold-button" disabled={busy} onClick={() => void changeFiles()}>
                  {busy ? t("play.options.moving", "Moving files…") : restore ? t("play.restore", "Restore Mods") : t("play.options.aside", "Set Aside Mods for Protected Play")}
                </button>
              )}
            </div>
          </div>
        </Dialog>
      )}
    </>
  );
}
