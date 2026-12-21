/**
 * Publishing pipeline and the conflict index.
 *
 * Upload flow (docs/mjolnir_format.md):
 *   POST /mods                     create the mod (draft)
 *   POST /mods/{slug}/releases     create a pending release
 *   PUT  /releases/{id}/archive    raw .mjolnir bytes → R2
 *   POST /releases/{id}/complete   scan; publish or reject
 *
 * Only `content` mods take this path. Script and native mods ship from
 * mjolnir-core's reviewed, signed CI releases — the hub never accepts
 * executable uploads (docs/hub_architecture.md §2).
 */
import type { OpenAPIHono } from "@hono/zod-openapi";
import { createRoute, z } from "@hono/zod-openapi";
import type { Context } from "hono";
import { HTTPException } from "hono/http-exception";

import type { ApiEnv } from "./bindings";
import { authenticate, hasScope, requireScoped } from "./auth";
import {
  ConflictCheckRequestSchema,
  ConflictCheckResponseSchema,
  ConflictListSchema,
  ErrorSchema,
  ModCreateSchema,
  ModDetailSchema,
  ReleaseChangesSchema,
  ReleaseCreateSchema,
  ReleaseSchema,
  ReleaseStatusListSchema,
  ReleaseStatusSchema,
  modFromRow,
  releaseFromRow,
} from "./schemas";
import {
  MAX_ARCHIVE_BYTES,
  MAX_MULTIPART_ARCHIVE_BYTES,
  SCANNER_VERSION,
  SHADER_LIBRARY_CHUNK,
  scanArchiveStream,
} from "./scan";
import {
  CLIENT_VARY,
  LOCAL_CHUNK_NUMBERS,
  UPDATE_LAUNCHER,
  clientOf,
  compatible,
  parseRequires,
} from "./clients";

/** R2 multipart: every part but the last at least 5 MiB, and the same size.
 *  The cap keeps a part, held whole as it arrives, well inside the Worker's
 *  memory and under Cloudflare's 100 MB request body. */
const MIN_PART_BYTES = 5 * 1024 * 1024;
const MAX_PART_BYTES = 64 * 1024 * 1024;
import { checkArchiveSignature } from "./signing";
import { chunkIdToHex } from "./iostore";
import { compareForgeVersions, ForgePackSchema, forgeUpdateIssues, sameForgeLine } from "./forge";
import type { MapBlock } from "./manifest";
import { privateText, privacyMessage } from "../asset-privacy";

type Ctx = Context<ApiEnv>;

async function sha256Hex(bytes: Uint8Array): Promise<string> {
  const digest = await crypto.subtle.digest("SHA-256", bytes as BufferSource);
  return Array.from(new Uint8Array(digest), (b) => b.toString(16).padStart(2, "0")).join("");
}

/**
 * Load a release plus its mod, verifying the session user may write it.
 * Throws an HTTPException carrying the error response — the declared 401,
 * 403 and 404 responses on each route — so handlers stay a straight line.
 */
async function ownedRelease(c: Ctx, releaseId: string) {
  const { user } = await requireScoped(c, "mods:write", "publish", 60);
  const row = await c.env.DB.prepare(
    `SELECT r.*, m.slug AS mod_slug, m.owner_id, m.type AS mod_type
     FROM mod_releases r JOIN mods m ON m.id = r.mod_id WHERE r.id = ?1`,
  )
    .bind(releaseId)
    .first<Record<string, unknown>>();
  if (!row) throw new HTTPException(404, { res: c.json({ error: "not_found" }, 404) });
  if (row.owner_id !== user.id && user.role === "user") {
    throw new HTTPException(403, { res: c.json({ error: "forbidden" }, 403) });
  }
  return { user, release: row };
}

/** Each attempt gets a new private object. An old multipart completion or
 * concurrent reviewer must never change the bytes under a published key. */
async function attachArchive(c: Ctx, id: string, key: string, size: number, sha: string | null, previous: unknown) {
  const [release] = await c.env.DB.batch([
    c.env.DB.prepare(
      `UPDATE mod_releases SET status = 'pending', sha256 = ?2, r2_key = ?3, file_size = ?4
       WHERE id = ?1 AND status IN ('pending', 'rejected')`,
    ).bind(id, sha, key, size),
    c.env.DB.prepare(
      `DELETE FROM release_reviews WHERE release_id = ?1 AND state = 'pending'
       AND EXISTS (SELECT 1 FROM mod_releases WHERE id = ?1 AND r2_key = ?2 AND status = 'pending')`,
    ).bind(id, key),
  ]);
  if (!release.meta.changes) {
    await c.env.UPLOADS_BUCKET.delete(key);
    throw new HTTPException(409, {
      res: c.json({ error: "immutable", message: "Release is no longer open for upload." }, 409),
    });
  }
  if (typeof previous === "string" && previous.startsWith(`releases/${id}/`) && previous !== key) {
    c.executionCtx.waitUntil(c.env.UPLOADS_BUCKET.delete(previous));
  }
}

function resumeArchive(c: Ctx, id: string, token: string) {
  const match = /^([a-f0-9-]{36})\.(.+)$/.exec(token);
  if (!match) throw new HTTPException(409, { res: c.json({ error: "restart_upload" }, 409) });
  const key = `releases/${id}/${match[1]}.mjolnir`;
  return { key, upload: c.env.UPLOADS_BUCKET.resumeMultipartUpload(key, match[2]) };
}

/** Who may see a mod before the public does: its owner, its authors and staff.
 *  A contributor is credited on a mod, not one of the people it belongs to. */
export async function canSeeUnpublished(
  c: Ctx,
  mod: { id: string; owner_id: string },
  user: { id: string; role: string },
): Promise<boolean> {
  if (mod.owner_id === user.id || user.role !== "user") return true;
  const author = await c.env.DB.prepare(
    `SELECT 1 FROM mod_authors WHERE mod_id = ?1 AND user_id = ?2 AND role IN ('owner', 'author')`,
  )
    .bind(mod.id, user.id)
    .first();
  return author !== null;
}

/** One query for what `releaseStatusFromRow` reads, so a release says the same
 *  thing alone and in a list. Add the WHERE. */
const RELEASE_STATUS_SELECT = `
  SELECT r.*,
         u.display_name AS publisher_display_name,
         u.discord_username AS publisher_discord_username,
         k.fingerprint AS signer_fingerprint,
         k.revoked_at AS signer_key_revoked_at,
         (SELECT s.findings FROM release_scans s WHERE s.release_id = r.id
          ORDER BY s.created_at DESC, s.rowid DESC LIMIT 1) AS findings,
         (SELECT COUNT(*) FROM release_chunks rc WHERE rc.release_id = r.id) AS chunk_count,
         (SELECT rv.reason FROM release_reviews rv
          WHERE rv.release_id = r.id AND rv.state = 'rejected') AS review_reason
  FROM mod_releases r
  LEFT JOIN users u ON u.id = r.published_by
  LEFT JOIN user_keys k ON k.id = r.signing_key_id`;

