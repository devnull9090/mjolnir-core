/**
 * Who is looking at a server-rendered page, from the session cookie; null
 * when signed out. Only for a page whose content depends on it (a private
 * look, a picture under review): everything else asks from the browser.
 */
import { cookies } from "next/headers";
import { getCloudflareContext } from "@opennextjs/cloudflare";

import { SESSION_COOKIE } from "./api/auth";
import type { HubBindings, SessionUser } from "./api/bindings";
import { verifySession } from "./api/jwt";

export async function pageViewer(): Promise<Pick<SessionUser, "id" | "role"> | null> {
  const token = (await cookies()).get(SESSION_COOKIE)?.value;
  if (!token) return null;
  const { env } = getCloudflareContext();
  const bindings = env as unknown as { DB: HubBindings["DB"]; JWT_SECRET?: string };
  const secret = process.env.JWT_SECRET ?? bindings.JWT_SECRET;
  const claims = secret ? await verifySession(token, secret) : null;
  if (!claims) return null;
  return bindings.DB.prepare(`SELECT id, role FROM users WHERE id = ?1 AND banned_at IS NULL`)
    .bind(claims.sub)
    .first<Pick<SessionUser, "id" | "role">>();
}
