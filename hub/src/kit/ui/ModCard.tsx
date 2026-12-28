/**
 * One mod, as a card. The website links its cards to the mod page; the
 * launcher opens a detail pane and hangs an Install button off the same
 * card, so the card takes either an `href` or an `onSelect`, plus an
 * optional action slot.
 *
 * A mod with a gallery leads with its first still. The URL is hub-relative,
 * so it resolves through the context's client: same-origin on the website,
 * mjolnircore.com in the launcher.
 */
import type { ReactNode } from "react";

import type { Mod } from "../types";
import { DownloadIcon } from "./icons";
import { Avatar } from "./Avatar";
import { useHub, useHubText } from "./context";
import { Badge, Stars, TypeBadge } from "./primitives";

export function ModCard({
  mod,
  href,
  onSelect,
  action,
  badges,
  selected = false,
}: {
  mod: Mod;
  href?: string;
  onSelect?: () => void;
  /** Right-hand slot: Install/Update in the launcher, nothing on the web. */
  action?: ReactNode;
  /** Extra badges, e.g. "installed" or a conflict marker. */
  badges?: ReactNode;
  selected?: boolean;
}) {
  const { categoryName, formatCount, t } = useHubText();
  const { client } = useHub();
  const body = (
    <>
      {mod.cover_url && (
        // Plain <img>, not next/image: the launcher's Vite build renders
        // this card too. Decorative: the name beside it says what it is.
        <div className="shrink-0 w-28 aspect-video rounded-lg overflow-hidden bg-[var(--mj-surface-hover)] border border-[var(--mj-border)]">
          {/* eslint-disable-next-line @next/next/no-img-element */}
          <img
            src={client.absolute(mod.cover_url)}
            alt=""
            loading="lazy"
            className="w-full h-full object-cover transition-transform duration-300 group-hover:scale-105 motion-reduce:transition-none motion-reduce:group-hover:scale-100"
          />
        </div>
      )}
      <div className="flex-1 min-w-0">
        <div className="flex items-center gap-2 flex-wrap">
          <span className="font-semibold text-[var(--mj-text)] truncate transition-colors group-hover:text-[var(--mj-gold)]">
            {mod.name}
          </span>
          <TypeBadge type={mod.type} />
          {mod.map_code && (
            <Badge tone="gold" title={t("kit.card.map_code", "Map codename")} className="font-mono">
              {mod.map_code}
            </Badge>
          )}
          <Badge>{categoryName(mod.category)}</Badge>
          {mod.nsfw && <Badge tone="red">{t("kit.card.nsfw", "nsfw")}</Badge>}
          {badges}
        </div>
        <p className="text-sm text-[var(--mj-text-muted)] mt-1 line-clamp-2">
          {mod.summary ?? t("kit.card.no_summary", "No summary.")}
        </p>
        <div className="flex items-center gap-3 mt-2 text-xs text-[var(--mj-text-dim)]">
          {/* The author is shown, not linked: the card as a whole is already
              an anchor to the mod, and an anchor cannot nest another. Their
              name is clickable on the mod page itself. */}
          <span className="inline-flex items-center gap-1.5 min-w-0">
            <Avatar url={mod.author_avatar} size="xs" />
            <span className="truncate">{mod.author}</span>
          </span>
          <span className="inline-flex items-center gap-1 tabular-nums">
            <DownloadIcon className="w-3 h-3" />
            {formatCount(mod.download_count)}
          </span>
          <Stars value={mod.rating_mean} count={mod.rating_count} />
        </div>
      </div>
      {action && (
        // The card as a whole is clickable; the action inside it is its own
        // control, so its clicks must not also open the detail view.
        <div
          className="shrink-0 flex items-center"
          onClick={(e) => e.stopPropagation()}
          onKeyDown={(e) => e.stopPropagation()}
        >
          {action}
        </div>
      )}
    </>
  );

  const className = `group w-full text-left bg-[var(--mj-surface)] border rounded-xl p-4 flex items-start gap-3.5 transition-all duration-200 hover:-translate-y-0.5 hover:shadow-[0_12px_28px_-14px_rgba(0,0,0,0.7)] motion-reduce:transition-none motion-reduce:hover:translate-y-0 ${
    selected
      ? "border-[var(--mj-gold)]/60 shadow-[0_0_0_1px_rgba(212,168,67,0.18)]"
      : "border-[var(--mj-border)] hover:border-[var(--mj-gold)]/45"
  }`;

  if (href) {
    return (
      <a href={href} className={className}>
        {body}
      </a>
    );
  }
  if (onSelect) {
    return (
      <div
        role="button"
        tabIndex={0}
        onClick={onSelect}
        onKeyDown={(e) => {
          if (e.key === "Enter" || e.key === " ") {
            e.preventDefault();
            onSelect();
          }
        }}
        className={`${className} cursor-pointer`}
      >
        {body}
      </div>
    );
  }
  return <div className={className}>{body}</div>;
}
