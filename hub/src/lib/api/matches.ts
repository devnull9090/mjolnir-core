/**
 * Match history: what happened in each public multiplayer match
 * (docs/match_stats.md, migrations/0014_matches.sql).
 *
 * The host's game reports a match when it ends: the final standings, and
 * every incident the simulation raised in order, each with where the players
 * involved stood. The host's own seat is linked to the reporting account.
 * Every other participant's game claims its seat with its own key, citing
 * the host's id for the match (which only the fireteam was told); a claim
 * and a report can land in either order, and whichever lands second links
 * the seat. A claim links only a seat of the claimed name.
 *
 * Both writes take `lobbies:write`, the scope a launcher key already has for
 * listing games: reporting and claiming are the same kind of act, taking
 * part in public games, and a new scope would have meant every player
 * signing in again (migrations/0013).
 *
 * What a report says is the host's word. The standings are recorded as
 * reported; ranking built on them later should weigh hosts accordingly.
 *
 * Chat is kept apart (migrations/0020): the host's game sends every match's
 * chat log, private games' too. A public match's chat shows on its match
 * page (players are told in game that public matches post their chat); a
 * private game's is read only by moderators, to judge the player reports
 * filed from it.
 */
import type { OpenAPIHono } from "@hono/zod-openapi";
import { createRoute, z } from "@hono/zod-openapi";

import type { ApiEnv } from "./bindings";
import { requireModerator } from "./account";
import { requireScoped } from "./auth";
import { MatchReplaySummarySchema, replaySummaryFromRow } from "./replays";
import { ErrorSchema, avatarUrl, mediaUrl } from "./schemas";

export type Db = ApiEnv["Bindings"]["DB"];

const MAP_CODE = z.string().regex(/^[A-Z0-9]{3}$/);
const GAME_TYPE = z.string().regex(/^[a-z_]{1,24}$/);
const HOST_MATCH_ID = z.string().regex(/^[0-9a-f]{16,64}$/);
const PLAYER_INDEX = z.number().int().min(0).max(15);
const PLAYER_NAME = z.string().trim().min(1).max(64);
const END_REASONS = ["round_over", "game_over", "abandoned"] as const;
const OUTCOMES = ["win", "loss", "draw"] as const;

/** A match longer than this is not one. */
const MAX_DURATION_MS = 6 * 3600 * 1000;
export const MAX_EVENTS = 20000;
const PAGE = 25;

const Position = z
  .tuple([z.number(), z.number(), z.number()])
  .openapi({ description: "Unreal world space, centimetres, Z up.", example: [12034.5, -3310.2, 405.0] });

const MatchEventInputSchema = z
  .object({
    t_ms: z.number().int().min(0).max(MAX_DURATION_MS),
    type: z.string().regex(/^[a-z0-9_]{1,40}$/).openapi({ example: "kill" }),
    cause: z.number().int().min(-1).max(15).default(-1),
    effect: z.number().int().min(-1).max(15).default(-1),
    value: z.number().int().nullable().optional(),
    weapon: z.string().regex(/^[A-Za-z0-9_]{1,48}$/).nullable().optional().openapi({ example: "AssaultRifle" }),
    modifier: z.number().int().min(0).max(64).nullable().optional(),
    cause_pos: Position.nullable().optional(),
    effect_pos: Position.nullable().optional(),
  })
  .openapi("MatchEventInput");

const MatchPlayerInputSchema = z
  .object({
    index: PLAYER_INDEX,
    name: PLAYER_NAME,
    team: z.enum(["red", "blue"]).nullable().optional(),
    score: z.number().int().min(-1000).max(100000).default(0),
    kills: z.number().int().min(0).max(100000).default(0).openapi({
      description: "As the game's scoreboard counts them, bots included. The report's kill events tell the two apart.",
    }),
    assists: z.number().int().min(0).max(100000).optional().openapi({
      description: "Kill assists. If omitted, counted from the report's assist events.",
    }),
    deaths: z.number().int().min(0).max(100000).default(0),
    suicides: z.number().int().min(0).max(100000).default(0),
    captures: z.number().int().min(0).max(100000).default(0),
    left: z.boolean().default(false),
  })
  .openapi("MatchPlayerInput");

const MatchReportSchema = z
  .object({
    host_match_id: HOST_MATCH_ID,
    lobby_id: z.string().min(1).max(64),
    map_code: MAP_CODE,
    game_type: GAME_TYPE,
    team_game: z.boolean().default(false),
    score_to_win: z.number().int().min(0).max(100000).nullable().optional(),
    /** Unix seconds, the host's clock. */
    started_at: z.number().int().min(0),
    duration_ms: z.number().int().min(0).max(MAX_DURATION_MS),
    end_reason: z.enum(END_REASONS),
    /** The host's own seat, linked to the reporting account. */
    host_index: PLAYER_INDEX.nullable().optional(),
    team_scores: z
      .object({ red: z.number().int().min(0), blue: z.number().int().min(0) })
      .nullable()
      .optional(),
    client_version: z.string().max(40).optional(),
    players: z.array(MatchPlayerInputSchema).min(1).max(16),
    events: z.array(MatchEventInputSchema).max(MAX_EVENTS).default([]),
  })
  .openapi("MatchReport");

const MatchClaimSchema = z
  .object({
    host_match_id: HOST_MATCH_ID,
    player_index: PLAYER_INDEX,
    name: PLAYER_NAME,
  })
  .openapi("MatchClaim");

export const MAX_CHAT_LINES = 5000;
/** Lines per INSERT: keeps each statement's JSON well under D1's 2 MB value cap. */
const CHAT_CHUNK = 1000;

const MatchChatLineInputSchema = z
  .object({
    t_ms: z.number().int().min(0).max(MAX_DURATION_MS),
    /** The sender's player index; -1 for a line no player sent. */
    index: z.number().int().min(-1).max(15),
    name: PLAYER_NAME.openapi({ description: "The sender's in-game (Steam or Xbox) name." }),
    user_id: z.string().max(64).nullable().optional().openapi({
      description: "The hub account the host's game resolved for the sender, when it had one.",
    }),
    display: z.string().max(64).nullable().optional().openapi({ description: "That account's hub name." }),
    team: z.enum(["red", "blue"]).nullable().optional(),
    channel: z.enum(["all", "team"]).default("all"),
    text: z.string().min(1).max(300),
  })
  .openapi("MatchChatLineInput");

const MatchChatLogSchema = z
  .object({
    host_match_id: HOST_MATCH_ID,
    map_code: MAP_CODE.nullable().optional(),
    /** Unix seconds, the host's clock. */
    started_at: z.number().int().min(0).optional(),
    lines: z.array(MatchChatLineInputSchema).max(MAX_CHAT_LINES),
  })
  .openapi("MatchChatLog");

