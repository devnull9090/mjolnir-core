// The public download host streams only the current, published D1 object.
// Read R2 directly. An origin fetch can reuse stale content after moderation.
import type { D1Database, R2Bucket } from "@cloudflare/workers-types";

type Env = { DB: D1Database; MODS_BUCKET: R2Bucket; UPLOADS_BUCKET: R2Bucket };
type Published = { r2_key: string; size: number };
const missing = () => new Response(null, { status: 404, headers: { "cache-control": "no-store" } });

async function published(db: D1Database, key: string): Promise<Published | null> {
  const release = /^releases\/([a-f0-9-]{36})(?:\/[a-f0-9-]{36})?\.mjolnir$/.exec(key);
  if (release) {
    return db.prepare(
      "SELECT r.r2_key, r.file_size AS size FROM mod_releases r JOIN mods m ON m.id = r.mod_id " +
      "WHERE r.id = ?1 AND r.r2_key = ?2 AND r.status = 'published' AND m.status = 'published'",
    ).bind(release[1], key).first<Published>();
  }
  const media = /^media\/(?:tools\/[\w-]+|[a-f0-9-]{36})\/([a-f0-9-]{36})\.(?:png|jpg|jpeg|webp|mp4|webm)$/.exec(key);
  if (media) {
    return db.prepare(
      "SELECT r2_key, file_size AS size FROM media WHERE id = ?1 AND r2_key = ?2 AND status = 'approved'",
    ).bind(media[1], key).first<Published>();
  }
  const replay = /^replays\/([a-f0-9-]{36})(?:\/([0-9a-f]{64}))?\.film(?:\.gz)?$/.exec(key);
  if (replay) {
    const row = await db.prepare(
      "SELECT r.r2_key, r.compressed_bytes AS size FROM match_replays r JOIN users u ON u.id = r.uploader_user_id " +
      "WHERE r.id = ?1 AND r.stored_at IS NOT NULL AND u.banned_at IS NULL",
    ).bind(replay[1]).first<Published>();
    // Old replay links always resolve to the currently shared copy.
    if (row?.r2_key?.startsWith("replays/" + replay[1] + "/") &&
        (replay[2] ? row.r2_key === key : row.r2_key.endsWith(key.endsWith(".gz") ? ".film.gz" : ".film"))) {
      return row;
    }
  }
  return null;
}

function byteRange(value: string, size: number) {
  const m = /^bytes=(\d*)-(\d*)$/.exec(value);
  if (!m || (!m[1] && !m[2])) return null;
  const offset = m[1] ? Number(m[1]) : Math.max(size - Number(m[2]), 0);
  const end = !m[1] || !m[2] ? size - 1 : Math.min(Number(m[2]), size - 1);
  if (offset >= size || end < offset || !Number.isSafeInteger(offset) || !Number.isSafeInteger(end)) return null;
  return { offset, length: end - offset + 1 };
}

export const downloads = {
  async fetch(request: Request, env: Env): Promise<Response> {
    const url = new URL(request.url);
    if (url.hostname !== "user-content.mjolnircore.com") return missing();
    const cors = { "access-control-allow-origin": "*", "access-control-expose-headers": "Content-Range, ETag" };
    if (request.method === "OPTIONS") {
      return new Response(null, { status: 204, headers: {
        ...cors, "access-control-allow-methods": "GET, HEAD", "access-control-allow-headers": "Range, If-None-Match",
      } });
    }
    if (request.method !== "HEAD" && request.method !== "GET") return missing();
    const row = await published(env.DB, url.pathname.slice(1));
    if (!row || !Number.isSafeInteger(row.size) || row.size <= 0) return missing();
    const value = request.headers.get("range");
    const range = value ? byteRange(value, row.size) : null;
    if (value && !range) {
      return new Response(null, { status: 416, headers: { ...cors, "content-range": "bytes */" + row.size } });
    }
    const bucket = /^releases\/[^/]+\//.test(row.r2_key) ? env.UPLOADS_BUCKET : env.MODS_BUCKET;
    const obj = request.method === "HEAD"
      ? await bucket.head(row.r2_key)
      : await bucket.get(row.r2_key, range ? { range } : {});
    if (!obj || obj.size !== row.size) return missing();
    const headers = new Headers({
      ...cors,
      "accept-ranges": "bytes",
      "x-content-type-options": "nosniff",
      "content-type": obj.httpMetadata?.contentType || "application/octet-stream",
      "cache-control": "no-store",
      "content-length": String(range ? range.length : obj.size),
      "etag": obj.httpEtag,
      "last-modified": obj.uploaded.toUTCString(),
    });
    if (range) headers.set("content-range", "bytes " + range.offset + "-" + (range.offset + range.length - 1) + "/" + obj.size);
    return new Response("body" in obj ? obj.body as ReadableStream : null, { status: range ? 206 : 200, headers });
  },
};

export default downloads;
