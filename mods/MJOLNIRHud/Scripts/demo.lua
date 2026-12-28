-- MJOLNIR HUD: `mjolnir_feed_demo`, a preview of the kill feed, the medal
-- callout and the score bars in a match, with no other player needed
-- (docs/multiplayer_hud.md). It draws through the HUD's own code with
-- made-up names; no tally, score or match record changes.

local L = rawget(_G, "MJOLNIRLocale") or dofile("mods/MJOLNIRCore/Scripts/Locale.lua").english()
local Demo = {}

local T = "Blam.DamageReporting.Type."

--- { at (seconds from the start), what, ... }. `you` lines name the local
--- player.
Demo.STEPS = {
    { 0.0, "kill", "Noble Six", "Kat", T .. "AssaultRifle", 0 },
    { 0.7, "kill", "YOU", "Jorge", T .. "SniperRifle", 1 },
    { 1.0, "medal", "YOU", L.medal("multikill_x2", "Double Kill"), "Medal", "medal", "multikill_x2" },
    { 1.0, "bars", 0.72, 18, 0.40, 10 },
    { 1.6, "event", "Emile", "Joined", "joined", L("hud.feed.joined", "joined the game") },
    { 2.3, "kill", "Carter", "Jun", T .. "Melee", 0 },
    { 3.0, "kill", "Jun", "Noble Six", T .. "Ghost", 3 },
    { 3.7, "kill", "Kat", "YOU", T .. "PlasmaGrenade", 4 },
    { 4.4, "event", "Jorge", "Fall", "words", L("hud.feed.fall", "fell to their death") },
    { 5.1, "kill", "YOU", "Carter", T .. "Shotgun", 0 },
    { 5.4, "medal", "YOU", L.medal("multikill_x3", "Triple Kill"), "Medal", "medal", "multikill_x3" },
    { 5.4, "bars", 0.80, 20, 0.40, 10 },
    { 6.1, "event", "Emile", "Kicked", "kicked", L("hud.feed.kicked", "was kicked") },
    { 6.8, "kill", "Kat", "Emile", T .. "RocketLauncher", 0 },
    { 7.5, "medal", "Kat", L.medal("5_in_a_row", "Killing Spree"), "Spree", "spree", "5_in_a_row" },
    -- The respawn countdown, as after a death (display only).
    { 8.2, "respawn", "dead" },
    { 9.2, "respawn", "tick" },
    { 10.2, "respawn", "tick" },
    { 11.2, "respawn", "tick" },
    { 12.2, "respawn", "alive" },
}

--- How long the demo holds the score bars before the real scores return.
Demo.SECONDS = 14

return Demo
