/**
 * Theater Saved Film match replays with size-tiered attachment (migrations/0031,
 * docs/theater_replays.md).
 *
 * Size-tiered policy:
 *   - Auto-attach tier: compressed_bytes <= 4 MiB (`AUTO_UPLOAD_MAX_BYTES`)
 *   - Optional manual share tier: > 4 MiB up to 24 MiB (`MAX_REPLAY_BYTES`)
 *   - Local-only tier: > 24 MiB (refused by Hub with 413)
 *
 * Uses the same two-step upload flow as `crashes.ts` / `logs.ts`:
 *   1. `POST /matches/replays` announces metadata + SHA-256 + bookmarks
 *   2. `PUT /matches/replays/{id}/file` stores verified binary into R2 (`MODS_BUCKET`)
 */
import type { OpenAPIHono } from "@hono/zod-openapi";
import { createRoute, z } from "@hono/zod-openapi";
import type { Context } from "hono";
import { HTTPException } from "hono/http-exception";

import type { ApiEnv } from "./bindings";
import { requireScoped, sha256Hex } from "./auth";
import { ErrorSchema, avatarUrl, mediaUrl } from "./schemas";
import { privateText, privacyMessage } from "../asset-privacy";
import { safeReplay } from "./replay-privacy";

type Ctx = Context<ApiEnv>;
export type ReplayDb = ApiEnv["Bindings"]["DB"];

export const AUTO_UPLOAD_MAX_BYTES = 4 * 1024 * 1024;
export const MAX_REPLAY_BYTES = 24 * 1024 * 1024;
export const MIN_AUTO_UPLOAD_DURATION_MS = 30_000;
export const REPLAY_RETENTION_DAYS = 90;
export const MAX_BOOKMARKS = 256;

const Err = (description: string) => ({
  description,
  content: { "application/json": { schema: ErrorSchema } },
});

export const ReplayBookmarkSchema = z
  .object({
    t_ms: z.number().int().min(0).max(6 * 3600 * 1000),
    tick: z.number().int().min(0),
    kind: z.string().regex(/^[a-z0-9_]{1,24}$/).default("kill"),
    label: z.string().trim().min(1).max(64),
    player_index: z.number().int().min(-1).max(15).default(-1),
  })
  .openapi("ReplayBookmark");

export const MatchReplaySummarySchema = z
  .object({
    id: z.string(),
    host_match_id: z.string(),
    film_name: z.string(),
    encoding: z.enum(["gzip", "raw"]),
    raw_bytes: z.number().int(),
    compressed_bytes: z.number().int(),
    sha256: z.string(),
    duration_ms: z.number().int(),
    tick_count: z.number().int(),
    tick_rate: z.number().int(),
    auto_uploaded: z.boolean(),
    downloads: z.number().int(),
    bookmarks: z.array(ReplayBookmarkSchema),
    download_url: z.string(),
    created_at: z.string(),
  })
  .openapi("MatchReplaySummary");

export type ReplayBookmark = z.infer<typeof ReplayBookmarkSchema>;
export type MatchReplaySummary = z.infer<typeof MatchReplaySummarySchema>;

export const ReplayUploaderSchema = z
  .object({
    id: z.string(),
    name: z.string(),
    avatar_url: z.string().nullable(),
  })
  .openapi("ReplayUploader");

export const ListedReplaySchema = MatchReplaySummarySchema.extend({
  map_code: z.string(),
  game_type: z.string(),
  map_title: z.string().nullable(),
  cover_url: z.string().nullable(),
  match_id: z.string().nullable(),
  uploader: ReplayUploaderSchema.nullable(),
}).openapi("ListedReplay");

export type ListedReplay = z.infer<typeof ListedReplaySchema>;

const ReplayCreateSchema = z
  .object({
    host_match_id: z.string().regex(/^[0-9a-f]{16,64}$/),
    map_code: z.string().regex(/^[A-Z0-9]{3}$/),
    game_type: z.string().regex(/^[a-z_]{1,24}$/),
    film_name: z
      .string()
      .trim()
      .min(1)
      .max(120)
      .regex(/^[A-Za-z0-9._-]+$/)
      .refine((s) => s !== "." && s !== "..", "Invalid film filename."),
    encoding: z.enum(["gzip", "raw"]).default("gzip"),
    raw_bytes: z.number().int().min(1).max(256 * 1024 * 1024),
    compressed_bytes: z.number().int().min(1),
    sha256: z.string().regex(/^[0-9a-f]{64}$/),
    duration_ms: z.number().int().min(0).max(6 * 3600 * 1000),
    tick_count: z.number().int().min(0).default(0),
    tick_rate: z.number().int().min(1).max(240).default(60),
    auto_uploaded: z.boolean().default(false),
    bookmarks: z.array(ReplayBookmarkSchema).max(MAX_BOOKMARKS).default([]),
  })
  .openapi("MatchReplayCreate");

