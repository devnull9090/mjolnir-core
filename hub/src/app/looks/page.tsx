import { Search, Shirt, X } from "lucide-react";
import { getCloudflareContext } from "@opennextjs/cloudflare";
import Link from "next/link";

import {
  EmptyState,
  FilterBar,
  PageHeader,
  PageShell,
  Pager,
  SelectNav,
  ToggleChip,
} from "../components/ui";
import { LOOK_SORTS, LookTagSchema, listLooks } from "@/lib/api/looks";
import { withQuery } from "@/lib/filters";
import { LOOK_SUBJECTS, pieceName } from "@/lib/look-names";
import { marketingMetadata } from "@/lib/marketing";
import { LookCard } from "./_components/LookCard";

export const metadata = marketingMetadata(
  "Looks: Armor and Weapon Skins | Halo Campaign Evolved | MJOLNIR Core",
  "Browse armor sets, helmets and weapon skins shared by Halo: Campaign Evolved players, and open one in the MJOLNIR Armory.",
  "/looks",
);

export const dynamic = "force-dynamic";

const SORT_LABELS = { newest: "Newest", liked: "Most liked", saved: "Most opened" } as const;

function tag(v: string | undefined): string | undefined {
  return LookTagSchema.safeParse(v).data;
}

export default async function LooksPage({
  searchParams,
}: {
  searchParams: Promise<Record<string, string | string[] | undefined>>;
}) {
  const raw = await searchParams;
  const one = (k: string) => (typeof raw[k] === "string" ? raw[k] : undefined);
  const q = one("q")?.trim().slice(0, 80) || undefined;
  const item = tag(one("item"));
  const subject = tag(one("subject"));
  const mixed = one("mixed") === "1";
  // A search or an item is always newest first (listLooks).
  const sort = q || item ? "newest" : (LOOK_SORTS.find((s) => s === one("sort")) ?? "newest");
  const cursor = one("cursor")?.slice(0, 400);

  const { env } = getCloudflareContext();
  const query = { q, item, subject, extended: mixed ? true : undefined, sort };
  const page =
    (await listLooks(env.DB as never, { ...query, cursor })) ?? (await listLooks(env.DB as never, query))!;

  const filters = { q, item, subject, mixed: mixed ? "1" : undefined, sort: sort === "newest" ? undefined : sort };
  const href = (over: Record<string, string | undefined>) => withQuery("/looks", { ...filters, ...over });
  const filtered = q || item || subject || mixed;

  return (
    <PageShell>
      <PageHeader
        eyebrow="Armory"
        title="Looks"
        description="Armor sets, helmets and weapon skins, put together and shared by players. Open one in the MJOLNIR Armory to try it on; rewards you have not earned show in MJOLNIR matches only."
      />

      <FilterBar>
        <div className="flex flex-col gap-3 lg:flex-row lg:items-center lg:justify-between">
          <form action="/looks" method="get" role="search" className="relative lg:w-72">
            <label htmlFor="look-search" className="sr-only">
              Search looks
            </label>
            <Search
              aria-hidden
              className="pointer-events-none absolute left-3 top-1/2 h-4 w-4 -translate-y-1/2 text-text-muted"
            />
            <input
              id="look-search"
              type="search"
              name="q"
              defaultValue={q ?? ""}
              maxLength={80}
              placeholder="Search looks…"
              className="min-h-10 w-full rounded-lg border border-border bg-surface-raised pl-9 pr-3 text-sm text-foreground placeholder:text-text-muted hover:border-border-bright focus:border-gold/60"
            />
            {Object.entries({ item, subject, mixed: filters.mixed }).map(([k, v]) =>
              v ? <input key={k} type="hidden" name={k} value={v} /> : null,
            )}
          </form>
          <div className="flex flex-col gap-3 sm:flex-row sm:flex-wrap sm:items-center">
            <SelectNav
              label="Dresses"
              name="subject"
              value={subject ?? ""}
              action="/looks"
              hidden={{ ...filters, subject: undefined }}
              options={[
                { value: "", label: "Everything", href: href({ subject: undefined }) },
                ...LOOK_SUBJECTS.map((s) => ({ value: s.tag, label: s.name, href: href({ subject: s.tag }) })),
              ]}
            />
            {!q && !item && (
              <SelectNav
                label="Sort"
                name="sort"
                value={sort}
                action="/looks"
                hidden={{ ...filters, sort: undefined }}
                options={LOOK_SORTS.map((s) => ({
                  value: s,
                  label: SORT_LABELS[s],
                  href: href({ sort: s === "newest" ? undefined : s }),
                }))}
              />
            )}
          </div>
        </div>
        <div className="flex flex-wrap items-center gap-2 border-t border-border pt-3">
          <ToggleChip href={href({ mixed: mixed ? undefined : "1" })} active={mixed}>
            Mixed helmet
          </ToggleChip>
          {item && (
            <Link
              href={href({ item: undefined })}
              className="inline-flex min-h-9 items-center gap-1.5 rounded-full border border-gold/60 bg-gold/10 px-3.5 text-sm font-semibold text-gold"
            >
              Uses {pieceName(item)}
              <X aria-hidden className="h-3.5 w-3.5" />
              <span className="sr-only">(remove this filter)</span>
            </Link>
          )}
        </div>
      </FilterBar>

      <h2 className="sr-only">Shared looks</h2>
      {page.looks.length === 0 ? (
        <EmptyState icon={Shirt} title={filtered ? "No looks match" : "No shared looks yet"}>
          {filtered
            ? "Try another name or weapon."
            : "Put one together in the MJOLNIR Armory in game, then press Share to post it here."}
        </EmptyState>
      ) : (
        <ul className="grid grid-cols-1 gap-5 sm:grid-cols-2 lg:grid-cols-3">
          {page.looks.map((l, i) => (
            <li key={l.id} className="flex">
              <LookCard look={l} priority={i < 3} />
            </li>
          ))}
        </ul>
      )}

      <Pager
        newest={cursor ? href({}) : undefined}
        older={page.next_cursor ? href({ cursor: page.next_cursor }) : undefined}
      />
    </PageShell>
  );
}