const MatchChatLineSchema = z
  .object({
    seq: z.number(),
    t_ms: z.number(),
    index: z.number(),
    name: z.string(),
    user_id: z.string().nullable(),
    display_name: z.string().nullable(),
    team: z.enum(["red", "blue"]).nullable(),
    channel: z.enum(["all", "team"]),
    text: z.string(),
  })
  .openapi("MatchChatLine");

const LinkedUserSchema = z.object({
  id: z.string(),
  name: z.string(),
  avatar_url: z.string().nullable(),
});

/** A seat's kills, as every read of a reported match gives them: on players, with the ones on bots apart. */
const KILLS = {
  kills: z.number().openapi({ description: "Kills on players." }),
  bot_kills: z.number().openapi({
    description: "Kills on bots. Not in `kills`, and in no K/D or leaderboard; the game's own scoreboard counts the two together.",
  }),
};

const MatchPlayerSchema = z
  .object({
    index: z.number(),
    name: z.string(),
    team: z.enum(["red", "blue"]).nullable(),
    score: z.number(),
    ...KILLS,
    assists: z.number(),
    deaths: z.number(),
    suicides: z.number(),
    captures: z.number(),
    place: z.number(),
    outcome: z.enum(OUTCOMES).nullable(),
    left_early: z.boolean(),
    is_host: z.boolean(),
    user: LinkedUserSchema.nullable(),
  })
  .openapi("MatchPlayer");

const PodiumSeatSchema = z
  .object({
    index: z.number(),
    name: z.string(),
    team: z.enum(["red", "blue"]).nullable(),
    score: z.number(),
    ...KILLS,
    assists: z.number(),
    deaths: z.number(),
    place: z.number(),
    outcome: z.enum(OUTCOMES).nullable(),
    user: LinkedUserSchema.nullable(),
  })
  .openapi("MatchPodiumSeat");

const MatchSummarySchema = z
  .object({
    id: z.string(),
    map_code: z.string(),
    map_title: z.string().nullable(),
    /** The map's hub page (/mods/{slug}), when its listing is published. */
    map_slug: z.string().nullable(),
    /** The map listing's first approved gallery image, hub-relative. */
    map_cover_url: z.string().nullable(),
    game_type: z.string(),
    team_game: z.boolean(),
    score_to_win: z.number().nullable(),
    started_at: z.string(),
    ended_at: z.string(),
    duration_ms: z.number(),
    end_reason: z.enum(END_REASONS),
    red_score: z.number().nullable(),
    blue_score: z.number().nullable(),
    /** 'red', 'blue', 'draw', a player index, or null when abandoned. */
    winner: z.string().nullable(),
    winner_name: z.string().nullable(),
    /** The free-for-all winner's hub account, when their seat is linked. */
    winner_user: LinkedUserSchema.nullable(),
    player_count: z.number(),
    event_count: z.number(),
    host: z.string(),
    /** The top three seats by place, best first. */
    podium: z.array(PodiumSeatSchema),
    /** With a player or user filter: that player's line. */
    player: MatchPlayerSchema.omit({ user: true }).nullable(),
    /** Whether a stored Theater replay (.film) is attached for this match. */
    has_replay: z.boolean(),
  })
  .openapi("MatchSummary");

const MatchEventSchema = z
  .object({
    seq: z.number(),
    t_ms: z.number(),
    type: z.string(),
    cause: z.number(),
    effect: z.number(),
    value: z.number().nullable(),
    weapon: z.string().nullable(),
    modifier: z.number().nullable(),
    cause_pos: Position.nullable(),
    effect_pos: Position.nullable(),
  })
  .openapi("MatchEvent");

const MatchChatEntrySchema = z
  .object({
    t_ms: z.number(),
    /** The sender's player index; -1 for a line no player sent. */
    index: z.number(),
    /** The sender's in-game name. */
    name: z.string(),
    /** The hub name the host's game showed; only with `user`. */
    display_name: z.string().nullable(),
    /** The sender's hub account, only when the line's account is the one linked to that seat. */
    user: LinkedUserSchema.nullable(),
    team: z.enum(["red", "blue"]).nullable(),
    channel: z.enum(["all", "team"]),
    text: z.string(),
  })
  .openapi("MatchChatEntry");

const MatchDetailSchema = MatchSummarySchema.omit({ player: true, podium: true })
  .extend({
    players: z.array(MatchPlayerSchema),
    events: z.array(MatchEventSchema),
    /** The match's chat, in order; empty when the host's game sent none. */
    chat: z.array(MatchChatEntrySchema),
    /** Optional Theater Saved Film replay attached to this match. */
    replay: MatchReplaySummarySchema.nullable(),
  })
  .openapi("MatchDetail");

const MatchChatTranscriptSchema = z
  .object({
    host_match_id: z.string(),
    map_code: z.string().nullable(),
    started_at: z.string().nullable(),
    received_at: z.string(),
    /** The host whose game sent the log. */
    reporter: LinkedUserSchema.nullable(),
    lines: z.array(MatchChatLineSchema),
  })
  .openapi("MatchChatTranscript");

const PlayerTotalsSchema = z
  .object({
    matches: z.number(),
    completed: z.number(),
    wins: z.number(),
    losses: z.number(),
    draws: z.number(),
    ...KILLS,
    assists: z.number(),
    deaths: z.number(),
    suicides: z.number(),
    captures: z.number(),
    last_played: z.string().nullable(),
    weapons: z.array(z.object({ weapon: z.string(), kills: z.number() })),
  })
  .openapi("PlayerTotals");

export type MatchSummary = z.infer<typeof MatchSummarySchema>;
export type MatchDetail = z.infer<typeof MatchDetailSchema>;
export type MatchPlayer = z.infer<typeof MatchPlayerSchema>;
export type MatchPodiumSeat = z.infer<typeof PodiumSeatSchema>;
export type MatchEvent = z.infer<typeof MatchEventSchema>;
export type MatchChatEntry = z.infer<typeof MatchChatEntrySchema>;
export type PlayerTotals = z.infer<typeof PlayerTotalsSchema>;
export type MatchChatTranscript = z.infer<typeof MatchChatTranscriptSchema>;
type MatchReport = z.infer<typeof MatchReportSchema>;
type MatchChatLog = z.infer<typeof MatchChatLogSchema>;

// ── Standings ─────────────────────────────────────────────────────────

