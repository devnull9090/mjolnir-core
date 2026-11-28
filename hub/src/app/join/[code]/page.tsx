import { cache } from "react";
import { headers } from "next/headers";
import type { Metadata } from "next";
import { Download, Lock, Radio, Signal, Users } from "lucide-react";
import { getCloudflareContext } from "@opennextjs/cloudflare";

import { JoinButton } from "../../components/JoinButton";
import { ButtonLink, EmptyState, MapCover, PageHeader, PageShell, Pill } from "../../components/ui";
import { GAME_TYPE_NAMES } from "@/kit/types";
import { findLobby, lookupAllowed, noteLookupMiss, showJoinCode } from "@/lib/api/lobby";
import type { SharedLobby } from "@/lib/api/lobby";
import { listMaps } from "@/lib/api/maps";
import { MULTIPLAYER_IMAGES, SITE_URL } from "@/lib/marketing";

/**
 * What a share link opens: mjolnircore.com/join/<code>, the link a host
 * copies in the lobby (COPY SHARE LINK, or a private game's JOIN CODE) and
 * pastes into Discord. It shows the game and hands the join to the launcher
 * through `mjolnir://join/<lobby id>`, the hand-off the games page uses, so
 * a click is all it takes; the code itself is here too, for typing into FIND
 * GAMES.
 *
 * `code` is a join code in any spelling, or a lobby id. A private game is
 * found the same way and no other. Never indexed, never cached: a game is
 * live or it is over.
 */
export const dynamic = "force-dynamic";

function num(v: unknown): number | null {
  return v === undefined || v === null || v === "" ? null : Number(v);
}

type Found =
  | { state: "found"; lobby: SharedLobby; coverUrl: string | null }
  | { state: "gone" }
  | { state: "limited" };

/** Once a request: the metadata and the page read the same answer. */
const load = cache(async (key: string): Promise<Found> => {
  const { env, cf } = getCloudflareContext();
  const db = env.DB as never;
  // Wrong codes are counted per address (lib/api/lobby.ts), here as in the API.
  const who = (await headers()).get("cf-connecting-ip") ?? "unknown";
  if (!(await lookupAllowed(db, who))) return { state: "limited" };
  const me = {
    latitude: num((cf as Record<string, unknown> | undefined)?.latitude),
    longitude: num((cf as Record<string, unknown> | undefined)?.longitude),
  };
  const lobby = key.length <= 64 ? await findLobby(db, key, me) : null;
  if (!lobby) {
    await noteLookupMiss(db, who);
    return { state: "gone" };
  }
  const maps = await listMaps(db);
  return { state: "found", lobby, coverUrl: maps.find((m) => m.code === lobby.map_code)?.cover_url ?? null };
});

function what(l: SharedLobby): string {
  return `${GAME_TYPE_NAMES[l.game_type] ?? l.game_type} on ${l.map_title ?? l.map_code}`;
}

export async function generateMetadata({ params }: { params: Promise<{ code: string }> }): Promise<Metadata> {
  const found = await load(decodeURIComponent((await params).code));
  // A code is an invitation, not a page for search results.
  const robots = { index: false, follow: false };
  if (found.state !== "found") {
    return {
      title: "Game invite | MJOLNIR Core",
      description: "This game has ended, or the link is wrong. See what is live on the games page.",
      robots,
    };
  }
  const l = found.lobby;
  const title = `Join ${l.name}: ${what(l)}`;
  const description =
    `${l.players} of ${l.max_players} players, ${l.state === "in_game" ? "match under way" : "in the lobby"}. ` +
    `Hosted by ${l.host}. Opens in the MJOLNIR launcher.`;
  const url = `${SITE_URL}/join/${l.code ?? l.id}`;
  const images = [{ url: found.coverUrl ? SITE_URL + found.coverUrl : MULTIPLAYER_IMAGES.bloodGulch, alt: what(l) }];
  return {
    title: `${title} | MJOLNIR Core`,
    description,
    robots,
    openGraph: { title, description, url, siteName: "MJOLNIR Core", type: "website", images },
    twitter: { card: "summary_large_image", title, description, images },
  };
}

