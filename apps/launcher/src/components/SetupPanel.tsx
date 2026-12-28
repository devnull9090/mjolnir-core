import { rich, t } from "../i18n";
import { useState, useEffect } from "react";
import { invoke } from "@tauri-apps/api/core";
import { listen, UnlistenFn } from "@tauri-apps/api/event";
import { verificationError } from "../launch/preflight";
import { codeModSummary } from "./mod-settings/labels";
import GameLocation, { type InstallStatus } from "./GameLocation";

interface InstallProgress {
  stage: string;
  message: string;
  percent: number;
}

interface CodeModRow {
  id: string;
  summary: string;
  default: boolean;
}

/** Fixed part of the bundle. The mods after it come from the signed set. */
function runtimeItems() {
  return [
    { name: "UE4SS 3.0.1 (experimental d0107f63)", desc: t("shell.setup.framework", "Unreal Engine scripting framework") },
    { name: t("shell.setup.signatures", "AOB Signatures"), desc: t("shell.setup.patterns", "HCE-specific memory patterns") },
  ];
}

// Translate only the fixed portions emitted by install_modpack. The
// filenames, paths and installed mod IDs are the original native values.
function installMessage(message: string): string {
  switch (message) {
    case "Starting installation...": return t("shell.setup.starting", "Starting installation...");
    case "Fetching runtime manifest...": return t("shell.setup.manifest", "Fetching runtime manifest...");
    case "Verifying manifest signature...": return t("shell.setup.signature", "Verifying manifest signature...");
    case "Downloading runtime...": return t("shell.setup.downloading", "Downloading runtime...");
    case "Download complete.": return t("shell.setup.downloaded", "Download complete.");
    case "Extracting runtime...": return t("shell.setup.extracting", "Extracting runtime...");
    case "Extraction complete.": return t("shell.setup.extracted", "Extraction complete.");
    case "Verifying file integrity...": return t("shell.setup.verifying", "Verifying file integrity...");
    case "Installing default mods...": return t("shell.setup.installing", "Installing default mods...");
  }
  const amount = message.match(/^Downloading\.\.\. ([\d.]+ MB \/ [\d.]+ MB)$/);
  if (amount) return t("shell.setup.amount", "Downloading... {progress}", { progress: amount[1] });
  if (message.startsWith("Extracting: ")) return t("shell.setup.path", "Extracting: {path}", { path: message.slice("Extracting: ".length) });
  if (message.startsWith("Checking: ")) return t("shell.setup.check", "Checking: {path}", { path: message.slice("Checking: ".length) });
  const done = message.match(/^(Installation complete[!.] .+?\.)(?: (?:Installed (.+)\.|(Default mods could not be installed — add them from My Mods\.)))?$/);
  if (!done) return message;
  const files = done[1].match(/^Installation complete\. Kept your (\d+) existing config files\.$/);
  const kept = done[1].match(/^Installation complete\. Kept your (.+)\.$/);
  const note = files ? t("shell.setup.kept_many", "Installation complete. Kept your {count} existing config files.", { count: files[1] })
    : kept ? t("shell.setup.kept", "Installation complete. Kept your {file}.", { file: kept[1] })
    : done[1] === "Installation complete! All files verified." ? t("shell.setup.verified", "Installation complete! All files verified.")
    : done[1];
  if (done[2]) return note + " " + t("shell.setup.added", "Installed {mods}.", { mods: done[2] });
  if (done[3]) return note + " " + t("shell.setup.partial", "Default mods could not be installed — add them from My Mods.");
  return note;
}

interface SetupPanelProps {
  installStatus: InstallStatus;
  onInstallComplete: () => void;
}

