-- Migration number: 0035 	 2026-12-23
-- The match under way in a public lobby (docs/multiplayer_servers.md, "The
-- live scoreboard"): players, scores and the time played, as JSON the hub
-- validated and wrote itself. Every heartbeat replaces it and one without a
-- snapshot sets it to NULL, so it goes when the match does. Always NULL on an
-- unlisted (private) game.
--
-- Additive: the hub deployed before this keeps working on the migrated table,
-- so apply it ahead of the deploy, whose heartbeat writes this column.
ALTER TABLE lobbies ADD COLUMN live TEXT;