/**
 * Place, outcome and the match's winner from the reported standings. A
 * team game is won by the team with more points; a free-for-all by the top
 * score, alone (a shared top is a draw). An abandoned match has places but
 * no outcomes.
 */
export function standings(report: Pick<MatchReport, "team_game" | "team_scores" | "end_reason" | "players">) {
  const sorted = [...report.players].sort(
    (a, b) => b.score - a.score || b.kills - a.kills || a.deaths - b.deaths || a.index - b.index,
  );
  const place = new Map<number, number>();
  sorted.forEach((p, i) => {
    const prev = sorted[i - 1];
    place.set(p.index, prev && prev.score === p.score ? place.get(prev.index)! : i + 1);
  });
  const outcome = new Map<number, (typeof OUTCOMES)[number] | null>();
  let winner: string | null = null;
  const finished = report.end_reason !== "abandoned";
  if (report.team_game) {
    const red = report.team_scores?.red ?? sum(report.players, "red");
    const blue = report.team_scores?.blue ?? sum(report.players, "blue");
    const top = red === blue ? null : red > blue ? "red" : "blue";
    if (finished) winner = top ?? "draw";
    for (const p of report.players) {
      outcome.set(p.index, !finished ? null : top === null || !p.team ? "draw" : p.team === top ? "win" : "loss");
    }
  } else {
    const best = sorted[0]?.score ?? 0;
    const atTop = sorted.filter((p) => p.score === best).length;
    const solo = atTop === 1 && best > 0 ? sorted[0] : null;
    if (finished) winner = solo ? String(solo.index) : "draw";
    for (const p of report.players) {
      outcome.set(p.index, !finished ? null : !solo ? (p.score === best ? "draw" : "loss") : p === solo ? "win" : "loss");
    }
  }
  return { place, outcome, winner };
}

function sum(players: MatchReport["players"], team: "red" | "blue"): number {
  return players.filter((p) => p.team === team).reduce((n, p) => n + p.score, 0);
}

/** The host's clock, kept to the last week and never ahead of ours. */
function matchTimes(startedAt: number, durationMs: number): { started: string; ended: string } {
  const now = Date.now();
  let start = startedAt * 1000;
  if (!(start >= now - 7 * 86400 * 1000) || start + durationMs > now + 60_000) start = now - durationMs;
  const iso = (ms: number) => new Date(ms).toISOString().replace("T", " ").replace(/\.\d+Z$/, "");
  return { started: iso(start), ended: iso(start + durationMs) };
}

// ── Reads ─────────────────────────────────────────────────────────────

export type Row = Record<string, unknown>;

/**
 * A seat's kills on players, in SQL, for a `match_players` row under this
 * alias. The `kills` column is the scoreboard's count, bots included
 * (migrations/0037), so everything that ranks or rates a player reads this.
 */
export const playerKills = (alias: string) => `(${alias}.kills - ${alias}.bot_kills)`;

export function linkedUser(r: Row, prefix = "u_"): z.infer<typeof LinkedUserSchema> | null {
  if (!r[`${prefix}id`]) return null;
  return {
    id: r[`${prefix}id`] as string,
    name: ((r[`${prefix}display_name`] ?? r[`${prefix}username`]) as string) ?? "",
    avatar_url: avatarUrl(r[`${prefix}id`] as string, r[`${prefix}avatar`] as string | null),
  };
}

function playerFromRow(r: Row): Omit<MatchPlayer, "user"> {
  return {
    index: r.player_index as number,
    name: r.name as string,
    team: (r.team as "red" | "blue" | null) ?? null,
    score: r.score as number,
    kills: (r.kills as number) - (r.bot_kills as number),
    bot_kills: r.bot_kills as number,
    assists: r.assists as number,
    deaths: r.deaths as number,
    suicides: r.suicides as number,
    captures: r.captures as number,
    place: r.place as number,
    outcome: (r.outcome as (typeof OUTCOMES)[number] | null) ?? null,
    left_early: r.left_early === 1,
    is_host: r.is_host === 1,
  };
}

const SUMMARY_COLUMNS = `
  m.*, ml.title AS map_title, mo.slug AS map_slug,
  COALESCE(h.display_name, h.discord_username) AS host,
  wp.name AS winner_name, wu.id AS w_id, wu.display_name AS w_display_name,
  wu.discord_username AS w_username, wu.discord_avatar AS w_avatar,
  (SELECT md.id FROM media md
   WHERE md.mod_id = mo.id AND md.status = 'approved' AND md.kind <> 'video'
   ORDER BY md.position, md.created_at LIMIT 1) AS map_cover_id,
  (SELECT json_group_array(json_object(
            'index', pp.player_index, 'name', pp.name, 'team', pp.team, 'score', pp.score,
            'kills', ${playerKills("pp")}, 'bot_kills', pp.bot_kills,
            'assists', pp.assists, 'deaths', pp.deaths, 'place', pp.place, 'outcome', pp.outcome,
            'u_id', pu.id, 'u_display_name', pu.display_name, 'u_username', pu.discord_username,
            'u_avatar', pu.discord_avatar))
   FROM (SELECT * FROM match_players WHERE match_id = m.id ORDER BY place, player_index LIMIT 3) pp
   LEFT JOIN users pu ON pu.id = pp.user_id AND pu.banned_at IS NULL) AS podium_json,
  EXISTS (SELECT 1 FROM match_replays r
          WHERE r.host_match_id = m.host_match_id
            AND r.uploader_user_id = m.reporter_user_id
            AND r.r2_key IS NOT NULL
            AND r.stored_at IS NOT NULL) AS has_replay`;

/** The host, the map's listing and page, and a free-for-all winner's seat and account. */
const SUMMARY_JOINS = `
  JOIN users h ON h.id = m.reporter_user_id
  LEFT JOIN map_listings ml ON ml.code = m.map_code
  LEFT JOIN mods mo ON mo.id = ml.mod_id AND mo.status = 'published'
  LEFT JOIN match_players wp ON wp.match_id = m.id AND CAST(wp.player_index AS TEXT) = m.winner
  LEFT JOIN users wu ON wu.id = wp.user_id AND wu.banned_at IS NULL`;

/** The podium subquery's JSON array; a JSON array keeps its order, so best first. */
function podiumFromJson(json: unknown): MatchPodiumSeat[] {
  if (typeof json !== "string") return [];
  return (JSON.parse(json) as Row[]).map((r) => ({
    index: r.index as number,
    name: r.name as string,
    team: (r.team as "red" | "blue" | null) ?? null,
    score: r.score as number,
    kills: r.kills as number,
    bot_kills: r.bot_kills as number,
    assists: r.assists as number,
    deaths: r.deaths as number,
    place: r.place as number,
    outcome: (r.outcome as (typeof OUTCOMES)[number] | null) ?? null,
    user: linkedUser(r),
  }));
}

