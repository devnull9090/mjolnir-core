/**
 * The rules for what someone writes on their own profile: the platforms they
 * can link, what a handle on each looks like, and how a bio is tidied.
 *
 * The API and the editor both run these, so the form refuses exactly what the
 * server would. No React and no imports, so a route handler can use it.
 *
 * A link is stored as a handle and its address is built here. Whatever is
 * pasted, the result can only point at that platform.
 */

export const PLATFORM_IDS = ["youtube", "twitch", "x", "tiktok", "instagram", "bluesky", "github"] as const;
export type PlatformId = (typeof PLATFORM_IDS)[number];

export interface ProfileLink {
  platform: PlatformId;
  /** Without the @. A YouTube channel with no handle is `channel/UC…`. */
  handle: string;
  url: string;
}

/** Changes to save: a platform left out stays as it is, null removes it. */
export type ProfileLinksPatch = Partial<Record<PlatformId, string | null>>;

export const BIO_MAX = 300;
const BIO_LINES = 8;
/** Longer than any address worth pasting. */
export const LINK_INPUT_MAX = 300;

interface Platform {
  label: string;
  hosts: readonly string[];
  handle: RegExp;
  /** The handle in an address's path, or undefined when it is not a profile. */
  fromPath: (parts: string[]) => string | undefined;
  url: (handle: string) => string;
  placeholder: string;
}

/** A path starting with the handle, except for the site's own pages. */
const firstPart =
  (...reserved: string[]) =>
  ([first]: string[]) =>
    first && !reserved.includes(first.toLowerCase()) ? first : undefined;

const atPart = ([first]: string[]) => (first?.startsWith("@") ? first.slice(1) : undefined);

const YOUTUBE_CHANNEL = /^channel\/UC[\w-]{22}$/;

export const PLATFORMS: Record<PlatformId, Platform> = {
  youtube: {
    label: "YouTube",
    hosts: ["youtube.com"],
    // Handles may use any alphabet.
    handle: /^(?:(?=.*[\p{L}\p{N}])[\p{L}\p{N}\p{M}._·-]{3,30}|channel\/UC[\w-]{22})$/u,
    fromPath: (parts) => (parts[0] === "channel" ? parts.slice(0, 2).join("/") : atPart(parts)),
    url: (h) => `https://www.youtube.com/${YOUTUBE_CHANNEL.test(h) ? h : `@${encodeURIComponent(h)}`}`,
    placeholder: "@handle",
  },
  twitch: {
    label: "Twitch",
    hosts: ["twitch.tv"],
    handle: /^\w{3,25}$/,
    fromPath: firstPart("directory", "videos", "settings", "downloads"),
    url: (h) => `https://www.twitch.tv/${h}`,
    placeholder: "username",
  },
  x: {
    label: "X",
    hosts: ["x.com", "twitter.com"],
    handle: /^\w{1,15}$/,
    fromPath: firstPart("i", "home", "intent", "search", "explore", "settings", "share", "hashtag"),
    url: (h) => `https://x.com/${h}`,
    placeholder: "@handle",
  },
  tiktok: {
    label: "TikTok",
    hosts: ["tiktok.com"],
    handle: /^(?=.*\w)[\w.]{2,24}$/,
    fromPath: atPart,
    url: (h) => `https://www.tiktok.com/@${h}`,
    placeholder: "@handle",
  },
  instagram: {
    label: "Instagram",
    hosts: ["instagram.com"],
    handle: /^\w[\w.]{0,29}$/,
    fromPath: firstPart("p", "reel", "reels", "stories", "explore", "tv", "accounts"),
    url: (h) => `https://www.instagram.com/${h}/`,
    placeholder: "@handle",
  },
  bluesky: {
    label: "Bluesky",
    hosts: ["bsky.app"],
    handle: /^(?=.{4,100}$)(?:[a-z0-9](?:[a-z0-9-]*[a-z0-9])?\.)+[a-z][a-z0-9-]*[a-z0-9]$/i,
    fromPath: ([first, second]) => (first === "profile" ? second : undefined),
    url: (h) => `https://bsky.app/profile/${h}`,
    placeholder: "name.bsky.social",
  },
  github: {
    label: "GitHub",
    hosts: ["github.com"],
    handle: /^[a-z0-9][a-z0-9-]{0,38}$/i,
    fromPath: firstPart("orgs", "settings", "topics", "search", "marketplace", "sponsors", "features"),
    url: (h) => `https://github.com/${h}`,
    placeholder: "username",
  },
};

