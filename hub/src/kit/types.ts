/**
 * The wire shapes of the MJOLNIR Hub API v1.
 *
 * Hand-mirrored from hub/src/lib/api/schemas.ts, which is the single source
 * of truth — those zod schemas generate the published OpenAPI document, and
 * these types must agree with them. The hub's own typecheck catches drift:
 * the API handlers and these types meet in the shared UI components.
 */

import type { ProfileLink, ProfileLinksPatch } from "./profile";

export type ModType = "content" | "script" | "native";
export type ModSort = "newest" | "downloads" | "rating";
export type ReleaseChannel = "stable" | "beta";
export type ReleaseStatus = "pending" | "scanning" | "published" | "rejected" | "yanked";

export interface Mod {
  id: string;
  slug: string;
  name: string;
  summary: string | null;
  type: ModType;
  category: string;
  license: string | null;
  nsfw: boolean;
  download_count: number;
  view_count: number;
  rating_count: number;
  rating_mean: number | null;
  author: string;
  /** The owner's user id, for linking to their profile. */
  owner_id: string;
  /** Discord CDN avatar of the owner, when they have one. */
  author_avatar: string | null;
  /** The first approved still in the gallery (a hub-relative URL), for the card. */
  cover_url: string | null;
  /** The map's three-character codename, when the mod is a map pack. */
  map_code: string | null;
  created_at: string;
  updated_at: string;
}

export interface ModDetail extends Mod {
  description_md: string | null;
}

export interface ModList {
  mods: Mod[];
  next_cursor: string | null;
}

export interface ModListQuery {
  q?: string;
  category?: string;
  type?: ModType;
  sort?: ModSort;
  cursor?: string;
  limit?: number;
  /** true: only map packs; false: everything but them; absent: both. */
  map?: boolean;
  /** Only mods with a published Forge pack inventory. */
  forge?: boolean;
}

export interface Release {
  id: string;
  mod_id: string;
  version: string;
  channel: ReleaseChannel;
  changelog_md: string | null;
  file_size: number | null;
  sha256: string | null;
  /** Ed25519 over the release's sha256, base64, for signed releases. */
  signature: string | null;
  build_min: string | null;
  build_max: string | null;
  download_count: number;
  created_at: string;
  /** Account that created this release; null predates attribution. */
  published_by?: string | null;
  published_by_username?: string | null;
  /** Author signing-key fingerprint that verified at publish, if any. */
  signer_fingerprint?: string | null;
  /** The author's signing key has been revoked since publish. */
  signer_key_revoked?: boolean;
  /** Launcher features this release needs (`local-chunk-numbers`); empty for none. */
  requires?: string[];
}

export interface ScanFinding {
  level: "error" | "warning";
  code: string;
  message: string;
}

export interface ForgeBlock {
  id: string;
  name: string;
  tag: string;
  category: string;
  dimensions_m: [number, number, number];
  snap_m?: number;
  light?: { offset_m: [number, number, number]; color_rgb: [number, number, number]; intensity_cd: number; radius_m: number } | null;
  lift?: { offset_m: [number, number, number]; size_m: [number, number, number]; direction: [number, number, number]; acceleration_m_s2: number; max_speed_m_s: number; negates_gravity: boolean } | null;
  door?: { travel_m: number; speed_m_s: number; trigger_size_m: [number, number, number]; hold_open_s: number } | null;
  surfaces?: { slot: number; profile: "glass_cyan" | "teleporter_green" }[] | null;
}

export interface ForgePack {
  schema_version: 1;
  id: string;
  blocks: ForgeBlock[];
}

export interface ReleaseForgePack {
  release_id: string;
  slug: string;
  version: string;
  sha256: string | null;
  forge_pack: ForgePack;
  deps: { slug: string; range: string }[];
}

export interface ReleaseStatusDetail {
  id: string;
  mod_id: string;
  version: string;
  status: ReleaseStatus;
  sha256: string | null;
  signature: string | null;
  file_size: number | null;
  chunk_count: number;
  findings: ScanFinding[];
  /** Why a moderator rejected it, until it is next scanned. */
  review_reason?: string | null;
  created_at: string;
  /** Account that created this release; null predates attribution. */
  published_by?: string | null;
  published_by_username?: string | null;
  /** Author-signature fingerprint that verified at publish, if any. */
  signer_fingerprint?: string | null;
  /** The signing key has been revoked since this release published. */
  signer_key_revoked?: boolean;
  /** Launcher features this release needs (`local-chunk-numbers`); empty for none. */
  requires?: string[];
}

