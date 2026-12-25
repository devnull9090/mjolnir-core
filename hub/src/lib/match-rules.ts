/**
 * A game's settings line, `key=value;...` (docs/host_game_settings.md), read
 * back as the rules a player would care about. The website's twin of
 * MJOLNIRLobby's `Settings.describe` (mods/MJOLNIRLobby/Scripts/settings.lua):
 * the same keys and the same defaults, so a new setting there needs a line
 * here. A key this does not know is left out, never guessed at.
 */

export interface Rule {
  label: string;
  value: string;
}

/** What each game type counts to; a type not here has no score setting. */
const SCORE_LABELS: Record<string, string> = {
  slayer: "Kills to win",
  team_slayer: "Kills to win",
  ctf: "Captures to win",
  assault: "Captures to win",
};

/** The variant's weapon list by number (settings.lua `Settings.WEAPONS`). */
const WEAPONS: Record<number, string> = {
  0: "Assault rifle",
  1: "Battle rifle",
  2: "SMG",
  3: "Magnum",
  4: "Sniper rifle",
  5: "Shotgun",
  6: "Rocket launcher",
  7: "Plasma rifle",
  8: "Brute plasma rifle",
  9: "Plasma pistol",
  10: "Needler",
  11: "Needle rifle",
  13: "Fuel rod gun",
  14: "Beam rifle",
  15: "Energy sword",
  16: "Sentinel beam",
  255: "None",
};

const BOT_TYPES = ["Spartans", "Elites", "Grunts", "Jackals", "Mixed"];
const BOT_LEVELS = ["Normal", "Heroic", "Legendary"];
const VEHICLE_SETS = [
  "Map default",
  "None",
  "Warthogs",
  "Ghosts",
  "Scorpions",
  "Rocket Warthogs",
  "Banshees",
  "Gun turrets",
  "Custom",
];

const MAP_GRENADES = 1;
const MAP_POWERUPS = 8;

/**
 * The rules of a game of `gameType`: the score to win and the time limit
 * always, everything else only where the host moved it off its default.
 * Empty for a host that sent no settings.
 */
export function matchRules(settings: string | null, gameType: string): Rule[] {
  const f = new Map<string, number>();
  for (const part of (settings ?? "").split(";")) {
    const m = /^([a-z0-9_.]+)=(\d+)$/.exec(part);
    if (m) f.set(m[1], Number(m[2]));
  }
  const rules: Rule[] = [];
  const add = (label: string, value: string | undefined) => {
    if (value !== undefined) rules.push({ label, value });
  };

  // Pelican Warfare fixes these itself (mode_descriptors.lua `fixedOptions`),
  // whatever the line says.
  if (gameType === "warfare" && f.size > 0) {
    add("Control to win", "500");
    add("Time limit", "20 min of combat");
    for (const key of ["time_limit", "respawn_seconds", "suicide_seconds"]) f.delete(key);
  }

  const score = f.get(`score.${gameType}`);
  if (score !== undefined && SCORE_LABELS[gameType]) add(SCORE_LABELS[gameType], String(score));
  const limit = f.get("time_limit");
  if (limit !== undefined) add("Time limit", limit === 0 ? "None" : `${limit} min`);

  const respawn = f.get("respawn_seconds");
  if (respawn !== undefined && respawn !== 5) add("Respawn", respawn === 0 ? "Instant" : `${respawn} s`);
  const suicide = f.get("suicide_seconds");
  if (suicide !== undefined && suicide !== 5) add("Suicide penalty", suicide === 0 ? "None" : `${suicide} s`);
  // The variant's shield multiplier: 1 is no shields, 0 leaves them alone.
  if (f.get("trait.shields") === 1) add("Shields", "Off");
  if (f.get("sprint") === 0) add("Sprint", "Off");
  // The jump trait: Halo 3's 134% is the default, and a host from before the
  // setting sends no key.
  if (f.get("score.jump_height") === 100) add("Jump height", "Original");
  if ((f.get("trait.camo") ?? 0) !== 0) add("Invisible players", "Yes");

  const bots = f.get("bots") ?? 0;
  if (bots > 0) {
    const kind = BOT_TYPES[f.get("bot_type") ?? 0];
    const level = BOT_LEVELS[f.get("bot_level") ?? 2];
    add("Bots", [bots, kind, level && `(${level})`].filter(Boolean).join(" "));
  }

  if (f.get("kit") === 1) add("Starting equipment", "Generic");
  add("Primary weapon", WEAPONS[f.get("trait.primary_weapon") ?? -1]);
  add("Secondary weapon", WEAPONS[f.get("trait.secondary_weapon") ?? -1]);
  const map = f.get("map_flags");
  if (map !== undefined) {
    if ((map & MAP_GRENADES) === 0) add("Grenades on map", "No");
    if ((map & MAP_POWERUPS) === 0) add("Powerups on map", "No");
  }
  for (const team of ["red", "blue"]) {
    const set = f.get(`vehicles.${team}`) ?? 0;
    if (set > 0) add(team === "red" ? "Red vehicles" : "Blue vehicles", VEHICLE_SETS[set]);
  }
  return rules;
}
