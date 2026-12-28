/**
 * What is installed from the hub, in the order it mounts.
 *
 * Load order is the whole point of this panel: later entries win the game
 * data they share with earlier ones, so the list is draggable-by-arrows and
 * says which pairs actually overlap. Updates and integrity live here too —
 * both are statements about this machine, not about the catalogue.
 */
import {
  ActionButton,
  Badge,
  BoltIcon,
  ErrorNote,
  RefreshIcon,
  Select,
  ShieldIcon,
} from "@mjolnir/hub-kit";
import { useState } from "react";
import { Search } from "lucide-react";

import { categoryName, plural, t, timeAgo } from "../../i18n";
import { conflictsFor, type Library } from "../../hub/library";
import { LocalBuildsPanel } from "./LocalBuildsPanel";

// The launcher persists one or more sentences from hub.rs. Keep unknown
// notices and both signing-key fingerprints visible, including on older installs.
function signatureNotice(source: string) {
  return source.split(/(?<=\.) (?=The |Earlier )/).map((notice) => {
    switch (notice) {
      case "The archive's signing key differs from the one the hub recorded at publish.":
        return t("mods.installed.key_mismatch", "The archive's signing key differs from the one the hub recorded at publish.");
      case "The author has revoked this signing key since publishing.":
        return t("mods.installed.key_revoked", "The author has revoked this signing key since publishing.");
      case "Earlier releases of this mod were author-signed; this one is not.":
        return t("mods.installed.unsigned", "Earlier releases of this mod were author-signed; this one is not.");
    }
    const keys = /^The signing key changed since the last install \(([a-f0-9]+)… → ([a-f0-9]+)…\)\. A new device of the author's is normal; check the mod page if this surprises you\.$/i.exec(notice);
    return keys
      ? t("mods.installed.key_change", "The signing key changed since the last install ({oldKey}… → {newKey}…). A new device of the author's is normal; check the mod page if this surprises you.", {
          oldKey: keys[1], newKey: keys[2],
        })
      : notice;
  }).join(" ");
}

