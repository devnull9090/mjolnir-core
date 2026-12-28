/**
 * Installed manifests can be older, newer or written by a community author.
 * Translate a bundled string only when both its identity and its wording
 * match. Never infer a translation by searching arbitrary mod text.
 */
import { knownText, t } from "../../i18n";
import type { SettingField } from "./types";

export function codeModSummary(id: string, source: string): string {
  switch (id) {
    case "MJOLNIRArmory":
      return knownText(source, "fields.armory.summary", "Choose your armor, helmet and weapon skins on a live preview, save looks, and share them on the Hub. Open ARMORY from the MJOLNIR panel on the main menu, your player card in the lobby, or Pause, MJOLNIR Tools in a match.");
    case "MJOLNIRBlamConsole":
      return knownText(source, "fields.blamconsole.summary", "Use the classic Blam console from the Unreal console to run HS scripts, look up engine functions and see results on screen. Includes cheat_all_weapons, cheat_all_vehicles and drop_safe.");
    case "MJOLNIRBridge":
      return knownText(source, "fields.bridge.summary", "Remote control: run Lua, console commands, secondary-screen placement, and no-focus captures in the game from outside it.");
    case "MJOLNIRConsoleEnabler":
      if (source === "MJOLNIR Console Enabler Mod (Minimal)") return t("fields.consoleenabler.offline", "MJOLNIR Console Enabler Mod (Minimal)");
      return knownText(source, "fields.consoleenabler.summary", "Enables the UE5 developer console in Halo Campaign Evolved's shipping build via UE4SS, on the tilde key (Tab is the multiplayer scoreboard).");
    case "MJOLNIRCore":
      if (source === "MJOLNIR Core Engine Mod Framework") return t("fields.core.offline", "MJOLNIR Core Engine Mod Framework");
      return knownText(source, "fields.core.summary", "Core runtime, shared settings, keyboard and gamepad input, and on-screen typing. Required by all MJOLNIR mods.");
    case "MJOLNIRCTF":
      return knownText(source, "fields.ctf.summary", "Experiment: installs a game mode into the game's own Experience framework at runtime, and lays out a two-base arena inside a custom world. Playable Capture the Flag is the Megalo ctf variant MJOLNIRLevelLoader runs.");
    case "MJOLNIRDiscovery":
      if (source === "MJOLNIR Discovery & Diagnostics Module") return t("fields.discovery.offline", "MJOLNIR Discovery & Diagnostics Module");
      return knownText(source, "fields.discovery.summary", "Diagnostic UFunction dumper and netcode travel URL logging for reverse engineering.");
    case "MJOLNIRFlyCam":
      if (source === "MJOLNIR FlyCam (Detached Camera for Halo Campaign Evolved)") return t("fields.flycam.offline", "MJOLNIR FlyCam (Detached Camera for Halo Campaign Evolved)");
      return knownText(source, "fields.flycam.summary", "Fly with a controller or mouse and keyboard. Hold View and click the right stick for half a second, or press F8. Save per-map shots, undo changes, fly camera paths and hide the HUD. For a single local player.");
    case "MJOLNIRForge":
      if (source === "MJOLNIR Forge: Halo Reach's Forge, still inside the simulation, driven from") return t("fields.forge.offline", "MJOLNIR Forge: Halo Reach's Forge, still inside the simulation, driven from");
      return knownText(source, "fields.forge.summary", "Forge: turn into the Monitor and grab, move, duplicate, delete and place a map's objects from its palette in a FORGE game, and save layouts that every game on the map then starts with, using Halo Reach's own Forge engine still inside the simulation.");
    case "MJOLNIRHud":
      return knownText(source, "fields.hud.summary", "Match HUD with individual feeds, medals, scores and respawn timers for each local player, and a podium for the best three at the end. Hold Tab or View for standings. Hold View and press D-pad Left for chat or Right for team chat.");
    case "MJOLNIRHudColor":
      return knownText(source, "fields.hudcolor.summary", "Recolor Halo Campaign Evolved's Unreal Engine 5 HUD and menu theme at runtime with built-in presets or any hex color, without tag edits or recooking.");
    case "MJOLNIRLevelLoader":
      return knownText(source, "fields.levelloader.summary", "Runtime half of custom levels and the converted CE maps: spawns a level's Unreal decor, lighting, water, grass and weather, and starts the multiplayer game type. Solid geometry comes from the baked scenario, not from this mod.");
    case "MJOLNIRLobby":
      return knownText(source, "fields.lobby.summary", "Host custom games, set up split screen, watch saved films and open mod settings from the MJOLNIR panel.");
    case "MJOLNIRMapMenu":
      return knownText(source, "fields.mapmenu.summary", "Open Map Select from the MJOLNIR panel and add custom worlds to the game's map selection pages.");
    case "MJOLNIRMultiplayer":
      if (source === "MJOLNIR Multiplayer Experiments") return t("fields.multiplayer.offline", "MJOLNIR Multiplayer Experiments");
      return knownText(source, "fields.multiplayer.summary", "Campaign-flow mission launching (mjolnir_mission), debug menu access, listen-server experiments, and player admin commands.");
    case "MJOLNIRSignal":
      if (source === "Local opt-in demo. No dependency on the developer bridge or its input driver.") return t("fields.signal.offline", "Local opt-in demo. No dependency on the developer bridge or its input driver.");
      return knownText(source, "fields.signal.summary", "Two playable cutscenes with your equipped Spartan, or a look saved in the Armory. Needs Signal Scenes, FlyCam and Lobby. Host private Slayer alone, then Pause > MJOLNIR Tools > Play Signal or Ctrl+F10.");
    case "MJOLNIRTagProbe":
      return knownText(source, "fields.tagprobe.summary", "Read loaded Blam tag assets from inside the running game.");
    case "MJOLNIRTheater":
      if (source === "MJOLNIR Theater & Match Replays (CU4)") return t("fields.theater.offline", "MJOLNIR Theater & Match Replays (CU4)");
      return knownText(source, "fields.theater.summary", "Record matches locally, bookmark kills and medals, watch saved films and choose which replays to share on the Hub.");
    case "MJOLNIRWorldBuilder":
      return knownText(source, "fields.worldbuilder.summary", "Builds a playable map inside a custom world at runtime: lighting and floor geometry the cooked package cannot carry.");
    default:
      return source;
  }
}

