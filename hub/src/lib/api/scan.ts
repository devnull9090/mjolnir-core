/**
 * Verification of an uploaded .mjolnir archive.
 *
 * This is the line that keeps the content tier open to everyone: a content
 * release must be inert data the engine parses, never anything the machine
 * executes. Reject-by-default — unknown file kinds fail the scan rather
 * than slip through.
 *
 * Runs synchronously inside the /complete request for now. The contract
 * (findings recorded to release_scans, chunks to release_chunks) is what a
 * future Queue-consumer scanner would keep.
 */
import { Unzip, UnzipInflate } from "fflate";
import { z } from "zod";

import type { DeclaredChanges } from "./changes";
import { DeclaredChangesSchema, MAX_CHANGES_BYTES } from "./changes";
import type { Manifest } from "./manifest";
import { ManifestSchema } from "./manifest";
import {
  bankMember,
  checkBank,
  isShippedBank,
  MAX_ALL_BANKS_BYTES,
  MAX_BANK_BYTES,
  MAX_BANKS,
} from "./banks";
import { chunkIdToHex, parseTocChunkIds } from "./iostore";
import { forgePackageId, requiredForgePackages } from "./forge-content";
import { Sha256 } from "./sha256";
import { LOCAL_CHUNK_NUMBERS } from "./clients";
import { PrivacyScan, privacyMessage } from "../asset-privacy";
import { ArchiveLayout, PrivateAsset } from "./archive-layout";

// The direct upload stays under Cloudflare's 100 MB request limit.
// Larger archives come from R2 as a stream at /complete.
export { MAX_ARCHIVE_BYTES, MAX_MULTIPART_ARCHIVE_BYTES } from "../archive-limits";
/** Zip-bomb guard: decompressed total may not exceed this. */
const MAX_UNPACKED_BYTES = 2 * 1024 * 1024 * 1024;

export const SCANNER_VERSION = "ts-8";

/** File kinds a content archive may carry, by extension. */
const ALLOWED = new Set(["utoc", "ucas", "json", "md", "txt", "png", "jpg", "jpeg", "webp"]);

// EXR remains limited to declared map-local simulation textures.
const FluxStateSchema = z.object({
  height: z.literal("flux_state/height.exr"),
  velocity: z.literal("flux_state/velocity.exr"),
  centre: z.tuple([z.number(), z.number(), z.number()]),
  res: z.tuple([z.number().int().positive(), z.number().int().positive()]),
  cell: z.number().positive(),
  height_cm: z.number().positive(),
  capture: z.number().optional(),
});

const FluxHash = z.string().regex(/^[0-9a-f]{64}$/);
const FluxVector = z.tuple([z.number(), z.number(), z.number()]);
const FluxResolution = z.tuple([z.number().int().positive().max(1024), z.number().int().positive().max(1024)])
  .refine((values) => values.every((n) => (n & (n - 1)) === 0));
const FluxProvenanceSchema = z.object({
  schema: z.literal("mjolnir-flux-provenance-v1"),
  terrain_manifest_sha256: FluxHash, terrain_samples_sha256: FluxHash,
  water_geometry_sha256: FluxHash, capture_bed_sha256: FluxHash, settings_sha256: FluxHash,
  // A bake may seal further inputs (an erosion solve, rock geometry, a shore
  // source): any other key is one more SHA-256 and nothing else.
}).catchall(FluxHash);
const NamedFluxStateSchema = z.object({
  schema: z.literal("mjolnir-flux-state-v2"),
  height: z.string(), velocity: z.string(), ground: z.string(),
  centre: FluxVector, res: FluxResolution, cell: z.number().positive(),
  height_cm: z.number().positive().max(32000), capture: z.number(), origin: FluxVector,
  provenance: FluxProvenanceSchema,
  height_sha256: FluxHash.optional(), velocity_sha256: FluxHash.optional(), ground_sha256: FluxHash.optional(),
  // Cells of border the bake made safe to sample with wrap addressing.
  wrap_safe_band: z.number().int().min(0).max(64).optional(),
}).strict();
const NamedFluxDomainsSchema = z.array(z.object({
  id: z.string().regex(/^[a-z][a-z0-9_]*$/), playback: z.literal("baked"),
  domain: z.object({ centre: FluxVector, res: FluxResolution, cell: z.number().positive(), height: z.number().positive().max(32000) }),
  origin: FluxVector.optional(), provenance: FluxProvenanceSchema, state: NamedFluxStateSchema,
})).min(1).max(8);

