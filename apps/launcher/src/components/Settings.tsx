import { useState, useEffect, useCallback, useRef } from "react";
import { invoke } from "@tauri-apps/api/core";
import { open } from "@tauri-apps/plugin-dialog";
import { Folder, Info, LifeBuoy, Play } from "lucide-react";
import { ErrorNote } from "@mjolnir/hub-kit";
import Sections from "./Sections";
import inter from "@fontsource-variable/inter/LICENSE?raw";
import michroma from "@fontsource/michroma/LICENSE?raw";
// Lucide's package exports omit the license file.
import lucide from "../../node_modules/lucide-react/LICENSE?raw";
import GameLocation from "./GameLocation";
import CrashReports from "./CrashReports";

interface LauncherSettings {
  launch_method: "steam" | "steam_protected" | "gamepass" | "exe";
  custom_exe_path: string | null;
  install_path: string | null;
  show_ue4ss_console: boolean;
  skip_intro: boolean;
  keep_shader_cache: boolean;
}

interface BuildInfo {
  launcher_version: string;
  game_found: boolean;
  install_path: string | null;
  install_source: string;
  ue4ss_installed: boolean;
  mods_path: string | null;
  mods_count: number;
}

/** How the install path was arrived at, for the info table. */
const SOURCE_LABEL: Record<string, string> = {
  manual: "Set manually",
  env: "MJOLNIR_GAME_DIR",
  auto: "Detected",
  none: "—",
};

interface VerifyResult {
  checked: number;
  passed: number;
  failed: string[];
  missing: string[];
}

const methods = [
  { value: "steam_protected", name: "Launch via Steam", detail: "For protected play on CU5, set aside mods in Home’s play options first." },
  { value: "gamepass", name: "Launch via Game Pass", detail: "Open the Xbox app for a Game Pass or Microsoft Store installation." },
  { value: "exe", name: "Launch EXE directly", detail: "Play MJOLNIR lobbies and solo mods with Easy Anti-Cheat off (-noeac). Steam handles sign-in on CU5." },
] as const;
type Tab = "launch" | "install" | "support" | "about";

