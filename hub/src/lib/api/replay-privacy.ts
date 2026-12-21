import { PrivacyScan } from "../asset-privacy";

const PREFIX = 0x1f9b8;
const MAX_RAW = 256 * 1024 * 1024;

function tag(b: Uint8Array, start: number, expected: string) {
  return [...expected].every((c, i) => b[start + i] === c.charCodeAt(0));
}

/**
 * Inspect only a bounded prefix and the last record in memory. The body
 * still passes through the same streaming text checks as cooked packages.
 * Never accept an opaque gzip member or its optional filename/comment.
 */
export async function safeReplay(bytes: Uint8Array<ArrayBuffer>, encoding: string, expected: number) {
  if (expected < 0x1f1f0 + 17 || expected > MAX_RAW) return false;
  if (encoding === "gzip") {
    if (bytes.length < 18 || !tag(bytes, 0, "\x1f\x8b\x08\x00")) return false;
    if (new DataView(bytes.buffer, bytes.byteOffset, bytes.length).getUint32(bytes.length - 4, true) !== expected) return false;
  } else if (encoding !== "raw" || bytes.length !== expected) return false;

  const head = new Uint8Array(PREFIX);
  const tail = new Uint8Array(32);
  const privacy = new PrivacyScan("upload.film");
  let total = 0;
  let at = 0;
  const source = new ReadableStream<Uint8Array<ArrayBuffer>>({
    pull(controller) {
      if (at === bytes.length) return controller.close();
      controller.enqueue(bytes.subarray(at, at + 16384));
      at = Math.min(at + 16384, bytes.length);
    },
  });
  const reader = (encoding === "gzip" ? source.pipeThrough(new DecompressionStream("gzip")) : source).getReader();
  try {
    for (;;) {
      const { done, value } = await reader.read();
      if (done) break;
      if (total + value.length > expected || privacy.push(value)) {
        await reader.cancel();
        return false;
      }
      if (total < PREFIX) head.set(value.subarray(0, PREFIX - total), total);
      const offset = Math.max(0, expected - tail.length - total);
      if (offset < value.length) tail.set(value.subarray(offset), total + offset - (expected - tail.length));
      total += value.length;
    }
  } catch {
    return false;
  } finally {
    reader.releaseLock();
  }
  if (total !== expected || !tag(head, 0, "_blf") || !tag(head, 0x30, "chdr")) return false;
  const cu5 = tag(head, 0x210, "flmh");
  const header = cu5 ? 0x210 : 0x340;
  const data = cu5 ? 0x1f1f0 : 0x1f9a8;
  if (!tag(head, header, "flmh") || !tag(head, data, "flmd")) return false;
  if (head.subarray(header + 0x94, header + 0xd4).some(Boolean)) return false;
  if (head.subarray(data - 44, data).some(Boolean)) return false;
  const size = new DataView(head.buffer).getUint32(data + 4, true);
  const eof = data + size + 4 - (total - tail.length);
  return size > 12 && eof >= 0 && eof + 17 <= tail.length &&
    tag(tail, eof, "_eof") && !tail.subarray(eof + 16).some(Boolean);
}