function releaseStatusFromRow(r: Record<string, unknown>): z.infer<typeof ReleaseStatusSchema> {
  return {
    id: r.id as string,
    mod_id: r.mod_id as string,
    version: r.version as string,
    status: r.status as "pending" | "scanning" | "published" | "rejected" | "yanked",
    sha256: (r.sha256 as string) ?? null,
    signature: (r.signature as string) ?? null,
    file_size: (r.file_size as number) ?? null,
    chunk_count: (r.chunk_count as number) ?? 0,
    findings: r.findings ? JSON.parse(r.findings as string) : [],
    review_reason: (r.review_reason as string) ?? null,
    created_at: r.created_at as string,
    published_by: (r.published_by as string) ?? null,
    published_by_username:
      ((r.publisher_display_name as string) ?? (r.publisher_discord_username as string)) || null,
    signer_fingerprint: (r.signer_fingerprint as string) ?? null,
    signer_key_revoked: Boolean(r.signer_key_revoked_at),
    requires: parseRequires(r.requires),
  };
}

/** A release whose `requires` is empty: what a launcher up to 0.23 installs. */
const UNGATED = `(o.requires IS NULL OR o.requires = '[]')`;

/**
 * The slug of another mod whose published, ungated release carries one of
 * these shader-library chunk IDs, or null. A launcher up to 0.23 opens only one
 * library per chunk number, so a release sharing one must not reach it: the
 * newcomer is gated, never the release already out. Only ungated releases
 * count, so a gated newcomer never gates anyone after it.
 *
 * `libraries` is a scan's chunk IDs (only the library ones are compared), or a
 * release whose recorded chunks to read (a held release, at approval).
 */
export async function sharedLibraryOwner(
  db: ApiEnv["Bindings"]["DB"],
  modId: string,
  libraries: Uint8Array[] | { releaseId: string },
): Promise<string | null> {
  const owner = async (source: string, binds: unknown[]) => {
    const row = await db
      .prepare(
        `SELECT m.slug FROM release_chunks b
         JOIN mod_releases o ON o.id = b.release_id
         JOIN mods m ON m.id = o.mod_id
         WHERE b.chunk_id IN (${source}) AND o.status = 'published' AND o.mod_id <> ?1
           AND ${UNGATED}
         LIMIT 1`,
      )
      .bind(modId, ...binds)
      .first<{ slug: string }>();
    return row?.slug ?? null;
  };
  if (!Array.isArray(libraries)) {
    const type = SHADER_LIBRARY_CHUNK.toString(16).padStart(2, "0");
    return owner(
      `SELECT chunk_id FROM release_chunks
       WHERE release_id = ?2 AND substr(chunk_id, 12, 1) = x'${type}'`,
      [libraries.releaseId],
    );
  }
  const ids = libraries.filter((id) => id[11] === SHADER_LIBRARY_CHUNK);
  const PER = 40;
  for (let i = 0; i < ids.length; i += PER) {
    const slice = ids.slice(i, i + PER);
    const found = await owner(
      slice.map((_, j) => `?${j + 2}`).join(", "),
      slice.map((id) => id.buffer.slice(id.byteOffset, id.byteOffset + 12)),
    );
    if (found) return found;
  }
  return null;
}

/** Trust level from which a release publishes without review. */
export const MAP_REVIEW_TRUST_LEVEL = 2;

/** Whether a passing release waits for a moderator: a map, which is the first
 *  content an upload adds rather than overrides, or anything with banks, which
 *  go to Wwise's own parser in every player's game. Moderators and trusted
 *  authors skip the queue. */
export function needsReview(
  carries: { map: boolean; banks: number },
  user: { role: string; trust_level?: number },
): boolean {
  if (!carries.map && carries.banks === 0) return false;
  return user.role === "user" && (user.trust_level ?? 0) < MAP_REVIEW_TRUST_LEVEL;
}

/** Writes a release's map block to its mod's listing, for the moment it
 *  publishes: the listing is public, so a held release never touches it.
 *
 *  Catalog metadata is optional in the manifest, so a release that leaves a
 *  field out keeps what the listing says (an earlier release's, or a
 *  moderator's). A moderator's `classic` origin is never overwritten by an
 *  author's. */
export function mapListingUpsert(db: ApiEnv["Bindings"]["DB"], modId: string, map: MapBlock) {
  return db
    .prepare(
      `INSERT INTO map_listings (mod_id, code, title, modes, size, players_min, players_max,
                                 vehicles, origin, game)
       VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)
       ON CONFLICT(mod_id) DO UPDATE SET code = ?2, title = ?3, modes = ?4,
         size = COALESCE(excluded.size, size),
         players_min = COALESCE(excluded.players_min, players_min),
         players_max = COALESCE(excluded.players_max, players_max),
         vehicles = COALESCE(excluded.vehicles, vehicles),
         game = COALESCE(excluded.game, game),
         origin = CASE WHEN origin = 'classic' THEN origin
                       ELSE COALESCE(excluded.origin, origin) END,
         updated_at = datetime('now')`,
    )
    .bind(
      modId,
      map.code,
      map.title,
      JSON.stringify(map.modes),
      map.size ?? null,
      map.players?.min ?? null,
      map.players?.max ?? null,
      map.vehicles === undefined ? null : map.vehicles ? 1 : 0,
      map.origin ?? null,
      map.game ?? null,
    );
}

