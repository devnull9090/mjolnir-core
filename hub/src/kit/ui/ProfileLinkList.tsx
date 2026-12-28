/**
 * Someone's accounts elsewhere, as a row of links. Hook-free, because
 * ProfileSummary is.
 */
import type { SVGProps } from "react";

import { english, type HubText } from "./text";
import { linkText, PLATFORMS, type PlatformId, type ProfileLink } from "../profile";

/** Each platform's own mark, on a 24×24 grid, filled. */
const MARKS: Record<PlatformId, string> = {
  youtube:
    "M23.498 6.186a3.016 3.016 0 0 0-2.122-2.136C19.505 3.545 12 3.545 12 3.545s-7.505 0-9.377.505A3.017 3.017 0 0 0 .502 6.186C0 8.07 0 12 0 12s0 3.93.502 5.814a3.016 3.016 0 0 0 2.122 2.136c1.871.505 9.376.505 9.376.505s7.505 0 9.377-.505a3.015 3.015 0 0 0 2.122-2.136C24 15.93 24 12 24 12s0-3.93-.502-5.814zM9.545 15.568V8.432L15.818 12l-6.273 3.568z",
  twitch:
    "M11.571 4.714h1.715v5.143H11.57zm4.715 0H18v5.143h-1.714zM6 0L1.714 4.286v15.428h5.143V24l4.286-4.286h3.428L22.286 12V0zm14.571 11.143l-3.428 3.428h-3.429l-3 3v-3H6.857V1.714h13.714Z",
  x: "M18.901 1.153h3.68l-8.04 9.19L24 22.846h-7.406l-5.8-7.584-6.638 7.584H.474l8.6-9.83L0 1.154h7.594l5.243 6.932ZM17.61 20.644h2.039L6.486 3.24H4.298Z",
  tiktok:
    "M12.525.02c1.31-.02 2.61-.01 3.91-.02.08 1.53.63 3.09 1.75 4.17 1.12 1.11 2.7 1.62 4.24 1.79v4.03c-1.44-.05-2.89-.35-4.2-.97-.57-.26-1.1-.59-1.62-.93-.01 2.92.01 5.84-.02 8.75-.08 1.4-.54 2.79-1.35 3.94-1.31 1.92-3.58 3.17-5.91 3.21-1.43.08-2.86-.31-4.08-1.03-2.02-1.19-3.44-3.37-3.65-5.71-.02-.5-.03-1-.01-1.49.18-1.9 1.12-3.72 2.58-4.96 1.66-1.44 3.98-2.13 6.15-1.72.02 1.48-.04 2.96-.04 4.44-.99-.32-2.15-.23-3.02.37-.63.41-1.11 1.04-1.36 1.75-.21.51-.15 1.07-.14 1.61.24 1.64 1.82 3.02 3.5 2.87 1.12-.01 2.19-.66 2.77-1.61.19-.33.4-.67.41-1.06.1-1.79.06-3.57.07-5.36.01-4.03-.01-8.05.02-12.07z",
  instagram:
    "M7 0h10a7 7 0 0 1 7 7v10a7 7 0 0 1-7 7H7a7 7 0 0 1-7-7V7a7 7 0 0 1 7-7Zm0 2.2A4.8 4.8 0 0 0 2.2 7v10A4.8 4.8 0 0 0 7 21.8h10a4.8 4.8 0 0 0 4.8-4.8V7A4.8 4.8 0 0 0 17 2.2Zm5 3.65a6.15 6.15 0 1 1 0 12.3 6.15 6.15 0 0 1 0-12.3Zm0 2.15a4 4 0 1 0 0 8 4 4 0 0 0 0-8Zm6.4-3.85a1.45 1.45 0 1 1 0 2.9 1.45 1.45 0 0 1 0-2.9Z",
  bluesky:
    "M12 10.8c-1.087-2.114-4.046-6.053-6.798-7.995C2.566.944 1.561 1.266.902 1.565.139 1.908 0 3.08 0 3.768c0 .69.378 5.65.624 6.479.815 2.736 3.713 3.66 6.383 3.364-3.912.58-7.387 2.005-2.83 7.078 5.013 5.19 6.87-1.113 7.823-4.308.953 3.195 2.05 9.271 7.733 4.308 4.267-4.308 1.172-6.498-2.74-7.078 2.67.297 5.568-.628 6.383-3.364.246-.828.624-5.79.624-6.478 0-.69-.139-1.861-.902-2.206-.659-.298-1.664-.62-4.3 1.24C16.046 4.748 13.087 8.687 12 10.8Z",
  github:
    "M12 .297c-6.63 0-12 5.373-12 12 0 5.303 3.438 9.8 8.205 11.385.6.113.82-.258.82-.577 0-.285-.01-1.04-.015-2.04-3.338.724-4.042-1.61-4.042-1.61C4.422 18.07 3.633 17.7 3.633 17.7c-1.087-.744.084-.729.084-.729 1.205.084 1.838 1.236 1.838 1.236 1.07 1.835 2.809 1.305 3.495.998.108-.776.417-1.305.76-1.605-2.665-.3-5.466-1.332-5.466-5.93 0-1.31.465-2.38 1.235-3.22-.135-.303-.54-1.523.105-3.176 0 0 1.005-.322 3.3 1.23.96-.267 1.98-.399 3-.405 1.02.006 2.04.138 3 .405 2.28-1.552 3.285-1.23 3.285-1.23.645 1.653.24 2.873.12 3.176.765.84 1.23 1.91 1.23 3.22 0 4.61-2.805 5.625-5.475 5.92.42.36.81 1.096.81 2.22 0 1.606-.015 2.896-.015 3.286 0 .315.21.69.825.57C20.565 22.092 24 17.592 24 12.297c0-6.627-5.373-12-12-12",
};

