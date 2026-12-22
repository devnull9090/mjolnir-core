import Link from "next/link";
import { Heart } from "lucide-react";

import { PlayerAvatar, Pill } from "../../components/ui";
import type { LookSummary } from "@/lib/api/looks";
import { LookImage } from "./LookImage";

/** A look in a grid: its picture, name, maker and likes. */
export function LookCard({
  look,
  priority = false,
  showOwner = true,
}: {
  look: LookSummary;
  priority?: boolean;
  showOwner?: boolean;
}) {
  return (
    <article className="group card-lift relative flex w-full flex-col overflow-hidden rounded-2xl border border-border bg-surface hover:border-gold/40">
      <div className="relative">
        <LookImage src={look.thumb_url ?? look.image_url} priority={priority} />
        {look.extended && (
          <div className="absolute left-3 top-3">
            <Pill tone="solid">Mixed helmet</Pill>
          </div>
        )}
      </div>
      <div className="flex flex-1 flex-col gap-2 p-4">
        <h3 className="truncate text-lg font-bold text-foreground">{look.name}</h3>
        <div className="mt-auto flex items-center justify-between gap-3 text-xs text-text-muted">
          {showOwner ? (
            <span className="inline-flex min-w-0 items-center gap-2">
              <PlayerAvatar name={look.owner.name} user={look.owner} size="xs" />
              <span className="truncate font-medium text-foreground">{look.owner.name}</span>
            </span>
          ) : (
            <span />
          )}
          <span className="inline-flex shrink-0 items-center gap-1 tabular-nums">
            <Heart aria-hidden className="h-3.5 w-3.5" />
            {look.like_count}
            <span className="sr-only">likes</span>
          </span>
        </div>
      </div>
      <Link
        href={`/looks/${look.code}`}
        aria-label={showOwner ? `${look.name} by ${look.owner.name}` : look.name}
        className="absolute inset-0 z-[1] rounded-2xl focus-visible:-outline-offset-2"
      />
    </article>
  );
}
