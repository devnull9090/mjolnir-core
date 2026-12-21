/**
 * Enumerate chunk IDs and check every storage block is inspectable.
 *
 * Mirrors crates/ue-iostore/src/toc.rs (the authority on this format —
 * validated by round-tripping every shipped container byte-exactly). The
 * Hub reads the .ucas as a stream. It can only approve containers whose
 * storage blocks contain the plain bytes already inspected by that scan.
 */

const TOC_MAGIC = "-==--==--==--==-";

export interface TocSummary {
  version: number;
  containerId: bigint;
  /** Raw 12-byte chunk IDs, exactly as they sit in the file. */
  chunkIds: Uint8Array[];
  /** True when the encryption GUID is non-zero or the encrypted flag is set. */
  encrypted: boolean;
  inspectable: boolean;
  dataEnd: number;
}

export function parseTocChunkIds(bytes: Uint8Array): TocSummary {
  if (bytes.length < 144) throw new Error("too short to be a .utoc");
  for (let i = 0; i < 16; i++) {
    if (bytes[i] !== TOC_MAGIC.charCodeAt(i)) throw new Error("bad .utoc magic");
  }
  const dv = new DataView(bytes.buffer, bytes.byteOffset, bytes.byteLength);

  const version = bytes[16];
  const headerSize = dv.getUint32(20, true);
  const entryCount = dv.getUint32(24, true);
  const containerId = dv.getBigUint64(56, true);
  const flags = bytes[80];

  let encrypted = (flags & 0x02) !== 0;
  for (let i = 64; i < 80; i++) if (bytes[i] !== 0) encrypted = true;

  if (headerSize < 144 || headerSize > bytes.length) throw new Error("bad header size");
  const idsEnd = headerSize + entryCount * 12;
  if (idsEnd > bytes.length) throw new Error("chunk ID array runs past the file");
  // An override container is small by construction; a TOC claiming an
  // absurd entry count is malformed or hostile.
  if (entryCount > 1_000_000) throw new Error("unreasonable chunk count");

  const blocks = dv.getUint32(28, true);
  const blockSize = dv.getUint32(44, true);
  const table = headerSize + entryCount * 22 + 4 * (dv.getUint32(84, true) + dv.getUint32(96, true));
  const minimum = table + blocks * 12 + dv.getUint32(48, true) + entryCount * 24;
  let inspectable = version === 8 && (flags & ~8) === 0 && dv.getUint32(52, true) === 1 &&
    dv.getUint32(36, true) === 0 && dv.getUint32(32, true) === 12 && blocks > 0 &&
    blockSize > 0 && blockSize <= 1048576 && minimum <= bytes.length;
  let dataEnd = 0;
  for (let i = 0; inspectable && i < blocks; i++) {
    const at = table + i * 12;
    const offset = dv.getUint32(at, true) + bytes[at + 4] * 0x100000000;
    const size = dv.getUint32(at + 5, true) & 0xffffff;
    const raw = dv.getUint32(at + 8, true) & 0xffffff;
    inspectable = bytes[at + 11] === 0 && size > 0 && size === raw && raw <= blockSize;
    dataEnd = Math.max(dataEnd, offset + size);
  }
  const chunkIds: Uint8Array[] = [];
  for (let i = 0; i < entryCount; i++) {
    chunkIds.push(bytes.slice(headerSize + i * 12, headerSize + (i + 1) * 12));
  }
  return { version, containerId, chunkIds, encrypted, inspectable, dataEnd };
}

export function chunkIdToHex(id: Uint8Array): string {
  return Array.from(id, (b) => b.toString(16).padStart(2, "0")).join("");
}
