/**
 * Developer logs from the launcher (docs/log_reports.md, migrations/0029, #499).
 *
 * "Send developer logs" in the launcher's account menu zips the game's MJOLNIR
 * logs, files them here and uploads the zip, the same two steps as a crash
 * report (crashes.ts): `POST /log-reports` says what is coming, `PUT
 * /log-reports/{id}/bundle` brings it, checked against the announced hash.
 * Once a zip is stored the admins are mailed (notify.ts), once per report.
 *
 * Any signed-in key may send, with an hourly budget, like crash reports. The
 * zips sit in PRIVATE_BUCKET under logs/<id>/, which nothing serves directly;
 * admins download them here. Reports and their zips go after
 * `RETENTION_DAYS`, swept as new reports arrive.
 */
import type { OpenAPIHono } from "@hono/zod-openapi";
import { createRoute, z } from "@hono/zod-openapi";
import type { Context } from "hono";
import { HTTPException } from "hono/http-exception";

import type { ApiEnv } from "./bindings";
import { requireAdmin } from "./admin";
import { sha256Hex } from "./auth";
import { readUpload, requireSignedIn } from "./crashes";
import { notifyAdmins, oneLine } from "./notify";
import { ErrorSchema } from "./schemas";

type Ctx = Context<ApiEnv>;

/** Text logs zip to about a tenth; the launcher caps what it sends well below this. */
export const MAX_LOG_BUNDLE_BYTES = 64 * 1024 * 1024;
export const RETENTION_DAYS = 90;
/** Per key and hour. A player sends logs when asked, not in a loop. */
const REPORTS_PER_HOUR = 6;
const UPLOADS_PER_HOUR = 12;

const Err = (description: string) => ({
  description,
  content: { "application/json": { schema: ErrorSchema } },
});

/** Free text, cut rather than refused. */
const clipped = (max: number) =>
  z
    .string()
    .transform((s) => s.slice(0, max))
    .nullish();

const LogReportCreateSchema = z
  .object({
    note: clipped(2000).openapi({ description: "The player's own words: what happened, and roughly when." }),
    launcher_version: clipped(40),
    file_count: z.number().int().min(1).max(1000),
    raw_bytes: z.number().int().min(0).nullish().openapi({ description: "The files' bytes before zipping." }),
    utc_offset_minutes: z
      .number()
      .int()
      .min(-14 * 60)
      .max(14 * 60)
      .nullish()
      .openapi({ description: "The sender's offset from UTC, east positive: their logs are in local time." }),
    sent_local: clipped(80).openapi({ description: "The sender's clock when sending, as they read it." }),
    bundle_bytes: z.number().int().min(1).max(MAX_LOG_BUNDLE_BYTES),
    bundle_sha256: z.string().regex(/^[0-9a-f]{64}$/),
  })
  .openapi("LogReportCreate");

const UploadSchema = z
  .object({
    method: z.literal("PUT"),
    url: z.string().openapi({ description: "A path under /api/v1; send the key." }),
    max_bytes: z.number().int(),
  })
  .openapi("LogUpload");

const LogReportCreatedSchema = z
  .object({
    id: z.string(),
    bundle_upload: UploadSchema,
  })
  .openapi("LogReportCreated");

const StoredSchema = z.object({ sha256: z.string(), bytes: z.number().int() }).openapi("LogBundleStored");

const LogReportSchema = z
  .object({
    id: z.string(),
    user: z.object({ id: z.string(), name: z.string(), username: z.string() }),
    note: z.string().nullable(),
    launcher_version: z.string().nullable(),
    file_count: z.number().int(),
    raw_bytes: z.number().int().nullable(),
    utc_offset_minutes: z.number().int().nullable(),
    sent_local: z.string().nullable(),
    bundle_bytes: z.number().int().nullable(),
    has_bundle: z.boolean(),
    created_at: z.string(),
  })
  .openapi("LogReport");