export default function SetupPanel({ installStatus, onInstallComplete }: SetupPanelProps) {
  const [installing, setInstalling] = useState(false);
  const [progress, setProgress] = useState<InstallProgress | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [done, setDone] = useState(false);
  const [defaults, setDefaults] = useState<CodeModRow[] | null>(null);

  // What setup installs is a question the signed set answers, so ask it rather
  // than keeping a second copy here. This list used to be hardcoded, and named
  // five mods that setup had stopped installing entirely.
  useEffect(() => {
    invoke<{ mods: CodeModRow[] }>("code_mods_status")
      .then((s) => setDefaults(s.mods.filter((m) => m.default)))
      .catch(() => setDefaults(null));
  }, []);

  useEffect(() => {
    let unlisten: UnlistenFn | null = null;

    listen<InstallProgress>("install-progress", (event) => {
      setProgress(event.payload);
      if (event.payload.stage === "done") {
        setDone(true);
        setInstalling(false);
      }
    }).then((fn) => {
      unlisten = fn;
    });

    return () => {
      if (unlisten) unlisten();
    };
  }, []);

  const handleInstall = async () => {
    setInstalling(true);
    setError(null);
    setDone(false);
    setProgress({ stage: "downloading", message: "Starting installation...", percent: 0 });

    try {
      await invoke("install_modpack");
      // Progress events will handle the UI updates
      setTimeout(() => onInstallComplete(), 1500);
    } catch (err) {
      setError(String(err));
      setInstalling(false);
    }
  };

  if (!installStatus.game_found) {
    return (
      <div className="flex flex-col items-center h-full overflow-y-auto text-center px-8 py-10">
        <div className="w-20 h-20 rounded-2xl bg-accent-red/10 border border-accent-red/30 flex items-center justify-center mb-6">
          <svg className="w-10 h-10 text-accent-red" fill="none" stroke="currentColor" viewBox="0 0 24 24">
            <path strokeLinecap="round" strokeLinejoin="round" strokeWidth={1.5} d="M12 9v2m0 4h.01m-6.938 4h13.856c1.54 0 2.502-1.667 1.732-2.5L13.732 4.5c-.77-.833-2.694-.833-3.464 0L3.34 16.5c-.77.833.192 2.5 1.732 2.5z" />
          </svg>
        </div>
        <h2 className="text-xl font-bold text-text-primary mb-2">{t("shell.setup.missing", "Game Not Found")}</h2>
        <p className="text-sm text-text-secondary max-w-md mb-6">
          {rich("shell.setup.locate", "Could not detect {game} in any of the usual places. If it is installed somewhere else — another drive, a moved folder — point MJOLNIR at it below. Otherwise install it first, then relaunch MJOLNIR.", {
            game: <strong>Halo Campaign Evolved</strong>,
          })}
        </p>
        <a
          href="https://store.steampowered.com/app/2806050/Halo_Campaign_Evolved/"
          target="_blank"
          rel="noopener noreferrer"
          className="px-5 py-2.5 rounded-lg text-sm font-medium bg-accent-blue/15 border border-accent-blue/30 text-accent-blue
            hover:bg-accent-blue/25 transition-all duration-150 mb-8"
        >
          {t("shell.setup.steam", "View on Steam →")}
        </a>

        {/* The way out of the dead end this screen used to be. */}
        <div className="w-full max-w-xl border-t border-border-subtle pt-8">
          <GameLocation onChanged={(status) => status.game_found && onInstallComplete()} />
        </div>
      </div>
    );
  }

  return (
    <div className="flex flex-col items-center justify-center h-full text-center px-8">
      {/* Icon */}
      <div className="w-20 h-20 rounded-2xl bg-mjolnir-gold/10 border border-mjolnir-gold/30 flex items-center justify-center mb-6">
        <svg className="w-10 h-10 text-mjolnir-gold" fill="none" stroke="currentColor" viewBox="0 0 24 24">
          <path strokeLinecap="round" strokeLinejoin="round" strokeWidth={1.5} d="M4 16v1a3 3 0 003 3h10a3 3 0 003-3v-1m-4-4l-4 4m0 0l-4-4m4 4V4" />
        </svg>
      </div>

      {/* Title */}
      <h2 className="text-xl font-bold text-text-primary mb-2">{t("shell.setup.title", "Set Up MJOLNIR Mods")}</h2>
      <p className="text-sm text-text-secondary max-w-lg mb-2">
        {t("shell.setup.required", "UE4SS and MJOLNIR mods are not installed yet. Click below to download and install the modding framework — UE4SS, the signature overrides tuned for this game, and the mods a MJOLNIR install needs to do anything.")}
      </p>

      {(installStatus.binaries_path ?? installStatus.install_path) && (
        <p className="text-xs text-text-secondary mb-6 font-mono opacity-60 break-all">
          {t("shell.setup.target", "Target: {path}", { path: (installStatus.binaries_path ?? `${installStatus.install_path}\\Meteorite\\Binaries\\Win64`) + "\\" })}
        </p>
      )}

      {/* Progress bar */}
      {(installing || done) && progress && (
        <div className="w-full max-w-md mb-6">
          {/* Bar */}
          <div className="w-full h-2.5 rounded-full bg-surface-hover overflow-hidden mb-2">
            <div
              className={`h-full rounded-full transition-all duration-300 ease-out ${
                done ? "bg-accent-green" : "bg-gradient-to-r from-mjolnir-gold to-mjolnir-gold-dim"
              }`}
              style={{ width: `${Math.min(progress.percent, 100)}%` }}
            />
          </div>

          {/* Stage label */}
          <div className="flex items-center justify-between text-xs">
            <span className="text-text-secondary break-words max-w-[80%]">{installMessage(progress.message)}</span>
            <span className={`font-semibold ${done ? "text-accent-green" : "text-mjolnir-gold"}`}>
              {Math.round(progress.percent)}%
            </span>
          </div>
        </div>
      )}

      {/* Error */}
      {error && (
        <div className="w-full max-w-md mb-6 p-3 rounded-xl bg-accent-red/10 border border-accent-red/30 text-sm text-left">
          <p className="font-semibold text-accent-red mb-1">{t("shell.setup.failed", "Installation Failed")}</p>
          <p className="text-text-secondary text-xs break-all">{verificationError(error)}</p>
        </div>
      )}

      {/* Install button */}
      {!installing && !done && (
        <button
          onClick={handleInstall}
          className="px-8 py-3 rounded-xl text-sm font-bold tracking-wide uppercase
            bg-gradient-to-r from-mjolnir-gold to-mjolnir-gold-dim text-surface-primary
            hover:brightness-110 active:brightness-90
            transition-all duration-150 cursor-pointer
            shadow-lg shadow-mjolnir-gold/20"
        >
          {t("shell.setup.install", "⬇ Install MJOLNIR Mods")}
        </button>
      )}

      {/* Done message */}
      {done && (
        <div className="flex items-center gap-2 text-accent-green font-semibold text-sm">
          <svg className="w-5 h-5" fill="none" stroke="currentColor" viewBox="0 0 24 24">
            <path strokeLinecap="round" strokeLinejoin="round" strokeWidth={2} d="M5 13l4 4L19 7" />
          </svg>
          {t("shell.setup.done", "Installation complete! Loading mods...")}
        </div>
      )}

      {/* What gets installed */}
      {!installing && !done && (
        <div className="mt-8 w-full max-w-md text-left">
          <p className="text-xs text-text-secondary uppercase tracking-wider mb-3 font-semibold">
            {t("shell.setup.contents", "What gets installed")}
          </p>
          <div className="space-y-2">
            {[
              ...runtimeItems(),
              ...(defaults ?? []).map((m) => ({ name: m.id, desc: codeModSummary(m.id, m.summary) })),
            ].map((item) => (
              <div
                key={item.name}
                className="flex items-center gap-3 p-2.5 rounded-lg bg-surface-card/50 border border-border-subtle/50"
              >
                <div className="w-1.5 h-1.5 rounded-full bg-mjolnir-gold flex-shrink-0" />
                <div>
                  <span className="text-xs font-medium text-text-primary">{item.name}</span>
                  <span className="text-xs text-text-secondary ml-2">{item.desc}</span>
                </div>
              </div>
            ))}
          </div>
          <p className="text-xs text-text-secondary mt-3">
            {t("shell.setup.extras", "Everything else in the signed set — the developer, diagnostic and experimental mods — is left off. You can install any of it from My Mods afterwards.")}
          </p>
        </div>
      )}
    </div>
  );
}
