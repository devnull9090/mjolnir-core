import type { Ai, D1Database, Fetcher, R2Bucket, SendEmail, Vectorize } from "@cloudflare/workers-types";

/**
 * Worker bindings and secrets the API runs against, matching wrangler.jsonc
 * and the secrets deploy-hub.yml uploads.
 *
 * Secrets are optional at the type level because local `next dev` reads them
 * from `.dev.vars` and a missing one should fail with a clear 500 at the
 * call site, not a type error masked by a non-null assertion.
 */
export interface HubBindings {
  DB: D1Database;
  MODS_BUCKET: R2Bucket;
  /** Private, no public domains. The download Worker has no binding for reports. */
  PRIVATE_BUCKET: R2Bucket;
  /** New content, addressable only after the database grants publication. */
  UPLOADS_BUCKET: R2Bucket;
  RELEASES_BUCKET: R2Bucket;
  SITE_URL: string;
  /** The site's static files. Absent under `next dev`, which serves them itself. */
  ASSETS?: Fetcher;
  /** Workers AI and the docs' Vectorize index: semantic docs search
   *  (docs-search.ts). Optional, because the search answers without them. */
  AI?: Ai;
  DOCS_INDEX?: Vectorize;
  DISCORD_CLIENT_ID?: string;
  DISCORD_CLIENT_SECRET?: string;
  DISCORD_PUBLIC_KEY?: string;
  JWT_SECRET?: string;
  /** When "1"/"true", the `unsigned` finding becomes an error — the rollout
   *  switch for requiring author signatures on new uploads. */
  REQUIRE_SIGNED_UPLOADS?: string;
  /** Approved archive downloads redirect through this Worker. */
  MODS_PUBLIC_URL?: string;
  /** Discord snowflake of the account the OAuth callback seats as admin. */
  HUB_ADMIN_ACCOUNT?: string;
  /** Local development setting. */
  SUPER_ADMIN_DISCORD_ID?: string;
  /** Cloudflare Email Service: mail to the admins (notify.ts). Optional,
   *  because local dev connects it only with MJ_REMOTE_BINDINGS=1. */
  EMAIL?: SendEmail;
  /** Secret: who the admin notices go to, comma separated. Never in the repo. */
  ADMIN_NOTIFY_EMAILS?: string;
  /** The notices' sender, on the hub's domain (notify.ts DEFAULT_FROM when unset). */
  NOTIFY_FROM?: string;
}

/** Hono type parameter: bindings plus per-request variables. */
export type ApiEnv = {
  Bindings: HubBindings;
  Variables: {
    /** Set by the auth middleware when a valid session cookie is present. */
    user?: SessionUser;
  };
};

/** The user as carried in a session, loaded fresh from D1 per request. */
export interface SessionUser {
  id: string;
  discord_id: string;
  discord_username: string;
  discord_avatar: string | null;
  display_name: string | null;
  role: "user" | "moderator" | "admin";
  trust_level: number;
  created_at: string;
}
