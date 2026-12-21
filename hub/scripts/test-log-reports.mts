/**
 * Developer logs from the launcher (migrations/0029, src/lib/api/logs.ts,
 * #499): POST /log-reports, PUT /log-reports/{id}/bundle, the admins' list
 * and download, and the mail to the admins once a zip is stored. Driven
 * through the real Hono app against every migration in an in-memory SQLite
 * (hub-harness.mts), with a stand-in R2 bucket and `EMAIL` binding.
 */
import assert from "node:assert/strict";
import { createHash } from "node:crypto";
import { test } from "node:test";

import { hub } from "./hub-harness.mjs";
import { logNotice, utcLabel } from "../src/lib/api/logs";
import { notifyAdmins, oneLine, recipients } from "../src/lib/api/notify";

const { sqlite, env, account, call, raw, settle } = hub();

const objects = new Map<string, Uint8Array>();
env.PRIVATE_BUCKET = {
  async put(key: string, bytes: ArrayBuffer | Uint8Array) {
    objects.set(key, new Uint8Array(bytes as ArrayBuffer));
  },
  async get(key: string) {
    const bytes = objects.get(key);
    return bytes ? { body: new Blob([bytes as Uint8Array<ArrayBuffer>]).stream() } : null;
  },
  async delete(keys: string | string[]) {
    for (const k of Array.isArray(keys) ? keys : [keys]) objects.delete(k);
  },
};

interface Sent {
  from: { name: string; email: string };
  to: string[];
  subject: string;
  text: string;
  html?: string;
}
const mail: Sent[] = [];
let mailFails = false;
const EMAIL = {
  async send(m: Sent) {
    if (mailFails) throw new Error("email service down");
    mail.push(m);
    return { messageId: `m${mail.length}` };
  },
};
env.EMAIL = EMAIL;
env.ADMIN_NOTIFY_EMAILS = "admin-one@example.com, admin-two@example.com";

const player = await account("player");
const other = await account("other");
const admin = await account("admin", "admin");

/** A zip as far as the hub looks: the local file header magic, then bytes. */
function zip(fill: number, size = 2048): Uint8Array {
  const b = new Uint8Array(size).fill(fill);
  b.set([0x50, 0x4b, 0x03, 0x04]);
  return b;
}
const sha = (b: Uint8Array) => createHash("sha256").update(b).digest("hex");

function announce(bytes: Uint8Array, over: Record<string, unknown> = {}) {
  return {
    note: "Everyone dropped at 5:54 PM in Hang 'Em High\n<b>not markup</b>",
    launcher_version: "0.26.0",
    file_count: 9,
    raw_bytes: 30_000_000,
    utc_offset_minutes: -360,
    sent_local: "2026-11-29 14:05:10",
    bundle_bytes: bytes.length,
    bundle_sha256: sha(bytes),
    ...over,
  };
}

const row = (id: string) => sqlite.prepare(`SELECT * FROM log_reports WHERE id = ?1`).all(id)[0];

test("sending needs a key and a sane announcement", async () => {
  const z = zip(1);
  assert.equal((await call("POST", "/log-reports", null, announce(z))).status, 401);
  assert.equal((await call("POST", "/log-reports", player, announce(z, { bundle_sha256: "nope" }))).status, 400);
  assert.equal((await call("POST", "/log-reports", player, announce(z, { file_count: 0 }))).status, 400);
  assert.equal((await call("POST", "/log-reports", player, announce(z, { utc_offset_minutes: 2000 }))).status, 400);
  assert.equal(
    (await call("POST", "/log-reports", player, announce(z, { bundle_bytes: 65 * 1024 * 1024 }))).status,
    400,
  );
});