export function InstalledPanel({
  library,
  onSelect,
}: {
  library: Library;
  onSelect: (slug: string) => void;
}) {
  const [search, setSearch] = useState("");
  const [filter, setFilter] = useState("all");
  const { state, updates, verified, busy } = library;
  const profile = state?.profiles.find((p) => p.name === state.active);
  const entries = profile?.entries ?? [];
  const term = search.trim().toLowerCase();
  const filtered = Boolean(term) || filter !== "all";
  // Keep the real load position on each result. Moving a filtered row
  // across invisible neighbours would change precedence unexpectedly.
  const rows = entries.map((entry, index) => ({
    entry, index,
    inst: state?.installed.find((m) => m.slug === entry.slug),
    update: updates.find((u) => u.slug === entry.slug),
    rowConflicts: entry.enabled ? conflictsFor(entry.slug, state, library.conflicts) : [],
  })).filter(({ entry, inst, update, rowConflicts }) => {
    if (filter === "enabled" && !entry.enabled) return false;
    if (filter === "disabled" && entry.enabled) return false;
    if (filter === "updates" && !update) return false;
    if (filter === "conflicts" && !rowConflicts.length) return false;
    return [entry.slug, inst?.name, inst?.author, inst?.category,
      inst?.category && categoryName(inst.category), inst?.map_code]
      .join(" ").toLowerCase().includes(term);
  });

  return (
    <div className="space-y-3">
      <div className="flex items-center gap-2 flex-wrap">
        <label className="search-input flex-1 min-w-40">
          <Search size={15} aria-hidden />
          <input type="search" aria-label={t("mods.installed.search", "Search content mods")} placeholder={t("mods.installed.search_hint", "Search mods, maps or authors")}
            value={search} onChange={(e) => setSearch(e.target.value)} />
        </label>
        <select className="field" aria-label={t("mods.installed.filter", "Filter content mods")} value={filter} onChange={(e) => setFilter(e.target.value)}>
          <option value="all">{t("mods.installed.all", "All mods")}</option>
          <option value="enabled">{t("mods.installed.enabled", "Enabled")}</option>
          <option value="disabled">{t("mods.installed.disabled", "Disabled")}</option>
          <option value="updates">{t("mods.installed.updates", "Has updates")}</option>
          <option value="conflicts">{t("mods.installed.conflicts", "Conflicts")}</option>
        </select>
        <ProfileBar library={library} />
        <button className="icon-button" onClick={() => void library.checkUpdates()} disabled={!!busy}
          aria-label={t("mods.installed.check", "Check for mod updates")} title={t("mods.installed.check", "Check for mod updates")}><RefreshIcon className="w-4 h-4" /></button>
      </div>
      {entries.length > 0 && (
        <div className="text-xs text-text-secondary flex items-center justify-between gap-2">
          {filtered ? (
            <>
              <span>{t("mods.installed.filtered", "{shown} of {total} shown. Clear filters to change load order.", { shown: rows.length, total: entries.length })}</span>
              <button className="text-link" onClick={() => { setSearch(""); setFilter("all"); }}>{t("mods.installed.clear", "Clear filters")}</button>
            </>
          ) : (
            <span>{t("mods.installed.order", "Load order · Mods lower in the list take priority when files overlap.")}</span>
          )}
        </div>
      )}

      {library.error && <div role="alert" className="break-words"><ErrorNote>{library.error}</ErrorNote></div>}

      {entries.length === 0 ? (
        <p className="text-sm text-text-secondary border border-dashed border-border-subtle rounded-xl p-6 text-center">
          {t("mods.installed.browse", "Find content mods for this profile in Browse Hub.")}
        </p>
      ) : rows.length === 0 ? (
        <p className="empty">{t("mods.installed.empty", "No mods match these filters.")}</p>
      ) : (
        <div className="space-y-1.5">
          {rows.map(({ entry, index: i, inst, update, rowConflicts }) => {
            const check = verified[entry.slug];
            return (
              <div
                key={entry.slug}
                // Wraps rather than squeezes: at the launcher's default
                // window width the controls would otherwise crush the name
                // down to a few characters.
                className={`bg-surface-secondary border border-border-subtle rounded-xl px-4 py-3 flex flex-wrap items-center gap-x-3 gap-y-2 ${
                  entry.enabled ? "" : "opacity-50"
                }`}
              >
                <span className="text-xs font-mono text-text-secondary w-6">{i + 1}</span>
                <button
                  onClick={() => onSelect(entry.slug)}
                  className="flex-1 min-w-56 text-left cursor-pointer"
                >
                  <div className="flex items-center gap-2 flex-wrap">
                    <span className="font-semibold text-sm truncate">{inst?.name ?? entry.slug}</span>
                    <Badge>v{inst?.version ?? "?"}</Badge>
                    {update && (
                      <Badge tone="gold" title={update.changelog ?? undefined}>
                        {t("mods.version_available", "v{version} available", { version: update.latest_version })}
                      </Badge>
                    )}
                    {inst?.signature_verified && (
                      <Badge tone="green" title={t("mods.installed.signature", "Release signature verified against the pinned key")}>
                        <ShieldIcon className="w-3 h-3" />
                        {t("mods.trust.signed", "signed")}
                      </Badge>
                    )}
                    {inst?.signer_fingerprint && (
                      <Badge
                        tone="green"
                        title={t("mods.installed.author_signed", "Author-signed: the archive contents verified against key {key}… at install.", {
                          key: inst.signer_fingerprint.slice(0, 16),
                        })}
                      >
                        <ShieldIcon className="w-3 h-3" />
                        {t("mods.installed.author", "author")}
                      </Badge>
                    )}
                    {inst?.signature_notice && (
                      <Badge tone="amber" title={signatureNotice(inst.signature_notice)}>
                        {t("mods.installed.notice", "key notice")}
                      </Badge>
                    )}
                    {check && !check.ok && (
                      <Badge
                        tone="red"
                        title={t("mods.installed.changed", "Changed or missing since install: {files}", {
                          files: [...check.tampered, ...check.missing].join(", "),
                        })}
                      >
                        {t("mods.installed.integrity", "integrity")}
                      </Badge>
                    )}
                    {rowConflicts.map((c) => (
                      <Badge
                        key={c.other}
                        tone="amber"
                        title={plural("mods.installed.shared", c.chunks, "{count} shared chunk with {other}; the lower entry wins them", "{count} shared chunks with {other}; the lower entry wins them", { other: c.other })}
                      >
                        <BoltIcon className="w-3 h-3" />
                        {c.other}
                      </Badge>
                    ))}
                  </div>
                  {inst?.installed_at && (
                    <p className="text-[11px] text-text-secondary mt-0.5">
                      {t("mods.installed.time", "installed {when}", { when: timeAgo(new Date(inst.installed_at * 1000).toISOString()) })}
                    </p>
                  )}
                </button>

                <div className="flex flex-wrap items-center gap-1 ml-auto">
                  {update && (
                    <ActionButton
                      size="sm"
                      disabled={!!busy}
                      onClick={() =>
                        void library.run(entry.slug, "hub_install", {
                          slug: entry.slug,
                          releaseId: update.latest_release_id,
                        })
                      }
                    >
                      {busy === entry.slug ? t("mods.updating", "Updating…") : update.repair ? t("mods.repair", "Repair") : t("mods.update", "Update")}
                    </ActionButton>
                  )}
                  <button
                    aria-label={t("mods.installed.up", "Move {name} up", { name: entry.slug })}
                    disabled={filtered || i === 0 || !!busy}
                    onClick={() =>
                      void library.run(entry.slug, "hub_set_order", {
                        slug: entry.slug,
                        index: i - 1,
                      })
                    }
                    className="px-2 py-1 rounded text-text-secondary hover:text-text-primary disabled:opacity-30 cursor-pointer"
                  >
                    ↑
                  </button>
                  <button
                    aria-label={t("mods.installed.down", "Move {name} down", { name: entry.slug })}
                    disabled={filtered || i === entries.length - 1 || !!busy}
                    onClick={() =>
                      void library.run(entry.slug, "hub_set_order", {
                        slug: entry.slug,
                        index: i + 1,
                      })
                    }
                    className="px-2 py-1 rounded text-text-secondary hover:text-text-primary disabled:opacity-30 cursor-pointer"
                  >
                    ↓
                  </button>
                  <ActionButton
                    size="sm"
                    tone="neutral"
                    disabled={!!busy}
                    onClick={() =>
                      void library.run(entry.slug, "hub_set_enabled", {
                        slug: entry.slug,
                        enabled: !entry.enabled,
                      })
                    }
                  >
                    {entry.enabled ? t("mods.disable", "Disable") : t("mods.enable", "Enable")}
                  </ActionButton>
                  <ActionButton
                    size="sm"
                    tone="danger"
                    disabled={!!busy}
                    onClick={() => void library.run(entry.slug, "hub_uninstall", { slug: entry.slug })}
                  >
                    {t("mods.remove", "Remove")}
                  </ActionButton>
                </div>
              </div>
            );
          })}
        </div>
      )}

      <LocalBuildsPanel />
    </div>
  );
}

