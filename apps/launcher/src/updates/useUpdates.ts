/**
 * Every update this launcher can perform, in one list.
 *
 * Combine release checks with the local multiplayer requirements. A missing
 * component can have no installed version at all.
 *
 * Each item carries how to apply itself. That keeps the manager dumb: it
 * selects, orders and reports, and never learns what a modpack is.
 */
import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { invoke } from "@tauri-apps/api/core";

import type { UpdateState } from "../components/UpdaterBanner";
import type { MultiplayerStatus } from "../components/MultiplayerNotice";
import type { UpdateInfo } from "../hub/library";

export type UpdateKind = "launcher" | "modpack" | "content" | "code" | "tool" | "multiplayer";

export interface UpdateItem {
  /** Stable across refreshes; the selection is keyed on it. */
  key: string;
  kind: UpdateKind;
  name: string;
  /** Null when the thing is installed but its version was never recorded. */
  from: string | null;
  to: string;
  /** Changelog or one-line summary, when the source has one. */
  detail: string | null;
  /**
   * Set when the only newer release is a pre-release. `newest_release` in
   * hub.rs prefers stable, so this means the mod has no stable release at
   * all — worth saying rather than quietly shipping someone a beta.
   */
  prerelease?: boolean;
  /**
   * The same version downloaded again, because files are missing from the
   * install (a map installed by a launcher that dropped its foliage).
   */
  repair?: boolean;
  /**
   * Restarts the launcher, so it is applied first and on its own; the new
   * launcher applies the rest of the selection (App.tsx, the resume note).
   */
  restarts?: boolean;
  apply: () => Promise<void>;
}

export type ItemStatus = "idle" | "running" | "done" | "failed";

export interface UpdateProgress {
  status: ItemStatus;
  error?: string;
}

export interface UpdatesState {
  multiplayer: MultiplayerStatus | null;
  items: UpdateItem[];
  loading: boolean;
  /** Sources that could not be checked, e.g. offline. Not an error state. */
  warnings: string[];
  progress: Record<string, UpdateProgress>;
  /** The keys of the current apply run, or the last one, in the order run. */
  run: string[];
  applying: boolean;
  refresh: () => Promise<void>;
  /**
   * Check again: every source, and the launcher's own update too, which
   * `refresh` leaves to the updater. A launcher release published after the
   * launcher started is found here, and one the player dismissed is listed
   * again (#501).
   */
  checkAgain: () => Promise<void>;
  apply: (keys: string[]) => Promise<void>;
}

interface CodeModRow {
  id: string;
  version: string;
  summary: string;
  installed_version: string | null;
  update_available: boolean;
}

interface CodeModsStatus {
  set_version: string;
  signature_verified: boolean;
  mods: CodeModRow[];
}

interface ToolStatus {
  id: string;
  name: string;
  installed_version: string | null;
  latest_version: string | null;
  update_available: boolean;
}

interface ModpackUpdate {
  installed_version: string | null;
  latest_version: string;
  latest_ue4ss_version: string;
  update_available: boolean;
  file_count: number;
}