function summaryFromRow(r: Row): MatchSummary {
  return {
    id: r.id as string,
    map_code: r.map_code as string,
    map_title: (r.map_title as string) ?? null,
    map_slug: (r.map_slug as string) ?? null,
    map_cover_url: r.map_cover_id ? mediaUrl(r.map_cover_id as string) : null,
    game_type: r.game_type as string,
    team_game: r.team_game === 1,
    score_to_win: (r.score_to_win as number) ?? null,
    started_at: r.started_at as string,
    ended_at: r.ended_at as string,
    duration_ms: r.duration_ms as number,
    end_reason: r.end_reason as (typeof END_REASONS)[number],
    red_score: (r.red_score as number) ?? null,
    blue_score: (r.blue_score as number) ?? null,
    winner: (r.winner as string) ?? null,
    winner_name: (r.winner_name as string) ?? null,
    winner_user: linkedUser(r, "w_"),
    player_count: r.player_count as number,
    event_count: r.event_count as number,
    host: (r.host as string) ?? "",
    podium: podiumFromJson(r.podium_json),
    player: r.player_index === undefined || r.player_index === null ? null : playerFromRow(r),
    has_replay: Boolean(r.has_replay),
  };
}

export interface MatchListQuery {
  map?: string;
  game_type?: string;
  /** A player by the name the game gave them (case-insensitive). */
  player?: string;
  /** A hub account, through its linked seats. */
  user?: string;
  /**
   * Played under this lobby registration. `lobby_id` has no index, so pass
   * `since` with it: that bounds the read to the recent end of idx_matches_ended.
   */
  lobby?: string;
  /** Ended at or after this UTC time ("2026-10-03 21:14:05"). */
  since?: string;
  /** ended_at of the last match on the previous page. */
  before?: string;
  limit?: number;
  /** Only real matches: see REAL_MATCH. */
  real?: boolean;
}

/**
 * A real match: two players or more, and someone scored or killed. A host
 * alone on a map, or a lobby that ended before anyone fought, stays in the
 * history (and on its players' pages) but off the main list by default.
 */
const REAL_MATCH = `m.player_count >= 2
  AND EXISTS (SELECT 1 FROM match_players rp WHERE rp.match_id = m.id AND (rp.score <> 0 OR rp.kills > 0))`;

/** Matches, newest first; with a player or user, that player's line on each. */
export async function listMatches(db: Db, q: MatchListQuery): Promise<{ matches: MatchSummary[]; next: string | null }> {
  const limit = Math.min(Math.max(q.limit ?? PAGE, 1), 50);
  const clauses: string[] = [];
  const binds: unknown[] = [];
  const bind = (v: unknown) => {
    binds.push(v);
    return `?${binds.length}`;
  };
  let join = "";
  let seat = "";
  if (q.user) {
    join = `JOIN match_players p ON p.match_id = m.id AND p.user_id = ${bind(q.user)}`;
    seat = ", p.*";
  } else if (q.player) {
    join = `JOIN match_players p ON p.match_id = m.id AND p.name = ${bind(q.player)} COLLATE NOCASE`;
    seat = ", p.*";
  }
  if (q.map) clauses.push(`m.map_code = ${bind(q.map)}`);
  if (q.game_type) clauses.push(`m.game_type = ${bind(q.game_type)}`);
  if (q.lobby) clauses.push(`m.lobby_id = ${bind(q.lobby)}`);
  if (q.since) clauses.push(`m.ended_at >= ${bind(q.since)}`);
  if (q.before) clauses.push(`m.ended_at < ${bind(q.before)}`);
  if (q.real) clauses.push(REAL_MATCH);
  const rows = await db
    .prepare(
      `SELECT ${SUMMARY_COLUMNS}${seat}
       FROM matches m
       ${join}
       ${SUMMARY_JOINS}
       ${clauses.length ? `WHERE ${clauses.join(" AND ")}` : ""}
       ORDER BY m.ended_at DESC LIMIT ${limit + 1}`,
    )
    .bind(...binds)
    .all();
  // `p.*` shares column names with `m.*` only in match_id, which is m.id.
  const matches = rows.results.slice(0, limit).map((r) => summaryFromRow(r as Row));
  const next = rows.results.length > limit ? matches[matches.length - 1].ended_at : null;
  return { matches, next };
}

export async function getMatch(db: Db, id: string): Promise<MatchDetail | null> {
  const [head, players, events, chat, replayRows] = await db.batch([
    db.prepare(
      `SELECT ${SUMMARY_COLUMNS}
       FROM matches m
       ${SUMMARY_JOINS}
       WHERE m.id = ?1`,
    ).bind(id),
    db.prepare(
      `SELECT p.*, u.id AS u_id, u.display_name AS u_display_name, u.discord_username AS u_username,
              u.discord_avatar AS u_avatar
       FROM match_players p
       LEFT JOIN users u ON u.id = p.user_id AND u.banned_at IS NULL
       WHERE p.match_id = ?1
       ORDER BY p.place, p.player_index`,
    ).bind(id),
    db.prepare(`SELECT * FROM match_events WHERE match_id = ?1 ORDER BY seq`).bind(id),
    // Only the log the match's own host sent. A line names an account only
    // when it is the one linked to the sender's seat: the host's word is
    // not enough to put an account's name to a line on a public page.
    db.prepare(
      `SELECT l.*, u.id AS u_id, u.display_name AS u_display_name, u.discord_username AS u_username,
              u.discord_avatar AS u_avatar
       FROM matches m
       JOIN match_chat_logs cl ON cl.host_match_id = m.host_match_id AND cl.reporter_user_id = m.reporter_user_id
       JOIN match_chat_lines l ON l.host_match_id = cl.host_match_id
       LEFT JOIN match_players p ON p.match_id = m.id AND p.player_index = l.player_index AND p.user_id = l.user_id
       LEFT JOIN users u ON u.id = p.user_id AND u.banned_at IS NULL
       WHERE m.id = ?1
       ORDER BY l.seq`,
    ).bind(id),
    db.prepare(
      `SELECT r.*
       FROM matches m
       JOIN match_replays r ON r.host_match_id = m.host_match_id AND r.uploader_user_id = m.reporter_user_id
       WHERE m.id = ?1 AND r.r2_key IS NOT NULL AND r.stored_at IS NOT NULL`,
    ).bind(id),
  ]);
  const row = head.results[0] as Row | undefined;
  if (!row) return null;
  // The detail carries every seat, so the summary's podium would only repeat them.
  const summary: Omit<MatchSummary, "player" | "podium"> & { player?: unknown; podium?: unknown } =
    summaryFromRow(row);
  delete summary.player;
  delete summary.podium;
  const pos = (r: Row, k: string): [number, number, number] | null =>
    r[`${k}_x`] === null || r[`${k}_x`] === undefined
      ? null
      : [r[`${k}_x`] as number, r[`${k}_y`] as number, r[`${k}_z`] as number];
  return {
    ...summary,
    players: (players.results as Row[]).map((r) => ({ ...playerFromRow(r), user: linkedUser(r) })),
    events: (events.results as Row[]).map((r) => ({
      seq: r.seq as number,
      t_ms: r.t_ms as number,
      type: r.type as string,
      cause: r.cause as number,
      effect: r.effect as number,
      value: (r.value as number) ?? null,
      weapon: (r.weapon as string) ?? null,
      modifier: (r.modifier as number) ?? null,
      cause_pos: pos(r, "cause"),
      effect_pos: pos(r, "effect"),
    })),
    chat: (chat.results as Row[]).map((r) => {
      const user = linkedUser(r);
      return {
        t_ms: r.t_ms as number,
        index: r.player_index as number,
        name: r.name as string,
        display_name: user ? ((r.display_name as string) ?? null) : null,
        user,
        team: (r.team as "red" | "blue" | null) ?? null,
        channel: r.channel as "all" | "team",
        text: r.text as string,
      };
    }),
    replay: replayRows.results[0] ? replaySummaryFromRow(replayRows.results[0] as Row) : null,
  };
}