export function PlatformIcon({ platform, ...props }: { platform: PlatformId } & SVGProps<SVGSVGElement>) {
  return (
    <svg viewBox="0 0 24 24" fill="currentColor" fillRule="evenodd" aria-hidden="true" {...props}>
      <path d={MARKS[platform]} />
    </svg>
  );
}

const LINK_CLASS =
  "inline-flex max-w-full items-center gap-2 rounded-lg border border-[var(--mj-border)] bg-[var(--mj-surface)] px-3 py-1.5 text-sm text-[var(--mj-text-muted)] transition-colors hover:border-[var(--mj-gold)]/50 hover:text-[var(--mj-text)] [@media(pointer:coarse)]:min-h-10";

export function ProfileLinkList({
  links,
  text = english,
  onOpenUrl,
}: {
  links: ProfileLink[] | undefined;
  text?: HubText;
  /** The launcher opens links in the real browser; an anchor would navigate its webview. */
  onOpenUrl?: (url: string) => void;
}) {
  const { t } = text;
  // A newer hub can know a platform this build does not.
  const known = (links ?? []).filter((l) => l.platform in PLATFORMS);
  if (known.length === 0) return null;
  return (
    <ul className="flex flex-wrap gap-2">
      {known.map((link) => {
        const display = linkText(link, t("kit.profile.channel", "YouTube channel"));
        const label = t("kit.profile.link_label", "{platform}: {name}", { platform: PLATFORMS[link.platform].label, name: display });
        const content = (
          <>
            <PlatformIcon platform={link.platform} className="size-4 shrink-0" />
            <span className="truncate">{display}</span>
          </>
        );
        return (
          <li key={link.platform} className="min-w-0 max-w-full">
            {onOpenUrl ? (
              <button
                type="button"
                title={link.url}
                aria-label={label}
                onClick={() => onOpenUrl(link.url)}
                className={`${LINK_CLASS} cursor-pointer`}
              >
                {content}
              </button>
            ) : (
              <a
                href={link.url}
                target="_blank"
                rel="nofollow ugc noopener noreferrer"
                title={link.url}
                aria-label={label}
                className={LINK_CLASS}
              >
                {content}
              </a>
            )}
          </li>
        );
      })}
    </ul>
  );
}
