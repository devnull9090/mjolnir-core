import { cache } from "react";
import Link from "next/link";
import { notFound } from "next/navigation";
import type { Metadata } from "next";
import { ArrowLeft, ArrowRight, Clock, Film, Swords } from "lucide-react";
import { getCloudflareContext } from "@opennextjs/cloudflare";

import { PageShell, Pill, PlayerAvatar } from "../../components/ui";
import { GAME_TYPE_NAMES } from "@/kit/types";
import { getReplay } from "@/lib/api/replays";
import { marketingMetadata } from "@/lib/marketing";
import { LocalTime } from "../../matches/_components/LocalTime";
import { TheaterReplayCard } from "../../matches/_components/TheaterReplayCard";
import { duration } from "../../matches/_components/format";

const loadReplay = cache((id: string) => {
  const { env } = getCloudflareContext();
  return getReplay(env.DB as never, id);
});

export const dynamic = "force-dynamic";

export async function generateMetadata({ params }: { params: Promise<{ id: string }> }): Promise<Metadata> {
  const replay = await loadReplay((await params).id);
  if (!replay) return { title: "Replay | MJOLNIR Core" };
  const mapName = replay.map_title ?? replay.map_code;
  const mode = GAME_TYPE_NAMES[replay.game_type] ?? replay.game_type;
  return {
    ...marketingMetadata(
      `${mode} on ${mapName} | Theater Replay | MJOLNIR Core`,
      `Watch ${replay.film_name} (${duration(replay.duration_ms)}) in Halo: Campaign Evolved Theater Mode.`,
      `/replays/${replay.id}`,
    ),
    robots: { index: false },
  };
}

export default async function ReplayDetailPage({
  params,
}: {
  params: Promise<{ id: string }>;
}) {
  const replay = await loadReplay((await params).id);
  if (!replay) notFound();

  const mapName = replay.map_title ?? replay.map_code;
  const mode = GAME_TYPE_NAMES[replay.game_type] ?? replay.game_type;

  return (
    <PageShell>
      <Link
        href="/replays"
        className="mb-4 inline-flex items-center gap-1.5 text-sm text-text-muted transition-colors hover:text-foreground"
      >
        <ArrowLeft aria-hidden className="h-4 w-4" />
        Theater replays
      </Link>

      <header className="relative mb-10 overflow-hidden rounded-3xl border border-border bg-surface">
        {replay.cover_url && (
          // eslint-disable-next-line @next/next/no-img-element
          <img
            src={replay.cover_url}
            alt=""
            width={1280}
            height={720}
            fetchPriority="high"
            className="absolute inset-0 h-full w-full object-cover opacity-55"
          />
        )}
        <div aria-hidden className="absolute inset-0 bg-gradient-to-r from-background via-background/85 to-background/25" />
        <div aria-hidden className="absolute inset-0 bg-gradient-to-t from-background/90 to-transparent" />
        <div className="relative flex flex-col gap-6 p-6 sm:p-8 md:p-10 lg:flex-row lg:items-end lg:justify-between">
          <div className="min-w-0">
            <div className="mb-3 flex flex-wrap gap-2">
              <Pill tone="gold">
                <Film aria-hidden className="h-3.5 w-3.5" />
                Theater Replay
              </Pill>
              <Pill>{mode}</Pill>
            </div>
            <h1 className="text-3xl font-black tracking-tight text-foreground text-balance sm:text-4xl md:text-5xl">
              {mode} on {mapName}
            </h1>
            <ul className="mt-4 flex flex-wrap items-center gap-x-5 gap-y-2 text-sm text-text-muted">
              <li>
                <LocalTime sql={replay.created_at} />
              </li>
              <li className="inline-flex items-center gap-1.5 tabular-nums">
                <Clock aria-hidden className="h-4 w-4" />
                {duration(replay.duration_ms)}
              </li>
              <li className="font-mono text-xs">{replay.film_name}</li>
              {replay.uploader && (
                <li className="inline-flex items-center gap-2 text-foreground">
                  <PlayerAvatar name={replay.uploader.name} user={replay.uploader} size="xs" />
                  <span>{replay.uploader.name}</span>
                </li>
              )}
            </ul>
          </div>

          {replay.match_id && (
            <Link
              href={`/matches/${replay.match_id}`}
              className="inline-flex shrink-0 items-center gap-2 rounded-xl border border-gold/40 bg-surface-raised/90 px-4 py-2.5 text-sm font-semibold text-gold transition-colors hover:bg-gold hover:text-background"
            >
              <Swords aria-hidden className="h-4 w-4" />
              View Full Match Report
              <ArrowRight aria-hidden className="h-4 w-4" />
            </Link>
          )}
        </div>
      </header>

      <TheaterReplayCard replay={replay} />
    </PageShell>
  );
}
