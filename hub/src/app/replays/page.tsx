import Link from "next/link";
import { Clock, Download, Film, Sparkles, Swords } from "lucide-react";
import { getCloudflareContext } from "@opennextjs/cloudflare";

import {
  ButtonLink,
  EmptyState,
  FilterBar,
  FilterChips,
  MapCover,
  PageHeader,
  PageShell,
  Pager,
  Pill,
  PlayerAvatar,
  SelectNav,
} from "../components/ui";
import { GAME_TYPE_NAMES } from "@/kit/types";
import { listMaps } from "@/lib/api/maps";
import { listReplays } from "@/lib/api/replays";
import { GAME_MODES, modeLabel, parseMapCode, parseMode, withQuery } from "@/lib/filters";
import { marketingMetadata } from "@/lib/marketing";
import { LocalTime } from "../matches/_components/LocalTime";
import { duration } from "../matches/_components/format";

export const metadata = marketingMetadata(
  "Theater Replays | Halo Campaign Evolved | MJOLNIR Core",
  "Browse, download, and launch community Saved Film replays in Halo: Campaign Evolved Theater Mode.",
  "/replays",
);

export const dynamic = "force-dynamic";

function mib(bytes: number): string {
  if (bytes >= 1024 * 1024) return `${(bytes / (1024 * 1024)).toFixed(2)} MiB`;
  return `${Math.max(1, Math.round(bytes / 1024))} KiB`;
}

