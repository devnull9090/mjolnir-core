import { cache } from "react";
import type { Metadata } from "next";
import Link from "next/link";
import { ArrowLeft, Radio, Signal, Users } from "lucide-react";
import { getCloudflareContext } from "@opennextjs/cloudflare";

import { JoinButton } from "../../components/JoinButton";
import { ButtonLink, EmptyState, MapCover, PageHeader, PageShell, Pill, SectionHeading } from "../../components/ui";
import { LocalTime } from "../../matches/_components/LocalTime";
import { MatchGrid } from "../../matches/_components/MatchCard";
import { GAME_TYPE_NAMES } from "@/kit/types";
import { HEARTBEAT_SECONDS, findListedLobby, showJoinCode } from "@/lib/api/lobby";
import type { SharedLobby } from "@/lib/api/lobby";
import { listMaps } from "@/lib/api/maps";
import { listMatches } from "@/lib/api/matches";
import { MULTIPLAYER_IMAGES, SITE_URL } from "@/lib/marketing";
import { matchRules } from "@/lib/match-rules";
import { AutoRefresh } from "./AutoRefresh";
import { LiveScoreboard } from "./LiveScoreboard";

/**
 * One public live game: what a card on /games opens. The map, how full it is,
 * the host's rules, Join, and the matches this lobby has already finished. It
 * re-reads itself as often as a host reports, so it follows the lobby from
 * match to match.
 *
 * Who is playing and the score come with the host's heartbeat while a match
 * runs (`live`); a host with older mods sends none, and the page does without.
 *
 * `id` is a public lobby's id. A private game has only its share page,
 * /join/<code>. Never indexed, never cached: a game is live or it is over.
 */
export const dynamic = "force-dynamic";

/** How far back this lobby's finished matches are looked for. */
const PLAYED_WITHIN_MS = 24 * 3600 * 1000;
const PLAYED_SHOWN = 6;

function num(v: unknown): number | null {
  return v === undefined || v === null || v === "" ? null : Number(v);
}

/** Once a request: the metadata and the page read the same answer. */
const load = cache(async (id: string) => {
  const { env, cf } = getCloudflareContext();
  const db = env.DB as never;
  const place = cf as Record<string, unknown> | undefined;
  const lobby = await findListedLobby(db, id, { latitude: num(place?.latitude), longitude: num(place?.longitude) });
  const map = lobby ? ((await listMaps(db, { code: lobby.map_code }))[0] ?? null) : null;
  return { lobby, map };
});

/** The matches played under this lobby, newest first; they outlive it. */
async function played(id: string) {
  const { env } = getCloudflareContext();
  const since = new Date(Date.now() - PLAYED_WITHIN_MS).toISOString().slice(0, 19).replace("T", " ");
  return (await listMatches(env.DB as never, { lobby: id, since, limit: PLAYED_SHOWN })).matches;
}

function what(l: SharedLobby): string {
  return `${GAME_TYPE_NAMES[l.game_type] ?? l.game_type} on ${l.map_title ?? l.map_code}`;
}

export async function generateMetadata({ params }: { params: Promise<{ id: string }> }): Promise<Metadata> {
  const { id } = await params;
  const { lobby: l, map } = await load(id);
  const robots = { index: false, follow: true };
  if (!l) {
    return {
      title: "Game ended | MJOLNIR Core",
      description: "This game has ended. See what is live on the games page.",
      robots,
    };
  }
  const title = `${l.name}: ${what(l)}`;
  const description =
    `${l.players} of ${l.max_players} players, ${l.state === "in_game" ? "match under way" : "in the lobby"}. ` +
    `Hosted by ${l.host}.`;
  const images = [{ url: map?.cover_url ? SITE_URL + map.cover_url : MULTIPLAYER_IMAGES.bloodGulch, alt: what(l) }];
  return {
    title: `${title} | MJOLNIR Core`,
    description,
    robots,
    openGraph: { title, description, url: `${SITE_URL}/games/${l.id}`, siteName: "MJOLNIR Core", type: "website", images },
    twitter: { card: "summary_large_image", title, description, images },
  };
}

