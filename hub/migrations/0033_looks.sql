-- Migration number: 0033 	 2026-12-21
-- Shared looks: a saved armor set, helmet and weapon skins (docs/armory.md,
-- src/lib/api/looks.ts).
--
-- A look is its own small table rather than a mod: it has no archive, no
-- release and no signature, and the game's launcher key may not publish mods.
-- Its picture lives in its own columns for the same reason player_reports has
-- its own table (0018): SQLite cannot widen the owner CHECK on `media` in
-- place, and a look needs a thumbnail beside the full picture.
CREATE TABLE looks (
  id TEXT PRIMARY KEY,
  owner_id TEXT NOT NULL REFERENCES users(id) ON DELETE CASCADE,
  -- The join code alphabet (lobby.ts); what a share link ends in.
  code TEXT NOT NULL UNIQUE,
  name TEXT NOT NULL CHECK (length(name) BETWEEN 1 AND 60),
  description TEXT,
  -- 'private' is a cloud save: only its owner ever sees it.
  visibility TEXT NOT NULL DEFAULT 'private' CHECK (visibility IN ('private', 'unlisted', 'public')),
  status TEXT NOT NULL DEFAULT 'published' CHECK (status IN ('published', 'hidden', 'removed')),
  -- The canonical look document: tag names only, never an asset path.
  look_version INTEGER NOT NULL,
  look_json TEXT NOT NULL CHECK (length(look_json) <= 8192),
  look_sha256 TEXT NOT NULL,
  -- 1 when the helmet is not the set's own, which needs MJOLNIR to show.
  extended INTEGER NOT NULL DEFAULT 0 CHECK (extended IN (0, 1)),
  game_build TEXT,
  client_version TEXT,
  remix_of TEXT REFERENCES looks(id) ON DELETE SET NULL,
  -- The picture and its thumbnail, uploaded one after the other. Each rev is
  -- 8 random characters: it names the object, busts caches when the picture
  -- is replaced, and says exactly which bytes a moderator approved.
  image_rev TEXT,
  image_ext TEXT CHECK (image_ext IN ('png', 'jpg')),
  image_width INTEGER,
  image_height INTEGER,
  image_bytes INTEGER,
  thumb_rev TEXT,
  thumb_ext TEXT CHECK (thumb_ext IN ('png', 'jpg')),
  thumb_bytes INTEGER,
  image_status TEXT NOT NULL DEFAULT 'none' CHECK (image_status IN ('none', 'pending', 'approved', 'rejected')),
  reviewed_by TEXT REFERENCES users(id) ON DELETE SET NULL,
  reviewed_at TEXT,
  -- Rollups for display and sorting, never the source of truth.
  like_count INTEGER NOT NULL DEFAULT 0,
  save_count INTEGER NOT NULL DEFAULT 0,
  created_at TEXT NOT NULL DEFAULT (datetime('now')),
  updated_at TEXT NOT NULL DEFAULT (datetime('now')),
  -- When it first became public; what "newest" sorts by.
  published_at TEXT
);
-- D1 never runs ANALYZE (0030), so each listing has an index that already
-- holds its order. A query must repeat the WHERE literally to use one.
CREATE INDEX idx_looks_new   ON looks(published_at, id) WHERE status = 'published' AND visibility = 'public';
CREATE INDEX idx_looks_liked ON looks(like_count, id)   WHERE status = 'published' AND visibility = 'public';
CREATE INDEX idx_looks_saved ON looks(save_count, id)   WHERE status = 'published' AND visibility = 'public';
CREATE INDEX idx_looks_owner ON looks(owner_id, created_at);
-- Sharing the same look twice gives back the first one.
CREATE UNIQUE INDEX idx_looks_owner_same ON looks(owner_id, look_sha256) WHERE status <> 'removed';
CREATE INDEX idx_looks_review ON looks(updated_at) WHERE image_status = 'pending';
CREATE INDEX idx_looks_hidden ON looks(updated_at) WHERE status = 'hidden';

-- What public looks are found by, in lower case: 'w:<word of the name>',
-- 'i:<skin tag>', 's:<object tag>'. Rewritten in the same batch as the look,
-- and empty for a look that is not public.
CREATE TABLE look_terms (
  term TEXT NOT NULL,
  published_at TEXT NOT NULL,
  look_id TEXT NOT NULL REFERENCES looks(id) ON DELETE CASCADE,
  PRIMARY KEY (term, published_at, look_id)
) WITHOUT ROWID;
CREATE INDEX idx_look_terms_look ON look_terms(look_id);

CREATE TABLE look_likes (
  look_id TEXT NOT NULL REFERENCES looks(id) ON DELETE CASCADE,
  user_id TEXT NOT NULL REFERENCES users(id) ON DELETE CASCADE,
  created_at TEXT NOT NULL DEFAULT (datetime('now')),
  PRIMARY KEY (user_id, look_id)
) WITHOUT ROWID;
CREATE INDEX idx_look_likes_look ON look_likes(look_id);

-- One report an account. Its own table because `reports` has a CHECK list of
-- subjects that SQLite cannot widen in place.
CREATE TABLE look_reports (
  id TEXT PRIMARY KEY,
  look_id TEXT NOT NULL REFERENCES looks(id) ON DELETE CASCADE,
  reporter_id TEXT NOT NULL REFERENCES users(id) ON DELETE CASCADE,
  reason TEXT NOT NULL CHECK (reason IN ('nsfw', 'name', 'broken', 'stolen', 'spam', 'other')),
  detail TEXT,
  status TEXT NOT NULL DEFAULT 'open' CHECK (status IN ('open', 'upheld', 'dismissed')),
  decided_by TEXT REFERENCES users(id) ON DELETE SET NULL,
  decided_at TEXT,
  created_at TEXT NOT NULL DEFAULT (datetime('now')),
  UNIQUE (look_id, reporter_id)
);
CREATE INDEX idx_look_reports_status ON look_reports(status, created_at);

-- Launcher keys paired before looks:write existed get it, as 0013 did for
-- lobbies:write. Keys made on the account page are left alone. The scope
-- covers the caller's own looks, and likes, and nothing else.
UPDATE api_keys
SET scopes = scopes || ' looks:write'
WHERE name = 'MJOLNIR Launcher'
  AND revoked_at IS NULL
  AND (' ' || scopes || ' ') NOT LIKE '% looks:write %';
