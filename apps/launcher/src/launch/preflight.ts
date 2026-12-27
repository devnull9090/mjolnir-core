/**
 * What a launch checks first (src-tauri/src/preflight.rs, unsupported.rs):
 * the shapes the Rust side answers with, and how to fix each finding.
 *
 * Every Launch goes through this, and so does a join from a link that has to
 * start the game, and the update the game's own out-of-date prompt asks for
 * (`mjolnir://update`). docs/update_check.md describes the whole flow.
 */
import { createContext, useContext } from "react";
import { invoke } from "@tauri-apps/api/core";

export interface Outdated {
  kind: "launcher" | "core" | "code" | "content";
  id: string;
  name: string;
  installed: string | null;
  latest: string;
  release_id: string | null;
  repair: boolean;
}

export interface UnsupportedMod {
  kind: "pak" | "ue4ss";
  name: string;
  files: string[];
  bytes: number;
}

export interface UpdateCheck {
  checked_at: number;
  items: Outdated[];
  unreachable: string[];
  unsupported: UnsupportedMod[];
}

/** One line of the live checklist (`preflight-progress`, preflight.rs `Step`). */
export interface CheckStep {
  group: "updates" | "files" | "mods";
  key: string;
  label: string;
  state: "pending" | "running" | "ok" | "warn" | "fail";
  detail: string | null;
  /** Set here, not by the backend: the row this one sits under. */
  parent?: string;
}

/**
 * Fold one reported step into the list: a known key is replaced where it
 * stands, a new one goes in after its parent's rows when it has one (the
 * signed set's mods under "Code mods") and at the end otherwise.
 */
export function foldStep(list: CheckStep[], step: CheckStep): CheckStep[] {
  const at = list.findIndex((s) => s.key === step.key);
  if (at >= 0) {
    const next = list.slice();
    next[at] = { ...step, parent: list[at].parent };
    return next;
  }
  const cut = step.key.lastIndexOf(":");
  const parent = cut > 0 ? step.key.slice(0, cut) : "";
  const parentAt = list.findIndex((s) => s.key === parent);
  if (parentAt < 0) return [...list, step];
  let end = parentAt + 1;
  while (end < list.length && list[end].parent === parent) end++;
  return [...list.slice(0, end), { ...step, parent }, ...list.slice(end)];
}

export interface Problem {
  kind: "core" | "code" | "content" | "multiplayer";
  id: string;
  name: string;
  detail: string;
  release_id: string | null;
}

export interface SetAsideResult {
  moved: number;
  failed: string[];
}

export interface EacStatus {
  eac_present: boolean;
  direct_launch: boolean;
  prepare_mods: boolean;
  ue4ss_paused: boolean;
  active_ue4ss_files: string[];
  active_mod_paks: string[];
  active_bytes: number;
  set_aside_count: number;
  set_aside_active: boolean;
  set_aside_dir: string | null;
  safe_for_online: boolean;
}

export interface EacSetAsideResult {
  moved: number;
  failed: string[];
  backup_dir: string | null;
}

export interface EacRestoreResult {
  restored: number;
  kept: string[];
  failed: string[];
}

/** One step of an apply run: an update, a repair, or moving mods aside. */
export interface Step {
  key: string;
  label: string;
  run: () => Promise<void>;
  /** The launcher's own update: the run ends with it, since it restarts. */
  restarts?: boolean;
}

/** Installs whatever `kind`/`id` names: the latest release, or for a hub mod
 *  the release given (the newest for an update, the installed one for a
 *  repair). The same commands the Updates screen applies with. */
function install(kind: Outdated["kind"], id: string, releaseId: string | null, task: string) {
  switch (kind) {
    case "launcher":
      // Only the updater plugin can install it: see `launcherStep`.
      return Promise.reject(new Error("The launcher updates through launcherStep."));
    case "core":
      return invoke<void>("install_modpack", { task });
    case "code":
      return invoke<void>("code_mods_install", { id, task });
    case "content":
      return invoke<void>("hub_install", { slug: id, releaseId, task }).then(() => undefined);
  }
}