/** A player's career: by the name games gave them, or by hub account. */
export async function playerTotals(db: Db, who: { name: string } | { user: string }): Promise<PlayerTotals> {
  const seat = "name" in who ? `p.name = ?1 COLLATE NOCASE` : `p.user_id = ?1`;
  const key = "name" in who ? who.name : who.user;
  const [totals, weapons] = await db.batch([
    db.prepare(
      `SELECT COUNT(*) AS matches,
              SUM(m.end_reason <> 'abandoned') AS completed,
              SUM(p.outcome = 'win') AS wins,
              SUM(p.outcome = 'loss') AS losses,
              SUM(p.outcome = 'draw') AS draws,
              SUM(${playerKills("p")}) AS kills, SUM(p.bot_kills) AS bot_kills,
              SUM(p.assists) AS assists, SUM(p.deaths) AS deaths,
              SUM(p.suicides) AS suicides, SUM(p.captures) AS captures,
              MAX(m.ended_at) AS last_played
       FROM match_players p JOIN matches m ON m.id = p.match_id
       WHERE ${seat}`,
    ).bind(key),
    db.prepare(
      `SELECT e.weapon, COUNT(*) AS kills
       FROM match_players p
       JOIN match_events e ON e.match_id = p.match_id AND e.cause = p.player_index
       WHERE ${seat} AND e.type = 'kill' AND e.effect >= 0 AND e.effect <> p.player_index
         AND e.weapon IS NOT NULL
       GROUP BY e.weapon ORDER BY kills DESC LIMIT 5`,
    ).bind(key),
  ]);
  const t = (totals.results[0] ?? {}) as Row;
  const n = (v: unknown) => (typeof v === "number" ? v : 0);
  return {
    matches: n(t.matches),
    completed: n(t.completed),
    wins: n(t.wins),
    losses: n(t.losses),
    draws: n(t.draws),
    kills: n(t.kills),
    bot_kills: n(t.bot_kills),
    assists: n(t.assists),
    deaths: n(t.deaths),
    suicides: n(t.suicides),
    captures: n(t.captures),
    last_played: (t.last_played as string) ?? null,
    weapons: (weapons.results as Row[]).map((w) => ({ weapon: w.weapon as string, kills: n(w.kills) })),
  };
}

// ── Writes ────────────────────────────────────────────────────────────

/**
 * The statements that store a report, all in one batch. Seats and events go
 * in through json_each, one statement each however many there are: D1
 * counts every statement against a request's query budget.
 */