export function useUpdates(
  updater: UpdateState,
  /**
   * Called with the items an apply run actually completed, before the refresh
   * that recomputes what is out of date. The "What's new" dialog uses it — it
   * needs the version each item came *from*, which stops being knowable the
   * moment the refresh records the new one.
   */
  onApplied?: (completed: UpdateItem[]) => void,
): UpdatesState {
  const [sourceItems, setSourceItems] = useState<UpdateItem[]>([]);
  const [multiplayer, setMultiplayer] = useState<MultiplayerStatus | null>(null);
  const [sourceWarnings, setSourceWarnings] = useState<string[]>([]);
  const [loading, setLoading] = useState(true);
  const [progress, setProgress] = useState<Record<string, UpdateProgress>>({});
  const [run, setRun] = useState<string[]>([]);
  const [applying, setApplying] = useState(false);

  // Only the newest sweep may publish: a slow one that started earlier must
  // not land on top of a fresher answer.
  const sweep = useRef(0);

  // The network sources. The launcher's own update is not one of them: the
  // updater checks it separately, and folding it in below keeps a change in
  // its status from running this whole sweep again.
  const refresh = useCallback(async () => {
    const id = ++sweep.current;
    setLoading(true);
    const found: UpdateItem[] = [];
    const failed: string[] = [];

    // Sources are independent: one unreachable service must not hide the
    // updates the others found.
    const [modpack, content, code, tools, local] = await Promise.allSettled([
      invoke<ModpackUpdate>("check_modpack_update"),
      invoke<UpdateInfo[]>("hub_check_updates"),
      invoke<CodeModsStatus>("code_mods_status"),
      invoke<ToolStatus[]>("get_tools"),
      invoke<MultiplayerStatus>("multiplayer_status").then((status) => {
        if (id === sweep.current) setMultiplayer(status);
        return status;
      }),
    ]);

    const status = local.status === "fulfilled" ? local.value : null;
    if (!status) {
      if (id === sweep.current) setMultiplayer(null);
      failed.push("multiplayer requirements");
    }

    // A restart from an older launcher can hand us just the "modpack"
    // key. When maps remain and the loader is gone, repair that install
    // in one step, before updates that depend on the loader.
    const restoreLoader = status?.kind === "repair" && status.loader_missing;
    if (modpack.status === "fulfilled") {
      const m = modpack.value;
      if (!restoreLoader && (m.update_available || status?.kind === "setup")) {
        found.push({
          key: "modpack",
          kind: "modpack",
          name: "MJOLNIR core",
          from: m.installed_version,
          to: m.latest_version,
          detail: `UE4SS ${m.latest_ue4ss_version} · ${m.file_count} files. This is the framework every other mod runs on.`,
          apply: () => invoke("install_modpack", { task: "modpack" }),
        });
      }
    } else {
      failed.push("the release server (core install)");
    }

    if (content.status === "fulfilled") {
      for (const u of content.value) {
        found.push({
          key: `content:${u.slug}`,
          kind: "content",
          name: u.name,
          from: u.installed_version,
          to: u.latest_version,
          detail: u.repair ?? u.changelog,
          prerelease: u.channel === "beta",
          repair: u.repair !== null,
          apply: () =>
            invoke("hub_install", {
              slug: u.slug,
              releaseId: u.latest_release_id,
              task: `content:${u.slug}`,
            }),
        });
      }
    } else {
      failed.push("the hub (content mods)");
    }

    if (code.status === "fulfilled") {
      const status = code.value;
      for (const m of status.mods) {
        if (!m.update_available) continue;
        found.push({
          key: `code:${m.id}`,
          kind: "code",
          name: m.id,
          from: m.installed_version,
          to: m.version,
          detail: status.signature_verified
            ? m.summary || null
            : "The signed set does not verify — this will refuse to install.",
          apply: () => invoke("code_mods_install", { id: m.id, task: `code:${m.id}` }),
        });
      }
    } else {
      failed.push("the signed code-mod set");
    }

    if (status?.kind === "repair") {
      const key = restoreLoader ? "modpack" : "multiplayer";
      const repair: UpdateItem = {
        key,
        kind: "multiplayer",
        name: "Multiplayer requirements",
        from: null,
        to: "",
        detail: status.detail,
        repair: true,
        apply: () => invoke("repair_multiplayer", { task: key }),
      };
      if (restoreLoader) found.unshift(repair);
      else found.push(repair);
    }
    // Only tools and the launcher can update outside the game folder.
    if (!status || status.kind === "setAside" || status.kind === "noGame") found.length = 0;
    if (status?.kind === "noGame") failed.push("the game folder (select it in Launcher settings)");

    if (tools.status === "fulfilled") {
      for (const t of tools.value) {
        if (!t.update_available || !t.latest_version) continue;
        found.push({
          key: `tool:${t.id}`,
          kind: "tool",
          name: t.name,
          from: t.installed_version,
          to: t.latest_version,
          detail: null,
          apply: () => invoke("install_tool", { id: t.id, task: `tool:${t.id}` }),
        });
      }
    } else {
      failed.push("tool releases");
    }

    if (id !== sweep.current) return;
    // If a completed item is offered again, its old success is no longer true.
    setProgress((previous) => {
      const next = { ...previous };
      for (const item of found) {
        if (next[item.key]?.status === "done") delete next[item.key];
      }
      return next;
    });
    setSourceItems(found);
    setSourceWarnings(failed);
    setLoading(false);
  }, []);

  useEffect(() => {
    void refresh();
  }, [refresh]);

  const launcherVersion = updater.status === "available" ? updater.version : null;

  const items = useMemo<UpdateItem[]>(
    () =>
      launcherVersion
        ? [
            ...sourceItems,
            {
              key: "launcher",
              kind: "launcher",
              name: "MJOLNIR Launcher",
              from: null,
              to: launcherVersion,
              detail: "Installs and restarts the launcher.",
              restarts: true,
              apply: updater.handleInstall,
            },
          ]
        : sourceItems,
    [sourceItems, launcherVersion, updater.handleInstall],
  );

  const warnings = useMemo(
    () =>
      !launcherVersion && updater.checkError
        ? [...sourceWarnings, "launcher releases"]
        : sourceWarnings,
    [sourceWarnings, launcherVersion, updater.checkError],
  );

  const apply = useCallback(
    async (keys: string[]) => {
      if (applying) return;
      setApplying(true);

      // Sequential on purpose: these write to the same game directory. The
      // one that restarts the launcher goes first and alone, so the rest is
      // installed by the newest launcher code: it is left a note of them.
      let queue = keys
        .map((k) => items.find((i) => i.key === k))
        .filter((i): i is UpdateItem => !!i);
      const launcher = queue.find((i) => i.restarts);
      if (launcher) {
        const rest = queue.filter((i) => i !== launcher).map((i) => i.key);
        if (rest.length > 0) {
          await invoke("resume_after_update_set", { launch: false, keys: rest }).catch(console.error);
        }
        queue = [launcher];
      }
      setRun(queue.map((i) => i.key));

      const completed: UpdateItem[] = [];
      for (const item of queue) {
        setProgress((p) => ({ ...p, [item.key]: { status: "running" } }));
        try {
          await item.apply();
          completed.push(item);
          setProgress((p) => ({ ...p, [item.key]: { status: "done" } }));
        } catch (e) {
          setProgress((p) => ({
            ...p,
            [item.key]: { status: "failed", error: String(e) },
          }));
        }
      }
      // Nothing restarted: the note must not start a run at the next start.
      if (launcher && !completed.includes(launcher)) {
        await invoke("resume_after_update_take").catch(() => undefined);
      }

      setApplying(false);
      if (completed.length > 0) onApplied?.(completed);
      await refresh();
    },
    [applying, items, refresh, onApplied],
  );

  // updater.recheck is memoised, so this changes identity only with refresh.
  const recheckLauncher = updater.recheck;
  const checkAgain = useCallback(async () => {
    await Promise.all([refresh(), recheckLauncher()]);
  }, [refresh, recheckLauncher]);

  return { items, multiplayer, loading, warnings, progress, run, applying, refresh, checkAgain, apply };
}

export const KIND_LABEL: Record<UpdateKind, string> = {
  launcher: "Launcher",
  modpack: "Core",
  multiplayer: "Multiplayer",
  content: "Content mod",
  code: "Script mod",
  tool: "Tool",
};
