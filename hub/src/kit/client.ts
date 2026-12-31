/**
 * One typed client for the whole hub API, shared by the website and the
 * launcher.
 *
 * The transport is injectable because the two callers reach the API very
 * differently. In the browser it is same-origin `fetch` with the session
 * cookie. In the launcher the webview cannot hold a hub cookie and should
 * not hold an API key either, so requests go through a Tauri command that
 * attaches the paired key in Rust — the key never enters the webview.
 * Everything above the transport (paths, query building, error shapes) is
 * written once, here.
 */
import { privateText } from "../lib/asset-privacy";
import { prepareMedia } from "../lib/image-privacy";
import type {
  AdminUserList,
  CrashReport,
  BenchReport,
  BenchSummaryRow,
  CrashSignature,
  LogReport,
  Look,
  LookAction,
  LookList,
  LookPatch,
  LookQuery,
  LookQueue,
  LookReportReason,
  LookSummary,
  BannedPlayer,
  Comment,
  ConflictPair,
  DevicePoll,
  DeviceStart,
  HiddenMod,
  Lobby,
  LobbyQuery,
  MapList,
  MapListing,
  MapMetadata,
  MapMetadataPatch,
  MapQuery,
  MatchChatLog,
  MatchList,
  MatchQuery,
  Media,
  MediaOwner,
  MediaStatus,
  ModDetail,
  ModList,
  ModListQuery,
  Player,
  QueuedLook,
  QueuedMedia,
  QueuedRelease,
  RatingSummary,
  ProfileAbout,
  ProfileAboutPatch,
  Release,
  ReleaseChanges,
  ReleaseForgePack,
  ReleaseStatusDetail,
  Report,
  ReportReason,
  ReportedPlayer,
  ReportSubject,
  SharedLobby,
  User,
  UserProfile,
  VoiceBlockCount,
} from "./types";

export interface HubRequest {
  method: "GET" | "POST" | "PUT" | "PATCH" | "DELETE";
  /** API path below the version prefix, e.g. `/mods/my-pack/ratings`. */
  path: string;
  query?: Record<string, string | number | undefined>;
  /** JSON-serialized, except FormData (multipart) and Blob (raw
   *  application/octet-stream). Custom transports that cannot carry binary
   *  bodies should reject them rather than stringify them. */
  body?: unknown;
  /**
   * Bytes-sent progress, 0→1, for uploads big enough to be worth watching.
   * Optional on both sides: a transport that cannot measure it simply never
   * calls it, and the caller falls back to an indeterminate indicator.
   */
  onProgress?: (fraction: number) => void;
}

export interface HubResponse {
  status: number;
  /** Parsed JSON body, or null for empty/non-JSON responses. */
  body: unknown;
}

export type HubTransport = (req: HubRequest) => Promise<HubResponse>;

/** A non-2xx answer, carrying whatever the API's Error shape said. */
export class HubError extends Error {
  constructor(
    readonly status: number,
    readonly code: string,
    message: string,
  ) {
    super(message);
    this.name = "HubError";
  }

  /** True when signing in again would plausibly fix it. */
  get needsAuth(): boolean {
    return this.status === 401 || (this.status === 403 && this.code === "insufficient_scope");
  }
}

export interface HubClientOptions {
  /**
   * Origin the API lives on, no trailing slash. Empty string means
   * same-origin, which is what the website wants.
   */
  baseUrl?: string;
  /** Bearer key (`mjc_…`) for non-browser callers that hold one directly. */
  token?: string;
  /** Overrides everything above; used by the launcher's Tauri transport. */
  transport?: HubTransport;
  fetchImpl?: typeof fetch;
}

const PREFIX = "/api/v1";

/** Where one owner's gallery lives: `/mods/{slug}` or `/tools/{slug}`. */
function galleryPath(owner: MediaOwner): string {
  return `/${owner.type}s/${encodeURIComponent(owner.slug)}`;
}

function buildPath(req: HubRequest): string {
  const q = new URLSearchParams();
  for (const [k, v] of Object.entries(req.query ?? {})) {
    if (v !== undefined && v !== "") q.set(k, String(v));
  }
  const qs = q.toString();
  return `${PREFIX}${req.path}${qs ? `?${qs}` : ""}`;
}