function fluxTextures(
  manifest: Manifest | null,
  files: Record<string, Uint8Array>,
  sizes: Record<string, number>,
  hashes: Record<string, string>,
  err: (code: string, message: string) => void,
): Set<string> {
  const allowed = new Set<string>();
  if (manifest?.type !== "map") return allowed;
  let level;
  try {
    level = JSON.parse(new TextDecoder().decode(files["map/level.json"]));
  } catch {
    return allowed; // The map-file check reports invalid/missing JSON.
  }
  const rawState = level?.flux?.state;
  const hasFiles = Object.keys(sizes).some((name) => name.startsWith("map/flux_state/"));
  if (level?.flux?.domains != null || level?.flux?.schema === "mjolnir-flux-v2") {
    const domains = NamedFluxDomainsSchema.safeParse(level?.flux?.domains);
    if (level?.flux?.schema !== "mjolnir-flux-v2" || rawState != null || !domains.success) {
      err("bad_flux_state", "Named Flux water requires 1..8 valid baked domains and matching v2 state metadata, without legacy flux.state.");
      return allowed;
    }
    const ids = new Set<string>();
    for (const spec of domains.data) {
      if (ids.has(spec.id)) {
        err("bad_flux_state", `Duplicate Flux domain id: ${spec.id}.`);
        continue;
      }
      ids.add(spec.id);
      const state = spec.state, domain = spec.domain, prefix = `flux_state/${spec.id}`;
      const filesMatch = (["height", "velocity", "ground"] as const)
        .every((key) => state[key] === `${prefix}/${key}.exr`);
      const geometryMatches = state.centre.every((n, i) => Math.abs(n - domain.centre[i]) < 1)
        && JSON.stringify(state.res) === JSON.stringify(domain.res)
        && state.cell === domain.cell && state.height_cm === domain.height
        && JSON.stringify(state.origin) === JSON.stringify(spec.origin ?? [0, 0, 0])
        && JSON.stringify(state.provenance) === JSON.stringify(spec.provenance);
      if (!filesMatch || !geometryMatches) {
        err("bad_flux_state", `Flux ${spec.id} paths, geometry, origin and provenance must match its declared domain.`);
        continue;
      }
      const metadata = `map/${prefix}/state.json`;
      try {
        const copy = NamedFluxStateSchema.parse(JSON.parse(new TextDecoder().decode(files[metadata])));
        if (JSON.stringify(copy) !== JSON.stringify(state)) throw new Error("metadata differs");
      } catch {
        err("bad_flux_state", `${metadata} must match its level.flux.domains state.`);
      }
      for (const key of ["height", "velocity", "ground"] as const) {
        const name = `map/${state[key]}`;
        allowed.add(name);
        if (!(sizes[name] > 0)) err("flux_file_missing", `Baked water requires a nonempty ${name}.`);
        const seal = state[`${key}_sha256`];
        if (seal !== undefined && hashes[name] !== seal) err("bad_flux_state", `${name} differs from its sealed SHA-256.`);
      }
    }
    return allowed;
  }
  if (rawState == null && !hasFiles) return allowed;
  const state = FluxStateSchema.safeParse(rawState);
  if (!state.success) {
    err("bad_flux_state", "Baked water requires valid level.flux.state metadata naming flux_state/height.exr and velocity.exr.");
    return allowed;
  }
  try {
    const copy = FluxStateSchema.parse(JSON.parse(new TextDecoder().decode(files["map/flux_state/state.json"])));
    if (JSON.stringify(copy) !== JSON.stringify(state.data)) throw new Error("metadata differs");
  } catch {
    err("bad_flux_state", "map/flux_state/state.json must match level.flux.state.");
  }
  for (const relative of [state.data.height, state.data.velocity]) {
    const name = `map/${relative}`;
    allowed.add(name);
    if (!(sizes[name] > 0)) err("flux_file_missing", `Baked water requires a nonempty ${name}.`);
  }
  return allowed;
}

