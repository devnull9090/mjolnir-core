import { cache } from "react";
import { headers } from "next/headers";
import Link from "next/link";
import type { Metadata } from "next";
import { Gamepad2, Lock, Shirt } from "lucide-react";
import { getCloudflareContext } from "@opennextjs/cloudflare";

import { LAUNCHER_LINK_TITLE } from "../../components/JoinButton";
import { ButtonLink, EmptyState, PageHeader, PageShell, Pill, PlayerAvatar } from "../../components/ui";
import { showJoinCode, lookupAllowed, noteLookupMiss } from "@/lib/api/lobby";
import { LOOK_MISSES, getLook, type LookDetail } from "@/lib/api/looks";
import { lookPieces } from "@/lib/look-names";
import { SITE_URL, marketingMetadata } from "@/lib/marketing";
import { pageViewer } from "@/lib/viewer";
import { LocalTime } from "../../matches/_components/LocalTime";
import { LookImage } from "../_components/LookImage";
import { CopyLink, LikeButton, LookReport } from "./LookActions";
import { LookOwner } from "./LookOwner";

/**
 * One shared look: its picture, the pieces it is made of, and the ways into
 * the game's Armory. The canonical address ends in the look's code; an id
 * works too.
 *
 * Rendered for whoever asks, because a private look and a picture under
 * review exist for their owner only.
 */
export const dynamic = "force-dynamic";

type Found =
  | { state: "found"; look: LookDetail; mine: boolean }
  | { state: "gone" }
  | { state: "limited" };

/** Once a request: the metadata and the page read the same answer. */
const load = cache(async (key: string): Promise<Found> => {
  const db = getCloudflareContext().env.DB as never;
  // Wrong codes are counted per address, here as in the API: a guess is the
  // only way to an unlisted look.
  const who = (await headers()).get("cf-connecting-ip") ?? "unknown";
  if (!(await lookupAllowed(db, who, LOOK_MISSES))) return { state: "limited" };
  const viewer = await pageViewer();
  const look = await getLook(db, key, viewer);
  if (!look) {
    await noteLookupMiss(db, who, LOOK_MISSES);
    return { state: "gone" };
  }
  return { state: "found", look, mine: viewer?.id === look.owner.id };
});

type Params = { params: Promise<{ key: string }> };

async function keyOf(params: Params["params"]): Promise<string> {
  const { key } = await params;
  try {
    return decodeURIComponent(key);
  } catch {
    return key;
  }
}

export async function generateMetadata({ params }: Params): Promise<Metadata> {
  const found = await load(await keyOf(params));
  if (found.state !== "found") {
    return { title: "Look | MJOLNIR Core", robots: { index: false, follow: false } };
  }
  const l = found.look;
  const title = `${l.name} by ${l.owner.name}`;
  const description =
    l.description ??
    `${lookPieces(l.look)
      .slice(0, 4)
      .map((p) => `${p.slot}: ${p.name}`)
      .join(", ")}. A look for Halo: Campaign Evolved on MJOLNIR.`;
  const base = marketingMetadata(`${title} | MJOLNIR Core`, description, `/looks/${l.code}`);
  // Only an approved render goes out in a link preview, whoever is asking.
  const images =
    l.image_status === "approved" && l.image_url
      ? [{ url: SITE_URL + l.image_url, alt: title }]
      : base.openGraph?.images;
  const shared = l.visibility === "public" && l.status === "published";
  return {
    ...base,
    openGraph: { ...base.openGraph, title, images },
    twitter: { card: "summary_large_image", title, description, images },
    ...(shared ? {} : { robots: { index: false, follow: false } }),
  };
}

