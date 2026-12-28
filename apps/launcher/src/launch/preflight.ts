/**
 * What a launch checks first (src-tauri/src/preflight.rs, unsupported.rs):
 * the shapes the Rust side answers with, and how to fix each finding.
 *
 * Every Launch goes through this, and so does a join from a link that has to
 * start the game, and the update the game's own out-of-date prompt asks for
 * (`mjolnir://update`). docs/update_check.md describes the whole flow.
 */
import { getLocale, knownText, plural, t } from "../i18n";
import { multiplayerMessage, multiplayerNeeds } from "../components/MultiplayerNotice";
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
  kind: "pak" | "hub" | "ue4ss";
  name: string;
  files: string[];
  bytes: number;
}

export interface UpdateCheck {
  checked_at: number;
  items: Outdated[];
  unreachable: string[];
  unsupported: UnsupportedMod[];
  multiplayer_error?: string | null;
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

// Match only the status formats emitted by preflight.rs. Content labels,
// filenames, identifiers and unrecognized diagnostics are never translated.
function builtInName(key: string, label: string): string {
  switch (key) {
    case "launcher": return knownText(label, "launch.launcher", "MJOLNIR Launcher");
    case "core": return knownText(label, "launch.core", "MJOLNIR core (UE4SS)");
    case "code": return knownText(label, "launch.signed", "Code mods (the signed set)");
    case "unsupported": return knownText(label, "launch.unsupported_label", "Mods outside the multiplayer set");
    case "files:core": return knownText(label, "launch.core_files", "MJOLNIR core files");
    case "files:code": return knownText(label, "launch.code_files", "Code mod files");
    case "files:multiplayer": return knownText(label, "launch.requirements", "Multiplayer requirements");
    default: return label;
  }
}

export function itemName(item: Pick<Outdated | Problem, "kind" | "name">): string {
  if (item.kind === "launcher" || item.kind === "core") return builtInName(item.kind, item.name);
  if (item.kind === "multiplayer") return builtInName("files:multiplayer", item.name);
  return item.name;
}

export function unsupportedName(mod: UnsupportedMod): string {
  // Only scan_ue4ss reports a file *under* a known mod folder.
  const folder = mod.kind === "ue4ss" && mod.files[0]?.match(/\/ue4ss\/Mods\/([^/]+)\//)?.[1];
  if (folder && mod.name === `Extra scripts in ${folder}`) {
    return t("launch.extra_scripts", "Extra scripts in {folder}", { folder });
  }
  return mod.name;
}

export function checkLabel(step: CheckStep): string {
  return builtInName(step.key, step.label);
}

export function multiplayerDetail(detail: string): string {
  if (detail === "Restore UE4SS and the multiplayer mods for your installed maps.") {
    return t("launch.restore_mods", "Restore UE4SS and the multiplayer mods for your installed maps.");
  }
  if (detail === "Restore the multiplayer map list from your installed maps.") {
    return t("launch.restore_list", "Restore the multiplayer map list from your installed maps.");
  }
  return multiplayerNeeds(detail);
}

function fileDetail(detail: string): string {
  switch (detail) {
    case "nothing on record": return t("launch.no_record", "nothing on record");
    case "intact": return t("launch.intact", "intact");
    case "its files differ from the signed release":
      return t("launch.differ", "its files differ from the signed release");
  }
  const missing = detail.match(/^(\d+) of (\d+) files missing or changed \((.+)\)$/);
  if (missing) {
    return t("launch.missing_changed", "{bad} of {total} files missing or changed ({names})", {
      bad: missing[1], total: missing[2], names: missing[3],
    });
  }
  const code = detail.match(/^(\d+) (intact|changed)$/);
  if (code) {
    return code[2] === "intact"
      ? plural("launch.intact_count", Number(code[1]), "{count} intact", "{count} intact")
      : plural("launch.changed_count", Number(code[1]), "{count} changed", "{count} changed");
  }
  if (detail.startsWith("changed: ")) return t("launch.changed", "changed: {files}", { files: detail.slice(9) });
  if (!/^\d+ files?(?: (?:missing|changed))?(?:, \d+ (?:files? changed|changed and rechecked))?$/.test(detail)) return detail;
  return detail.split(", ").map((part) => {
    const count = part.match(/^(\d+) files?(?: (missing|changed))?$/);
    if (count) {
      const n = Number(count[1]);
      if (count[2] === "missing") return plural("launch.missing_files", n, "{count} file missing", "{count} files missing");
      if (count[2] === "changed") return plural("launch.changed_files", n, "{count} file changed", "{count} files changed");
      return plural("launch.files", n, "{count} file", "{count} files");
    }
    const read = part.match(/^(\d+) changed and rechecked$/);
    return read ? plural("launch.rechecked", Number(read[1]), "{count} changed and rechecked", "{count} changed and rechecked") : part;
  }).join(", ");
}

export function checkDetail(step: CheckStep): string | null {
  const { key, detail } = step;
  if (!detail) return detail;
  if (step.state === "fail") return verificationError(detail);
  if (key === "files:multiplayer") return multiplayerDetail(detail);
  if (step.group === "files") return fileDetail(detail);
  if (key === "core" && detail === "not installed") return t("launch.not_installed", "not installed");
  if (key === "code" && detail === "all current") return t("launch.current", "all current");
  if (key === "unsupported" && detail === "none") return t("launch.none", "none");
  const behind = key === "code" && detail.match(/^(\d+) behind$/);
  if (behind) return plural("launch.behind", Number(behind[1]), "{count} behind", "{count} behind");
  const found = key === "unsupported" && detail.match(/^(\d+) found$/);
  if (found) return plural("launch.found", Number(found[1]), "{count} found", "{count} found");
  if (key === "unsupported") return verificationError(detail);
  const again = key.startsWith("content:") && detail.match(/^v(.+) again: files missing$/);
  if (again) return t("launch.again", "v{version} again: files missing", { version: again[1] });
  return detail;
}

export function verificationError(message: string): string {
  if (message === "Could not check the game folder.") return t("launch.folder_failed", "Could not check the game folder.");
  if (message === "Cannot verify linked UE4SS mods.") return t("launch.linked", "Cannot verify linked UE4SS mods.");
  if (message.startsWith("Cannot check UE4SS mods: ")) {
    return t("launch.mods_failed", "Cannot check UE4SS mods: {reason}", { reason: message.slice("Cannot check UE4SS mods: ".length) });
  }
  if (message.startsWith("Cannot check game containers: ")) {
    return t("launch.containers_failed", "Cannot check game containers: {reason}", { reason: message.slice("Cannot check game containers: ".length) });
  }
  return multiplayerMessage(message);
}

export function unreachableLabel(service: string): string {
  const hub = service.match(/^the hub, for (\d+) mods?$/);
  if (hub) return plural("launch.hub_unreachable", Number(hub[1]), "the hub, for {count} mod", "the hub, for {count} mods");
  const split = service.indexOf(": ");
  if (split === -1) return service;
  const reason = service.slice(split + 2);
  switch (service.slice(0, split)) {
    case "launcher releases": return t("launch.launcher_unreachable", "launcher releases: {reason}", { reason });
    case "the release server": return t("launch.release_unreachable", "the release server: {reason}", { reason });
    case "the signed code-mod set": return t("launch.signed_unreachable", "the signed code-mod set: {reason}", { reason });
    default: return service;
  }
}

export function problemDetail(problem: Problem): string {
  return problem.kind === "multiplayer" ? multiplayerDetail(problem.detail) : fileDetail(problem.detail);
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

// Steps can outlive a language switch while files are still downloading.
function updateLabel(item: Outdated): string {
  return t("launch.update_version", "Update {name}{installed} → {latest}", {
    name: itemName(item), installed: item.installed ? ` ${item.installed}` : "", latest: item.latest,
  });
}

export function updateStep(o: Outdated): Step {
  const key = `update:${o.kind}:${o.id}`;
  return {
    key,
    get label() {
      return o.repair
        ? t("launch.repair_version", "Repair {name} (v{version})", { name: itemName(o), version: o.latest })
        : updateLabel(o);
    },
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
    get label() {
      return t("launch.restart", "{update}, then restart it", { update: updateLabel(o) });
    },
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
      get label() { return t("launch.repair_multiplayer", "Restore multiplayer requirements"); },
      run: () => invoke<void>("repair_multiplayer", { task: key }),
    };
  }
  return {
    key,
    get label() { return t("launch.reinstall", "Reinstall {name}", { name: itemName(p) }); },
    run: () => install(kind, p.id, p.release_id, key),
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
  launch: (setAside?: boolean) => Promise<void>;
  /** A join cannot continue with single-player additions active. */
  multiplayer?: boolean;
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
  if (bytes >= 1 << 30) return `${(bytes / (1 << 30)).toLocaleString(getLocale(), { minimumFractionDigits: 1, maximumFractionDigits: 1 })} GB`;
  if (bytes >= 1 << 20) return `${(bytes / (1 << 20)).toFixed(0)} MB`;
  return `${Math.max(1, Math.round(bytes / 1024))} KB`;
}
