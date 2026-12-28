/**
 * The launcher's own view of the hub: what is installed, what is out of
 * date, what still hashes to what it should, and what conflicts with what.
 *
 * All of it comes from Rust commands rather than the API, because all of it
 * is about this machine. The catalogue side (browsing, ratings, comments)
 * goes through the shared HubClient instead.
 */
import { t } from "../i18n";
import { verificationError } from "../launch/errors";
import { useCallback, useEffect, useState } from "react";
import { invoke } from "@tauri-apps/api/core";

export interface InstalledMod {
  slug: string;
  name: string;
  release_id: string;
  version: string;
  sha256: string;
  containers: string[];
  summary: string | null;
  author: string | null;
  category: string | null;
  installed_at: number | null;
  signature_verified: boolean;
  container_hashes: Record<string, string>;
  /** Author signing-key fingerprint this launcher verified at install. */
  signer_fingerprint?: string | null;
  /** Hub account id that published the installed release. */
  published_by?: string | null;
  /** Key changed / signature disappeared / key revoked — worth keeping
   *  in front of the user. */
  signature_notice?: string | null;
  /** The scenario codename when this is a map pack. */
  map_code?: string | null;
}

export interface ProfileEntry {
  slug: string;
  enabled: boolean;
}

export interface Profile {
  name: string;
  entries: ProfileEntry[];
}

export interface HubState {
  installed: InstalledMod[];
  profiles: Profile[];
  active: string;
}

export interface UpdateInfo {
  slug: string;
  name: string;
  installed_version: string;
  latest_version: string;
  latest_release_id: string;
  channel: string;
  changelog: string | null;
  /** Set when the update is the installed release again, to restore missing files. */
  repair: string | null;
}

export interface VerifiedMod {
  slug: string;
  ok: boolean;
  tampered: string[];
  missing: string[];
  signature_verified: boolean;
}

export interface ConflictPair {
  a: string;
  b: string;
  shared_chunks: number;
}

export interface Library {
  state: HubState | null;
  updates: UpdateInfo[];
  verified: Record<string, VerifiedMod>;
  conflicts: ConflictPair[];
  /** Key of whatever action is in flight, for per-row spinners. */
  busy: string | null;
  error: string | null;
  clearError: () => void;
  refresh: () => Promise<void>;
  checkUpdates: () => Promise<void>;
  /** Runs a state-changing command and folds the new state back in. */
  run: (key: string, command: string, args?: Record<string, unknown>) => Promise<boolean>;
}

// Keep command failures in their original form until render. The same
// profile error may stay visible while the display language changes.
function libraryError(message: string): string {
  switch (message) {
    case "Profile names are 1-40 characters":
      return t("mods.installed.profile_length", "Profile names are 1-40 characters");
    case "A profile with that name exists":
      return t("mods.installed.profile_exists", "A profile with that name exists");
    case "No such profile":
      return t("mods.installed.profile_missing", "No such profile");
    case "Cannot delete the last profile":
      return t("mods.installed.profile_last", "Cannot delete the last profile");
    case "Active profile missing":
      return t("mods.installed.profile_active_missing", "Active profile missing");
    case "Not in this profile":
      return t("mods.installed.profile_excluded", "Not in this profile");
    default:
      return verificationError(message);
  }
}

