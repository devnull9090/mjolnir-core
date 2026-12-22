/**
 * What a look's pieces are called on the site.
 *
 * A look holds tag names only. `mjolnir customization` can write the game's
 * own names to src/generated/looks-catalog.json, and next.config.ts inlines
 * that file when it exists; without it, or for a tag it does not have, the
 * name is read out of the tag: `MasterChief.MKV_Black_001` is "MKV Black".
 */
import type { LookDocument } from "../kit/types";

/** Tag name to display name and entitlement package (empty: everyone has it). */
export type LookCatalog = Record<string, { name?: string; package?: string | null }>;

let catalog: LookCatalog | null = null;
function inlined(): LookCatalog {
  if (!catalog) {
    // Written out in full: the bundler replaces exactly this expression.
    const text = process.env.LOOKS_CATALOG;
    catalog = text ? (JSON.parse(text) as LookCatalog) : {};
  }
  return catalog;
}

/** `AssaultRifle` to `Assault Rifle`, `MKV_Black` to `MKV Black`. */
function spaced(token: string): string {
  return token
    .replace(/_/g, " ")
    .replace(/([a-z])([A-Z])/g, "$1 $2")
    .replace(/([A-Z])([A-Z][a-z])/g, "$1 $2");
}

/** By tag in any spelling: tags have no case in the game, which may write one either way. */
const byTag = new WeakMap<LookCatalog, Map<string, LookCatalog[string]>>();
function entry(tag: string, names: LookCatalog): LookCatalog[string] | undefined {
  let index = byTag.get(names);
  if (!index) {
    index = new Map(Object.entries(names).map(([t, e]) => [t.toLowerCase(), e]));
    byTag.set(names, index);
  }
  return index.get(tag.toLowerCase());
}

export function pieceName(tag: string, names: LookCatalog = inlined()): string {
  const known = entry(tag, names)?.name?.trim();
  if (known) return known;
  const parts = tag.split(".").slice(2);
  // The trailing number tells apart the pieces of one series; most have one.
  const [, stem, number] = /^(.*?)(?:_(\d+))?$/.exec(parts[parts.length - 1])!;
  const n = Number(number ?? 1);
  return spaced(stem || parts[parts.length - 1]) + (n > 1 ? ` ${n}` : "");
}

/** How the game hands out a package, in words; null for what everyone has. */
function unlockName(pkg: string | null | undefined): string | null {
  const name = pkg?.replace(/^Blam\.CustomizationPackage\./, "");
  if (!name || name === "None") return null;
  if (name.startsWith("ChallengeMastery_")) return "Challenge reward";
  if (name.startsWith("WaypointUnlock_")) return "Halo Waypoint reward";
  return `${spaced(name)} pack`;
}

export interface LookPiece {
  /** Where it goes: "Armor set", "Helmet" or the weapon. */
  slot: string;
  name: string;
  tag: string;
  /** What unlocks it, when the catalog says. */
  unlock: string | null;
}

/** A look's pieces in reading order: armor, helmet, then weapons by name. */
export function lookPieces(look: LookDocument, names: LookCatalog = inlined()): LookPiece[] {
  const piece = (slot: string, tag: string): LookPiece => ({
    slot,
    name: pieceName(tag, names),
    tag,
    unlock: unlockName(entry(tag, names)?.package),
  });
  const pieces: LookPiece[] = [];
  if (look.armor) {
    pieces.push(piece("Armor set", look.armor.set));
    if (look.armor.helmet) pieces.push(piece("Helmet", look.armor.helmet));
  }
  const weapons = Object.entries(look.weapons ?? {}).map(([object, skin]) => piece(pieceName(object, names), skin));
  return [...pieces, ...weapons.sort((a, b) => a.slot.localeCompare(b.slot))];
}

/**
 * What a shared look can be filtered by. Objects are gameplay tags of the
 * game's customization tables (CU5); one missing here can still be shared
 * and searched, it just has no entry in the menu.
 */
export const LOOK_SUBJECTS: { tag: string; name: string }[] = [
  { tag: "Blam.Customization.MasterChief", name: "Armor" },
  ...[
    "AssaultRifle",
    "BattleRifle",
    "BeamRifle",
    "BrutePlasmaRifle",
    "EnergySword",
    "FuelRod",
    "Magnum",
    "NeedleRifle",
    "Needler",
    "PlasmaPistol",
    "PlasmaRifle",
    "SMG",
    "SentinelBeam",
    "Shotgun",
    "SniperRifle",
    "Spiker",
    "Spnkr",
  ].map((o) => ({ tag: `Blam.Customization.${o}`, name: pieceName(`Blam.Customization.${o}`) })),
];