const ReplayCreatedSchema = z
  .object({
    id: z.string(),
    policy: z.enum(["auto_upload", "optional_manual_share"]),
    auto_limit_bytes: z.number().int(),
    max_bytes: z.number().int(),
    upload: z
      .object({
        method: z.literal("PUT"),
        url: z.string(),
        max_bytes: z.number().int(),
      })
      .optional(),
  })
  .openapi("MatchReplayCreated");

export function parseBookmarksJson(raw: unknown): ReplayBookmark[] {
  if (typeof raw !== "string" || !raw) return [];
  try {
    const parsed = JSON.parse(raw);
    if (!Array.isArray(parsed)) return [];
    return parsed.slice(0, MAX_BOOKMARKS).filter((b) => b && typeof b === "object");
  } catch {
    return [];
  }
}

export function replaySummaryFromRow(r: Record<string, unknown>): MatchReplaySummary {
  const id = r.id as string;
  return {
    id,
    host_match_id: r.host_match_id as string,
    film_name: r.film_name as string,
    encoding: (r.encoding as "gzip" | "raw") ?? "gzip",
    raw_bytes: Number(r.raw_bytes),
    compressed_bytes: Number(r.compressed_bytes),
    sha256: r.sha256 as string,
    duration_ms: Number(r.duration_ms),
    tick_count: Number(r.tick_count),
    tick_rate: Number(r.tick_rate),
    auto_uploaded: Boolean(r.auto_uploaded),
    downloads: Number(r.downloads ?? 0),
    bookmarks: parseBookmarksJson(r.bookmarks_json),
    download_url: `/api/v1/matches/replays/${id}/download`,
    created_at: r.created_at as string,
  };
}

export function listedReplayFromRow(r: Record<string, unknown>): ListedReplay {
  return {
    ...replaySummaryFromRow(r),
    map_code: (r.map_code as string) ?? "UNK",
    game_type: (r.game_type as string) ?? "slayer",
    map_title: (r.map_title as string) ?? null,
    cover_url: r.map_cover_id ? mediaUrl(r.map_cover_id as string) : null,
    match_id: (r.match_id as string) ?? null,
    uploader: r.u_id
      ? {
          id: r.u_id as string,
          name: ((r.u_display_name ?? r.u_username) as string) ?? "",
          avatar_url: avatarUrl(r.u_discord_id as string, r.u_avatar as string | null),
        }
      : null,
  };
}

const REPLAY_LIST_COLUMNS = `
  r.*,
  ml.title AS map_title,
  m.id AS match_id,
  u.id AS u_id,
  u.display_name AS u_display_name,
  u.discord_username AS u_username,
  u.discord_id AS u_discord_id,
  u.discord_avatar AS u_avatar,
  (SELECT md.id FROM media md
   WHERE md.mod_id = mo.id AND md.status = 'approved' AND md.kind <> 'video'
   ORDER BY md.position, md.created_at LIMIT 1) AS map_cover_id`;

const REPLAY_LIST_JOINS = `
  JOIN users u ON u.id = r.uploader_user_id AND u.banned_at IS NULL
  LEFT JOIN map_listings ml ON ml.code = r.map_code
  LEFT JOIN mods mo ON mo.id = ml.mod_id AND mo.status = 'published'
  LEFT JOIN matches m ON m.host_match_id = r.host_match_id AND m.reporter_user_id = r.uploader_user_id`;

export interface ReplayListQuery {
  map?: string;
  game_type?: string;
  before?: string;
  limit?: number;
}

export async function listReplays(
  db: ReplayDb,
  q: ReplayListQuery,
): Promise<{ replays: ListedReplay[]; next: string | null }> {
  const limit = Math.min(Math.max(q.limit ?? 24, 1), 50);
  const clauses: string[] = ["r.r2_key IS NOT NULL", "r.stored_at IS NOT NULL"];
  const binds: unknown[] = [];
  const bind = (v: unknown) => {
    binds.push(v);
    return `?${binds.length}`;
  };
  if (q.map) clauses.push(`r.map_code = ${bind(q.map)}`);
  if (q.game_type) clauses.push(`r.game_type = ${bind(q.game_type)}`);
  if (q.before) clauses.push(`r.created_at < ${bind(q.before)}`);
  const rows = await db
    .prepare(
      `SELECT ${REPLAY_LIST_COLUMNS}
       FROM match_replays r
       ${REPLAY_LIST_JOINS}
       WHERE ${clauses.join(" AND ")}
       ORDER BY r.created_at DESC, r.id DESC
       LIMIT ${limit + 1}`,
    )
    .bind(...binds)
    .all<Record<string, unknown>>();
  const replays = rows.results.slice(0, limit).map(listedReplayFromRow);
  const next = rows.results.length > limit ? replays[replays.length - 1].created_at : null;
  return { replays, next };
}

