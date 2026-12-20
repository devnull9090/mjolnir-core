/**
 * A private room has no PlayFab listing, join URL, or match record. The
 * helper holds the code. D1 only sees its digest and fifteen opaque, sealed
 * seats, each accepted by one particular relay until its first start.
 */
import { createRoute, z, type OpenAPIHono } from "@hono/zod-openapi";
import { bodyLimit } from "hono/body-limit";

import { requireScoped, sha256Hex } from "./auth";
import type { ApiEnv } from "./bindings";
import { banActiveFor, refuseBanned } from "./players";
import { ErrorSchema } from "./schemas";

const hash = z.string().regex(/^[0-9A-F]{64}$/);
const ticket = z.string().regex(/^[A-Za-z0-9_-]{128,2048}$/);
const room = z.object({ digest: hash, build: hash }).strict();
const create = room.extend({
  tickets: z.array(ticket).length(15).refine((a) => new Set(a).size === a.length),
});
const closed = z.object({ digest: hash }).strict();
const seat = z.object({ seat: z.number().int().min(1).max(15), ticket });
const seconds = 15 * 60;
const content = <T extends z.ZodType>(schema: T) => ({ "application/json": { schema } });
const unavailable = { description: "Room unavailable", content: content(ErrorSchema) };
const denied = {
  400: { description: "Invalid request", content: content(ErrorSchema) },
  401: { description: "Sign in with the launcher", content: content(ErrorSchema) },
  403: { description: "Scope missing or matchmaking restricted", content: content(ErrorSchema) },
  413: { description: "Request too large", content: content(ErrorSchema) },
  429: { description: "Rate limited", content: content(ErrorSchema) },
};
const tags = ["private-rooms"];

export function registerPrivateRoomRoutes(app: OpenAPIHono<ApiEnv>) {
  app.use("/private-rooms/*", async (c, next) => {
    c.header("Cache-Control", "no-store");
    // Only the explicit device flow. No ambient browser cookie or public GET.
    if (!c.req.header("authorization")?.startsWith("Bearer mjc_")) {
      return c.json({ error: "launcher_required" }, 401);
    }
    await next();
  });
  app.use("/private-rooms/*", bodyLimit({
    maxSize: 32 * 1024,
    onError: (c) => c.json({ error: "too_large" }, 413),
  }));

  app.openapi(
    createRoute({
      method: "post", path: "/private-rooms/create", tags,
      summary: "Open an unlisted private Blood Gulch room for 15 minutes",
      request: { body: { required: true, content: content(create) } },
      responses: {
        201: { description: "Room opened", content: content(z.object({ seconds: z.number() })) },
        409: unavailable, ...denied,
      },
    }),
    async (c) => {
      const auth = await requireScoped(c, "lobbies:write", "party_create", 30);
      const banned = await refuseBanned(c, auth.user.id);
      if (banned) return banned;
      const { digest, build, tickets } = c.req.valid("json");
      const db = c.env.DB;
      // One active room per owner. Never reset a live room's claims by
      // resubmitting the same digest, or overwrite somebody else's room.
      const [, insert] = await db.batch([
        db.prepare(`DELETE FROM private_rooms WHERE expires <= unixepoch()`),
        db.prepare(
          `INSERT INTO private_rooms(digest, host_user_id, build, tickets, expires)
           SELECT ?1, ?2, ?3, ?4, unixepoch() + ?5
           WHERE NOT EXISTS (SELECT 1 FROM private_rooms WHERE digest = ?1)
           ON CONFLICT(host_user_id) DO UPDATE SET digest=excluded.digest,
             build=excluded.build, tickets=excluded.tickets, claims='[]', expires=excluded.expires`,
        ).bind(digest, auth.user.id, build, JSON.stringify(tickets), seconds),
      ]);
      if (!insert.meta.changes) return c.json({ error: "room_unavailable" }, 409);
      return c.json({ seconds }, 201);
    },
  );

  app.openapi(
    createRoute({
      method: "post", path: "/private-rooms/claim", tags,
      summary: "Reserve one guest seat for the signed-in account and matching build",
      request: { body: { required: true, content: content(room) } },
      responses: {
        200: { description: "One encrypted guest invitation", content: content(seat) },
        404: unavailable, ...denied,
      },
    }),
    async (c) => {
      const auth = await requireScoped(c, "lobbies:write", "party_claim", 120);
      const banned = await refuseBanned(c, auth.user.id);
      if (banned) return banned;
      const { digest, build } = c.req.valid("json");
      // The guarded UPDATE owns capacity, retries and assignment. Separate
      // SELECT and UPDATE requests can give the last seat to two accounts.
      const id = await sha256Hex(`party/${digest}/${auth.user.id}`);
      const result = await c.env.DB.prepare(
        `UPDATE private_rooms
            SET claims = CASE WHEN ?4 IN (SELECT value FROM json_each(claims)) THEN claims
                         ELSE json_insert(claims, '$[#]', ?4) END
          WHERE digest = ?1 AND build = ?2 AND host_user_id <> ?3 AND expires > unixepoch()
            AND NOT ${banActiveFor("host_user_id")}
            AND (json_array_length(claims) < 15 OR ?4 IN (SELECT value FROM json_each(claims)))
          RETURNING claims, tickets`,
      ).bind(digest, build, auth.user.id, id).first<{ claims: string; tickets: string }>();
      if (!result) return c.json({ error: "room_unavailable" }, 404);
      const index = (JSON.parse(result.claims) as string[]).indexOf(id);
      const value = (JSON.parse(result.tickets) as string[])[index];
      if (!value) return c.json({ error: "room_unavailable" }, 404);
      return c.json({ seat: index + 1, ticket: value }, 200);
    },
  );

  app.openapi(
    createRoute({
      method: "post", path: "/private-rooms/close", tags,
      summary: "Remove your private room's remaining invitations",
      request: { body: { required: true, content: content(closed) } },
      responses: {
        200: { description: "Invitations removed", content: content(z.object({ closed: z.boolean() })) },
        404: unavailable, ...denied,
      },
    }),
    async (c) => {
      const auth = await requireScoped(c, "lobbies:write", "party_close", 60);
      const result = await c.env.DB.prepare(
        `DELETE FROM private_rooms WHERE digest = ?1 AND host_user_id = ?2`,
      ).bind(c.req.valid("json").digest, auth.user.id).run();
      if (!result.meta.changes) return c.json({ error: "room_unavailable" }, 404);
      return c.json({ closed: true }, 200);
    },
  );
}