export function updateStep(o: Outdated): Step {
  const key = `update:${o.kind}:${o.id}`;
  return {
    key,
    label: o.repair
      ? `Repair ${o.name} (v${o.latest})`
      : `Update ${o.name}${o.installed ? ` ${o.installed}` : ""} → ${o.latest}`,
    run: () => install(o.kind, o.id, o.release_id, key),
  };
}

/**
 * The launcher's own update. It is the whole run when there is one: it
 * restarts the launcher, and the new one checks again and installs the rest
 * with its own code. `resume_after_update_set` leaves it a note of what was
 * under way (`launch`: start the game after), read at startup (App.tsx).
 */
export function launcherStep(o: Outdated, installLauncher: () => Promise<void>, launch: boolean, replay?: ReplaySelection): Step {
  return {
    key: `update:${o.kind}:${o.id}`,
    label: `Update ${o.name}${o.installed ? ` ${o.installed}` : ""} → ${o.latest}, then restart it`,
    restarts: true,
    run: async () => {
      await invoke("resume_after_update_set", { launch, keys: [], replay });
      try {
        await installLauncher();
      } catch (e) {
        // Nothing restarts: the note must not start a run at the next start.
        await invoke("resume_after_update_take").catch(() => undefined);
        throw e;
      }
    },
  };
}

/**
 * What "Update" installs: the launcher alone when it is behind (the rest
 * waits for the new launcher), otherwise every update and repair.
 */
export function fixSteps(
  items: Outdated[],
  repairs: Problem[],
  installLauncher: () => Promise<void>,
  launch: boolean,
  replay?: ReplaySelection,
): Step[] {
  const launcher = items.find((o) => o.kind === "launcher");
  if (launcher) return [launcherStep(launcher, installLauncher, launch, replay)];
  return [...items.map(updateStep), ...repairs.map(repairStep)];
}

export function repairStep(p: Problem): Step {
  const key = `repair:${p.kind}:${p.id}`;
  const { kind } = p;
  if (kind === "multiplayer") {
    return {
      key,
      label: "Restore multiplayer requirements",
      run: () => invoke<void>("repair_multiplayer", { task: key }),
    };
  }
  return {
    key,
    label: `Reinstall ${p.name}`,
    run: () => install(kind, p.id, p.release_id, key),
  };
}

export function setAsideStep(mods: UnsupportedMod[]): Step {
  return {
    key: "set-aside",
    label: `Move ${mods.length} unsupported mod${mods.length === 1 ? "" : "s"} aside`,
    run: async () => {
      const r = await invoke<SetAsideResult>("unsupported_set_aside");
      if (r.failed.length > 0) {
        throw new Error(
          `${r.failed.length} file${r.failed.length === 1 ? "" : "s"} could not be moved (is the game running?): ${r.failed[0]}`,
        );
      }
    },
  };
}

/**
 * Problems an update already fixes: reinstalling a mod that is about to be
 * updated would download it twice.
 */
export function repairsNotCovered(problems: Problem[], items: Outdated[]): Problem[] {
  return problems.filter((p) => !items.some((o) => o.kind === p.kind && o.id === p.id));
}

export interface ReplaySelection {
  film_name: string;
  profile: string | null;
  revision: string;
}

export interface PreflightRequest {
  /** Preserve the exact film across a launcher update without storing a path. */
  replay?: ReplaySelection;
  /** Starts the game (or hands a join over); runs once the checks pass. */
  launch: () => Promise<void>;
  /**
   * The game asked for this (`mjolnir://update`): wait for it to close,
   * apply every update and repair without asking, and start it again.
   */
  update?: boolean;
}

export interface PreflightApi {
  /**
   * Run the checks, ask what to do when something is found, then launch.
   * Resolves `true` once `launch` ran, `false` when the player cancelled.
   * An error from `launch` itself rejects, for the caller to show.
   */
  run: (request: PreflightRequest) => Promise<boolean>;
}

export const PreflightContext = createContext<PreflightApi>({
  run: async (r) => {
    await r.launch();
    return true;
  },
});

export const usePreflight = () => useContext(PreflightContext);

export function formatSize(bytes: number): string {
  if (bytes >= 1 << 30) return `${(bytes / (1 << 30)).toFixed(1)} GB`;
  if (bytes >= 1 << 20) return `${(bytes / (1 << 20)).toFixed(0)} MB`;
  return `${Math.max(1, Math.round(bytes / 1024))} KB`;
}
