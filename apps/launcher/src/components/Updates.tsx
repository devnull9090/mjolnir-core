/**
 * The update manager: everything that has a newer version, in one list.
 *
 * Selection is the point. "Update all" is one click, but a player who wants
 * the new core install without the mod that changed their weapon balance can
 * tick exactly what they want. Rows say what they are (core, content mod,
 * script mod, tool, the launcher itself) and where they are going, because
 * "update available" without a version is not information.
 */
import { plural, t } from "../i18n";
import { useEffect, useMemo, useState } from "react";
import { ActionButton, Badge, ErrorNote, RefreshIcon, Spinner } from "@mjolnir/hub-kit";

import { KIND_LABEL, type UpdateKind, type UpdatesState } from "../updates/useUpdates";
import {
  formatBytes,
  formatDuration,
  formatRate,
  useTransfers,
  type TaskTransfer,
} from "../updates/useTransfers";
import { verificationError } from "../launch/preflight";
import { toolError } from "./Tools";
import TransferPanel from "./TransferPanel";
import MultiplayerNotice from "./MultiplayerNotice";

const KIND_TONE: Record<UpdateKind, "gold" | "blue" | "green" | "neutral"> = {
  launcher: "gold",
  modpack: "gold",
  multiplayer: "blue",
  content: "neutral",
  code: "blue",
  tool: "green",
};

function failure(kind: UpdateKind, message = ""): string {
  return kind === "tool" ? toolError(message) : verificationError(message);
}