export interface Finding {
  level: "error" | "warning";
  code: string;
  message: string;
}

export interface ScanResult {
  verdict: "pass" | "fail";
  findings: Finding[];
  manifest: Manifest | null;
  /** The declared change list, when the archive carries a valid one. */
  changes: DeclaredChanges | null;
  /** Deduped raw 12-byte chunk IDs across every container in the archive. */
  chunkIds: Uint8Array[];
  containerCount: number;
  /** The Wwise banks the archive carries, by member name. */
  banks: string[];
  /** Launcher features the release needs (clients.ts), as measured from its
   *  containers: `local-chunk-numbers` for a shader library under a number a
   *  launcher up to 0.23 cannot load. Publishing can add to it. */
  requires: string[];
  /** The members the scan reads (`.json`, `.utoc`, `.bnk`), unzipped, so later steps
   *  (signature verification) never unzip a second time. Empty when the zip
   *  did not open. */
  files: Record<string, Uint8Array>;
  /** Every member's SHA-256 (hex) and size, directory entries included. */
  hashes: Record<string, string>;
  sizes: Record<string, number>;
}

/** IoStore chunk type ShaderCodeLibrary, the last byte of a chunk ID. */
export const SHADER_LIBRARY_CHUNK = 8;

/** Launchers up to 0.23 keep a shader library's cooked number in its Paks
 *  name and set aside a container outside these (docs/chunk_numbering.md). */
const OLD_LAUNCHER_NUMBERS = { min: 900, max: 999 };

/** The `pakchunk<N>` number a container's name starts with, if any. */
function cookedNumber(container: string): number | null {
  const base = container.slice(container.lastIndexOf("/") + 1);
  const m = /^pakchunk(\d+)/i.exec(base);
  return m ? Number(m[1]) : null;
}

/** Members read whole; everything else (container data, images) is hashed
 *  as it streams out and dropped: held whole beside the archive, a
 *  remastered map's containers went past the Worker's 128 MB. */
const READ_WHOLE = /\.(json|utoc|bnk)$/i;
const BANK = /\.bnk$/i;

/** How much of the archive is handed to the unzip at a time (unpack). */
const PUSH_SLICE = 256 * 1024;

interface Unpacked {
  files: Record<string, Uint8Array>;
  hashes: Record<string, string>;
  sizes: Record<string, number>;
}

/** The archive's members, streamed: `files` the ones READ_WHOLE keeps, the
 *  hash and size of each. Fed the archive a piece at a time (`push`), so it
 *  never needs the archive whole; `finish` throws on a broken zip or past
 *  MAX_UNPACKED_BYTES. */
