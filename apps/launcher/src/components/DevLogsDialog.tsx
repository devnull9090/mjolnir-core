import { formatBytes, plural, rich, t } from "../i18n";
import { useEffect, useRef, useState } from "react";
import { createPortal } from "react-dom";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { errorText, isSignedOut } from "../crash/crashes";
import { ActionButton, ErrorNote, Spinner, useHub } from "@mjolnir/hub-kit";

/**
 * "Send developer logs" (docs/log_reports.md, #499): zips the game's MJOLNIR
 * logs and sends them to the hub, where the admins are told and can download
 * them. Opened from the account menu, so the player is signed in.
 *
 * The dialog first shows what will go and says plainly what is in it; nothing
 * is read beyond listing the files until the player clicks Send. Rust does the
 * zipping and the upload (src-tauri/src/devlogs.rs) and reports progress on
 * the `dev-logs` event.
 */

interface LogFile {
  name: string;
  size: number;
  sent: number;
  modified: number;
}

interface Preview {
  files: LogFile[];
  size: number;
  sent: number;
  game_found: boolean;
}

interface Sent {
  report_id: string;
  files: number;
  raw_bytes: number;
  bundle_bytes: number;
}

interface Progress {
  stage: "zipping" | "uploading";
  done: number;
  total: number;
}

type Phase =
  | { kind: "loading" }
  | { kind: "review"; preview: Preview }
  | { kind: "sending"; preview: Preview }
  | { kind: "done"; sent: Sent }
  | { kind: "error"; message: string; preview: Preview | null };

/** The player's clock: the mods' logs are local time with no date or zone. */
function clock() {
  const now = new Date();
  const pad = (n: number) => String(n).padStart(2, "0");
  let zone = "";
  try {
    zone = Intl.DateTimeFormat().resolvedOptions().timeZone ?? "";
  } catch {
    // An unknown zone name is fine: the offset says enough.
  }
  const local =
    `${now.getFullYear()}-${pad(now.getMonth() + 1)}-${pad(now.getDate())} ` +
    `${pad(now.getHours())}:${pad(now.getMinutes())}:${pad(now.getSeconds())}`;
  return {
    // getTimezoneOffset is minutes WEST of UTC; the hub wants east positive.
    utc_offset_minutes: -now.getTimezoneOffset(),
    sent_local: zone ? `${local} ${zone}` : local,
  };
}

/**
 * A row's label, the full path on hover: `ue4ss/Mods/MJOLNIRLobby/native/fireteam.log`
 * → `MJOLNIRLobby · fireteam.log`, a kept crash log → `UE4SS.log · crash 7A2CB3C5`.
 */
