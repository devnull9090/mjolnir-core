/**
 * The checks every launch runs first, as a dialog over the launcher.
 *
 *   checking → (nothing found) → launch
 *            → review: updates, damaged installs, unsupported mods
 *                → Update and launch / Cancel
 *            → applying, one step at a time → rechecking the files → launch
 *              (or the failures, with Try again)
 *
 * Nothing out of date or damaged is launched: multiplayer needs everyone on
 * the same versions. A launcher update goes first and alone, and restarts
 * the launcher; the new one picks the run up again (`launcherStep`), so
 * the rest is installed by the newest launcher code.
 *
 * Checking shows every item as it is looked at (Checklist.tsx), and applying
 * shows each download's bytes, so a long map list never reads as one spinner.
 *
 * Offline is not a reason to stay home: a source that cannot be reached is
 * said, and Launch still works. The game's own out-of-date prompt starts the
 * same run in update mode (`mjolnir://update`), which first waits for the
 * game to close, since an update cannot replace files the game holds open.
 */
import { plural, t } from "../i18n";
import AffectedFiles from "../components/AffectedFiles";
import { useCallback, useEffect, useMemo, useRef, useState, type ReactNode } from "react";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { ActionButton, ErrorNote, Spinner } from "@mjolnir/hub-kit";

import { formatBytes, useTransfers, type TaskTransfer } from "../updates/useTransfers";
import Checklist, { ProgressBar, StateIcon } from "./Checklist";
import {
  PreflightContext,
  fixSteps,
  foldStep,
  formatSize,
  itemName,
  problemDetail,
  unreachableLabel,
  unsupportedName,
  verificationError,
  type CheckStep,
  type EacSetAsideResult,
  type EacStatus,
  repairsNotCovered,
  type PreflightRequest,
  type Problem,
  type Step,
  type UpdateCheck,
} from "./preflight";

type StepStatus = "pending" | "running" | "done" | "failed";

type Phase =
  | { kind: "waiting-game" }
  | { kind: "paused" }
  | { kind: "eac-blocked"; status: EacStatus; busy: boolean; error: (() => string) | null }
  | { kind: "checking" }
  | { kind: "review"; check: UpdateCheck; problems: Problem[] }
  | { kind: "applying"; steps: Step[]; status: Record<string, StepStatus>; errors: Record<string, string> }
  /** After an apply run installed something: its files checked again. */
  | { kind: "rechecking" }
  /** The launcher's update ran; the installer restarts it. */
  | { kind: "restarting" }
  | { kind: "recheck-failed"; problems: Problem[] }
  | { kind: "launching" }
  | { kind: "error"; message: () => string };

interface Pending {
  request: PreflightRequest;
  resolve: (launched: boolean) => void;
  reject: (e: unknown) => void;
}

const sleep = (ms: number) => new Promise((r) => setTimeout(r, ms));

