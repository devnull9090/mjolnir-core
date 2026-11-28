-- Migration number: 0028 	 2026-11-28
-- Share links and join codes (docs/multiplayer_servers.md, "Share links and
-- join codes").
--
-- Every game a host registers gets a short join code: what its share link
-- (mjolnircore.com/join/<code>) ends in, and what a player types into FIND
-- GAMES. NULL on a row a hub from before codes registered.
--
-- unlisted = 1 is a private game whose host asked for a code. It has a row
-- so the code can lead to its connection string, and no listing reads it:
-- only its code finds it (or its id, which only the code reveals).
--
-- Additive on purpose. The hub deployed before this migration keeps working
-- on the migrated table: its INSERT names its columns and takes these
-- defaults, so this can be applied ahead of the deploy that reads them.
ALTER TABLE lobbies ADD COLUMN unlisted INTEGER NOT NULL DEFAULT 0 CHECK (unlisted IN (0, 1));
ALTER TABLE lobbies ADD COLUMN join_code TEXT;
CREATE UNIQUE INDEX idx_lobbies_join_code ON lobbies(join_code) WHERE join_code IS NOT NULL;
