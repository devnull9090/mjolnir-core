/**
 * Public user profiles: who an account is, and what it has done here.
 *
 * Open like every other read on this API. What that means for privacy is
 * decided by what the payload carries, not by a guard: the profile reports
 * counts, never a history. "Downloaded 14 mods" is public; *which* fourteen
 * is not exposed by any route, because the account being browsed never asked
 * to publish its library.
 *
 * Discord snowflakes stay out of it too — those live behind /admin/users,
 * which is admin-only for exactly that reason.
 *
 * The payload is assembled in queries.ts, which the profile page reads
 * directly, so the page and this route cannot come to disagree.
 *
 * The bio and links are the one part people write themselves. They go public
 * at once, like a comment; kit/profile.ts holds the rules, reports reach the
 * ordinary queue (subject `user`), and a moderator can empty them.
 */
import type { OpenAPIHono } from "@hono/zod-openapi";
import { createRoute, z } from "@hono/zod-openapi";

import { BIO_MAX, LINK_INPUT_MAX, PLATFORM_IDS, PLATFORMS, cleanBio, parseHandle } from "../../kit/profile";
import { privateText } from "../asset-privacy";
import { requireModerator } from "./account";
import { requireScoped } from "./auth";
import type { ApiEnv } from "./bindings";
import { audit } from "./moderation";
import { getUserProfile, profileAbout, type ProfileAboutRow } from "./queries";
import { ErrorSchema, ProfileAboutSchema, UserProfileSchema } from "./schemas";

const Err = (description: string) => ({
  description,
  content: { "application/json": { schema: ErrorSchema } },
});

const LinkInput = z.string().max(LINK_INPUT_MAX).nullable().optional();

const ProfilePatchSchema = z
  .strictObject({
    // Measured again once tidied; this only bounds the work.
    bio: z.string().max(BIO_MAX * 4).nullable().optional().openapi({
      description: `Plain text, up to ${BIO_MAX} characters. Null or empty removes it.`,
    }),
    links: z
      .strictObject(
        Object.fromEntries(PLATFORM_IDS.map((id) => [id, LinkInput])) as Record<
          (typeof PLATFORM_IDS)[number],
          typeof LinkInput
        >,
      )
      .optional()
      .openapi({
        description:
          "Platform to handle, @handle or profile address. Null or empty removes one; " +
          "a platform left out stays as it is.",
        example: { youtube: "@mjolnir", x: null },
      }),
  })
  .openapi("ProfilePatch");


export function registerProfileRoutes(app: OpenAPIHono<ApiEnv>) {
  app.openapi(
    createRoute({
      method: "get",
      path: "/users/{id}",
      tags: ["users"],
      summary: "A public profile",
      description:
        "An account's identity, its activity totals, and the mods it has " +
        "published. Counts only — no download or viewing history is exposed. " +
        "A banned account answers 404 like a missing one.",
      request: { params: z.object({ id: z.string() }) },
      responses: {
        200: {
          description: "The profile.",
          content: { "application/json": { schema: UserProfileSchema } },
        },
        404: {
          description: "No such account.",
          content: { "application/json": { schema: ErrorSchema } },
        },
      },
    }),
    async (c) => {
      const { id } = c.req.valid("param");
      const profile = await getUserProfile(c.env.DB, id);
      if (!profile) return c.json({ error: "not_found" }, 404);
      return c.json(profile, 200);
    },
  );

  app.openapi(
    createRoute({
      method: "patch",
      path: "/account/profile",
      tags: ["account"],
      summary: "Edit your own bio and links",
      description:
        "Changes what the caller's public profile says about them. Links are stored as " +
        "handles, so one can only lead to its own platform. Needs `profile:write`.",
      request: { body: { required: true, content: { "application/json": { schema: ProfilePatchSchema } } } },
      responses: {
        200: {
          description: "Both, as saved.",
          content: { "application/json": { schema: ProfileAboutSchema } },
        },
        400: Err("A handle that does not fit its platform, or a bio too long or with private details in it."),
        401: Err("Not signed in."),
        403: Err("Missing profile:write scope."),
        429: Err("Slow down."),
      },
    }),
    async (c) => {
      const { user } = await requireScoped(c, "profile:write", "profile", 60);
      const patch = c.req.valid("json");

      const bio = cleanBio(patch.bio ?? "") || null;
      if (bio && bio.length > BIO_MAX) {
        return c.json({ error: "bio_too_long", message: `A bio can be up to ${BIO_MAX} characters.` }, 400);
      }
      // Not the `account` rule: it looks for a machine's details in game
      // files, and "username: ..." is an ordinary thing to write here.
      if (bio && privateText(bio, false, "account")) {
        return c.json(
          { error: "private_metadata", message: "Remove email addresses and local file paths from your bio." },
          400,
        );
      }

      const links: Record<string, string | null> = {};
      for (const id of PLATFORM_IDS) {
        const input = patch.links?.[id];
        if (input === undefined) continue;
        const parsed = parseHandle(id, input ?? "");
        if ("error" in parsed) {
          return c.json({ error: "bad_link", message: `${PLATFORMS[id].label}: ${parsed.error}` }, 400);
        }
        links[id] = parsed.handle;
      }

      // json_patch is a merge patch: a null drops its key. In one statement,
      // so two edits at once cannot undo each other.
      const row = await c.env.DB.prepare(
        `UPDATE users SET
           bio = CASE WHEN ?2 = 1 THEN ?3 ELSE bio END,
           links = NULLIF(json_patch(COALESCE(links, '{}'), ?4), '{}'),
           updated_at = datetime('now')
         WHERE id = ?1
         RETURNING bio, links`,
      )
        .bind(user.id, patch.bio === undefined ? 0 : 1, bio, JSON.stringify(links))
        .first<ProfileAboutRow>();
      return c.json(profileAbout(row ?? { bio: null, links: null }), 200);
    },
  );

  app.openapi(
    createRoute({
      method: "delete",
      path: "/moderation/users/{id}/profile",
      tags: ["moderation"],
      summary: "Empty someone's bio and links (moderators)",
      description: "What it said is kept in the audit log. Emptying an empty profile changes nothing.",
      request: { params: z.object({ id: z.string() }) },
      responses: {
        200: { description: "Emptied.", content: { "application/json": { schema: z.object({ ok: z.boolean() }) } } },
        401: Err("Not signed in."),
        403: Err("Moderators only."),
        404: Err("No such account."),
      },
    }),
    async (c) => {
      const auth = await requireModerator(c);
      const { id } = c.req.valid("param");
      const before = await c.env.DB.prepare(`SELECT bio, links FROM users WHERE id = ?1`)
        .bind(id)
        .first<ProfileAboutRow>();
      if (!before) return c.json({ error: "not_found" }, 404);
      // Several people can report one profile, and each report offers this.
      if (before.bio === null && before.links === null) return c.json({ ok: true }, 200);
      await c.env.DB.prepare(
        `UPDATE users SET bio = NULL, links = NULL, updated_at = datetime('now') WHERE id = ?1`,
      )
        .bind(id)
        .run();
      await audit(c, auth.user.id, "profile_clear", "user", id, JSON.stringify(before));
      return c.json({ ok: true }, 200);
    },
  );
}
