/** Projections of the stock CU5 metadata in public/firefight/cu5.
 * No simulation, game assets, accounts or live services are required. */
export const tables = {
  "wave-pools": "Wave pools",
  "squad-cells": "Squad cells",
  characters: "Characters",
  scenarios: "Scenarios",
  "ai-tasks": "AI tasks",
  incidents: "Incidents",
  "hud-lookup": "HUD keys",
} as const;

export type Dataset = keyof typeof tables;
export const datasets = Object.keys(tables) as Dataset[];
export type Row = Readonly<Record<string, string>>;

// Display aliases in the CU5 crosswalk. Keep the original scenario as the
// identifier for queries and joins.
export const mapNames: Record<string, string> = {
  a30_survival: "Zero Four",
  sur_b30_backshore: "Touchdown",
  sur_two_bridges: "High Roads",
  sur_c10_night: "Backwater",
  sur_ziggurat: "Ziggurat",
  sur_cesspool: "Cesspool",
  sur_plagueship: "Plague Ship",
  sur_e10_dockingbay: "Salvation",
  sur_e20_breakout: "Convict",
  sur_deliverance: "Deliverance",
};

export function csvPath(key: Dataset) {
  return `/firefight/cu5/${key}.csv`;
}

// The console takes a simulation incident. Each match route can repeat
// it, and the medal row key and the engine event are separate names.
export function medalPreviews(incidents: Row[]) {
  const commands = new Map<string, string>();
  for (const row of incidents) {
    if (!row.medal || !/^[a-z0-9_]{1,64}$/.test(row.incident ?? "")) continue;
    commands.set(row.medal, `mjolnir_medal_demo ${row.incident}`);
  }
  return commands;
}

// Task indices restart inside every scenario objective. Names are labels and
// may repeat even within the same objective. Keep all three fields in links.
export function taskHash(row: Row) {
  const query = new URLSearchParams({ map: row.scenario, objective: row.objective, task: row.task_index });
  return `#tasks?${query}`;
}

export function taskTree(rows: Row[], params: URLSearchParams) {
  const requested = params.has("map") || params.has("objective") || params.has("task");
  const current = requested
    ? rows.find((r) => r.scenario === params.get("map") && r.objective === params.get("objective") && r.task_index === params.get("task"))
    : rows.find((r) => r.follow === "player" && r.filter !== "none" && r.exhaustion) ?? rows[0];
  if (!current) return null;
  const map = rows.filter((r) => r.scenario === current.scenario);
  const objective = map.filter((r) => r.objective === current.objective);
  const byID = new Map(objective.map((r) => ["#" + r.task_index, r]));
  if (byID.size !== objective.length) return null;
  const path = [current];
  let node = current;
  while (node.parent !== "none") {
    const parent = byID.get(node.parent);
    if (!parent || path.includes(parent)) return null;
    path.unshift(parent);
    node = parent;
  }
  return {
    current, map, objective, path,
    children: objective.filter((r) => r.parent === "#" + current.task_index),
    siblings: objective.filter((r) => r !== current && r.parent === current.parent),
  };
}

// These checked-in files are UTF-8, one record per line. Preserve empty
// response indices, quoted bounds and literal zeroes. Reject schema drift.
export function readTable(csv: string): Row[] {
  const [header, ...lines] = csv.replace(/^\uFEFF/, "").trimEnd().split(/\r?\n/);
  const columns = header.split(",");
  if (!lines.length || new Set(columns).size !== columns.length || columns.some((k) => !/^[a-z][a-z_0-9]*$/.test(k))) {
    throw new Error("Invalid Firefight table header");
  }
  const token = /(?:"((?:[^"]|"")*)"|([^",]*)),/gy;
  return lines.map((line, i) => {
    const input = line + ",";
    const row: Record<string, string> = {};
    token.lastIndex = 0;
    for (const column of columns) {
      const match = token.exec(input);
      if (!match) throw new Error(`Invalid field on line ${i + 2}`);
      row[column] = match[1] === undefined ? match[2] : match[1].replaceAll('""', '"');
    }
    if (token.lastIndex !== input.length) throw new Error(`Extra field on line ${i + 2}`);
    return row;
  });
}

export const difficulties = ["easy", "normal", "heroic", "legendary"] as const;
export type Difficulty = (typeof difficulties)[number];
export type Plan = {
  wave: string;
  team: string;
  difficulty: Difficulty;
  players: number;
  round: number;
  dropship: boolean;
};

export const defaultPlan: Plan = {
  wave: "initial_wave", team: "covenant", difficulty: "normal", players: 1, round: 1, dropship: false,
};

// Keep links readable and omit default values. An explicit empty team
// means all factions. Unknown fields never become options or file names.
export function planHash(plan: Plan, row: string) {
  const params = new URLSearchParams();
  for (const key of Object.keys(defaultPlan) as (keyof Plan)[]) {
    if (plan[key] !== defaultPlan[key]) params.set(key, String(plan[key]));
  }
  if (row !== "0") params.set("row", row);
  return params.size ? `#planner?${params}` : "#planner";
}