export default async function LookPage({ params }: Params) {
  const found = await load(await keyOf(params));

  if (found.state !== "found") {
    const limited = found.state === "limited";
    return (
      <PageShell width="3xl">
        <PageHeader eyebrow="Armory" title={limited ? "Too many tries" : "No look here"} />
        <EmptyState
          icon={Shirt}
          title={limited ? "Try again in an hour" : "Nothing is shared under this code"}
          action={<ButtonLink href="/looks">Browse looks</ButtonLink>}
        >
          {limited
            ? "Too many codes from your network led nowhere."
            : "The look was deleted or made private, or the code is wrong."}
        </EmptyState>
      </PageShell>
    );
  }

  const { look: l, mine } = found;
  const pieces = lookPieces(l.look);
  const picture = l.image_url ?? l.thumb_url;

  return (
    <PageShell>
      <PageHeader
        back={{ href: "/looks", label: "Looks" }}
        title={l.name}
        description={l.description ?? undefined}
        actions={
          l.visibility !== "private" && l.status === "published" ? (
            <>
              <LikeButton id={l.id} liked={l.liked} count={l.like_count} />
              <CopyLink path={`/looks/${l.code}`} />
            </>
          ) : undefined
        }
      >
        <div className="flex flex-wrap items-center gap-x-4 gap-y-2 text-sm text-text-muted">
          <Link
            href={`/users/${l.owner.id}`}
            className="inline-flex items-center gap-2 font-medium text-foreground hover:text-gold"
          >
            <PlayerAvatar name={l.owner.name} user={l.owner} size="sm" />
            {l.owner.name}
          </Link>
          <LocalTime sql={l.published_at ?? l.created_at} />
          {l.save_count > 0 && (
            <span className="tabular-nums">
              Opened in game {l.save_count} time{l.save_count === 1 ? "" : "s"}
            </span>
          )}
          {l.extended && <Pill tone="gold">Mixed helmet</Pill>}
          {l.visibility !== "public" && (
            <Pill>
              <Lock aria-hidden className="h-3 w-3" />
              {l.visibility === "private" ? "Only you can see this" : "Unlisted"}
            </Pill>
          )}
          {l.status === "hidden" && <Pill tone="red">Hidden for review</Pill>}
        </div>
      </PageHeader>

      <div className="overflow-hidden rounded-2xl border border-border">
        <LookImage src={picture} alt={picture ? `${l.name}, as rendered in game` : ""} priority />
      </div>
      {!picture && <p className="mt-3 text-sm text-text-muted">There is no picture of this look yet.</p>}
      {mine && l.image_status === "pending" && (
        <p className="mt-3 text-sm text-text-muted">
          {l.visibility === "private"
            ? "Only you can see this picture. A moderator looks at it once you share the look."
            : "Only you can see this picture until a moderator has looked at it. The look itself is already up."}
        </p>
      )}
      {mine && l.image_status === "rejected" && (
        <p className="mt-3 text-sm text-text-muted">A moderator turned this picture down. Send another one below.</p>
      )}

      <div className="mt-8 grid gap-8 lg:grid-cols-[minmax(0,1fr)_22rem]">
        <section aria-labelledby="pieces">
          <h2 id="pieces" className="mb-3 text-xl font-bold text-foreground">
            Pieces
          </h2>
          <dl className="divide-y divide-border border-y border-border">
            {pieces.map((p) => (
              <div key={p.slot + p.tag} className="flex flex-wrap items-baseline gap-x-4 gap-y-0.5 py-3">
                <dt className="w-40 shrink-0 text-sm text-text-muted">{p.slot}</dt>
                <dd className="min-w-0 flex-1">
                  <Link
                    href={`/looks?item=${encodeURIComponent(p.tag)}`}
                    title={`Looks that use ${p.name}`}
                    className="font-semibold text-foreground hover:text-gold"
                  >
                    {p.name}
                  </Link>
                  {p.unlock && <span className="ml-3 text-sm text-text-muted">{p.unlock}</span>}
                </dd>
              </div>
            ))}
            {l.look.armor?.color && (
              <div className="flex flex-wrap items-baseline gap-x-4 gap-y-0.5 py-3">
                <dt className="w-40 shrink-0 text-sm text-text-muted">Custom color</dt>
                <dd className="flex min-w-0 flex-1 items-center gap-2 font-semibold uppercase tabular-nums text-foreground">
                  <span
                    aria-hidden
                    className="h-4 w-4 rounded border border-border"
                    style={{ backgroundColor: l.look.armor.color }}
                  />
                  {l.look.armor.color}
                </dd>
              </div>
            )}
          </dl>
          {l.look.armor?.color && (
            <p className="mt-3 max-w-prose text-sm text-text-muted">
              Players without MJOLNIR see the armor set&apos;s own color in place of this one.
            </p>
          )}
          {l.extended && (
            <p className="mt-3 max-w-prose text-sm text-text-muted">
              This look pairs a helmet with another set&apos;s armor. Other players need MJOLNIR to see the mix.
            </p>
          )}
        </section>

        <section
          aria-labelledby="wear"
          className="h-fit rounded-2xl border border-border bg-surface/60 p-5 sm:p-6"
        >
          <h2 id="wear" className="text-xl font-bold text-foreground">
            Wear it
          </h2>
          <a
            href={`mjolnir://look/${l.code}`}
            title={LAUNCHER_LINK_TITLE.replace(/ \(.*\)$/, "")}
            className="mt-4 inline-flex min-h-12 w-full items-center justify-center gap-2 rounded-xl bg-gold px-6 text-base font-bold text-background transition-all hover:brightness-110"
          >
            <Gamepad2 aria-hidden className="h-4 w-4" />
            Open in game
          </a>
          <p className="mt-3 text-sm text-text-muted">
            Opens the MJOLNIR launcher and previews the look in the Armory. Nothing changes until you press Equip.
          </p>
          <p className="mt-5 text-sm text-text-muted">Or type this code in the Armory:</p>
          <p className="mt-2">
            <code className="inline-block select-all rounded-lg border border-border-bright bg-background px-4 py-2 font-mono text-xl font-bold tracking-[0.16em] text-gold">
              {showJoinCode(l.code)}
            </code>
          </p>
          <p className="mt-5 border-t border-border pt-4 text-sm text-foreground">
            Rewards you have not earned show in MJOLNIR matches only. Pieces from an edition you do not have are skipped, and you keep what you
            were wearing there.
          </p>
        </section>
      </div>

      {mine ? (
        <LookOwner look={l} />
      ) : (
        <div className="mt-10">
          <LookReport id={l.id} />
        </div>
      )}
    </PageShell>
  );
}
