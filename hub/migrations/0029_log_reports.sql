-- Migration number: 0029 	 2026-11-29
-- Developer logs a player sent from the launcher (docs/log_reports.md, #499).
--
-- The launcher's account menu has "Send developer logs": it zips the game's
-- MJOLNIR logs (an allow-list: every *.log under ue4ss, the level loader's
-- breadcrumbs, the last match, mods.txt, and the UE4SS logs kept beside past
-- crashes), masks Windows user names, and files them here. Unlike a crash
-- report nothing groups them: each is one player's "here is what my game
-- wrote", read by an admin chasing a bug that needs logs from several PCs.
--
-- `utc_offset_minutes` and `sent_local` are the sender's clock: the mods' logs
-- carry local times without a date or zone, and lining a host's log up with a
-- joiner's needs both. The zip lives in R2 under logs/<id>/ (MODS_BUCKET, never
-- served directly) and goes after 90 days with the row. `notified_at` is set
-- once the admins have been mailed about it, so a re-sent upload mails once.
CREATE TABLE log_reports (
  id TEXT PRIMARY KEY,
  user_id TEXT NOT NULL REFERENCES users(id) ON DELETE CASCADE,
  -- The player's own words: what happened, and roughly when.
  note TEXT,
  launcher_version TEXT,
  file_count INTEGER NOT NULL,
  -- The files' bytes before zipping, as sent (tails of long logs).
  raw_bytes INTEGER,
  utc_offset_minutes INTEGER,
  sent_local TEXT,
  -- What the launcher said it would upload, checked when it does.
  bundle_sha256 TEXT NOT NULL,
  bundle_bytes INTEGER NOT NULL,
  bundle_key TEXT,
  notified_at TEXT,
  created_at TEXT NOT NULL DEFAULT (datetime('now'))
);
CREATE INDEX idx_log_reports_created ON log_reports(created_at);
CREATE INDEX idx_log_reports_user ON log_reports(user_id, created_at);