export default async function GamePage({ params }: { params: Promise<{ id: string }> }) {
  const { id } = await params;
  const [{ lobby: l, map }, matches] = await Promise.all([load(id), played(id)]);

  const back = (
    <Link href="/games" className="mb-4 inline-flex min-h-9 items-center gap-1.5 text-sm font-semibold text-text-muted hover:text-foreground">
      <ArrowLeft aria-hidden className="h-4 w-4" />
      Live games
    </Link>
  );
  const history = matches.length > 0 && (
    <section aria-labelledby="played" className="mt-10">
      <SectionHeading id="played">Finished in this lobby</SectionHeading>
      <MatchGrid matches={matches} />
    </section>
  );

  if (!l) {
    return (
      <PageShell>
        {back}
        <PageHeader eyebrow="Multiplayer game" title="This game has ended" />
        <EmptyState icon={Radio} title="No longer live" action={<ButtonLink href="/games">See live games</ButtonLink>}>
          The host closed the game or stopped listing it.
          {matches.length > 0 ? " The matches it finished are below." : " Finished matches are in the match history."}
        </EmptyState>
        {history}
      </PageShell>
    );
  }

  const full = l.state === "full" || l.players >= l.max_players;
  const fill = Math.min(100, Math.round((l.players / Math.max(1, l.max_players)) * 100));
  const rules = matchRules(l.settings, l.game_type);
  const mapName = l.map_title ?? l.map_code;

  return (
    <PageShell>
      <AutoRefresh seconds={HEARTBEAT_SECONDS} />
      {back}
      <PageHeader
        eyebrow={
          <span className="inline-flex items-center gap-2">
            <span aria-hidden className="h-2 w-2 animate-pulse rounded-full bg-accent-green motion-reduce:animate-none" />
            Live now
          </span>
        }
        title={l.name}
        description={
          <>
            {what(l)}, hosted by {l.host}.
          </>
        }
      />

      <article className="overflow-hidden rounded-2xl border border-border bg-surface md:flex">
        <MapCover src={map?.cover_url ?? null} code={l.map_code} priority className="md:w-1/2 md:shrink-0 md:!aspect-auto" />
        <div className="flex min-w-0 flex-1 flex-col gap-5 p-5 sm:p-6">
          <div className="flex flex-wrap items-center gap-2">
            {l.state === "in_game" ? (
              <Pill tone="gold">Match under way</Pill>
            ) : (
              <Pill tone="green">In the lobby</Pill>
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

          <dl className="grid grid-cols-2 gap-x-6 gap-y-4 border-t border-border pt-5 text-sm">
            <Fact label="Map">
              {map ? (
                <Link href={`/mods/${map.slug}`} className="text-gold hover:underline">
                  {mapName}
                </Link>
              ) : (
                mapName
              )}
              {l.map_version && <span className="ml-1.5 font-normal text-text-muted">{l.map_version}</span>}
            </Fact>
            <Fact label="Game type">{GAME_TYPE_NAMES[l.game_type] ?? l.game_type}</Fact>
            {rules.map((r) => (
              <Fact key={r.label} label={r.label}>
                {r.value}
              </Fact>
            ))}
            <Fact label="Listed">
              <LocalTime sql={l.created_at} />
            </Fact>
            {l.code && (
              <Fact label="Join code">
                <code className="select-all font-mono tracking-wider text-gold">{showJoinCode(l.code)}</code>
              </Fact>
            )}
          </dl>

          <p className="text-sm text-text-muted">
            Join opens the MJOLNIR launcher, which starts the game and takes you in. In the game, use MULTIPLAYER,
            then FIND GAMES. New here?{" "}
            <Link href="/multiplayer" className="font-semibold text-gold hover:underline">
              Get multiplayer
            </Link>
            .
          </p>
        </div>
      </article>

      {l.live && <LiveScoreboard live={l.live} />}

      {history}
    </PageShell>
  );
}

function Fact({ label, children }: { label: string; children: React.ReactNode }) {
  return (
    <div className="min-w-0">
      <dt className="text-xs text-text-muted">{label}</dt>
      <dd className="mt-0.5 break-words font-semibold text-foreground">{children}</dd>
    </div>
  );
}