export function useHubLibrary(): Library {
  const [state, setState] = useState<HubState | null>(null);
  const [updates, setUpdates] = useState<UpdateInfo[]>([]);
  const [verified, setVerified] = useState<Record<string, VerifiedMod>>({});
  const [conflicts, setConflicts] = useState<ConflictPair[]>([]);
  const [busy, setBusy] = useState<string | null>(null);
  const [error, setError] = useState<string | { reason: string } | null>(null);

  const refresh = useCallback(async () => {
    try {
      setState(await invoke<HubState>("hub_state"));
      // A read that succeeds clears whatever the last one complained about;
      // a stale error next to correct data is its own kind of confusing.
      setError(null);
    } catch (e) {
      // Without this the view would render an empty library next to a
      // banner announcing updates for mods it claims not to have.
      setError({ reason: String(e) });
      return;
    }

    // Integrity is local and always available; conflicts need the hub, so a
    // machine that is offline keeps the rest of the view working.
    void invoke<VerifiedMod[]>("hub_verify_installed")
      .then((rows) => setVerified(Object.fromEntries(rows.map((r) => [r.slug, r]))))
      .catch(() => setVerified({}));
    void invoke<{ pairs: ConflictPair[] }>("hub_check_conflicts")
      .then((r) => setConflicts(r.pairs))
      .catch(() => setConflicts([]));
  }, []);

  const checkUpdates = useCallback(async () => {
    try {
      setUpdates(await invoke<UpdateInfo[]>("hub_check_updates"));
    } catch {
      setUpdates([]);
    }
  }, []);

  useEffect(() => {
    void refresh().then(checkUpdates);
  }, [refresh, checkUpdates]);

  const run = useCallback(
    async (key: string, command: string, args?: Record<string, unknown>) => {
      setBusy(key);
      setError(null);
      try {
        const next = await invoke<HubState>(command, args);
        // Every mutating hub command answers with the new state.
        if (next && typeof next === "object" && "installed" in next) setState(next);
        await refresh();
        await checkUpdates();
        return true;
      } catch (e) {
        setError(String(e));
        return false;
      } finally {
        setBusy(null);
      }
    },
    [refresh, checkUpdates],
  );

  return {
    state,
    updates,
    verified,
    conflicts,
    busy,
    error: error === null ? null : typeof error === "string"
      ? libraryError(error)
      : t("mods.read_error", "Cannot read the installed mods: {reason}", { reason: libraryError(error.reason) }),
    clearError: () => setError(null),
    refresh,
    checkUpdates,
    run,
  };
}

/**
 * True when `candidate` is strictly newer than `installed`, by the same rule
 * as `is_newer` in hub.rs: dotted numbers compared in order, and a
 * pre-release tag (`1.3.0-beta`) sorting below the plain version. The
 * Updates tab asks the Rust side; anything deciding "update" in the UI has to
 * give the same answer or the two screens disagree.
 */
export function isNewerVersion(candidate: string, installed: string): boolean {
  const key = (v: string) => {
    const dash = v.indexOf("-");
    const core = dash < 0 ? v : v.slice(0, dash);
    const tag = dash < 0 ? "" : v.slice(dash + 1);
    return { parts: core.split(".").map((p) => (/^\d+$/.test(p) ? Number(p) : 0)), tag };
  };
  const a = key(candidate);
  const b = key(installed);
  // Vec<u64> ordering: element by element, then the shorter one is smaller.
  for (let i = 0; i < Math.min(a.parts.length, b.parts.length); i++) {
    if (a.parts[i] !== b.parts[i]) return a.parts[i] > b.parts[i];
  }
  if (a.parts.length !== b.parts.length) return a.parts.length > b.parts.length;
  // No tag is a release, which outranks any pre-release of the same numbers.
  if (!a.tag !== !b.tag) return !a.tag;
  return a.tag > b.tag;
}

// Localize the launcher's gaps_note from hub.rs. File names, versions,
// and any unrecognized messages stay exactly as supplied by the backend.
export function mapRepairNotice(source: string): string {
  const note = /^This install is missing (.+), so the map plays without its grass or decals\. Downloading v(.+) again puts them back\.$/.exec(source);
  if (!note) return source;
  const rest = /^(.+) and (\d+) more$/.exec(note[1]);
  const files = rest
    ? t("mods.map.more_files", "{files} and {count} more", { files: rest[1], count: rest[2] })
    : note[1];
  return t("mods.map.repair", "This install is missing {files}, so the map plays without its grass or decals. Downloading v{version} again puts them back.", { files, version: note[2] });
}

/** Conflicts touching one mod, resolved from release ids to slugs. */
export function conflictsFor(
  slug: string,
  state: HubState | null,
  conflicts: ConflictPair[],
): { other: string; chunks: number }[] {
  if (!state) return [];
  const toSlug = new Map(state.installed.map((m) => [m.release_id, m.slug]));
  return conflicts
    .filter((p) => toSlug.get(p.a) === slug || toSlug.get(p.b) === slug)
    .map((p) => ({
      other: (toSlug.get(p.a) === slug ? toSlug.get(p.b) : toSlug.get(p.a)) ?? t("mods.another_mod", "another mod"),
      chunks: p.shared_chunks,
    }));
}
