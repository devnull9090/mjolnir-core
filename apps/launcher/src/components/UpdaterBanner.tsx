import { rich, t } from "../i18n";
import { useCallback, useEffect, useRef, useState } from "react";
import { check, Update } from "@tauri-apps/plugin-updater";

import { reportTransfer } from "../updates/useTransfers";

export type UpdateStatus = "idle" | "checking" | "available" | "dismissed" | "downloading" | "done" | "error";

/**
 * A launcher left open checks for its own update again by itself: when its
 * window comes back into focus, at most this often, and on a slow timer. A
 * launcher opened before a release otherwise never saw it, not even from
 * Check again (#501).
 */
export const RECHECK_ON_FOCUS_MS = 20 * 60 * 1000;
export const RECHECK_EVERY_MS = 60 * 60 * 1000;

/**
 * What a check that found `found` leaves the status at. A background check
 * (focus, timer) keeps a release the player dismissed dismissed; an explicit
 * one (Check again) lists it again. Nothing found is "idle".
 */
export function statusAfterCheck(
  found: string | null,
  explicit: boolean,
  dismissedVersion: string | null,
): UpdateStatus {
  if (!found) return "idle";
  if (!explicit && found === dismissedVersion) return "dismissed";
  return "available";
}

export interface UpdateState {
  update: Update | null;
  status: UpdateStatus;
  version: string | null;
  downloadedBytes: number;
  totalBytes: number;
  /**
   * Why the last check failed, if it did. A failed check and "you are up to
   * date" look identical from the outside, which is how a missing updater
   * capability once hid every launcher update from every player. Anything
   * that goes wrong here gets said out loud now.
   */
  checkError: string | null;
  handleInstall: () => Promise<void>;
  dismiss: () => void;
  /**
   * Ask the update server again. Explicit by default (Check again): a
   * release the player dismissed is listed again. `{ explicit: false }` is
   * a background check, which leaves it dismissed.
   */
  recheck: (opts?: { explicit?: boolean }) => Promise<void>;
}

export function useUpdater(): UpdateState {
  const [update, setUpdate] = useState<Update | null>(null);
  const [status, setStatus] = useState<UpdateStatus>("idle");
  const [version, setVersion] = useState<string | null>(null);
  const [downloadedBytes, setDownloadedBytes] = useState(0);
  const [totalBytes, setTotalBytes] = useState(0);
  const [checkError, setCheckError] = useState<string | null>(null);

  // Read inside the memoised callbacks below, which must not change identity.
  const statusNow = useRef<UpdateStatus>("idle");
  statusNow.current = status;
  const versionNow = useRef<string | null>(null);
  versionNow.current = version;
  const dismissedVersion = useRef<string | null>(null);
  const lastCheck = useRef(0);
  const checking = useRef(false);

  // These are memoised because the update manager keys an effect on their
  // identity: a fresh function every render would re-check for updates on
  // every render, forever.
  const checkForUpdates = useCallback(async (opts?: { explicit?: boolean }) => {
    const explicit = opts?.explicit ?? true;
    // One at a time, and never over an install under way.
    const busy = statusNow.current === "downloading" || statusNow.current === "done";
    if (checking.current || busy) return;
    checking.current = true;
    lastCheck.current = Date.now();
    try {
      // A background check is silent: the banner and the list keep what
      // they show until it answers.
      if (explicit) setStatus("checking");
      const updateResult = await check();
      setCheckError(null);
      if (updateResult) {
        setUpdate(updateResult);
        setVersion(updateResult.version);
      }
      setStatus(statusAfterCheck(updateResult?.version ?? null, explicit, dismissedVersion.current));
    } catch (err) {
      console.error("Update check failed:", err);
      setCheckError(String(err));
      if (explicit) setStatus("idle");
    } finally {
      checking.current = false;
    }
  }, []);

  useEffect(() => {
    void checkForUpdates();
  }, [checkForUpdates]);

  // Left open: again on focus (at most every RECHECK_ON_FOCUS_MS) and every
  // RECHECK_EVERY_MS, both in the background.
  useEffect(() => {
    const background = () => void checkForUpdates({ explicit: false });
    const onFocus = () => {
      if (Date.now() - lastCheck.current >= RECHECK_ON_FOCUS_MS) background();
    };
    window.addEventListener("focus", onFocus);
    const timer = window.setInterval(background, RECHECK_EVERY_MS);
    return () => {
      window.removeEventListener("focus", onFocus);
      window.clearInterval(timer);
    };
  }, [checkForUpdates]);

  const handleInstall = useCallback(async () => {
    // A launch's check (preflight.rs) can find the release before this
    // hook's own check has answered, or after it failed: ask again rather
    // than report a launcher update as done that never ran.
    const target = update ?? (await check());
    if (!target) throw new Error("No launcher update was found to install.");

    try {
      setStatus("downloading");
      let downloaded = 0;
      let total: number | null = null;

      // On Windows the installer takes over here: the launcher exits, and
      // the NSIS installer (update mode) starts the new one.
      await target.downloadAndInstall((event) => {
        switch (event.event) {
          case "Started":
            total = event.data.contentLength || null;
            setTotalBytes(total ?? 0);
            break;
          case "Progress":
            downloaded += event.data.chunkLength;
            setDownloadedBytes(downloaded);
            reportTransfer({ task: "launcher", received: downloaded, total, written: 0 });
            break;
          case "Finished":
            setStatus("done");
            break;
        }
      });
    } catch (err) {
      console.error("Failed to install update:", err);
      setStatus("error");
      // The manager applies items in sequence and reports per-row failures;
      // it can only do that if a failed install actually rejects.
      throw err;
    }
  }, [update]);

  const dismiss = useCallback(() => {
    dismissedVersion.current = versionNow.current;
    setStatus("dismissed");
  }, []);

  return {
    update,
    status,
    version,
    downloadedBytes,
    totalBytes,
    checkError,
    handleInstall,
    dismiss,
    recheck: checkForUpdates,
  };
}

