/**
 * The same expressions run in the packers and the offline release audit.
 * Only return a category. A match, its surrounding bytes and even the name
 * of a ZIP member can themselves be the personal data we are refusing.
 */
import rules from "./asset-privacy-rules.json";

export type PrivacyIssue = keyof typeof rules;

const checks = Object.entries(rules).map(([code, pattern]) => ({
  code: code as PrivacyIssue, pattern: new RegExp(pattern, "i"),
}));

/** `allow` leaves one category out, so it cannot hide a match in a later one. */
export function privateText(text: string, media = false, allow?: PrivacyIssue): PrivacyIssue | null {
  const raw = matchRules(text, media, allow);
  if (raw) return raw;
  // JSON strings and file URIs can escape individual characters, including
  // the separators. Do not try to parse arbitrary binary as JSON.
  if (/\\u00[0-9a-f]{2}|%[0-9a-f]{2}|\\\//i.test(text)) {
    for (let i = 0; i < 2; i++) {
      text = text.replace(/\\u00([0-9a-f]{2})|%([0-9a-f]{2})|\\(\/)/gi,
        (_, unicode, percent, slash) => slash || String.fromCharCode(parseInt(unicode || percent, 16)));
      const issue = matchRules(text, media, allow);
      if (issue) return issue;
    }
  }
  return null;
}

function matchRules(text: string, media: boolean, allow?: PrivacyIssue): PrivacyIssue | null {
  for (const { code, pattern } of checks) {
    if (code === allow) continue;
    if ((code === "metadata" || code === "binaryEmail") && !media) continue;
    if (code === "email" && media) continue;
    if ((code === "email" || code === "binaryEmail") && !text.includes("@")) continue;
    if (pattern.test(text)) return code === "binaryEmail" ? "email" : code;
  }
  return null;
}

// Larger than the longest identifying prefix. Retain bytes, not decoded
// characters, so an odd UTF-16 boundary or a split escape is reassembled.
const OVERLAP = 2048;
const WINDOW = 64 * 1024;

/** One instance per member. Never collect the contents of a .ucas or video. */
export class PrivacyScan {
  private tail = new Uint8Array(0);
  private readonly media: boolean;
  private readonly decoder = new TextDecoder("latin1");

  constructor(name: string) {
    this.media = /\.(?:png|jpe?g|webp|mp4|mov|webm|wav|exr|film|bnk|ucas|uasset|utoc|bin)$/i.test(name);
  }

  push(bytes: Uint8Array): PrivacyIssue | null {
    for (let at = 0; at < bytes.length; at += WINDOW) {
      const slice = bytes.subarray(at, at + WINDOW);
      const combined = new Uint8Array(this.tail.length + slice.length);
      combined.set(this.tail);
      combined.set(slice, this.tail.length);
      this.tail = combined.slice(-OVERLAP);
      const text = this.decoder.decode(combined);
      const issue = privateText(text, this.media);
      if (issue) return issue;
      // Either byte order, including unaligned FStrings. Keep the run
      // separate so unrelated narrow strings are never joined across NULs.
      for (const run of text.matchAll(/(?:[\x20-\x7e]\x00){4,}[\x20-\x7e]?/g)) {
        const wide = privateText(run[0].replace(/\0/g, ""), this.media);
        if (wide) return wide;
      }
    }
    return null;
  }
}

export async function privateStream(
  stream: ReadableStream<Uint8Array>, name: string, limit: number,
): Promise<PrivacyIssue | "unreadable" | null> {
  const scan = new PrivacyScan(name);
  const reader = stream.getReader();
  let size = 0;
  try {
    for (;;) {
      const { done, value } = await reader.read();
      if (done) return null;
      size += value.length;
      const issue = size > limit ? "unreadable" : scan.push(value);
      if (issue) {
        await reader.cancel();
        return issue;
      }
    }
  } catch {
    return "unreadable";
  } finally {
    reader.releaseLock();
  }
}

export const privacyMessage =
  "Remove local paths, personal or editor metadata and rebuild the asset before sharing it.";