// Forms render the issue in their current language. The API still uses
// the original English error string.
export type HandleIssue = "address" | "name";
export type HandleResult = { handle: string | null } | { error: string; issue: HandleIssue };

/** One of the platform's own hosts, with or without the usual prefix. */
const isHost = (platform: Platform, host: string) =>
  platform.hosts.includes(host.toLowerCase().replace(/^(?:www|m|mobile)\./, ""));

/** The handle in an address on this platform, or undefined. */
function handleInAddress(platform: Platform, text: string): string | undefined {
  try {
    const url = new URL(/^https?:\/\//i.test(text) ? text : `https://${text}`);
    if (url.username || url.password || url.port) return undefined;
    if (!isHost(platform, url.hostname)) return undefined;
    return platform.fromPath(url.pathname.split("/").filter(Boolean).map(decodeURIComponent));
  } catch {
    return undefined;
  }
}

/**
 * The handle in what someone typed or pasted: a handle, an @handle or the
 * address of their profile. Null when it is empty, which removes the link.
 */
export function parseHandle(id: PlatformId, input: string): HandleResult {
  const platform = PLATFORMS[id];
  const text = input.trim().normalize("NFC");
  if (!text) return { handle: null };

  // A handle can hold a slash (a YouTube channel), so that is checked first.
  const isAddress = !platform.handle.test(text) && /[/:]/.test(text);
  let handle = isAddress ? handleInAddress(platform, text) : text.replace(/^@/, "");
  // Everyone's first Bluesky name is on bsky.social, and few type that part.
  if (id === "bluesky" && !isAddress && handle && /^[a-z0-9-]+$/i.test(handle)) handle += ".bsky.social";

  if (text.length <= LINK_INPUT_MAX && handle && platform.handle.test(handle) && !isHost(platform, handle)) {
    return { handle };
  }
  return {
    issue: isAddress ? "address" : "name",
    error: isAddress
      ? `That is not the address of a ${platform.label} profile. Try ${platform.placeholder}.`
      : `That does not look like a ${platform.label} name.`,
  };
}

/** Stored handles as links, in the order they are shown. Skips any that no longer fit. */
export function profileLinks(handles: Partial<Record<string, unknown>>): ProfileLink[] {
  return PLATFORM_IDS.flatMap((platform) => {
    const stored = handles[platform];
    const parsed = typeof stored === "string" ? parseHandle(platform, stored) : null;
    if (!parsed || !("handle" in parsed) || !parsed.handle) return [];
    return [{ platform, handle: parsed.handle, url: PLATFORMS[platform].url(parsed.handle) }];
  });
}

/** How a link reads on the page. */
export function linkText({ platform, handle }: ProfileLink, channel = "YouTube channel"): string {
  if (YOUTUBE_CHANNEL.test(handle)) return channel;
  return platform === "github" || platform === "twitch" || platform === "bluesky" ? handle : `@${handle}`;
}

/**
 * A bio as it is stored: plain text, a few lines at most, without the control
 * and direction characters that could rearrange the page around it.
 */
export function cleanBio(input: string): string {
  const lines = input
    .normalize("NFC")
    .replace(/\r\n?|[\u2028\u2029]/g, "\n")
    .replace(/[\u0000-\u0009\u000b-\u001f\u007f-\u009f\u202a-\u202e\u2066-\u2069]/g, " ")
    .split("\n")
    .map((line) => line.trim())
    .join("\n")
    .replace(/\n{3,}/g, "\n\n")
    .trim()
    .split("\n");
  return [...lines.slice(0, BIO_LINES - 1), lines.slice(BIO_LINES - 1).filter(Boolean).join(" ")].join("\n").trim();
}