export function readPlan(specs: Row[], params: URLSearchParams): { plan: Plan; row: string } {
  const pick = (key: "wave" | "team", field: string) => {
    const value = params.get(key);
    return value !== null && specs.some((s) => s[field] === value) ? value : defaultPlan[key];
  };
  const count = (key: "players" | "round") => {
    const value = params.get(key);
    return value && /^[1-4]$/.test(value) ? Number(value) : defaultPlan[key];
  };
  const wave = pick("wave", "wave_key");
  const row = specs.find((s) => s.wave_key === wave && s.row === params.get("row"))?.row ?? "0";
  return {
    plan: {
      wave, team: params.get("team") === "" ? "" : pick("team", "team"),
      difficulty: difficulties.find((d) => d === params.get("difficulty")) ?? defaultPlan.difficulty,
      players: count("players"), round: count("round"), dropship: params.get("dropship") === "true",
    },
    row,
  };
}

function admits(bounds: string, value: number) {
  if (bounds === "(0, 0)") return true;
  const pair = /^\((\d+), (\d+)\)$/.exec(bounds);
  if (!pair) throw new Error(`Invalid range ${bounds}`);
  return value >= Number(pair[1]) && value <= Number(pair[2]);
}

// The stock sample contains only (0, 0) set bounds. Avoid silently dropping
// that condition if projecting other templates or a newer build.
export function exclusions(row: Row, plan: Plan) {
  const reasons: string[] = [];
  if (row.difficulty_flags !== "none" && !row.difficulty_flags.split(" | ").includes(plan.difficulty)) {
    reasons.push(row.difficulty_flags.replaceAll(" | ", " or "));
  }
  if (!admits(row.player_bounds, plan.players)) reasons.push(`players ${row.player_bounds}`);
  if (!admits(row.round_bounds, plan.round)) reasons.push(`rounds ${row.round_bounds}`);
  if (row.set_bounds !== "(0, 0)") reasons.push(`unverified set range ${row.set_bounds}`);
  if (plan.dropship && row.blocks_dropship === "1") reasons.push("no dropships");
  return reasons;
}

/** Each total is for one instance of ONE candidate, never a sum over alternatives. */
export function projectPool(specs: Row[], cells: Row[], plan: Plan) {
  return specs
    .filter((spec) => spec.wave_key === plan.wave && (!plan.team || spec.team === plan.team))
    .map((spec) => {
      const reasons = exclusions(spec, plan);
      const members = cells.filter((cell) => cell.squad_tag === spec.squad_tag)
        .map((cell) => ({ cell, reasons: exclusions(cell, plan) }));
      const active = members.filter((m) => m.reasons.length === 0);
      if (!active.length) reasons.push(members.length ? "no matching cells" : "missing squad data");
      const sum = (key: string) => active.reduce((total, { cell }) => total + Number(cell[key]), 0);
      return { spec, reasons, members, normal: sum("normal_count"), swarm: sum("swarm_count") };
    });
}

export type Stage = "ordinary" | "beforeBoss" | "boss";
export type Progress = {
  difficulty: Difficulty;
  stage: Stage;
  minimum: boolean;
  current: number;
  carryover: number;
  peak: number;
  ships: { occupants: number; crew: number }[];
};

/** Ordinary-wave HUD target, before transport, hill or timing gates. */
export function waveProgress(p: Progress) {
  const beforeBoss = { easy: 3, normal: 3, heroic: 4, legendary: 6 };
  const threshold = p.stage === "boss" ? 0 : p.minimum ? 3 : p.stage === "ordinary" ? 6 : beforeBoss[p.difficulty];
  const ships = p.ships.map(({ occupants, crew }) => Math.max(0, occupants - crew));
  const aboard = ships.reduce((sum, count) => sum + count, 0);
  const counted = p.current + p.carryover + aboard;
  const left = Math.max(0, counted - threshold);
  const peak = Math.max(p.peak, left);
  return { threshold, ships, aboard, counted, left, peak, fraction: peak > 0 ? 1 - left / peak : null };
}

export function searchRows(rows: Row[], query: string) {
  const terms = query.toLowerCase().split(/\s+/).filter(Boolean);
  if (!terms.length) return rows;
  return rows.filter((row) => {
    const text = [...Object.values(row), mapNames[row.scenario] ?? ""].join(" ").toLowerCase();
    return terms.every((term) => text.includes(term));
  });
}

export function characterNames(weights: string) {
  return Array.from(new Set(weights.split(" | ").filter(Boolean).map((s) => s.replace(/ x\d+$/, ""))));
}

// Related records are exact matches. A query for "grunt" would also find
// grunt_major, and a base squad tag can be a prefix of a Heroic variant.
export function relatedRows(rows: Row[], field: string, value: string) {
  return rows.filter((row) => field === "character_weights"
    ? characterNames(row.character_weights ?? "").includes(value)
    : Object.hasOwn(row, field) && row[field] === value);
}