export type MediaStatus = "pending" | "approved" | "rejected";

/**
 * What a gallery hangs off: a community mod, or one of the first-party tools
 * on /tools. The two differ in who may add to them — anyone signed in for a
 * mod, moderators only for a tool — but in nothing else, so every media path
 * below takes this rather than a bare slug.
 */
export interface MediaOwner {
  type: "mod" | "tool";
  slug: string;
}

export interface Media {
  id: string;
  /** Set for a mod's gallery; null for a tool's. */
  mod_id: string | null;
  /** Set for a tool's gallery; null for a mod's. */
  tool_slug: string | null;
  url: string;
  kind: "screenshot" | "thumbnail" | "video";
  alt_text: string;
  /** Moderation state; listings only carry non-approved items for their uploader. */
  status: MediaStatus;
  view_count: number;
  /** Display name of whoever submitted this item. */
  uploader: string | null;
  /** The submitter's user id, for deciding whose items carry controls. */
  uploader_id: string;
  width: number | null;
  height: number | null;
  position: number;
  created_at: string;
}

/** A gallery submission as the moderation queue lists it. */
export interface QueuedMedia {
  id: string;
  url: string;
  kind: "screenshot" | "thumbnail" | "video";
  alt_text: string;
  status: MediaStatus;
  file_size: number | null;
  uploader: string;
  /** What it was submitted to, and where that lives on the site. */
  owner: MediaOwner;
  owner_name: string;
  created_at: string;
}

/** A hidden mod as the moderation queue lists it. */
export interface HiddenMod {
  id: string;
  slug: string;
  name: string;
  owner: string;
  /** Distinct accounts currently holding open reports against it. */
  open_reporters: number;
  hidden_at: string;
}

export interface Report {
  id: string;
  reporter: string;
  subject_type: string;
  subject_id: string;
  reason: string;
  detail: string | null;
  status: "open" | "resolved" | "dismissed";
  created_at: string;
}

export interface Review {
  author: string;
  /** The reviewer's user id, for linking to their profile. */
  author_id: string;
  author_avatar: string | null;
  score: number;
  review_md: string;
  created_at: string;
}

export interface RatingSummary {
  count: number;
  mean: number | null;
  distribution: Record<string, number>;
  mine: number | null;
  reviews: Review[];
}

export interface Comment {
  id: string;
  mod_id: string;
  parent_id: string | null;
  author: string | null;
  author_id: string | null;
  author_avatar: string | null;
  body_md: string | null;
  deleted: boolean;
  created_at: string;
}

export interface User {
  id: string;
  username: string;
  display_name: string | null;
  avatar_url: string | null;
  role: "user" | "moderator" | "admin";
  created_at: string;
}

/**
 * What one account has done here, as a public profile reports it.
 *
 * The `_received` figures are what their published work drew; the rest is
 * what they did. `mods_downloaded` only counts downloads made while signed
 * in, and only since attribution shipped, so it reads low by design.
 */
export interface UserStats {
  mods_published: number;
  downloads_received: number;
  views_received: number;
  ratings_received: number;
  /** Rating-count-weighted mean across their published mods. */
  rating_mean: number | null;
  mods_downloaded: number;
  ratings_given: number;
  comments_posted: number;
  media_contributed: number;
  /** Player reports against them a moderator has not dismissed. */
  player_reports: number;
}

/** What someone wrote on their own profile (profile.ts has the rules). */
export interface ProfileAbout {
  bio: string | null;
  links: ProfileLink[];
}

/** An edit to it. Anything left out stays as it is. */
export interface ProfileAboutPatch {
  bio?: string | null;
  links?: ProfileLinksPatch;
}

export interface UserProfile {
  user: User & { trust_level: number } & ProfileAbout;
  stats: UserStats;
  /** Their published mods, newest first. */
  mods: Mod[];
}

/** An account as the admin user directory lists it. Admin-only. */
export interface AdminUser {
  id: string;
  discord_id: string;
  discord_username: string;
  display_name: string | null;
  avatar_url: string | null;
  role: "user" | "moderator" | "admin";
  trust_level: number;
  created_at: string;
  banned_at: string | null;
}

export interface AdminUserList {
  users: AdminUser[];
  /** How many accounts match, beyond the page returned. */
  total: number;
}