function unpacker() {
  const out: Unpacked = { files: Object.create(null), hashes: Object.create(null), sizes: Object.create(null) };
  const layout = new ArchiveLayout();
  const open = new Set<string>();
  let unpacked = 0;
  let banks = 0;
  let retained = 0;
  let failure: unknown = null;
  const unzip = new Unzip((file) => {
    const privacy = new PrivacyScan(file.name);
    const keep = READ_WHOLE.test(file.name);
    const bank = BANK.test(file.name);
    const parts: Uint8Array[] = [];
    const hash = new Sha256();
    let size = 0;
    open.add(file.name);
    file.ondata = (e, chunk, final) => {
      if (failure) return;
      if (e) {
        failure = e;
        return;
      }
      size += chunk.length;
      unpacked += chunk.length;
      if (unpacked > MAX_UNPACKED_BYTES) {
        failure = new Error("unpacked size limit exceeded");
        file.terminate();
        return;
      }
      // Banks are held whole, so their caps stop the read, not the check after it.
      if (bank) banks += chunk.length;
      if (bank && (size > MAX_BANK_BYTES || banks > MAX_ALL_BANKS_BYTES)) {
        failure = new Error("bank size limit exceeded");
        file.terminate();
        return;
      }
      if (keep && !bank) retained += chunk.length;
      if (retained > 16 * 1024 * 1024) {
        failure = new Error("metadata size limit exceeded");
        file.terminate();
        return;
      }
      if (privacy.push(chunk)) {
        failure = new PrivateAsset();
        file.terminate();
        return;
      }
      hash.update(chunk);
      if (keep) parts.push(chunk.slice());
      if (final) {
        open.delete(file.name);
        out.sizes[file.name] = size;
        out.hashes[file.name] = hash.hex();
        if (keep) {
          const whole = new Uint8Array(size);
          let at = 0;
          for (const part of parts) {
            whole.set(part, at);
            at += part.length;
          }
          out.files[file.name] = whole;
        }
      }
    };
    file.start();
  });
  unzip.register(UnzipInflate);
  return {
    /** In slices: fflate inflates all the input it is handed in one go, so
     *  one push of the whole archive inflated a member whole, and the CE
     *  runtime's 92 MB container (37 MB packed) took the Worker past its
     *  memory (Cloudflare 1102, runtime 1.12.0, 2026-10-20). A slice
     *  inflates to a few MB at most, hashed and dropped. */
    push(bytes: Uint8Array, final: boolean) {
      if (failure) return;
      layout.push(bytes);
      if (bytes.length === 0) {
        if (final) unzip.push(bytes, true);
        return;
      }
      for (let at = 0; at < bytes.length; at += PUSH_SLICE) {
        unzip.push(bytes.subarray(at, at + PUSH_SLICE), final && at + PUSH_SLICE >= bytes.length);
        if (failure) return;
      }
    },
    finish(): Unpacked {
      if (failure) throw failure;
      if (open.size > 0) throw new Error("truncated member");
      layout.finish(out.sizes);
      return out;
    },
  };
}

function unpack(bytes: Uint8Array): Unpacked {
  const u = unpacker();
  u.push(bytes, true);
  return u.finish();
}

/** An archive scanned straight from a stream (R2's body): never held whole,
 *  so its size is not bounded by the Worker's memory. Also its SHA-256 and
 *  size, which a multipart upload cannot work out as it goes. Stops reading
 *  past `maxBytes`, failing the scan. */
export async function scanArchiveStream(
  stream: ReadableStream<Uint8Array>,
  maxBytes: number,
): Promise<{ scan: ScanResult; sha256: string; size: number }> {
  const u = unpacker();
  const hash = new Sha256();
  let size = 0;
  let unpacked: Unpacked | Error;
  const reader = stream.getReader();
  try {
    for (;;) {
      const { done, value } = await reader.read();
      if (done) {
        u.push(new Uint8Array(0), true);
        break;
      }
      size += value.length;
      if (size > maxBytes) {
        await reader.cancel();
        throw new Error(`archive is over ${maxBytes / (1024 * 1024)} MiB`);
      }
      hash.update(value);
      u.push(value, false);
    }
    unpacked = u.finish();
  } catch (e) {
    await reader.cancel().catch(() => {});
    unpacked = e instanceof Error ? e : new Error(String(e));
  } finally {
    reader.releaseLock();
  }
  return { scan: inspect(unpacked), sha256: hash.hex(), size };
}

export function scanArchive(bytes: Uint8Array): ScanResult {
  let unpacked: Unpacked | Error;
  try {
    unpacked = unpack(bytes);
  } catch (e) {
    unpacked = e instanceof Error ? e : new Error(String(e));
  }
  return inspect(unpacked);
}