/** Deletes up to a batch of expired reports and their zips. Off the request path. */
async function sweep(c: Ctx) {
  const old = await c.env.DB.prepare(
    `SELECT id, bundle_key FROM log_reports WHERE created_at < datetime('now', ?1) LIMIT 50`,
  )
    .bind(`-${RETENTION_DAYS} days`)
    .all<{ id: string; bundle_key: string | null }>();
  if (!old.results.length) return;
  const keys = old.results.map((r) => r.bundle_key).filter((k): k is string => !!k);
  if (keys.length) await c.env.PRIVATE_BUCKET.delete(keys);
  const ids = old.results.map((r) => r.id);
  await c.env.DB.prepare(`DELETE FROM log_reports WHERE id IN (${ids.map((_, i) => `?${i + 1}`).join(", ")})`)
    .bind(...ids)
    .run();
}

function mib(bytes: number | null): string {
  return bytes === null ? "?" : `${(bytes / (1024 * 1024)).toFixed(1)} MB`;
}

/** `-300` → `UTC-05:00`. */
export function utcLabel(offset: number | null): string {
  if (offset === null) return "zone unknown";
  const sign = offset < 0 ? "-" : "+";
  const abs = Math.abs(offset);
  return `UTC${sign}${String(Math.floor(abs / 60)).padStart(2, "0")}:${String(abs % 60).padStart(2, "0")}`;
}

interface NoticeRow {
  note: string | null;
  launcher_version: string | null;
  file_count: number;
  raw_bytes: number | null;
  utc_offset_minutes: number | null;
  sent_local: string | null;
  bundle_bytes: number;
  display_name: string | null;
  discord_username: string;
}

/** The admins' mail for one stored report: who, how much, their clock and note, where to get it. */
export function logNotice(row: NoticeRow, siteUrl: string) {
  const name = oneLine(row.display_name || row.discord_username, 60);
  const note = (row.note ?? "").trim();
  return {
    subject: `Developer logs from ${name}`,
    text: [
      `${name} (@${oneLine(row.discord_username, 60)}) sent developer logs from the launcher.`,
      "",
      `Files: ${row.file_count} (${mib(row.raw_bytes)} as sent, ${mib(row.bundle_bytes)} zipped)`,
      `Launcher: ${row.launcher_version ?? "unknown"}`,
      `Their clock when sending: ${row.sent_local ? oneLine(row.sent_local, 80) : "unknown"} (${utcLabel(row.utc_offset_minutes)})`,
      "",
      "Their note:",
      note || "(none)",
      "",
      `Download: ${siteUrl.replace(/\/+$/, "")}/moderation#logs`,
      "",
      "Kept for 90 days. Admins only: the logs carry the player's IDs and the names of players they played with.",
    ].join("\n"),
  };
}

/** Mails the admins about report `id` unless done already. Never throws. */
async function notifyOnce(c: Ctx, id: string) {
  try {
    const row = await c.env.DB.prepare(
      `SELECT r.note, r.launcher_version, r.file_count, r.raw_bytes, r.utc_offset_minutes, r.sent_local,
              r.bundle_bytes, r.notified_at, u.display_name, u.discord_username
       FROM log_reports r JOIN users u ON u.id = r.user_id WHERE r.id = ?1`,
    )
      .bind(id)
      .first<NoticeRow & { notified_at: string | null }>();
    if (!row || row.notified_at) return;
    if (await notifyAdmins(c.env, logNotice(row, c.env.SITE_URL))) {
      await c.env.DB.prepare(`UPDATE log_reports SET notified_at = datetime('now') WHERE id = ?1`).bind(id).run();
    }
  } catch (e) {
    console.error("log report notice:", e);
  }
}

