// Cross-check the public research tables and the planner using the files
// that readers download. No installed game or hosted services needed.
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import {
  csvPath, defaultPlan, difficulties, mapNames, planHash, projectPool, readPlan, readTable, relatedRows, searchRows, waveProgress,
  type Dataset, type Plan, type Progress, type Row,
} from "../src/lib/firefight";

function read(key: Dataset, count: number) {
  const rows = readTable(readFileSync("public" + csvPath(key), "utf8"));
  assert.equal(rows.length, count, key);
  return rows;
}
function unique(rows: Row[], keys: string[]) {
  const ids = new Set(rows.map((r) => keys.map((key) => r[key]).join("/")));
  assert.equal(ids.size, rows.length, "duplicate " + keys.join("/"));
  return ids;
}
const waves = read("wave-pools", 179);
const cells = read("squad-cells", 521);
const characters = read("characters", 37);
const scenarios = read("scenarios", 10);
const tasks = read("ai-tasks", 538);
const incidents = read("incidents", 396);
const hud = read("hud-lookup", 242);

assert.deepEqual(readTable('\uFEFFa,b,c\r\n0,"(1, 4)",\r\n"x""y",1,2\r\n'),
  [{ a: "0", b: "(1, 4)", c: "" }, { a: 'x"y', b: "1", c: "2" }]);
for (const csv of ["", "id,id\n1,2", "a,b\n1", "a,b\n1,2,3", 'a,b\n1,"2']) {
  assert.throws(() => readTable(csv));
}
unique(waves, ["wave_key", "row"]);
assert.equal(planHash(defaultPlan, "0"), "#planner");
for (const spec of waves) {
  for (const team of [spec.team, ""]) {
    const plan: Plan = { wave: spec.wave_key, team, difficulty: "legendary", players: 3, round: 2, dropship: true };
    const hash = planHash(plan, spec.row);
    assert.deepEqual(readPlan(waves, new URLSearchParams(hash.split("?")[1])), { plan, row: spec.row });
  }
}
assert.deepEqual(readPlan(waves, new URLSearchParams(
  "wave=unknown&row=9999&team=unknown&players=9&round=-2&difficulty=unknown&dropship=no"
)), { plan: defaultPlan, row: "0" });
unique(cells, ["squad_tag", "cell"]);
const squadTags = new Set(waves.map((s) => s.squad_tag));
assert.equal(squadTags.size, 111);
assert.deepEqual(squadTags, new Set(cells.map((c) => c.squad_tag)));
assert.equal(new Set(waves.map((s) => s.wave_key)).size, 14);
const classic = waves.filter((s) => !["sentinel", "grunts"].includes(s.wave_key));
assert.equal(classic.length, 177);
const classicTags = new Set(classic.map((s) => s.squad_tag));
assert.equal(classicTags.size, 109);
assert.equal(cells.filter((c) => classicTags.has(c.squad_tag)).length, 514);
assert.equal(cells.filter((r) => r.player_bounds === "(3, 4)").length, 129);
const choices = cells.flatMap((c) => c.character_weights.split(" | ").filter(Boolean).map((choice) => choice.replace(/ x\d+$/, "")));
assert.deepEqual(new Set(choices), unique(characters, ["character"]));
assert.ok([...cells, ...waves].every((r) => r.set_bounds === "(0, 0)"));
const flood = waves.filter((s) => s.team === "flood");
assert.equal(flood.length, 69);
assert.ok(flood.every((s) => s.blocks_dropship === "1"));

const maps = unique(scenarios, ["scenario"]);
assert.deepEqual(new Set(Object.keys(mapNames)), maps);
assert.equal(searchRows(tasks, "Touchdown").length, 72);
assert.equal(relatedRows(cells, "squad_tag", "sq_surv_cov_grunts_tier1").length, 5);
assert.equal(relatedRows(characters, "character", "grunt").length, 1);
assert.ok(relatedRows(cells, "character_weights", "grunt").every((r) => /\bgrunt x/.test(r.character_weights)));
const ids = unique(tasks, ["scenario", "objective", "task_index"]);
for (const task of tasks) {
  assert.ok(maps.has(task.scenario));
  if (task.parent !== "none") {
    assert.ok(ids.has([task.scenario, task.objective, task.parent.slice(1)].join("/")), "missing task parent");
  }
}
for (const map of scenarios) {
  const local = tasks.filter((t) => t.scenario === map.scenario);
  assert.equal(local.length, Number(map.tasks));
  assert.equal(local.filter((t) => t.follow.startsWith("player")).length, Number(map.player_or_front));
  assert.equal(local.filter((t) => t.flags.includes("magic player sight")).length, Number(map.magic_sight));
}
const sum = (key: string) => scenarios.reduce((n, map) => n + Number(map[key]), 0);
assert.equal(sum("areas"), 632);
assert.equal(sum("firing_positions"), 16164);
const modes = Object.keys(scenarios[0]).filter((key) => /^(firefight|survival)/.test(key));
assert.equal(modes.length, 9);
assert.equal(modes.reduce((n, key) => n + sum(key), 0), 72);