function shortName(name: string): string {
  const file = name.slice(name.lastIndexOf("/") + 1);
  const crash = name.match(/^crash-reports\/UECC-[A-Za-z]+-([0-9A-Fa-f]{8})/);
  if (crash) return t("diagnostics.crash_file", "{file} · crash {id}", { file, id: crash[1] });
  const mod = name.match(/^ue4ss\/Mods\/([^/]+)\//);
  return mod ? `${mod[1]} · ${file}` : file;
}

function Bar({ label, done, total, active }: { label: string; done: number; total: number; active: boolean }) {
  const pct = total > 0 ? Math.min(100, Math.round((done / total) * 100)) : 0;
  return (
    <div className="space-y-1">
      <div className="flex flex-wrap justify-between gap-1 text-xs">
        <span className={active ? "text-text-primary" : "text-text-secondary"}>{label}</span>
        <span className="tabular-nums text-text-secondary">
          {total > 0 ? t("diagnostics.logs_progress", "{sent} of {total} · {percent}%", {
            sent: formatBytes(done), total: formatBytes(total), percent: pct,
          }) : active ? t("diagnostics.starting", "starting…") : ""}
        </span>
      </div>
      <div
        className="h-1.5 overflow-hidden rounded-full bg-surface-hover"
        role="progressbar"
        aria-label={label}
        aria-valuemin={0}
        aria-valuemax={100}
        aria-valuenow={pct}
      >
        <div className="h-full bg-mjolnir-gold transition-[width] duration-150" style={{ width: `${pct}%` }} />
      </div>
    </div>
  );
}

export default function DevLogsDialog({ onClose }: { onClose: () => void }) {
  const { user, signIn } = useHub();
  const pairingUser = useRef<typeof user>(null);
  const [phase, setPhase] = useState<Phase>({ kind: "loading" });
  const [note, setNote] = useState("");
  const [showFiles, setShowFiles] = useState(false);
  const [zipping, setZipping] = useState<Progress | null>(null);
  const [uploading, setUploading] = useState<Progress | null>(null);

  const load = () => {
    setPhase({ kind: "loading" });
    invoke<Preview>("dev_logs_preview")
      .then((preview) => setPhase({ kind: "review", preview }))
      .catch((e) => setPhase({ kind: "error", message: String(e), preview: null }));
  };

  useEffect(load, []);

  // A successful pairing refreshes the account, even for the same user.
  // Show the consent screen again with the draft intact. Never resend logs.
  useEffect(() => {
    if (user && pairingUser.current && user !== pairingUser.current) {
      pairingUser.current = null;
      load();
    }
  }, [user]);

  useEffect(() => {
    let unlisten: (() => void) | undefined;
    let live = true;
    void listen<Progress>("dev-logs", ({ payload }) => {
      if (payload.stage === "zipping") setZipping(payload);
      else setUploading(payload);
    }).then((fn) => {
      if (live) unlisten = fn;
      else fn();
    });
    return () => {
      live = false;
      unlisten?.();
    };
  }, []);

  const sending = phase.kind === "sending";

  // Escape closes, except while sending: the upload would carry on unseen.
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      // A nested pairing dialog handles Escape itself. Keep the log draft open.
      if (e.key === "Escape" && !sending && !document.querySelector("dialog[open]")) onClose();
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [sending, onClose]);

  const send = (preview: Preview) => {
    setZipping(null);
    setUploading(null);
    setPhase({ kind: "sending", preview });
    invoke<Sent>("dev_logs_send", { note: note.trim(), clock: clock() })
      .then((sent) => setPhase({ kind: "done", sent }))
      .catch((e) => setPhase({ kind: "error", message: String(e), preview }));
  };

  const body = () => {
    switch (phase.kind) {
      case "loading":
        return (
          <p className="flex items-center gap-2 text-sm text-text-secondary">
            <Spinner className="w-4 h-4" />
            {t("diagnostics.finding", "Finding your logs…")}
          </p>
        );

      case "review":
      case "sending": {
        const { preview } = phase;
        const empty = preview.files.length === 0;
        return (
          <>
            <p className="text-sm text-text-secondary">
              {t("diagnostics.logs_review", "Your game's MJOLNIR logs help the developers find out why a game dropped, crashed or misbehaved. They go to the hub under your account{username}, where only hub admins can read them. They are kept for 90 days.", {
                username: user ? ` (@${user.username})` : "",
              })}
            </p>
            <ul className="text-sm text-text-secondary list-disc pl-5 space-y-1">
              <li>{t("diagnostics.logs_events", "What your game's mods wrote: joins and disconnects, matches, map loads, hitches.")}</li>
              <li>
                {t("diagnostics.logs_ids", "Your Steam or Xbox ID and lobby IDs, and the names of players you played with, as the logs record them.")}
              </li>
              <li>{t("diagnostics.logs_redacted", "Your Windows user name is taken out of file paths before anything leaves this PC.")}</li>
            </ul>

            {empty ? (
              <ErrorNote>
                {preview.game_found
                  ? t("diagnostics.logs_play", "No MJOLNIR logs found yet. Play a match first, then send them.")
                  : t("diagnostics.logs_folder", "The game's folder was not found. Set it in Settings, then try again.")}
              </ErrorNote>
            ) : (
              <div className="rounded-lg border border-border-subtle">
                <button
                  onClick={() => setShowFiles((s) => !s)}
                  className="w-full flex items-center justify-between gap-3 text-left px-3 py-2 text-sm text-text-secondary hover:text-text-primary cursor-pointer"
                  aria-expanded={showFiles}
                >
                  <span>
                    {plural("diagnostics.logs_file_count", preview.files.length, "{count} file · {size}", "{count} files · {size}", { size: formatBytes(preview.sent) })}
                    {" "}<span className="text-text-secondary/70">{t("diagnostics.logs_zip", "(zips to about a tenth)")}</span>
                  </span>
                  <span aria-hidden className="text-xs">
                    {showFiles ? t("diagnostics.hide_files", "Hide") : t("diagnostics.show", "Show")}
                  </span>
                </button>
                {showFiles && (
                  <ul className="max-h-40 overflow-y-auto border-t border-border-subtle/60 px-3 py-2 space-y-0.5 text-xs">
                    {preview.files.map((f) => (
                      <li key={f.name} className="flex justify-between gap-3" title={f.name}>
                        <span className="truncate text-text-primary/90">{shortName(f.name)}</span>
                        <span className="tabular-nums text-text-secondary shrink-0">
                          {f.sent < f.size ? t("diagnostics.logs_tail", "last {sent} of {size}", { sent: formatBytes(f.sent), size: formatBytes(f.size) }) : formatBytes(f.size)}
                        </span>
                      </li>
                    ))}
                  </ul>
                )}
              </div>
            )}

            <label className="block space-y-1">
              <span className="text-xs text-text-secondary">{t("diagnostics.logs_note", "What happened, and roughly when? (optional)")}</span>
              <textarea
                value={note}
                onChange={(e) => setNote(e.target.value)}
                disabled={sending}
                maxLength={2000}
                rows={3}
                placeholder={t("diagnostics.logs_example", "Everyone dropped to a black screen at about 5:54 PM in Hang 'Em High.")}
                className="w-full resize-none rounded-lg border border-border-subtle bg-surface-card px-3 py-2 text-sm text-text-primary placeholder:text-text-secondary/60 focus:outline-none focus:border-mjolnir-gold/60 disabled:opacity-60"
              />
            </label>

            {sending && (
              <div className="space-y-3">
                <Bar label={t("diagnostics.zip", "Zipping")} done={zipping?.done ?? 0} total={zipping?.total ?? 0} active={!uploading} />
                <Bar label={t("diagnostics.upload", "Uploading")} done={uploading?.done ?? 0} total={uploading?.total ?? 0} active={!!uploading} />
              </div>
            )}

            <div className="flex flex-wrap justify-end gap-2 pt-1">
              <ActionButton tone="neutral" size="sm" onClick={onClose} disabled={sending}>
                {t("diagnostics.cancel", "Cancel")}
              </ActionButton>
              <ActionButton size="sm" onClick={() => send(preview)} disabled={sending || empty}>
                {sending ? (
                  <>
                    <Spinner className="w-3 h-3" />
                    {t("diagnostics.sending", "Sending…")}
                  </>
                ) : (
                  t("diagnostics.logs_send", "Send logs")
                )}
              </ActionButton>
            </div>
          </>
        );
      }

      case "done":
        return (
          <>
            <p className="text-sm text-text-primary">{t("diagnostics.logs_sent", "Sent. Thank you!")}</p>
            <p className="text-sm text-text-secondary">
              {plural("diagnostics.logs_summary", phase.sent.files, "{count} file, {size} zipped.", "{count} files, {size} zipped.", { size: formatBytes(phase.sent.bundle_bytes) })}{" "}
              {rich("diagnostics.logs_reference", "The developers can see them now. If someone asked you for these, you can tell them this reference: {reference}", {
                reference: <span className="font-mono text-text-primary select-all">{phase.sent.report_id.slice(0, 8)}</span>,
              })}
            </p>
            <div className="flex justify-end pt-1">
              <ActionButton size="sm" onClick={onClose}>
                {t("diagnostics.close", "Close")}
              </ActionButton>
            </div>
          </>
        );

      case "error": {
        const signedOut = isSignedOut(phase.message);
        const { preview } = phase;
        return (
          <>
            <ErrorNote>{errorText(phase.message)}</ErrorNote>
            <div className="flex flex-wrap justify-end gap-2 pt-1">
              <ActionButton tone="neutral" size="sm" onClick={onClose}>
                {t("diagnostics.close", "Close")}
              </ActionButton>
              {signedOut ? (
                <ActionButton size="sm" onClick={() => { pairingUser.current = user; signIn(); }}>
                  {t("diagnostics.sign_in", "Sign in to the Hub")}
                </ActionButton>
              ) : (
                <ActionButton size="sm" onClick={() => (preview ? send(preview) : load())}>
                  {t("diagnostics.retry", "Try again")}
                </ActionButton>
              )}
            </div>
          </>
        );
      }
    }
  };

  // Portalled to the body: the header's own layers must not clip or stack it.
  return createPortal(
    <div
      className="fixed inset-0 z-[100] bg-black/60 flex items-center justify-center p-6"
      role="dialog"
      aria-modal="true"
      aria-label={t("diagnostics.logs_title", "Send developer logs")}
      onPointerDown={(e) => {
        if (e.target === e.currentTarget && !sending) onClose();
      }}
    >
      <div className="launcher-view w-full max-w-lg max-h-full overflow-y-auto break-words rounded-xl border border-border-subtle bg-surface-secondary p-6 space-y-4">
        <h2 className="text-lg font-bold">{t("diagnostics.logs_title", "Send developer logs")}</h2>
        {body()}
      </div>
    </div>,
    document.body,
  );
}