/** Crash reports from the launcher sharing one signature and build. Admin-only. */
export interface CrashSignature {
  signature: string;
  build_version: string;
  /** "Crash", "Assert", "GPUCrash", ... */
  crash_type: string;
  /** Where it crashed: `MODULE+0xOFFSET (0xCODE)`, or the assert's message. */
  fault: string;
  reports: number;
  players: number;
  /** Full dumps held. */
  dumps: number;
  maps: string[];
  first_seen: string;
  last_seen: string;
}

/**
 * stat unit's split of a bench frame in ms, a mean over a condition's turns.
 * Game includes the game thread's wait for the GPU; the `_cp` figures are
 * critical paths, without waits. Draw is the render thread.
 */
export interface BenchTimes {
  game?: number;
  game_cp?: number;
  draw?: number;
  draw_cp?: number;
  rhit?: number;
  gpu?: number;
}

/** Where a bench held the camera: world position in cm, pitch and yaw in degrees. */
export interface BenchView {
  x: number;
  y: number;
  z: number;
  pitch: number;
  yaw: number;
}

/** One player's /bench run (docs/performance.md). Admin-only. */
export interface BenchReport {
  id: string;
  user: { id: string; name: string };
  map_code: string;
  /** "foliage" or "cvar". */
  kind: string;
  label: string;
  gpu_name: string | null;
  gpu_score: number | null;
  cpu: string | null;
  cpu_threads: number | null;
  viewport_w: number | null;
  viewport_h: number | null;
  window_mode: string | null;
  vsync: boolean;
  fps_limit: number | null;
  screen_percentage: number | null;
  /** sg.<name>Quality levels, 0 (Low) to 3 (Epic). */
  sg: Record<string, number>;
  seconds_in_world: number | null;
  base_ms: number;
  base_min_ms: number | null;
  base_max_ms: number | null;
  results: { name: string; ms: number; times?: BenchTimes | null }[];
  /** stat unit's split of the base frame; null from clients before MJOLNIRHud 0.11.0. */
  base_times: BenchTimes | null;
  /** The held camera; null from clients before MJOLNIRHud 0.11.0. */
  view: BenchView | null;
  /** "no foliage" less the base: negative, the frame time the foliage costs. */
  foliage_delta_ms: number | null;
  client_version: string | null;
  created_at: string;
}

/** Foliage benches averaged over one GPU, map, height drawn and foliage quality. Admin-only. */
export interface BenchSummaryRow {
  gpu_name: string | null;
  map_code: string;
  viewport_h: number | null;
  foliage_quality: number | null;
  reports: number;
  base_ms: number;
  foliage_delta_ms: number | null;
}

/** One player's report of one crash. Admin-only. */
export interface CrashReport {
  id: string;
  crash_id: string;
  user: { id: string; name: string };
  crash_type: string;
  fault: string;
  error_message: string | null;
  crashed_at: string;
  seconds_since_start: number | null;
  mode: string | null;
  map: string | null;
  role: string | null;
  launcher_version: string | null;
  /** Size of the stored bundle; null until it is uploaded. */
  bundle_bytes: number | null;
  /** The dump's size on the player's disk, unzipped. */
  dump_bytes: number | null;
  dump_zip_bytes: number | null;
  has_bundle: boolean;
  has_dump: boolean;
  /** The hub asked this report for its full dump. */
  dump_wanted: boolean;
  created_at: string;
}

/** Developer logs one player sent from the launcher. Admin-only. */
export interface LogReport {
  id: string;
  user: { id: string; name: string; username: string };
  /** The player's own words: what happened, and roughly when. */
  note: string | null;
  launcher_version: string | null;
  file_count: number;
  /** The files' bytes before zipping. */
  raw_bytes: number | null;
  /** The sender's offset from UTC in minutes, east positive: their logs are local time. */
  utc_offset_minutes: number | null;
  /** The sender's clock when sending, as they read it. */
  sent_local: string | null;
  /** Size of the stored zip; null until it is uploaded. */
  bundle_bytes: number | null;
  has_bundle: boolean;
  created_at: string;
}

/** One field edit as a release's changes.json declares it. */
export interface DeclaredField {
  field: string;
  /** The shipped value at export time, when it resolved. */
  before?: string | null;
  value: string;
}

export interface DeclaredTag {
  group: string;
  tag: string;
  fields: DeclaredField[];
}

export interface DeclaredTexture {
  path: string;
  bytes?: number;
}

export interface DeclaredScript {
  group: string;
  tag: string;
}

/** The declared change list a release archive carried. */
export interface DeclaredChanges {
  schema_version: 1;
  tags: DeclaredTag[];
  textures: DeclaredTexture[];
  scripts: DeclaredScript[];
}

