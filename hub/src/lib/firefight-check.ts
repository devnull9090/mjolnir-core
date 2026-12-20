/** The manually saved aggregate from /pve save. Keep the projection as small
 * as the Lua writer and reject inconsistent counts before deriving rates. */
const units = new Set([
  "Grunt", "Elite", "Jackal", "Brute", "Hunter", "Marine", "Flood carrier", "Flood Elite", "Flood human",
  "Flood tank", "Sentinel",
]);

function invalid(): never {
  throw new Error("Incomplete or inconsistent HUD check. Save a fresh copy with /pve save.");
}

function counts<K extends string>(o: unknown, ...keys: K[]): Record<K, number> {
  if (!o || typeof o !== "object" || Array.isArray(o)) invalid();
  const values = {} as Record<K, number>;
  for (const k of keys) {
    const n = (o as Record<string, unknown>)[k];
    if (typeof n !== "number" || !Number.isInteger(n) || n < 0 || n > 0x7fffffff) invalid();
    values[k] = n;
  }
  return values;
}

export function readCheck(input: unknown) {
  if (!input || typeof input !== "object" || !("format" in input) || input.format !== "mjolnir-pve-check-v1") invalid();
  const { role, check, families } = input as Record<string, unknown>;
  if ((role !== "host" && role !== "guest") || !Array.isArray(families) || families.length > units.size) invalid();
  const top = counts(input, "kills", "headshots", "deaths", "dropped");
  const d = counts(check, "kill", "death", "bot", "absent", "unknown", "controlled", "unreadable",
    "handles", "addresses", "duplicates", "grunt", "elite", "specialist", "withoutBody");
  const signals = d.grunt + d.elite + d.specialist;
  const missed = d.absent + d.unknown + d.controlled + d.unreadable;
  const reads = d.handles + d.addresses;
  if (top.headshots > top.kills || top.kills + d.duplicates > d.kill || top.deaths > d.death ||
      missed + reads !== d.kill + d.death || reads < top.kills + d.duplicates + top.deaths ||
      signals > d.kill || d.withoutBody > missed || d.withoutBody > d.kill - top.kills - d.duplicates) invalid();

  const seen = new Set<string>();
  const matched = { grunt: 0, elite: 0, specialist: 0 };
  let total = 0;
  const rows = families.map((raw: unknown) => {
    const row = counts(raw, "kills", "grunt", "elite", "specialist");
    const unit = (raw as Record<string, unknown>).unit;
    const none = row.kills - row.grunt - row.elite - row.specialist;
    if (typeof unit !== "string" || !units.has(unit) || seen.has(unit) || row.kills === 0 || none < 0) invalid();
    seen.add(unit);
    matched.grunt += row.grunt;
    matched.elite += row.elite;
    matched.specialist += row.specialist;
    total += row.kills;
    return { unit, ...row, none };
  });
  const paired = matched.grunt + matched.elite + matched.specialist;
  const repeatHints = signals - paired - d.withoutBody;
  if (total !== top.kills || matched.grunt > d.grunt || matched.elite > d.elite || matched.specialist > d.specialist ||
      repeatHints < 0 || repeatHints > d.duplicates) invalid();
  return { ...top, role, check: d, families: rows, paired, repeatHints };
}

export type HudSnapshot = ReturnType<typeof readCheck>;
