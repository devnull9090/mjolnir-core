// Test-only Vite entry. No Tauri filesystem, network, or process commands are run.
import { mockIPC, mockWindows } from "@tauri-apps/api/mocks";
import { profileLinks, type ProfileAbout, type ProfileLinksPatch } from "@mjolnir/hub-kit";

const params = new URLSearchParams(location.search);
const coreSettings = (window as Window & { coreSettings?: unknown[] }).coreSettings;
const calls: { cmd: string; args: unknown }[] = [];
Object.assign(window, { calls });
const account = { id: "pilot", username: "devnull", display_name: "devnull", avatar_url: null, role: "user", created_at: "2026-08-14 10:00:00" };
const signedIn = !params.has("signedout");
const running = params.has("running");
const installed = !params.has("missing");
const covers = ["blood-gulch-overview", "timberland-valley", "sidewinder-ring", "death-island-overview", "battle-creek-creek"];
const maps = ["Blood Gulch", "Timberland", "Sidewinder", "Death Island", "Battle Creek"].map((title, i) => ({
  title, slug: covers[i], cover_url: "/fixtures/" + covers[i] + ".jpg", code: ["BGL", "TMB", "SDW", "DTH", "BCK"][i],
  official: true, game: "halo1", modes: [], tags: [], release: null,
}));
const mods = ["Pelican Warfare", "Crossline", "Timberland", "Blood Gulch", "Sidewinder"].map((name, i) => ({
  id: String(i), name, slug: ["pelican", "crossline", covers[1], covers[0], covers[2]][i],
  category: i ? "maps" : "gameplay", type: "content", nsfw: false, summary: name + " for Halo.",
  author: ["Echo", "Forge Collective", "MJOLNIR Team", "MJOLNIR Team", "MJOLNIR Team"][i],
  cover_url: ["/fixtures/valley.webp", "/fixtures/crossline-overview.webp", maps[1].cover_url, maps[0].cover_url, maps[2].cover_url][i],
  map_code: [null, "CRL", "TMB", "BGL", "SDW"][i], download_count: [1378, 854, 2892, 1400, 100][i],
  tags: [], rating_count: 0, rating_avg: null, latest_release: null,
}));
const entries = maps.map((map) => ({ slug: map.slug, name: map.title, version: "1.0", containers: [],
  signature_verified: true, map_code: map.code, category: "maps", author: "MJOLNIR Team", release_id: "v1", container_hashes: {} }));
const library = { active: "Default", profiles: [{ name: "Default", entries: entries.map(({ slug }) => ({ slug, enabled: true })) }], installed: entries };
const films = maps.map((map, i) => ({
  revision: "clip-" + i, profile: null,
  recording_build: "CU5", play_issue: null,
  film_name: `asq_megalo--${i + 1}_${map.code.toLowerCase()}.film`, map_code: map.code,
  game_type: "Multiplayer", recorded_label: `Dec ${19 - i}, 2026 at 6:0${i} PM`, duration_ms: 854000 - i * 62000,
  bytes: 10400000 - i * 67125, bookmark_count: [3, 0, 1, 0, 4][i], path: "autosave/" + map.code + ".film",
  uploaded_url: i === 1 ? "https://mjolnircore.com/replays/tmb" : null, modified_at: 100 - i, upload_issue: null,
}));
const preview = {
  ...films[0], compressed_bytes: 4392000, raw_bytes: films[0].bytes, sha256: "a".repeat(64),
  bookmarks: ["Double kill", "Flag captured", "Triple kill"].map((label, i) => ({
    label, kind: "event", t_ms: 137000 + i * 210000, tick: 8220 + i * 12600, player_index: 1,
  })),
};
const publicFilm = {
  ...preview, game_type: "ctf", id: "b".repeat(16), map_title: "Blood Gulch", cover_url: maps[0].cover_url, uploader: { name: "Echo" },
  encoding: "gzip", downloads: 21, created_at: "2026-12-18 14:22:15", tick_rate: 60, tick_count: 51240, auto_uploaded: false,
};
const fields = {
  FullscreenMode: "2", ResolutionSizeX: "1920", ResolutionSizeY: "1080", bUseVSync: "False", bUseDynamicResolution: "True",
  FrameRateLimit: "-1", VolumeMaster: "0.72", VolumeMusicMenu: "0.4", VolumeSFXMenu: "0.8", ScreenReaderVolume: "0.65",
  ScreenReaderEnabled: "False",
  ...Object.fromEntries(["Texture", "Shadow", "ViewDistance", "AntiAliasing", "GlobalIllumination", "Reflection", "PostProcess",
    "Effects", "Foliage", "Shading", "Landscape"].map((key) => ["sg." + key + "Quality", "3"])),
};
let config = { edition: "Windows", editions: ["Windows", "WinGDK"], fields, revision: "r1", has_backup: false, running,
  path: params.has("missing") ? null : "C:\\Example\\Windows\\GameUserSettings.ini" };