unique(hud, ["kind", "row_key"]);
unique(incidents, ["source", "definition", "response"]);
const medals = new Map(hud.filter((r) => r.kind === "medal").map((r) => [r.row_key, r.texture_asset_name]));
assert.equal(medals.size, 119);
assert.equal(hud.filter((r) => r.kind === "unit").length, 39);
assert.equal(hud.filter((r) => r.kind === "damage").length, 84);
assert.equal(incidents.filter((r) => !r.response).length, 64);
assert.equal(incidents.filter((r) => r.mode_flags.includes("firefight")).length, 332);
const awards = incidents.filter((r) => r.medal);
assert.equal(new Set(awards.map((r) => r.medal)).size, 77);
for (const r of awards) {
  assert.ok(r.medal_texture && r.medal_texture !== "T_Medals_Undefined");
  assert.equal(medals.get(r.medal), r.medal_texture, r.medal);
}
assert.equal(searchRows(incidents, "MULTIKILL_X2 medal_multikill_2").length, 2);
assert.equal(relatedRows(incidents, "medal", "medal_multikill_2").length, 2);
assert.equal(searchRows(hud, "jackel")[0].texture_asset_name, "T_UnitType_Jackal1");

function candidates(plan: Partial<Plan>) {
  return projectPool(waves, cells, { ...defaultPlan, ...plan }).filter((c) => !c.reasons.length);
}
for (const players of [1, 2, 3, 4]) {
  for (const round of [1, 2, 3, 4]) {
    const first = candidates({ players, round })[0];
    assert.equal(first.spec.squad_tag, "sq_surv_cov_grunts_tier1");
    assert.equal(first.normal, 4 + Number(players >= 3) + Number(round >= 2));
    assert.equal(first.swarm, 0);
  }
}
assert.equal(candidates({ team: "flood", dropship: true }).length, 0);
assert.equal(candidates({ team: "sentinel", wave: "sentinel", dropship: true }).length, 0);
assert.equal(candidates({ team: "sentinel", wave: "sentinel" })[0].normal, 3);
assert.ok(candidates({ difficulty: "heroic" }).length > candidates({ difficulty: "normal" }).length);
const example: Progress = {
  difficulty: "normal", stage: "ordinary", minimum: false, current: 9, carryover: 2, peak: 12,
  ships: [{ occupants: 5, crew: 2 }, { occupants: 1, crew: 2 }, { occupants: 0, crew: 0 }, { occupants: 0, crew: 0 }],
};
const result = waveProgress(example);
assert.deepEqual(result.ships, [3, 0, 0, 0]);
assert.equal(result.counted, 14);
assert.equal(result.left, 8);
assert.equal(Math.round(result.fraction! * 100), 33);
for (const [i, difficulty] of difficulties.entries()) {
  assert.equal(waveProgress({ ...example, difficulty, stage: "beforeBoss" }).threshold, [3, 3, 4, 6][i]);
  assert.equal(waveProgress({ ...example, difficulty, minimum: true }).threshold, 3);
  assert.equal(waveProgress({ ...example, difficulty, stage: "boss", minimum: true }).threshold, 0);
}
const grounded = { ...example, ships: [], carryover: 0, peak: 8 };
assert.equal(waveProgress({ ...grounded, current: 8 }).fraction, 0.75);
assert.equal(waveProgress({ ...grounded, current: 10 }).fraction, 0.5);
assert.equal(waveProgress({ ...grounded, current: 15 }).fraction, 0);
assert.equal(waveProgress({ ...grounded, current: 2 }).fraction, 1);
assert.equal(waveProgress({ ...grounded, current: 2, peak: 0 }).fraction, null);
console.log("Firefight tables, joins, wave conditions and progress verified.");
