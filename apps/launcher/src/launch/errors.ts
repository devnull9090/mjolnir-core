import { multiplayerMessage } from "../components/MultiplayerNotice";
import { knownText, t } from "../i18n";

// verify_runtime and install_modpack append these suffixes to disk paths.
export function verificationFiles(files: string): string {
  return files.replace(/(?<= )\((read error|missing)\)(?=, |$)/g, (_, issue) =>
    issue === "missing" ? t("launch.file_missing", "(missing)") : t("launch.file_read", "(read error)"));
}

// Tauri returns English strings. Match only launch and installer diagnostics
// produced by lib.rs, preflight.rs, unsupported.rs and eac.rs. Keep paths,
// mod identifiers, OS errors and other unrecognized output untouched.
export function verificationError(message: string): string {
  switch (message) {
    case "Could not check the game folder.":
      return t("launch.folder_failed", "Could not check the game folder.");
    case "Cannot verify linked UE4SS mods.":
      return t("launch.linked", "Cannot verify linked UE4SS mods.");
    case "Cannot verify a linked game folder or file":
      return t("launch.linked_folder", "Cannot verify a linked game folder or file");
    case "Single-player mods are active. Close Halo and start it again with those mods set aside.":
      return t("launch.running_mods", "Single-player mods are active. Close Halo and start it again with those mods set aside.");
    case "Close Halo before setting mods aside.":
      return t("launch.close_aside", "Close Halo before setting mods aside.");
    case "Mods changed during launch. Please try again.":
      return t("launch.mods_changed", "Mods changed during launch. Please try again.");
    case "Halo: Campaign Evolved was not found on this PC. Choose its folder in Launcher settings → Installation.":
      return t("launch.halo_missing", "Halo: Campaign Evolved was not found on this PC. Choose its folder in Launcher settings → Installation.");
    case "The Xbox app's id could not be read.":
      return t("launch.xbox_id", "The Xbox app's id could not be read.");
    case "The Xbox app's game exe was not found.":
      return t("launch.xbox_exe", "The Xbox app's game exe was not found.");
    case "Windows did not start the Xbox app's copy of the game in time. Open the Xbox app, check the game there, then try again.":
      return t("launch.xbox_timeout", "Windows did not start the Xbox app's copy of the game in time. Open the Xbox app, check the game there, then try again.");
    case "Choose HaloCampaignEvolved.exe instead. For protected play, stop using a specific EXE and set aside your mods.":
      return t("launch.protected_exe", "Choose HaloCampaignEvolved.exe instead. For protected play, stop using a specific EXE and set aside your mods.");
    case "The Armory requires modded play with UE4SS enabled.":
      return t("launch.armory_mods", "The Armory requires modded play with UE4SS enabled.");
    case "Error: No launcher update was found to install.":
      return t("launch.no_launcher_update", "Error: No launcher update was found to install.");
    case "no version in the answer":
      return t("launch.no_version", "no version in the answer");
    case "the signed code-mod set does not verify":
      return t("launch.unsigned", "the signed code-mod set does not verify");
    case "The mods manifest signature does not verify against this launcher's key. Refusing to install anything from it.":
      return t("launch.signature", "The mods manifest signature does not verify against this launcher's key. Refusing to install anything from it.");
    case "The runtime manifest signature does not verify against this launcher's key. Refusing to install anything from it.":
      return t("launch.runtime_signature", "The runtime manifest signature does not verify against this launcher's key. Refusing to install anything from it.");
    case "Close Halo before installing MJOLNIR.":
      return t("launch.close_install", "Close Halo before installing MJOLNIR.");
    case "UE4SS is not installed. Install the modpack first.":
      return t("launch.ue_missing", "UE4SS is not installed. Install the modpack first.");
    case "Game not found. Install Halo Campaign Evolved (Steam or the Xbox app) first, or set its folder in Settings.":
      return t("launch.no_install", "Game not found. Install Halo Campaign Evolved (Steam or the Xbox app) first, or set its folder in Settings.");
    case "UE4SS folder missing.":
      return t("launch.ue_folder_missing", "UE4SS folder missing.");
    case "No manifest found. Install the modpack first, or reinstall to generate a manifest.":
      return t("launch.no_manifest", "No manifest found. Install the modpack first, or reinstall to generate a manifest.");
  }

  const split = message.indexOf(": ");
  if (split !== -1) {
    const reason = message.slice(split + 2);
    switch (message.slice(0, split)) {
      case "Failed to disable modpack":
        return t("launch.disable_modpack", "Failed to disable modpack: {reason}", { reason });
      case "Failed to remove dwmapi.dll":
      case "Failed to remove dwmapi.dll.disabled":
        return t("launch.remove_dll", "Failed to remove {file}: {reason}", { file: message.slice("Failed to remove ".length, split), reason });
      case "Failed to remove ue4ss directory":
        return t("launch.remove_ue4ss", "Failed to remove ue4ss directory: {reason}", { reason });
      case "Cannot check UE4SS mods":
        return t("launch.mods_failed", "Cannot check UE4SS mods: {reason}", {
          reason: knownText(reason, "launch.linked_folder", "Cannot verify a linked game folder or file"),
        });
      case "Cannot check game containers":
        return t("launch.containers_failed", "Cannot check game containers: {reason}", {
          reason: knownText(reason, "launch.linked_folder", "Cannot verify a linked game folder or file"),
        });
      case "Failed to record EAC set-aside ledger":
        return t("launch.ledger", "Failed to record EAC set-aside ledger: {reason}", { reason });
      case "Could not set mods aside":
        return t("launch.aside_failed", "Could not set mods aside: {reason}", { reason });
      case "Failed to start the Xbox app's copy of the game":
        return t("launch.xbox_failed", "Failed to start the Xbox app's copy of the game: {reason}", { reason });
      case "Executable not found":
        return t("launch.exe_missing", "Executable not found: {reason}", { reason });
      case "Cannot reach the release server":
        return t("launch.server", "Cannot reach the release server: {reason}", { reason });
      case "HTTP client error":
        return t("launch.http", "HTTP client error: {reason}", { reason });
      case "Cannot read the manifest":
        return t("launch.manifest_check", "Cannot read the manifest: {reason}", { reason });
      case "Bad manifest":
        return t("launch.manifest_invalid", "Bad manifest: {reason}", { reason });
      case "Failed to fetch manifest":
        return t("launch.fetch_manifest", "Failed to fetch manifest: {reason}", { reason });
      case "Failed to read manifest":
        return t("launch.read_manifest", "Failed to read manifest: {reason}", { reason });
      case "Manifest download failed with status":
        return t("launch.bad_download", "Manifest download failed with status: {reason}", { reason });
      case "Failed to fetch manifest signature":
        return t("launch.fetch_signature", "Failed to fetch manifest signature: {reason}", { reason });
      case "Failed to read manifest signature":
        return t("launch.read_signature", "Failed to read manifest signature: {reason}", { reason });
      case "Failed to parse manifest":
        return t("launch.parse_manifest", "Failed to parse manifest: {reason}", { reason });
      case "Failed to download runtime":
        return t("launch.get_runtime", "Failed to download runtime: {reason}", { reason });
      case "Runtime download failed with status":
        return t("launch.runtime_status", "Runtime download failed with status: {reason}", { reason });
      case "Download read error":
        return t("launch.download_read", "Download read error: {reason}", { reason });
      case "Failed to open zip":
        return t("launch.open_zip", "Failed to open zip: {reason}", { reason });
      case "Zip entry error":
        return t("launch.zip_entry", "Zip entry error: {reason}", { reason });
      case "Refusing to extract a path with '..'":
        return t("launch.path_refused", "Refusing to extract a path with '..': {reason}", { reason });
    }
  }

  const exe = message.match(/^HaloCampaignEvolved\.exe is not in (.+)\. Repair the game in Steam or the Xbox app, or choose another folder in Launcher settings → Installation\.$/);
  if (exe) {
    return t("launch.exe_path", "HaloCampaignEvolved.exe is not in {folder}. Repair the game in Steam or the Xbox app, or choose another folder in Launcher settings → Installation.", { folder: exe[1] });
  }
  const xbox = message.match(/^Windows could not start the Xbox app's copy of the game\. ([\s\S]+)$/);
  if (xbox) return t("launch.xbox_error", "Windows could not start the Xbox app's copy of the game. {reason}", { reason: xbox[1] });
  const launch = message.match(/^Failed to launch (.+: .+)$/);
  if (launch) return t("launch.launch_error", "Failed to launch {detail}", { detail: launch[1] });

  const binaries = message.match(/^Game binaries directory not found: (.+)\. Expected a Win64 \(Steam\) or WinGDK \(Xbox app\) folder under Meteorite\\Binaries\. Launch the game once so the store finishes installing it, then try again\.$/);
  if (binaries) {
    return t("launch.binaries", "Game binaries directory not found: {path}. Expected a Win64 (Steam) or WinGDK (Xbox app) folder under Meteorite\\Binaries. Launch the game once so the store finishes installing it, then try again.", { path: binaries[1] });
  }
  const safety = message.match(/^Easy Anti-Cheat is active in this install, and (\d+) mod pak file\(s\) and (\d+) UE4SS\/DLL item\(s\) are still inside the game folder\. Click "Set Aside Mods for Protected Play" first before launching via (Steam|Game Pass) so you don't risk an EAC integrity violation\.$/);
  if (safety) {
    return t("launch.eac_active", "Easy Anti-Cheat is active in this install, and {paks} mod pak file(s) and {items} UE4SS/DLL item(s) are still inside the game folder. Click \"{action}\" first before launching via {store} so you don't risk an EAC integrity violation.", {
      paks: safety[1], items: safety[2], store: safety[3],
      action: t("launch.set_aside", "Set Aside Mods for Protected Play"),
    });
  }

  const status = message.match(/^Manifest request returned (\d{3}.*)$/);
  if (status) return t("launch.manifest_response", "Manifest request returned {status}", { status: status[1] });
  const signature = message.match(/^The runtime manifest has no signature \(([^)]+)\)\. Refusing to install: this bundle injects a DLL into the game process\.$/);
  if (signature) {
    return t("launch.signature_missing", "The runtime manifest has no signature ({status}). Refusing to install: this bundle injects a DLL into the game process.", { status: signature[1] });
  }
  const failed = message.match(/^Runtime verification failed for (.+)\. Try installing again\.$/);
  if (failed) return t("launch.runtime_failed", "Runtime verification failed for {files}. Try installing again.", { files: verificationFiles(failed[1]) });
  const file = message.match(/^Failed to (create directory|create|write) (.+: .+)$/);
  if (file) {
    const detail = file[2];
    switch (file[1]) {
      case "create directory": return t("launch.create_folder", "Failed to create directory {detail}", { detail });
      case "create": return t("launch.create", "Failed to create {detail}", { detail });
      case "write": return t("launch.write", "Failed to write {detail}", { detail });
    }
  }

  const profile = message.match(/^Cannot read the active profile\. (.+)$/);
  if (profile) return t("launch.profile_failed", "Cannot read the active profile. {reason}", { reason: profile[1] });
  const mod = message.match(/^Cannot install (MJOLNIR\w+)\. (.+)$/);
  if (mod) return t("launch.mod_failed", "Cannot install {mod}. {reason}", { mod: mod[1], reason: mod[2] });
  const unsigned = message.match(/^(MJOLNIR\w+) is not in the signed set$/);
  if (unsigned) return t("launch.mod_unsigned", "{mod} is not in the signed set", { mod: unsigned[1] });
  return multiplayerMessage(message);
}