export async function getReplay(db: ReplayDb, id: string): Promise<ListedReplay | null> {
  const row = await db
    .prepare(
      `SELECT ${REPLAY_LIST_COLUMNS}
       FROM match_replays r
       ${REPLAY_LIST_JOINS}
       WHERE r.id = ?1 AND r.r2_key IS NOT NULL AND r.stored_at IS NOT NULL`,
    )
    .bind(id)
    .first<Record<string, unknown>>();
  return row ? listedReplayFromRow(row) : null;
}

async function sweepExpired(c: Ctx) {
  const old = await c.env.DB.prepare(
    `SELECT id, r2_key FROM match_replays WHERE created_at < datetime('now', ?1) LIMIT 50`,
  )
    .bind(`-${REPLAY_RETENTION_DAYS} days`)
    .all<{ id: string; r2_key: string | null }>();
  if (!old.results.length) return;
  const keys = old.results.map((r) => r.r2_key).filter((k): k is string => !!k);
  if (keys.length) await c.env.MODS_BUCKET.delete(keys);
  const ids = old.results.map((r) => r.id);
  await c.env.DB.prepare(`DELETE FROM match_replays WHERE id IN (${ids.map((_, i) => `?${i + 1}`).join(", ")})`)
    .bind(...ids)
    .run();
}

