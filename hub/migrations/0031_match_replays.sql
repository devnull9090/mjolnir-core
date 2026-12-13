-- Migration number: 0031 	 2026-12-12
-- Theater Saved Film replays attached to public or shared matches (`replays.ts`).
--
-- Size-tiered upload policy:
--   - <= 4 MiB compressed + public + >= 30s -> auto_uploaded = 1
--   - <= 24 MiB compressed (large / private / manual share) -> auto_uploaded = 0 (optional share)
--   - > 24 MiB compressed -> refused; local Theater playback only

CREATE TABLE match_replays (
  id TEXT PRIMARY KEY,
  host_match_id TEXT NOT NULL UNIQUE,
  uploader_user_id TEXT NOT NULL REFERENCES users(id) ON DELETE CASCADE,
  map_code TEXT NOT NULL,
  game_type TEXT NOT NULL,
  film_name TEXT NOT NULL,
  encoding TEXT NOT NULL CHECK (encoding IN ('gzip', 'raw')),
  raw_bytes INTEGER NOT NULL,
  compressed_bytes INTEGER NOT NULL,
  sha256 TEXT NOT NULL,
  duration_ms INTEGER NOT NULL,
  tick_count INTEGER NOT NULL DEFAULT 0,
  tick_rate INTEGER NOT NULL DEFAULT 60,
  auto_uploaded INTEGER NOT NULL DEFAULT 0 CHECK (auto_uploaded IN (0, 1)),
  bookmarks_json TEXT NOT NULL DEFAULT '[]',
  r2_key TEXT,
  stored_at TEXT,
  downloads INTEGER NOT NULL DEFAULT 0,
  created_at TEXT NOT NULL DEFAULT (datetime('now'))
);

CREATE INDEX idx_match_replays_host_match ON match_replays(host_match_id);
CREATE INDEX idx_match_replays_uploader ON match_replays(uploader_user_id, created_at DESC);
CREATE INDEX idx_match_replays_stored ON match_replays(created_at) WHERE r2_key IS NOT NULL;
