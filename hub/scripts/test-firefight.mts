// Cross-check the public research tables and the planner using the files
// that readers download. No installed game or hosted services needed.
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import {
  csvPath, defaultPlan, difficulties, mapNames, medalPreviews, planHash, projectPool, readPlan, readTable, relatedRows, searchRows, taskHash, taskTree, waveProgress,
  type Dataset, type Plan, type Progress, type Row,
} from "../src/lib/firefight";
import { exampleReview, patterns, publicMatchId, reviewMatch, reviewSummary } from "../src/lib/firefight-events";
import { readCheck } from "../src/lib/firefight-check";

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
const paths = [0, 0, 0, 0, 0, 0];
let leaves = 0;
for (const task of tasks) {
  assert.ok(maps.has(task.scenario));
  const params = new URLSearchParams(taskHash(task).split("?")[1]);
  const tree = taskTree(tasks, params)!;
  assert.equal(tree.current, task);
  assert.equal(tree.path.at(-1), task);
  assert.equal(tree.path[0].parent, "none");
  assert(tree.path.every((r, i) => tree.objective.includes(r) && (!i || r.parent === "#" + tree.path[i - 1].task_index)));
  assert.deepEqual(tree.children, tree.objective.filter((r) => r.parent === "#" + task.task_index));
  assert.deepEqual(tree.siblings, tree.objective.filter((r) => r.parent === task.parent && r !== task));
  paths[tree.path.length - 1]++;
  if (!tree.children.length) leaves++;
  if (task.parent !== "none") {
    assert.ok(ids.has([task.scenario, task.objective, task.parent.slice(1)].join("/")), "missing task parent");
  }
}
assert.deepEqual(paths, [76, 150, 205, 88, 15, 4]);
assert.equal(leaves, 378);
assert.equal(new Set(tasks.map((r) => r.scenario + "/" + r.objective)).size, 12);
assert.equal(taskTree(tasks, new URLSearchParams())?.current.task, "sent_hero_follow");
const zig = new URLSearchParams("map=sur_ziggurat&objective=obj_ziggurat_survival&task=66");
assert.deepEqual(taskTree(tasks, zig)?.path.map((r) => r.task_index), ["28", "46", "47", "64", "65", "66"]);
const invalidTasks = [{ ...tasks[0], parent: "#1" }, { ...tasks[1], parent: "#0" }];
const rootTask = new URLSearchParams(taskHash(tasks[0]).split("?")[1]);
assert.equal(taskTree(invalidTasks, rootTask), null, "parent cycle");
assert.equal(taskTree(invalidTasks.slice(0, 1), rootTask), null, "missing parent");
assert.equal(taskTree([tasks[0], tasks[0]], rootTask), null, "duplicate index");
assert.equal(taskTree(tasks, new URLSearchParams("map=sur_cesspool&objective=obj_survival&task=0")), null);
assert.equal(taskTree(tasks, new URLSearchParams("task=27")), null);
assert.equal(taskTree([], new URLSearchParams()), null);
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
const previews = medalPreviews(incidents);
assert.equal(previews.size, 77);
assert.equal(previews.get("medal_multikill_2"), "mjolnir_medal_demo multikill_x2");
assert.equal(previews.get("survival_hero"), "mjolnir_medal_demo hero");
assert.equal(medalPreviews([{ incident: "hero\nquit", medal: "survival_hero" }]).size, 0);
for (const r of awards) {
  assert.equal(previews.get(r.medal), "mjolnir_medal_demo " + r.incident);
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

// Saved reports lack actor identities. The only output is a classification of
// the ordered event window. Use invented events, including collisions.
const kill = { type: "kill", cause: 0, effect: -1, t_ms: 1000, weapon: "TestWeapon" };
const grunt = patterns.grunt.map((type) => ({ ...kill, type }));
const ignored = { ...kill, type: "multikill_x2" };
function hint(...rows: unknown[]) {
  return reviewMatch([kill, ...rows]).candidates[0].hint;
}
for (const [kind, names] of Object.entries(patterns)) {
  for (const name of names) assert(incidents.some((i) => i.incident === name), name);
  assert.equal(hint(...names.map((type) => ({ ...kill, type, modifier: null }))), kind);
}
assert.equal(hint(...Array(7).fill(ignored), ...grunt.map((g) => ({ ...g, t_ms: 1010 }))), "grunt");
assert.equal(hint(...Array(8).fill(ignored), ...grunt), undefined);
assert.equal(hint(...grunt.map((g) => ({ ...g, t_ms: 1011 }))), undefined);
assert.equal(hint({ ...ignored, t_ms: 999 }, ...grunt), undefined);
for (const type of ["kill", "death", "suicide", "kill_betrayal", "player_spawn", "game_over", "round_over"]) {
  assert.equal(hint({ ...kill, type }, ...grunt), undefined);
}
for (const other of [{ weapon: "Other" }, { cause: 2 }, { modifier: 1 }, { effect: 2 }]) {
  const mismatch = { ...grunt[0], ...other };
  assert.equal(hint(mismatch, grunt[1], grunt[2]), undefined);
  assert.equal(hint(mismatch, ...grunt), "grunt");
}
for (const weapon of [null, undefined, "None", "Invalid"]) {
  const rows = [kill, ...grunt].map((e) => ({ ...e, weapon }));
  assert.equal(reviewMatch(rows).candidates[0].reason, "Missing damage type");
}
assert.equal(hint(grunt[1], grunt[0], grunt[2]), undefined);
assert.equal(hint(...grunt, { ...kill, type: "kill_elite" }), undefined);
assert.equal(hint(...grunt, ...grunt), undefined);
const report = reviewMatch({
  players: [{ name: "Discard" }], chat: ["Discard"], id: "Discard",
  events: [
    { ...kill, effect: 1 }, { ...kill, cause: -1 }, { ...kill, cause_pos: [123, 45, 6], name: "Discard" },
    ...grunt, kill, ...grunt, { ...kill, cause: 15 }, { ...kill, type: "death", cause: -1, effect: 0 },
  ],
});
assert.deepEqual(report.totals, {
  events: 12, kills: 5, seatedTargets: 1, bothUnseated: 1, candidates: 3, grunt: 2, elite: 0,
  specialist: 0, noHint: 1, sharedTime: 3, unseatedAttackerDeaths: 1,
});
assert.deepEqual(report.candidates.map((r) => r.number), [3, 7, 11]);
assert.doesNotMatch(JSON.stringify(report), /Discard|cause_pos/);
assert.doesNotMatch(JSON.stringify(reviewSummary(report)), /Discard|TestWeapon|t_ms|modifier|effect|cause|window/);
assert.equal(exampleReview().totals.grunt, 4);
assert.equal(exampleReview().totals.specialist, 1);
assert.equal(exampleReview().totals.noHint, 2);
assert.equal(reviewMatch({ events: [] }).totals.candidates, 0);
assert.equal(reviewMatch(Array(20000).fill(kill)).totals.sharedTime, 20000);
for (const broken of [null, {}, "[]", { events: {} }, [null], Array(20001).fill(kill)]) {
  assert.throws(() => reviewMatch(broken));
}
for (const bad of [{ t_ms: -1 }, { t_ms: 21600001 }, { effect: -2 }, { effect: undefined }, { cause: 16 },
  { cause: 0.5 }, { modifier: 65 }, { modifier: "0" }, { type: "bad name" }, { weapon: "bad/name" }]) {
  assert.throws(() => reviewMatch([kill, { ...kill, ...bad }]), /event 2/);
}
const id = "98765432-abcd-4abc-9213-000000000001";
assert.equal(publicMatchId(id), id);
for (const invalid of [null, "", "other", "../" + id, id + "?b", "https://example.org/" + id]) {
  assert.equal(publicMatchId(invalid), null);
}
console.log("Firefight review windows, collisions, report limits and summary projection verified.");

// The real /pve save command produces this fixture in test_multiplayer_ui.lua.
const snapshot = JSON.parse(readFileSync("src/app/docs/firefight/check-example.json", "utf8"));
const hudCheck = readCheck({ ...snapshot, id: "Discard", check: { ...snapshot.check, address: "Discard" } });
assert.doesNotMatch(JSON.stringify(hudCheck), /Discard/);
assert.equal(hudCheck.paired, 3);
assert.equal(hudCheck.repeatHints, 0);
assert.equal(hudCheck.families.find((r) => r.unit === "Grunt")!.none, 1);
assert.equal(readCheck({ ...snapshot, role: "guest", check: { ...snapshot.check, grunt: 2 } }).repeatHints, 1);
for (const bad of [null, {}, { ...snapshot, format: "unrecognized" }, { ...snapshot, kills: 5 },
  { ...snapshot, headshots: 5 }, { ...snapshot, deaths: -1 }, { ...snapshot, role: "invalid" },
  { ...snapshot, check: { ...snapshot.check, handles: 6 } }, { ...snapshot, check: { ...snapshot.check, grunt: 3 } },
  { ...snapshot, check: { ...snapshot.check, withoutBody: 2 } },
  { ...snapshot, families: [] }, { ...snapshot, families: [...snapshot.families, snapshot.families[0]] },
  ...[{ unit: "unknown" }, { unit: "Grunt" }, { kills: -1 }, { specialist: 1 }, { grunt: "0" }].map((change) => ({
    ...snapshot, families: [{ ...snapshot.families[0], ...change }, ...snapshot.families.slice(1)],
  }))]) assert.throws(() => readCheck(bad));
console.log("HUD snapshot round trip, projection and counter consistency verified.");
