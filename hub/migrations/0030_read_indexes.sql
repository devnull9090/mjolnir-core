-- Migration number: 0030 	 2026-11-30
-- Indexes for the hub's two most-read queries (D1 Insights, 7 days to
-- 2026-11-30): the map listing and the player record's medals read ~78% of
-- mjolnir-db's rows between them. Indexes only; no query changes.
--
-- D1 never ANALYZEs on its own (mjolnir-db has no sqlite_stat1), so the
-- planner picks an index by how many `=` terms it serves and whether it
-- covers the columns read, not by how selective it is.

-- Releases of one mod in one state: GET /maps (one lookup per listed map),
-- the mod page, the Forge pack and changes lookups, moderation. With only
-- idx_releases_status (status) and idx_releases_mod (mod_id, created_at),
-- `mod_id = ? AND status = 'published'` took the status index, and nearly
-- every release is published, so each lookup walked every release: /maps
-- read 39,362 rows for 52 maps. Two `=` terms win the pick: 1,480 rows.
CREATE INDEX idx_releases_mod_status ON mod_releases(mod_id, status, created_at);

-- One player's medals (player-record.ts): each seat joins its match's
-- incidents on (match_id, cause), and the NOT EXISTS that drops a headshot
-- standing for a sniper headshot looks again on (match_id, cause) near t_ms.
-- The primary key (match_id, seq) reaches only the match, so both read the
-- whole match: ~92k rows a page. The index must cover t_ms: match_events is
-- WITHOUT ROWID, and without it the planner rates the extra primary-key
-- lookup per row dearer than reading the match and keeps the primary key.
CREATE INDEX idx_match_events_cause ON match_events(match_id, cause, type, t_ms);