/**
 * The one thing `fetch` still cannot do: report how much of the body has gone
 * out. Used only when a caller asks for progress on a binary or multipart
 * body, so every other request stays on `fetch`.
 */
function xhrSend(
  url: string,
  req: HubRequest,
  headers: Record<string, string>,
  withCredentials: boolean,
): Promise<HubResponse> {
  return new Promise((resolve, reject) => {
    const xhr = new XMLHttpRequest();
    xhr.open(req.method, url, true);
    xhr.withCredentials = withCredentials;
    for (const [k, v] of Object.entries(headers)) xhr.setRequestHeader(k, v);
    xhr.upload.addEventListener("progress", (e) => {
      // Chunked bodies report no total; leave those to the caller's fallback.
      if (e.lengthComputable && e.total > 0) req.onProgress?.(e.loaded / e.total);
    });
    xhr.addEventListener("load", () => {
      // The bytes are gone even if the server is still thinking about them.
      req.onProgress?.(1);
      let body: unknown = null;
      try {
        body = xhr.responseText ? JSON.parse(xhr.responseText) : null;
      } catch {
        body = null;
      }
      resolve({ status: xhr.status, body });
    });
    xhr.addEventListener("error", () =>
      reject(new HubError(0, "network_error", "The upload could not reach the hub.")),
    );
    xhr.addEventListener("abort", () =>
      reject(new HubError(0, "aborted", "The upload was cancelled.")),
    );
    xhr.send(req.body as XMLHttpRequestBodyInit);
  });
}

function fetchTransport(options: HubClientOptions): HubTransport {
  const doFetch = options.fetchImpl ?? globalThis.fetch;
  return async (req) => {
    // FormData sets its own multipart boundary header; Blob goes raw as
    // application/octet-stream; everything else is JSON.
    const isForm = typeof FormData !== "undefined" && req.body instanceof FormData;
    const isBlob = typeof Blob !== "undefined" && req.body instanceof Blob;
    const headers: Record<string, string> = {};
    if (isBlob) headers["Content-Type"] = "application/octet-stream";
    else if (req.body !== undefined && !isForm) headers["Content-Type"] = "application/json";
    if (options.token) headers["Authorization"] = `Bearer ${options.token}`;

    const url = `${options.baseUrl ?? ""}${buildPath(req)}`;
    if (req.onProgress && (isForm || isBlob) && typeof XMLHttpRequest !== "undefined") {
      return xhrSend(url, req, headers, !options.token);
    }

    const res = await doFetch(url, {
      method: req.method,
      headers,
      body:
        req.body === undefined
          ? undefined
          : isForm || isBlob
            ? (req.body as BodyInit)
            : JSON.stringify(req.body),
      // Cookie sessions are the website's whole auth story.
      credentials: options.token ? "omit" : "include",
    });
    const text = await res.text();
    let body: unknown = null;
    try {
      body = text ? JSON.parse(text) : null;
    } catch {
      body = null;
    }
    return { status: res.status, body };
  };
}

export class HubClient {
  private readonly transport: HubTransport;

  constructor(private readonly options: HubClientOptions = {}) {
    this.transport = options.transport ?? fetchTransport(options);
  }

