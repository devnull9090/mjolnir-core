import { useState, useEffect, useCallback, useRef } from "react";
import { invoke } from "@tauri-apps/api/core";
import { open } from "@tauri-apps/plugin-dialog";
import GameLocation from "./GameLocation";
import CrashReports from "./CrashReports";

interface LauncherSettings {
  launch_method: "steam" | "steam_protected" | "gamepass" | "exe";
  custom_exe_path: string | null;
  install_path: string | null;
  show_ue4ss_console: boolean;
  skip_intro: boolean;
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

export default function Settings() {
  const [settings, setSettings] = useState<LauncherSettings>({
    launch_method: "steam",
    custom_exe_path: null,
    install_path: null,
    show_ue4ss_console: false,
    skip_intro: true,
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
      console.error("Failed to load settings:", err);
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
      console.error("File dialog error:", err);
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
    <div className="max-w-2xl">
      <h2 className="text-xl font-bold text-text-primary mb-1">Settings</h2>
      <p className="text-sm text-text-secondary mb-8">
        Configure how MJOLNIR launches your game and view system info.
      </p>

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

      <hr className="border-border-subtle mb-8" />

      {/* ── Launch Configuration ── */}
      <section className="mb-8">
        <h3 className="text-sm font-semibold text-text-primary uppercase tracking-wider mb-4 flex items-center gap-2">
          <svg className="w-4 h-4 text-mjolnir-gold" fill="none" stroke="currentColor" viewBox="0 0 24 24">
            <path strokeLinecap="round" strokeLinejoin="round" strokeWidth={1.5} d="M14.752 11.168l-3.197-2.132A1 1 0 0010 9.87v4.263a1 1 0 001.555.832l3.197-2.132a1 1 0 000-1.664z" />
            <path strokeLinecap="round" strokeLinejoin="round" strokeWidth={1.5} d="M21 12a9 9 0 11-18 0 9 9 0 0118 0z" />
          </svg>
          Launch Configuration
        </h3>

        <div className="space-y-3" onChangeCapture={() => { launchEdited.current = true; }}>
          {/* Steam option */}
          <label
            className={`flex items-start gap-3 p-4 rounded-xl border cursor-pointer transition-all duration-200
              ${viaSteam
                ? "bg-surface-card border-mjolnir-gold/40 shadow-sm shadow-mjolnir-gold/5"
                : "bg-surface-primary border-border-subtle hover:border-border-subtle/80"
              }`}
          >
            <input
              type="radio"
              name="launch_method"
              value="steam_protected"
              checked={viaSteam}
              onChange={() => setSettings((prev) => ({ ...prev, launch_method: "steam_protected" }))}
              className="mt-0.5 accent-mjolnir-gold"
            />
            <div>
              <span className="text-sm font-medium text-text-primary">Launch via Steam</span>
              <p className="text-xs text-text-secondary mt-0.5">
                Use Steam for protected play on CU5. Set aside mods on Home before launching.
              </p>
            </div>
          </label>

          {/* Game Pass option */}
          <label
            className={`flex items-start gap-3 p-4 rounded-xl border cursor-pointer transition-all duration-200
              ${settings.launch_method === "gamepass"
                ? "bg-surface-card border-mjolnir-gold/40 shadow-sm shadow-mjolnir-gold/5"
                : "bg-surface-primary border-border-subtle hover:border-border-subtle/80"
              }`}
          >
            <input
              type="radio"
              name="launch_method"
              value="gamepass"
              checked={settings.launch_method === "gamepass"}
              onChange={() => setSettings((prev) => ({ ...prev, launch_method: "gamepass" }))}
              className="mt-0.5 accent-mjolnir-gold"
            />
            <div>
              <span className="text-sm font-medium text-text-primary">Launch via Game Pass</span>
              <p className="text-xs text-text-secondary mt-0.5">
                Launches via Xbox app — for PC Game Pass / Microsoft Store users
              </p>
            </div>
          </label>

          {/* Direct EXE option */}
          <label
            className={`flex items-start gap-3 p-4 rounded-xl border cursor-pointer transition-all duration-200
              ${settings.launch_method === "exe"
                ? "bg-surface-card border-mjolnir-gold/40 shadow-sm shadow-mjolnir-gold/5"
                : "bg-surface-primary border-border-subtle hover:border-border-subtle/80"
              }`}
          >
            <input
              type="radio"
              name="launch_method"
              value="exe"
              checked={settings.launch_method === "exe"}
              onChange={() => setSettings((prev) => ({ ...prev, launch_method: "exe" }))}
              className="mt-0.5 accent-mjolnir-gold"
            />
            <div className="flex-1">
              <span className="text-sm font-medium text-text-primary">Launch EXE directly</span>
              <p className="text-xs text-text-secondary mt-0.5">
                Default for Steam on CU5. MJOLNIR starts Steam for sign-in and runs the game with{" "}
                <code>-noeac</code> for MJOLNIR lobbies and solo mods. Leave the path blank to use the
                detected game.
              </p>
            </div>
          </label>

          {/* EXE path input */}
          {settings.launch_method === "exe" && (
            <div className="ml-7 mt-1 flex items-center gap-2">
              <input
                type="text"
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

        {/* Save button */}
        <div className="mt-5 flex items-center gap-3">
          <button
            onClick={handleSave}
            disabled={saving}
            className="px-5 py-2.5 rounded-lg text-sm font-bold tracking-wide
              bg-gradient-to-r from-mjolnir-gold to-mjolnir-gold-dim text-surface-primary
              hover:brightness-110 active:brightness-90 disabled:opacity-50
              transition-all duration-150 cursor-pointer
              shadow-md shadow-mjolnir-gold/15"
          >
            {saving ? "Saving…" : "Save Settings"}
          </button>
          {saved && (
            <span className="text-xs text-accent-green font-medium animate-pulse">
              ✓ Settings saved
            </span>
          )}
          {error && (
            <span className="text-xs text-accent-red font-medium">{error}</span>
          )}
        </div>
      </section>

      <hr className="border-border-subtle mb-8" />

      {/* ── Troubleshooting ── */}
      <section className="mb-8">
        <h3 className="text-sm font-semibold text-text-primary uppercase tracking-wider mb-4 flex items-center gap-2">
          <svg className="w-4 h-4 text-mjolnir-gold" fill="none" stroke="currentColor" viewBox="0 0 24 24">
            <path strokeLinecap="round" strokeLinejoin="round" strokeWidth={1.5} d="M8 9l3 3-3 3m5 0h3M5 20h14a2 2 0 002-2V6a2 2 0 00-2-2H5a2 2 0 00-2 2v12a2 2 0 002 2z" />
          </svg>
          Troubleshooting
        </h3>

        <div className="flex items-start justify-between gap-4 p-4 rounded-xl border border-border-subtle bg-surface-primary">
          <div>
            <span className="text-sm font-medium text-text-primary">Show UE4SS console</span>
            <p className="text-xs text-text-secondary mt-0.5">
              Opens a log window beside the game while it runs. Useful when writing mods or
              reporting a problem; the same log is always saved to{" "}
              <code className="text-[11px] bg-surface-hover px-1 py-0.5 rounded">ue4ss/UE4SS.log</code>.
              Takes effect the next time the game starts.
            </p>
            {consoleError && (
              <p className="text-xs text-accent-red font-medium mt-2">{consoleError}</p>
            )}
          </div>
          <button
            role="switch"
            aria-checked={settings.show_ue4ss_console}
            aria-label="Show UE4SS console"
            onClick={handleConsoleToggle}
            disabled={consoleSaving}
            className={`relative w-11 h-6 rounded-full transition-colors duration-200 cursor-pointer shrink-0 disabled:opacity-50
              ${settings.show_ue4ss_console ? "bg-accent-green" : "bg-border-subtle"}`}
          >
            <span
              className={`absolute top-0.5 left-0.5 w-5 h-5 bg-white rounded-full shadow-md transition-transform duration-200
                ${settings.show_ue4ss_console ? "translate-x-5" : "translate-x-0"}`}
            />
          </button>
        </div>

        <div className="flex items-start justify-between gap-4 p-4 rounded-xl border border-border-subtle bg-surface-primary mt-3">
          <div>
            <span className="text-sm font-medium text-text-primary">Skip intro videos</span>
            <p className="text-xs text-text-secondary mt-0.5">
              Goes straight to the main menu, about 20 seconds sooner, by setting the start-up logo
              movie aside. Turn it off to see the logos again. Takes effect the next time the game
              starts.
            </p>
          </div>
          <button
            role="switch"
            aria-checked={settings.skip_intro}
            aria-label="Skip intro videos"
            onClick={handleIntroToggle}
            disabled={consoleSaving}
            className={`relative w-11 h-6 rounded-full transition-colors duration-200 cursor-pointer shrink-0 disabled:opacity-50
              ${settings.skip_intro ? "bg-accent-green" : "bg-border-subtle"}`}
          >
            <span
              className={`absolute top-0.5 left-0.5 w-5 h-5 bg-white rounded-full shadow-md transition-transform duration-200
                ${settings.skip_intro ? "translate-x-5" : "translate-x-0"}`}
            />
          </button>
        </div>
      </section>

      <hr className="border-border-subtle mb-8" />

      <CrashReports />

      <hr className="border-border-subtle mb-8" />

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

      <hr className="border-border-subtle mb-8" />

      {/* ── Build & System Info ── */}
      <section>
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
      <span className="text-text-secondary">{label}</span>
      <span
        className={`${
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
