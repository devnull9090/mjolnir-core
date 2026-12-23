-- Older HUDs sent the simulation's incidents without a per-seat tally.
-- Count the base event once, even when a spree replaces its medal.
ALTER TABLE match_players ADD COLUMN assists INTEGER NOT NULL DEFAULT 0;

UPDATE match_players AS p
SET assists = a.n
FROM (
  SELECT match_id, cause, COUNT(*) AS n
  FROM match_events
  WHERE type = 'assist' AND cause >= 0 AND effect >= 0 AND cause <> effect
  GROUP BY match_id, cause
) AS a
WHERE p.match_id = a.match_id AND p.player_index = a.cause;