export interface ReleaseChanges {
  release_id: string;
  version: string;
  /** Chunks the uploaded containers actually claim — measured, not declared. */
  chunk_count: number;
  /** Null when the archive predates the transparency format. */
  changes: DeclaredChanges | null;
}

export interface ConflictPair {
  a: string;
  b: string;
  shared_chunks: number;
  sample_chunk_ids: string[];
}

/** A hub account as multiplayer shows it (docs/player_identity.md). */
export interface Player {
  id: string;
  /** Display name, or the Discord username. */
  name: string;
  username: string;
  avatar_url: string | null;
  /** The avatar through the hub, below /api/v1, for the game. */
  avatar_path: string;
}

export type PlayerReportReason =
  | "cheating"
  | "betraying"
  | "harassment"
  | "griefing"
  | "quitting"
  | "name"
  | "other";

export interface MatchmakingBan {
  reason: string;
  created_at: string;
  /** Null for a permanent ban. */
  expires_at: string | null;
}

export interface PlayerReport {
  id: string;
  reporter: Player;
  reason: PlayerReportReason;
  detail: string | null;
  /** The name the reporter saw in game. */
  subject_name: string | null;
  host_match_id: string | null;
  /** The hub's match, once the host reported it. */
  match_id: string | null;
  /** Null when the match is not on the hub. */
  reporter_in_match: boolean | null;
  subject_in_match: boolean | null;
  /** Lines in the match's chat log, when the host's game sent one. */
  chat_lines: number | null;
  status: "open" | "upheld" | "dismissed";
  decided_by: string | null;
  decided_at: string | null;
  decision_note: string | null;
  created_at: string;
}

/** A reported player as the moderation queue groups it. */
export interface ReportedPlayer {
  player: Player;
  open_reports: number;
  voice_blocks: number;
  /** The public count: every report not dismissed. */
  counted_reports: number;
  ban: MatchmakingBan | null;
  reports: PlayerReport[];
}

/** Moderator-only aggregate. No list of listeners is exposed. */
export interface VoiceBlockCount {
  player: Player;
  voice_blocks: number;
}

/** One chat line as the host's game recorded it. */
export interface MatchChatLine {
  seq: number;
  /** Milliseconds into the match. */
  t_ms: number;
  /** The sender's player index; -1 for a line no player sent. */
  index: number;
  /** The sender's in-game (Steam or Xbox) name. */
  name: string;
  /** The hub account the host's game resolved for the sender. */
  user_id: string | null;
  display_name: string | null;
  team: "red" | "blue" | null;
  channel: "all" | "team";
  text: string;
}

/** A match's chat log. Moderators only. */
export interface MatchChatLog {
  host_match_id: string;
  map_code: string | null;
  started_at: string | null;
  received_at: string;
  /** The host whose game sent it. */
  reporter: { id: string; name: string; avatar_url: string | null } | null;
  lines: MatchChatLine[];
}

export interface BannedPlayer {
  id: string;
  player: Player;
  reason: string;
  banned_by: string | null;
  created_at: string;
  expires_at: string | null;
}

export type ReportSubject = "mod" | "release" | "comment" | "media" | "user";
export type ReportReason = "malware" | "stolen" | "broken" | "nsfw" | "spam" | "other";

// ── Looks ─────────────────────────────────────────────────────────────

/** Tag names only (docs/armory.md); the game checks ownership of each piece. */
export interface LookDocument {
  schema_version: 1;
  /** `color` is the player's own over the set's, "#rrggbb" in lower case. */
  armor?: { set: string; helmet?: string; color?: string };
  /** Object tag to skin tag. */
  weapons?: Record<string, string>;
}

export type LookVisibility = "private" | "unlisted" | "public";
export type LookImageStatus = "none" | "pending" | "approved" | "rejected";
export type LookSort = "newest" | "liked" | "saved";

export interface LookSummary {
  id: string;
  /** What its link ends in, and what a player types in game. */
  code: string;
  name: string;
  description: string | null;
  owner: { id: string; name: string; avatar_url: string | null };
  visibility: LookVisibility;
  status: "published" | "hidden";
  /** Uses a helmet that is not the set's own. */
  extended: boolean;
  /** Hub-relative; null until a moderator approves it, except to its owner. */
  image_url: string | null;
  thumb_url: string | null;
  image_status: LookImageStatus;
  like_count: number;
  save_count: number;
  created_at: string;
  updated_at: string;
  published_at: string | null;
}

