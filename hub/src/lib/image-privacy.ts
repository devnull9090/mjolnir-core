/**
 * Remove optional screenshot metadata without decoding or recompressing pixels.
 * Reject ambiguous boundaries, profiles requiring colour conversion and camera
 * rotations. A caller must never fall back to the original on a failed check.
 */
const MAX_BYTES = 8 * 1024 * 1024;
const MAX_SEGMENTS = 8192;

type Bytes = Uint8Array<ArrayBuffer>;

function is(bytes: Bytes, start: number, word: string): boolean {
  for (let i = 0; i < word.length; i++) {
    if (bytes[start + i] !== word.charCodeAt(i)) return false;
  }
  return true;
}

// Reading just the primary TIFF directory is sufficient to decide whether
// removing the whole metadata block would turn the image on its side.
function upright(bytes: Bytes): boolean {
  if (is(bytes, 0, "Exif\0\0")) bytes = bytes.subarray(6);
  const little = is(bytes, 0, "II*\0");
  if (bytes.length < 8 || (!little && !is(bytes, 0, "MM\0*"))) return false;
  const view = new DataView(bytes.buffer, bytes.byteOffset, bytes.byteLength);
  const first = view.getUint32(4, little);
  if (first < 8 || first + 2 > bytes.length) return false;
  const count = view.getUint16(first, little);
  if (first + 2 + count * 12 + 4 > bytes.length) return false;
  for (let at = first + 2; at < first + 2 + count * 12; at += 12) {
    if (view.getUint16(at, little) !== 0x112) continue;
    if (view.getUint16(at + 2, little) !== 3 || view.getUint32(at + 4, little) !== 1 ||
        view.getUint16(at + 8, little) !== 1) return false;
  }
  return true;
}

const PNG_KEEP = new Set([
  "IHDR", "PLTE", "IDAT", "IEND", "bKGD", "tRNS", "gAMA", "cHRM",
  "sRGB", "pHYs", "sBIT", "cICP", "mDCV", "cLLI", "acTL", "fcTL", "fdAT",
]);

function png(b: Bytes, view: DataView): Bytes | null {
  if (!is(b, 0, "\x89PNG\r\n\x1a\n")) return null;
  let pos = 8, out = 8, chunks = 0, pixels = false;
  while (pos + 12 <= b.length && ++chunks <= MAX_SEGMENTS) {
    const n = view.getUint32(pos);
    const end = pos + 12 + n;
    if (end > b.length) return null;
    const kind = String.fromCharCode(...b.subarray(pos + 4, pos + 8));
    if (chunks === 1 ? kind !== "IHDR" || n !== 13 : kind === "IHDR") return null;
    if (kind === "iCCP" || (kind === "eXIf" && !upright(b.subarray(pos + 8, end - 4)))) return null;
    if (kind === "IDAT" && n > 0) pixels = true;
    if (PNG_KEEP.has(kind)) {
      b.copyWithin(out, pos, end);
      out += end - pos;
    } else if (!(b[pos + 4] & 32)) return null;
    if (kind === "IEND") return end === b.length && !n && pixels ? b.subarray(0, out) : null;
    pos = end;
  }
  return null;
}

function jpeg(b: Bytes, view: DataView): Bytes | null {
  if (!is(b, 0, "\xff\xd8")) return null;
  let pos = 2, out = 2, segments = 0, pixels = false;
  while (pos < b.length && ++segments <= MAX_SEGMENTS) {
    const start = pos;
    if (b[pos++] !== 0xff) return null;
    while (b[pos] === 0xff) pos++;
    const marker = b[pos++];
    if (marker === 0xd9) {
      if (!pixels || pos !== b.length) return null;
      b.copyWithin(out, start, pos);
      return b.subarray(0, out + pos - start);
    }
    if (pos + 2 > b.length || marker < 0xc0 || marker === 0xd8) return null;
    const size = view.getUint16(pos);
    let end = pos + size;
    if (size < 2 || end > b.length) return null;
    const content = b.subarray(pos + 2, end);
    if (marker === 0xe1 && is(content, 0, "Exif") && !upright(content)) return null;
    if (marker === 0xe2 && is(content, 0, "ICC_PROFILE")) return null;
    // Keep the image stream and fixed-size colour/density headers. Skip
    // comments, thumbnails, EXIF, XMP, IPTC and other application data.
    const keep = marker < 0xe0 ||
      (marker === 0xe0 && size === 16 && is(content, 0, "JFIF\0") && !content[12] && !content[13]) ||
      (marker === 0xee && size === 14 && is(content, 0, "Adobe"));
    if (marker === 0xda) {
      // Stop at the next non-stuffed marker, including between progressive scans.
      const dataStart = end;
      while (end < b.length) {
        if (b[end] !== 0xff) { end++; continue; }
        if (b[end + 1] === 0 || (b[end + 1] >= 0xd0 && b[end + 1] <= 0xd7)) end += 2;
        else break;
      }
      if (end > dataStart) pixels = true;
    }
    if (keep) {
      b.copyWithin(out, start, end);
      out += end - start;
    }
    pos = end;
  }
  return null;
}