function reportFromRow(r: Record<string, unknown>) {
  const username = (r.discord_username as string) || "unknown";
  return {
    id: r.id as string,
    user: {
      id: r.user_id as string,
      name: (r.display_name as string | null) || username,
      username,
    },
    note: (r.note as string | null) ?? null,
    launcher_version: (r.launcher_version as string | null) ?? null,
    file_count: r.file_count as number,
    raw_bytes: (r.raw_bytes as number | null) ?? null,
    utc_offset_minutes: (r.utc_offset_minutes as number | null) ?? null,
    sent_local: (r.sent_local as string | null) ?? null,
    bundle_bytes: r.bundle_key ? ((r.bundle_bytes as number | null) ?? null) : null,
    has_bundle: !!r.bundle_key,
    created_at: r.created_at as string,
  };
}

export function registerLogRoutes(app: OpenAPIHono<ApiEnv>) {
  // ── Sending logs ────────────────────────────────────────────────────

  app.openapi(
    createRoute({
      method: "post",
      path: "/log-reports",
      tags: ["logs"],
      summary: "Announce a zip of developer logs",
      description:
        "The launcher's \"Send developer logs\": what it is about to upload. Upload the zip where " +
        "`bundle_upload` says. Any signed-in key.",
      request: {
        body: { content: { "application/json": { schema: LogReportCreateSchema } } },
      },
      responses: {
        201: { description: "Announced.", content: { "application/json": { schema: LogReportCreatedSchema } } },
        400: Err("Invalid report."),
        401: Err("Not signed in."),
        429: Err("Slow down."),
      },
    }),
    async (c) => {
      const auth = await requireSignedIn(c, "log_report", REPORTS_PER_HOUR);
      const b = c.req.valid("json");
      c.executionCtx.waitUntil(sweep(c).catch(() => {}));
      const id = crypto.randomUUID();
      await c.env.DB.prepare(
        `INSERT INTO log_reports (id, user_id, note, launcher_version, file_count, raw_bytes,
           utc_offset_minutes, sent_local, bundle_sha256, bundle_bytes)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)`,
      )
        .bind(
          id,
          auth.user.id,
          b.note?.trim() || null,
          b.launcher_version ?? null,
          b.file_count,
          b.raw_bytes ?? null,
          b.utc_offset_minutes ?? null,
          b.sent_local ?? null,
          b.bundle_sha256,
          b.bundle_bytes,
        )
        .run();
      return c.json(
        { id, bundle_upload: { method: "PUT" as const, url: `/log-reports/${id}/bundle`, max_bytes: MAX_LOG_BUNDLE_BYTES } },
        201,
      );
    },
  );

  app.openapi(
    createRoute({
      method: "put",
      path: "/log-reports/{id}/bundle",
      tags: ["logs"],
      summary: "Upload a developer-log zip",
      description:
        `The zip \`POST /log-reports\` announced: its SHA-256 must match \`bundle_sha256\`. At most ` +
        `${MAX_LOG_BUNDLE_BYTES / (1024 * 1024)} MiB. Sending it again answers 200 without storing it twice.`,
      request: {
        params: z.object({ id: z.string() }),
        body: {
          content: { "application/zip": { schema: z.any().openapi({ type: "string", format: "binary" }) } },
        },
      },
      responses: {
        200: { description: "Stored.", content: { "application/json": { schema: StoredSchema } } },
        400: Err("Not a zip, or not the one announced."),
        401: Err("Not signed in."),
        404: Err("No such report of yours."),
        413: Err("Too large."),
        429: Err("Slow down."),
      },
    }),
    async (c) => {
      const auth = await requireSignedIn(c, "log_upload", UPLOADS_PER_HOUR);
      const { id } = c.req.valid("param");
      const report = await c.env.DB.prepare(
        `SELECT user_id, bundle_sha256, bundle_bytes, bundle_key FROM log_reports WHERE id = ?1`,
      )
        .bind(id)
        .first<{ user_id: string; bundle_sha256: string; bundle_bytes: number; bundle_key: string | null }>();
      // Someone else's report reads as missing, not forbidden: ids are not for probing.
      if (!report || report.user_id !== auth.user.id) {
        throw new HTTPException(404, { res: c.json({ error: "not_found" }, 404) });
      }
      if (report.bundle_key) return c.json({ sha256: report.bundle_sha256, bytes: report.bundle_bytes }, 200);
      const bytes = await readUpload(c, MAX_LOG_BUNDLE_BYTES);
      const sha256 = await sha256Hex(bytes);
      if (sha256 !== report.bundle_sha256) {
        return c.json({ error: "hash_mismatch", message: "This is not the zip the report announced." }, 400);
      }
      const key = `logs/${id}/bundle.zip`;
      await c.env.PRIVATE_BUCKET.put(key, bytes as unknown as ArrayBuffer, {
        httpMetadata: { contentType: "application/zip" },
      });
      await c.env.DB.prepare(`UPDATE log_reports SET bundle_key = ?2, bundle_bytes = ?3 WHERE id = ?1`)
        .bind(id, key, bytes.length)
        .run();
      c.executionCtx.waitUntil(notifyOnce(c, id));
      return c.json({ sha256, bytes: bytes.length }, 200);
    },
  );

  // ── Reading them (admins) ───────────────────────────────────────────

  app.openapi(
    createRoute({
      method: "get",
      path: "/admin/log-reports",
      tags: ["admin"],
      summary: "Developer logs players sent (admin)",
      description: "Newest first. `before` (a `created_at`) pages back.",
      request: {
        query: z.object({
          before: z.string().max(40).optional(),
          limit: z.coerce.number().int().min(1).max(200).default(100),
        }),
      },
      responses: {
        200: {
          description: "Reports.",
          content: { "application/json": { schema: z.object({ reports: z.array(LogReportSchema) }) } },
        },
        401: Err("Not signed in."),
        403: Err("Admins only."),
      },
    }),
    async (c) => {
      await requireAdmin(c);
      const { before, limit } = c.req.valid("query");
      const rows = await c.env.DB.prepare(
        `SELECT r.*, u.display_name, u.discord_username
         FROM log_reports r JOIN users u ON u.id = r.user_id
         ${before ? "WHERE r.created_at < ?2" : ""}
         ORDER BY r.created_at DESC, r.id DESC LIMIT ?1`,
      )
        .bind(...(before ? [limit, before] : [limit]))
        .all<Record<string, unknown>>();
      return c.json({ reports: rows.results.map(reportFromRow) }, 200);
    },
  );

  app.openapi(
    createRoute({
      method: "get",
      path: "/admin/log-reports/{id}/bundle",
      tags: ["admin"],
      summary: "Download a developer-log zip (admin)",
      request: { params: z.object({ id: z.string() }) },
      responses: {
        200: { description: "The zip." },
        401: Err("Not signed in."),
        403: Err("Admins only."),
        404: Err("No such file."),
      },
    }),
    async (c) => {
      await requireAdmin(c);
      const { id } = c.req.valid("param");
      const row = await c.env.DB.prepare(
        `SELECT r.bundle_key, r.created_at, u.discord_username
         FROM log_reports r JOIN users u ON u.id = r.user_id WHERE r.id = ?1`,
      )
        .bind(id)
        .first<{ bundle_key: string | null; created_at: string; discord_username: string }>();
      if (!row?.bundle_key) return c.json({ error: "not_found" }, 404);
      const obj = await c.env.PRIVATE_BUCKET.get(row.bundle_key);
      if (!obj) return c.json({ error: "not_found" }, 404);
      const who = row.discord_username.replace(/[^A-Za-z0-9_.-]+/g, "_").slice(0, 40) || "player";
      const day = row.created_at.slice(0, 10);
      return c.body(obj.body as unknown as ReadableStream, 200, {
        "Content-Type": "application/zip",
        "Content-Disposition": `attachment; filename="logs-${who}-${day}-${id.slice(0, 8)}.zip"`,
        "Cache-Control": "private, no-store",
      });
    },
  );
}