export interface Look extends LookSummary {
  look: LookDocument;
  remix_of: string | null;
  game_build: string | null;
  client_version: string | null;
  liked: boolean;
  share_url: string;
}

export interface LookList {
  looks: LookSummary[];
  next_cursor: string | null;
}

export interface LookQuery {
  q?: string;
  /** A skin tag. */
  item?: string;
  /** An object tag. */
  subject?: string;
  extended?: boolean;
  owner?: string;
  sort?: LookSort;
  limit?: number;
  cursor?: string;
}

export interface LookPatch {
  name?: string;
  description?: string | null;
  visibility?: LookVisibility;
  look?: LookDocument;
}

export type LookReportReason = "nsfw" | "name" | "broken" | "stolen" | "spam" | "other";
export type LookQueue = "images" | "hidden" | "reports";
export type LookAction = "approve_image" | "reject_image" | "hide" | "restore" | "remove" | "dismiss_reports";

/** A look as the moderation queue sees it. */
export interface QueuedLook {
  id: string;
  code: string;
  name: string;
  description: string | null;
  owner: { id: string; name: string };
  visibility: LookVisibility;
  status: "published" | "hidden";
  image_status: LookImageStatus;
  image_url: string | null;
  thumb_url: string | null;
  image_rev: string | null;
  thumb_rev: string | null;
  reports: { id: string; reporter: string; reason: LookReportReason; detail: string | null; created_at: string }[];
  updated_at: string;
}

/** What a device-pairing handshake hands back to a desktop client. */
export interface DeviceStart {
  device_code: string;
  user_code: string;
  verification_url: string;
  interval: number;
  expires_in: number;
}

export interface DevicePoll {
  status: "pending" | "approved" | "denied" | "expired";
  /** Present exactly once, on the poll that observes approval. */
  key?: string;
  user?: User;
}

// ── Maps and lobbies (docs/multiplayer_release_plan.md) ──────────────

export type MapSize = "small" | "medium" | "large";
/** classic: a converted stock Halo CE map; custom_edition: a converted
 *  Custom Edition map; original: made for Campaign Evolved. */
export type MapOrigin = "classic" | "custom_edition" | "original";
/** Which game a map comes from: halo1 is Halo CE, halo2 is Halo 2. */
export type MapGame = "halo1" | "halo2";
export type MapSort = "newest" | "downloads" | "rating" | "title";

/** A map in the catalog: an official classic or a community map. */
export interface MapListing {
  code: string;
  title: string;
  modes: string[];
  official: boolean;
  slug: string;
  summary: string | null;
  owner: string;
  /** Discord CDN avatar of the owner, when they have one. */
  owner_avatar: string | null;
  download_count: number;
  rating_count: number;
  rating_mean: number | null;
  /** The first approved screenshot in the map's gallery (a hub-relative URL). */
  cover_url: string | null;
  /** Catalog metadata; null where the map's author never said. */
  size: MapSize | null;
  players_min: number | null;
  players_max: number | null;
  vehicles: boolean | null;
  origin: MapOrigin | null;
  game: MapGame | null;
  /** When the map's mod was created. */
  created_at: string;
  /** The latest published release, the one to install. */
  release: {
    id: string;
    version: string;
    file_size: number | null;
    sha256: string | null;
    created_at: string;
    /** Launcher features the release needs. */
    requires?: string[];
  } | null;
}

/**
 * A catalog search. With no `sort` and no `limit` it is the full listing,
 * official first then by title; `players` keeps maps with no declared range.
 */
export interface MapQuery {
  q?: string;
  official?: boolean;
  mode?: string;
  size?: MapSize;
  vehicles?: boolean;
  origin?: MapOrigin;
  game?: MapGame;
  players?: number;
  sort?: MapSort;
  limit?: number;
  cursor?: string;
}

export interface MapList {
  maps: MapListing[];
  next_cursor: string | null;
}

/** A map's catalog metadata, as PATCH /maps/{code} sets and returns it. */
export interface MapMetadata {
  code: string;
  size: MapSize | null;
  players_min: number | null;
  players_max: number | null;
  vehicles: boolean | null;
  origin: MapOrigin | null;
  game: MapGame | null;
}

/** Fields to change: absent keeps a field, null clears it. */
export type MapMetadataPatch = Partial<Omit<MapMetadata, "code">>;