function animationFrame(b: Bytes, view: DataView, start: number, end: number): boolean {
  // WebP frame headers are followed by an optional alpha plane and a
  // single coded image. Leave both planes and the timing intact.
  let at = start + 16;
  if (at + 8 <= end && is(b, at, "ALPH")) {
    const n = view.getUint32(at + 4, true);
    at += 8 + n + (n & 1);
  }
  if (at + 8 > end || !(is(b, at, "VP8 ") || is(b, at, "VP8L"))) return false;
  const n = view.getUint32(at + 4, true);
  return n > 0 && at + 8 + n + (n & 1) === end;
}

function webp(b: Bytes, view: DataView): Bytes | null {
  if (!is(b, 0, "RIFF") || !is(b, 8, "WEBP") || view.getUint32(4, true) + 8 !== b.length) return null;
  let pos = 12, out = 12, chunks = 0, pixels = false;
  while (pos + 8 <= b.length && ++chunks <= MAX_SEGMENTS) {
    const kind = String.fromCharCode(...b.subarray(pos, pos + 4));
    const n = view.getUint32(pos + 4, true);
    const end = pos + 8 + n + (n & 1);
    if (end > b.length) return null;
    if (kind === "ICCP" || (kind === "EXIF" && !upright(b.subarray(pos + 8, pos + 8 + n)))) return null;
    if (kind === "VP8X") {
      if (pos !== 12 || n !== 10) return null;
      b[pos + 8] &= ~0x0c; // Remove the EXIF and XMP feature bits.
    }
    if (kind === "ANIM" && n !== 6) return null;
    if (kind === "ANMF" && !animationFrame(b, view, pos + 8, pos + 8 + n)) return null;
    if (n && ["VP8 ", "VP8L", "ANMF"].includes(kind)) pixels = true;
    if (["VP8X", "VP8 ", "VP8L", "ALPH", "ANIM", "ANMF"].includes(kind)) {
      b.copyWithin(out, pos, end);
      out += end - pos;
    } else if (!["EXIF", "XMP "].includes(kind)) return null;
    pos = end;
  }
  if (!pixels || pos !== b.length) return null;
  view.setUint32(4, out - 8, true);
  return b.subarray(0, out);
}

export async function cleanScreenshot(file: Blob, extension: string): Promise<Blob | null> {
  if (file.size < 12 || file.size > MAX_BYTES) return null;
  const bytes = new Uint8Array(await file.arrayBuffer());
  const view = new DataView(bytes.buffer);
  const clean = extension === "png" ? png(bytes, view) : extension === "jpg" ? jpeg(bytes, view)
    : extension === "webp" ? webp(bytes, view) : null;
  return clean ? new Blob([clean], { type: file.type }) : null;
}

/** Clean screenshots locally as well. Keep large videos on the streaming path. */
export async function prepareMedia(file: Blob): Promise<Blob | null> {
  const b = new Uint8Array(await file.slice(0, 12).arrayBuffer());
  if (is(b, 0, "\x89PNG")) return cleanScreenshot(file, "png");
  if (is(b, 0, "\xff\xd8\xff")) return cleanScreenshot(file, "jpg");
  if (is(b, 0, "RIFF") && is(b, 8, "WEBP")) return cleanScreenshot(file, "webp");
  return file;
}
