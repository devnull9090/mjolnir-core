/** The active load order, UE4SS scripts and schema-driven mod settings. */
import { useCallback, useEffect, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { ActionButton, Badge, ErrorNote, ShieldIcon, Spinner } from "@mjolnir/hub-kit";

import { Box, CodeXml, Compass, Search, ShieldCheck, SlidersHorizontal } from "lucide-react";
import type { EacStatus } from "../launch/preflight";
import PlayOptions from "./PlayOptions";
import Sections from "./Sections";
import SetupPanel from "./SetupPanel";
import { InstalledPanel } from "./hub/InstalledPanel";
import { ModSettingsPanel } from "./mod-settings/ModSettingsPanel";
import type { InstallStatus } from "./GameLocation";
import type { Library as HubLibrary } from "../hub/library";

interface ModEntry {
  name: string;
  enabled: boolean;
  description: string;
  version: string;
  has_settings?: boolean;
}

type Integrity = "not_installed" | "verified" | "modified" | "unverified";

interface CodeModRow {
  id: string;
  version: string;
  summary: string;
  category: string;
  installed_version: string | null;
  update_available: boolean;
  integrity: Integrity;
}

interface CodeModsStatus {
  set_version: string;
  signature_verified: boolean;
  mods: CodeModRow[];
}

/**
 * What the launcher is willing to say about a mod's bytes.
 *
 * Being named after a signed mod is not the same as being one, so `signed`
 * is spent only where the installed tree still hashes to what was extracted.
 * The other three states each say something different and none of them is
 * an accusation: a modpack-shipped mod is `unverified` because this launcher
 * never installed it, not because anything is wrong with it.
 */
function TrustBadge({ integrity }: { integrity?: Integrity }) {
  switch (integrity) {
    case "verified":
      return (
        <Badge tone="blue" title="Installed from the Ed25519-signed set, and the files on disk still match what was installed.">
          <ShieldIcon className="w-3 h-3" />
          signed
        </Badge>
      );
    case "modified":
      return (
        <Badge tone="red" title="This mod is in the signed set, but its files have changed since the launcher installed them. Reinstall it from Browse Hub to get the signed copy back.">
          modified
        </Badge>
      );
    case "unverified":
      return (
        <Badge tone="amber" title="In the signed set, but the launcher could not check it against the set — usually because the release server was unreachable, or because this install is on an older version than the set publishes.">
          unverified
        </Badge>
      );
    default:
      // Neutral, not amber. This is the ordinary state for every mod UE4SS
      // ships with, and amber alongside `unverified` made a healthy library
      // read as one undifferentiated wall of warnings.
      return (
        <Badge title="Found in ue4ss/Mods but not part of the signed set — the launcher did not install it and cannot vouch for it.">
          unmanaged
        </Badge>
      );
  }
}

export default function Library({
  library,
  updateCount,
  onOpenMod,
  onGoToUpdates,
  onGoToBrowse,
  onGoToSettings,
  onModsChanged,
}: {
  library: HubLibrary;
  /** The manager's total, so the launcher never shows two update counts. */
  updateCount: number;
  onOpenMod: (slug: string) => void;
  onGoToUpdates: () => void;
  onGoToBrowse: () => void;
  onGoToSettings: () => void;
  onModsChanged: () => Promise<void>;
}) {
  const [status, setStatus] = useState<InstallStatus | null>(null);
  const [scripts, setScripts] = useState<ModEntry[]>([]);
  const [signed, setSigned] = useState<CodeModsStatus | null>(null);
  const [loading, setLoading] = useState(true);
  const [toggling, setToggling] = useState(false);
  const [installing, setInstalling] = useState<string | null>(null);
  const [installError, setInstallError] = useState<string | null>(null);
  const [tab, setTab] = useState<"content" | "scripts" | "settings">("content");
  const [settingsMod, setSettingsMod] = useState("");
  const [search, setSearch] = useState("");
  const [scriptBusy, setScriptBusy] = useState(false);
  const [setAside, setSetAside] = useState<EacStatus | null>(null);

  const load = useCallback(async () => {
    try {
      const s = await invoke<InstallStatus>("get_install_status");
      setStatus(s);
      // A set-aside also removes UE4SS from the game directory. Offering
      // first-run setup here would put mods back during protected play.
      if (s.game_found && !s.ue4ss_installed) {
        const route = await invoke<EacStatus>("get_eac_status");
        setSetAside(route.set_aside_active ? route : null);
      } else {
        setSetAside(null);
      }
      if (s.ue4ss_installed) {
        setScripts(await invoke<ModEntry[]>("get_mods"));
        // Only used to annotate rows; a hub that is down must not empty the
        // list of what is installed.
        invoke<CodeModsStatus>("code_mods_status").then(setSigned).catch(() => setSigned(null));
      }
    } catch (err) {
      setInstallError(String(err));
    } finally {
      setLoading(false);
    }
  }, []);

  useEffect(() => {
    void load();
  }, [load]);

  const toggleScript = async (name: string, enabled: boolean) => {
    setScriptBusy(true);
    setInstallError(null);
    try {
      await invoke("toggle_mod", { name, enabled });
      void onModsChanged();
      setScripts((prev) => prev.map((m) => (m.name === name ? { ...m, enabled } : m)));
    } catch (err) {
      setInstallError(String(err));
    } finally {
      setScriptBusy(false);
    }
  };

  const installScript = async (id: string) => {
    setInstalling(id);
    setInstallError(null);
    try {
      await invoke("code_mods_install", { id });
      void onModsChanged();
      await load();
    } catch (err) {
      setInstallError(`Could not install ${id}: ${String(err)}`);
    } finally {
      setInstalling(null);
    }
  };

  const toggleModpack = async () => {
    if (!status || toggling) return;
    setToggling(true);
    setInstallError(null);
    try {
      const next = await invoke<boolean>("set_modpack_enabled", {
        enabled: !status.modpack_enabled,
      });
      setStatus((prev) => (prev ? { ...prev, modpack_enabled: next } : prev));
      void onModsChanged();
    } catch (err) {
      setInstallError(String(err));
    } finally {
      setToggling(false);
    }
  };

  if (loading) {
    return (
      <div className="flex items-center justify-center h-64">
        <Spinner className="w-6 h-6" />
      </div>
    );
  }

  if (setAside) {
    return (
      <div className="collection-page">
        <h1 className="page-title">My Mods</h1>
        <div className="empty">
          <ShieldCheck size={28} />
          <h2>Mods set aside for protected play</h2>
          <p>Use play options to restore your mods before returning to MJOLNIR lobbies.</p>
          <PlayOptions status={setAside} onSettings={onGoToSettings}
            onChanged={async () => { await Promise.all([load(), library.refresh(), onModsChanged()]); }} />
        </div>
      </div>
    );
  }

  if (status && (!status.game_found || !status.ue4ss_installed)) {
    return (
      <SetupPanel
        installStatus={status}
        onInstallComplete={() => {
          setLoading(true);
          void load();
          void onModsChanged();
        }}
      />
    );
  }

  const contentCount =
    library.state?.profiles.find((p) => p.name === library.state?.active)?.entries.length ?? 0;
  const setById = new Map(signed?.mods.map((m) => [m.id, m]) ?? []);
  const configurable = scripts.filter((mod) => mod.has_settings);
  const activeMod = configurable.find((mod) => mod.name === settingsMod) ?? configurable[0];
  const term = search.trim().toLowerCase();
  const filtered = scripts.filter((mod) => [mod.name, mod.description, setById.get(mod.name)?.summary]
    .join(" ").toLowerCase().includes(term));
  const available = signed?.mods.filter((m) => m.integrity === "not_installed" &&
    [m.id, m.summary].join(" ").toLowerCase().includes(term)) ?? [];

  return (
    <div className="collection-page">
      <div className="view-top">
        <div className="flex items-center gap-3">
          <h1 className="page-title">My Mods</h1>
          {status && (
            <label className="flex items-center gap-2 text-[13px] text-text-secondary">
              <button role="switch" aria-checked={status.modpack_enabled} className="switch"
                onClick={toggleModpack} disabled={toggling} aria-label="UE4SS"
                title={status.modpack_enabled ? "Disable UE4SS" : "Enable UE4SS"} />
              UE4SS {status.modpack_enabled ? "active" : "off"}
            </label>
          )}
        </div>
        <div className="flex items-center gap-4">
          {updateCount > 0 && (
            <button className="text-link" onClick={onGoToUpdates}>
              {updateCount} update{updateCount === 1 ? "" : "s"} available
            </button>
          )}
          <button className="subtle-button" onClick={onGoToBrowse}>
            <Compass size={15} /> Browse Hub
          </button>
        </div>
      </div>
      <Sections<"content" | "scripts" | "settings">
        label="Mod library" value={tab} onSelect={setTab}
        options={[
          { id: "content", label: "Content mods", count: contentCount, icon: Box },
          { id: "scripts", label: "Script mods", count: scripts.length, icon: CodeXml },
          ...configurable.length ? [{ id: "settings" as const, label: "Mod settings", count: configurable.length, icon: SlidersHorizontal }] : [],
        ]}
      />
      {installError && <ErrorNote>{installError}</ErrorNote>}

      {status && !status.modpack_enabled && (
        <div className="p-3 rounded-xl bg-accent-red/8 border border-accent-red/20 text-sm">
          <p className="font-medium text-accent-red">UE4SS is off</p>
          <p className="text-text-secondary text-xs mt-0.5">
            Enable UE4SS to run scripts and maps. The game can still load content mods on its own.
          </p>
        </div>
      )}

      <section hidden={tab !== "content"}>
        <InstalledPanel library={library} onSelect={onOpenMod} />
      </section>

      {activeMod && tab === "settings" && (
        <section className="rounded-xl border border-border-subtle bg-surface-secondary p-5">
          <div className="flex items-center justify-between gap-3">
            <select className="field" aria-label="Configure mod" value={activeMod.name}
              onChange={(event) => setSettingsMod(event.target.value)}>
              {configurable.map(({ name }) => <option key={name}>{name}</option>)}
            </select>
            <span className="text-xs text-text-secondary">{activeMod.enabled ? "Enabled" : "Disabled"}</span>
          </div>
          <ModSettingsPanel key={activeMod.name} modId={activeMod.name} />
        </section>
      )}

      {tab === "scripts" && (
        <section>
          <div className="flex items-center gap-4 mb-4">
            <label className="search-input flex-1">
              <Search size={15} aria-hidden />
              <input type="search" placeholder="Search installed and available scripts" aria-label="Search scripts"
                value={search} onChange={(e) => setSearch(e.target.value)} />
            </label>
            <p className="text-xs text-text-secondary">
              {scripts.filter((m) => m.enabled).length} of {scripts.length} enabled
            </p>
          </div>
          <div className="space-y-2">
            {filtered.map((mod) => {
              const fromSet = setById.get(mod.name);
              return (
                <div
                  key={mod.name}
                  className={`p-4 rounded-xl border transition-all duration-200
                    ${
                      mod.enabled
                        ? "bg-surface-secondary border-border-subtle"
                        : "bg-surface-primary border-border-subtle/70"
                    }`}
                >
                  <div className="flex items-center gap-4">
                    <button role="switch" className="switch shrink-0" aria-checked={mod.enabled}
                      onClick={() => toggleScript(mod.name, !mod.enabled)} disabled={scriptBusy}
                      aria-label={mod.name} />

                    <div className="flex-1 min-w-0">
                      <div className="flex items-center gap-2 flex-wrap">
                        <span className="font-semibold text-sm">{mod.name}</span>
                        <Badge>v{fromSet?.installed_version || mod.version}</Badge>
                        <TrustBadge integrity={fromSet?.integrity} />
                        {fromSet?.update_available && (
                          <Badge tone="gold">v{fromSet.version} available</Badge>
                        )}
                      </div>
                      <p className="text-xs text-text-secondary mt-0.5 truncate">
                        {fromSet?.summary || mod.description}
                      </p>
                    </div>

                    <div className="flex items-center gap-2 shrink-0">
                      {mod.has_settings && (
                        <ActionButton
                          size="sm"
                          tone="neutral"
                          onClick={() => { setSettingsMod(mod.name); setTab("settings"); }}
                        >
                          <SlidersHorizontal size={14} /> Settings
                        </ActionButton>
                      )}
                      {fromSet?.update_available && (
                        <ActionButton size="sm" onClick={onGoToUpdates}>
                          Update
                        </ActionButton>
                      )}
                    </div>
                  </div>
                </div>
              );
            })}

            {term && !filtered.length && !available.length && <p className="empty">No scripts match this search.</p>}
            {!term && scripts.length === 0 && (
              <p className="text-sm text-text-secondary border border-dashed border-border-subtle rounded-xl p-6 text-center">
                No script mods installed
                {available.length > 0
                  ? " — install any of the signed set below."
                  : ". The signed set could not be reached; try again from Browse Hub."}
              </p>
            )}
          </div>

          {/* ── The rest of the set: not installed, one click away ── */}
          {available.length > 0 && (
            <div className="mt-6">
              <div className="mb-3">
                <h4 className="text-sm font-bold">Available to install</h4>
                <p className="text-xs text-text-secondary mt-0.5">
                  Part of the Ed25519-signed set, not installed here. The launcher verifies
                  each download against the signed manifest before it writes anything.
                </p>
              </div>

              <div className="space-y-2">
                {available.map((mod) => (
                  <div
                    key={mod.id}
                    className="flex items-center gap-4 p-4 rounded-xl border border-dashed border-border-subtle bg-surface-primary"
                  >
                    <div className="flex-1 min-w-0">
                      <div className="flex items-center gap-2 flex-wrap">
                        <span className="font-semibold text-sm text-text-secondary">{mod.id}</span>
                        <Badge>v{mod.version}</Badge>
                        {mod.category && <Badge tone="blue">{mod.category}</Badge>}
                      </div>
                      <p className="text-xs text-text-secondary mt-0.5 truncate">{mod.summary}</p>
                    </div>

                    <ActionButton
                      size="sm"
                      tone="neutral"
                      disabled={installing !== null}
                      onClick={() => installScript(mod.id)}
                    >
                      {installing === mod.id ? "Installing…" : "Install"}
                    </ActionButton>
                  </div>
                ))}
              </div>
            </div>
          )}
        </section>
      )}

      {contentCount === 0 && scripts.length === 0 && (
        <p className="text-sm text-text-secondary text-center">
          Nothing installed yet.{" "}
          <button onClick={onGoToBrowse} className="text-mjolnir-gold hover:underline cursor-pointer">
            Browse the hub
          </button>{" "}
          to get started.
        </p>
      )}
    </div>
  );
}