export default async function ReplaysPage({
  searchParams,
}: {
  searchParams: Promise<{ map?: string; mode?: string; before?: string }>;
}) {
  const params = await searchParams;
  const mode = parseMode(params.mode);
  const map = parseMapCode(params.map);
  const before = /^[\d\- :]{10,19}$/.test(params.before ?? "") ? params.before : undefined;

  const { env } = getCloudflareContext();
  const [{ replays, next }, maps] = await Promise.all([
    listReplays(env.DB as never, {
      map,
      game_type: mode === "all" ? undefined : mode,
      before,
    }),
    listMaps(env.DB as never),
  ]);

  const href = (over: Record<string, string | undefined>) =>
    withQuery("/replays", { mode, map, ...over });

  return (
    <PageShell>
      <PageHeader
        eyebrow="Theater mode"
        title="Theater Replays"
        description="Saved Film captures from community playtests and public matches. Open any film directly in the MJOLNIR Launcher or download the compressed .film.gz."
        actions={
          <ButtonLink href="/matches" variant="secondary">
            <Swords aria-hidden className="h-4 w-4 text-gold" />
            Match history
          </ButtonLink>
        }
      />

      <FilterBar>
        <FilterChips
          label="Game type"
          options={GAME_MODES.map((m) => ({
            label: modeLabel(m),
            href: href({ mode: m, before: undefined }),
            active: m === mode,
          }))}
        />
        <div className="flex flex-wrap items-center justify-between gap-3 border-t border-border pt-3">
          <SelectNav
            label="Map"
            name="map"
            value={map ?? ""}
            action="/replays"
            hidden={{ mode: mode === "all" ? undefined : mode }}
            options={[
              { value: "", label: "All maps", href: href({ map: undefined }) },
              ...maps.map((m) => ({ value: m.code, label: m.title, href: href({ map: m.code }) })),
            ]}
          />
          <p className="text-xs text-text-muted">
            {replays.length} replay{replays.length === 1 ? "" : "s"} shown
          </p>
        </div>
      </FilterBar>

      <h2 className="sr-only">Saved Theater Replays</h2>
      {replays.length === 0 ? (
        <EmptyState
          icon={Film}
          title="No shared replays yet"
          action={<ButtonLink href="/docs/guides/theater">Theater guide</ButtonLink>}
        >
          {mode !== "all" || map
            ? "No replays match these filters. Try another map or game type."
            : "Matches under 4 MiB attach automatically at game over, or share any saved .film directly from in-game Theater."}
        </EmptyState>
      ) : (
        <ul className="grid grid-cols-1 gap-5 md:grid-cols-2 lg:grid-cols-3">
          {replays.map((r, idx) => {
            const mapName = r.map_title ?? r.map_code;
            const modeName = GAME_TYPE_NAMES[r.game_type] ?? r.game_type;
            const ratio =
              r.raw_bytes > r.compressed_bytes && r.compressed_bytes > 0
                ? `${(r.raw_bytes / r.compressed_bytes).toFixed(1)}x gz`
                : null;
            return (
              <li key={r.id} className="flex">
                <article className="group card-lift relative flex w-full flex-col overflow-hidden rounded-2xl border border-border bg-surface hover:border-gold/40">
                  <div className="relative">
                    <MapCover src={r.cover_url} code={r.map_code} priority={idx < 3} />
                    <div aria-hidden className="absolute inset-0 bg-gradient-to-t from-surface via-surface/35 to-transparent" />
                    <div className="absolute left-3 top-3 flex flex-wrap gap-1.5">
                      <Pill tone="solid">{modeName}</Pill>
                      <Pill tone={r.auto_uploaded ? "gold" : "neutral"}>
                        {r.auto_uploaded ? "Auto" : "Shared"}
                      </Pill>
                      {ratio && <Pill tone="green">{ratio}</Pill>}
                    </div>
                    <div className="absolute right-3 top-3">
                      <Pill tone="solid">
                        <Clock aria-hidden className="h-3 w-3" />
                        {duration(r.duration_ms)}
                      </Pill>
                    </div>
                    <div className="absolute inset-x-4 bottom-3">
                      <h3 className="truncate text-xl font-black text-foreground drop-shadow">{mapName}</h3>
                      <p className="truncate text-xs text-text-muted font-mono">{r.film_name}</p>
                    </div>
                  </div>

                  <div className="flex flex-1 flex-col gap-3 p-4 pt-3">
                    <div className="flex flex-wrap items-center justify-between gap-2 text-xs text-text-muted tabular-nums">
                      <span>{mib(r.compressed_bytes)} ({mib(r.raw_bytes)} raw)</span>
                      <span className="inline-flex items-center gap-1">
                        <Sparkles aria-hidden className="h-3.5 w-3.5 text-gold" />
                        {r.bookmarks.length} highlight{r.bookmarks.length === 1 ? "" : "s"}
                      </span>
                    </div>

                    <div className="flex items-center justify-between gap-2 text-xs text-text-muted">
                      <span className="inline-flex min-w-0 items-center gap-2">
                        {r.uploader ? (
                          <>
                            <PlayerAvatar name={r.uploader.name} user={r.uploader} size="xs" />
                            <span className="truncate font-medium text-foreground">{r.uploader.name}</span>
                          </>
                        ) : (
                          <span>Community upload</span>
                        )}
                      </span>
                      <span className="shrink-0">
                        <LocalTime sql={r.created_at} />
                      </span>
                    </div>

                    <div className="relative z-[2] mt-auto flex items-center justify-between gap-2 border-t border-border pt-3">
                      <span className="inline-flex items-center gap-1 text-xs text-text-muted tabular-nums">
                        <Download aria-hidden className="h-3.5 w-3.5" />
                        {r.downloads}
                      </span>
                      <div className="flex items-center gap-2">
                        <a
                          href={r.download_url}
                          className="rounded-lg border border-border bg-surface-raised px-2.5 py-1.5 text-xs font-semibold text-foreground transition-colors hover:border-gold/50 hover:text-gold"
                        >
                          Download
                        </a>
                        <a
                          href={`mjolnir://replay/${r.id}`}
                          className="rounded-lg bg-gold px-3 py-1.5 text-xs font-bold text-background transition-opacity hover:opacity-90"
                        >
                          Open in Theater
                        </a>
                      </div>
                    </div>
                  </div>

                  <Link
                    href={`/replays/${r.id}`}
                    aria-label={`${modeName} on ${mapName} (${r.film_name})`}
                    className="absolute inset-0 z-[1] rounded-2xl focus-visible:-outline-offset-2"
                  />
                </article>
              </li>
            );
          })}
        </ul>
      )}

      <Pager newest={before ? href({ before: undefined }) : undefined} older={next ? href({ before: next }) : undefined} />
    </PageShell>
  );
}