let backup = fields;
let aside = params.has("aside");
let paused = params.has("paused");
let fresh = params.has("fresh");
let needsMultiplayer = params.has("coreOnly") || params.has("resumeCore");
let repaired = false;
let needsArmory = params.has("noArmory");
let look = params.get("look");
let discord = params.has("discord");
let join = params.has("join");
let about: ProfileAbout = { bio: null, links: [] };
const stats = { mods_published: 0, downloads_received: 0, views_received: 0, ratings_received: 0, rating_mean: null,
  mods_downloaded: 4, ratings_given: 0, comments_posted: 0, media_contributed: 0, player_reports: 0 };
let oldKey = params.has("oldkey");

let launchMethod = params.has("xboxOnly") ? "gamepass" : "steam";
let customExe: string | null = null;
const launchOptions = () => {
  const none = params.has("noGame");
  return {
    steam: none || params.has("xboxOnly") ? null : "C:\\Games\\Halo",
    gamepass: none || params.has("steamOnly") ? null : "C:\\XboxGames\\Halo- Campaign Evolved\\Content",
    active: none ? null : launchMethod, custom_exe: customExe, folder_set: false, modded: !aside,
    problem: none ? "Halo: Campaign Evolved was not found on this PC." : null,
  };
};

mockWindows("main");
mockIPC(async (cmd, raw) => {
  const args = raw as Record<string, string>;
  calls.push({ cmd, args });
  switch (cmd) {
    case "plugin:app|version": return "0.30.2";
    // Tauri deserializes each response into a new object, even if no maps changed.
    case "hub_state": return fresh ? { ...library, installed: [] } : { ...library };
    // Older launchers only knew there was a missing core, even with maps on disk.
    case "resume_after_update_take":
      return params.has("resumeCore") ? { launch: false, keys: ["modpack"] } : null;
    case "multiplayer_status":
      if (params.has("statusError")) throw Error("Cannot read the game folder.");
      if (aside) return { kind: "setAside" };
      if (paused) return { kind: "paused" };
      if (!installed) return { kind: "noGame" };
      if (fresh) return { kind: "setup" };
      if (needsMultiplayer && params.has("resumeCore")) {
        return { kind: "repair", loader_missing: true, detail: "Restore UE4SS and the multiplayer mods for your installed maps." };
      }
      return needsMultiplayer ? { kind: "repair", loader_missing: false, detail: "Install MJOLNIRLevelLoader, MJOLNIRLobby, MJOLNIRHud, CE runtime." } : { kind: "ready" };
    case "set_modpack_enabled":
      if (params.has("localizedErrors")) throw "Close Halo before changing the UE4SS setting.";
      paused = !args.enabled;
      return !paused;
    case "hub_profile_create":
      if (params.has("localizedErrors")) throw "A profile with that name exists";
      return library;
    case "hub_install_multiplayer":
      if (params.has("installError") || params.has("offline")) throw Error("Cannot download the signed set.");
      fresh = needsMultiplayer = false;
      return { installed: entries.map(m => m.name), failed: [], current: [] };
    case "system_ui_language": return params.get("uiLanguage");
    case "get_settings": return { show_ue4ss_console: false, skip_intro: true, keep_shader_cache: true };
    case "check_install_path":
      return { valid: true, resolved: args.path, message: "Halo Campaign Evolved found. Using the install root: " + args.path };
    case "verify_install":
      if (params.has("localizedErrors")) throw "No manifest found. Install the modpack first, or reinstall to generate a manifest.";
      return { checked: 3, passed: 2, missing: ["test.dll"], failed: [] };
    case "get_launch_options": return launchOptions();
    case "set_launch_method":
      launchMethod = args.method;
      customExe = args.exe ?? null;
      return launchOptions();
    case "plugin:dialog|open": return "D:\\Builds\\HaloCampaignEvolved.exe";
    case "get_build_info": return { launcher_version: "0.30.2", game_found: installed, install_source: "auto",
      install_path: "C:\\Games\\Halo", ue4ss_installed: true, mods_count: 3, mods_path: "C:\\Games\\Halo\\Mods" };
    case "hub_check_updates": return params.has("updates") ? entries.slice(0, 2).map((m) => ({
      ...m, latest_version: "1.1", installed_version: "1.0", latest_release_id: "v2", channel: "stable", repair: null,
    })) : [];
    case "hub_verify_installed":
    case "hub_missing_files":
    case "get_tools": return [];
    case "preflight_verify":
      if (repaired && params.has("verifyError")) throw Error("The game folder is unreadable.");
      return needsMultiplayer ? [{ kind: "multiplayer", id: "multiplayer", name: "Multiplayer requirements",
        detail: "Install MJOLNIRLevelLoader, MJOLNIRLobby, MJOLNIRHud, CE runtime.", release_id: null }] : [];
    case "repair_multiplayer":
      if (params.has("offline")) throw Error("Cannot download the signed set.");
      repaired = true;
      needsMultiplayer = params.has("partial");
      return;
    case "preflight_check": return {
      items: [], unreachable: [], checked_at: 0, multiplayer_policy: 1,
      unsupported: params.has("soloMods") ? [
        { kind: "hub", name: "Training", files: ["training.pak", "training.ucas", "training.utoc"], bytes: 1024 },
      ] : [],
      multiplayer_error: params.has("scanError") ? "Cannot read the active profile." : null,
    };
    case "hub_check_conflicts": return { pairs: [] };
    case "check_modpack_update": return { update_available: fresh || (params.has("resumeCore") && !repaired), installed_version: null, latest_version: "2.0.2", latest_ue4ss_version: "3.0.1", file_count: 15 };
    case "code_mods_status": return { mods: [], signature_verified: true };
    case "get_mods": return aside ? [] : [coreSettings ? "MJOLNIRCore" : "MJOLNIRTheater", "MJOLNIRMaps", "Gameplay"].map((name, i) => ({
      name, enabled: i !== 2, version: "0.3.2", has_settings: i === 0, description: i === 0 ? "Record and review matches." : null,
    }));
    case "get_mod_settings":
    case "save_mod_settings": {
      if (args.modId === "MJOLNIRCore" && coreSettings) {
        const defaults = { language: "auto" };
        return { schema: coreSettings, values: args.values || defaults, defaults, mod_id: args.modId, file_path: "settings.json" };
      }
      const defaults = { auto_record_matches: true, share_public_replays: false, bookmark_kills: true };
      const labels = ["Record matches automatically", "Auto-attach small replays to the Hub", "Bookmark kills and multikills"];
      const schema = Object.entries(defaults).map(([key, value], i) => ({ key, type: "boolean", label: labels[i], default: value }));
      return { schema, values: args.values || defaults, defaults, mod_id: args.modId, file_path: "settings.json" };
    }
    case "get_install_status": return {
      platform: "steam", source: "auto", game_found: installed, ue4ss_installed: installed && !aside && !fresh, modpack_enabled: installed && !aside && !fresh && !paused,
      ue4ss_version: "3.0.1", install_path: installed ? "C:\\Games\\Halo" : null,
    };
    case "get_eac_status": return {
      eac_present: true, ue4ss_paused: paused, direct_launch: !aside && !params.has("blocked"), prepare_mods: !aside && !params.has("blocked"),
      safe_for_online: aside, set_aside_active: aside,
      set_aside_count: aside ? 2462 : 0, set_aside_dir: "C:\\Example\\Backup",
      active_mod_paks: aside ? [] : Array.from({ length: 2460 }, (_, i) => `Meteorite/Content/Paks/packchunk-${i}.pak`),
      active_ue4ss_files: aside ? [] : ["UE4SS.dll", "dwmapi.dll"], active_bytes: aside ? 0 : 8912057139,
    };
    case "eac_set_aside_all_mods": aside = true; return { moved: 2462, failed: [] };
    case "eac_restore_mods": aside = false; return { restored: 2462, failed: [], kept: [] };
    case "game_is_running": return running;
    case "crash_list": return params.has("quiet") ? [] : [
      { id: "c", status: "new", crash_type: "Crash", map_name: "Blood Gulch", mode: "multiplayer", seconds_since_start: 780 },
    ];
    case "hub_session_check": return { state: signedIn ? "ok" : "signed_out", expires_at: null,
      missing_scopes: oldKey ? ["looks:write"] : [] };
    case "hub_auth_start":
      if (params.get("pair") === "failed") throw "HTTP 503";
      return { user_code: "ABCD", verification_url: "https://mjolnircore.com/link", interval: 1, expires_in: 600 };
    case "hub_auth_poll":
      if (params.has("pair")) return { status: params.get("pair") };
      oldKey = false;
      return { status: "approved", user: account };
    case "hub_join_lobby":
      if (params.has("dirtySession")) throw "Single-player mods are active. Close Halo and restart.";
      return { launched: !running };
    case "take_pending_link": {
      if (join) {
        join = false;
        return { kind: "join", lobby: "private-lobby" };
      }
      if (discord) {
        discord = false;
        return { kind: "discordlaunch" };
      }
      const code = look;
      look = null;
      return code ? { kind: "look", code } : null;
    }
    case "hub_open_look":
      if (needsArmory) throw "not_ready:Install MJOLNIRArmory.";
      return { launched: !running };
    case "hub_prepare_look":
      if (params.has("offline")) throw "MJOLNIRArmory is not in the signed set yet";
      // Held open until the test lets it finish.
      if (params.has("slowInstall")) await new Promise<void>((done) => Object.assign(window, { finishInstall: done }));
      needsArmory = false;
      return;
    case "hub_api": {
      if (params.has("offline")) throw Error("Offline");
      const path = args.path.split("?")[0];
      if (args.method === "PATCH" && path === "/account/profile") {
        if (params.has("oldkey")) return { status: 403, body: { error: "insufficient_scope", message: "Needs profile:write." } };
        const patch = args.body as unknown as { bio?: string | null; links: ProfileLinksPatch };
        const handles = Object.fromEntries(about.links.map((l) => [l.platform, l.handle]));
        about = { bio: patch.bio === undefined ? about.bio : patch.bio, links: profileLinks({ ...handles, ...patch.links }) };
        return { status: 200, body: about };
      }
      if (path === "/auth/me" && !signedIn) return { status: 401, body: {} };
      const api: Record<string, unknown> = {
        "/auth/me": { ...account },
        "/lobbies/private-lobby": { lobby: {
          id: "private-lobby", name: "Private test", host: "Test host", map_code: "BGL",
          map_title: "Blood Gulch", game_type: "slayer", players: 1, max_players: 16,
        } },
        ["/users/" + account.id]: { user: { ...account, trust_level: 0, ...about }, stats, mods: [] }, "/mods": { mods }, "/maps": { maps },
        "/lobbies": { lobbies: params.has("publicLobby") ? [{
          id: "public-test", name: "¡Únete a la partida!", host: "Equipo de prueba", map_code: "BGL",
          map_title: "Blood Gulch", game_type: "ctf", state: "in_game", players: 12, max_players: 16, ping_ms: 124,
        }] : [] },
        "/matches": { matches: [] }, "/matches/replays": { replays: [publicFilm], next: null },
      };
      return path in api ? { status: 200, body: api[path] } : { status: 404, body: { error: "Unknown test path" } };
    }
    case "list_local_replays":
      if (params.has("mixedBuilds")) return [
        { ...films[0], film_name: "blood-gulch.filmhce" },
        { ...films[1], recording_build: "CU4", profile: "Saved_Previous", play_issue: "This CU4 recording needs a matching game build. You have CU5." },
      ];
      if (params.has("empty")) return [];
      if (params.has("profiles")) return [
        ...films,
        { ...films[0], profile: "Saved__mj1", revision: "other-1", path: "Saved__mj1/autosave/bgl.film" },
        { ...films[0], profile: "Saved__mj2", revision: "other-2", path: "Saved__mj2/autosave/bgl.film" },
        { ...films[2], profile: "Saved_TestSessionWithLongName", path: "Saved_TestSessionWithLongName/autosave/sdw.film" },
      ];
      return films;
    case "local_replay_bookmarks": return preview.bookmarks;
    case "prepare_replay_upload": return { ...preview, ticket: 123, film_name: args.filmName };
    case "upload_local_replay":
      if (params.has("fail")) throw Error("Hub unavailable");
      films[0].uploaded_url = "https://mjolnircore.com/replays/bgl";
      return { url: films[0].uploaded_url, marker_saved: true };
    case "fetch_hub_replay": return publicFilm;
    case "install_hub_replay": return { ...publicFilm, film_name: "replay-downloaded.film", revision: "downloaded",
      film_path: "autosave/replay-downloaded.film", bookmarks_path: "", bookmark_count: 3 };
    case "check_replay_playback":
      if (params.has("blocked")) throw Error("Playback needs modded play.");
      if (params.has("gone")) throw Error("Recording not found. Refresh Theater.");
      return params.has("needsHelper") ? "install" : "ready";
    case "play_local_replay": return { id: "request-1", launched: !running };
    case "replay_playback_status": return params.get("player") || "playing";
    case "cancel_replay_playback": return true;
    case "get_game_settings": return { ...config, edition: args.edition || config.edition };
    case "save_game_settings":
    case "restore_game_settings": {
      if (params.has("stale")) throw Error("Settings changed on disk. Reload to continue.");
      const next = cmd === "save_game_settings" ? Object.assign({}, config.fields, args.changes) : backup;
      backup = config.fields;
      config = { ...config, fields: next, has_backup: true, revision: "r2", edition: args.edition };
      return config;
    }
    default: return null;
  }
}, { shouldMockEvents: true });
void import("../src/main");