function reportStatements(db: Db, id: string, userId: string, body: MatchReport) {
  const { place, outcome, winner } = standings(body);
  const { started, ended } = matchTimes(body.started_at, body.duration_ms);
  const teamScores = body.team_game
    ? body.team_scores ?? { red: sum(body.players, "red"), blue: sum(body.players, "blue") }
    : null;
  // Legacy hosts sent just the incidents (see migration 0034). Prefer a
  // supplied tally, including zero after a seat changed hands. The event
  // log can also reach its cap before the end of the match.
  const legacyAssists = new Map<number, number>();
  if (body.players.some((p) => p.assists === undefined)) {
    for (const e of body.events) {
      if (e.type === "assist" && e.cause >= 0 && e.effect >= 0 && e.cause !== e.effect) {
        legacyAssists.set(e.cause, (legacyAssists.get(e.cause) ?? 0) + 1);
      }
    }
  }
  // The scoreboard counts a kill on a bot like any other. A bot has no seat
  // here, so the log names no victim for it: whatever the logged kills on
  // players leave over is bots (migration 0037, which filled in older matches
  // the same way). A kill the log does not show was on nobody we can name, so
  // it counts as one too.
  const onPlayers = new Map<number, number>();
  for (const e of body.events) {
    if (e.type === "kill" && e.cause >= 0 && e.effect >= 0 && e.cause !== e.effect) {
      onPlayers.set(e.cause, (onPlayers.get(e.cause) ?? 0) + 1);
    }
  }
  const seats = body.players.map((p) => ({
    index: p.index,
    name: p.name,
    team: body.team_game ? p.team ?? null : null,
    score: p.score,
    kills: p.kills,
    bot_kills: Math.max(0, p.kills - (onPlayers.get(p.index) ?? 0)),
    assists: p.assists ?? legacyAssists.get(p.index) ?? 0,
    deaths: p.deaths,
    suicides: p.suicides,
    captures: p.captures,
    place: place.get(p.index),
    outcome: outcome.get(p.index),
    left: p.left ? 1 : 0,
    host: p.index === body.host_index ? 1 : 0,
  }));
  const events = body.events.map((e) => ({
    t: e.t_ms,
    type: e.type,
    c: e.cause,
    e: e.effect,
    v: e.value ?? null,
    w: e.weapon ?? null,
    m: e.modifier ?? null,
    cp: e.cause_pos ?? null,
    ep: e.effect_pos ?? null,
  }));
  return [
    db.prepare(
      `INSERT INTO matches (id, host_match_id, reporter_user_id, lobby_id, map_code, game_type, team_game,
         score_to_win, started_at, ended_at, duration_ms, end_reason, red_score, blue_score, winner,
         player_count, event_count, client_version)
       VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?17, ?18)`,
    ).bind(
      id,
      body.host_match_id,
      userId,
      body.lobby_id,
      body.map_code,
      body.game_type,
      body.team_game ? 1 : 0,
      body.score_to_win ?? null,
      started,
      ended,
      body.duration_ms,
      body.end_reason,
      teamScores?.red ?? null,
      teamScores?.blue ?? null,
      winner,
      body.players.length,
      body.events.length,
      body.client_version ?? null,
    ),
    db.prepare(
      `INSERT INTO match_players (match_id, player_index, name, team, score, kills, bot_kills, assists, deaths,
         suicides, captures, place, outcome, left_early, is_host, user_id)
       SELECT ?1, json_extract(s.value, '$.index'), json_extract(s.value, '$.name'),
              json_extract(s.value, '$.team'), json_extract(s.value, '$.score'),
              json_extract(s.value, '$.kills'), json_extract(s.value, '$.bot_kills'),
              json_extract(s.value, '$.assists'), json_extract(s.value, '$.deaths'),
              json_extract(s.value, '$.suicides'), json_extract(s.value, '$.captures'),
              json_extract(s.value, '$.place'), json_extract(s.value, '$.outcome'),
              json_extract(s.value, '$.left'), json_extract(s.value, '$.host'),
              CASE json_extract(s.value, '$.host') WHEN 1 THEN ?2 END
       FROM json_each(?3) s`,
    ).bind(id, userId, JSON.stringify(seats)),
    db.prepare(
      `INSERT INTO match_events (match_id, seq, t_ms, type, cause, effect, value, weapon, modifier,
         cause_x, cause_y, cause_z, effect_x, effect_y, effect_z)
       SELECT ?1, CAST(e.key AS INTEGER), json_extract(e.value, '$.t'), json_extract(e.value, '$.type'),
              json_extract(e.value, '$.c'), json_extract(e.value, '$.e'), json_extract(e.value, '$.v'),
              json_extract(e.value, '$.w'), json_extract(e.value, '$.m'),
              json_extract(e.value, '$.cp[0]'), json_extract(e.value, '$.cp[1]'), json_extract(e.value, '$.cp[2]'),
              json_extract(e.value, '$.ep[0]'), json_extract(e.value, '$.ep[1]'), json_extract(e.value, '$.ep[2]')
       FROM json_each(?2) e`,
    ).bind(id, JSON.stringify(events)),
    // Claims that came first. A seat is one account's, and an account has
    // one seat in a match.
    db.prepare(
      `UPDATE match_players
       SET user_id = (SELECT c.user_id FROM match_claims c
                      WHERE c.host_match_id = ?2 AND c.player_index = match_players.player_index)
       WHERE match_id = ?1 AND user_id IS NULL
         AND EXISTS (SELECT 1 FROM match_claims c
                     WHERE c.host_match_id = ?2 AND c.player_index = match_players.player_index
                       AND c.name = match_players.name AND c.user_id <> ?3)`,
    ).bind(id, body.host_match_id, userId),
  ];
}

/**
 * The statements that store a chat log, all in one batch: the log's row, out
 * with the lines a previous send stored, in with these. Each statement is
 * guarded on the log being the caller's, so a race with another account's
 * first send writes nothing of the loser's.
 */
function chatStatements(db: Db, userId: string, body: MatchChatLog) {
  const started = body.started_at === undefined ? null : matchTimes(body.started_at, 0).started;
  const owned = `EXISTS (SELECT 1 FROM match_chat_logs WHERE host_match_id = ?1 AND reporter_user_id = ?2)`;
  const lines = body.lines.map((l) => ({
    t: l.t_ms,
    i: l.index,
    n: l.name,
    u: l.user_id || null,
    d: l.display || null,
    tm: l.team ?? null,
    ch: l.channel,
    x: l.text,
  }));
  const chunks: (typeof lines)[] = [];
  for (let i = 0; i < lines.length; i += CHAT_CHUNK) chunks.push(lines.slice(i, i + CHAT_CHUNK));
  return [
    db.prepare(
      `INSERT INTO match_chat_logs (host_match_id, reporter_user_id, map_code, started_at, line_count)
       VALUES (?1, ?2, ?3, ?4, ?5)
       ON CONFLICT (host_match_id) DO UPDATE SET
         map_code = COALESCE(excluded.map_code, map_code),
         started_at = COALESCE(excluded.started_at, started_at),
         line_count = excluded.line_count,
         received_at = datetime('now')
       WHERE reporter_user_id = excluded.reporter_user_id`,
    ).bind(body.host_match_id, userId, body.map_code ?? null, started, body.lines.length),
    db.prepare(`DELETE FROM match_chat_lines WHERE host_match_id = ?1 AND ${owned}`).bind(
      body.host_match_id,
      userId,
    ),
    ...chunks.map((chunk, n) =>
      db.prepare(
        `INSERT INTO match_chat_lines (host_match_id, seq, t_ms, player_index, name, user_id, display_name,
           team, channel, text)
         SELECT ?1, ?3 + CAST(l.key AS INTEGER), json_extract(l.value, '$.t'), json_extract(l.value, '$.i'),
                json_extract(l.value, '$.n'), json_extract(l.value, '$.u'), json_extract(l.value, '$.d'),
                json_extract(l.value, '$.tm'), json_extract(l.value, '$.ch'), json_extract(l.value, '$.x')
         FROM json_each(?4) l
         WHERE ${owned}`,
      ).bind(body.host_match_id, userId, n * CHAT_CHUNK, JSON.stringify(chunk)),
    ),
  ];
}

/** A match's chat log, as moderators read it; null when none was sent. */
export async function getMatchChat(db: Db, hostMatchId: string): Promise<MatchChatTranscript | null> {
  const [head, lines] = await db.batch([
    db.prepare(
      `SELECT l.*, u.id AS u_id, u.display_name AS u_display_name, u.discord_username AS u_username,
              u.discord_avatar AS u_avatar
       FROM match_chat_logs l
       LEFT JOIN users u ON u.id = l.reporter_user_id
       WHERE l.host_match_id = ?1`,
    ).bind(hostMatchId),
    db.prepare(`SELECT * FROM match_chat_lines WHERE host_match_id = ?1 ORDER BY seq`).bind(hostMatchId),
  ]);
  const row = head.results[0] as Row | undefined;
  if (!row) return null;
  return {
    host_match_id: row.host_match_id as string,
    map_code: (row.map_code as string) ?? null,
    started_at: (row.started_at as string) ?? null,
    received_at: row.received_at as string,
    reporter: linkedUser(row),
    lines: (lines.results as Row[]).map((r) => ({
      seq: r.seq as number,
      t_ms: r.t_ms as number,
      index: r.player_index as number,
      name: r.name as string,
      user_id: (r.user_id as string) ?? null,
      display_name: (r.display_name as string) ?? null,
      team: (r.team as "red" | "blue" | null) ?? null,
      channel: r.channel as "all" | "team",
      text: r.text as string,
    })),
  };
}

