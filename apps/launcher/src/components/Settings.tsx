import { useState, useEffect, useCallback } from "react";
import { invoke } from "@tauri-apps/api/core";
import { Folder, Info, Languages, LifeBuoy, Play } from "lucide-react";
import { ErrorNote } from "@mjolnir/hub-kit";
import Sections from "./Sections";
import inter from "@fontsource-variable/inter/LICENSE?raw";
import michroma from "@fontsource/michroma/LICENSE?raw";
// Lucide's package exports omit the license file.
import lucide from "../../node_modules/lucide-react/LICENSE?raw";
import GameLocation from "./GameLocation";
import CrashReports from "./CrashReports";
import LaunchMethod from "./LaunchMethod";
import { verificationError, verificationFiles } from "../launch/errors";
import { languages, plural, rich, setLanguage, t, useLanguageChoice } from "../i18n";

interface LauncherSettings {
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
  get manual() { return t("shell.settings.manual", "Set manually"); },
  env: "MJOLNIR_GAME_DIR",
  get auto() { return t("shell.settings.detected", "Detected"); },
  none: "—",
};

interface VerifyResult {
  checked: number;
  passed: number;
  failed: string[];
  missing: string[];
}

export type SettingsTab = "launch" | "install" | "support" | "about";

function LanguageSetting() {
  const value = useLanguageChoice();
  const [unsaved, setUnsaved] = useState(false);
  return (
    <div className="setting-list mb-4">
      <div className="setting-row flex-wrap">
        <div className="flex-1 min-w-48">
          <label htmlFor="launcher-language" className="inline-flex items-center gap-2">
            <Languages size={16} aria-hidden />
            {t("shell.language", "Launcher language")}
          </label>
          <small>{t("shell.language_help", "Changes the launcher immediately. In-game text follows Halo by default.")}</small>
          {unsaved && <small role="status">{t("shell.language_unsaved", "Could not save this choice. It applies until you close the launcher.")}</small>}
        </div>
        <select id="launcher-language" className="field" value={value}
          onChange={event => setUnsaved(!setLanguage(event.currentTarget.value))}>
          <option value="auto">{t("shell.automatic", "Use system language")}</option>
          {Object.entries(languages).map(([id, name]) => <option value={id} key={id} lang={id}>{name}</option>)}
        </select>
      </div>
    </div>
  );
}