/** The checks on an unpacked archive (or why it did not unpack). */
function inspect(unpacked: Unpacked | Error): ScanResult {
  const findings: Finding[] = [];
  const err = (code: string, message: string) => findings.push({ level: "error", code, message });
  const warn = (code: string, message: string) =>
    findings.push({ level: "warning", code, message });

  if (unpacked instanceof Error) {
    if (unpacked instanceof PrivateAsset) err("private_metadata", privacyMessage);
    else if (/^(bank|unpacked|metadata) size limit exceeded$/.test(unpacked.message)) err("bad_zip", unpacked.message);
    else err("bad_zip", "Cannot fully inspect this ZIP. Use a current packer to rebuild the archive.");
    return {
      verdict: "fail",
      findings,
      manifest: null,
      changes: null,
      chunkIds: [],
      containerCount: 0,
      banks: [],
      requires: [],
      files: {},
      hashes: {},
      sizes: {},
    };
  }
  const { files, hashes, sizes } = unpacked;

  // Path hygiene before anything is trusted.
  for (const name of Object.keys(sizes)) {
    if (name.includes("..") || name.startsWith("/") || /^[a-zA-Z]:/.test(name)) {
      err("path_traversal", `Illegal path in archive: ${name}`);
    }
  }

  // Manifest.
  let manifest: Manifest | null = null;
  const rawManifest = files["mjolnir.json"];
  if (!rawManifest) {
    err("no_manifest", "mjolnir.json missing at the archive root.");
  } else {
    try {
      const parsed = ManifestSchema.safeParse(JSON.parse(new TextDecoder().decode(rawManifest)));
      if (parsed.success) {
        manifest = parsed.data;
        if (!manifest.summary?.trim()) {
          warn(
            "no_summary",
            "The manifest has no summary, so cards and the mod page say nothing " +
              "about what this is. Set one in the project settings and re-export.",
          );
        }
      } else {
        err("bad_manifest", `mjolnir.json invalid: ${parsed.error.issues[0]?.message}`);
      }
    } catch {
      err("bad_manifest", "mjolnir.json is not valid JSON.");
    }
  }

  // The declared change list. Optional — older editors don't write one —
  // but present-and-broken is an error: it is machine-written, so a file
  // that fails the schema means tampering or a bug worth stopping.
  let changes: DeclaredChanges | null = null;
  const rawChanges = files["changes.json"];
  if (!rawChanges) {
    // A map pack adds a map; it edits nothing, so it has no change list.
    if (manifest?.type !== "map") warn(
      "no_changes",
      "No changes.json: the mod page cannot show players what this release edits. " +
        "Export from a current tag editor to include the declared change list.",
    );
  } else if (rawChanges.length > MAX_CHANGES_BYTES) {
    err("bad_changes", `changes.json is ${rawChanges.length} bytes; the cap is ${MAX_CHANGES_BYTES}.`);
  } else {
    try {
      const parsed = DeclaredChangesSchema.safeParse(
        JSON.parse(new TextDecoder().decode(rawChanges)),
      );
      if (parsed.success) {
        changes = parsed.data;
      } else {
        err("bad_changes", `changes.json invalid: ${parsed.error.issues[0]?.message}`);
      }
    } catch {
      err("bad_changes", "changes.json is not valid JSON.");
    }
  }

  // File inventory: reject-by-default.
  const waterTextures = fluxTextures(manifest, files, sizes, hashes, err);
  const utocs: string[] = [];
  for (const [name, size] of Object.entries(sizes)) {
    if (name.endsWith("/") || size === 0) continue; // directory entries
    const ext = name.split(".").pop()?.toLowerCase() ?? "";
    if (ext === "bnk") continue; // read below
    // A map's own data beside its level file: a remastered map's foliage
    // placements (foliage.bin, read by the level loader, never run).
    const mapData = ext === "bin" && name.startsWith("map/");
    if (!ALLOWED.has(ext) && !mapData && !waterTextures.has(name)) {
      err("forbidden_file", `Content releases may not carry .${ext} files: ${name}`);
      continue;
    }
    if (ext === "utoc") {
      if (!name.startsWith("content/")) {
        warn("stray_container", `${name} is outside content/; the launcher will ignore it.`);
      }
      utocs.push(name);
    }
  }

  // Banks. Not behind the size-zero skip above: an empty bank is not a bank.
  const banks = Object.keys(sizes).filter((name) => BANK.test(name));
  for (const name of banks) {
    const member = bankMember(name);
    if (!member) {
      err("forbidden_file", `A bank goes at content/<container>/<id>.bnk: ${name}`);
      continue;
    }
    if (!(`content/${member.container}.utoc` in sizes)) {
      err("bank_no_container", `${name} has no container ${member.container}.`);
    }
    const problem = checkBank(member.id, files[name] ?? new Uint8Array());
    if (problem) err(isShippedBank(member.id) ? "shipped_bank" : "bad_bank", `${name}: ${problem}.`);
  }
  if (banks.length > MAX_BANKS) {
    err("too_many_banks", `${banks.length} banks; the cap is ${MAX_BANKS}.`);
  }

  // Containers → chunk identity.
  const seen = new Map<string, Uint8Array>();
  const requires = new Set<string>();
  const installedPackages = new Set<bigint>();
  for (const name of utocs) {
    try {
      const toc = parseTocChunkIds(files[name]);
      if (toc.encrypted) {
        err("encrypted_container", `${name} is encrypted; override containers must not be.`);
        continue;
      }
      const cas = name.slice(0, -"utoc".length) + "ucas";
      if (!(cas in sizes)) err("orphan_utoc", `${name} has no matching .ucas.`);
      else if (!toc.inspectable || toc.dataEnd > sizes[cas]) {
        err("uninspectable_container", "Cannot inspect all storage blocks. Rebuild with the latest packer before sharing.");
      }
      if (toc.chunkIds.length === 0) warn("empty_container", `${name} holds no chunks.`);
      for (const id of toc.chunkIds) seen.set(chunkIdToHex(id), id);
      if (name.startsWith("content/")) {
        const n = cookedNumber(name);
        const oldNumber = n !== null && n >= OLD_LAUNCHER_NUMBERS.min && n <= OLD_LAUNCHER_NUMBERS.max;
        if (!oldNumber && toc.chunkIds.some((id) => id[11] === SHADER_LIBRARY_CHUNK)) {
          requires.add(LOCAL_CHUNK_NUMBERS);
          warn(
            "needs_new_launcher",
            `${name} carries a shader library under ${n === null ? "no pakchunk number" : `pakchunk${n}`}, ` +
              "outside the 900-999 that launchers up to 0.23 load: players need a launcher with " +
              "local chunk numbers, and older launchers are told to update.",
          );
        }
      }
      if (name.startsWith("content/") && sizes[cas] > 0) {
        for (const id of toc.chunkIds) {
          // ExportBundleData at index zero, not a bulk-data chunk with the
          // same package ID. Stray containers are not installed by the launcher.
          if (id[8] === 0 && id[9] === 0 && id[10] === 0 && id[11] === 1) {
            installedPackages.add(new DataView(id.buffer, id.byteOffset, id.byteLength).getBigUint64(0, true));
          }
        }
      }
    } catch (e) {
      err("bad_container", `${name}: ${e instanceof Error ? e.message : e}`);
    }
  }

  if (manifest?.forge_pack) {
    for (const name of requiredForgePackages(manifest.forge_pack)) {
      if (!installedPackages.has(forgePackageId(name))) {
        err("missing_forge_package", `Forge utility/profile requires pack-owned cooked package ${name}.`);
      }
    }
  }
  for (const name of Object.keys(sizes)) {
    if (name.endsWith(".ucas") && !(name.slice(0, -"ucas".length) + "utoc" in sizes)) {
      err("orphan_ucas", `${name} has no matching .utoc.`);
    }
  }

  // A map pack: the loader's level file and the map's registration row,
  // and containers named for the map (docs/map_distribution.md).
  if (manifest?.type === "map" && manifest.map) {
    const code = manifest.map.code;
    for (const name of ["map/level.json", "map/registration.json"]) {
      const raw = files[name];
      if (!raw) {
        err("map_file_missing", `A map pack carries ${name}.`);
        continue;
      }
      try {
        JSON.parse(new TextDecoder().decode(raw));
      } catch {
        err("bad_map_file", `${name} is not valid JSON.`);
      }
    }
    for (const name of utocs) {
      if (!name.includes(`-${code}_P.`)) {
        warn(
          "foreign_container",
          `${name} is not named for ${code}; shared content belongs in the runtime pack ` +
            "(mjolnir-ce-runtime), not in a map.",
        );
      }
    }
  }

  if (!utocs.some((name) => name.startsWith("content/")) && findings.every((f) => f.level !== "error")) {
    err("no_content", "A content release must carry at least one container under content/.");
  }

  return {
    verdict: findings.some((f) => f.level === "error") ? "fail" : "pass",
    findings,
    manifest,
    changes,
    chunkIds: [...seen.values()],
    containerCount: utocs.length,
    banks,
    requires: [...requires],
    files,
    hashes,
    sizes,
  };
}