// Older launchers read the bilingual Core labels directly from mod.json.
// Show a single language here, retaining the autonyms in the language list.
function optionLabel(fieldId: string, value: string, label: string): string {
  switch (fieldId + ":" + value) {
    case "MJOLNIRCore:language:auto":
      return label === "Follow game language / Usar el idioma del juego" ? t("fields.core.language.auto", "Follow game language") : label;
    case "MJOLNIRHud:pve_feed:off":
      return knownText(label, "fields.hud.pve_feed.off", "Off");
    case "MJOLNIRHud:pve_feed:grouped":
      return knownText(label, "fields.hud.pve_feed.grouped", "Grouped");
    case "MJOLNIRHud:pve_feed:all":
      return knownText(label, "fields.hud.pve_feed.all", "One row per kill");
    case "MJOLNIRHudColor:preset:amber":
      return knownText(label, "fields.hudcolor.preset.amber", "Amber (Halo 3 / ODST)");
    case "MJOLNIRHudColor:preset:emerald":
      return knownText(label, "fields.hudcolor.preset.emerald", "Emerald (Classic CE)");
    case "MJOLNIRHudColor:preset:crimson":
      return knownText(label, "fields.hudcolor.preset.crimson", "Crimson (Banished)");
    case "MJOLNIRHudColor:preset:violet":
      return knownText(label, "fields.hudcolor.preset.violet", "Violet (Covenant)");
    case "MJOLNIRHudColor:preset:white":
      return knownText(label, "fields.hudcolor.preset.white", "Tactical Monochrome");
    case "MJOLNIRHudColor:preset:default":
      return knownText(label, "fields.hudcolor.preset.default", "Shipped Cyan (Default)");
    case "MJOLNIRHudColor:preset:custom":
      return knownText(label, "fields.hudcolor.preset.custom", "Custom Color…");
    case "MJOLNIRLobby:split_input:controllers":
      return knownText(label, "fields.lobby.split_input.controllers", "Two controllers");
    case "MJOLNIRLobby:split_input:keyboard":
      return knownText(label, "fields.lobby.split_input.keyboard", "Keyboard and mouse + one controller");
    case "MJOLNIRLobby:split_input:off":
      return knownText(label, "fields.lobby.split_input.off", "Off");
    case "MJOLNIRLobby:split_layout:horizontal":
      return knownText(label, "fields.lobby.split_layout.horizontal", "Top and bottom");
    case "MJOLNIRLobby:split_layout:vertical":
      return knownText(label, "fields.lobby.split_layout.vertical", "Side by side");
    default:
      return label;
  }
}