export default function Settings({ tab, onTab, onModsChanged }: {
  tab: SettingsTab;
  onTab: (next: SettingsTab) => void;
  onModsChanged: () => Promise<void>;
}) {
  const [settings, setSettings] = useState<LauncherSettings>({
    show_ue4ss_console: false,
    skip_intro: true,
    keep_shader_cache: true,
  });
  const [buildInfo, setBuildInfo] = useState<BuildInfo | null>(null);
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
  useEffect(() => {
    if (tab !== "install") setConfirmUninstall(false);
  }, [tab]);

  const loadData = useCallback(async () => {
    try {
      const [s, b] = await Promise.all([
        invoke<LauncherSettings>("get_settings"),
        invoke<BuildInfo>("get_build_info"),
      ]);
      setSettings(s);
      setBuildInfo(b);
    } catch (err) {
      setError(String(err));
    }
  }, []);

  useEffect(() => {
    loadData();
  }, [loadData]);

  // Saved on its own, straight away, so it also holds when the game is
  // started from Steam.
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
      void onModsChanged();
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
        <h1 className="page-title">{t("shell.settings.title", "Launcher settings")}</h1>
        {buildInfo && <span className="text-xs text-text-secondary">MJOLNIR v{buildInfo.launcher_version}</span>}
      </div>
      <Sections<SettingsTab>
        label={t("shell.settings.title", "Launcher settings")} value={tab}
        onSelect={(next) => { onTab(next); setConfirmUninstall(false); }}
        options={[
          { id: "launch", label: t("shell.settings.launch", "Launch"), icon: Play },
          { id: "install", label: t("shell.settings.install", "Installation"), icon: Folder },
          { id: "support", label: t("shell.settings.support", "Support"), icon: LifeBuoy },
          { id: "about", label: t("shell.settings.about", "About"), icon: Info },
        ]}
      />
      {error && <ErrorNote>{verificationError(error)}</ErrorNote>}
      {consoleError && <ErrorNote>{verificationError(consoleError)}</ErrorNote>}

      <section hidden={tab !== "launch"}>
        <LanguageSetting />
        <LaunchMethod shown={tab === "launch"} onInstallation={() => onTab("install")} onChanged={() => { void loadData(); void onModsChanged(); }} />
        <div className="setting-list">
          <div className="setting-row">
            <div>{t("shell.settings.skip", "Skip intro videos")}<small>{t("shell.settings.skip_info", "Open the main menu directly. This setting saves immediately.")}</small></div>
            <button role="switch" aria-checked={settings.skip_intro} aria-label={t("shell.settings.skip", "Skip intro videos")}
              onClick={handleIntroToggle} disabled={consoleSaving || !buildInfo} className="switch shrink-0" />
          </div>
          <div className="setting-row">
            <div>{t("shell.settings.keep", "Keep shaders between launches")}<small>{t("shell.settings.keep_info", "Stop CU5 from rebuilding every shader each time it starts. Applies from the next start of the game, including from Steam.")}</small></div>
            <button role="switch" aria-checked={settings.keep_shader_cache} aria-label={t("shell.settings.keep", "Keep shaders between launches")}
              onClick={handleShaderCacheToggle} disabled={consoleSaving || !buildInfo} className="switch shrink-0" />
          </div>
        </div>
      </section>

      <div hidden={tab !== "install"}>
        {/* ── Game Location ── */}
        <div className="mb-8">
          <GameLocation
            onChanged={() => { void loadData(); void onModsChanged(); }}
          />
        </div>
        {/* ── Installation Management ── */}
        <section className="mb-8">
          <h3 className="text-sm font-semibold text-text-primary uppercase tracking-wider mb-4 flex items-center gap-2">
            <svg className="w-4 h-4 text-mjolnir-gold" fill="none" stroke="currentColor" viewBox="0 0 24 24">
              <path strokeLinecap="round" strokeLinejoin="round" strokeWidth={1.5} d="M9 12l2 2 4-4m5.618-4.016A11.955 11.955 0 0112 2.944a11.955 11.955 0 01-8.618 3.04A12.02 12.02 0 003 9c0 5.591 3.824 10.29 9 11.622 5.176-1.332 9-6.03 9-11.622 0-1.042-.133-2.052-.382-3.016z" />
            </svg>
            {t("shell.settings.manage", "Installation Management")}
          </h3>

          <div className="flex flex-wrap items-center gap-3 mb-4">
            {/* Verify button */}
            <button
              onClick={handleVerify}
              disabled={verifying}
              className="px-4 py-2 rounded-lg text-sm font-medium bg-surface-card border border-border-subtle
                text-text-secondary hover:text-text-primary hover:border-accent-blue/40
                disabled:opacity-50 transition-all duration-150 cursor-pointer"
            >
              {verifying ? (
                <span className="flex flex-wrap items-center gap-2">
                  <span className="w-3 h-3 border-2 border-accent-blue border-t-transparent rounded-full animate-spin" />
                  {t("shell.settings.verifying", "Verifying…")}
                </span>
              ) : (
                t("shell.settings.verify", "🔍 Verify Installation")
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
                {t("shell.settings.uninstall", "🗑 Uninstall Mods")}
              </button>
            ) : (
              <div className="flex flex-wrap items-center gap-2">
                <span className="text-xs text-accent-red font-medium">{t("shell.settings.confirm", "Are you sure?")}</span>
                <button
                  onClick={handleUninstall}
                  disabled={uninstalling}
                  className="px-3 py-1.5 rounded-lg text-xs font-bold bg-accent-red text-white
                    hover:brightness-110 disabled:opacity-50 transition-all duration-150 cursor-pointer"
                >
                  {uninstalling ? t("shell.settings.removing", "Removing…") : t("shell.settings.yes_uninstall", "Yes, Uninstall")}
                </button>
                <button
                  onClick={() => setConfirmUninstall(false)}
                  className="px-3 py-1.5 rounded-lg text-xs font-medium bg-surface-hover text-text-secondary
                    hover:text-text-primary transition-all duration-150 cursor-pointer"
                >
                  {t("shell.settings.cancel", "Cancel")}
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
                      {plural("shell.settings.passed", verifyResult.passed, "{count} file verified", "All {count} files verified")}
                    </span>
                  </>
                ) : (
                  <>
                    <svg className="w-5 h-5 text-accent-red" fill="none" stroke="currentColor" viewBox="0 0 24 24">
                      <path strokeLinecap="round" strokeLinejoin="round" strokeWidth={1.5} d="M12 9v2m0 4h.01m-6.938 4h13.856c1.54 0 2.502-1.667 1.732-2.5L13.732 4.5c-.77-.833-2.694-.833-3.464 0L3.34 16.5c-.77.833.192 2.5 1.732 2.5z" />
                    </svg>
                    <span className="font-semibold text-accent-red">
                      {plural("shell.settings.issues", verifyResult.failed.length + verifyResult.missing.length,
                        "{count} issue found", "{count} issues found")}
                    </span>
                  </>
                )}
              </div>

              <p className="text-xs text-text-secondary mb-1">
                {t("shell.settings.checked", "Checked: {checked} · Passed: {passed}", { checked: verifyResult.checked, passed: verifyResult.passed })}
              </p>

              {verifyResult.missing.length > 0 && (
                <div className="mt-2">
                  <p className="text-xs font-medium text-accent-red mb-1">{t("shell.settings.missing_files", "Missing files:")}</p>
                  <ul className="text-xs text-text-secondary space-y-0.5 font-mono break-all">
                    {verifyResult.missing.map((f) => (
                      <li key={f}>• {f}</li>
                    ))}
                  </ul>
                </div>
              )}

              {verifyResult.failed.length > 0 && (
                <div className="mt-2">
                  <p className="text-xs font-medium text-accent-red mb-1">{t("shell.settings.checksum", "Checksum mismatch:")}</p>
                  <ul className="text-xs text-text-secondary space-y-0.5 font-mono break-all">
                    {verifyResult.failed.map((f) => (
                      <li key={f}>• {verificationFiles(f)}</li>
                    ))}
                  </ul>
                </div>
              )}
            </div>
          )}

          {verifyError && (
            <div className="rounded-xl border border-accent-red/30 bg-accent-red/8 p-3 text-sm">
              <p role="alert" className="text-accent-red font-medium text-xs break-words">{verificationError(verifyError)}</p>
            </div>
          )}
        </section>
      </div>

      <section hidden={tab !== "support"}>
        <div className="setting-list mb-6">
          <div className="setting-row">
            <div>{t("shell.settings.console", "Show UE4SS console")}
              <small>{rich("shell.settings.log", "Open the log beside the game next launch. A copy is always saved to {path}.", { path: <code>ue4ss/UE4SS.log</code> })}</small>
            </div>
            <button role="switch" aria-checked={settings.show_ue4ss_console} aria-label={t("shell.settings.console", "Show UE4SS console")}
              onClick={handleConsoleToggle} disabled={consoleSaving || !buildInfo} className="switch shrink-0" />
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
          {t("shell.settings.system", "Build & System Info")}
        </h3>

        {buildInfo ? (
          <div className="rounded-xl border border-border-subtle bg-surface-card overflow-hidden">
            <InfoRow label={t("shell.settings.version", "Launcher Version")} value={`v${buildInfo.launcher_version}`} highlight />
            <InfoRow
              label={t("shell.settings.detected_game", "Game Detected")}
              value={buildInfo.game_found ? t("shell.settings.yes", "Yes") : t("shell.settings.no", "No")}
              valueClass={buildInfo.game_found ? "text-accent-green" : "text-accent-red"}
            />
            <InfoRow label={t("shell.settings.path", "Install Path")} value={buildInfo.install_path ?? "—"} mono />
            <InfoRow
              label={t("shell.settings.from", "Install Path From")}
              value={SOURCE_LABEL[buildInfo.install_source] ?? buildInfo.install_source}
            />
            <InfoRow
              label={t("shell.settings.ue4ss", "UE4SS Status")}
              value={buildInfo.ue4ss_installed ? t("shell.settings.installed", "Installed") : t("shell.settings.not_installed", "Not Installed")}
              valueClass={buildInfo.ue4ss_installed ? "text-accent-green" : "text-text-secondary"}
            />
            <InfoRow label={t("shell.settings.directory", "Mods Directory")} value={buildInfo.mods_path ?? "—"} mono />
            <InfoRow label={t("shell.settings.loaded", "Mods Loaded")} value={String(buildInfo.mods_count)} last />
          </div>
        ) : (
          <div className="flex items-center justify-center h-24">
            <div className="w-5 h-5 border-2 border-mjolnir-gold border-t-transparent rounded-full animate-spin" />
          </div>
        )}
        <details className="mt-5 text-sm text-text-secondary">
          <summary className="cursor-pointer">{t("shell.settings.licenses", "Font and icon licenses")}</summary>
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