function ProfileBar({ library }: { library: Library }) {
  const { state, busy, run } = library;
  const [creating, setCreating] = useState(false);
  const [name, setName] = useState("");

  if (!state) return null;
  return (
    <div className="flex flex-wrap items-center gap-2">
      <Select
        value={state.active}
        onChange={(next) => void run("profile", "hub_profile_switch", { name: next })}
        disabled={!!busy}
        ariaLabel={t("mods.installed.profile", "Profile")}
        size="sm"
        align="right"
        options={state.profiles.map((p) => ({ value: p.name, label: p.name }))}
        className="min-w-28"
      />
      {creating ? (
        <form
          onSubmit={async (e) => {
            e.preventDefault();
            if (busy) return;
            if (await run("profile", "hub_profile_create", { name: name.trim(), copyActive: true })) {
              setCreating(false);
              setName("");
            }
          }}
          className="flex items-center gap-1"
        >
          <input
            autoFocus
            value={name}
            readOnly={!!busy}
            aria-label={t("mods.installed.profile_name", "Profile name")}
            onChange={(e) => setName(e.target.value)}
            onBlur={() => setCreating(false)}
            placeholder={t("mods.installed.profile_name", "Profile name")}
            className="px-2 py-1.5 text-sm rounded-lg bg-surface-secondary border border-border-subtle w-40 focus:outline-none focus:border-mjolnir-gold/60"
          />
        </form>
      ) : (
        <button
          onClick={() => setCreating(true)}
            disabled={!!busy}
          className="px-2 py-1.5 text-sm rounded-lg border border-border-subtle text-text-secondary hover:text-text-primary cursor-pointer"
          aria-label={t("mods.installed.new_profile", "New profile")} title={t("mods.installed.copy_profile", "New profile (copies the current one)")}
        >
          +
        </button>
      )}
      {state.profiles.length > 1 && (
        <button
          onClick={() => void run("profile", "hub_profile_delete", { name: state.active })}
          disabled={!!busy}
          className="px-2 py-1.5 text-sm rounded-lg border border-border-subtle text-text-secondary hover:text-accent-red cursor-pointer"
          aria-label={t("mods.installed.delete_profile", "Delete this profile")} title={t("mods.installed.delete_profile", "Delete this profile")}
        >
          ×
        </button>
      )}
    </div>
  );
}