export function PreflightProvider({
  children,
  onApplied,
  installLauncher,
}: {
  children: ReactNode;
  /** After an apply run installed something: refresh what the screens show. */
  onApplied: () => void;
  /** The updater plugin's install of the launcher (UpdaterBanner.tsx). */
  installLauncher: () => Promise<void>;
}) {
  const [phase, setPhase] = useState<Phase | null>(null);
  const [setAside, setSetAside] = useState(true);
  const pending = useRef<Pending | null>(null);
  // Read through a ref: the parent passes a fresh callback every render, and
  // `run` should stay the same function for its callers' effects.
  const appliedRef = useRef(onApplied);
  appliedRef.current = onApplied;
  const installLauncherRef = useRef(installLauncher);
  installLauncherRef.current = installLauncher;
  const installLauncherNow = useCallback(() => installLauncherRef.current(), []);
  // Bumped by Cancel, so a run still awaiting a check stops where it is.
  const generation = useRef(0);
  // The live checklist, cleared at the start of each pass.
  const [checks, setChecks] = useState<CheckStep[]>([]);
  useEffect(() => {
    const stop = listen<CheckStep>("preflight-progress", (e) => setChecks((list) => foldStep(list, e.payload)));
    return () => {
      void stop.then((unlisten) => unlisten());
    };
  }, []);
  const transfers = useTransfers(phase?.kind === "applying");

  const finish = useCallback((launched: boolean) => {
    pending.current?.resolve(launched);
    pending.current = null;
    setPhase(null);
  }, []);

  const launch = useCallback(async (move = false) => {
    const p = pending.current;
    if (!p) return;
    setPhase({ kind: "launching" });
    pending.current = null;
    try {
      await p.request.launch(move || undefined);
      p.resolve(true);
      setPhase(null);
    } catch (e) {
      // The caller shows its own error (a join's "not ready"); the dialog
      // says it too in case the caller is the Launch button.
      p.reject(e);
      setPhase({ kind: "error", message: () => verificationError(String(e)) });
    }
  }, []);

  const apply = useCallback(
    async (steps: Step[], move = false) => {
      if (steps.length === 0) return launch(move);
      const status: Record<string, StepStatus> = Object.fromEntries(steps.map((s) => [s.key, "pending"]));
      const errors: Record<string, string> = {};
      const show = () => setPhase({ kind: "applying", steps, status: { ...status }, errors: { ...errors } });
      show();
      let installed = false;
      // One at a time: they write to the same game folder.
      for (const step of steps) {
        status[step.key] = "running";
        show();
        try {
          await step.run();
          status[step.key] = "done";
          if (step.restarts) {
            // The installer closes this launcher; on Windows it never gets
            // further. Anywhere it does, the next start picks the run up.
            return setPhase({ kind: "restarting" });
          }
          installed = true;
        } catch (e) {
          status[step.key] = "failed";
          errors[step.key] = String(e);
        }
        show();
      }
      if (installed) appliedRef.current();
      if (Object.keys(errors).length > 0) return;
      if (installed) {
        // What was just installed is checked like everything else before
        // the game gets it.
        setChecks([]);
        setPhase({ kind: "rechecking" });
        try {
          const left = await invoke<Problem[]>("preflight_verify");
          if (left.length > 0) return setPhase({ kind: "recheck-failed", problems: left });
        } catch (e) {
          return setPhase({ kind: "error", message: () => t("launch.repair_failed", "Could not verify the repair. {reason}", { reason: verificationError(String(e)) }) });
        }
      }
      return launch(move);
    },
    [launch],
  );

  const start = useCallback(
    async (request: PreflightRequest, keepPaused = false) => {
      const gen = ++generation.current;
      const live = () => gen === generation.current;
      setSetAside(true);
      if (request.update) {
        setPhase({ kind: "waiting-game" });
        while (live() && (await invoke<boolean>("game_is_running").catch(() => false))) {
          await sleep(2000);
        }
      } else if (await invoke<boolean>("game_is_running").catch(() => false)) {
        // Already running: Launch only brings it forward, and nothing
        // could be updated or moved under it anyway.
        return launch();
      }
      if (!live()) return;
      // Rust resolves the installed build, saved preference and set-aside
      // state together. Don't restore mods if that check failed.
      let eacStatus: EacStatus;
      try {
        eacStatus = await invoke<EacStatus>("get_eac_status");
      } catch (e) {
        if (live()) setPhase({ kind: "error", message: () => verificationError(String(e)) });
        return;
      }
      if (!live()) return;
      if (!eacStatus.prepare_mods) {
        if (!eacStatus.direct_launch && !eacStatus.safe_for_online) {
          setPhase({ kind: "eac-blocked", status: eacStatus, busy: false, error: null });
          return;
        }
        // Mods are already outside the install folder: skip unsupported_restore,
        // preflight_check, and preflight_verify so online launches never put mod
        // files back into the EAC-protected game directory.
        return launch();
      }
      if (eacStatus.ue4ss_paused && !keepPaused) {
        setPhase({ kind: "paused" });
        return;
      }
      setChecks([]);
      setPhase({ kind: "checking" });
      // Mods a previous session moved aside come back first, so the check
      // sees them and nothing moves them back under the game about to start.
      await invoke("unsupported_restore").catch(() => undefined);
      const [check, problems] = await Promise.all([
        invoke<UpdateCheck>("preflight_check").catch(
          (e): UpdateCheck => ({ checked_at: 0, items: [], unreachable: [String(e)], unsupported: [], multiplayer_error: "Could not check the game folder." }),
        ),
        invoke<Problem[]>("preflight_verify").catch((e) => {
          if (live()) setPhase({ kind: "error", message: () => t("launch.check_failed", "Could not check the game files. {reason}", { reason: verificationError(String(e)) }) });
          return null;
        }),
      ]);
      if (!live() || problems === null) return;
      // Local playback needs its own helper. It never requests an online join.
      if (request.replay) {
        check.unsupported = [];
        check.multiplayer_error = null;
      }
      const repairs = repairsNotCovered(problems, check.items);
      const found = check.items.length + repairs.length + check.unsupported.length;
      if (found === 0 && !check.multiplayer_error) return launch();
      if (request.multiplayer && check.multiplayer_error && found === 0) {
        const reason = check.multiplayer_error;
        setPhase({ kind: "error", message: () => verificationError(reason) });
        return;
      }
      // The player already said "update" in game; only mods of theirs to
      // move need asking about.
      if (request.update && check.unsupported.length === 0 && !check.multiplayer_error) {
        return apply(fixSteps(check.items, repairs, installLauncherNow, true));
      }
      setPhase({ kind: "review", check, problems: repairs });
    },
    [launch, apply, installLauncherNow],
  );

  const run = useCallback(
    (request: PreflightRequest) =>
      new Promise<boolean>((resolve, reject) => {
        // A second request (a click while one runs) replaces the first,
        // which counts as cancelled.
        pending.current?.resolve(false);
        pending.current = { request, resolve, reject };
        void start(request);
      }),
    [start],
  );

  const api = useMemo(() => ({ run }), [run]);

  const cancel = () => {
    generation.current++;
    finish(false);
  };

  // After a failed step: the whole check again, since what is out of date
  // may have changed under it.
  const retry = () => {
    const p = pending.current;
    if (p) void start(p.request);
  };

  const continuePaused = async (enable: boolean) => {
    const p = pending.current;
    if (phase?.kind !== "paused" || !p) return;
    if (enable) {
      setPhase({ kind: "checking" });
      try {
        await invoke("set_modpack_enabled", { enabled: true });
        appliedRef.current();
      } catch (e) {
        if (pending.current === p) setPhase({ kind: "error", message: () => verificationError(String(e)) });
        return;
      }
    }
    // Both choices still run normal preflight against the selected game.
    if (pending.current === p) void start(p.request, !enable);
  };

  const handleEacSetAside = async () => {
    if (phase?.kind !== "eac-blocked" || phase.busy) return;
    setPhase({ ...phase, busy: true, error: null });
    try {
      const res = await invoke<EacSetAsideResult>("eac_set_aside_all_mods");
      appliedRef.current();
      const next = await invoke<EacStatus>("get_eac_status");
      if (res.failed.length > 0 || !next.safe_for_online) {
        const msg = () =>
          res.failed.length > 0
            ? t("launch.could_not_move", "Could not move all mod files: {files}", { files: res.failed.join("; ") })
            : t("launch.remaining", "Some mod files remain in the game folder. Close any open tools or game windows and try again.");
        setPhase({ kind: "eac-blocked", status: next, busy: false, error: msg });
        return;
      }
      await launch();
    } catch (e) {
      setPhase((prev) =>
        prev?.kind === "eac-blocked" ? { ...prev, busy: false, error: () => verificationError(String(e)) } : prev,
      );
    }
  };

  // Escape closes the dialog when nothing is being written.
  useEffect(() => {
    if (
      !phase ||
      phase.kind === "applying" ||
      phase.kind === "launching" ||
      (phase.kind === "eac-blocked" && phase.busy)
    )
      return;
    const onKey = (e: KeyboardEvent) => {
      if (e.key === "Escape") cancel();
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  });

  return (
    <PreflightContext.Provider value={api}>
      {children}
      {phase && (
        // Above the What's new dialog (z-[100]), which a launcher started
        // by the game's update link opens at the same moment: the player is
        // waiting on this one.
        <div
          className="fixed inset-0 z-[110] bg-black/60 flex items-center justify-center p-6"
          role="dialog"
          aria-modal="true"
          aria-label={t("launch.before", "Before you play")}
        >
          <div className="w-full max-w-lg max-h-full overflow-y-auto break-words rounded-xl border border-border-subtle bg-surface-secondary p-6 space-y-4">
            <Body
              phase={phase}
              checks={checks}
              transfers={transfers.tasks}
              joining={!!pending.current?.request.multiplayer}
              setAside={setAside}
              onSetAside={setSetAside}
              onCancel={cancel}
              onLaunch={(update) => {
                if (phase.kind !== "review") return;
                const { check, problems } = phase;
                const fixes = update ? fixSteps(check.items, problems, installLauncherNow, true, pending.current?.request.replay) : [];
                // The native launch moves files after repairing the profile. A
                // launcher restart runs the check and asks for consent again.
                void apply(fixes, setAside && check.unsupported.length > 0);
              }}
              onRetry={retry}
              onContinuePaused={(enable) => void continuePaused(enable)}
              onEacSetAside={() => void handleEacSetAside()}
            />
          </div>
        </div>
      )}
    </PreflightContext.Provider>
  );
}

function Body({
  phase,
  checks,
  transfers,
  joining,
  setAside,
  onSetAside,
  onCancel,
  onLaunch,
  onRetry,
  onEacSetAside,
  onContinuePaused,
}: {
  phase: Phase;
  checks: CheckStep[];
  transfers: Record<string, TaskTransfer>;
  joining: boolean;
  setAside: boolean;
  onSetAside: (v: boolean) => void;
  onCancel: () => void;
  onLaunch: (update: boolean) => void;
  onRetry: () => void;
  onEacSetAside: () => void;
  onContinuePaused: (enable: boolean) => void;
}) {
  switch (phase.kind) {
    case "paused":
      return (
        <>
          <h2 className="text-lg font-bold">{t("launch.paused", "UE4SS is paused")}</h2>
          <p className="text-sm text-text-secondary">
            {t("launch.paused_text", "Multiplayer, the HUD and other script mods need UE4SS. Content mods can still load while it is paused.")}
          </p>
          <div className="flex flex-wrap gap-2">
            <ActionButton onClick={() => onContinuePaused(true)}>{t("launch.enable_continue", "Enable UE4SS and continue")}</ActionButton>
            <ActionButton tone="neutral" onClick={() => onContinuePaused(false)}>{t("launch.without_scripts", "Continue without scripts")}</ActionButton>
            <ActionButton tone="neutral" onClick={onCancel}>{t("launch.cancel", "Cancel")}</ActionButton>
          </div>
        </>
      );
    case "eac-blocked": {
      return (
        <>
          <div>
            <h2 className="text-lg font-bold text-amber-400">{t("launch.eac", "Easy Anti-Cheat Safety")}</h2>
            <p className="text-sm text-text-secondary mt-1">
              {t("launch.eac_warning", "CU5 added Easy Anti-Cheat for Steam and Game Pass launches. Launching with mods in the game folder risks an integrity violation.")}
            </p>
          </div>
          <AffectedFiles status={phase.status} />
          <p className="text-xs text-text-secondary">
            {t("launch.mods_note", "To play with mods, cancel and launch again. The launcher then starts the game with Easy Anti-Cheat off.")}
          </p>
          {phase.error && <ErrorNote>{phase.error()}</ErrorNote>}
          <div className="flex flex-wrap gap-2 pt-1">
            <ActionButton tone="gold" disabled={phase.busy} onClick={onEacSetAside}>
              {phase.busy ? t("launch.setting_aside", "Setting Aside…") : t("launch.set_aside", "Set Aside Mods for Protected Play")}
            </ActionButton>
            <ActionButton tone="neutral" disabled={phase.busy} onClick={onCancel}>
              {t("launch.cancel", "Cancel")}
            </ActionButton>
          </div>
        </>
      );
    }
    case "waiting-game":
      return (
        <>
          <h2 className="text-lg font-bold">{t("launch.updating_mjolnir", "Updating MJOLNIR")}</h2>
          <p className="flex items-center gap-2 text-sm text-text-secondary">
            <Spinner className="w-4 h-4" />
            {t("launch.wait", "Waiting for the game to close. Updates start as soon as it has, and the game starts again after them.")}
          </p>
          <ActionButton tone="neutral" size="sm" onClick={onCancel}>
            {t("launch.cancel", "Cancel")}
          </ActionButton>
        </>
      );
    case "checking":
      return (
        <>
          <h2 className="text-lg font-bold">{t("launch.preparing", "Getting ready")}</h2>
          <Checklist steps={checks} />
          <ActionButton tone="neutral" size="sm" onClick={onCancel}>
            {t("launch.cancel", "Cancel")}
          </ActionButton>
        </>
      );
    case "restarting":
      return (
        <>
          <h2 className="text-lg font-bold">{t("launch.restarting", "Restarting the launcher")}</h2>
          <p className="flex items-center gap-2 text-sm text-text-secondary">
            <Spinner className="w-4 h-4" />
            {t("launch.restart_note", "The new launcher opens in a moment and finishes the remaining updates before the game starts.")}
          </p>
        </>
      );
    case "rechecking":
      return (
        <>
          <h2 className="text-lg font-bold">{t("launch.rechecking", "Checking what was installed")}</h2>
          <Checklist steps={checks} />
        </>
      );
    case "recheck-failed":
      return (
        <>
          <h2 className="text-lg font-bold">{t("launch.still_differ", "Some files still differ")}</h2>
          <Checklist steps={checks} />
          <p className="text-sm text-text-secondary">
            {phase.problems.map((p) => `${itemName(p)}: ${problemDetail(p)}`).join("; ")}
          </p>
          <div className="flex flex-wrap gap-2">
            <ActionButton onClick={onRetry}>{t("launch.retry", "Try again")}</ActionButton>
            <ActionButton tone="neutral" onClick={onCancel}>
              {t("launch.close", "Close")}
            </ActionButton>
          </div>
        </>
      );
    case "launching":
      return (
        <p className="flex items-center gap-2 text-sm text-text-secondary">
          <Spinner className="w-4 h-4" /> {t("launch.steam", "Starting the game… If Steam opens, finish signing in.")}
        </p>
      );
    case "error":
      return (
        <>
          <h2 className="text-lg font-bold">{t("launch.failed", "The game did not start")}</h2>
          <ErrorNote>{phase.message()}</ErrorNote>
          <ActionButton tone="neutral" size="sm" onClick={onCancel}>
            {t("launch.close", "Close")}
          </ActionButton>
        </>
      );
    case "applying": {
      const failed = phase.steps.filter((s) => phase.status[s.key] === "failed");
      const finishedSteps = phase.steps.filter(
        (s) => phase.status[s.key] === "done" || phase.status[s.key] === "failed",
      ).length;
      const done = finishedSteps === phase.steps.length;
      return (
        <>
          <h2 className="text-lg font-bold">{done ? t("launch.steps_failed", "Some steps failed") : t("launch.updating", "Updating")}</h2>
          <div className="space-y-1">
            <ProgressBar fraction={finishedSteps / phase.steps.length} />
            <p className="text-xs text-text-secondary">
              {t("launch.done", "{done} of {total} done", { done: finishedSteps, total: phase.steps.length })}
            </p>
          </div>
          <ul className="space-y-1.5 text-sm max-h-72 overflow-y-auto pr-1">
            {phase.steps.map((s) => {
              const transfer = transfers[s.key];
              const running = phase.status[s.key] === "running";
              return (
                <li key={s.key} className="flex items-start gap-2">
                  <span className="w-4 shrink-0 pt-0.5 text-center">
                    <StateIcon state={phase.status[s.key]} />
                  </span>
                  <span className="flex-1 min-w-0">
                    {s.label}
                    {running && transfer && transfer.received > 0 && (
                      <span className="block space-y-0.5 pt-1">
                        {transfer.total ? <ProgressBar fraction={transfer.received / transfer.total} /> : null}
                        <span className="block text-xs text-text-secondary">
                          {transfer.total
                            ? t("launch.bytes", "{received} of {total}", {
                                received: formatBytes(transfer.received), total: formatBytes(transfer.total),
                              })
                            : formatBytes(transfer.received)}
                          {transfer.written > 0 && <> · {t("launch.written", "{size} written", { size: formatBytes(transfer.written) })}</>}
                        </span>
                      </span>
                    )}
                    {phase.errors[s.key] && (
                      <span className="block text-xs text-red-400/90 break-words">{verificationError(phase.errors[s.key])}</span>
                    )}
                  </span>
                </li>
              );
            })}
          </ul>
          {done && failed.length > 0 && (
            <div className="flex flex-wrap gap-2">
              <ActionButton onClick={onRetry}>{t("launch.retry", "Try again")}</ActionButton>
              <ActionButton tone="neutral" onClick={onCancel}>
                {t("launch.close", "Close")}
              </ActionButton>
            </div>
          )}
        </>
      );
    }
    case "review": {
      const { check, problems } = phase;
      const multiplayer = problems.find((p) => p.kind === "multiplayer");
      const damaged = problems.filter((p) => p.kind !== "multiplayer");
      const fixes = check.items.length + problems.length;
      const solo = !joining && (!!check.multiplayer_error || (!setAside && check.unsupported.length > 0));
      const launcherFirst = check.items.some((o) => o.kind === "launcher");
      return (
        <>
          <div>
            <h2 className="text-lg font-bold">{t("launch.before", "Before you play")}</h2>
            <p className="text-sm text-text-secondary mt-1">
              {t("launch.versions", "Multiplayer games need everyone on the same MJOLNIR versions and the same game files.")}
            </p>
          </div>

          {check.items.length > 0 && (
            <section>
              <h3 className="text-sm font-semibold mb-1">
                {plural("launch.update_count", check.items.length, "{count} update", "{count} updates")}
              </h3>
              <ul className="text-sm text-text-secondary space-y-0.5">
                {check.items.map((o) => (
                  <li key={`${o.kind}:${o.id}`}>
                    {itemName(o)}{" "}
                    <span className="font-mono text-xs">
                      {o.repair ? t("launch.missing_version", "v{version} again (files missing)", { version: o.latest }) : `${o.installed ?? "?"} → ${o.latest}`}
                    </span>
                  </li>
                ))}
              </ul>
            </section>
          )}

          {multiplayer && (
            <section className="rounded-lg border border-amber-500/30 bg-amber-500/5 px-4 py-3">
              <h3 className="text-sm font-semibold text-amber-400">{t("launch.repair_required", "Multiplayer needs a repair")}</h3>
              <p className="mt-1 text-sm text-text-secondary">{problemDetail(multiplayer)}</p>
              <p className="mt-2 text-xs text-text-secondary">{t("launch.requirements_ready", "Halo will start once these requirements are ready.")}</p>
            </section>
          )}

          {damaged.length > 0 && (
            <section>
              <h3 className="text-sm font-semibold mb-1">{t("launch.damaged", "Damaged installs")}</h3>
              <ul className="text-sm text-text-secondary space-y-0.5">
                {damaged.map((p) => (
                  <li key={`${p.kind}:${p.id}`}>
                    {itemName(p)}: <span className="text-xs">{problemDetail(p)}</span>
                  </li>
                ))}
              </ul>
            </section>
          )}

          {check.multiplayer_error && (
            <ErrorNote>{t("launch.verification_failed", "Multiplayer verification failed. {reason}", { reason: verificationError(check.multiplayer_error) })}</ErrorNote>
          )}
          {check.unsupported.length > 0 && (
            <section className="rounded-lg border border-amber-500/30 bg-amber-500/5 px-4 py-3 space-y-2">
              <h3 className="text-sm font-semibold text-amber-400">
                {t("launch.singleplayer_mods", "Single-player mods ({total})", { total: check.unsupported.length })}
              </h3>
              <p className="text-xs text-text-secondary">
                {t("launch.allowed", "Multiplayer allows maps, required content and approved runtime mods. Other mods can change movement or weapons for just one player.")}
              </p>
              <ul className="text-xs text-text-secondary space-y-0.5 max-h-32 overflow-y-auto">
                {check.unsupported.map((m) => (
                  <li key={m.files[0]} title={m.files.join("\n")}>
                    <span className="font-mono">{unsupportedName(m)}</span>{" "}
                    ({m.kind === "hub" ? t("launch.hub_mod", "Hub mod") : m.kind === "pak" ? "pak" : t("launch.ue4ss_mod", "UE4SS mod")}, {formatSize(m.bytes)})
                  </li>
                ))}
              </ul>
              <label className="flex items-start gap-2 text-sm cursor-pointer">
                <input
                  type="checkbox"
                  className="mt-1"
                  disabled={joining}
                  checked={setAside}
                  onChange={(e) => onSetAside(e.target.checked)}
                />
                <span>
                  {t("launch.temporary", "Set these mods aside for this session. They come back when Halo closes.")}{" "}
                  {joining ? t("launch.required_join", "Required to join.") : t("launch.keep", "Uncheck to keep them for single-player.")}
                </span>
              </label>
            </section>
          )}

          {launcherFirst && (
            <p className="text-xs text-text-secondary">
              {t("launch.launcher_first", "The launcher updates first and restarts, then installs the rest and starts the game.")}
            </p>
          )}

          {check.unreachable.length > 0 && (
            <p className="text-xs text-amber-400/90">
              {t("launch.unreachable", "Could not check {services}.", { services: check.unreachable.map(unreachableLabel).join("; ") })}
            </p>
          )}

          <div className="flex flex-wrap gap-2 pt-1">
            {fixes > 0 ? (
              // No "launch without updating": an out-of-date player splits
              // the fireteam. Being offline still launches (nothing found).
              <ActionButton onClick={() => onLaunch(true)}>
                {launcherFirst ? t("launch.update_launcher", "Update the launcher")
                  : solo ? t("launch.update_solo", "Update and play single-player")
                  : multiplayer ? t("launch.repair_launch", "Repair and launch")
                  : t("launch.update_launch", "Update and launch")}
              </ActionButton>
            ) : (
              <ActionButton onClick={() => onLaunch(false)}>{solo ? t("launch.solo", "Play single-player") : t("launch.launch", "Launch")}</ActionButton>
            )}
            <ActionButton tone="neutral" onClick={onCancel}>
              {t("launch.cancel", "Cancel")}
            </ActionButton>
          </div>
        </>
      );
    }
  }
}