export function settingLabels(modId: string, field: SettingField): SettingField {
  const { section, label, description, options } = field;
  const fieldId = modId + ":" + field.key;
  switch (fieldId) {
    case "MJOLNIRCore:language":
      return {
        ...field,
        section: section === "Multiplayer / Multijugador" ? t("fields.core.section.multiplayer", "Multiplayer") : section,
        label: label === "Language / Idioma" ? t("fields.core.language.label", "In-game language") : label,
        description: description === "Lobby, match HUD and results. Restart Halo after changing this option. / Sala, HUD y resultados. Reinicia Halo al cambiar esta opción." ? t("fields.core.language.description", "Applies to text in the lobby, match HUD and results. Restart Halo after changing this option.") : description,
        options: options?.map((o) => ({ ...o, label: optionLabel(fieldId, o.value, o.label) })),
      };
    case "MJOLNIRHud:pve_feed":
      return {
        ...field,
        section: section && knownText(section, "fields.hud.section.feed", "Kill feed"),
        label: knownText(label, "fields.hud.pve_feed.label", "Personal AI encounters"),
        description: description && knownText(description, "fields.hud.pve_feed.description", "Show your AI kills, deaths and medals in MJOLNIR matches. Grouped combines similar kills in a burst. Type /pve for your summary or /pve check to investigate missing rows. Applies next match."),
        options: options?.map((o) => ({ ...o, label: optionLabel(fieldId, o.value, o.label) })),
      };
    case "MJOLNIRHudColor:preset":
      return {
        ...field,
        section: section && knownText(section, "fields.hudcolor.section.appearance", "Appearance"),
        label: knownText(label, "fields.hudcolor.preset.label", "Theme preset"),
        description: description && knownText(description, "fields.hudcolor.preset.description", "Built-in palette, or pick Custom Color to choose any hex color below."),
        options: options?.map((o) => ({ ...o, label: optionLabel(fieldId, o.value, o.label) })),
      };
    case "MJOLNIRHudColor:custom_color":
      return {
        ...field,
        section: section && knownText(section, "fields.hudcolor.section.appearance", "Appearance"),
        label: knownText(label, "fields.hudcolor.custom_color.label", "Custom HUD color"),
        description: description && knownText(description, "fields.hudcolor.custom_color.description", "Derives a matching 6-shade HUD and menu theme from one sRGB hex color."),
      };
    case "MJOLNIRHudColor:recolor_menus":
      return {
        ...field,
        section: section && knownText(section, "fields.hudcolor.section.controls", "Scope & Controls"),
        label: knownText(label, "fields.hudcolor.recolor_menus.label", "Recolor frontend & pause menus"),
        description: description && knownText(description, "fields.hudcolor.recolor_menus.description", "Turn off to keep the main menu cyan and only recolor the in-game HUD."),
      };
    case "MJOLNIRHudColor:enable_hotkey":
      return {
        ...field,
        section: section && knownText(section, "fields.hudcolor.section.controls", "Scope & Controls"),
        label: knownText(label, "fields.hudcolor.enable_hotkey.label", "F5 preset cycle hotkey"),
        description: description && knownText(description, "fields.hudcolor.enable_hotkey.description", "Cycle presets with F5 during play. In Forge, use Pause > MJOLNIR Tools > Next HUD Color because F5 saves the layout."),
      };
    case "MJOLNIRLobby:skip_title_screen":
      return {
        ...field,
        section: section && knownText(section, "fields.lobby.section.startup", "Startup"),
        label: knownText(label, "fields.lobby.skip_title_screen.label", "Skip the title screen"),
        description: description && knownText(description, "fields.lobby.skip_title_screen.description", "Go from launch straight to the main menu without pressing a key at PRESS ENTER TO START. Sign-in prompts and errors still show."),
      };
    case "MJOLNIRLobby:split_input":
      return {
        ...field,
        section: section && knownText(section, "fields.lobby.section.split", "Split screen"),
        label: knownText(label, "fields.lobby.split_input.label", "Local controls"),
        description: description && knownText(description, "fields.lobby.split_input.description", "Choose the default controls for two players on this PC. Select SPLIT SCREEN in the MJOLNIR panel at the bottom right of the main menu. Off hides that action and disables the join and leave shortcuts."),
        options: options?.map((o) => ({ ...o, label: optionLabel(fieldId, o.value, o.label) })),
      };
    case "MJOLNIRLobby:split_layout":
      return {
        ...field,
        section: section && knownText(section, "fields.lobby.section.split", "Split screen"),
        label: knownText(label, "fields.lobby.split_layout.label", "Default layout"),
        description: description && knownText(description, "fields.lobby.split_layout.description", "Player 1 uses the top or left view. You can change this in SPLIT SCREEN before a match."),
        options: options?.map((o) => ({ ...o, label: optionLabel(fieldId, o.value, o.label) })),
      };
    case "MJOLNIRTheater:auto_record_matches":
      return {
        ...field,
        section: section && knownText(section, "fields.theater.section.recording", "Recording"),
        label: knownText(label, "fields.theater.auto_record_matches.label", "Record matches automatically"),
        description: description && knownText(description, "fields.theater.auto_record_matches.description", "Save match film streams during multiplayer games for Theater playback and replay bookmarks."),
      };
    case "MJOLNIRTheater:share_public_replays":
      return {
        ...field,
        section: section && knownText(section, "fields.theater.section.replays", "Hub Replays"),
        label: knownText(label, "fields.theater.share_public_replays.label", "Auto-attach small replays to the Hub"),
        description: description && knownText(description, "fields.theater.share_public_replays.description", "Let anyone download eligible public matches, including player names, game identifiers and bookmarks. Leave this off to review recordings before sharing."),
      };
    case "MJOLNIRTheater:auto_upload_max_mb":
      return {
        ...field,
        section: section && knownText(section, "fields.theater.section.replays", "Hub Replays"),
        label: knownText(label, "fields.theater.auto_upload_max_mb.label", "Auto-attach size limit (MiB)"),
        description: description && knownText(description, "fields.theater.auto_upload_max_mb.description", "Compressed replays above this size (up to 24 MiB) stay local until you share them manually."),
      };
    case "MJOLNIRTheater:bookmark_kills":
      return {
        ...field,
        section: section && knownText(section, "fields.theater.section.playback", "Playback"),
        label: knownText(label, "fields.theater.bookmark_kills.label", "Bookmark kills and multikills"),
        description: description && knownText(description, "fields.theater.bookmark_kills.description", "Capture incident timestamps for instant prev/next replay seeking in Theater."),
      };
    case "MJOLNIRTheater:bookmark_preroll_secs":
      return {
        ...field,
        section: section && knownText(section, "fields.theater.section.playback", "Playback"),
        label: knownText(label, "fields.theater.bookmark_preroll_secs.label", "Bookmark pre-roll (seconds)"),
        description: description && knownText(description, "fields.theater.bookmark_preroll_secs.description", "Seconds to jump before each bookmarked kill or medal when stepping through highlights."),
      };
    default:
      return field;
  }
}