export function registerReplayRoutes(app: OpenAPIHono<ApiEnv>) {
  app.openapi(
    createRoute({
      method: "post",
      path: "/matches/replays",
      tags: ["matches"],
      summary: "Announce a match Theater replay for size-tiered Hub attachment",
      request: {
        body: { content: { "application/json": { schema: ReplayCreateSchema } } },
      },
      responses: {
        200: { description: "Already announced by this account.", content: { "application/json": { schema: ReplayCreatedSchema } } },
        201: { description: "Announcement accepted.", content: { "application/json": { schema: ReplayCreatedSchema } } },
        400: Err("Invalid replay announcement."),
        401: Err("Not signed in."),
        403: Err("Missing lobbies:write scope."),
        409: Err("That host_match_id belongs to another account."),
        413: Err("Replay exceeds size cap for this tier."),
        429: Err("Rate limit exceeded."),
      },
    }),
    async (c) => {
      const auth = await requireScoped(c, "lobbies:write", "match_replay", 30);
      const b = c.req.valid("json");
      if (b.bookmarks.some((mark) => privateText(mark.label))) {
        return c.json({ error: "private_metadata", message: privacyMessage }, 400);
      }
      if (b.compressed_bytes > MAX_REPLAY_BYTES) {
        return c.json(
          {
            error: "too_large",
            message: `Compressed replay exceeds the ${MAX_REPLAY_BYTES / (1024 * 1024)} MiB Hub ceiling.`,
          },
          413,
        );
      }
      if (b.auto_uploaded && b.compressed_bytes > AUTO_UPLOAD_MAX_BYTES) {
        return c.json(
          {
            error: "exceeds_auto_limit",
            message:
              `Replay (${b.compressed_bytes} B) exceeds the ${AUTO_UPLOAD_MAX_BYTES / (1024 * 1024)} MiB ` +
              "automatic limit; retry with auto_uploaded=false as an optional share.",
          },
          413,
        );
      }
      if (b.auto_uploaded && b.duration_ms < MIN_AUTO_UPLOAD_DURATION_MS) {
        return c.json(
          {
            error: "too_short_for_auto",
            message:
              `Match duration (${b.duration_ms} ms) is under the ${MIN_AUTO_UPLOAD_DURATION_MS} ms ` +
              "auto-attach threshold; retry with auto_uploaded=false as an optional share.",
          },
          400,
        );
      }
      c.executionCtx.waitUntil(sweepExpired(c).catch(() => {}));

      const existing = await c.env.DB.prepare(
        `SELECT id, uploader_user_id, auto_uploaded, r2_key FROM match_replays WHERE host_match_id = ?1`,
      )
        .bind(b.host_match_id)
        .first<{ id: string; uploader_user_id: string; auto_uploaded: number; r2_key: string | null }>();
      if (existing) {
        if (existing.uploader_user_id !== auth.user.id) {
          return c.json({ error: "conflict", message: "Replay already claimed by another uploader." }, 409);
        }
        return c.json(
          {
            id: existing.id,
            policy: (existing.auto_uploaded ? "auto_upload" : "optional_manual_share") as
              | "auto_upload"
              | "optional_manual_share",
            auto_limit_bytes: AUTO_UPLOAD_MAX_BYTES,
            max_bytes: MAX_REPLAY_BYTES,
            ...(!existing.r2_key
              ? {
                  upload: {
                    method: "PUT" as const,
                    url: `/matches/replays/${existing.id}/file`,
                    max_bytes: MAX_REPLAY_BYTES,
                  },
                }
              : {}),
          },
          200,
        );
      }

      const id = crypto.randomUUID();
      await c.env.DB.prepare(
        `INSERT INTO match_replays (
           id, host_match_id, uploader_user_id, map_code, game_type, film_name,
           encoding, raw_bytes, compressed_bytes, sha256, duration_ms, tick_count,
           tick_rate, auto_uploaded, bookmarks_json
         ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15)`,
      )
        .bind(
          id,
          b.host_match_id,
          auth.user.id,
          b.map_code,
          b.game_type,
          "replay-" + b.host_match_id.slice(0, 12) + ".film",
          b.encoding,
          b.raw_bytes,
          b.compressed_bytes,
          b.sha256,
          b.duration_ms,
          b.tick_count,
          b.tick_rate,
          b.auto_uploaded ? 1 : 0,
          JSON.stringify(b.bookmarks),
        )
        .run();

      return c.json(
        {
          id,
          policy: (b.auto_uploaded ? "auto_upload" : "optional_manual_share") as
            | "auto_upload"
            | "optional_manual_share",
          auto_limit_bytes: AUTO_UPLOAD_MAX_BYTES,
          max_bytes: MAX_REPLAY_BYTES,
          upload: {
            method: "PUT" as const,
            url: `/matches/replays/${id}/file`,
            max_bytes: MAX_REPLAY_BYTES,
          },
        },
        201,
      );
    },
  );

  app.openapi(
    createRoute({
      method: "put",
      path: "/matches/replays/{id}/file",
      tags: ["matches"],
      summary: "Upload a previously announced match Theater replay file",
      request: {
        params: z.object({ id: z.string() }),
        body: {
          content: {
            "application/octet-stream": { schema: z.any().openapi({ type: "string", format: "binary" }) },
          },
        },
      },
      responses: {
        200: {
          description: "Stored in R2 and verified against announced SHA-256.",
          content: {
            "application/json": {
              schema: z.object({ id: z.string(), sha256: z.string(), bytes: z.number().int() }),
            },
          },
        },
        400: Err("Invalid payload or SHA-256 mismatch."),
        401: Err("Not signed in."),
        403: Err("Missing lobbies:write scope."),
        404: Err("Replay announcement not found for this account."),
        413: Err("Replay file exceeds limit."),
      },
    }),
    async (c) => {
      const auth = await requireScoped(c, "lobbies:write", "match_replay_upload", 30);
      const { id } = c.req.valid("param");
      const row = await c.env.DB.prepare(
        `SELECT id, uploader_user_id, encoding, raw_bytes, compressed_bytes, sha256, auto_uploaded
         FROM match_replays WHERE id = ?1`,
      )
        .bind(id)
        .first<{
          id: string;
          uploader_user_id: string;
          encoding: string;
          raw_bytes: number;
          compressed_bytes: number;
          sha256: string;
          auto_uploaded: number;
        }>();
      if (!row || row.uploader_user_id !== auth.user.id) {
        return c.json({ error: "not_found" }, 404);
      }

      const maxAllowed = row.auto_uploaded ? AUTO_UPLOAD_MAX_BYTES : MAX_REPLAY_BYTES;
      const declared = Number(c.req.header("content-length") ?? 0);
      if (declared > maxAllowed) {
        throw new HTTPException(413, { res: c.json({ error: "too_large" }, 413) });
      }
      const bytes = new Uint8Array(await c.req.arrayBuffer());
      if (bytes.length === 0 || bytes.length > maxAllowed || bytes.length !== row.compressed_bytes) {
        return c.json(
          { error: "size_mismatch", message: "Uploaded replay size does not match announcement." },
          bytes.length > maxAllowed ? 413 : 400,
        );
      }
      if (row.encoding === "gzip" && !(bytes.length >= 2 && bytes[0] === 0x1f && bytes[1] === 0x8b)) {
        return c.json({ error: "not_gzip", message: "Expected gzip magic bytes 1f 8b." }, 400);
      }
      const actualSha = await sha256Hex(bytes);
      if (actualSha !== row.sha256) {
        return c.json({ error: "hash_mismatch", message: "Replay SHA-256 does not match announcement." }, 400);
      }

      if (!(await safeReplay(bytes, row.encoding, row.raw_bytes))) {
        // Allow a corrected upload to be announced with a new digest.
        await c.env.DB.prepare(
          "DELETE FROM match_replays WHERE id = ?1 AND sha256 = ?2 AND r2_key IS NULL",
        ).bind(id, actualSha).run();
        return c.json({
          error: "unsafe_recording",
          message: "Use the latest Theater or launcher to prepare a complete recording without workstation metadata.",
        }, 400);
      }
      const ext = row.encoding === "gzip" ? "film.gz" : "film";
      const key = `replays/${id}/${actualSha}.${ext}`;
      await c.env.MODS_BUCKET.put(key, bytes as unknown as ArrayBuffer, {
        httpMetadata: {
          contentType: row.encoding === "gzip" ? "application/gzip" : "application/octet-stream",
        },
      });
      await c.env.DB.prepare(
        `UPDATE match_replays SET r2_key = ?2, stored_at = datetime('now') WHERE id = ?1`,
      )
        .bind(id, key)
        .run();

      return c.json({ id, sha256: actualSha, bytes: bytes.length }, 200);
    },
  );

  app.openapi(
    createRoute({
      method: "get",
      path: "/matches/replays",
      tags: ["matches"],
      summary: "List shared Theater Saved Film replays",
      request: {
        query: z.object({
          map: z.string().regex(/^[A-Z0-9]{3}$/).optional(),
          game_type: z.string().regex(/^[a-z_]{1,24}$/).optional(),
          before: z.string().optional(),
          limit: z.coerce.number().int().min(1).max(50).optional(),
        }),
      },
      responses: {
        200: {
          description: "Stored match replays, newest first.",
          content: {
            "application/json": {
              schema: z.object({
                replays: z.array(ListedReplaySchema),
                next: z.string().nullable(),
              }),
            },
          },
        },
      },
    }),
    async (c) => {
      const q = c.req.valid("query");
      return c.json(await listReplays(c.env.DB, q), 200);
    },
  );

  app.openapi(
    createRoute({
      method: "get",
      path: "/matches/replays/{id}",
      tags: ["matches"],
      summary: "Metadata and bookmark index for a stored match replay",
      request: { params: z.object({ id: z.string() }) },
      responses: {
        200: { description: "Replay metadata.", content: { "application/json": { schema: ListedReplaySchema } } },
        404: Err("Replay not found."),
      },
    }),
    async (c) => {
      const { id } = c.req.valid("param");
      const replay = await getReplay(c.env.DB, id);
      if (!replay) return c.json({ error: "not_found" }, 404);
      return c.json(replay, 200);
    },
  );

  app.openapi(
    createRoute({
      method: "get",
      path: "/matches/replays/{id}/download",
      tags: ["matches"],
      summary: "Download a stored match Theater replay (.film or .film.gz)",
      request: { params: z.object({ id: z.string() }) },
      responses: {
        200: { description: "Replay file stream." },
        404: Err("Replay not found."),
      },
    }),
    async (c) => {
      const { id } = c.req.valid("param");
      const row = await c.env.DB.prepare(
        `SELECT film_name, encoding, r2_key FROM match_replays WHERE id = ?1 AND r2_key IS NOT NULL`,
      )
        .bind(id)
        .first<{ film_name: string; encoding: string; r2_key: string }>();
      if (!row) return c.json({ error: "not_found" }, 404);

      const obj = await c.env.MODS_BUCKET.get(row.r2_key);
      if (!obj) return c.json({ error: "not_found" }, 404);

      c.executionCtx.waitUntil(
        c.env.DB.prepare(`UPDATE match_replays SET downloads = downloads + 1 WHERE id = ?1`)
          .bind(id)
          .run()
          .catch(() => {}),
      );

      const safeName = row.film_name.replace(/[^A-Za-z0-9._-]/g, "_");
      const dlName = row.encoding === "gzip" && !safeName.endsWith(".gz") ? `${safeName}.gz` : safeName;
      return new Response(obj.body as unknown as ReadableStream, {
        status: 200,
        headers: {
          "content-type": row.encoding === "gzip" ? "application/gzip" : "application/octet-stream",
          "content-disposition": `attachment; filename="${dlName}"`,
          "cache-control": "private, no-store",
        },
      });
    },
  );
}