export default function Updates({ updates, onChanged }: { updates: UpdatesState; onChanged: () => Promise<void> }) {
  const { multiplayer } = updates;
  const held = multiplayer?.kind === "setAside" || multiplayer?.kind === "paused";
  const { items, loading, warnings, progress, run, applying } = updates;
  const transfers = useTransfers(applying);
  const [selected, setSelected] = useState<Set<string>>(new Set());
  const [expanded, setExpanded] = useState<string | null>(null);

  // Everything starts ticked: the common case is "yes, all of it", and a
  // player who wants less unticks rather than hunting for a select-all.
  useEffect(() => {
    setSelected(new Set(items.map((i) => i.key)));
  }, [items]);

  const chosen = useMemo(() => items.filter((i) => selected.has(i.key)), [items, selected]);
  const failures = items.filter((i) => progress[i.key]?.status === "failed");

  const toggle = (key: string) =>
    setSelected((prev) => {
      const next = new Set(prev);
      if (next.has(key)) next.delete(key);
      else next.add(key);
      return next;
    });

  return (
    <div className="collection-page">
      <div className="view-top">
        {/* tools/remote/launcher.ps1 reads these attributes in every language. */}
        <h2 className="page-title" data-updates-state={loading ? "checking" : "ready"}>
          {loading
            ? t("updates.checking", "Checking for updates…")
            : items.length > 0
              ? plural("updates.available", items.length, "{count} update available", "{count} updates available")
              : warnings.length > 0
                ? // Nothing found is not the same as nothing to find when a
                  // source could not be reached; saying otherwise is a lie
                  // a player would only discover in game.
                  t("updates.partial", "Could not check every source")
                : held ? t("updates.mod_updates", "Mod updates") : t("updates.current_all", "Everything is up to date")}
        </h2>
        <div className="flex flex-wrap items-center gap-2">
          <ActionButton
            tone="neutral"
            size="sm"
            onClick={() => void updates.checkAgain()}
            disabled={loading || applying}
          >
            <RefreshIcon className="w-3.5 h-3.5" />
            {t("updates.check_again", "Check again")}
          </ActionButton>
          {items.length > 0 && (
            <span className="inline-flex" data-updates-action={applying ? "applying" : chosen.length === items.length ? "all" : "selected"}>
              <ActionButton
                onClick={() => void updates.apply(chosen.map((i) => i.key))}
                disabled={loading || applying || chosen.length === 0}
              >
                {applying ? <Spinner className="w-3.5 h-3.5" /> : null}
                {applying
                  ? t("updates.updating", "Updating…")
                  : chosen.length === items.length
                    ? t("updates.all", "Update all ({total})", { total: items.length })
                    : t("updates.selected", "Update selected ({total})", { total: chosen.length })}
              </ActionButton>
            </span>
          )}
        </div>
      </div>

      {held && <MultiplayerNotice status={multiplayer} onChanged={onChanged} />}

      {(applying || transfers.received > 0) && (
        <TransferPanel stats={transfers} applying={applying} run={run} progress={progress} />
      )}

      {warnings.length > 0 && (
        <p className="text-sm text-amber-400/90 rounded-lg border border-amber-500/30 bg-amber-500/5 px-4 py-3">
          {t("updates.warning", "Could not check {sources}. Anything listed below is still accurate.", {
            sources: warnings.join(", "),
          })}
        </p>
      )}

      {failures.length > 0 && (
        <ErrorNote>
          {failures.length === 1
            ? t("updates.item_failed", "{name} failed: {reason}", {
                name: failures[0].name, reason: failure(failures[0].kind, progress[failures[0].key]?.error),
              })
            : t("updates.failed", "{total} updates failed. See the rows below.", { total: failures.length })}
        </ErrorNote>
      )}

      {loading && items.length === 0 ? (
        <p className="flex items-center gap-2 text-sm text-text-secondary">
          <Spinner /> {t("updates.asking", "Asking every source…")}
        </p>
      ) : items.length === 0 && held ? null : items.length === 0 ? (
        <p className="text-sm text-text-secondary border border-dashed border-border-subtle rounded-xl p-6 text-center">
          {warnings.length > 0
            ? t("updates.partial_current", "Nothing out of date among the sources that answered.")
            : t("updates.current_install", "Nothing to do. Your install matches what is published.")}
        </p>
      ) : (
        <div className="space-y-1.5">
          {items.map((item) => {
            const state = progress[item.key]?.status ?? "idle";
            const moved = transfers.tasks[item.key];
            const isOpen = expanded === item.key;
            const { name, detail } = item;
            return (
              <div
                key={item.key}
                className="bg-surface-secondary border border-border-subtle rounded-xl px-4 py-3"
              >
                <div className="flex flex-wrap items-center gap-3">
                  <input
                    type="checkbox"
                    checked={selected.has(item.key)}
                    onChange={() => toggle(item.key)}
                    disabled={applying}
                    aria-label={t("updates.update_item", "Update {name}", { name })}
                    className="w-4 h-4 accent-mjolnir-gold cursor-pointer"
                  />
                  <div className="flex-1 min-w-0 basis-52 break-words">
                    <div className="flex items-center gap-2 flex-wrap">
                      <span className="font-semibold truncate">{name}</span>
                      <Badge tone={KIND_TONE[item.kind]}>{KIND_LABEL[item.kind]}</Badge>
                      {item.prerelease && (
                        <Badge
                          tone="amber"
                          title={t("updates.beta_info", "This mod has no stable release — the newer version is a beta.")}
                        >
                          {t("updates.beta", "beta")}
                        </Badge>
                      )}
                      {item.repair && (
                        <Badge
                          tone="amber"
                          title={item.kind === "multiplayer"
                            ? t("updates.repair_missing", "Restore missing requirements")
                            : t("updates.repair_download", "Download missing files again")}
                        >
                          {t("updates.repair", "repair")}
                        </Badge>
                      )}
                      {item.restarts && (
                        <Badge tone="amber" title={t("updates.restart_info", "The launcher will restart itself")}>
                          {t("updates.restarts", "restarts")}
                        </Badge>
                      )}
                    </div>
                    {item.kind === "multiplayer" ? (
                      <p className="text-xs text-text-secondary mt-1">{detail}</p>
                    ) : <p className="text-xs text-text-secondary mt-0.5 font-mono">
                      {item.from && !item.repair ? `v${item.from} → ` : ""}
                      <span className="text-mjolnir-gold">v{item.to}</span>
                    </p>}
                  </div>

                  <div className="flex flex-wrap items-center gap-2">
                    {detail && item.kind !== "multiplayer" && (
                      <button
                        onClick={() => setExpanded(isOpen ? null : item.key)}
                        className="text-xs text-text-secondary hover:text-text-primary cursor-pointer"
                      >
                        {isOpen ? t("updates.hide", "Hide notes") : t("updates.notes", "Notes")}
                      </button>
                    )}
                    {state === "running" ? (
                      <span className="flex items-center gap-1.5 text-xs text-text-secondary tabular-nums">
                        <Spinner className="w-3.5 h-3.5" />
                        {moved && moved.rate >= 1024 ? formatRate(moved.rate) : t("updates.updating", "Updating…")}
                      </span>
                    ) : state === "done" ? (
                      <span className="text-xs text-accent-green">
                        {t("updates.updated", "Updated")}{moved?.received ? ` · ${formatBytes(moved.received)}` : ""}
                      </span>
                    ) : state === "failed" ? (
                      <ActionButton
                        size="sm"
                        tone="danger"
                        disabled={applying}
                        onClick={() => void updates.apply([item.key])}
                      >
                        {t("updates.retry", "Retry")}
                      </ActionButton>
                    ) : (
                      <ActionButton
                        size="sm"
                        disabled={applying}
                        onClick={() => void updates.apply([item.key])}
                      >
                        {item.kind === "multiplayer" ? t("updates.repair_button", "Repair") : t("updates.update", "Update")}
                      </ActionButton>
                    )}
                  </div>
                </div>

                {state === "running" && <RowProgress moved={moved} />}

                {state === "failed" && (
                  <p className="mt-2 text-xs text-accent-red break-words">
                    {failure(item.kind, progress[item.key]?.error)}
                  </p>
                )}

                {isOpen && detail && (
                  <p className="mt-2 text-xs text-text-secondary whitespace-pre-wrap break-words border-t border-border-subtle pt-2">
                    {detail}
                  </p>
                )}
              </div>
            );
          })}
        </div>
      )}
    </div>
  );
}

