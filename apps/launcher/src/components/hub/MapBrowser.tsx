/**
 * Browsing maps: the classics and the community's, searched and filtered by
 * what a map plays like rather than by a mod category.
 *
 * Nothing here installs on its own. Install multiplayer (the Multiplayer
 * view) brings the official classics; every other map is one Install
 * button here, or a download in game when a lobby needs it.
 */
import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import {
  ActionButton,
  ErrorNote,
  GAME_TYPE_NAMES,
  MAP_MODES,
  SearchIcon,
  Select,
  Spinner,
  useHub,
  type MapListing,
  type MapQuery,
} from "@mjolnir/hub-kit";

import { modeName, t } from "../../i18n";
import type { Library } from "../../hub/library";
import { MapTile, mapSizeLabel, mapStatus } from "./MapTile";

type Source = "all" | "official" | "community";
type Size = "any" | NonNullable<MapQuery["size"]>;
type Vehicles = "any" | "yes" | "no";
type Sort = NonNullable<MapQuery["sort"]>;

const MODES = ["all", ...MAP_MODES];
const SIZES: Size[] = ["any", "small", "medium", "large"];
const PLAYERS = [0, 2, 4, 8, 12, 16];

const PAGE = 24;

function chip(active: boolean) {
  return `px-2.5 py-1 rounded-lg border text-xs transition-colors cursor-pointer ${
    active
      ? "border-mjolnir-gold/60 text-mjolnir-gold"
      : "border-border-subtle text-text-secondary hover:text-text-primary"
  }`;
}

