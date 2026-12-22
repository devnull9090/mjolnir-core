/**
 * Shared looks: a saved armor set, helmet and weapon skins, with a picture
 * the game rendered (migrations/0033, docs/armory.md).
 *
 * A look is untrusted input made of tag names. Nothing here grants or
 * checks ownership: the hub stores names, and the game asks its own
 * entitlement question for every piece each time a look is applied.
 *
 * Who sees what: a private look is its owner's cloud save and nobody else
 * ever sees it, moderators included. An unlisted one opens by link or code
 * and is never listed. The name and pieces publish at once; the picture
 * waits for a moderator, as gallery images do (community.ts), and until then
 * only its owner and moderators can load it.
 */
import type { OpenAPIHono } from "@hono/zod-openapi";
import { createRoute, z } from "@hono/zod-openapi";
import type { Context } from "hono";

import { privateStream, privateText, privacyMessage } from "../asset-privacy";
import { cleanScreenshot } from "../image-privacy";
import { imageSize, trimPng } from "../image-size";
import { requireModerator } from "./account";
import { authenticate, rateLimit, requireScoped, sha256Hex } from "./auth";
import type { ApiEnv, SessionUser } from "./bindings";
import { MEDIA_TYPES, viewerKey } from "./community";
import { decodeCursor, encodeCursor } from "./cursor";
import { siteUrl } from "./device";
import { lookupAllowed, newJoinCode, noteLookupMiss, parseJoinCode } from "./lobby";
import { audit } from "./moderation";
import { ErrorSchema, avatarUrl } from "./schemas";

type Ctx = Context<ApiEnv>;
type Db = ApiEnv["Bindings"]["DB"];
type Row = Record<string, unknown>;

export const MAX_LOOK_BYTES = 8 * 1024;
export const MAX_LOOK_WEAPONS = 24;
export const MAX_LOOKS_PER_USER = 100;
export const MAX_LOOK_IMAGE_BYTES = 4 * 1024 * 1024;
/** The game can only write PNG, and a 640x360 render of it was 45-320 KB. */
export const MAX_LOOK_THUMB_BYTES = 512 * 1024;
export const LOOK_THUMB = { width: 640, height: 360 };
const LOOK_IMAGE_MIN = { width: 1280, height: 720 };
const LOOK_IMAGE_MAX = { width: 2560, height: 1440 };
/** As mods (moderation.ts): this many accounts with open reports hide a look. */
const AUTO_HIDE_REPORTERS = 3;
/** Wrong codes here never lock an address out of joining games, or back. */
export const LOOK_MISSES = "look_lookup_miss";
/** Names a word prefix may match before the list is cut. */
const PREFIX_MATCHES = 500;

// ── The look document ─────────────────────────────────────────────────

const TAG_NAME = /^Blam\.Customization\.[A-Za-z0-9_]+(\.[A-Za-z0-9_]+)?$/;

export const LookTagSchema = z
  .string()
  .max(96)
  .regex(TAG_NAME, "Must be a Blam.Customization tag name.")
  .openapi({ example: "Blam.Customization.MasterChief.Mkiv_001" });

