import { formatBytes as bytes, formatCount as count, timeAgo as relative } from "@mjolnir/hub-kit";
import { getLocale, t } from "./runtime";

// Preserve the original labels (including community-defined IDs) when a
// display name is not supplied by the selected language.

export function modeName(id: string, fallback = id) {
  if (getLocale() === "en") return fallback;
  switch (id.toLowerCase()) {
    case "slayer": return t("shell.mode.slayer", "Slayer");
    case "team_slayer": return t("shell.mode.team_slayer", "Team Slayer");
    case "ctf": return t("shell.mode.ctf", "Capture the Flag");
    case "assault": return t("shell.mode.assault", "Assault");
    case "koth": return t("shell.mode.koth", "King of the Hill");
    case "crazy_king": return t("shell.mode.crazy_king", "Crazy King");
    case "team_koth": return t("shell.mode.team_koth", "Team King");
    case "oddball": return t("shell.mode.oddball", "Oddball");
    case "team_oddball": return t("shell.mode.team_oddball", "Team Oddball");
    case "juggernaut": return t("shell.mode.juggernaut", "Juggernaut");
    case "stalker": return t("shell.mode.stalker", "Stalker");
    case "reverse_tag": return t("shell.mode.reverse_tag", "Reverse Tag");
    case "race": return t("shell.mode.race", "Race");
    case "team_race": return t("shell.mode.team_race", "Team Race");
    case "rally": return t("shell.mode.rally", "Rally");
    case "team_rally": return t("shell.mode.team_rally", "Team Rally");
    case "warfare": return t("shell.mode.warfare", "Pelican Warfare");
    case "infection": return t("shell.mode.infection", "Infection");
    case "forge": return t("shell.mode.forge", "Forge");
    case "firefight": return t("shell.mode.firefight", "Firefight");
    case "campaign": return t("shell.mode.campaign", "Campaign");
    case "multiplayer": return t("shell.mode.multiplayer", "Multiplayer");
    default: return fallback;
  }
}

export function categoryName(id: string, fallback = id) {
  if (getLocale() === "en") return fallback;
  switch (id.toLowerCase()) {
    case "all": return t("shell.category.all", "All");
    case "gameplay": return t("shell.category.gameplay", "Gameplay");
    case "textures": return t("shell.category.textures", "Textures");
    case "weapons": return t("shell.category.weapons", "Weapons");
    case "camera": return t("shell.category.camera", "Camera");
    case "tools": return t("shell.category.tools", "Tools");
    case "framework": return t("shell.category.framework", "Framework");
    case "multiplayer": return t("shell.category.multiplayer", "Multiplayer");
    case "audio": return t("shell.category.audio", "Audio");
    case "maps": return t("shell.category.maps", "Maps");
    case "map": return t("shell.category.map", "Map");
    case "vehicles": return t("shell.category.vehicles", "Vehicles");
    case "ui": return t("shell.category.ui", "Interface");
    case "cosmetics": return t("shell.category.cosmetics", "Cosmetics");
    case "visuals": return t("shell.category.visuals", "Visuals");
    case "other": return t("shell.category.other", "Other");
    case "utility": return t("shell.category.utility", "Utility");
    case "mod": return t("shell.category.mod", "Mod");
    default: return fallback;
  }
}

export function formatCount(n: number) {
  const locale = getLocale();
  return locale === "en" ? count(n)
    : n.toLocaleString(locale, { notation: "compact", maximumFractionDigits: 1 });
}

export function formatBytes(n: number | null | undefined) {
  const locale = getLocale();
  if (locale === "en" || n == null) return bytes(n);
  if (n >= 1024 * 1024) {
    const value = (n / 1024 / 1024).toLocaleString(locale, { minimumFractionDigits: 1, maximumFractionDigits: 1 });
    return value + " MiB";
  }
  if (n >= 1024) return Math.round(n / 1024).toLocaleString(locale) + " KiB";
  return n.toLocaleString(locale) + " B";
}

export function timeAgo(iso: string, now = Date.now()) {
  const locale = getLocale();
  if (locale === "en") return relative(iso, now);
  const then = Date.parse(iso.includes("T") ? iso : iso.replace(" ", "T") + "Z");
  if (Number.isNaN(then)) return iso.slice(0, 10);
  const seconds = Math.max(0, Math.round((now - then) / 1000));
  if (seconds < 60) return t("shell.just_now", "just now");
  const formatter = new Intl.RelativeTimeFormat(locale);
  const minutes = Math.round(seconds / 60);
  if (minutes < 60) return formatter.format(-minutes, "minute");
  const hours = Math.round(minutes / 60);
  if (hours < 24) return formatter.format(-hours, "hour");
  const days = Math.round(hours / 24);
  if (days < 30) return formatter.format(-days, "day");
  // Keep the Hub's calendar date for older entries, including date-only
  // values. Midnight UTC can be the previous day on a player's machine.
  return new Date(then).toLocaleDateString(locale, { timeZone: "UTC" });
}
