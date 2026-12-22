/**
 * The pixel size of a PNG or JPEG from its headers, without decoding it.
 *
 * A look's picture is decoded by every game that opens it, and a small file
 * can hold an enormous image, so the size is checked before it is stored.
 * null means "not a single plain image": the caller refuses it.
 */
export interface ImageSize {
  width: number;
  height: number;
}

type Bytes = Uint8Array<ArrayBuffer>;

const PNG_MAGIC = [0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a];

/** Calls `chunk` for each PNG chunk up to and including IEND; the offset
 *  after IEND, or null when the chunks do not add up. */
function walkPng(b: Bytes, chunk?: (kind: string, at: number) => void): number | null {
  if (!PNG_MAGIC.every((v, i) => b[i] === v)) return null;
  const view = new DataView(b.buffer, b.byteOffset, b.byteLength);
  let pos = 8;
  while (pos + 12 <= b.length) {
    const kind = String.fromCharCode(...b.subarray(pos + 4, pos + 8));
    chunk?.(kind, pos + 8);
    const end = pos + 12 + view.getUint32(pos);
    if (end > b.length) return null;
    if (kind === "IEND") return end;
    pos = end;
  }
  return null;
}

/**
 * A PNG without whatever follows its last chunk. The game's exporter rounds
 * the file up to its write buffer, and the padding can be left-over memory
 * (measured on CU5), so it is dropped before anything is stored. Anything
 * that is not a complete PNG comes back as it was, for the caller to refuse.
 */
export function trimPng(b: Bytes): Bytes {
  const end = walkPng(b);
  return end === null ? b : b.subarray(0, end);
}

function pngSize(b: Bytes): ImageSize | null {
  const view = new DataView(b.buffer, b.byteOffset, b.byteLength);
  let size: ImageSize | null = null;
  let first = true, animated = false;
  const end = walkPng(b, (kind, at) => {
    if (first && kind === "IHDR" && at + 8 <= b.length) {
      size = { width: view.getUint32(at), height: view.getUint32(at + 4) };
    }
    first = false;
    // An animation shows a reviewer one frame and everyone else the rest.
    if (kind === "acTL") animated = true;
  });
  return end === null || animated ? null : size;
}

function jpegSize(b: Bytes): ImageSize | null {
  if (b[0] !== 0xff || b[1] !== 0xd8) return null;
  const view = new DataView(b.buffer, b.byteOffset, b.byteLength);
  let pos = 2;
  while (pos + 4 <= b.length) {
    if (b[pos] !== 0xff) return null;
    if (b[pos + 1] === 0xff) {
      pos++;
      continue;
    }
    const marker = b[pos + 1];
    // Baseline, extended and progressive: what Unreal's importer reads.
    if (marker >= 0xc0 && marker <= 0xc2) {
      if (pos + 9 > b.length) return null;
      return { height: view.getUint16(pos + 5), width: view.getUint16(pos + 7) };
    }
    // Scan data or the end before a frame header, or a frame of another kind
    // (C4, C8 and CC are tables, not frames).
    if (marker === 0xda || marker === 0xd9) return null;
    if (marker > 0xc2 && marker <= 0xcf && marker !== 0xc4 && marker !== 0xc8 && marker !== 0xcc) return null;
    pos += 2 + view.getUint16(pos + 2);
  }
  return null;
}

export function imageSize(b: Bytes, ext: "png" | "jpg"): ImageSize | null {
  const size = ext === "png" ? pngSize(b) : jpegSize(b);
  return size && size.width > 0 && size.height > 0 ? size : null;
}

/**
 * A JPEG without its ICC profile. Only for a picture known to be sRGB, such
 * as one drawn on a plain canvas: Chromium writes an sRGB profile into those,
 * and the hub refuses profiles because it cannot tell one from another.
 */
export function dropIccProfile(b: Bytes): Bytes {
  const view = new DataView(b.buffer, b.byteOffset, b.byteLength);
  const kept: Bytes[] = [b.subarray(0, 2)];
  let pos = 2;
  while (pos + 4 <= b.length && b[pos] === 0xff && b[pos + 1] !== 0xda) {
    const end = pos + 2 + view.getUint16(pos + 2);
    const name = String.fromCharCode(...b.subarray(pos + 4, pos + 15));
    if (b[pos + 1] !== 0xe2 || name !== "ICC_PROFILE") kept.push(b.subarray(pos, end));
    pos = end;
  }
  kept.push(b.subarray(pos));
  const out = new Uint8Array(kept.reduce((n, part) => n + part.length, 0));
  let at = 0;
  for (const part of kept) {
    out.set(part, at);
    at += part.length;
  }
  return out;
}