/** A color of the player's own over the set's, in the one spelling the game writes. */
const LookColorSchema = z
  .string()
  .regex(/^#[0-9a-f]{6}$/, "Must be a color such as #12ab9f.")
  .openapi({ example: "#12ab9f" });

export const LookDocSchema = z
  .object({
    schema_version: z.literal(1),
    armor: z.object({ set: LookTagSchema, helmet: LookTagSchema.optional(), color: LookColorSchema.optional() }).strict().optional(),
    weapons: z.record(LookTagSchema, LookTagSchema).optional(),
  })
  .strict()
  .superRefine((doc, ctx) => {
    const weapons = Object.entries(doc.weapons ?? {});
    if (!doc.armor && weapons.length === 0) {
      ctx.addIssue({ code: "custom", message: "A look needs armor or at least one weapon." });
    }
    if (weapons.length > MAX_LOOK_WEAPONS) {
      ctx.addIssue({ code: "custom", path: ["weapons"], message: `At most ${MAX_LOOK_WEAPONS} weapons.` });
    }
    const seen = new Set<string>();
    for (const [object, skin] of weapons) {
      if (!skin.startsWith(`${object}.`)) {
        ctx.addIssue({ code: "custom", path: ["weapons", object], message: "A skin must be a child of its weapon." });
      }
      // Tags are not case sensitive in the game, so two spellings are one weapon.
      if (seen.has(object.toLowerCase())) {
        ctx.addIssue({ code: "custom", path: ["weapons", object], message: "A weapon may appear only once." });
      }
      seen.add(object.toLowerCase());
    }
    if (canonicalLook(doc).length > MAX_LOOK_BYTES) {
      ctx.addIssue({ code: "custom", message: `At most ${MAX_LOOK_BYTES} bytes.` });
    }
  })
  .openapi("LookDocument");

export type LookDoc = z.infer<typeof LookDocSchema>;

/** Sorted keys, no spaces: the same look is the same text, and hash. */
export function canonicalLook(value: unknown): string {
  if (value && typeof value === "object" && !Array.isArray(value)) {
    const fields = Object.entries(value)
      .filter(([, v]) => v !== undefined)
      .sort(([a], [b]) => (a < b ? -1 : a > b ? 1 : 0));
    return `{${fields.map(([k, v]) => `${JSON.stringify(k)}:${canonicalLook(v)}`).join(",")}}`;
  }
  return JSON.stringify(value);
}

/** Whether it needs MJOLNIR to show: a helmet that is not the set's own. */
export function isExtended(doc: LookDoc): boolean {
  return !!doc.armor?.helmet && doc.armor.helmet.toLowerCase() !== doc.armor.set.toLowerCase();
}

/** `Blam.Customization.Magnum` of `Blam.Customization.Magnum.Keyes_001`. */
function objectOf(tag: string): string {
  return tag.split(".").slice(0, 3).join(".");
}

function words(text: string): string[] {
  const found = text.normalize("NFKC").toLowerCase().match(/[\p{L}\p{N}]+/gu) ?? [];
  return [...new Set(found.map((w) => w.slice(0, 40)))].slice(0, 12);
}

/** What a public look is found by (look_terms in 0033). */
function lookTerms(name: string, doc: LookDoc): string[] {
  const pieces = [doc.armor?.set, doc.armor?.helmet, ...Object.values(doc.weapons ?? {})].filter(
    (t): t is string => !!t,
  );
  return [
    ...new Set([
      ...words(name).map((w) => `w:${w}`),
      ...pieces.map((t) => `i:${t.toLowerCase()}`),
      ...pieces.map((t) => `s:${objectOf(t).toLowerCase()}`),
    ]),
  ];
}

/**
 * Statements that make look_terms match the look's row, to run in the batch
 * that wrote it. The insert reads the row, so a look that is not public
 * right now ends up with none.
 */
function termStatements(db: Db, id: string, terms: string[]) {
  return [
    db.prepare(`DELETE FROM look_terms WHERE look_id = ?1`).bind(id),
    db
      .prepare(
        `INSERT INTO look_terms (term, published_at, look_id)
         SELECT j.value, l.published_at, l.id FROM looks l, json_each(?2) j
         WHERE l.id = ?1 AND l.status = 'published' AND l.visibility = 'public'`,
      )
      .bind(id, JSON.stringify(terms)),
  ];
}

// ── Shapes ────────────────────────────────────────────────────────────

const VISIBILITY = z.enum(["private", "unlisted", "public"]);
const LookName = z
  .string()
  .trim()
  .min(1)
  .max(60)
  .regex(/^[^\p{C}]+$/u, "The name has characters that cannot be shown.");
const LookDescription = z.string().trim().max(500);

const LookSummarySchema = z
  .object({
    id: z.string(),
    code: z.string().openapi({ example: "K7QF2M9X", description: "What its link ends in, and what a player types in game." }),
    name: z.string(),
    description: z.string().nullable(),
    owner: z.object({ id: z.string(), name: z.string(), avatar_url: z.string().nullable() }),
    visibility: VISIBILITY,
    status: z.enum(["published", "hidden"]),
    extended: z.boolean().openapi({ description: "It uses a helmet that is not the set's own, which needs MJOLNIR to show." }),
    image_url: z.string().nullable().openapi({
      description: "The render, hub-relative. Null until a moderator approves it, except to its owner and moderators.",
    }),
    thumb_url: z.string().nullable().openapi({ description: "The same at 640x360." }),
    image_status: z.enum(["none", "pending", "approved", "rejected"]).openapi({
      description: "Only its owner and moderators see `pending` and `rejected`; everyone else sees `none`.",
    }),
    like_count: z.number().int(),
    save_count: z.number().int(),
    created_at: z.string(),
    updated_at: z.string(),
    published_at: z.string().nullable(),
  })
  .openapi("LookSummary");

const LookSchema = LookSummarySchema.extend({
  look: LookDocSchema,
  remix_of: z.string().nullable(),
  game_build: z.string().nullable(),
  client_version: z.string().nullable(),
  liked: z.boolean().openapi({ description: "Whether the caller likes it; false when signed out." }),
  share_url: z.string(),
}).openapi("Look");

export type LookSummary = z.infer<typeof LookSummarySchema>;
export type LookDetail = Omit<z.infer<typeof LookSchema>, "share_url">;

const LookListSchema = z
  .object({ looks: z.array(LookSummarySchema), next_cursor: z.string().nullable() })
  .openapi("LookList");

const LookCreateSchema = z
  .object({
    name: LookName,
    description: LookDescription.optional(),
    visibility: VISIBILITY.default("private"),
    look: LookDocSchema,
    remix_of: z.string().uuid().optional().openapi({ description: "The look this one was made from." }),
    game_build: z.string().regex(/^[\w.+-]{1,40}$/).optional(),
    client_version: z.string().regex(/^[\w.+-]{1,40}$/).optional(),
  })
  .strict()
  .openapi("LookCreate");

const LookPatchSchema = z
  .object({
    name: LookName.optional(),
    description: LookDescription.nullable().optional(),
    visibility: VISIBILITY.optional(),
    look: LookDocSchema.optional().openapi({
      description: "Replacing the pieces removes the picture, which no longer shows them.",
    }),
  })
  .strict()
  .openapi("LookPatch");

const UploadTarget = z.object({
  method: z.literal("PUT"),
  url: z.string().openapi({ description: "Below /api/v1." }),
  max_bytes: z.number().int(),
});

const LookCreatedSchema = z
  .object({
    id: z.string(),
    code: z.string(),
    share_url: z.string(),
    name: z.string(),
    visibility: VISIBILITY,
    status: z.enum(["published", "hidden"]),
    uploads: z.object({ image: UploadTarget, thumb: UploadTarget }),
  })
  .openapi("LookCreated");

const LookImageSchema = z
  .object({
    variant: z.enum(["full", "thumb"]),
    rev: z.string(),
    width: z.number().int(),
    height: z.number().int(),
    bytes: z.number().int(),
    image_status: z.enum(["pending", "approved"]),
  })
  .openapi("LookImage");

const REPORT_REASONS = ["nsfw", "name", "broken", "stolen", "spam", "other"] as const;

const QueuedLookSchema = z
  .object({
    id: z.string(),
    code: z.string(),
    name: z.string(),
    description: z.string().nullable(),
    owner: z.object({ id: z.string(), name: z.string() }),
    visibility: VISIBILITY,
    status: z.enum(["published", "hidden"]),
    image_status: z.enum(["none", "pending", "approved", "rejected"]),
    image_url: z.string().nullable(),
    thumb_url: z.string().nullable(),
    image_rev: z.string().nullable().openapi({ description: "Send both revs back with an image decision." }),
    thumb_rev: z.string().nullable(),
    reports: z.array(
      z.object({
        id: z.string(),
        reporter: z.string(),
        reason: z.enum(REPORT_REASONS),
        detail: z.string().nullable(),
        created_at: z.string(),
      }),
    ),
    updated_at: z.string(),
  })
  .openapi("QueuedLook");

const LookDecisionSchema = z
  .object({
    action: z.enum(["approve_image", "reject_image", "hide", "restore", "remove", "dismiss_reports"]),
    image_rev: z.string().nullable().optional(),
    thumb_rev: z.string().nullable().optional(),
  })
  .strict()
  .openapi("LookDecision");

// ── Reading ───────────────────────────────────────────────────────────

/** Who is asking; null for a signed-out visitor. */
export type LookViewer = Pick<SessionUser, "id" | "role"> | null;

const LOOK_COLUMNS = `
  l.id, l.owner_id, l.code, l.name, l.description, l.visibility, l.status, l.extended,
  l.image_rev, l.thumb_rev, l.image_status, l.like_count, l.save_count,
  l.created_at, l.updated_at, l.published_at,
  COALESCE(u.display_name, u.discord_username) AS owner_name, u.discord_avatar AS owner_avatar`;

function imageUrl(id: string, variant: "full" | "thumb", rev: unknown): string | null {
  return rev ? `/api/v1/looks/${id}/image?variant=${variant}&rev=${rev}` : null;
}

function summaryFromRow(r: Row, viewer: LookViewer): LookSummary {
  const trusted = viewer !== null && (viewer.id === r.owner_id || viewer.role !== "user");
  const shown = trusted || r.image_status === "approved";
  return {
    id: r.id as string,
    code: r.code as string,
    name: r.name as string,
    description: (r.description as string) ?? null,
    owner: {
      id: r.owner_id as string,
      name: r.owner_name as string,
      avatar_url: avatarUrl(r.owner_id as string, r.owner_avatar as string | null),
    },
    visibility: r.visibility as LookSummary["visibility"],
    status: r.status as LookSummary["status"],
    extended: r.extended === 1,
    image_url: shown ? imageUrl(r.id as string, "full", r.image_rev) : null,
    thumb_url: shown ? imageUrl(r.id as string, "thumb", r.thumb_rev) : null,
    image_status: shown ? (r.image_status as LookSummary["image_status"]) : "none",
    like_count: r.like_count as number,
    save_count: r.save_count as number,
    created_at: r.created_at as string,
    updated_at: r.updated_at as string,
    published_at: (r.published_at as string) ?? null,
  };
}

/** Whether `viewer` may open this look at all. */
function canOpen(r: Row, viewer: LookViewer): boolean {
  if (r.status === "removed" || r.owner_banned_at) return false;
  if (viewer?.id === r.owner_id) return true;
  if (r.visibility === "private") return false;
  return r.status === "published" || (viewer !== null && viewer.role !== "user");
}

const UUID = /^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$/i;

/** One look by id or by code in any spelling, as `viewer` may see it. */
export async function getLook(db: Db, key: string, viewer: LookViewer): Promise<LookDetail | null> {
  const code = parseJoinCode(key.slice(0, 64));
  if (!code && !UUID.test(key)) return null;
  const r = await db
    .prepare(
      `SELECT ${LOOK_COLUMNS}, l.look_json, l.remix_of, l.game_build, l.client_version,
              u.banned_at AS owner_banned_at,
              EXISTS (SELECT 1 FROM look_likes k WHERE k.user_id = ?2 AND k.look_id = l.id) AS liked
       FROM looks l JOIN users u ON u.id = l.owner_id
       WHERE ${code ? "l.code" : "l.id"} = ?1`,
    )
    .bind(code ?? key.toLowerCase(), viewer?.id ?? "")
    .first<Row>();
  if (!r || !canOpen(r, viewer)) return null;
  return {
    ...summaryFromRow(r, viewer),
    look: JSON.parse(r.look_json as string) as LookDoc,
    remix_of: (r.remix_of as string) ?? null,
    game_build: (r.game_build as string) ?? null,
    client_version: (r.client_version as string) ?? null,
    liked: r.liked === 1,
  };
}

export const LOOK_SORTS = ["newest", "liked", "saved"] as const;

export interface LookListQuery {
  q?: string;
  /** A skin tag the look uses. */
  item?: string;
  /** An object tag: a weapon, or MasterChief for armor. */
  subject?: string;
  extended?: boolean;
  owner?: string;
  sort?: (typeof LOOK_SORTS)[number];
  cursor?: string;
  limit?: number;
}

/**
 * Public looks. The driving table is chosen here rather than by the planner
 * (CROSS JOIN fixes the order in SQLite), because D1 keeps no statistics:
 * an item or whole word walks its own range of look_terms, a word prefix a
 * bounded set of looks, and everything else the sort's partial index. A text
 * or item search is always newest first. null for a bad cursor.
 */
export async function listLooks(
  db: Db,
  q: LookListQuery,
): Promise<{ looks: LookSummary[]; next_cursor: string | null } | null> {
  const limit = Math.min(Math.max(q.limit ?? 24, 1), 48);
  const cur = decodeCursor(q.cursor);
  if (q.cursor && (!cur || !["string", "number"].includes(typeof cur.v))) return null;

  const typed = q.q === undefined ? [] : words(q.q);
  if (q.q?.trim() && !typed.length) return { looks: [], next_cursor: null };
  // The last word may still be being typed, so it matches as a prefix.
  const prefix = typed.pop();
  const terms = [
    ...(q.item ? [`i:${q.item.toLowerCase()}`] : []),
    ...typed.map((w) => `w:${w}`),
  ];
  const sort = q.item || prefix ? "newest" : (q.sort ?? "newest");
  if (q.subject) terms.push(`s:${q.subject.toLowerCase()}`);

  const binds: (string | number)[] = [];
  const bind = (v: string | number) => {
    binds.push(v);
    return `?${binds.length}`;
  };
  const where = ["l.status = 'published'", "l.visibility = 'public'", "u.banned_at IS NULL"];

  let from = "looks l";
  let order = { newest: "l.published_at", liked: "l.like_count", saved: "l.save_count" }[sort];
  let tie = "l.id";
  if (terms.length && sort === "newest") {
    from = "look_terms t CROSS JOIN looks l ON l.id = t.look_id";
    where.push(`t.term = ${bind(terms.shift()!)}`);
    order = "t.published_at";
    tie = "t.look_id";
  } else if (prefix) {
    from = `(SELECT DISTINCT look_id FROM look_terms
             WHERE term >= ${bind(`w:${prefix}`)} AND term < ${bind(`w:${prefix}\u{10ffff}`)}
             LIMIT ${PREFIX_MATCHES}) p CROSS JOIN looks l ON l.id = p.look_id`;
  }
  for (const term of terms) {
    where.push(`EXISTS (SELECT 1 FROM look_terms x
      WHERE x.term = ${bind(term)} AND x.published_at = l.published_at AND x.look_id = l.id)`);
  }
  if (prefix && order === "t.published_at") {
    where.push(`EXISTS (SELECT 1 FROM look_terms x WHERE x.look_id = l.id
      AND x.term >= ${bind(`w:${prefix}`)} AND x.term < ${bind(`w:${prefix}\u{10ffff}`)})`);
  }
  if (q.extended !== undefined) where.push(`l.extended = ${q.extended ? 1 : 0}`);
  if (q.owner) where.push(`l.owner_id = ${bind(q.owner)}`);
  if (cur) where.push(`(${order}, ${tie}) < (${bind(cur.v)}, ${bind(cur.id)})`);

  const rows = await db
    .prepare(
      `SELECT ${LOOK_COLUMNS}
       FROM ${from} CROSS JOIN users u ON u.id = l.owner_id
       WHERE ${where.join(" AND ")}
       ORDER BY ${order} DESC, ${tie} DESC
       LIMIT ${limit + 1}`,
    )
    .bind(...binds)
    .all<Row>();
  const page = rows.results.slice(0, limit);
  const last = page[page.length - 1];
  const value = { newest: "published_at", liked: "like_count", saved: "save_count" }[sort];
  return {
    looks: page.map((r) => summaryFromRow(r, null)),
    next_cursor:
      rows.results.length > limit && last
        ? encodeCursor({ v: last[value] as string | number, id: last.id as string })
        : null,
  };
}

/** Everything `viewer` has saved, private looks included, newest first. */
export async function listOwnLooks(db: Db, viewer: NonNullable<LookViewer>): Promise<LookSummary[]> {
  const rows = await db
    .prepare(
      `SELECT ${LOOK_COLUMNS}
       FROM looks l JOIN users u ON u.id = l.owner_id
       WHERE l.owner_id = ?1 AND l.status <> 'removed'
       ORDER BY l.created_at DESC, l.id DESC LIMIT ${MAX_LOOKS_PER_USER}`,
    )
    .bind(viewer.id)
    .all<Row>();
  return rows.results.map((r) => summaryFromRow(r, viewer));
}

// ── Pictures ──────────────────────────────────────────────────────────

const VARIANTS = ["full", "thumb"] as const;
type Variant = (typeof VARIANTS)[number];

function imageKey(id: string, rev: string, variant: Variant, ext: string): string {
  return `looks/${id}/${rev}-${variant}.${ext}`;
}

/** The R2 keys a row's picture is stored under. */
function imageKeys(id: string, r: Row): string[] {
  const keys: string[] = [];
  if (r.image_rev) keys.push(imageKey(id, r.image_rev as string, "full", r.image_ext as string));
  if (r.thumb_rev) keys.push(imageKey(id, r.thumb_rev as string, "thumb", r.thumb_ext as string));
  return keys;
}

const NO_IMAGE = `image_rev = NULL, image_ext = NULL, image_width = NULL, image_height = NULL,
  image_bytes = NULL, thumb_rev = NULL, thumb_ext = NULL, thumb_bytes = NULL,
  image_status = 'none', reviewed_by = NULL, reviewed_at = NULL`;

/** Drops stored pictures once no row names them. */
function dropImages(c: Ctx, keys: string[]) {
  if (keys.length) c.executionCtx.waitUntil(c.env.UPLOADS_BUCKET.delete(keys).catch(() => {}));
}

/**
 * Reads the row's stored pictures. Run in the same batch as the write that
 * replaces them, so a second upload in between is not left in storage.
 */
function storedImages(db: Db, id: string) {
  return db.prepare(`SELECT image_rev, image_ext, thumb_rev, thumb_ext FROM looks WHERE id = ?1`).bind(id);
}

function sizeFits(variant: Variant, s: { width: number; height: number }): boolean {
  if (variant === "thumb") return s.width === LOOK_THUMB.width && s.height === LOOK_THUMB.height;
  return (
    s.width * 9 === s.height * 16 &&
    s.width >= LOOK_IMAGE_MIN.width &&
    s.width <= LOOK_IMAGE_MAX.width
  );
}

// ── Routes ────────────────────────────────────────────────────────────

const Err = (description: string) => ({
  description,
  content: { "application/json": { schema: ErrorSchema } },
});
const Ok = (description: string) => ({
  description,
  content: { "application/json": { schema: z.object({ ok: z.boolean() }) } },
});
const IdParam = z.object({ id: z.string().uuid() });
const SCOPE = "looks:write";

function uploadTargets(id: string) {
  const target = (variant: Variant, max_bytes: number) => ({
    method: "PUT" as const,
    url: `/looks/${id}/image?variant=${variant}`,
    max_bytes,
  });
  return { image: target("full", MAX_LOOK_IMAGE_BYTES), thumb: target("thumb", MAX_LOOK_THUMB_BYTES) };
}

function isUnique(e: unknown, column: string): boolean {
  return new RegExp(`UNIQUE constraint failed: .*looks\\.${column}`, "i").test(String(e));
}

/** The caller's own look, for a write; null when it is not theirs. */
function ownLook(c: Ctx, id: string, ownerId: string): Promise<Row | null> {
  return c.env.DB.prepare(`SELECT * FROM looks WHERE id = ?1 AND owner_id = ?2 AND status <> 'removed'`)
    .bind(id, ownerId)
    .first<Row>();
}

/** Whether a look is open to everyone who has its link: what can be liked, counted and reported. */
async function sharedLook(c: Ctx, id: string): Promise<{ owner_id: string } | null> {
  return c.env.DB.prepare(
    `SELECT l.owner_id FROM looks l JOIN users u ON u.id = l.owner_id AND u.banned_at IS NULL
     WHERE l.id = ?1 AND l.status = 'published' AND l.visibility <> 'private'`,
  )
    .bind(id)
    .first<{ owner_id: string }>();
}

export function registerLookRoutes(app: OpenAPIHono<ApiEnv>) {
  app.openapi(
    createRoute({
      method: "get",
      path: "/looks",
      tags: ["looks"],
      summary: "Browse shared looks",
      description: "Public looks without their pieces. A search by `q` or `item` is always newest first.",
      request: {
        query: z.object({
          q: z.string().max(80).optional().openapi({ description: "Words of the name." }),
          item: LookTagSchema.optional().openapi({ description: "Only looks that use this skin." }),
          subject: LookTagSchema.optional().openapi({
            description: "Only looks that dress this object.",
            example: "Blam.Customization.AssaultRifle",
          }),
          extended: z.enum(["0", "1"]).optional(),
          owner: z.string().max(64).optional().openapi({ description: "A user id." }),
          sort: z.enum(LOOK_SORTS).default("newest"),
          limit: z.coerce.number().int().min(1).max(48).default(24),
          cursor: z.string().max(400).optional(),
        }),
      },
      responses: {
        200: { description: "A page of looks.", content: { "application/json": { schema: LookListSchema } } },
        400: Err("Bad filter or cursor."),
      },
    }),
    async (c) => {
      const { extended, ...q } = c.req.valid("query");
      const page = await listLooks(c.env.DB, {
        ...q,
        extended: extended === undefined ? undefined : extended === "1",
      });
      if (!page) return c.json({ error: "bad_cursor" }, 400);
      return c.json(page, 200);
    },
  );

  app.openapi(
    createRoute({
      method: "post",
      path: "/looks",
      tags: ["looks"],
      summary: "Save or share a look",
      description:
        "Sending the same pieces again returns the look already saved, unchanged: PATCH it to " +
        "rename or share it. Upload the picture and its thumbnail afterwards, as raw bytes.",
      request: { body: { content: { "application/json": { schema: LookCreateSchema } }, required: true } },
      responses: {
        200: {
          description: "Already saved by this account.",
          content: { "application/json": { schema: LookCreatedSchema } },
        },
        201: { description: "Saved.", content: { "application/json": { schema: LookCreatedSchema } } },
        400: Err("Not a valid look, or too many saved."),
        401: Err("Not signed in."),
        403: Err("Missing looks:write scope."),
        429: Err("Slow down."),
      },
    }),
    async (c) => {
      const auth = await requireScoped(c, SCOPE, "look_create", 30);
      const b = c.req.valid("json");
      const json = canonicalLook(b.look);
      if (privateText(b.name) || privateText(b.description ?? "") || privateText(json)) {
        return c.json({ error: "private_metadata", message: privacyMessage }, 400);
      }
      const sha = await sha256Hex(json);
      const same = () =>
        c.env.DB.prepare(
          `SELECT id, code, name, visibility, status FROM looks
           WHERE owner_id = ?1 AND look_sha256 = ?2 AND status <> 'removed'`,
        )
          .bind(auth.user.id, sha)
          .first<{
            id: string;
            code: string;
            name: string;
            visibility: "private" | "unlisted" | "public";
            status: "published" | "hidden";
          }>();
      const reply = (r: NonNullable<Awaited<ReturnType<typeof same>>>) => ({
        ...r,
        share_url: `${siteUrl(c)}/looks/${r.code}`,
        uploads: uploadTargets(r.id),
      });

      const existing = await same();
      if (existing) return c.json(reply(existing), 200);

      const count = await c.env.DB.prepare(
        `SELECT COUNT(*) AS n FROM looks WHERE owner_id = ?1 AND status <> 'removed'`,
      )
        .bind(auth.user.id)
        .first<number>("n");
      if ((count ?? 0) >= MAX_LOOKS_PER_USER) {
        return c.json(
          { error: "too_many", message: `At most ${MAX_LOOKS_PER_USER} looks an account. Delete one first.` },
          400,
        );
      }

      const remix = b.remix_of ? await getLook(c.env.DB, b.remix_of, auth.user) : null;
      const id = crypto.randomUUID();
      const terms = lookTerms(b.name, b.look);
      for (let attempt = 0; ; attempt++) {
        const code = newJoinCode();
        try {
          await c.env.DB.batch([
            c.env.DB.prepare(
              `INSERT INTO looks (id, owner_id, code, name, description, visibility, look_version,
                                  look_json, look_sha256, extended, game_build, client_version, remix_of,
                                  published_at)
               VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13,
                       CASE WHEN ?6 = 'public' THEN datetime('now') END)`,
            ).bind(
              id,
              auth.user.id,
              code,
              b.name,
              b.description || null,
              b.visibility,
              b.look.schema_version,
              json,
              sha,
              isExtended(b.look) ? 1 : 0,
              b.game_build ?? null,
              b.client_version ?? null,
              remix?.id ?? null,
            ),
            ...termStatements(c.env.DB, id, terms),
          ]);
          return c.json(reply({ id, code, name: b.name, visibility: b.visibility, status: "published" }), 201);
        } catch (e) {
          // The same look sent twice at once: the other request saved it.
          const winner = isUnique(e, "look_sha256") ? await same() : null;
          if (winner) return c.json(reply(winner), 200);
          if (attempt >= 4 || !isUnique(e, "code")) throw e;
        }
      }
    },
  );

  // Before /looks/{key}, which would take "mine" for a code.
  app.openapi(
    createRoute({
      method: "get",
      path: "/looks/mine",
      tags: ["looks"],
      summary: "Every look the caller has saved, private ones included",
      responses: {
        200: {
          description: "Newest first.",
          content: { "application/json": { schema: z.object({ looks: z.array(LookSummarySchema) }) } },
        },
        401: Err("Not signed in."),
        403: Err("Missing looks:write scope."),
        429: Err("Slow down."),
      },
    }),
    async (c) => {
      const auth = await requireScoped(c, SCOPE, "look_mine", 600);
      return c.json({ looks: await listOwnLooks(c.env.DB, auth.user) }, 200);
    },
  );

  app.openapi(
    createRoute({
      method: "get",
      path: "/looks/{key}",
      tags: ["looks"],
      summary: "A look and its pieces, by code or id",
      request: { params: z.object({ key: z.string().max(64) }) },
      responses: {
        200: { description: "The look.", content: { "application/json": { schema: LookSchema } } },
        404: Err("No such look, or it is private."),
        429: Err("Too many wrong codes from this address this hour."),
      },
    }),
    async (c) => {
      const who = c.req.header("cf-connecting-ip") ?? "unknown";
      if (!(await lookupAllowed(c.env.DB, who, LOOK_MISSES))) {
        return c.json({ error: "rate_limited", message: "Too many wrong codes. Try again in an hour." }, 429);
      }
      const viewer = (await authenticate(c))?.user ?? null;
      const look = await getLook(c.env.DB, c.req.valid("param").key, viewer);
      if (!look) {
        await noteLookupMiss(c.env.DB, who, LOOK_MISSES);
        return c.json({ error: "not_found" }, 404);
      }
      return c.json({ ...look, share_url: `${siteUrl(c)}/looks/${look.code}` }, 200);
    },
  );

  app.openapi(
    createRoute({
      method: "patch",
      path: "/looks/{id}",
      tags: ["looks"],
      summary: "Rename, share or change your look",
      request: {
        params: IdParam,
        body: { content: { "application/json": { schema: LookPatchSchema } }, required: true },
      },
      responses: {
        200: { description: "The look as it is now.", content: { "application/json": { schema: LookSchema } } },
        400: Err("Not a valid change."),
        401: Err("Not signed in."),
        403: Err("Missing looks:write scope."),
        404: Err("Not one of your looks."),
        409: Err("Another of your looks has these pieces."),
        429: Err("Slow down."),
      },
    }),
    async (c) => {
      const auth = await requireScoped(c, SCOPE, "look_patch", 60);
      const { id } = c.req.valid("param");
      const b = c.req.valid("json");
      const row = await ownLook(c, id, auth.user.id);
      if (!row) return c.json({ error: "not_found" }, 404);

      const doc = b.look ?? (JSON.parse(row.look_json as string) as LookDoc);
      const json = canonicalLook(doc);
      const name = b.name ?? (row.name as string);
      const description = b.description === undefined ? (row.description as string | null) : b.description || null;
      if (privateText(name) || privateText(description ?? "") || privateText(json)) {
        return c.json({ error: "private_metadata", message: privacyMessage }, 400);
      }
      const redrawn = json !== row.look_json;
      let old: Row | undefined;
      try {
        const [stored] = await c.env.DB.batch([
          storedImages(c.env.DB, id),
          c.env.DB.prepare(
            `UPDATE looks SET name = ?2, description = ?3, visibility = COALESCE(?4, visibility), look_version = ?5,
               look_json = ?6, look_sha256 = ?7, extended = ?8, updated_at = datetime('now'),
               published_at = CASE WHEN COALESCE(?4, visibility) = 'public' THEN COALESCE(published_at, datetime('now'))
                                   ELSE published_at END
               ${redrawn ? `, ${NO_IMAGE}` : ""}
             WHERE id = ?1`,
          ).bind(
            id,
            name,
            description,
            // Unsent stays as stored: a rename must not undo a look just made private.
            b.visibility ?? null,
            doc.schema_version,
            json,
            await sha256Hex(json),
            isExtended(doc) ? 1 : 0,
          ),
          ...termStatements(c.env.DB, id, lookTerms(name, doc)),
        ]);
        old = stored.results[0] as Row | undefined;
      } catch (e) {
        if (!isUnique(e, "look_sha256")) throw e;
        return c.json({ error: "duplicate", message: "Another of your looks has these pieces." }, 409);
      }
      if (redrawn && old) dropImages(c, imageKeys(id, old));
      const look = await getLook(c.env.DB, id, auth.user);
      if (!look) return c.json({ error: "not_found" }, 404);
      return c.json({ ...look, share_url: `${siteUrl(c)}/looks/${look.code}` }, 200);
    },
  );

  app.openapi(
    createRoute({
      method: "delete",
      path: "/looks/{id}",
      tags: ["looks"],
      summary: "Delete your look, its picture included",
      description: "Moderators take one down with POST /moderation/looks/{id}.",
      request: { params: IdParam },
      responses: {
        200: Ok("Deleted."),
        401: Err("Not signed in."),
        403: Err("Missing looks:write scope."),
        404: Err("Not one of your looks."),
        429: Err("Slow down."),
      },
    }),
    async (c) => {
      const auth = await requireScoped(c, SCOPE, "look_delete", 120);
      const { id } = c.req.valid("param");
      const row = await ownLook(c, id, auth.user.id);
      if (!row) return c.json({ error: "not_found" }, 404);
      // Terms, likes and reports go with the row.
      const [stored] = await c.env.DB.batch([
        storedImages(c.env.DB, id),
        c.env.DB.prepare(`DELETE FROM looks WHERE id = ?1`).bind(id),
      ]);
      dropImages(c, imageKeys(id, (stored.results[0] as Row | undefined) ?? row));
      return c.json({ ok: true }, 200);
    },
  );

  // ── Pictures ────────────────────────────────────────────────────────

  app.openapi(
    createRoute({
      method: "put",
      path: "/looks/{id}/image",
      tags: ["looks"],
      summary: "Upload your look's picture or thumbnail",
      description:
        "Raw PNG or JPEG bytes. `full`: 16:9, 1280x720 to 2560x1440, at most 4 MiB. `thumb`: exactly " +
        "640x360, at most 512 KiB. Metadata is removed. Any new upload waits for a moderator again.",
      request: {
        params: IdParam,
        query: z.object({ variant: z.enum(VARIANTS).default("full") }),
        body: {
          content: {
            "application/octet-stream": { schema: z.any().openapi({ type: "string", format: "binary" }) },
          },
        },
      },
      responses: {
        200: { description: "Stored.", content: { "application/json": { schema: LookImageSchema } } },
        400: Err("Not a PNG or JPEG of an accepted size, or it carries private data."),
        401: Err("Not signed in."),
        403: Err("Missing looks:write scope."),
        404: Err("Not one of your looks."),
        409: Err("The look's pieces changed meanwhile, or it was deleted."),
        413: Err("File too large."),
        429: Err("Slow down."),
      },
    }),
    async (c) => {
      const auth = await requireScoped(c, SCOPE, "look_image", 60);
      const { id } = c.req.valid("param");
      const { variant } = c.req.valid("query");
      const row = await ownLook(c, id, auth.user.id);
      if (!row) return c.json({ error: "not_found" }, 404);

      const max = variant === "full" ? MAX_LOOK_IMAGE_BYTES : MAX_LOOK_THUMB_BYTES;
      const tooLarge = { error: "too_large", message: `At most ${max / 1024} KiB.` };
      if (Number(c.req.header("content-length") ?? 0) > max) return c.json(tooLarge, 413);
      let bytes = new Uint8Array(await c.req.arrayBuffer());
      if (bytes.length > max) return c.json(tooLarge, 413);

      const type = MEDIA_TYPES.find((t) => (t.ext === "png" || t.ext === "jpg") && t.match(bytes));
      if (!type) return c.json({ error: "unsupported_type", message: "Only PNG and JPEG are accepted." }, 400);
      const ext = type.ext as "png" | "jpg";
      if (ext === "png") bytes = trimPng(bytes);
      const clean = await cleanScreenshot(new Blob([bytes], { type: type.mime }), ext);
      if (!clean || (await privateStream(clean.stream(), `look.${ext}`, max))) {
        return c.json(
          { error: "private_metadata", message: "Export an upright sRGB picture without metadata or embedded profiles." },
          400,
        );
      }
      const image = new Uint8Array(await clean.arrayBuffer());
      const size = imageSize(image, ext);
      if (!size || !sizeFits(variant, size)) {
        return c.json(
          {
            error: "bad_dimensions",
            message:
              variant === "full"
                ? "The picture must be 16:9, from 1280x720 to 2560x1440."
                : `The thumbnail must be ${LOOK_THUMB.width}x${LOOK_THUMB.height}.`,
          },
          400,
        );
      }

      const rev = newJoinCode();
      const status = auth.user.role === "user" ? ("pending" as const) : ("approved" as const);
      const key = imageKey(id, rev, variant, ext);
      await c.env.UPLOADS_BUCKET.put(key, image, { httpMetadata: { contentType: type.mime } });
      const set =
        variant === "full"
          ? `image_rev = ?2, image_ext = ?3, image_bytes = ?4, image_width = ?6, image_height = ?7`
          : `thumb_rev = ?2, thumb_ext = ?3, thumb_bytes = ?4`;
      // Only onto the pieces it was sent for: a change of pieces meanwhile
      // took the old picture down, and this one does not show the new ones.
      let old: Row | undefined;
      let placed = 0;
      try {
        const [stored, res] = await c.env.DB.batch([
          storedImages(c.env.DB, id),
          c.env.DB.prepare(
            `UPDATE looks SET ${set}, image_status = ?5, reviewed_by = NULL, reviewed_at = NULL,
               updated_at = datetime('now')
             WHERE id = ?1 AND status <> 'removed' AND look_sha256 = ${variant === "full" ? "?8" : "?6"}`,
          ).bind(
            id,
            rev,
            ext,
            image.length,
            status,
            ...(variant === "full" ? [size.width, size.height] : []),
            row.look_sha256 as string,
          ),
        ]);
        old = stored.results[0] as Row | undefined;
        placed = res.meta.changes;
      } finally {
        if (!placed) dropImages(c, [key]);
      }
      if (!placed) {
        return c.json({ error: "changed", message: "The look changed while its picture was sent. Send it again." }, 409);
      }
      dropImages(
        c,
        imageKeys(id, old ?? {}).filter((k) => k.includes(`-${variant}.`)),
      );
      return c.json({ variant, rev, ...size, bytes: image.length, image_status: status }, 200);
    },
  );

  app.openapi(
    createRoute({
      method: "get",
      path: "/looks/{id}/image",
      tags: ["looks"],
      summary: "Serve a look's picture or thumbnail",
      description:
        "Until a moderator approves it, only its owner and moderators get it; everyone else gets 404. " +
        "With the current `rev` the answer may be kept for good, as a new picture has a new `rev`.",
      request: {
        params: IdParam,
        query: z.object({ variant: z.enum(VARIANTS).default("full"), rev: z.string().max(16).optional() }),
      },
      responses: { 200: { description: "The file bytes." }, 404: Err("No such picture.") },
    }),
    async (c) => {
      const { id } = c.req.valid("param");
      const { variant, rev } = c.req.valid("query");
      const r = await c.env.DB.prepare(
        `SELECT l.owner_id, l.visibility, l.status, l.image_status, l.image_rev, l.image_ext,
                l.thumb_rev, l.thumb_ext, u.banned_at AS owner_banned_at
         FROM looks l JOIN users u ON u.id = l.owner_id WHERE l.id = ?1`,
      )
        .bind(id)
        .first<Row>();
      const current = r && (variant === "full" ? r.image_rev : r.thumb_rev);
      if (!r || !current || (rev !== undefined && rev !== current)) return c.json({ error: "not_found" }, 404);
      const open = canOpen(r, null) && r.image_status === "approved";
      if (!open) {
        const me = (await authenticate(c))?.user ?? null;
        const trusted = me !== null && (me.id === r.owner_id || me.role !== "user");
        if (!trusted || !canOpen(r, me)) return c.json({ error: "not_found" }, 404);
      }
      const ext = (variant === "full" ? r.image_ext : r.thumb_ext) as string;
      const obj = await c.env.UPLOADS_BUCKET.get(imageKey(id, current as string, variant, ext));
      if (!obj) return c.json({ error: "not_found" }, 404);
      return c.body(obj.body as unknown as ReadableStream, 200, {
        "X-Content-Type-Options": "nosniff",
        "Content-Type": obj.httpMetadata?.contentType ?? "application/octet-stream",
        "Content-Length": String(obj.size),
        // Unreviewed bytes never land in a shared cache.
        "Cache-Control": !open
          ? "private, no-store"
          : rev
            ? "public, max-age=31536000, immutable"
            : "public, max-age=300",
      });
    },
  );

  // ── Likes and saves ─────────────────────────────────────────────────

  const LikeSchema = z.object({ liked: z.boolean(), like_count: z.number().int() }).openapi("LookLike");
  for (const method of ["put", "delete"] as const) {
    app.openapi(
      createRoute({
        method,
        path: "/looks/{id}/like",
        tags: ["looks"],
        summary: method === "put" ? "Like a look" : "Take your like back",
        request: { params: IdParam },
        responses: {
          200: { description: "The look's likes now.", content: { "application/json": { schema: LikeSchema } } },
          401: Err("Not signed in."),
          403: Err("Missing looks:write scope."),
          404: Err("No such shared look."),
          429: Err("Slow down."),
        },
      }),
      async (c) => {
        const auth = await requireScoped(c, SCOPE, "look_like", 120);
        const { id } = c.req.valid("param");
        if (!(await sharedLook(c, id))) return c.json({ error: "not_found" }, 404);
        await c.env.DB.batch([
          c.env.DB.prepare(
            method === "put"
              ? `INSERT OR IGNORE INTO look_likes (look_id, user_id) VALUES (?1, ?2)`
              : `DELETE FROM look_likes WHERE look_id = ?1 AND user_id = ?2`,
          ).bind(id, auth.user.id),
          c.env.DB.prepare(
            `UPDATE looks SET like_count = (SELECT COUNT(*) FROM look_likes WHERE look_id = ?1) WHERE id = ?1`,
          ).bind(id),
        ]);
        const n = await c.env.DB.prepare(`SELECT like_count FROM looks WHERE id = ?1`)
          .bind(id)
          .first<number>("like_count");
        return c.json({ liked: method === "put", like_count: n ?? 0 }, 200);
      },
    );
  }

  app.openapi(
    createRoute({
      method: "post",
      path: "/looks/{id}/saved",
      tags: ["looks"],
      summary: "Count a look opened in the editor or saved",
      description: "An open beacon: one count per viewer per look per day.",
      request: { params: IdParam },
      responses: { 200: Ok("Counted, or already counted today."), 404: Err("No such shared look.") },
    }),
    async (c) => {
      const { id } = c.req.valid("param");
      if (!(await sharedLook(c, id))) return c.json({ error: "not_found" }, 404);
      if (await rateLimit(c, viewerKey(c), `look_saved:${id}`, 1, 86400)) {
        await c.env.DB.prepare(`UPDATE looks SET save_count = save_count + 1 WHERE id = ?1`).bind(id).run();
      }
      return c.json({ ok: true }, 200);
    },
  );

  // ── Reports and moderation ──────────────────────────────────────────

  app.openapi(
    createRoute({
      method: "post",
      path: "/looks/{id}/reports",
      tags: ["looks"],
      summary: "Report a look",
      description: "One report an account. Enough accounts with open reports hide it until a moderator decides.",
      request: {
        params: IdParam,
        body: {
          content: {
            "application/json": {
              schema: z
                .object({ reason: z.enum(REPORT_REASONS), detail: z.string().trim().max(2000).optional() })
                .openapi("LookReportCreate"),
            },
          },
          required: true,
        },
      },
      responses: {
        200: Ok("This account had already reported it."),
        201: Ok("Filed."),
        400: Err("You cannot report your own look."),
        401: Err("Not signed in."),
        404: Err("No such shared look."),
        429: Err("Slow down."),
      },
    }),
    async (c) => {
      const auth = await authenticate(c);
      if (!auth) return c.json({ error: "unauthenticated" }, 401);
      if (!(await rateLimit(c, auth.subject, "look_reports", 20))) return c.json({ error: "rate_limited" }, 429);
      const { id } = c.req.valid("param");
      const { reason, detail } = c.req.valid("json");
      const look = await sharedLook(c, id);
      if (!look) return c.json({ error: "not_found" }, 404);
      if (look.owner_id === auth.user.id) {
        return c.json({ error: "own_look", message: "This is your own look. You can delete it." }, 400);
      }
      const filed = await c.env.DB.prepare(
        `INSERT OR IGNORE INTO look_reports (id, look_id, reporter_id, reason, detail) VALUES (?1, ?2, ?3, ?4, ?5)`,
      )
        .bind(crypto.randomUUID(), id, auth.user.id, reason, detail || null)
        .run();
      if (!filed.meta.changes) return c.json({ ok: true }, 200);

      // The UNIQUE constraint makes this a count of accounts, not of reports.
      const open = await c.env.DB.prepare(
        `SELECT COUNT(*) AS n FROM look_reports WHERE look_id = ?1 AND status = 'open'`,
      )
        .bind(id)
        .first<number>("n");
      if ((open ?? 0) >= AUTO_HIDE_REPORTERS) {
        const [hidden] = await c.env.DB.batch([
          c.env.DB.prepare(
            `UPDATE looks SET status = 'hidden', updated_at = datetime('now') WHERE id = ?1 AND status = 'published'`,
          ).bind(id),
          c.env.DB.prepare(`DELETE FROM look_terms WHERE look_id = ?1`).bind(id),
        ]);
        if (hidden.meta.changes) {
          await audit(c, null, "look_auto_hidden", "look", id, `${open} accounts with open reports`);
        }
      }
      return c.json({ ok: true }, 201);
    },
  );

  app.openapi(
    createRoute({
      method: "get",
      path: "/moderation/looks",
      tags: ["moderation"],
      summary: "Looks awaiting a moderator",
      description: "`images`: pictures to review. `hidden`: looks out of public view. `reports`: open reports.",
      request: { query: z.object({ queue: z.enum(["images", "hidden", "reports"]).default("images") }) },
      responses: {
        200: {
          description: "Oldest first.",
          content: { "application/json": { schema: z.object({ looks: z.array(QueuedLookSchema) }) } },
        },
        401: Err("Not signed in."),
        403: Err("Moderators only."),
      },
    }),
    async (c) => {
      await requireModerator(c);
      const { queue } = c.req.valid("query");
      const where = {
        images: `l.image_status = 'pending' AND l.status <> 'removed'`,
        hidden: `l.status = 'hidden'`,
        reports: `l.status <> 'removed' AND l.id IN (SELECT look_id FROM look_reports WHERE status = 'open')`,
      }[queue];
      const looks = await c.env.DB.prepare(
        `SELECT ${LOOK_COLUMNS} FROM looks l JOIN users u ON u.id = l.owner_id
         WHERE ${where} AND l.visibility <> 'private' AND u.banned_at IS NULL
         ORDER BY l.updated_at LIMIT 100`,
      ).all<Row>();
      const reports = await c.env.DB.prepare(
        `SELECT r.*, COALESCE(u.display_name, u.discord_username) AS reporter
         FROM look_reports r JOIN users u ON u.id = r.reporter_id
         WHERE r.status = 'open' AND r.look_id IN (SELECT value FROM json_each(?1))
         ORDER BY r.created_at LIMIT 500`,
      )
        .bind(JSON.stringify(looks.results.map((r) => r.id)))
        .all<Row>();
      return c.json(
        {
          looks: looks.results.map((r) => ({
            id: r.id as string,
            code: r.code as string,
            name: r.name as string,
            description: (r.description as string) ?? null,
            owner: { id: r.owner_id as string, name: r.owner_name as string },
            visibility: r.visibility as LookSummary["visibility"],
            status: r.status as LookSummary["status"],
            image_status: r.image_status as LookSummary["image_status"],
            image_url: imageUrl(r.id as string, "full", r.image_rev),
            thumb_url: imageUrl(r.id as string, "thumb", r.thumb_rev),
            image_rev: (r.image_rev as string) ?? null,
            thumb_rev: (r.thumb_rev as string) ?? null,
            reports: reports.results
              .filter((p) => p.look_id === r.id)
              .map((p) => ({
                id: p.id as string,
                reporter: p.reporter as string,
                reason: p.reason as (typeof REPORT_REASONS)[number],
                detail: (p.detail as string) ?? null,
                created_at: p.created_at as string,
              })),
            updated_at: r.updated_at as string,
          })),
        },
        200,
      );
    },
  );

  app.openapi(
    createRoute({
      method: "post",
      path: "/moderation/looks/{id}",
      tags: ["moderation"],
      summary: "Decide on a look (moderators)",
      description:
        "`approve_image` and `reject_image` need the `image_rev` and `thumb_rev` that were reviewed, so a " +
        "picture swapped meanwhile is not approved unseen. `hide` and `remove` uphold its open reports; " +
        "`restore` and `dismiss_reports` dismiss them. Every decision lands in the audit log.",
      request: {
        params: IdParam,
        body: { content: { "application/json": { schema: LookDecisionSchema } }, required: true },
      },
      responses: {
        200: Ok("Decided."),
        401: Err("Not signed in."),
        403: Err("Moderators only."),
        404: Err("No such look, or not in a state the action applies to."),
        409: Err("The picture was replaced since; review it again."),
      },
    }),
    async (c) => {
      const auth = await requireModerator(c);
      const { id } = c.req.valid("param");
      const { action, image_rev, thumb_rev } = c.req.valid("json");
      const db = c.env.DB;
      const row = await db
        .prepare(`SELECT * FROM looks WHERE id = ?1 AND status <> 'removed' AND visibility <> 'private'`)
        .bind(id)
        .first<Row>();
      if (!row) return c.json({ error: "not_found" }, 404);

      const settle = (status: "upheld" | "dismissed") =>
        db
          .prepare(
            `UPDATE look_reports SET status = ?2, decided_by = ?3, decided_at = datetime('now')
             WHERE look_id = ?1 AND status = 'open'`,
          )
          .bind(id, status, auth.user.id);

      let changed = 0;
      switch (action) {
        case "approve_image":
        case "reject_image": {
          if (row.image_status !== "pending") return c.json({ error: "not_found" }, 404);
          const res = await db
            .prepare(
              `UPDATE looks SET image_status = ?2, reviewed_by = ?3, reviewed_at = datetime('now')
               WHERE id = ?1 AND image_status = 'pending' AND image_rev IS ?4 AND thumb_rev IS ?5`,
            )
            .bind(
              id,
              action === "approve_image" ? "approved" : "rejected",
              auth.user.id,
              image_rev ?? null,
              thumb_rev ?? null,
            )
            .run();
          changed = res.meta.changes;
          if (!changed) {
            return c.json({ error: "changed", message: "The picture was replaced. Reload and look again." }, 409);
          }
          break;
        }
        case "hide":
        case "restore": {
          const [from, to] = action === "hide" ? ["published", "hidden"] : ["hidden", "published"];
          if (row.status !== from) return c.json({ error: "not_found" }, 404);
          const [res] = await db.batch([
            db
              .prepare(`UPDATE looks SET status = ?2, updated_at = datetime('now') WHERE id = ?1 AND status = ?3`)
              .bind(id, to, from),
            ...termStatements(db, id, lookTerms(row.name as string, JSON.parse(row.look_json as string))),
            settle(action === "hide" ? "upheld" : "dismissed"),
          ]);
          changed = res.meta.changes;
          break;
        }
        case "remove": {
          // The row stays for the audit trail; its picture does not.
          const [stored, res] = await db.batch([
            storedImages(db, id),
            db
              .prepare(
                `UPDATE looks SET status = 'removed', updated_at = datetime('now'), ${NO_IMAGE}
                 WHERE id = ?1 AND status <> 'removed'`,
              )
              .bind(id),
            db.prepare(`DELETE FROM look_terms WHERE look_id = ?1`).bind(id),
            settle("upheld"),
          ]);
          changed = res.meta.changes;
          dropImages(c, imageKeys(id, (stored.results[0] as Row | undefined) ?? {}));
          break;
        }
        case "dismiss_reports":
          changed = (await settle("dismissed").run()).meta.changes;
      }
      if (!changed) return c.json({ error: "not_found" }, 404);
      await audit(c, auth.user.id, `look_${action}`, "look", id);
      return c.json({ ok: true }, 200);
    },
  );
}
