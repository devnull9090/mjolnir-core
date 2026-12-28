/**
 * The game's crashes, as the Rust side finds them (src-tauri/src/crash.rs,
 * docs/crash_reports.md). The banner and the Settings list both read them
 * through `useCrashes`; anything that changes a crash tells every reader to
 * read again.
 */
import { getLocale, plural, t } from "../i18n";
import { useCallback, useEffect, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";

export interface Crash {
  id: string;
  /** Unix seconds. */
  crashed_at: number;
  /** "Crash", "Assert", "GPUCrash", "Ensure", ... */
  crash_type: string;
  error_message: string;
  build_version: string;
  seconds_since_start: number | null;
  /** "multiplayer", "campaign", or the film's own word. */
  mode: string | null;
  /** Scenario code, lower case. */
  map: string | null;
  map_name: string | null;
  role: string | null;
  fault: string;
  signature: string;
  dump_bytes: number;
  folder: string;
  log_saved: boolean;
  status: "new" | "old" | "dismissed" | "sent";
  report_id: string | null;
  /** The hub asked for the full dump and the player has not answered. */
  dump_requested: boolean;
  dump_sent: boolean;
}

export interface SendResult {
  report_id: string;
  dump_requested: boolean;
  dump_bytes: number;
}

const CHANGED = "mjolnir-crashes-changed";

function changed() {
  window.dispatchEvent(new Event(CHANGED));
}

export function useCrashes() {
  const [crashes, setCrashes] = useState<Crash[] | null>(null);
  const refresh = useCallback(
    () =>
      invoke<Crash[]>("crash_list").then(
        (list) => setCrashes(list),
        () => setCrashes([]),
      ),
    [],
  );
  useEffect(() => {
    void refresh();
    const onChange = () => void refresh();
    window.addEventListener(CHANGED, onChange);
    // The watcher found one while the launcher was open.
    const stop = listen("crash-detected", onChange);
    return () => {
      window.removeEventListener(CHANGED, onChange);
      void stop.then((unlisten) => unlisten());
    };
  }, [refresh]);
  return { crashes, refresh };
}

export async function sendCrash(id: string): Promise<SendResult> {
  try {
    return await invoke<SendResult>("crash_send", { id });
  } finally {
    changed();
  }
}

export async function sendCrashDump(id: string): Promise<void> {
  try {
    await invoke("crash_send_dump", { id });
  } finally {
    changed();
  }
}

export async function declineCrashDump(id: string): Promise<void> {
  await invoke("crash_decline_dump", { id });
  changed();
}

export async function dismissCrash(id: string): Promise<void> {
  await invoke("crash_dismiss", { id });
  changed();
}

const SIGNED_OUT = "signed_out:";

/** The Rust side's way of saying "sign in first". */
export function isSignedOut(error: unknown): boolean {
  return String(error).startsWith(SIGNED_OUT);
}

// crash.rs and devlogs.rs share the same auth and upload conventions.
// Leave technical details, server replies and unrecognized errors verbatim.
export function errorText(error: unknown): string {
  const source = String(error);
  const text = isSignedOut(source) ? source.slice(SIGNED_OUT.length).trim() : source;
  switch (text) {
    case "Sign in to the MJOLNIR hub to send crash reports.":
      return t("diagnostics.auth_crashes", "Sign in to the MJOLNIR hub to send crash reports.");
    case "Sign in to the MJOLNIR hub to send logs.":
      return t("diagnostics.auth_logs", "Sign in to the MJOLNIR hub to send logs.");
    case "Logs are already being sent.":
      return t("diagnostics.logs_busy", "Logs are already being sent.");
    case "No logs found. Is the game's folder set in Settings?":
      return t("diagnostics.logs_missing", "No logs found. Is the game's folder set in Settings?");
    case "This crash folder has no crash context":
      return t("diagnostics.no_context", "This crash folder has no crash context");
    case "The hub has not asked for this crash's dump":
      return t("diagnostics.not_requested", "The hub has not asked for this crash's dump");
  }

  const split = text.indexOf(": ");
  if (split !== -1) {
    const reason = text.slice(split + 2);
    switch (text.slice(0, split)) {
      case "Zipping the logs": return t("diagnostics.zip_error", "Zipping the logs: {reason}", { reason });
      case "Building the crash report": return t("diagnostics.build_error", "Building the crash report: {reason}", { reason });
      case "The dump": return t("diagnostics.dump_error", "The dump: {reason}", { reason });
      case "HTTP client error": return t("diagnostics.http_error", "HTTP client error: {reason}", { reason });
      case "Cannot reach the hub": return t("diagnostics.hub_error", "Cannot reach the hub: {reason}", { reason });
      case "The hub's answer": return t("diagnostics.response", "The hub's answer: {reason}", { reason });
    }
  }
  const refusal = text.match(/^The hub refused (the crash report|the crash report's files|the crash dump|the logs) (\(\d{3}[^)]*\)(?:: [\s\S]*)?)$/);
  if (refusal) {
    const detail = refusal[2];
    switch (refusal[1]) {
      case "the crash report": return t("diagnostics.refused_report", "The hub refused the crash report {detail}", { detail });
      case "the crash report's files": return t("diagnostics.refused_files", "The hub refused the crash report's files {detail}", { detail });
      case "the crash dump": return t("diagnostics.refused_dump", "The hub refused the crash dump {detail}", { detail });
      case "the logs": return t("diagnostics.refused_logs", "The hub refused the logs {detail}", { detail });
    }
  }
  const size = text.match(/^The (logs come to|dump is|report is) (\d+) bytes( zipped)?, more than the hub takes \((\d+)\)$/);
  if (size) {
    const args = { bytes: size[2], max: size[4] };
    switch (size[1]) {
      case "logs come to":
        return t("diagnostics.logs_limit", "The logs come to {bytes} bytes zipped, more than the hub takes ({max})", args);
      case "dump is":
        return t("diagnostics.dump_limit", "The dump is {bytes} bytes zipped, more than the hub takes ({max})", args);
      case "report is":
        return t("diagnostics.report_limit", "The report is {bytes} bytes, more than the hub takes ({max})", args);
    }
  }
  const upload = text.match(/^The hub asked for an upload (to|by) (".*")$/);
  if (upload) {
    return upload[1] === "to"
      ? t("diagnostics.endpoint", "The hub asked for an upload to {url}", { url: upload[2] })
      : t("diagnostics.method", "The hub asked for an upload by {method}", { method: upload[2] });
  }
  const missing = text.match(/^No crash (\S+) on record$/);
  if (missing) return t("diagnostics.no_crash", "No crash {id} on record", { id: missing[1] });
  const gone = text.match(/^The crash folder (\S+) is gone$/);
  if (gone) return t("diagnostics.no_folder", "The crash folder {id} is gone", { id: gone[1] });
  return text;
}

function duration(seconds: number): string {
  if (seconds < 90) return plural("diagnostics.seconds", seconds, "{count} second", "{count} seconds");
  const minutes = Math.round(seconds / 60);
  if (minutes < 90) return plural("diagnostics.minutes", minutes, "{count} minute", "{count} minutes");
  const hours = Math.round(minutes / 6) / 10;
  return t("diagnostics.hours", "{hours} hours", { hours: hours.toLocaleString(getLocale()) });
}

function where(c: Crash): string {
  const map = c.map_name ?? c.map?.toUpperCase();
  if (c.mode === "multiplayer") return map
    ? t("diagnostics.multi_map", "a multiplayer game on {map}", { map })
    : t("diagnostics.multi", "a multiplayer game");
  if (c.mode === "campaign") return map
    ? t("diagnostics.campaign_map", "the campaign on {map}", { map })
    : t("diagnostics.campaign", "the campaign");
  return map || t("diagnostics.game", "the game");
}

/** "3 minutes into a multiplayer game on BCK". */
export function crashPlace(c: Crash): string {
  const place = where(c);
  return c.seconds_since_start != null
    ? t("diagnostics.after", "{duration} into {place}", { duration: duration(c.seconds_since_start), place })
    : t("diagnostics.in", "in {place}", { place });
}

export function crashKind(c: Crash): string {
  switch (c.crash_type) {
    case "GPUCrash":
      return t("diagnostics.graphics", "Graphics crash");
    case "Assert":
      return t("diagnostics.assertion", "Assertion");
    case "Ensure":
      return t("diagnostics.warning", "Warning");
    case "Stall":
      return t("diagnostics.hang", "Hang");
    default:
      return t("diagnostics.crash", "Crash");
  }
}

export function formatBytes(n: number): string {
  if (n >= 1 << 30) return `${(n / (1 << 30)).toLocaleString(getLocale(), { minimumFractionDigits: 1, maximumFractionDigits: 1 })} GB`;
  if (n >= 1 << 20) return `${Math.round(n / (1 << 20))} MB`;
  return `${Math.max(1, Math.round(n / 1024))} KB`;
}

/** Zipped, the full dump is about a third of its size on disk. */
export function zippedDumpSize(c: Crash): string {
  return formatBytes(c.dump_bytes / 3);
}

export function formatWhen(unix: number): string {
  return new Date(unix * 1000).toLocaleString(getLocale(), {
    dateStyle: "medium",
    timeStyle: "short",
  });
}
