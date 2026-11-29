/**
 * Mail to the hub's admins, through the Worker's `send_email` binding
 * (`EMAIL`, Cloudflare Email Service; wrangler.jsonc).
 *
 * Who gets it is the `ADMIN_NOTIFY_EMAILS` secret, comma separated, set by
 * deploy-hub.yml from the repository secret of the same name: the addresses
 * are private and never in the repository. Without the binding (local `next
 * dev` connects `remote` bindings only with MJ_REMOTE_BINDINGS=1) or without
 * recipients, nothing is sent and the caller carries on: a notice is a
 * convenience, the admin pages are the record.
 *
 * Plain text only. Anything a player wrote goes in as text, so it cannot
 * become markup in a mail client.
 */
import type { HubBindings } from "./bindings";

/** The sender, on the hub's own domain. Overridden by `NOTIFY_FROM`. */
export const DEFAULT_FROM = "hub@mjolnircore.com";

export interface AdminNotice {
  subject: string;
  text: string;
}

export function recipients(env: Pick<HubBindings, "ADMIN_NOTIFY_EMAILS">): string[] {
  return (env.ADMIN_NOTIFY_EMAILS ?? "")
    .split(/[,;\s]+/)
    .map((s) => s.trim())
    .filter((s) => /^[^@\s]+@[^@\s]+\.[^@\s]+$/.test(s));
}

/** Header-safe: one line, no control characters, not too long. */
export function oneLine(s: string, max = 160): string {
  const flat = s.replace(/[\u0000-\u001f\u007f]+/g, " ").replace(/\s+/g, " ").trim();
  return flat.length > max ? `${flat.slice(0, max - 1)}…` : flat;
}

/**
 * Mails `notice` to every admin recipient. Returns whether a mail went out;
 * never throws (a failure is logged), so callers need no guard of their own.
 */
export async function notifyAdmins(
  env: Pick<HubBindings, "EMAIL" | "ADMIN_NOTIFY_EMAILS" | "NOTIFY_FROM">,
  notice: AdminNotice,
): Promise<boolean> {
  const to = recipients(env);
  if (!env.EMAIL || to.length === 0) return false;
  try {
    await env.EMAIL.send({
      from: { name: "MJOLNIR Hub", email: env.NOTIFY_FROM || DEFAULT_FROM },
      to,
      subject: oneLine(notice.subject),
      text: notice.text,
    });
    return true;
  } catch (e) {
    console.error("admin notice not sent:", e);
    return false;
  }
}