export default async function JoinPage({ params }: { params: Promise<{ code: string }> }) {
  const found = await load(decodeURIComponent((await params).code));

  if (found.state !== "found") {
    return (
      <PageShell width="3xl">
        <PageHeader eyebrow="Game invite" title={found.state === "limited" ? "Too many tries" : "This game has ended"} />
        <EmptyState
          icon={Radio}
          title={found.state === "limited" ? "Try again in an hour" : "Nothing is hosted under this link"}
          action={<ButtonLink href="/games">See live games</ButtonLink>}
        >
          {found.state === "limited"
            ? "Too many links or codes from your network led nowhere. Ask the host for a fresh link."
            : "The host closed the game, or made a new link. Ask them for the new one, or find another game."}
        </EmptyState>
      </PageShell>
    );
  }

  const { lobby: l, coverUrl } = found;
  const full = l.state === "full" || l.players >= l.max_players;
  const fill = Math.min(100, Math.round((l.players / Math.max(1, l.max_players)) * 100));

  return (
    <PageShell width="3xl">
      <PageHeader
        eyebrow={
          <span className="inline-flex items-center gap-2">
            <span aria-hidden className="h-2 w-2 animate-pulse rounded-full bg-accent-green motion-reduce:animate-none" />
            Game invite
          </span>
        }
        title={l.name}
        description={
          <>
            {what(l)}, hosted by {l.host}.
          </>
        }
      />

      {/* The picture beside the facts on a wide screen, so Join is in view without scrolling. */}
      <article className="overflow-hidden rounded-2xl border border-border bg-surface sm:flex">
        <MapCover src={coverUrl} code={l.map_code} priority className="sm:w-2/5 sm:shrink-0 sm:!aspect-auto" />
        <div className="flex min-w-0 flex-1 flex-col gap-5 p-5 sm:p-6">
          <div className="flex flex-wrap items-center gap-2">
            {l.state === "in_game" ? (
              <Pill tone="gold">Match under way</Pill>
            ) : (
              <Pill tone="green">
                <span aria-hidden className="h-1.5 w-1.5 animate-pulse rounded-full bg-accent-green motion-reduce:animate-none" />
                In the lobby
              </Pill>
            )}
            {l.unlisted && (
              <Pill>
                <Lock aria-hidden className="h-3 w-3" />
                Private game
              </Pill>
            )}
            {full && <Pill tone="red">Full</Pill>}
          </div>

          <div className="flex flex-wrap items-end justify-between gap-4">
            <div className="min-w-0 flex-1 text-sm text-text-muted">
              <p className="flex flex-wrap items-center gap-x-4 gap-y-1">
                <span className="inline-flex items-center gap-1.5 text-base font-semibold text-foreground">
                  <Users aria-hidden className="h-4 w-4" />
                  {l.players}/{l.max_players}
                  <span className="sr-only">players</span>
                </span>
                <span className="inline-flex items-center gap-1.5 whitespace-nowrap" title="Estimated ping">
                  <Signal aria-hidden className="h-4 w-4" />
                  <span className="sr-only">Ping </span>
                  {l.ping_ms === null ? "?" : `~${l.ping_ms} ms`}
                </span>
              </p>
              <div aria-hidden className="mt-2 h-1.5 w-full max-w-64 overflow-hidden rounded-full bg-surface-hover">
                <div className={`h-full rounded-full ${full ? "bg-text-dim" : "bg-gold"}`} style={{ width: `${fill}%` }} />
              </div>
            </div>
            <JoinButton lobbyId={l.id} full={full} size="large" />
          </div>

          <p className="text-sm text-text-muted">
            Join opens the MJOLNIR launcher, which starts the game and takes you in. If the map is not installed yet,
            the game downloads it first.
            {l.unlisted && " A private game needs MJOLNIR Lobby 0.38.0 or newer; the launcher updates it for you."}
          </p>
        </div>
      </article>

      {l.code && (
        <section aria-labelledby="by-code" className="mt-8 rounded-2xl border border-border bg-surface/60 p-5 sm:p-6">
          <h2 id="by-code" className="text-xs font-bold uppercase tracking-[0.14em] text-text-muted">
            Or join from inside the game
          </h2>
          <p className="mt-3 text-sm text-text-muted">
            MULTIPLAYER, then FIND GAMES, then type this into JOIN WITH CODE:
          </p>
          <p className="mt-3">
            <code className="inline-block select-all rounded-lg border border-border-bright bg-background px-4 py-2 font-mono text-2xl font-bold tracking-[0.2em] text-gold">
              {showJoinCode(l.code)}
            </code>
          </p>
        </section>
      )}

      <section aria-labelledby="new-here" className="mt-8 flex flex-wrap items-center justify-between gap-4">
        <div className="min-w-0">
          <h2 id="new-here" className="font-bold text-foreground">
            New here?
          </h2>
          <p className="text-sm text-text-muted">
            MJOLNIR adds multiplayer to Halo: Campaign Evolved. Get the launcher, then open this link again.
          </p>
        </div>
        <ButtonLink href="/multiplayer" variant="secondary">
          <Download aria-hidden className="h-4 w-4" />
          Get multiplayer
        </ButtonLink>
      </section>
    </PageShell>
  );
}
