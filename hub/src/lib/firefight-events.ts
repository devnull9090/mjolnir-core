/** Host report review. Preserve recorder order, including separate kills in
 * the same millisecond. Never convert an event pattern into an AI tally. */
export const maxReportBytes = 12 * 1024 * 1024;

// Mirrors the public event fields in api/matches.ts. Both the local recorder
// and GET /matches/{id} write both seats. Don't guess -1 for missing seats.
type Incident = {
  t_ms: number;
  type: string;
  cause: number;
  effect: number;
  weapon: string | null;
  modifier: number;
};

function integer(v: unknown, min: number, max: number): v is number {
  return typeof v === "number" && Number.isInteger(v) && v >= min && v <= max;
}

function parseEvent(raw: unknown, index: number): Incident {
  if (raw && typeof raw === "object" && !Array.isArray(raw)) {
    const { t_ms, type, cause, effect, weapon, modifier } = raw as Record<string, unknown>;
    if (integer(t_ms, 0, 6 * 3600 * 1000) && typeof type === "string" && /^[a-z0-9_]{1,40}$/.test(type)
      && integer(cause, -1, 15) && integer(effect, -1, 15)
      && (weapon == null || (typeof weapon === "string" && /^[A-Za-z0-9_]{1,48}$/.test(weapon)))
      && (modifier == null || integer(modifier, 0, 64))) {
      return { t_ms, type, cause, effect, weapon: weapon ?? null, modifier: modifier ?? 0 };
    }
  }
  throw new Error(`Check event ${index + 1}. Expected a time in milliseconds, incident type and two seats from −1 to 15, with optional weapon and modifier.`);
}

// Same boundaries and sequences as MJOLNIRHud/Scripts/pve.lua. A report
// has no actor identity, bot roster or queue drain boundaries.
export const patterns = {
  grunt: ["kill_grunt", "kill_infantry_comm", "kill_enemy_infantry"],
  elite: ["kill_elite", "kill_enemy_leader", "kill_leader_comm"],
  specialist: ["kill_enemy_specialist", "kill_specialist_comm"],
} as const;
export type Hint = keyof typeof patterns;
const kinds = Object.keys(patterns) as Hint[];
const boundaries = new Set(["kill", "death", "suicide", "kill_betrayal", "player_spawn", "game_over", "round_over"]);

export function isCandidate(e: Pick<Incident, "type" | "cause" | "effect">) {
  return e.type === "kill" && integer(e.cause, 0, 15) && e.effect === -1;
}

function inspect(events: Incident[], index: number) {
  const kill = events[index];
  const markers: string[] = [];
  const window = [];
  const damage = kill.weapon && kill.weapon !== "Invalid" && kill.weapon !== "None";
  for (let j = index + 1; j <= index + 10 && j < events.length; j++) {
    const e = events[j];
    const elapsed = e.t_ms - kill.t_ms;
    if (elapsed < 0 || elapsed > 10 || boundaries.has(e.type)) break;
    const label = !e.type.startsWith("kill_") ? "Other event"
      : !damage ? "Missing damage"
      : e.cause !== kill.cause || e.effect !== -1 ? "Other seats"
      : e.weapon !== kill.weapon ? "Other damage"
      : e.modifier !== kill.modifier ? "Other modifier" : "Marker";
    if (label === "Marker") markers.push(e.type);
    window.push({ type: e.type, elapsed, label });
  }
  const hint = kinds.find((kind) => patterns[kind].length === markers.length &&
    patterns[kind].every((name, i) => name === markers[i]));
  const reason = hint ? "Complete sequence" : !damage ? "Missing damage type" :
    markers.length ? "Partial or conflicting sequence" : "No matching markers";
  return { number: index + 1, kill, hint, reason, window };
}

export type Candidate = ReturnType<typeof inspect>;

export function reviewMatch(report: unknown) {
  const raw = report && typeof report === "object" && "events" in report ? report.events : report;
  if (!Array.isArray(raw)) throw new Error("Choose a match JSON file with an events array.");
  if (raw.length > 20000) throw new Error("A report can contain up to 20,000 events.");
  const events = raw.map(parseEvent);
  const candidates: Candidate[] = [];
  const times = new Map<number, number>();
  const totals = {
    events: events.length, kills: 0, seatedTargets: 0, bothUnseated: 0, candidates: 0,
    grunt: 0, elite: 0, specialist: 0, noHint: 0, sharedTime: 0, unseatedAttackerDeaths: 0,
  };
  for (const [index, e] of events.entries()) {
    if (e.type === "death" && e.cause === -1 && e.effect >= 0) totals.unseatedAttackerDeaths++;
    if (e.type !== "kill") continue;
    totals.kills++;
    if (isCandidate(e)) {
      const candidate = inspect(events, index);
      candidates.push(candidate);
      totals.candidates++;
      totals[candidate.hint ?? "noHint"]++;
      times.set(e.t_ms, (times.get(e.t_ms) ?? 0) + 1);
    } else if (e.effect >= 0) totals.seatedTargets++;
    else totals.bothUnseated++;
  }
  for (const count of times.values()) if (count > 1) totals.sharedTime += count;
  return { totals, candidates };
}

export type Review = ReturnType<typeof reviewMatch>;

// No source fields, seats, identifiers, names or weapon strings in downloads.
export function reviewSummary(review: Review) {
  return {
    format: "mjolnir-event-review-v1",
    scope: "Whole report. Seat 0–15 killing seat −1 is a candidate. Hints cannot identify a victim or confirm AI kills.",
    ...review.totals,
  };
}

export function publicMatchId(value: string | null) {
  return value && /^[0-9a-f]{8}-(?:[0-9a-f]{4}-){3}[0-9a-f]{12}$/i.test(value) ? value : null;
}

// An invented burst followed by an incomplete sequence, two kills sharing a
// timestamp, a seated victim and a death from an unknown cause.
export function exampleReview() {
  const events = [];
  for (let i = 0; i < 5; i++) {
    const t_ms = 12000 + Math.floor(i * 1.5);
    const base = { t_ms, cause: 0, effect: -1, weapon: "FragGrenade" };
    events.push({ ...base, type: "kill" });
    if (i) events.push({ ...base, type: `multikill_x${i + 1}` });
    for (const type of i === 4 ? patterns.specialist : patterns.grunt) events.push({ ...base, type });
  }
  events.push(
    { t_ms: 18500, type: "kill", cause: 1, effect: -1, weapon: "AssaultRifle", modifier: 1 },
    { t_ms: 18500, type: "kill_elite", cause: 1, effect: -1, weapon: "AssaultRifle", modifier: 1 },
    { t_ms: 18500, type: "kill", cause: 0, effect: -1, weapon: "Melee" },
    { t_ms: 21100, type: "kill", cause: 0, effect: 1, weapon: "PlasmaRifle" },
    { t_ms: 27500, type: "death", cause: -1, effect: 0 },
  );
  return reviewMatch(events);
}