export function registerMatchRoutes(app: OpenAPIHono<ApiEnv>) {
  // ── Report ──────────────────────────────────────────────────────────

  app.openapi(
    createRoute({
      method: "post",
      path: "/matches",
      tags: ["matches"],
      summary: "Report a public match the caller hosted",
      description:
        "The host's game sends this when a public match ends: the standings and every incident " +
        "the simulation raised, in order, with positions. `host_match_id` is the host's own id " +
        "for the match, which its fireteam's games cite to claim their seats; reporting the same " +
        "one again is a no-op. Needs the `lobbies:write` scope.",
      request: { body: { content: { "application/json": { schema: MatchReportSchema } } } },
      responses: {
        201: {
          description: "Recorded.",
          content: { "application/json": { schema: z.object({ id: z.string(), duplicate: z.boolean() }) } },
        },
        200: {
          description: "Already recorded from this account.",
          content: { "application/json": { schema: z.object({ id: z.string(), duplicate: z.boolean() }) } },
        },
        400: { description: "Invalid report.", content: { "application/json": { schema: ErrorSchema } } },
        401: { description: "Not signed in.", content: { "application/json": { schema: ErrorSchema } } },
        403: { description: "Missing scope, or not this listing's host.", content: { "application/json": { schema: ErrorSchema } } },
        409: { description: "That match id is another account's.", content: { "application/json": { schema: ErrorSchema } } },
        429: { description: "Too many reports.", content: { "application/json": { schema: ErrorSchema } } },
      },
    }),
    async (c) => {
      const auth = await requireScoped(c, "lobbies:write", "match_report", 60);
      const body = c.req.valid("json");
      const indices = new Set(body.players.map((p) => p.index));
      if (indices.size !== body.players.length) {
        return c.json({ error: "validation", message: "players: an index appears twice" }, 400);
      }
      const existing = await c.env.DB.prepare(
        `SELECT id, reporter_user_id FROM matches WHERE host_match_id = ?1`,
      )
        .bind(body.host_match_id)
        .first<{ id: string; reporter_user_id: string }>();
      if (existing) {
        if (existing.reporter_user_id !== auth.user.id) return c.json({ error: "conflict" }, 409);
        return c.json({ id: existing.id, duplicate: true }, 200);
      }
      // A listing still up must be the caller's. One already swept proves
      // nothing either way.
      const lobby = await c.env.DB.prepare(`SELECT host_user_id, unlisted FROM lobbies WHERE id = ?1`)
        .bind(body.lobby_id)
        .first<{ host_user_id: string; unlisted: number }>();
      if (lobby && lobby.host_user_id !== auth.user.id) {
        return c.json({ error: "forbidden", message: "Not this listing's host." }, 403);
      }
      // A private game with a join code has a row too, and stays out of the
      // public history whatever its host's game sends.
      if (lobby && lobby.unlisted === 1) {
        return c.json({ error: "forbidden", message: "A private game's matches are not public." }, 403);
      }
      const id = crypto.randomUUID();
      await c.env.DB.batch(reportStatements(c.env.DB, id, auth.user.id, body));
      return c.json({ id, duplicate: false }, 201);
    },
  );

  // ── Claim a seat ────────────────────────────────────────────────────

  app.openapi(
    createRoute({
      method: "post",
      path: "/matches/claims",
      tags: ["matches"],
      summary: "Claim the caller's seat in a public match",
      description:
        "A participant's game sends this when the host tells it the match's id, so the seat it " +
        "played in links to the caller's account. The match may not be reported yet: the claim " +
        "waits for it. It links only a seat of the claimed name. Needs the `lobbies:write` scope.",
      request: { body: { content: { "application/json": { schema: MatchClaimSchema } } } },
      responses: {
        200: {
          description: "Claimed; `linked` once the match is reported and the seat matched.",
          content: { "application/json": { schema: z.object({ linked: z.boolean() }) } },
        },
        409: { description: "Someone else claimed that seat.", content: { "application/json": { schema: ErrorSchema } } },
      },
    }),
    async (c) => {
      const auth = await requireScoped(c, "lobbies:write", "match_claim", 240);
      const body = c.req.valid("json");
      const db = c.env.DB;
      const [, , held, link] = await db.batch([
        // An account claims one seat: a newer claim replaces its own older
        // one, so a game that first cited a stale seat can correct it.
        db.prepare(
          `DELETE FROM match_claims WHERE host_match_id = ?1 AND user_id = ?2 AND player_index <> ?3`,
        ).bind(body.host_match_id, auth.user.id, body.player_index),
        db.prepare(
          `INSERT OR IGNORE INTO match_claims (host_match_id, player_index, user_id, name)
           VALUES (?1, ?2, ?3, ?4)`,
        ).bind(body.host_match_id, body.player_index, auth.user.id, body.name),
        db.prepare(
          `SELECT user_id FROM match_claims WHERE host_match_id = ?1 AND player_index = ?2`,
        ).bind(body.host_match_id, body.player_index),
        db.prepare(
          `UPDATE match_players SET user_id = ?3
           WHERE match_id = (SELECT id FROM matches WHERE host_match_id = ?1)
             AND player_index = ?2 AND name = ?4 AND user_id IS NULL
             AND EXISTS (SELECT 1 FROM match_claims c
                         WHERE c.host_match_id = ?1 AND c.player_index = ?2 AND c.user_id = ?3)
             AND NOT EXISTS (SELECT 1 FROM match_players o
                             WHERE o.match_id = match_players.match_id AND o.user_id = ?3)`,
        ).bind(body.host_match_id, body.player_index, auth.user.id, body.name),
      ]);
      const owner = (held.results[0] as { user_id?: string } | undefined)?.user_id;
      if (owner !== auth.user.id) return c.json({ error: "seat_claimed" }, 409);
      // Claims for matches never reported (a private game, a host that
      // never came back) go after a month.
      c.executionCtx.waitUntil(
        db.prepare(
          `DELETE FROM match_claims WHERE created_at < datetime('now', '-30 days')
             AND host_match_id NOT IN (SELECT host_match_id FROM matches)`,
        ).run() as unknown as Promise<unknown>,
      );
      return c.json({ linked: (link.meta?.changes ?? 0) > 0 }, 200);
    },
  );

  // ── Chat log ────────────────────────────────────────────────────────

  app.openapi(
    createRoute({
      method: "post",
      path: "/matches/chat",
      tags: ["matches"],
      summary: "Send the chat log of a match the caller hosted",
      description:
        "The host's game records every chat line its match carried and sends the whole log, at " +
        "checkpoints during the match and once more at the end; each send replaces the last. " +
        "`host_match_id` is the host's own id for the match, as POST /matches takes it, but the " +
        "match need not be reported: a private game's chat is kept too. A reported public match " +
        "shows its chat on its match page (GET /matches/{id}); otherwise only moderators read it " +
        "(GET /moderation/match-chat/{host_match_id}), to judge reports filed from the match. " +
        "Needs the `lobbies:write` scope.",
      request: { body: { content: { "application/json": { schema: MatchChatLogSchema } } } },
      responses: {
        201: {
          description: "Recorded.",
          content: { "application/json": { schema: z.object({ host_match_id: z.string(), lines: z.number() }) } },
        },
        200: {
          description: "Replaced the log this account sent before.",
          content: { "application/json": { schema: z.object({ host_match_id: z.string(), lines: z.number() }) } },
        },
        400: { description: "Invalid log.", content: { "application/json": { schema: ErrorSchema } } },
        401: { description: "Not signed in.", content: { "application/json": { schema: ErrorSchema } } },
        403: { description: "Missing scope.", content: { "application/json": { schema: ErrorSchema } } },
        409: { description: "That match id is another account's.", content: { "application/json": { schema: ErrorSchema } } },
        429: { description: "Too many sends.", content: { "application/json": { schema: ErrorSchema } } },
      },
    }),
    async (c) => {
      // A host sends a match's log several times (checkpoints, then the
      // end), and a client retries a 429 until it lands, so the budget sits
      // well above a long session of matches rather than at the report's.
      const auth = await requireScoped(c, "lobbies:write", "match_chat", 600);
      const body = c.req.valid("json");
      const existing = await c.env.DB.prepare(
        `SELECT reporter_user_id FROM match_chat_logs WHERE host_match_id = ?1`,
      )
        .bind(body.host_match_id)
        .first<{ reporter_user_id: string }>();
      if (existing && existing.reporter_user_id !== auth.user.id) return c.json({ error: "conflict" }, 409);
      await c.env.DB.batch(chatStatements(c.env.DB, auth.user.id, body));
      return c.json({ host_match_id: body.host_match_id, lines: body.lines.length }, existing ? 200 : 201);
    },
  );

  app.openapi(
    createRoute({
      method: "get",
      path: "/moderation/match-chat/{host_match_id}",
      tags: ["moderation"],
      summary: "A match's chat log (moderators)",
      description:
        "Every line the host's game sent for the match, in order, with the hub account the host " +
        "resolved for each sender when it had one. What a log says is the host's word.",
      request: { params: z.object({ host_match_id: HOST_MATCH_ID }) },
      responses: {
        200: { description: "The log.", content: { "application/json": { schema: MatchChatTranscriptSchema } } },
        400: { description: "Not a match id.", content: { "application/json": { schema: ErrorSchema } } },
        401: { description: "Not signed in.", content: { "application/json": { schema: ErrorSchema } } },
        403: { description: "Moderators only.", content: { "application/json": { schema: ErrorSchema } } },
        404: { description: "No log for that match.", content: { "application/json": { schema: ErrorSchema } } },
      },
    }),
    async (c) => {
      await requireModerator(c);
      const log = await getMatchChat(c.env.DB, c.req.valid("param").host_match_id);
      if (!log) return c.json({ error: "not_found" }, 404);
      return c.json(log, 200);
    },
  );

  // ── Browse ──────────────────────────────────────────────────────────

  app.openapi(
    createRoute({
      method: "get",
      path: "/matches",
      tags: ["matches"],
      summary: "Recent public matches: by map, game type, player or account",
      request: {
        query: z.object({
          map: MAP_CODE.optional(),
          game_type: GAME_TYPE.optional(),
          player: PLAYER_NAME.optional().openapi({ description: "The name the game gave a player." }),
          user: z.string().max(64).optional().openapi({ description: "A hub account id." }),
          before: z.string().max(32).optional().openapi({ description: "`next` from the previous page." }),
          limit: z.coerce.number().int().min(1).max(50).optional(),
          real: z
            .enum(["0", "1"])
            .optional()
            .transform((v) => v === "1")
            .openapi({ description: "1: only matches with two or more players where someone scored or killed." }),
        }),
      },
      responses: {
        200: {
          description: "Newest first.",
          content: {
            "application/json": {
              schema: z.object({ matches: z.array(MatchSummarySchema), next: z.string().nullable() }),
            },
          },
        },
      },
    }),
    async (c) => c.json(await listMatches(c.env.DB, c.req.valid("query")), 200),
  );

  app.openapi(
    createRoute({
      method: "get",
      path: "/matches/{id}",
      tags: ["matches"],
      summary: "One match: standings, every event and the chat, in order",
      request: { params: z.object({ id: z.string() }) },
      responses: {
        200: { description: "The match.", content: { "application/json": { schema: MatchDetailSchema } } },
        404: { description: "No such match.", content: { "application/json": { schema: ErrorSchema } } },
      },
    }),
    async (c) => {
      const match = await getMatch(c.env.DB, c.req.valid("param").id);
      if (!match) return c.json({ error: "not_found" }, 404);
      return c.json(match, 200);
    },
  );

  app.openapi(
    createRoute({
      method: "get",
      path: "/players/{name}/stats",
      tags: ["matches"],
      summary: "A player's totals across public matches, by in-game name",
      request: { params: z.object({ name: PLAYER_NAME }) },
      responses: {
        200: { description: "Totals.", content: { "application/json": { schema: PlayerTotalsSchema } } },
      },
    }),
    async (c) => c.json(await playerTotals(c.env.DB, { name: c.req.valid("param").name }), 200),
  );

  app.openapi(
    createRoute({
      method: "get",
      path: "/users/{id}/match-stats",
      tags: ["matches"],
      summary: "An account's totals across the public matches it is linked to",
      request: { params: z.object({ id: z.string() }) },
      responses: {
        200: { description: "Totals.", content: { "application/json": { schema: PlayerTotalsSchema } } },
      },
    }),
    async (c) => c.json(await playerTotals(c.env.DB, { user: c.req.valid("param").id }), 200),
  );
}
