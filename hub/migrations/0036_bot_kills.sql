-- Migration number: 0036 	 2026-12-25
-- Kills on bots, kept apart (docs/match_stats.md, "Bot kills"). Anyone can
-- fill a lobby with bots, so a kill on one counts for no leaderboard and no
-- K/D. `kills` stays what the game's scoreboard said; `bot_kills` is how many
-- of those had no player as the victim.
--
-- A bot sits past the sixteen player seats, and the host's log writes any
-- such victim as -1. So the kills on players are the logged ones that name a
-- seat, and the rest of the scoreboard's count is bots. Counting the -1
-- victims instead would take in Pelican Warfare's AI, which the scoreboard
-- never counted, and miss a betrayed bot, which it counted with no kill
-- event to show for it.
--
-- Additive: the hub deployed before this keeps working on the migrated table,
-- so apply it ahead of the deploy, whose reports write this column. The
-- UPDATE works from what a report stored and nothing else: run it again after
-- the deploy to fill a match reported in between.
ALTER TABLE match_players ADD COLUMN bot_kills INTEGER NOT NULL DEFAULT 0;

UPDATE match_players AS p
SET bot_kills = MAX(0, p.kills - (
  SELECT COUNT(*) FROM match_events e
  WHERE e.match_id = p.match_id AND e.cause = p.player_index AND e.type = 'kill'
    AND e.effect >= 0 AND e.effect <> e.cause
))
WHERE p.kills > 0;
