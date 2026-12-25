-- Migration number: 0036 	 2026-12-25
-- What a user writes on their own profile: a short bio and their accounts
-- elsewhere (src/lib/api/profiles.ts, src/kit/profile.ts).
--
-- `links` is a JSON object of platform to handle, {"youtube": "name"}, never
-- a URL: the hub builds the address itself, so a stored link cannot point
-- anywhere but its own platform. Both are NULL when empty.
--
-- Additive: the hub deployed before this keeps working on the migrated table,
-- so apply it ahead of the deploy, whose profile page reads these columns.
ALTER TABLE users ADD COLUMN bio TEXT;
ALTER TABLE users ADD COLUMN links TEXT;

-- Launcher keys paired before profile:write existed get it, as 0013 did for
-- lobbies:write and 0033 for looks:write. Keys made on the account page are
-- left alone. The scope covers the caller's own bio and links, nothing else.
UPDATE api_keys
SET scopes = scopes || ' profile:write'
WHERE name = 'MJOLNIR Launcher'
  AND revoked_at IS NULL
  AND (' ' || scopes || ' ') NOT LIKE '% profile:write %';
