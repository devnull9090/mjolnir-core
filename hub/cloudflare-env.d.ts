/**
 * Bindings from wrangler.jsonc plus deployed secrets, as seen by
 * getCloudflareContext(). Keep in step with src/lib/api/bindings.ts.
 */
import type { Ai, D1Database, Fetcher, R2Bucket, SendEmail, Vectorize } from "@cloudflare/workers-types";

declare global {
  interface CloudflareEnv {
    DB: D1Database;
    MODS_BUCKET: R2Bucket;
    PRIVATE_BUCKET: R2Bucket;
    UPLOADS_BUCKET: R2Bucket;
    RELEASES_BUCKET: R2Bucket;
    SITE_URL: string;
    ASSETS?: Fetcher;
    AI?: Ai;
    DOCS_INDEX?: Vectorize;
    DISCORD_CLIENT_ID?: string;
    DISCORD_CLIENT_SECRET?: string;
    DISCORD_PUBLIC_KEY?: string;
    HUB_ADMIN_ACCOUNT?: string;
    JWT_SECRET?: string;
    EMAIL?: SendEmail;
    ADMIN_NOTIFY_EMAILS?: string;
    NOTIFY_FROM?: string;
  }
}

export {};