/** A community release waiting for a moderator. */
export interface QueuedRelease {
  release_id: string;
  state: "pending" | "approved" | "rejected";
  reason: string | null;
  mod_slug: string;
  mod_name: string;
  /** `draft` until its first release is approved; the mod's page 404s until then. */
  mod_status: "draft" | "published" | "hidden" | "removed";
  version: string;
  map_code: string | null;
  map_title: string | null;
  file_size: number | null;
  /** The scanned archive; pass it to `decideRelease` to pin a decision to it. */
  sha256: string | null;
  /** The `.bnk` members the scan saw. Null: the scan predates the record, so unknown. */
  banks: string[] | null;
  /** What the latest scan reported. */
  findings: ScanFinding[];
  uploader: string;
  created_at: string;
}

export type LobbyState = "open" | "in_game" | "full";

/** A game in the lobby browser. */
export interface Lobby {
  id: string;
  name: string;
  host: string;
  map_code: string;
  map_title: string | null;
  game_type: string;
  players: number;
  max_players: number;
  state: LobbyState;
  client_version: string;
  platform: string | null;
  colo: string | null;
  country: string | null;
  /** Estimated round trip from the caller in ms, or null without locations. */
  ping_ms: number | null;
  /** The host's game settings line, or null from a host without them. */
  settings: string | null;
  created_at: string;
}

/** A game found by its join code or id (GET /lobbies/{key}). */
export interface SharedLobby extends Lobby {
  /** A private game: in no listing, found only by its code. */
  unlisted: boolean;
  /** Its join code, or null on a game registered before codes. */
  code: string | null;
}

export interface LobbyQuery {
  map?: string;
  game_type?: string;
  version?: string;
  has_space?: boolean;
  max_ping?: number;
}

// ── Public match history (/api/v1/matches) ───────────────────────────

export type MatchOutcome = "win" | "loss" | "draw";
export type MatchEndReason = "round_over" | "game_over" | "abandoned";

export interface MatchLinkedUser {
  id: string;
  name: string;
  avatar_url: string | null;
}

export interface MatchPodiumSeat {
  index: number;
  name: string;
  team: "red" | "blue" | null;
  score: number;
  kills: number;
  deaths: number;
  place: number;
  outcome: MatchOutcome | null;
  user: MatchLinkedUser | null;
}

export interface MatchSummary {
  id: string;
  map_code: string;
  map_title: string | null;
  map_slug: string | null;
  map_cover_url: string | null;
  game_type: string;
  team_game: boolean;
  score_to_win: number | null;
  started_at: string;
  ended_at: string;
  duration_ms: number;
  end_reason: MatchEndReason;
  red_score: number | null;
  blue_score: number | null;
  winner: string | null;
  winner_name: string | null;
  winner_user: MatchLinkedUser | null;
  player_count: number;
  event_count: number;
  host: string;
  podium: MatchPodiumSeat[];
}

export interface MatchQuery {
  map?: string;
  game_type?: string;
  player?: string;
  user?: string;
  before?: string;
  limit?: number;
  /** Only matches with 2+ players where someone scored or killed. */
  real?: boolean;
}

export interface MatchList {
  matches: MatchSummary[];
  next: string | null;
}

/** The display names of the game types MJOLNIR's variants implement. */
export const GAME_TYPE_NAMES: Record<string, string> = {
  slayer: "Slayer",
  team_slayer: "Team Slayer",
  ctf: "Capture the Flag",
  koth: "King of the Hill",
  crazy_king: "Crazy King",
  team_koth: "Team King",
  oddball: "Oddball",
  team_oddball: "Team Oddball",
  juggernaut: "Juggernaut",
  stalker: "Stalker",
  reverse_tag: "Reverse Tag",
  race: "Race",
  team_race: "Team Race",
  rally: "Rally",
  team_rally: "Team Rally",
  forge: "Forge",
};

/**
 * The game types a map lists: engines only. The lobby derives Team Slayer,
 * Team King and the other variants from these, so a map filter can only
 * ever match one of them.
 */
export const MAP_MODES = ["slayer", "ctf", "koth", "oddball", "race"] as const;

/** Display names for a map's size. */
export const MAP_SIZES: Record<MapSize, string> = {
  small: "Small",
  medium: "Medium",
  large: "Large",
};

/** Display names for where a map came from. */
export const MAP_ORIGIN_NAMES: Record<MapOrigin, string> = {
  classic: "Halo CE classic",
  custom_edition: "Custom Edition",
  original: "Original",
};

/** Display names for the game a map comes from. */
export const MAP_GAME_NAMES: Record<MapGame, string> = {
  halo1: "Halo CE",
  halo2: "Halo 2",
};