export function MapBrowser({
  library,
  onSelect,
}: {
  library: Library;
  onSelect: (slug: string) => void;
}) {
  const sources: { key: Source; label: string }[] = [
    { key: "all", label: t("mods.map.all", "All maps") },
    { key: "official", label: t("mods.map.classic", "Classics") },
    { key: "community", label: t("mods.map.community", "Community") },
  ];

  const sorts: { key: Sort; label: string }[] = [
    { key: "newest", label: t("mods.sort.newest", "Newest") },
    { key: "downloads", label: t("mods.sort.downloads", "Downloads") },
    { key: "rating", label: t("mods.sort.rating", "Top rated") },
    { key: "title", label: t("mods.sort.title", "A–Z") },
  ];

  const { client } = useHub();
  const [maps, setMaps] = useState<MapListing[]>([]);
  const [cursor, setCursor] = useState<string | null>(null);
  const [query, setQuery] = useState("");
  const [debounced, setDebounced] = useState("");
  const [source, setSource] = useState<Source>("all");
  const [mode, setMode] = useState("all");
  const [size, setSize] = useState<Size>("any");
  const [vehicles, setVehicles] = useState<Vehicles>("any");
  const [players, setPlayers] = useState(0);
  const [sort, setSort] = useState<Sort>("newest");
  const [loading, setLoading] = useState(true);
  const [offline, setOffline] = useState<string | null>(null);

  useEffect(() => {
    const timer = setTimeout(() => setDebounced(query.trim()), 250);
    return () => clearTimeout(timer);
  }, [query]);

  const filters = useMemo<MapQuery>(
    () => ({
      q: debounced || undefined,
      official: source === "all" ? undefined : source === "official",
      mode: mode === "all" ? undefined : mode,
      size: size === "any" ? undefined : size,
      vehicles: vehicles === "any" ? undefined : vehicles === "yes",
      players: players || undefined,
      sort,
      limit: PAGE,
    }),
    [debounced, source, mode, size, vehicles, players, sort],
  );

  // Guards against a slow first page landing after the filters moved on.
  const generation = useRef(0);

  const load = useCallback(
    async (append: boolean, after: string | null) => {
      const mine = ++generation.current;
      setLoading(true);
      try {
        const page = await client.searchMaps({ ...filters, cursor: after ?? undefined });
        if (mine !== generation.current) return;
        setMaps((prev) => (append ? [...prev, ...page.maps] : page.maps));
        setCursor(page.next_cursor);
        setOffline(null);
      } catch (e) {
        if (mine !== generation.current) return;
        setOffline(e instanceof Error ? e.message : String(e));
      } finally {
        if (mine === generation.current) setLoading(false);
      }
    },
    [client, filters],
  );

  useEffect(() => {
    void load(false, null);
  }, [load]);

  // As on the Multiplayer view: a map whose files were deleted by hand reads
  // as needing an install, not as installed.
  const [missingFiles, setMissingFiles] = useState<Set<string>>(new Set());
  useEffect(() => {
    invoke<string[]>("hub_missing_files").then(
      (slugs) => setMissingFiles(new Set(slugs)),
      () => setMissingFiles(new Set()),
    );
  }, [library.state]);

  const installedBySlug = new Map((library.state?.installed ?? []).map((m) => [m.slug, m]));

  const action = (m: MapListing) => {
    const status = mapStatus(m, installedBySlug.get(m.slug), missingFiles.has(m.slug));
    if (status === "installed" || !m.release) return null;
    const busy = library.busy === m.slug;
    const label =
      status === "update"
        ? busy
          ? t("mods.updating", "Updating…")
          : t("mods.update_version", "Update → {version}", { version: m.release.version })
        : busy
          ? t("mods.installing", "Installing…")
          : t("mods.install", "Install");
    return (
      <ActionButton
        onClick={() =>
          void library.run(m.slug, "hub_install", {
            slug: m.slug,
            releaseId: status === "update" ? m.release?.id : undefined,
          })
        }
        disabled={!!library.busy}
        title={
          m.release.file_size
            ? t("mods.map.size", "About {size} MB, plus anything it needs", { size: (m.release.file_size / 1_048_576).toFixed(0) })
            : undefined
        }
      >
        {busy ? <Spinner className="w-3.5 h-3.5" /> : null}
        {label}
      </ActionButton>
    );
  };

  const filtered =
    !!debounced || source !== "all" || mode !== "all" || size !== "any" || vehicles !== "any" || !!players;

  return (
    <div className="space-y-4">
      <div className="flex flex-wrap items-center gap-3">
        <div className="relative flex-1 min-w-52">
          <SearchIcon className="absolute left-3 top-1/2 -translate-y-1/2 w-4 h-4 text-text-secondary" />
          <input
            type="search"
            aria-label={t("mods.map.search_label", "Search maps")}
            value={query}
            onChange={(e) => setQuery(e.target.value)}
            placeholder={t("mods.map.search", "Search maps by name or code…")}
            className="w-full pl-9 pr-3 py-2 text-sm rounded-lg bg-surface-secondary border border-border-subtle focus:border-mjolnir-gold/60 focus:outline-none"
          />
        </div>
        <div className="flex flex-wrap items-center gap-1 text-xs">
          {sorts.map((s) => (
            <button
              key={s.key}
              onClick={() => setSort(s.key)}
              className={`px-3 py-1.5 rounded-lg border transition-colors cursor-pointer ${
                sort === s.key
                  ? "border-mjolnir-gold/60 text-mjolnir-gold"
                  : "border-border-subtle text-text-secondary hover:text-text-primary"
              }`}
            >
              {s.label}
            </button>
          ))}
        </div>
      </div>

      <div className="flex flex-wrap items-center gap-x-4 gap-y-2">
        <div className="flex flex-wrap items-center gap-1">
          {sources.map((s) => (
            <button key={s.key} onClick={() => setSource(s.key)} className={chip(source === s.key)}>
              {s.label}
            </button>
          ))}
        </div>
        <div className="flex flex-wrap items-center gap-1">
          {MODES.map((m) => (
            <button key={m} onClick={() => setMode(m)} className={chip(mode === m)}>
              {m === "all" ? t("mods.map.any_mode", "Any game type") : modeName(m, GAME_TYPE_NAMES[m] ?? m)}
            </button>
          ))}
        </div>
      </div>

      <div className="flex flex-wrap items-center gap-x-4 gap-y-2">
        <div className="flex flex-wrap items-center gap-1">
          {SIZES.map((s) => (
            <button key={s} onClick={() => setSize(s)} className={chip(size === s)}>
              {s === "any" ? t("mods.map.any_size", "Any size") : mapSizeLabel(s)}
            </button>
          ))}
        </div>
        <div className="flex flex-wrap items-center gap-1">
          {(["any", "yes", "no"] as Vehicles[]).map((v) => (
            <button key={v} onClick={() => setVehicles(v)} className={chip(vehicles === v)}>
              {v === "any" ? t("mods.map.any_vehicles", "Vehicles or not") : v === "yes" ? t("mods.map.vehicles", "Vehicles") : t("mods.map.foot", "On foot")}
            </button>
          ))}
        </div>
        <div className="flex items-center gap-2 text-xs text-text-secondary">
          <span id="map-players-label">{t("mods.map.players_label", "Players")}</span>
          <Select
            value={String(players)}
            onChange={(v) => setPlayers(Number(v))}
            ariaLabelledBy="map-players-label"
            size="sm"
            options={PLAYERS.map((n) => ({ value: String(n), label: n === 0 ? t("mods.map.any_players", "Any") : t("mods.map.fits", "Fits {n}", { n }) }))}
            className="w-24"
          />
        </div>
      </div>

      {offline && (
        <ErrorNote>
          {t("mods.map.offline", "Could not reach the hub ({offline}). Installed maps keep working offline.", { offline })}
        </ErrorNote>
      )}

      <div className="grid grid-cols-2 xl:grid-cols-3 gap-3">
        {maps.map((m) => (
          <MapTile
            key={m.code}
            map={m}
            have={installedBySlug.get(m.slug)}
            status={mapStatus(m, installedBySlug.get(m.slug), missingFiles.has(m.slug))}
            onSelect={() => onSelect(m.slug)}
            action={action(m)}
            showOwner={!m.official}
          />
        ))}
      </div>

      {loading && (
        <p className="flex items-center gap-2 text-sm text-text-secondary">
          <Spinner /> {t("mods.loading", "Loading…")}
        </p>
      )}
      {!loading && maps.length === 0 && !offline && (
        <p className="text-sm text-text-secondary">
          {filtered ? t("mods.map.unmatched", "No maps match those filters.") : t("mods.map.unpublished", "No maps are published yet.")}
        </p>
      )}
      {cursor && !loading && (
        <ActionButton tone="neutral" onClick={() => void load(true, cursor)}>
          {t("mods.load_more", "Load more")}
        </ActionButton>
      )}
    </div>
  );
}