test("a zip is announced, uploaded, stored and the admins mailed once", async () => {
  mail.length = 0;
  const z = zip(2);
  const r = await call("POST", "/log-reports", player, announce(z));
  assert.equal(r.status, 201, JSON.stringify(r.body));
  const id = r.body.id as string;
  const upload = r.body.bundle_upload as { method: string; url: string; max_bytes: number };
  assert.deepEqual(upload, { method: "PUT", url: `/log-reports/${id}/bundle`, max_bytes: 64 * 1024 * 1024 });

  // Not a zip, not the one announced, not this player's: all refused.
  assert.equal((await raw("PUT", upload.url, player, new Uint8Array(64), "application/zip")).status, 400);
  const wrong = await raw("PUT", upload.url, player, zip(3), "application/zip");
  assert.equal(wrong.status, 400);
  assert.equal(((await wrong.json()) as { error: string }).error, "hash_mismatch");
  assert.equal((await raw("PUT", upload.url, other, z, "application/zip")).status, 404);
  assert.equal((await raw("PUT", upload.url, null, z, "application/zip")).status, 401);
  await settle();
  assert.equal(mail.length, 0, "nothing stored, nothing mailed");

  const ok = await raw("PUT", upload.url, player, z, "application/zip");
  assert.equal(ok.status, 200);
  assert.deepEqual(await ok.json(), { sha256: sha(z), bytes: z.length });
  assert.deepEqual(objects.get(`logs/${id}/bundle.zip`), z);
  await settle();

  assert.equal(mail.length, 1);
  const m = mail[0];
  assert.deepEqual(m.to, ["admin-one@example.com", "admin-two@example.com"]);
  assert.deepEqual(m.from, { name: "MJOLNIR Hub", email: "hub@mjolnircore.com" });
  assert.equal(m.subject, "Developer logs from player display");
  assert.equal(m.html, undefined, "text only");
  assert.match(m.text, /player display \(@player_discord\) sent developer logs/);
  assert.match(m.text, /Files: 9 \(28\.6 MB as sent, 0\.0 MB zipped\)/);
  assert.match(m.text, /Their clock when sending: 2026-11-29 14:05:10 \(UTC-06:00\)/);
  assert.match(m.text, /Everyone dropped at 5:54 PM in Hang 'Em High\n<b>not markup<\/b>/);
  assert.match(m.text, /Download: http:\/\/localhost\/moderation#logs/);
  assert.ok(row(id).notified_at, "notified_at set");

  // Sent again (a retry after a lost answer): 200, stored once, mailed once.
  const again = await raw("PUT", upload.url, player, z, "application/zip");
  assert.equal(again.status, 200);
  await settle();
  assert.equal(mail.length, 1);
});

test("a mail that fails or cannot go never fails the upload", async () => {
  mail.length = 0;
  mailFails = true;
  const z = zip(4);
  let r = await call("POST", "/log-reports", player, announce(z, { note: null }));
  let ok = await raw("PUT", `/log-reports/${r.body.id}/bundle`, player, z, "application/zip");
  assert.equal(ok.status, 200);
  await settle();
  assert.equal(row(r.body.id as string).notified_at, null, "left unmarked, so it is not claimed as mailed");
  mailFails = false;

  delete env.EMAIL;
  const z2 = zip(5);
  r = await call("POST", "/log-reports", player, announce(z2));
  ok = await raw("PUT", `/log-reports/${r.body.id}/bundle`, player, z2, "application/zip");
  assert.equal(ok.status, 200);
  await settle();
  assert.equal(mail.length, 0);
  env.EMAIL = EMAIL;
});

test("admins list and download; nobody else does", async () => {
  assert.equal((await call("GET", "/admin/log-reports", player)).status, 403);
  assert.equal((await call("GET", "/admin/log-reports", null)).status, 401);
  const list = await call("GET", "/admin/log-reports", admin);
  assert.equal(list.status, 200);
  const reports = list.body.reports as Record<string, unknown>[];
  assert.ok(reports.length >= 3);
  const first = reports.find((r) => r.has_bundle && r.note)!;
  assert.deepEqual(first.user, { id: "player", name: "player display", username: "player_discord" });
  assert.equal(first.utc_offset_minutes, -360);
  assert.equal(first.file_count, 9);
  assert.equal(first.launcher_version, "0.26.0");

  const id = first.id as string;
  assert.equal((await raw("GET", `/admin/log-reports/${id}/bundle`, player)).status, 403);
  const dl = await raw("GET", `/admin/log-reports/${id}/bundle`, admin);
  assert.equal(dl.status, 200);
  assert.match(dl.headers.get("content-disposition") ?? "", /^attachment; filename="logs-player_discord-\d{4}-\d{2}-\d{2}-[0-9a-f]{8}\.zip"$/);
  assert.deepEqual(new Uint8Array(await dl.arrayBuffer()), objects.get(`logs/${id}/bundle.zip`));

  // Announced but never uploaded: listed, with nothing to download.
  const z = zip(6);
  const r = await call("POST", "/log-reports", other, announce(z));
  const pending = ((await call("GET", "/admin/log-reports", admin)).body.reports as Record<string, unknown>[]).find(
    (x) => x.id === r.body.id,
  )!;
  assert.equal(pending.has_bundle, false);
  assert.equal(pending.bundle_bytes, null);
  assert.equal((await raw("GET", `/admin/log-reports/${r.body.id}/bundle`, admin)).status, 404);
});

test("old reports and their zips are swept when new ones arrive", async () => {
  const z = zip(7);
  const r = await call("POST", "/log-reports", other, announce(z));
  await raw("PUT", `/log-reports/${r.body.id}/bundle`, other, z, "application/zip");
  await settle();
  sqlite.prepare(`UPDATE log_reports SET created_at = datetime('now', '-91 days') WHERE id = ?1`).run(r.body.id);
  await call("POST", "/log-reports", other, announce(zip(8)));
  await settle();
  assert.equal(row(r.body.id as string), undefined);
  assert.equal(objects.has(`logs/${r.body.id}/bundle.zip`), false);
});

test("the notice helpers", async () => {
  assert.deepEqual(recipients({ ADMIN_NOTIFY_EMAILS: " a@b.co ;c@d.org,, not-an-address " }), ["a@b.co", "c@d.org"]);
  assert.deepEqual(recipients({}), []);
  assert.equal(oneLine("two\r\nlines\u0007here"), "two lines here");
  assert.equal(oneLine("x".repeat(200), 10), `${"x".repeat(9)}…`);
  assert.equal(utcLabel(330), "UTC+05:30");
  assert.equal(utcLabel(-600), "UTC-10:00");
  assert.equal(utcLabel(null), "zone unknown");
  // A name cannot add header lines to the subject.
  const n = logNotice(
    {
      note: null,
      launcher_version: null,
      file_count: 1,
      raw_bytes: null,
      utc_offset_minutes: null,
      sent_local: null,
      bundle_bytes: 10,
      display_name: "Evil\r\nBcc: someone@example.com",
      discord_username: "evil",
    },
    "https://mjolnircore.com/",
  );
  assert.equal(n.subject, "Developer logs from Evil Bcc: someone@example.com");
  assert.match(n.text, /Their note:\n\(none\)/);
  assert.match(n.text, /Download: https:\/\/mjolnircore\.com\/moderation#logs/);
  // No binding or no recipients: nothing sent, no throw.
  assert.equal(await notifyAdmins({ ADMIN_NOTIFY_EMAILS: "a@b.co" }, { subject: "s", text: "t" }), false);
  assert.equal(await notifyAdmins({ EMAIL: EMAIL as never, ADMIN_NOTIFY_EMAILS: "" }, { subject: "s", text: "t" }), false);
});