interface UpdaterBannerProps {
  updater: UpdateState;
  /** Sends the player to the manager, where this update sits alongside the rest. */
  onOpenUpdates?: () => void;
}

export default function UpdaterBanner({ updater, onOpenUpdates }: UpdaterBannerProps) {
  const { update, status, downloadedBytes, totalBytes, handleInstall, dismiss } = updater;

  // Don't show if idle, checking, dismissed, or no update
  if (status === "idle" || status === "checking" || status === "dismissed" || !update) return null;

  return (
    <div className="notice">
      <div className="flex items-center gap-3">
        <span className="w-2 h-2 shrink-0 rounded-full bg-mjolnir-gold animate-pulse" />
        <span className="text-xs text-text-primary font-medium min-w-0 break-words">
          {rich("updates.launcher_update", "Launcher update {version}", {
            version: <strong className="text-mjolnir-gold">v{update.version}</strong>,
          })}
        </span>
        {status === "downloading" && totalBytes > 0 && (
          <span className="text-xs text-text-secondary">
            ({Math.round((downloadedBytes / totalBytes) * 100)}%)
          </span>
        )}
      </div>

      <div className="flex flex-wrap items-center gap-2 pl-5">
        {status === "available" && (
          <>
            <button
              onClick={() => void handleInstall().catch(console.error)}
              className="px-3 py-1 rounded bg-mjolnir-gold text-surface-primary text-xs font-bold hover:brightness-110 transition-all cursor-pointer"
            >
              {t("updates.now", "Update Now")}
            </button>
            {onOpenUpdates && (
              <button
                onClick={onOpenUpdates}
                className="px-2 py-1 rounded text-xs text-text-secondary hover:text-text-primary hover:bg-surface-hover transition-all cursor-pointer"
              >
                {t("updates.all_updates", "All updates")}
              </button>
            )}
            <button
              onClick={dismiss}
              className="px-2 py-1 rounded text-xs text-text-secondary hover:text-text-primary hover:bg-surface-hover transition-all cursor-pointer"
              title={t("updates.dismiss", "Dismiss")}
              aria-label={t("updates.dismiss", "Dismiss")}
            >
              ✕
            </button>
          </>
        )}
        {status === "downloading" && (
          <span className="text-xs text-mjolnir-gold font-semibold">{t("updates.download_active", "Downloading...")}</span>
        )}
        {status === "done" && (
          <span className="text-xs text-accent-green font-semibold">{t("updates.restarting", "Restarting launcher...")}</span>
        )}
        {status === "error" && (
          <button
            onClick={() => void handleInstall().catch(console.error)}
            className="text-xs text-red-400 font-semibold hover:text-red-300 cursor-pointer"
          >
            {t("updates.retry_update", "Retry Update")}
          </button>
        )}
      </div>
    </div>
  );
}