export default function Settings() {
  const [tab, setTab] = useState<Tab>("launch");
  const [settings, setSettings] = useState<LauncherSettings>({
    launch_method: "steam",
    custom_exe_path: null,
    install_path: null,
    show_ue4ss_console: false,
    skip_intro: true,
    keep_shader_cache: true,
  });
  const [buildInfo, setBuildInfo] = useState<BuildInfo | null>(null);
  const launchEdited = useRef(false);
  const viaSteam = settings.launch_method === "steam" || settings.launch_method === "steam_protected";
  const [saving, setSaving] = useState(false);
  const [saved, setSaved] = useState(false);
  const [error, setError] = useState<string | null>(null);

  // Verify state
  const [verifying, setVerifying] = useState(false);
  const [verifyResult, setVerifyResult] = useState<VerifyResult | null>(null);
  const [verifyError, setVerifyError] = useState<string | null>(null);

  // Console toggle state
  const [consoleSaving, setConsoleSaving] = useState(false);
  const [consoleError, setConsoleError] = useState<string | null>(null);

  // Uninstall state
  const [confirmUninstall, setConfirmUninstall] = useState(false);
  const [uninstalling, setUninstalling] = useState(false);

  const loadData = useCallback(async () => {
    try {
      const [s, b] = await Promise.all([
        invoke<LauncherSettings>("get_settings"),
        invoke<BuildInfo>("get_build_info"),
      ]);
      setSettings(s);
      launchEdited.current = false;
      setBuildInfo(b);
    } catch (err) {
      setError(String(err));
    }
  }, []);

  useEffect(() => {
    loadData();
  }, [loadData]);

  const handleSave = async () => {
    setSaving(true);
    setSaved(false);
    setError(null);
    try {
      await invoke("save_settings", { settings });
      launchEdited.current = false;
      setSaved(true);
      setTimeout(() => setSaved(false), 2000);
    } catch (err) {
      setError(String(err));
    } finally {
      setSaving(false);
    }
  };

  const handleBrowse = async () => {
    try {
      const selected = await open({
        multiple: false,
        filters: [{ name: "Executable", extensions: ["exe"] }],
      });
      if (selected) {
        launchEdited.current = true;
        setSettings((prev) => ({
          ...prev,
          custom_exe_path: selected as string,
        }));
      }
    } catch (err) {
      setError(String(err));
    }
  };

  // Saved on its own, straight away, so it also holds when the game is
  // started from Steam — and so it does not save an unsaved launch-method edit.
  const handleConsoleToggle = async () => {
    const show = !settings.show_ue4ss_console;
    setConsoleSaving(true);
    setConsoleError(null);
    try {
      await invoke("set_ue4ss_console", { show });
      setSettings((prev) => ({ ...prev, show_ue4ss_console: show }));
    } catch (err) {
      setConsoleError(String(err));
    } finally {
      setConsoleSaving(false);
    }
  };

  // Saved and applied straight away, like the console choice.
  const handleIntroToggle = async () => {
    const skip = !settings.skip_intro;
    setConsoleSaving(true);
    setConsoleError(null);
    try {
      await invoke("set_skip_intro", { skip });
      setSettings((prev) => ({ ...prev, skip_intro: skip }));
    } catch (err) {
      setConsoleError(String(err));
    } finally {
      setConsoleSaving(false);
    }
  };

  const handleShaderCacheToggle = async () => {
    const keep = !settings.keep_shader_cache;
    setConsoleSaving(true);
    setConsoleError(null);
    try {
      await invoke("set_keep_shader_cache", { keep });
      setSettings((prev) => ({ ...prev, keep_shader_cache: keep }));
    } catch (err) {
      setConsoleError(String(err));
    } finally {
      setConsoleSaving(false);
    }
  };

  const handleVerify = async () => {
    setVerifying(true);
    setVerifyResult(null);
    setVerifyError(null);
    try {
      const result = await invoke<VerifyResult>("verify_install");
      setVerifyResult(result);
    } catch (err) {
      setVerifyError(String(err));
    } finally {
      setVerifying(false);
    }
  };

  const handleUninstall = async () => {
    setUninstalling(true);
    try {
      await invoke("uninstall_modpack");
      setConfirmUninstall(false);
      // Reload to reflect changes
      loadData();
    } catch (err) {
      setError(String(err));
    } finally {
      setUninstalling(false);
    }
  };

  return (
    <div className="settings-page">
      <div className="view-top">
        <h1 className="page-title">Launcher settings</h1>
        {buildInfo && <span className="text-xs text-text-secondary">MJOLNIR v{buildInfo.launcher_version}</span>}
      </div>
      <Sections<Tab>
        label="Launcher settings" value={tab}
        onSelect={(next) => { setTab(next); setConfirmUninstall(false); }}
        options={[
          { id: "launch", label: "Launch", icon: Play },
          { id: "install", label: "Installation", icon: Folder },
          { id: "support", label: "Support", icon: LifeBuoy },
          { id: "about", label: "About", icon: Info },
        ]}
      />
      {error && <ErrorNote>{error}</ErrorNote>}
      {consoleError && <ErrorNote>{consoleError}</ErrorNote>}

      <section hidden={tab !== "launch"}>
        <div className="space-y-3" onChangeCapture={() => { launchEdited.current = true; setSaved(false); }}>
          {methods.map((method) => {
            const selected = method.value === "steam_protected" ? viaSteam : settings.launch_method === method.value;
            return (
              <label key={method.value}
                className={`flex items-start gap-3 p-4 rounded-xl border cursor-pointer transition-colors ${
                  selected ? "bg-surface-card border-mjolnir-gold/50" : "bg-surface-secondary border-border-subtle hover:border-text-secondary/50"
                }`}
              >
                <input type="radio" name="launch_method" value={method.value} checked={selected}
                  disabled={saving || !buildInfo}
                  onChange={() => setSettings((prev) => ({ ...prev, launch_method: method.value }))}
                  className="mt-1 accent-mjolnir-gold" />
                <div>
                  <span className="text-sm font-medium">{method.name}</span>
                  <p className="text-xs text-text-secondary mt-0.5 leading-relaxed">{method.detail}</p>
                </div>
              </label>
            );
          })}
          {/* EXE path input */}
          {settings.launch_method === "exe" && (
            <div className="ml-7 mt-1 flex items-center gap-2">
              <input
                type="text" aria-label="Custom game executable"
                value={settings.custom_exe_path ?? ""}
                onChange={(e) =>
                  setSettings((prev) => ({
                    ...prev,
                    custom_exe_path: e.target.value || null,
                  }))
                }
                placeholder="Auto-detect HaloCampaignEvolved.exe"
                className="flex-1 px-3 py-2 rounded-lg text-sm bg-surface-primary border border-border-subtle
                  text-text-primary placeholder-text-secondary/50
                  focus:outline-none focus:border-mjolnir-gold/50 focus:ring-1 focus:ring-mjolnir-gold/20
                  transition-all duration-150"
              />
              <button
                onClick={handleBrowse}
                className="px-3 py-2 rounded-lg text-sm font-medium bg-surface-hover border border-border-subtle
                  text-text-secondary hover:text-text-primary hover:border-mjolnir-gold/40
                  transition-all duration-150 cursor-pointer whitespace-nowrap"
              >
                Browse…
              </button>
            </div>
          )}
        </div>
        <div className="my-4 flex items-center justify-end gap-3">
          {saved && <span role="status" className="text-xs text-accent-green">Launch settings saved</span>}
          <button onClick={handleSave} disabled={saving || consoleSaving || !buildInfo} className="gold-button">
            {saving ? "Saving…" : "Save launch settings"}
          </button>
        </div>
        <div className="setting-list">
          <div className="setting-row">
            <div>Skip intro videos<small>Open the main menu directly. This setting saves immediately.</small></div>
            <button role="switch" aria-checked={settings.skip_intro} aria-label="Skip intro videos"
              onClick={handleIntroToggle} disabled={consoleSaving || saving || !buildInfo} className="switch shrink-0" />
          </div>
          <div className="setting-row">
            <div>Keep shaders between launches<small>Stop CU5 from rebuilding every shader each time it starts. Applies from the next start of the game, including from Steam.</small></div>
            <button role="switch" aria-checked={settings.keep_shader_cache} aria-label="Keep shaders between launches"
              onClick={handleShaderCacheToggle} disabled={consoleSaving || saving || !buildInfo} className="switch shrink-0" />
          </div>
        </div>
      </section>

      <div hidden={tab !== "install"}>
        {/* ── Game Location ── */}
        <div className="mb-8">
          <GameLocation
            onChanged={(status) => {
              setSettings((prev) => ({
                ...prev,
                install_path: status.source === "manual" ? status.install_path : null,
              }));
              // A newly located CU5 install can change the default. Preserve
              // any launch method or EXE path the player is still editing.
              void invoke<LauncherSettings>("get_settings").then((next) => {
                if (!launchEdited.current) setSettings(next);
              }).catch((err) => setError(String(err)));
              void invoke<BuildInfo>("get_build_info").then(setBuildInfo).catch(() => {});
            }}
          />
        </div>
        {/* ── Installation Management ── */}
        <section className="mb-8">
          <h3 className="text-sm font-semibold text-text-primary uppercase tracking-wider mb-4 flex items-center gap-2">
            <svg className="w-4 h-4 text-mjolnir-gold" fill="none" stroke="currentColor" viewBox="0 0 24 24">
              <path strokeLinecap="round" strokeLinejoin="round" strokeWidth={1.5} d="M9 12l2 2 4-4m5.618-4.016A11.955 11.955 0 0112 2.944a11.955 11.955 0 01-8.618 3.04A12.02 12.02 0 003 9c0 5.591 3.824 10.29 9 11.622 5.176-1.332 9-6.03 9-11.622 0-1.042-.133-2.052-.382-3.016z" />
            </svg>
            Installation Management
          </h3>

          <div className="flex items-center gap-3 mb-4">
            {/* Verify button */}
            <button
              onClick={handleVerify}
              disabled={verifying}
              className="px-4 py-2 rounded-lg text-sm font-medium bg-surface-card border border-border-subtle
                text-text-secondary hover:text-text-primary hover:border-accent-blue/40
                disabled:opacity-50 transition-all duration-150 cursor-pointer"
            >
              {verifying ? (
                <span className="flex items-center gap-2">
                  <span className="w-3 h-3 border-2 border-accent-blue border-t-transparent rounded-full animate-spin" />
                  Verifying…
                </span>
              ) : (
                "🔍 Verify Installation"
              )}
            </button>

            {/* Uninstall button */}
            {!confirmUninstall ? (
              <button
                onClick={() => setConfirmUninstall(true)}
                className="px-4 py-2 rounded-lg text-sm font-medium bg-surface-card border border-border-subtle
                  text-text-secondary hover:text-accent-red hover:border-accent-red/40
                  transition-all duration-150 cursor-pointer"
              >
                🗑 Uninstall Mods
              </button>
            ) : (
              <div className="flex items-center gap-2">
                <span className="text-xs text-accent-red font-medium">Are you sure?</span>
                <button
                  onClick={handleUninstall}
                  disabled={uninstalling}
                  className="px-3 py-1.5 rounded-lg text-xs font-bold bg-accent-red text-white
                    hover:brightness-110 disabled:opacity-50 transition-all duration-150 cursor-pointer"
                >
                  {uninstalling ? "Removing…" : "Yes, Uninstall"}
                </button>
                <button
                  onClick={() => setConfirmUninstall(false)}
                  className="px-3 py-1.5 rounded-lg text-xs font-medium bg-surface-hover text-text-secondary
                    hover:text-text-primary transition-all duration-150 cursor-pointer"
                >
                  Cancel
                </button>
              </div>
            )}
          </div>

          {/* Verify results */}
          {verifyResult && (
            <div
              className={`rounded-xl border p-4 text-sm ${
                verifyResult.failed.length === 0 && verifyResult.missing.length === 0
                  ? "bg-accent-green/8 border-accent-green/30"
                  : "bg-accent-red/8 border-accent-red/30"
              }`}
            >
              <div className="flex items-center gap-2 mb-2">
                {verifyResult.failed.length === 0 && verifyResult.missing.length === 0 ? (
                  <>
                    <svg className="w-5 h-5 text-accent-green" fill="none" stroke="currentColor" viewBox="0 0 24 24">
                      <path strokeLinecap="round" strokeLinejoin="round" strokeWidth={2} d="M5 13l4 4L19 7" />
                    </svg>
                    <span className="font-semibold text-accent-green">
                      All {verifyResult.passed} files verified
                    </span>
                  </>
                ) : (
                  <>
                    <svg className="w-5 h-5 text-accent-red" fill="none" stroke="currentColor" viewBox="0 0 24 24">
                      <path strokeLinecap="round" strokeLinejoin="round" strokeWidth={1.5} d="M12 9v2m0 4h.01m-6.938 4h13.856c1.54 0 2.502-1.667 1.732-2.5L13.732 4.5c-.77-.833-2.694-.833-3.464 0L3.34 16.5c-.77.833.192 2.5 1.732 2.5z" />
                    </svg>
                    <span className="font-semibold text-accent-red">
                      {verifyResult.failed.length + verifyResult.missing.length} issue(s) found
                    </span>
                  </>
                )}
              </div>

              <p className="text-xs text-text-secondary mb-1">
                Checked: {verifyResult.checked} · Passed: {verifyResult.passed}
              </p>

              {verifyResult.missing.length > 0 && (
                <div className="mt-2">
                  <p className="text-xs font-medium text-accent-red mb-1">Missing files:</p>
                  <ul className="text-xs text-text-secondary space-y-0.5 font-mono">
                    {verifyResult.missing.map((f) => (
                      <li key={f}>• {f}</li>
                    ))}
                  </ul>
                </div>
              )}

              {verifyResult.failed.length > 0 && (
                <div className="mt-2">
                  <p className="text-xs font-medium text-accent-red mb-1">Checksum mismatch:</p>
                  <ul className="text-xs text-text-secondary space-y-0.5 font-mono">
                    {verifyResult.failed.map((f) => (
                      <li key={f}>• {f}</li>
                    ))}
                  </ul>
                </div>
              )}
            </div>
          )}

          {verifyError && (
            <div className="rounded-xl border border-accent-red/30 bg-accent-red/8 p-3 text-sm">
              <p className="text-accent-red font-medium text-xs">{verifyError}</p>
            </div>
          )}
        </section>
      </div>

      <section hidden={tab !== "support"}>
        <div className="setting-list mb-6">
          <div className="setting-row">
            <div>Show UE4SS console
              <small>Open the log beside the game next launch. A copy is always saved to <code>ue4ss/UE4SS.log</code>.</small>
            </div>
            <button role="switch" aria-checked={settings.show_ue4ss_console} aria-label="Show UE4SS console"
              onClick={handleConsoleToggle} disabled={consoleSaving || saving || !buildInfo} className="switch shrink-0" />
          </div>
        </div>
        <CrashReports />
      </section>

      {/* ── Build & System Info ── */}
      <section hidden={tab !== "about"}>
        <h3 className="text-sm font-semibold text-text-primary uppercase tracking-wider mb-4 flex items-center gap-2">
          <svg className="w-4 h-4 text-mjolnir-gold" fill="none" stroke="currentColor" viewBox="0 0 24 24">
            <path strokeLinecap="round" strokeLinejoin="round" strokeWidth={1.5} d="M13 16h-1v-4h-1m1-4h.01M21 12a9 9 0 11-18 0 9 9 0 0118 0z" />
          </svg>
          Build &amp; System Info
        </h3>

        {buildInfo ? (
          <div className="rounded-xl border border-border-subtle bg-surface-card overflow-hidden">
            <InfoRow label="Launcher Version" value={`v${buildInfo.launcher_version}`} highlight />
            <InfoRow
              label="Game Detected"
              value={buildInfo.game_found ? "Yes" : "No"}
              valueClass={buildInfo.game_found ? "text-accent-green" : "text-accent-red"}
            />
            <InfoRow label="Install Path" value={buildInfo.install_path ?? "—"} mono />
            <InfoRow
              label="Install Path From"
              value={SOURCE_LABEL[buildInfo.install_source] ?? buildInfo.install_source}
            />
            <InfoRow
              label="UE4SS Status"
              value={buildInfo.ue4ss_installed ? "Installed" : "Not Installed"}
              valueClass={buildInfo.ue4ss_installed ? "text-accent-green" : "text-text-secondary"}
            />
            <InfoRow label="Mods Directory" value={buildInfo.mods_path ?? "—"} mono />
            <InfoRow label="Mods Loaded" value={String(buildInfo.mods_count)} last />
          </div>
        ) : (
          <div className="flex items-center justify-center h-24">
            <div className="w-5 h-5 border-2 border-mjolnir-gold border-t-transparent rounded-full animate-spin" />
          </div>
        )}
        <details className="mt-5 text-sm text-text-secondary">
          <summary className="cursor-pointer">Font and icon licenses</summary>
          {[["Inter", inter], ["Michroma", michroma], ["Lucide", lucide]].map(([name, text]) => (
            <div key={name} className="mt-4">
              <h3 className="font-semibold text-text-primary">{name}</h3>
              <pre className="mt-2 whitespace-pre-wrap break-words select-text text-xs">{text}</pre>
            </div>
          ))}
        </details>
      </section>
    </div>
  );
}

function InfoRow({
  label,
  value,
  mono,
  highlight,
  valueClass,
  last,
}: {
  label: string;
  value: string;
  mono?: boolean;
  highlight?: boolean;
  valueClass?: string;
  last?: boolean;
}) {
  return (
    <div
      className={`flex items-center justify-between px-4 py-3 text-sm ${
        last ? "" : "border-b border-border-subtle/50"
      }`}
    >
      <span className="text-text-secondary shrink-0">{label}</span>
      <span
        className={`ml-3 break-all select-text text-right ${
          highlight
            ? "text-mjolnir-gold font-semibold"
            : valueClass ?? "text-text-primary"
        } ${mono ? "font-mono text-xs" : ""}`}
      >
        {value}
      </span>
    </div>
  );
}
