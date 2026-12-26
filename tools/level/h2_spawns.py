"""Bake Halo 2's static spawn zones into the sets the simulation can select.

CTF and Assault share one set of team labels. A map variant can change
neither a point's weight nor its team when a flag moves. Use the starting
state (flags at home) and leave live influences to the simulation.
"""
import math
import re


GAME_BITS = {"slayer": 0, "oddball": 1, "king": 2, "ctf": 3, "juggernaut": 6}
TEAMS = ("red", "blue")
TEAM_SIZE = 8
# The large negative zones in MCC rule out starts even with the usual
# player influences. Keep the small penalties playable (including the
# tapered edge of a negative zone) instead of treating every dip as a ban.
EXCLUDE_AT = -4.0


def respawn_tag(code):
    return "objects\\mjolnir\\" + re.sub(r"[^a-z0-9_]", "_", code.lower()) + "\\player_respawn"


def is_respawn(tag):
    return isinstance(tag, str) and bool(re.fullmatch(r"objects\\mjolnir\\[a-z0-9_]+\\player_respawn", tag))


def influence(pos, zone):
    """A cylinder in world units. Only the horizontal distance tapers."""
    x, y, z = zone["pos"]
    if not -zone["lower"] <= pos[2] - z <= zone["upper"]:
        return 0.0
    d = math.hypot(pos[0] - x, pos[1] - y)
    inner, outer = zone["inner"], zone["outer"]
    if d >= outer:
        return 0.0
    if d <= inner:
        return zone["weight"]
    return zone["weight"] * (outer - d) / (outer - inner)


def scores(starts, zones, family, team=None):
    bit = 1 << GAME_BITS[family]
    active = [z for z in zones if (not z["game_mask"] or z["game_mask"] & bit)
              and (team is None or (z["team_mask"] & (1 << team) and not z["flags"] & 1))]
    return [sum(influence(s["pos"], z) for z in active) for s in starts]


def ctf_points(starts, zones, team):
    """Return indices of first points and ordinary points for one team.

    Keep the best positive starts for a full team including ties. Do not
    fill a short base with zero-score points from the rest of the level.
    On respawn a point can beat the highest static score if it is within
    one random roll. Keep the base points available too, except where the
    respawn list explicitly rules them out.
    """
    initial = scores(starts, zones["initial"], "ctf", team)
    cutoff = min(sorted(initial, reverse=True)[:TEAM_SIZE], default=0)
    first = {i for i, score in enumerate(initial) if score > 0 and score >= cutoff}
    ordinary = scores(starts, zones["respawn"], "ctf", team)
    threshold = max(ordinary, default=0) - 1.0
    respawn = {i for i, score in enumerate(ordinary)
               if score > EXCLUDE_AT and (score > threshold or i in first)}
    return first, respawn


def candidates(player_starts, zones, families):
    # Keep the first facing at a repeated position. Game type lists on the
    # starts themselves do not participate in Halo 2's selection.
    by_pos = {}
    for s in player_starts:
        by_pos.setdefault(tuple(round(v, 2) for v in s["pos"]), s)
    starts = list(by_pos.values())
    teams = [ctf_points(starts, zones, i) for i in range(len(TEAMS))]
    # Race has no Halo 2 zone filter. Keep the start available there.
    ratings = {family: scores(starts, zones["respawn"], family)
               for family in families if family in GAME_BITS}
    for i, start in enumerate(starts):
        first = [team for team, (opening, _) in zip(TEAMS, teams) if i in opening]
        ordinary = [team for team, (_, points) in zip(TEAMS, teams) if i in points]
        modes = {family for family in families if family not in ratings or ratings[family][i] > EXCLUDE_AT}
        yield start, first, ordinary, modes