/**
 * One row's download: a bar, how much of how much, and how long is left.
 * Nothing reported yet means the installer is still asking the server what
 * to fetch; everything received means it is writing to disk.
 */
function RowProgress({ moved }: { moved: TaskTransfer | undefined }) {
  const total = moved?.total ?? null;
  const received = moved?.received ?? 0;
  const known = total !== null && total > 0;
  const fraction = known ? Math.min(1, received / total) : 0;
  const installing = known && received >= total;
  const left = known && moved && moved.rate >= 1024 ? (total - received) / moved.rate : null;

  return (
    <div className="mt-2.5 pl-7">
      <div className="h-1.5 rounded-full bg-surface-hover overflow-hidden">
        <div
          className={`h-full rounded-full bg-mjolnir-gold transition-[width] duration-300 ease-out ${
            installing || !known ? "animate-pulse" : ""
          }`}
          style={{ width: known ? `${fraction * 100}%` : received > 0 ? "100%" : "0%" }}
        />
      </div>
      <p className="mt-1 flex justify-between gap-3 text-[11px] text-text-secondary font-mono tabular-nums">
        <span>
          {!moved || (received === 0 && !known)
            ? t("updates.starting", "Starting…")
            : installing
              ? t("updates.installing", "Installing · {size}", { size: formatBytes(total) })
              : known
                ? `${formatBytes(received)} / ${formatBytes(total)} · ${Math.floor(fraction * 100)}%`
                : formatBytes(received)}
        </span>
        {left !== null && !installing && <span>{t("updates.left", "{time} left", { time: formatDuration(left * 1000) })}</span>}
      </p>
    </div>
  );
}