export function registerPublishRoutes(app: OpenAPIHono<ApiEnv>) {
  // ── Create mod ──────────────────────────────────────────────────────

  app.openapi(
    createRoute({
      method: "post",
      path: "/mods",
      tags: ["publish"],
      summary: "Create a mod",
      description:
        "Creates a draft `content` mod owned by the signed-in user. Script " +
        "and native mods cannot be created here; they ship from the " +
        "mjolnir-core repository's release pipeline.",
      request: {
        body: { content: { "application/json": { schema: ModCreateSchema } } },
      },
      responses: {
        201: {
          description: "The new mod.",
          content: { "application/json": { schema: ModDetailSchema } },
        },
        400: { description: "Remove private metadata before publishing.", content: { "application/json": { schema: ErrorSchema } } },
        401: { description: "Not signed in.", content: { "application/json": { schema: ErrorSchema } } },
        409: { description: "Slug taken.", content: { "application/json": { schema: ErrorSchema } } },
      },
    }),
    async (c) => {
      const { user } = await requireScoped(c, "mods:write", "publish", 30);
      const body = c.req.valid("json");
      if (privateText(JSON.stringify(body))) {
        return c.json({ error: "private_metadata", message: privacyMessage }, 400);
      }

      const id = crypto.randomUUID();
      try {
        await c.env.DB.batch([
          c.env.DB.prepare(
            `INSERT INTO mods (id, slug, name, summary, description_md, owner_id, type, category, license, nsfw, status)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, 'content', ?7, ?8, ?9, 'draft')`,
          ).bind(
            id,
            body.slug,
            body.name,
            body.summary ?? null,
            body.description_md ?? null,
            user.id,
            body.category,
            body.license ?? null,
            body.nsfw ? 1 : 0,
          ),
          c.env.DB.prepare(
            `INSERT INTO mod_authors (mod_id, user_id, role) VALUES (?1, ?2, 'owner')`,
          ).bind(id, user.id),
        ]);
      } catch (e) {
        if (String(e).includes("UNIQUE")) {
          return c.json({ error: "slug_taken", message: `'${body.slug}' already exists.` }, 409);
        }
        throw e;
      }

      const row = await c.env.DB.prepare(
        `SELECT m.*, COALESCE(u.display_name, u.discord_username) AS author
         FROM mods m JOIN users u ON u.id = m.owner_id WHERE m.id = ?1`,
      )
        .bind(id)
        .first();
      return c.json(
        // A new mod has no map listing yet; its first map release adds one.
        { ...modFromRow(row), map_code: null, description_md: (row?.description_md as string) ?? null },
        201,
      );
    },
  );

  // ── Create release ──────────────────────────────────────────────────

  app.openapi(
    createRoute({
      method: "post",
      path: "/mods/{slug}/releases",
      tags: ["publish"],
      summary: "Create a pending release",
      request: {
        params: z.object({ slug: z.string() }),
        body: { content: { "application/json": { schema: ReleaseCreateSchema } } },
      },
      responses: {
        201: {
          description: "The pending release; upload its archive next.",
          content: { "application/json": { schema: ReleaseSchema } },
        },
        400: { description: "Remove private metadata before publishing.", content: { "application/json": { schema: ErrorSchema } } },
        401: { description: "Not signed in.", content: { "application/json": { schema: ErrorSchema } } },
        403: { description: "Not the owner, or not a content mod.", content: { "application/json": { schema: ErrorSchema } } },
        404: { description: "No such mod.", content: { "application/json": { schema: ErrorSchema } } },
        409: { description: "Version exists.", content: { "application/json": { schema: ErrorSchema } } },
      },
    }),
    async (c) => {
      const { user } = await requireScoped(c, "mods:write", "publish", 60);
      const { slug } = c.req.valid("param");
      const body = c.req.valid("json");
      if (privateText(JSON.stringify(body))) {
        return c.json({ error: "private_metadata", message: privacyMessage }, 400);
      }

      const mod = await c.env.DB.prepare(`SELECT id, owner_id, type FROM mods WHERE slug = ?1`)
        .bind(slug)
        .first<{ id: string; owner_id: string; type: string }>();
      if (!mod) return c.json({ error: "not_found" }, 404);
      if (mod.owner_id !== user.id && user.role === "user") {
        return c.json({ error: "forbidden" }, 403);
      }
      if (mod.type !== "content") {
        return c.json(
          {
            error: "not_uploadable",
            message: "Script and native mods ship from mjolnir-core CI releases, not uploads.",
          },
          403,
        );
      }

      const id = crypto.randomUUID();
      try {
        // published_by is attribution: which account made this release, as
        // distinct from which account owns the mod.
        await c.env.DB.prepare(
          `INSERT INTO mod_releases (id, mod_id, version, channel, changelog_md, build_min, build_max, status, published_by)
           VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, 'pending', ?8)`,
        )
          .bind(
            id,
            mod.id,
            body.version,
            body.channel,
            body.changelog_md ?? null,
            body.build_min ?? null,
            body.build_max ?? null,
            user.id,
          )
          .run();
      } catch (e) {
        if (String(e).includes("UNIQUE")) {
          return c.json({ error: "version_exists" }, 409);
        }
        throw e;
      }
      const row = await c.env.DB.prepare(`SELECT * FROM mod_releases WHERE id = ?1`)
        .bind(id)
        .first();
      return c.json(releaseFromRow(row), 201);
    },
  );

  // ── Upload archive ──────────────────────────────────────────────────

  app.openapi(
    createRoute({
      method: "put",
      path: "/releases/{id}/archive",
      tags: ["publish"],
      summary: "Upload the .mjolnir archive",
      description: `Raw zip bytes, at most ${MAX_ARCHIVE_BYTES / (1024 * 1024)} MiB. Re-uploading while pending or rejected replaces the archive and resets the release to pending.`,
      request: {
        params: z.object({ id: z.string() }),
        body: {
          content: {
            "application/zip": {
              schema: z.any().openapi({ type: "string", format: "binary" }),
            },
          },
        },
      },
      responses: {
        200: {
          description: "Stored; call /complete to scan and publish.",
          content: {
            "application/json": {
              schema: z.object({ sha256: z.string(), file_size: z.number().int() }),
            },
          },
        },
        401: { description: "Not signed in.", content: { "application/json": { schema: ErrorSchema } } },
        403: { description: "Not the owner.", content: { "application/json": { schema: ErrorSchema } } },
        404: { description: "No such release.", content: { "application/json": { schema: ErrorSchema } } },
        409: { description: "Release is published or yanked.", content: { "application/json": { schema: ErrorSchema } } },
        413: { description: "Archive too large.", content: { "application/json": { schema: ErrorSchema } } },
      },
    }),
    async (c) => {
      const { id } = c.req.valid("param");
      const { release } = await ownedRelease(c, id);
      const status = release.status as string;
      if (status !== "pending" && status !== "rejected") {
        return c.json({ error: "immutable", message: `Release is ${status}.` }, 409);
      }

      const declared = Number(c.req.header("content-length") ?? 0);
      if (declared > MAX_ARCHIVE_BYTES) return c.json({ error: "too_large" }, 413);
      const bytes = new Uint8Array(await c.req.arrayBuffer());
      if (bytes.length > MAX_ARCHIVE_BYTES) return c.json({ error: "too_large" }, 413);
      if (bytes.length === 0) return c.json({ error: "too_large", message: "Empty body." }, 413);

      const key = `releases/${id}/${crypto.randomUUID()}.mjolnir`;
      const hash = await sha256Hex(bytes);
      await c.env.UPLOADS_BUCKET.put(key, bytes as unknown as ArrayBuffer);
      await attachArchive(c, id, key, bytes.length, hash, release.r2_key);
      return c.json({ sha256: hash, file_size: bytes.length }, 200);
    },
  );

  // ── Upload archive in parts ─────────────────────────────────────────
  //
  // For an archive over the single PUT's limit: Cloudflare takes at most
  // 100 MB in one request body, and a remastered map with its foliage
  // baked in runs past that (Timberland 2.1.0, 117 MB). An R2 multipart
  // upload, each part its own request; /complete then scans the stored
  // archive as a stream.

  const multipartError = {
    401: { description: "Not signed in.", content: { "application/json": { schema: ErrorSchema } } },
    403: { description: "Not the owner.", content: { "application/json": { schema: ErrorSchema } } },
    404: { description: "No such release.", content: { "application/json": { schema: ErrorSchema } } },
    409: { description: "Release is published or yanked.", content: { "application/json": { schema: ErrorSchema } } },
  } as const;

  /** The release, if its archive may still be (re)placed. */
  async function uploadableRelease(c: Ctx, id: string) {
    const { release } = await ownedRelease(c, id);
    const status = release.status as string;
    if (status !== "pending" && status !== "rejected") {
      throw new HTTPException(409, {
        res: c.json({ error: "immutable", message: `Release is ${status}.` }, 409),
      });
    }
    return release;
  }

  app.openapi(
    createRoute({
      method: "post",
      path: "/releases/{id}/archive/multipart",
      tags: ["publish"],
      summary: "Start uploading the archive in parts",
      description:
        `For an archive over ${MAX_ARCHIVE_BYTES / (1024 * 1024)} MiB, up to ` +
        `${MAX_MULTIPART_ARCHIVE_BYTES / (1024 * 1024)} MiB. Upload every part ` +
        `but the last at the same size, ${MIN_PART_BYTES / (1024 * 1024)} to ` +
        `${MAX_PART_BYTES / (1024 * 1024)} MiB, then complete the upload, then ` +
        "call /complete on the release as for a single upload.",
      request: { params: z.object({ id: z.string() }) },
      responses: {
        200: {
          description: "The upload to send parts to.",
          content: {
            "application/json": {
              schema: z.object({
                upload_id: z.string(),
                min_part_bytes: z.number().int(),
                max_part_bytes: z.number().int(),
                max_archive_bytes: z.number().int(),
              }),
            },
          },
        },
        ...multipartError,
      },
    }),
    async (c) => {
      const { id } = c.req.valid("param");
      await uploadableRelease(c, id);
      const nonce = crypto.randomUUID();
      const upload = await c.env.UPLOADS_BUCKET.createMultipartUpload(`releases/${id}/${nonce}.mjolnir`, {
        httpMetadata: { contentType: "application/zip" },
      });
      return c.json(
        {
          upload_id: nonce + "." + upload.uploadId,
          min_part_bytes: MIN_PART_BYTES,
          max_part_bytes: MAX_PART_BYTES,
          max_archive_bytes: MAX_MULTIPART_ARCHIVE_BYTES,
        },
        200,
      );
    },
  );

  app.openapi(
    createRoute({
      method: "put",
      path: "/releases/{id}/archive/multipart/{upload_id}/{part}",
      tags: ["publish"],
      summary: "Upload one part of the archive",
      description: `Raw bytes, at most ${MAX_PART_BYTES / (1024 * 1024)} MiB. Parts are numbered from 1.`,
      request: {
        params: z.object({
          id: z.string(),
          upload_id: z.string(),
          part: z.coerce.number().int().min(1).max(10000),
        }),
        body: {
          content: {
            "application/octet-stream": {
              schema: z.any().openapi({ type: "string", format: "binary" }),
            },
          },
        },
      },
      responses: {
        200: {
          description: "Stored; keep the etag for completing the upload.",
          content: {
            "application/json": {
              schema: z.object({ part: z.number().int(), etag: z.string() }),
            },
          },
        },
        ...multipartError,
        413: { description: "Part too large.", content: { "application/json": { schema: ErrorSchema } } },
      },
    }),
    async (c) => {
      const { id, upload_id, part } = c.req.valid("param");
      await uploadableRelease(c, id);
      const declared = Number(c.req.header("content-length") ?? 0);
      if (declared > MAX_PART_BYTES) return c.json({ error: "too_large" }, 413);
      const bytes = new Uint8Array(await c.req.arrayBuffer());
      if (bytes.length > MAX_PART_BYTES) return c.json({ error: "too_large" }, 413);
      if (bytes.length === 0) return c.json({ error: "too_large", message: "Empty body." }, 413);
      const { upload } = resumeArchive(c, id, upload_id);
      const done = await upload.uploadPart(part, bytes as unknown as ArrayBuffer);
      return c.json({ part: done.partNumber, etag: done.etag }, 200);
    },
  );

  app.openapi(
    createRoute({
      method: "post",
      path: "/releases/{id}/archive/multipart/{upload_id}/complete",
      tags: ["publish"],
      summary: "Finish uploading the archive in parts",
      description:
        "Joins the parts into the release's archive. Its SHA-256 is worked out " +
        "when /complete scans it.",
      request: {
        params: z.object({ id: z.string(), upload_id: z.string() }),
        body: {
          content: {
            "application/json": {
              schema: z.object({
                parts: z
                  .array(z.object({ part: z.number().int().min(1), etag: z.string() }))
                  .min(1)
                  .max(10000),
              }),
            },
          },
        },
      },
      responses: {
        200: {
          description: "Stored; call /complete to scan and publish.",
          content: { "application/json": { schema: z.object({ file_size: z.number().int() }) } },
        },
        ...multipartError,
        413: { description: "Archive too large.", content: { "application/json": { schema: ErrorSchema } } },
      },
    }),
    async (c) => {
      const { id, upload_id } = c.req.valid("param");
      const { parts } = c.req.valid("json");
      const release = await uploadableRelease(c, id);
      const { key, upload } = resumeArchive(c, id, upload_id);
      const obj = await upload.complete(parts.map((p) => ({ partNumber: p.part, etag: p.etag })));
      if (obj.size > MAX_MULTIPART_ARCHIVE_BYTES) {
        await c.env.UPLOADS_BUCKET.delete(key);
        return c.json({ error: "too_large" }, 413);
      }
      // The archive changed: its hash is the scan's to fill in.
      await attachArchive(c, id, key, obj.size, null, release.r2_key);
      return c.json({ file_size: obj.size }, 200);
    },
  );

  app.openapi(
    createRoute({
      method: "delete",
      path: "/releases/{id}/archive/multipart/{upload_id}",
      tags: ["publish"],
      summary: "Abandon an upload in parts",
      request: { params: z.object({ id: z.string(), upload_id: z.string() }) },
      responses: {
        204: { description: "Its parts are discarded." },
        ...multipartError,
      },
    }),
    async (c) => {
      const { id, upload_id } = c.req.valid("param");
      await uploadableRelease(c, id);
      await resumeArchive(c, id, upload_id).upload.abort();
      return c.body(null, 204);
    },
  );

  // ── Complete: scan & publish ────────────────────────────────────────

  app.openapi(
    createRoute({
      method: "post",
      path: "/releases/{id}/complete",
      tags: ["publish"],
      summary: "Scan the uploaded archive and publish or reject",
      request: { params: z.object({ id: z.string() }) },
      responses: {
        200: {
          description: "Scan finished; status says whether it published.",
          content: { "application/json": { schema: ReleaseStatusSchema } },
        },
        401: { description: "Not signed in.", content: { "application/json": { schema: ErrorSchema } } },
        403: { description: "Not the owner.", content: { "application/json": { schema: ErrorSchema } } },
        404: { description: "No such release.", content: { "application/json": { schema: ErrorSchema } } },
        409: { description: "No archive uploaded, or already decided.", content: { "application/json": { schema: ErrorSchema } } },
      },
    }),
    async (c) => {
      const { id } = c.req.valid("param");
      const { user, release } = await ownedRelease(c, id);
      if (release.status !== "pending" || !release.r2_key) {
        return c.json(
          { error: "not_ready", message: "Upload an archive first; scans run on pending releases." },
          409,
        );
      }

      const key = release.r2_key as string;
      if (!key.startsWith(`releases/${id}/`)) {
        return c.json({ error: "not_ready", message: "Upload this archive again to scan it." }, 409);
      }
      const obj = await c.env.UPLOADS_BUCKET.get(key);
      if (!obj) return c.json({ error: "not_ready", message: "Archive missing from storage." }, 409);
      // Streamed from R2, never held whole: a multipart archive may be
      // bigger than the Worker's memory.
      const streamed = await scanArchiveStream(
        obj.body as unknown as ReadableStream<Uint8Array>,
        MAX_MULTIPART_ARCHIVE_BYTES,
      );
      const scan = streamed.scan;
      if (release.sha256 && release.sha256 !== streamed.sha256) {
        scan.findings.push({
          level: "error",
          code: "hash_mismatch",
          message: "The stored archive is not the one uploaded.",
        });
        scan.verdict = "fail";
      }
      // The manifest must agree with what the release claims to be.
      if (scan.manifest && scan.manifest.version !== release.version) {
        scan.findings.push({
          level: "error",
          code: "version_mismatch",
          message: `mjolnir.json says ${scan.manifest.version}, release is ${release.version}.`,
        });
      }
      const forgePack = scan.manifest?.forge_pack ?? null;
      if (forgePack && forgePack.id !== release.mod_slug) {
        scan.findings.push({
          level: "error", code: "forge_pack_id_mismatch",
          message: `Forge pack id must match its Hub slug (${release.mod_slug}).`,
        });
      }
      // Maps and saved layouts accept any later release in their pack's
      // caret line, so a release in a published line has to keep every entry
      // of the earlier ones. Breaking changes take the next major (or 0.x
      // minor), or a new pack.
      if (forgePack && scan.manifest) {
        const earlier = await c.env.DB.prepare(
          `SELECT version, forge_pack_json FROM mod_releases
           WHERE mod_id = ?1 AND status = 'published' AND forge_pack_json IS NOT NULL`,
        ).bind(release.mod_id as string).all<{ version: string; forge_pack_json: string }>();
        for (const row of earlier.results) {
          const version = scan.manifest.version;
          if (!sameForgeLine(row.version, version) || compareForgeVersions(row.version, version) >= 0) continue;
          const previous = ForgePackSchema.safeParse(JSON.parse(row.forge_pack_json));
          if (!previous.success) continue;
          for (const issue of forgeUpdateIssues(previous.data, forgePack)) {
            scan.findings.push({
              level: "error", code: "forge_pack_breaking_update",
              message: `${version} ${issue}, which ${row.version} has; keep it, or release a new major version (a new minor before 1.0).`,
            });
          }
        }
      }

      // Author signature. The crypto check is self-contained; the identity
      // check is against the key registry: signer, registered key owner and
      // uploader must all be the same account (docs/mod_signing_design.md).
      const sig = await checkArchiveSignature(
        scan.files,
        scan.hashes,
        release.mod_slug as string,
        release.version as string,
      );
      let signingKeyId: string | null = null;
      let signerFingerprint: string | null = null;
      if (sig.state === "absent") {
        const required = ["1", "true"].includes((c.env.REQUIRE_SIGNED_UPLOADS ?? "").toLowerCase());
        scan.findings.push({
          level: required ? "error" : "warning",
          code: "unsigned",
          message: required
            ? "This hub requires author-signed uploads; publish from a tag editor with a signing key."
            : "No author signature. Publishing from the tag editor signs releases automatically.",
        });
      } else if (sig.state === "invalid") {
        // Present-and-wrong never downgrades to a warning: a broken
        // signature on an archive is what tampering looks like.
        scan.findings.push({ level: "error", code: "bad_signature", message: sig.message });
      } else {
        const keyRow = await c.env.DB.prepare(
          `SELECT id, user_id, revoked_at FROM user_keys WHERE fingerprint = ?1`,
        )
          .bind(sig.signature.fingerprint)
          .first<{ id: string; user_id: string; revoked_at: string | null }>();
        if (!keyRow || keyRow.user_id !== user.id || keyRow.revoked_at) {
          scan.findings.push({
            level: "error",
            code: "foreign_signature",
            message: !keyRow
              ? "The signing key is not registered to any account. Register it from the tag editor and retry."
              : keyRow.revoked_at
                ? "The signing key has been revoked."
                : "The signing key is registered to a different account.",
          });
        } else if (sig.signature.authorId && sig.signature.authorId !== user.id) {
          scan.findings.push({
            level: "error",
            code: "foreign_signature",
            message: "The signed statement names a different account than the uploader.",
          });
        } else {
          signingKeyId = keyRow.id;
          signerFingerprint = sig.signature.fingerprint;
        }
      }

      // A map claims its codename: the game's map registry keys by it, so
      // one listing owns a code for good (docs/map_distribution.md). A held
      // release has no listing to do that, so one in the queue holds its code
      // the same way until a moderator decides. Only one in the queue: a
      // release out of it could hold a code where no moderator can free it.
      const map = scan.manifest?.type === "map" ? (scan.manifest.map ?? null) : null;
      if (map) {
        const holder = await c.env.DB.prepare(
          `SELECT mod_id FROM map_listings WHERE code = ?1 AND mod_id <> ?2
           UNION ALL
           SELECT r.mod_id FROM release_reviews rv JOIN mod_releases r ON r.id = rv.release_id
           WHERE rv.state = 'pending' AND r.status = 'pending' AND r.mod_id <> ?2
             AND json_extract(r.map_json, '$.code') = ?1
           LIMIT 1`,
        )
          .bind(map.code, release.mod_id as string)
          .first<{ mod_id: string }>();
        if (holder) {
          scan.findings.push({
            level: "error",
            code: "map_code_taken",
            message: `Another map already uses the code ${map.code}; pick a different codename.`,
          });
        }
      }

      // Findings accumulated after the scan feed the verdict too.
      scan.verdict = scan.findings.some((f) => f.level === "error") ? "fail" : "pass";

      const requires = new Set(scan.requires);
      if (scan.verdict === "pass" && !requires.has(LOCAL_CHUNK_NUMBERS)) {
        const owner = await sharedLibraryOwner(c.env.DB, release.mod_id as string, scan.chunkIds);
        if (owner) {
          requires.add(LOCAL_CHUNK_NUMBERS);
          scan.findings.push({
            level: "warning",
            code: "needs_new_launcher",
            message:
              `A shader library here has the same chunk as one in ${owner}, and launchers up to ` +
              "0.23 open only one of them: players need a launcher with local chunk numbers, " +
              "and older launchers are told to update. Cooking under another chunk number " +
              "avoids this.",
          });
        }
      }

      const held =
        scan.verdict === "pass" &&
        needsReview({ map: map !== null, banks: scan.banks.length }, user);
      if (held) {
        scan.findings.push({
          level: "warning",
          code: "awaiting_review",
          message: "Maps and vehicle banks from new authors wait for a moderator before they are listed.",
        });
      }
      const finalStatus = scan.verdict === "pass" ? (held ? "pending" : "published") : "rejected";

      const statements = [
        c.env.DB.prepare(
          `INSERT INTO release_scans (id, release_id, verdict, findings, scanner_version)
           VALUES (?1, ?2, ?3, ?4, ?5)`,
        ).bind(
          crypto.randomUUID(),
          id,
          scan.verdict,
          JSON.stringify(scan.findings),
          SCANNER_VERSION,
        ),
        c.env.DB.prepare(`DELETE FROM release_chunks WHERE release_id = ?1`).bind(id),
        c.env.DB.prepare(
          `UPDATE mod_releases
           SET status = CASE WHEN status = 'pending' AND r2_key = ?11 THEN ?2 ELSE NULL END,
               r2_key = CASE WHEN ?2 = 'rejected' THEN NULL ELSE r2_key END,
               signing_key_id = ?3, changes_json = ?4, sha256 = ?5, file_size = ?6,
               forge_pack_json = ?7, banks_json = ?8, map_json = ?9, requires = ?10
           WHERE id = ?1`,
        ).bind(
          id,
          finalStatus,
          signingKeyId,
          scan.changes ? JSON.stringify(scan.changes) : null,
          streamed.sha256,
          streamed.size,
          scan.verdict === "pass" && forgePack ? JSON.stringify(forgePack) : null,
          JSON.stringify(scan.banks),
          scan.verdict === "pass" && map ? JSON.stringify(map) : null,
          requires.size ? JSON.stringify([...requires]) : null,
          key,
        ),
        c.env.DB.prepare(`DELETE FROM release_deps WHERE release_id = ?1`).bind(id),
      ];
      if (scan.verdict === "pass") {
        if (forgePack) {
          statements.push(c.env.DB.prepare(
            `UPDATE mods SET category = 'forge', updated_at = datetime('now') WHERE id = ?1`,
          ).bind(release.mod_id as string));
        }
        for (const dep of scan.manifest?.deps ?? []) {
          statements.push(
            c.env.DB.prepare(
              `INSERT OR IGNORE INTO release_deps (release_id, dep_slug, semver_range) VALUES (?1, ?2, ?3)`,
            ).bind(id, dep.slug, dep.range),
          );
        }
      }
      if (map && finalStatus === "published") {
        statements.push(mapListingUpsert(c.env.DB, release.mod_id as string, map));
      }
      if (held) {
        statements.push(
          c.env.DB.prepare(
            `INSERT INTO release_reviews (release_id, state) VALUES (?1, 'pending')
             ON CONFLICT(release_id) DO UPDATE SET state = 'pending', reason = NULL,
               reviewed_by = NULL, reviewed_at = NULL`,
          ).bind(id),
        );
      } else {
        // Refused this time, or published by an author trusted since: either
        // way there is nothing left for a moderator to decide.
        statements.push(c.env.DB.prepare(`DELETE FROM release_reviews WHERE release_id = ?1`).bind(id));
      }
      if (signingKeyId) {
        statements.push(
          c.env.DB.prepare(`UPDATE user_keys SET last_used_at = datetime('now') WHERE id = ?1`).bind(
            signingKeyId,
          ),
        );
      }
      if (finalStatus === "published") {
        // A first published release takes its draft mod live with it.
        statements.push(
          c.env.DB.prepare(
            `UPDATE mods SET status = 'published', updated_at = datetime('now')
             WHERE id = ?1 AND status = 'draft'`,
          ).bind(release.mod_id as string),
        );
      }
      if (scan.verdict === "pass") {
        // Chunk identity, batched under D1's bound-parameter budget. A map
        // in review records its chunks too, so conflicts show before it
        // publishes.
        const PER = 40;
        for (let i = 0; i < scan.chunkIds.length; i += PER) {
          const slice = scan.chunkIds.slice(i, i + PER);
          const values = slice.map((_, j) => `(?1, ?${j + 2})`).join(", ");
          statements.push(
            c.env.DB.prepare(
              `INSERT OR IGNORE INTO release_chunks (release_id, chunk_id) VALUES ${values}`,
            ).bind(id, ...slice.map((s) => s.buffer.slice(s.byteOffset, s.byteOffset + 12))),
          );
        }
      }
      try {
        // The status NOT NULL constraint rolls back the entire D1 batch on
        // a stale scan, including listings, reviews and chunk-index writes.
        await c.env.DB.batch(statements);
      } catch (e) {
        if (String(e).includes("NOT NULL constraint failed: mod_releases.status")) {
          return c.json({ error: "changed", message: "The upload changed during scanning." }, 409);
        }
        throw e;
      }
      if (finalStatus === "rejected") c.executionCtx.waitUntil(c.env.UPLOADS_BUCKET.delete(key));

      return c.json(
        {
          id,
          mod_id: release.mod_id as string,
          version: release.version as string,
          status: finalStatus as "pending" | "published" | "rejected",
          sha256: streamed.sha256,
          signature: (release.signature as string) ?? null,
          file_size: (release.file_size as number) ?? null,
          chunk_count: scan.verdict === "pass" ? scan.chunkIds.length : 0,
          findings: scan.findings,
          review_reason: null,
          created_at: release.created_at as string,
          published_by: (release.published_by as string) ?? user.id,
          published_by_username: user.display_name ?? user.discord_username,
          signer_fingerprint: signerFingerprint,
          signer_key_revoked: false,
          requires: [...requires],
        },
        200,
      );
    },
  );

  // ── Release status ──────────────────────────────────────────────────

  app.openapi(
    createRoute({
      method: "get",
      path: "/releases/{id}",
      tags: ["releases"],
      summary: "Release status and scan findings",
      request: { params: z.object({ id: z.string() }) },
      responses: {
        200: {
          description: "The release.",
          content: { "application/json": { schema: ReleaseStatusSchema } },
        },
        404: { description: "No such release.", content: { "application/json": { schema: ErrorSchema } } },
      },
    }),
    async (c) => {
      const { id } = c.req.valid("param");
      const release = await c.env.DB.prepare(`${RELEASE_STATUS_SELECT} WHERE r.id = ?1`)
        .bind(id)
        .first<Record<string, unknown>>();
      c.header("Vary", CLIENT_VARY, { append: true });
      if (!release) return c.json({ error: "not_found" }, 404);
      const status = releaseStatusFromRow(release);
      // A launcher up to 0.23 stops on any status but published and prints it
      // ("Release is <status>, not published"), so a release it cannot install
      // says why there. Current launchers read `requires` themselves.
      const client = clientOf(c.req.raw.headers);
      if (client.kind === "legacy" && status.status === "published" && !compatible(client, status.requires)) {
        status.status = UPDATE_LAUNCHER;
      }
      return c.json(status, 200);
    },
  );

  // ── Every release of a mod ──────────────────────────────────────────

  app.openapi(
    createRoute({
      method: "get",
      path: "/mods/{slug}/releases/all",
      tags: ["publish"],
      summary: "Every release of a mod, whatever its status, newest first",
      description:
        "For the mod's owner, its authors and moderators: what `GET /mods/{slug}/releases` " +
        "leaves out, with each release's scan findings and `review_reason`. An API key " +
        "needs `mods:write`.",
      request: { params: z.object({ slug: z.string() }) },
      responses: {
        200: {
          description: "The releases.",
          content: { "application/json": { schema: ReleaseStatusListSchema } },
        },
        401: { description: "Not signed in.", content: { "application/json": { schema: ErrorSchema } } },
        403: { description: "Not this mod's, or a key without `mods:write`.", content: { "application/json": { schema: ErrorSchema } } },
        404: { description: "No such mod.", content: { "application/json": { schema: ErrorSchema } } },
      },
    }),
    async (c) => {
      // Not requireScoped: that spends the publish budget, and this is a read
      // the manage page makes on every load.
      const auth = await authenticate(c);
      if (!auth) return c.json({ error: "unauthenticated" }, 401);
      if (!hasScope(auth, "mods:write")) {
        return c.json({ error: "insufficient_scope", message: "Needs mods:write." }, 403);
      }
      const { slug } = c.req.valid("param");
      const mod = await c.env.DB.prepare(`SELECT id, owner_id FROM mods WHERE slug = ?1`)
        .bind(slug)
        .first<{ id: string; owner_id: string }>();
      if (!mod) return c.json({ error: "not_found" }, 404);
      if (!(await canSeeUnpublished(c, mod, auth.user))) {
        return c.json({ error: "forbidden" }, 403);
      }
      const rows = await c.env.DB.prepare(
        `${RELEASE_STATUS_SELECT} WHERE r.mod_id = ?1 ORDER BY r.created_at DESC, r.rowid DESC`,
      )
        .bind(mod.id)
        .all<Record<string, unknown>>();
      return c.json({ releases: rows.results.map(releaseStatusFromRow) }, 200);
    },
  );

  // ── Declared changes ────────────────────────────────────────────────

  app.openapi(
    createRoute({
      method: "get",
      path: "/releases/{id}/changes",
      tags: ["releases"],
      summary: "What a release declares it changes",
      description:
        "The change list the archive carried (changes.json): tag edits as " +
        "shipped → modded values, replaced textures and scripts. An author " +
        "declaration rendered for transparency — compare `chunk_count`, " +
        "which is measured from the uploaded containers, to spot a release " +
        "claiming less than it touches. `changes` is null for archives " +
        "predating the format.",
      request: { params: z.object({ id: z.string() }) },
      responses: {
        200: {
          description: "The declared changes.",
          content: { "application/json": { schema: ReleaseChangesSchema } },
        },
        404: { description: "Not published.", content: { "application/json": { schema: ErrorSchema } } },
      },
    }),
    async (c) => {
      const { id } = c.req.valid("param");
      const row = await c.env.DB.prepare(
        `SELECT r.version, r.changes_json,
                (SELECT COUNT(*) FROM release_chunks rc WHERE rc.release_id = r.id) AS chunk_count
         FROM mod_releases r JOIN mods m ON m.id = r.mod_id
         WHERE r.id = ?1 AND r.status = 'published' AND m.status = 'published'`,
      )
        .bind(id)
        .first<{ version: string; changes_json: string | null; chunk_count: number }>();
      if (!row) return c.json({ error: "not_found" }, 404);
      return c.json(
        {
          release_id: id,
          version: row.version,
          chunk_count: row.chunk_count,
          changes: row.changes_json ? JSON.parse(row.changes_json) : null,
        },
        200,
      );
    },
  );

  // ── Download ────────────────────────────────────────────────────────

  app.openapi(
    createRoute({
      method: "get",
      path: "/releases/{id}/download",
      tags: ["releases"],
      summary: "Download the release archive",
      description:
        "Public. A caller that happens to carry a credential — a session " +
        "cookie, or a paired client's API key — also has the download " +
        "attributed to its account, which is what a profile's " +
        "`mods_downloaded` counts. No credential, no attribution; the " +
        "anonymous rollups are counted either way.",
      request: { params: z.object({ id: z.string() }) },
      responses: {
        200: { description: "The .mjolnir archive (zip)." },
        302: { description: "Signed code-mod artifact; redirect to its canonical URL." },
        404: { description: "Not published.", content: { "application/json": { schema: ErrorSchema } } },
        409: {
          description:
            "The release needs a newer launcher than the caller's (a launcher up to 0.23: no " +
            "User-Agent and no `X-MJOLNIR-Launcher`); `message` says to update.",
          content: { "application/json": { schema: ErrorSchema } },
        },
      },
    }),
    async (c) => {
      const { id } = c.req.valid("param");
      const release = await c.env.DB.prepare(
        `SELECT r.r2_key, r.download_url, r.mod_id, m.slug, r.version, r.requires FROM mod_releases r
         JOIN mods m ON m.id = r.mod_id
         WHERE r.id = ?1 AND r.status = 'published' AND m.status = 'published'`,
      )
        .bind(id)
        .first<{
          r2_key: string | null;
          download_url: string | null;
          mod_id: string;
          slug: string;
          version: string;
          requires: string | null;
        }>();
      c.header("Vary", CLIENT_VARY, { append: true });
      if (!release || (!release.r2_key && !release.download_url)) {
        return c.json({ error: "not_found" }, 404);
      }
      // A launcher up to 0.23 would install it broken (docs/chunk_numbering.md);
      // it shows only the code, but a person reading the response gets why.
      // Current launchers check `requires` before they download.
      const client = clientOf(c.req.raw.headers);
      if (client.kind === "legacy" && !compatible(client, parseRequires(release.requires))) {
        return c.json({ error: "needs_new_launcher", message: `This release is ${UPDATE_LAUNCHER}.` }, 409);
      }

      // Who is asking, if anyone. Resolved on the request path rather than
      // inside the waitUntil below because `authenticate` schedules work of
      // its own, and scheduling from an already-detached task is not
      // something to rely on. An anonymous caller costs nothing here: with
      // neither header nor cookie there is nothing to look up.
      const auth = await authenticate(c).catch(() => null);

      // Counter rollups; good enough until download volume argues for
      // Analytics Engine (docs/hub_architecture.md §6). Attribution rides
      // along in the same batch, so a download never waits on bookkeeping
      // and never fails because of it.
      const writes = [
        c.env.DB.prepare(
          `UPDATE mod_releases SET download_count = download_count + 1 WHERE id = ?1`,
        ).bind(id),
        c.env.DB.prepare(`UPDATE mods SET download_count = download_count + 1 WHERE id = ?1`).bind(
          release.mod_id,
        ),
      ];
      if (auth) {
        // First pull only: re-downloading a release one already has is not
        // new activity, so the row's date stays the first one.
        writes.push(
          c.env.DB.prepare(
            `INSERT OR IGNORE INTO mod_downloads (user_id, mod_id, release_id)
             VALUES (?1, ?2, ?3)`,
          ).bind(auth.user.id, release.mod_id, id),
        );
      }
      c.executionCtx.waitUntil(c.env.DB.batch(writes) as unknown as Promise<unknown>);

      // Signed code-mod artifacts live in the releases bucket; redirect to
      // the exact URL the signed manifest named.
      if (release.download_url) {
        return c.redirect(release.download_url, 302);
      }

      // The bucket's own public host serves the archive whole, with its
      // length and byte ranges. Streamed through this Worker a large archive
      // stops short on any connection slower than the bucket: 685 MB arrived
      // complete once in six tries (2026-11-21). Clients check the SHA-256
      // the API gave them, so where the bytes come from changes nothing.
      const publicBase = (c.env.MODS_PUBLIC_URL ?? "").replace(/\/+$/, "");
      if (publicBase) {
        return c.redirect(`${publicBase}/${release.r2_key!.split("/").map(encodeURIComponent).join("/")}`, 302);
      }

      const store = release.r2_key!.startsWith(`releases/${id}/`) ? c.env.UPLOADS_BUCKET : c.env.MODS_BUCKET;
      const obj = await store.get(release.r2_key!);
      if (!obj) return c.json({ error: "not_found" }, 404);
      return c.body(obj.body as unknown as ReadableStream, 200, {
        "Content-Type": "application/zip",
        "Content-Disposition": `attachment; filename="${release.slug}-${release.version}.mjolnir"`,
      });
    },
  );

  // ── Conflicts ───────────────────────────────────────────────────────

  app.openapi(
    createRoute({
      method: "get",
      path: "/releases/{id}/conflicts",
      tags: ["conflicts"],
      summary: "Published releases that claim any of the same chunks",
      description:
        "Two content releases conflict exactly when their IoStore containers " +
        "claim at least one chunk ID in common; whichever mounts later wins " +
        "those chunks. Computed from the uploaded containers, not from " +
        "author declarations.",
      request: { params: z.object({ id: z.string() }) },
      responses: {
        200: {
          description: "Conflicting releases, most-overlapping first.",
          content: { "application/json": { schema: ConflictListSchema } },
        },
        404: { description: "No such release.", content: { "application/json": { schema: ErrorSchema } } },
      },
    }),
    async (c) => {
      const { id } = c.req.valid("param");
      const exists = await c.env.DB.prepare(`SELECT id FROM mod_releases WHERE id = ?1`)
        .bind(id)
        .first();
      if (!exists) return c.json({ error: "not_found" }, 404);

      const rows = await c.env.DB.prepare(
        `SELECT rc2.release_id, m.slug AS mod_slug, m.name AS mod_name,
                r2.version, COUNT(*) AS shared_chunks
         FROM release_chunks rc1
         JOIN release_chunks rc2 ON rc2.chunk_id = rc1.chunk_id
                                AND rc2.release_id != rc1.release_id
         JOIN mod_releases r2 ON r2.id = rc2.release_id AND r2.status = 'published'
         JOIN mods m ON m.id = r2.mod_id AND m.status = 'published'
         WHERE rc1.release_id = ?1
         GROUP BY rc2.release_id
         ORDER BY shared_chunks DESC`,
      )
        .bind(id)
        .all();

      return c.json(
        {
          release_id: id,
          conflicts: rows.results.map((r) => ({
            release_id: r.release_id as string,
            mod_slug: r.mod_slug as string,
            mod_name: r.mod_name as string,
            version: r.version as string,
            shared_chunks: r.shared_chunks as number,
          })),
        },
        200,
      );
    },
  );

  app.openapi(
    createRoute({
      method: "post",
      path: "/conflicts/check",
      tags: ["conflicts"],
      summary: "Conflict matrix for a set of releases",
      description:
        "The endpoint mod managers integrate against: given the releases a " +
        "profile intends to install, returns every pair that claims the same " +
        "chunk. An empty list means any load order works.",
      request: {
        body: {
          content: { "application/json": { schema: ConflictCheckRequestSchema } },
        },
      },
      responses: {
        200: {
          description: "All conflicting pairs.",
          content: { "application/json": { schema: ConflictCheckResponseSchema } },
        },
      },
    }),
    async (c) => {
      const { release_ids } = c.req.valid("json");
      const unique = [...new Set(release_ids)];
      const marks = unique.map((_, i) => `?${i + 1}`).join(", ");

      const rows = await c.env.DB.prepare(
        `SELECT a.release_id AS ra, b.release_id AS rb, a.chunk_id
         FROM release_chunks a
         JOIN release_chunks b ON b.chunk_id = a.chunk_id AND a.release_id < b.release_id
         WHERE a.release_id IN (${marks}) AND b.release_id IN (${marks})`,
      )
        .bind(...unique)
        .all();

      const pairs = new Map<string, { a: string; b: string; n: number; sample: string[] }>();
      for (const r of rows.results) {
        const key = `${r.ra}|${r.rb}`;
        let p = pairs.get(key);
        if (!p) {
          p = { a: r.ra as string, b: r.rb as string, n: 0, sample: [] };
          pairs.set(key, p);
        }
        p.n++;
        if (p.sample.length < 10) {
          p.sample.push(chunkIdToHex(new Uint8Array(r.chunk_id as ArrayBuffer)));
        }
      }

      return c.json(
        {
          pairs: [...pairs.values()].map((p) => ({
            a: p.a,
            b: p.b,
            shared_chunks: p.n,
            sample_chunk_ids: p.sample,
          })),
        },
        200,
      );
    },
  );
}