  /** Absolute URL for a hub-relative path, for <img src> and browser links. */
  absolute(path: string): string {
    if (/^https?:\/\//.test(path)) return path;
    return `${this.options.baseUrl ?? ""}${path}`;
  }

  private async call<T>(req: HubRequest): Promise<T> {
    const res = await this.transport(req);
    if (res.status < 200 || res.status >= 300) {
      const err = (res.body ?? {}) as { error?: string; message?: string };
      throw new HubError(
        res.status,
        err.error ?? "http_error",
        err.message ?? err.error ?? `Hub returned ${res.status}`,
      );
    }
    return res.body as T;
  }

  // ── Mods ────────────────────────────────────────────────────────────

  listMods(query: ModListQuery = {}): Promise<ModList> {
    const { map, forge, ...rest } = query;
    return this.call({
      method: "GET",
      path: "/mods",
      query: {
        ...rest,
        map: map === undefined ? undefined : map ? "1" : "0",
        forge: forge === undefined ? undefined : forge ? "1" : "0",
      },
    });
  }

  getMod(slug: string): Promise<ModDetail> {
    return this.call({ method: "GET", path: `/mods/${encodeURIComponent(slug)}` });
  }

  getForgePack(releaseId: string): Promise<ReleaseForgePack> {
    return this.call({ method: "GET", path: `/releases/${encodeURIComponent(releaseId)}/forge-pack` });
  }

  async listReleases(slug: string): Promise<Release[]> {
    const r = await this.call<{ releases: Release[] }>({
      method: "GET",
      path: `/mods/${encodeURIComponent(slug)}/releases`,
    });
    return r.releases;
  }

  /** What a release declares it changes, plus the measured chunk count. */
  getReleaseChanges(id: string): Promise<ReleaseChanges> {
    return this.call({ method: "GET", path: `/releases/${encodeURIComponent(id)}/changes` });
  }

  getRelease(id: string): Promise<ReleaseStatusDetail> {
    return this.call({ method: "GET", path: `/releases/${encodeURIComponent(id)}` });
  }

  releaseDownloadUrl(id: string): string {
    return this.absolute(`${PREFIX}/releases/${encodeURIComponent(id)}/download`);
  }

  // ── Maps ────────────────────────────────────────────────────────────

  /** Every published map, official first then by title: one unpaged list. */
  async listMaps(query: { official?: boolean; mode?: string } = {}): Promise<MapListing[]> {
    const r = await this.searchMaps({ official: query.official, mode: query.mode });
    return r.maps;
  }

  /**
   * Search, filter and page the catalog. Pass `limit` to page; `next_cursor`
   * fetches the next one. Without `sort` the order is official first, then
   * by title.
   */
  searchMaps(query: MapQuery = {}): Promise<MapList> {
    const flag = (v: boolean | undefined) => (v === undefined ? undefined : v ? "1" : "0");
    return this.call({
      method: "GET",
      path: "/maps",
      query: {
        q: query.q,
        official: flag(query.official),
        mode: query.mode,
        size: query.size,
        vehicles: flag(query.vehicles),
        origin: query.origin,
        game: query.game,
        players: query.players,
        sort: query.sort,
        limit: query.limit,
        cursor: query.cursor,
      },
    });
  }

  /** Set a map's catalog metadata. Its authors, or moderators; only a
   *  moderator may set `origin: "classic"`. */
  updateMap(code: string, patch: MapMetadataPatch): Promise<MapMetadata> {
    return this.call({ method: "PATCH", path: `/maps/${encodeURIComponent(code)}`, body: patch });
  }

  getMap(code: string): Promise<MapListing> {
    return this.call({ method: "GET", path: `/maps/${encodeURIComponent(code)}` });
  }

  // ── Lobbies ─────────────────────────────────────────────────────────

  async listLobbies(query: LobbyQuery = {}): Promise<Lobby[]> {
    const r = await this.call<{ lobbies: Lobby[] }>({
      method: "GET",
      path: "/lobbies",
      query: {
        map: query.map,
        game_type: query.game_type,
        version: query.version,
        has_space: query.has_space ? "1" : undefined,
        max_ping: query.max_ping === undefined ? undefined : String(query.max_ping),
      },
    });
    return r.lobbies;
  }

  /** A live game by its join code or its id: what a share link leads to. */
  async getLobby(key: string): Promise<SharedLobby> {
    const r = await this.call<{ lobby: SharedLobby }>({
      method: "GET",
      path: `/lobbies/${encodeURIComponent(key)}`,
    });
    return r.lobby;
  }

  /** What joining a listed game takes. Signed in. */
  joinLobby(id: string): Promise<{ connection_string: string; map_code: string; game_type: string }> {
    return this.call({ method: "GET", path: `/lobbies/${encodeURIComponent(id)}/join` });
  }

  // ── Matches ─────────────────────────────────────────────────────────

  /** Recent public matches, newest first. */
  listMatches(query: MatchQuery = {}): Promise<MatchList> {
    return this.call({
      method: "GET",
      path: "/matches",
      query: {
        map: query.map,
        game_type: query.game_type,
        player: query.player,
        user: query.user,
        before: query.before,
        limit: query.limit,
        real: query.real === undefined ? undefined : query.real ? "1" : "0",
      },
    });
  }

  async listMedia(owner: MediaOwner): Promise<Media[]> {
    const r = await this.call<{ media: Media[] }>({
      method: "GET",
      path: `${galleryPath(owner)}/media`,
    });
    return r.media;
  }

  /**
   * Submit a screenshot or video to a gallery. On a mod it lands as
   * `pending` (check `status` on the result) unless the caller is a
   * moderator; on a tool only moderators may submit at all.
   * Sent as raw `application/octet-stream` with `alt_text` in the query
   * string rather than multipart/form-data (Cloudflare's WAF false-positives
   * on compressed image/video bytes inside multipart forms). A custom
   * transport must support Blob bodies.
   * `onProgress` reports bytes sent, 0→1, where the transport can measure it.
   */
  async uploadMedia(
    owner: MediaOwner,
    file: Blob,
    altText: string,
    onProgress?: (fraction: number) => void,
  ): Promise<Media> {
    // A caption goes in the URL. Catch private data before it can reach
    // request logs as well as checking it on the server.
    if (privateText(altText)) {
      throw new HubError(400, "private_metadata", "Remove personal or local details from the caption.");
    }
    const prepared = await prepareMedia(file);
    if (!prepared) {
      throw new HubError(400, "private_metadata", "Export an upright sRGB screenshot under 8 MiB without metadata.");
    }
    return this.call({
      method: "POST",
      path: `${galleryPath(owner)}/media`,
      query: { alt_text: altText },
      body: prepared,
      onProgress,
    });
  }

  deleteMedia(id: string): Promise<{ ok: boolean }> {
    return this.call({ method: "DELETE", path: `/media/${encodeURIComponent(id)}` });
  }

  /** Move a screenshot to the front of its mod's gallery: the new cover. */
  makeCover(id: string): Promise<{ ok: boolean }> {
    return this.call({ method: "POST", path: `/media/${encodeURIComponent(id)}/cover` });
  }

  /** View beacons; the server folds repeats per viewer per hour. */
  recordMediaView(id: string): Promise<{ views: number }> {
    return this.call({ method: "POST", path: `/media/${encodeURIComponent(id)}/view` });
  }

  recordModView(slug: string): Promise<{ views: number }> {
    return this.call({ method: "POST", path: `/mods/${encodeURIComponent(slug)}/view` });
  }

  // ── Ratings & comments ──────────────────────────────────────────────

  getRatings(slug: string): Promise<RatingSummary> {
    return this.call({ method: "GET", path: `/mods/${encodeURIComponent(slug)}/ratings` });
  }

  async putRating(slug: string, score: number, reviewMd?: string): Promise<{ ok: boolean }> {
    if (reviewMd && privateText(reviewMd)) {
      throw new HubError(400, "private_metadata", "Remove personal or local details from your review.");
    }
    return this.call({
      method: "PUT",
      path: `/mods/${encodeURIComponent(slug)}/ratings/me`,
      body: { score, review_md: reviewMd || undefined },
    });
  }

  async listComments(slug: string): Promise<Comment[]> {
    const r = await this.call<{ comments: Comment[] }>({
      method: "GET",
      path: `/mods/${encodeURIComponent(slug)}/comments`,
    });
    return r.comments;
  }

  async postComment(slug: string, bodyMd: string, parentId?: string): Promise<{ id: string }> {
    if (privateText(bodyMd)) {
      throw new HubError(400, "private_metadata", "Remove personal or local details from your comment.");
    }
    return this.call({
      method: "POST",
      path: `/mods/${encodeURIComponent(slug)}/comments`,
      body: { body_md: bodyMd, parent_id: parentId },
    });
  }

  deleteComment(id: string): Promise<{ ok: boolean }> {
    return this.call({ method: "DELETE", path: `/comments/${encodeURIComponent(id)}` });
  }

  // ── Conflicts ───────────────────────────────────────────────────────

  async checkConflicts(releaseIds: string[]): Promise<ConflictPair[]> {
    if (releaseIds.length < 2) return [];
    const r = await this.call<{ pairs: ConflictPair[] }>({
      method: "POST",
      path: "/conflicts/check",
      body: { release_ids: releaseIds },
    });
    return r.pairs;
  }

  // ── Moderation ──────────────────────────────────────────────────────

  reportContent(
    subjectType: ReportSubject,
    subjectId: string,
    reason: ReportReason,
    detail?: string,
  ): Promise<{ id: string }> {
    return this.call({
      method: "POST",
      path: "/reports",
      body: { subject_type: subjectType, subject_id: subjectId, reason, detail: detail || undefined },
    });
  }

  /** The gallery review queue. Moderators only. */
  async listModerationMedia(status: MediaStatus = "pending"): Promise<QueuedMedia[]> {
    const r = await this.call<{ media: QueuedMedia[] }>({
      method: "GET",
      path: "/moderation/media",
      query: { status },
    });
    return r.media;
  }

  decideMedia(id: string, action: "approve" | "reject"): Promise<{ ok: boolean }> {
    return this.call({
      method: "POST",
      path: `/moderation/media/${encodeURIComponent(id)}`,
      body: { action },
    });
  }

  /** Community releases (maps, and anything with banks) awaiting review. Moderators only. */
  async listReleaseReviews(state: QueuedRelease["state"] = "pending"): Promise<QueuedRelease[]> {
    const r = await this.call<{ releases: QueuedRelease[] }>({
      method: "GET",
      path: "/moderation/releases",
      query: { state },
    });
    return r.releases;
  }

  /** `sha256` pins the decision to the archive read: the hub refuses it if that has since changed. */
  decideRelease(
    id: string,
    action: "approve" | "reject",
    reason?: string,
    sha256?: string,
  ): Promise<{ ok: boolean }> {
    return this.call({
      method: "POST",
      path: `/moderation/releases/${encodeURIComponent(id)}`,
      body: { action, reason: reason || undefined, sha256: sha256 || undefined },
    });
  }

  /** The report queue. Moderators only. */
  async listReports(status: Report["status"] = "open"): Promise<Report[]> {
    const r = await this.call<{ reports: Report[] }>({
      method: "GET",
      path: "/moderation/reports",
      query: { status },
    });
    return r.reports;
  }

  decideReport(id: string, action: "resolve" | "dismiss"): Promise<{ ok: boolean }> {
    return this.call({
      method: "POST",
      path: `/moderation/reports/${encodeURIComponent(id)}`,
      body: { action },
    });
  }

  /** Mods pulled from public view, awaiting a decision. Moderators only. */
  async listHiddenMods(): Promise<HiddenMod[]> {
    const r = await this.call<{ mods: HiddenMod[] }>({
      method: "GET",
      path: "/moderation/mods",
    });
    return r.mods;
  }

  decideMod(slug: string, action: "restore" | "hide" | "remove"): Promise<{ ok: boolean }> {
    return this.call({
      method: "POST",
      path: `/moderation/mods/${encodeURIComponent(slug)}`,
      body: { action },
    });
  }

  listMyVoiceBlocks(): Promise<{ listener_id: string; players: Player[] }> {
    return this.call({ method: "GET", path: "/players/voice-blocks", query: { profiles: "1" } });
  }

  setVoiceBlock(listener_id: string, subject_id: string, blocked: boolean): Promise<{ blocked: boolean }> {
    return this.call({ method: "POST", path: "/players/voice-blocks", body: { listener_id, subject_id, blocked } });
  }

  async listVoiceBlockCounts(): Promise<VoiceBlockCount[]> {
    const r = await this.call<{ players: VoiceBlockCount[] }>({ method: "GET", path: "/moderation/voice-blocks" });
    return r.players;
  }

  /** Reported players, grouped, each with every report against them. Moderators only. */
  async listPlayerReports(status: "open" | "upheld" | "dismissed" = "open"): Promise<ReportedPlayer[]> {
    const r = await this.call<{ players: ReportedPlayer[] }>({
      method: "GET",
      path: "/moderation/player-reports",
      query: { status },
    });
    return r.players;
  }

  decidePlayerReport(id: string, action: "uphold" | "dismiss", note?: string): Promise<{ ok: boolean }> {
    return this.call({
      method: "POST",
      path: `/moderation/player-reports/${encodeURIComponent(id)}`,
      body: { action, note: note || undefined },
    });
  }

  /** The chat log the host's game sent for a match, by the host's match id. Moderators only. */
  getMatchChatLog(hostMatchId: string): Promise<MatchChatLog> {
    return this.call({ method: "GET", path: `/moderation/match-chat/${encodeURIComponent(hostMatchId)}` });
  }

  /** Matchmaking bans in force. Moderators only. */
  async listMatchmakingBans(): Promise<BannedPlayer[]> {
    const r = await this.call<{ bans: BannedPlayer[] }>({ method: "GET", path: "/moderation/matchmaking-bans" });
    return r.bans;
  }

  /** Ban from matchmaking for `days`, or for good without. Upholds their open reports. */
  banFromMatchmaking(userId: string, reason: string, days?: number): Promise<{ id: string }> {
    return this.call({
      method: "POST",
      path: "/moderation/matchmaking-bans",
      body: { user_id: userId, reason, days },
    });
  }

  liftMatchmakingBan(userId: string): Promise<{ ok: boolean }> {
    return this.call({
      method: "DELETE",
      path: `/moderation/matchmaking-bans/${encodeURIComponent(userId)}`,
    });
  }

  // ── Looks ───────────────────────────────────────────────────────────

  listLooks(query: LookQuery = {}): Promise<LookList> {
    const { extended, ...rest } = query;
    return this.call({
      method: "GET",
      path: "/looks",
      query: { ...rest, extended: extended === undefined ? undefined : extended ? "1" : "0" },
    });
  }

  /** Everything the caller has saved, private looks included. */
  async listOwnLooks(): Promise<LookSummary[]> {
    const r = await this.call<{ looks: LookSummary[] }>({ method: "GET", path: "/looks/mine" });
    return r.looks;
  }

  /** By code, in any spelling, or by id. */
  getLook(key: string): Promise<Look> {
    return this.call({ method: "GET", path: `/looks/${encodeURIComponent(key)}` });
  }

  updateLook(id: string, patch: LookPatch): Promise<Look> {
    return this.call({ method: "PATCH", path: `/looks/${encodeURIComponent(id)}`, body: patch });
  }

  deleteLook(id: string): Promise<{ ok: boolean }> {
    return this.call({ method: "DELETE", path: `/looks/${encodeURIComponent(id)}` });
  }

  /** `full` is 16:9 from 1280x720 to 2560x1440, `thumb` exactly 640x360. */
  uploadLookImage(id: string, variant: "full" | "thumb", file: Blob): Promise<unknown> {
    return this.call({ method: "PUT", path: `/looks/${encodeURIComponent(id)}/image`, query: { variant }, body: file });
  }

  likeLook(id: string, liked: boolean): Promise<{ liked: boolean; like_count: number }> {
    return this.call({ method: liked ? "PUT" : "DELETE", path: `/looks/${encodeURIComponent(id)}/like` });
  }

  reportLook(id: string, reason: LookReportReason, detail?: string): Promise<{ ok: boolean }> {
    return this.call({
      method: "POST",
      path: `/looks/${encodeURIComponent(id)}/reports`,
      body: { reason, detail: detail || undefined },
    });
  }

  /** Looks awaiting a moderator. Moderators only. */
  async listModerationLooks(queue: LookQueue): Promise<QueuedLook[]> {
    const r = await this.call<{ looks: QueuedLook[] }>({ method: "GET", path: "/moderation/looks", query: { queue } });
    return r.looks;
  }

  /** Decides on a look; a picture decision covers the revs in `look` only. */
  decideLook(look: Pick<QueuedLook, "id" | "image_rev" | "thumb_rev">, action: LookAction): Promise<{ ok: boolean }> {
    return this.call({
      method: "POST",
      path: `/moderation/looks/${encodeURIComponent(look.id)}`,
      body: { action, image_rev: look.image_rev, thumb_rev: look.thumb_rev },
    });
  }

  // ── Admin ───────────────────────────────────────────────────────────

  /**
   * Registered accounts with their Discord IDs. Admins only. `q` matches
   * a Discord ID exactly or a name as a substring; empty lists the newest
   * signups.
   */
  listUsers(q?: string, limit?: number): Promise<AdminUserList> {
    return this.call({ method: "GET", path: "/admin/users", query: { q, limit } });
  }

  /** Launcher crash reports grouped by signature and build, most recent first. Admins only. */
  async listCrashSignatures(build?: string): Promise<CrashSignature[]> {
    const r = await this.call<{ signatures: CrashSignature[] }>({
      method: "GET",
      path: "/admin/crashes",
      query: { build },
    });
    return r.signatures;
  }

  /** The reports under one signature, newest first. Admins only. */
  async listCrashReports(signature: string, build?: string): Promise<CrashReport[]> {
    const r = await this.call<{ reports: CrashReport[] }>({
      method: "GET",
      path: `/admin/crashes/${encodeURIComponent(signature)}`,
      query: { build },
    });
    return r.reports;
  }

  /** Players' /bench runs, newest first, by map and part of a GPU name. Admins only. */
  async listBenches(query: { map?: string; gpu?: string; before?: string; limit?: number } = {}): Promise<{
    benches: BenchReport[];
    next: string | null;
  }> {
    return this.call({ method: "GET", path: "/admin/benches", query });
  }

  /** Foliage benches averaged by GPU, map, height drawn and foliage quality. Admins only. */
  async benchSummary(map?: string): Promise<BenchSummaryRow[]> {
    const r = await this.call<{ rows: BenchSummaryRow[] }>({ method: "GET", path: "/admin/benches/summary", query: { map } });
    return r.rows;
  }

  /** Where a browser signed in as an admin downloads a report's bundle or full dump. */
  crashFileUrl(id: string, file: "bundle" | "dump"): string {
    return this.absolute(`${PREFIX}/admin/crash-reports/${encodeURIComponent(id)}/${file}`);
  }

  /** Developer logs players sent from the launcher, newest first. Admins only. */
  async listLogReports(query: { before?: string; limit?: number } = {}): Promise<LogReport[]> {
    const r = await this.call<{ reports: LogReport[] }>({ method: "GET", path: "/admin/log-reports", query });
    return r.reports;
  }

  /** Where a browser signed in as an admin downloads a player's log zip. */
  logReportFileUrl(id: string): string {
    return this.absolute(`${PREFIX}/admin/log-reports/${encodeURIComponent(id)}/bundle`);
  }

  // ── Identity ────────────────────────────────────────────────────────

  /**
   * Someone's public profile: identity, activity totals, published mods.
   * Counts only — the API publishes no download or viewing history.
   */
  getUserProfile(id: string): Promise<UserProfile> {
    return this.call({ method: "GET", path: `/users/${encodeURIComponent(id)}` });
  }

  /** Edits the caller's own bio and links; answers with both as saved. */
  updateMyProfile(patch: ProfileAboutPatch): Promise<ProfileAbout> {
    return this.call({ method: "PATCH", path: "/account/profile", body: patch });
  }

  /** Empties someone's bio and links. Moderators only. */
  clearProfile(userId: string): Promise<{ ok: boolean }> {
    return this.call({ method: "DELETE", path: `/moderation/users/${encodeURIComponent(userId)}/profile` });
  }

  /** The signed-in user, or null when the caller is anonymous. */
  async me(): Promise<User | null> {
    try {
      return await this.call<User>({ method: "GET", path: "/auth/me" });
    } catch (e) {
      if (e instanceof HubError && e.status === 401) return null;
      throw e;
    }
  }

  logout(): Promise<{ ok: boolean }> {
    return this.call({ method: "POST", path: "/auth/logout" });
  }

  /** Sign-in URL for a browser; `next` returns the user to where they were. */
  signInUrl(next = "/"): string {
    return this.absolute(`${PREFIX}/auth/discord?next=${encodeURIComponent(next)}`);
  }

  // ── Device pairing (desktop clients) ────────────────────────────────

  startDevicePairing(clientName: string): Promise<DeviceStart> {
    return this.call({ method: "POST", path: "/auth/device/start", body: { client_name: clientName } });
  }

  pollDevicePairing(deviceCode: string): Promise<DevicePoll> {
    return this.call({ method: "POST", path: "/auth/device/token", body: { device_code: deviceCode } });
  }

  approveDevicePairing(userCode: string, approve: boolean): Promise<{ status: string }> {
    return this.call({
      method: "POST",
      path: "/auth/device/approve",
      body: { user_code: userCode, approve },
    });
  }
}

export function createHubClient(options: HubClientOptions = {}): HubClient {
  return new HubClient(options);
}
