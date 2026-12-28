import { useCallback, useEffect, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { getLocale, modeName, plural, rich, t } from "../i18n";
import { revealItemInDir } from "@tauri-apps/plugin-opener";
import {
  ArrowUpRight, Bookmark, Clapperboard, CloudUpload, Download, Film, FolderOpen, Globe,
  HardDrive, Play, RefreshCw, Search, Settings2,
} from "lucide-react";
import { ErrorNote, GAME_TYPE_NAMES, Spinner, useHub, type MapListing } from "@mjolnir/hub-kit";
import { HUB_SITE } from "../hub/client";
import { replayMessage, useReplayPlayer } from "../launch/ReplayPlayer";
import type { InstalledMod } from "../hub/library";
import { BookmarkList, formatDuration, formatMib, type HubReplayMeta, type ReplayBookmark } from "./ReplayModal";
import Dialog from "./Dialog";
import Sections from "./Sections";
import ShareFilm from "./ShareFilm";
import { ModSettingsPanel } from "./mod-settings/ModSettingsPanel";

interface LocalFilm {
  film_name: string;
  revision: string;
  profile: string | null;
  path: string;
  bytes: number;
  map_code: string | null;
  game_type: string | null;
  duration_ms: number | null;
  recorded_label: string | null;
  uploaded_url: string | null;
  bookmark_count: number;
  modified_at: number;
  upload_issue: string | null;
  recording_build: string | null;
  play_issue: string | null;
}

interface ListedFilm extends HubReplayMeta {
  map_code: string;
  map_title: string | null;
  game_type: string;
  cover_url: string | null;
  uploader: { name: string } | null;
}

type FilmPage = { replays: ListedFilm[]; next: string | null };

// Older Halo recordings have a human-readable date in the file header.
// Keep unrecognized labels and the original English display as-is.
function recordingDate(film: LocalFilm, locale: string) {
  const label = film.recorded_label;
  if (!label) return new Date(film.modified_at * 1000).toLocaleString(locale, {
    dateStyle: "medium", timeStyle: "short",
  });
  if (locale === "en") return label;
  const parts = /^(?:[A-Za-z]+day,? )?([A-Za-z]+ \d{1,2}, \d{4})(?: at (\d{1,2}:\d{2} [AP]M))?$/.exec(label);
  if (!parts) return label;
  const date = new Date(parts[1] + (parts[2] ? " " + parts[2] : ""));
  return Number.isNaN(date.getTime()) ? label
    : date.toLocaleString(locale, { dateStyle: "medium", timeStyle: parts[2] ? "short" : undefined });
}

function sharedDate(created: string) {
  const day = created.split(" ")[0];
  const locale = getLocale();
  if (locale === "en") return day;
  const date = new Date(day + "T00:00:00Z");
  return Number.isNaN(date.getTime()) ? day : date.toLocaleDateString(locale, { timeZone: "UTC" });
}

function Thumbnail({ url, duration }: { url?: string | null; duration: number | null }) {
  const [failed, setFailed] = useState(false);
  return (
    <span className="film-photo">
      {url && !failed
        ? <img src={url.startsWith("/") ? HUB_SITE + url : url} alt="" loading="lazy" onError={() => setFailed(true)} />
        : <Film size={25} />}
      {duration !== null && <span>{formatDuration(duration)}</span>}
    </span>
  );
}

export default function Theater({ maps, installed, onOpenReplay, revision }: {
  maps: MapListing[];
  installed: InstalledMod[];
  onOpenReplay: (id: string) => void;
  revision: number;
}) {
  const [tab, setTab] = useState<"local" | "hub" | "options">("local");
  const [films, setFilms] = useState<LocalFilm[]>([]);
  const [loading, setLoading] = useState(true);
  const [localError, setLocalError] = useState("");
  const [hasSettings, setHasSettings] = useState(false);
  const [share, setShare] = useState<LocalFilm | null>(null);
  const [details, setDetails] = useState<LocalFilm | null>(null);
  const [term, setTerm] = useState("");
  const [filter, setFilter] = useState("all");
  const [folder, setFolder] = useState("");
  const { user, signIn, openUrl } = useHub();
  const player = useReplayPlayer();

  const refresh = useCallback(async () => {
    setLocalError("");
    setLoading(true);
    try {
      const next = await invoke<LocalFilm[]>("list_local_replays");
      setFilms(next);
      setFolder((selected) => next.some((film) => (film.profile ?? "Default") === selected) ? selected : "");
    } catch (e) {
      setLocalError(String(e));
    } finally {
      setLoading(false);
    }
  }, []);
  useEffect(() => { void refresh(); }, [revision, refresh]);
  useEffect(() => {
    void invoke<{ name: string; has_settings: boolean }[]>("get_mods")
      .then((mods) => setHasSettings(mods.some((m) => m.name === "MJOLNIRTheater" && m.has_settings)))
      .catch(() => {});
  }, []);

  const mapByCode = new Map<string, { title: string; cover_url?: string | null }>();
  // Installed packs can still identify a recording while the Hub is offline.
  for (const mod of installed) {
    if (mod.map_code) mapByCode.set(mod.map_code, { title: mod.name });
  }
  for (const map of maps) mapByCode.set(map.code, map);
  const folders = new Map<string, number>();
  for (const film of films) {
    const name = film.profile ?? "Default";
    folders.set(name, (folders.get(name) ?? 0) + 1);
  }
  const multiFolder = folders.size > 1 || (folders.size === 1 && !folders.has("Default"));
  const locale = getLocale();
  const defaultFolder = t("play.theater.default", "Default");
  const folderLabel = (name: string) => name === "Default" ? defaultFolder : name;
  const viewLabel = t("play.film.view_hub", "View on Hub");
  const uploadLabel = user ? t("play.film.upload", "Upload to Hub") : t("play.film.sign_in", "Sign in to upload");
  const query = term.trim().toLocaleLowerCase(locale);
  const rows = films.filter((film) => {
    if (folder && folder !== (film.profile ?? "Default")) return false;
    if (filter === "shared" && !film.uploaded_url) return false;
    if (filter === "local" && film.uploaded_url) return false;
    if (filter === "bookmarks" && !film.bookmark_count) return false;
    if (filter === "compatible" && (film.play_issue || !film.map_code || !film.duration_ms)) return false;
    const title = mapByCode.get(film.map_code ?? "")?.title;
    // Search both the original metadata and the visible mode name.
    return [title, film.map_code, film.film_name, film.game_type, film.profile ?? defaultFolder,
      film.game_type && modeName(film.game_type)].join(" ").toLocaleLowerCase(locale).includes(query);
  });

  return (
    <div className="collection-page">
      <div className="view-top">
        <h1 className="page-title">{t("play.theater.title", "Theater")}</h1>
        {tab === "local" && (
          <div className="flex items-center gap-2">
            {multiFolder && (
              <select className="field max-w-[240px] text-ellipsis" aria-label={t("play.theater.folder", "Save folder")} value={folder}
                title={folder ? folderLabel(folder) : t("play.theater.folders_help", "Show recordings from every Halo save folder")}
                onChange={(e) => setFolder(e.target.value)}>
                <option value="">{t("play.theater.folders", "All save folders")}</option>
                {[...folders].sort(([a], [b]) => folderLabel(a).localeCompare(folderLabel(b), locale, { numeric: true })).map(([name, count]) => (
                  <option key={name} value={name}>{folderLabel(name)} ({count})</option>
                ))}
              </select>
            )}
            <button className="subtle-button" onClick={() => void refresh()} disabled={loading}>
              <RefreshCw size={14} className={loading ? "animate-spin" : ""} /> {t("play.refresh", "Refresh")}
            </button>
          </div>
        )}
      </div>
      <Sections<"local" | "hub" | "options">
        label={t("play.theater.library", "Theater library")}
        options={[
          { id: "local", label: t("play.theater.personal", "My recordings"), count: films.length, icon: HardDrive },
          { id: "hub", label: t("play.theater.community", "Community"), icon: Globe },
          ...hasSettings ? [{ id: "options" as const, label: t("play.theater.settings", "Recording settings"), icon: Settings2 }] : [],
        ]}
        value={tab}
        onSelect={setTab}
      />
      {tab === "options" ? (
        <div className="rounded-xl border border-border-subtle bg-surface-secondary p-5">
          <h2 className="font-semibold">{t("play.theater.mod", "MJOLNIR Theater")}</h2>
          <ModSettingsPanel modId="MJOLNIRTheater" />
        </div>
      ) : tab === "hub" ? (
        <CommunityFilms onOpen={onOpenReplay} />
      ) : (
        <>
          {films.length > 0 && (
            <div className="flex items-center gap-3">
              <label className="search-input flex-1">
                <Search size={15} />
                <input type="search" aria-label={t("play.theater.search", "Search recordings")} placeholder={t("play.theater.query", "Search map, mode or filename")}
                  value={term} onChange={(e) => setTerm(e.target.value)} />
              </label>
              <select className="field" aria-label={t("play.theater.filter", "Filter recordings")} value={filter} onChange={(e) => setFilter(e.target.value)}>
                <option value="all">{t("play.theater.all", "All recordings")}</option>
                <option value="compatible">{t("play.theater.compatible", "For this build")}</option>
                <option value="local">{t("play.theater.local", "On this PC only")}</option>
                <option value="shared">{t("play.theater.hub", "On Hub")}</option>
                <option value="bookmarks">{t("play.theater.marked", "With bookmarks")}</option>
              </select>
            </div>
          )}
          {localError && <ErrorNote>{replayMessage(localError)}</ErrorNote>}
          {loading && !films.length ? (
            <div className="empty"><Spinner className="h-5 w-5" /> {t("play.theater.finding", "Finding recordings…")}</div>
          ) : !localError && !films.length ? (
            <div className="empty">
              <Clapperboard size={30} />
              <h2>{t("play.theater.empty", "No recordings yet")}</h2>
              <p>{t("play.theater.explain", "Finish a match with Theater recording enabled or install a community film. Saved .film files will appear here.")}</p>
              <button className="subtle-button" onClick={() => setTab("hub")}>{t("play.theater.browse", "Browse community films")}</button>
            </div>
          ) : !localError && !rows.length ? (
            <div className="empty">
              {t("play.theater.no_results", "No recordings match your filters.")}
              <button className="text-link" onClick={() => { setTerm(""); setFilter("all"); setFolder(""); }}>{t("play.theater.clear", "Clear filters")}</button>
            </div>
          ) : null}
          <div className="grid gap-2.5">
            {rows.map((film) => {
              const map = mapByCode.get(film.map_code ?? "");
              const title = map?.title ?? film.map_code ?? film.film_name.replace(/\.film(hce)?$/i, "");
              const date = recordingDate(film, locale);
              const issue = film.play_issue && replayMessage(film.play_issue);
              return (
                <article key={film.path} className="film-row">
                  <Thumbnail url={map?.cover_url} duration={film.duration_ms} />
                  <div className="film-description">
                    <h2>
                      <button className="max-w-full truncate hover:text-mjolnir-gold" onClick={() => setDetails(film)}
                        aria-label={t("play.film.details_for", "Recording details for {title}", { title })} title={t("play.film.details", "Recording details")}>{title}</button>
                    </h2>
                    <p>{[film.game_type && modeName(film.game_type), date, formatMib(film.bytes), film.recording_build].filter(Boolean).join(" · ")}</p>
                    <p title={film.path} className="select-text">
                      {multiFolder && !folder && <span className="text-text-primary">{film.profile ?? defaultFolder} · </span>}
                      {film.film_name}
                    </p>
                    {film.upload_issue && !film.uploaded_url && <small>{t("play.film.local_only", "Local only · {reason}", { reason: replayMessage(film.upload_issue) })}</small>}
                    {issue && <small title={issue}>{film.recording_build
                      ? t("play.film.requires", "Playback requires {build}", { build: film.recording_build }) : issue}</small>}
                  </div>
                  <div className="film-buttons">
                    {film.bookmark_count > 0 && (
                      <button className="inline-flex items-center gap-1 hover:text-mjolnir-gold" onClick={() => setDetails(film)}
                        title={t("play.film.review", "Review bookmarks")} aria-label={plural("play.film.review_count", film.bookmark_count,
                          "Review {count} bookmark for {title}",
                          "Review {count} bookmarks for {title}", { title })}>
                        <Bookmark size={13} /> {film.bookmark_count}
                      </button>
                    )}
                    <button className="icon-button" title={t("play.film.explorer", "Show in Explorer")} aria-label={t("play.film.explorer_item", "Show {name} in Explorer", { name: film.film_name })}
                      onClick={() => void revealItemInDir(film.path).catch((e) => setLocalError(String(e)))}>
                      <FolderOpen size={17} />
                    </button>
                    {film.uploaded_url ? (
                      <button className="subtle-button film-share" title={viewLabel} aria-label={viewLabel} onClick={() => openUrl(film.uploaded_url!)}>
                        <span>{viewLabel}</span> <ArrowUpRight size={14} />
                      </button>
                    ) : !film.upload_issue && (
                      <button className="subtle-button film-share" title={uploadLabel}
                        aria-label={uploadLabel} onClick={() => user ? setShare(film) : signIn()}>
                        <CloudUpload size={16} /> <span>{uploadLabel}</span>
                      </button>
                    )}
                    <button className="film-play" onClick={() => player.play(film, title)}
                      disabled={player.busy || !!film.play_issue || !film.map_code || !film.duration_ms}
                      aria-label={t("play.film.play_label", "Play {title} from {folder}, {date}", { title, folder: film.profile ?? defaultFolder, date })}
                      title={issue || (film.map_code && film.duration_ms ? t("play.film.play_halo", "Play in Halo") : t("play.film.missing", "This film is incomplete or has no map."))}>
                      <Play size={14} fill="currentColor" aria-hidden /> {t("play.film.play", "Play")}
                    </button>
                  </div>
                </article>
              );
            })}
          </div>
        </>
      )}
      {details && (
        <RecordingDetails film={details} onClose={() => setDetails(null)}
          onPlay={() => {
            setDetails(null);
            player.play(details, mapByCode.get(details.map_code ?? "")?.title ?? details.map_code ?? details.film_name);
          }}
          onShare={() => { setDetails(null); setShare(details); }} />
      )}
      {share && <ShareFilm name={share.film_name} profile={share.profile} onShared={() => void refresh()} onClose={() => setShare(null)} />}
    </div>
  );
}

function CommunityFilms({ onOpen }: { onOpen: (id: string) => void }) {
  const [page, setPage] = useState<FilmPage | null>(null);
  const [loading, setLoading] = useState(true);
  const [error, setError] = useState<string | { unavailable: true }>("");
  const load = useCallback(async (before?: string | null) => {
    setLoading(true);
    setError("");
    try {
      const path = "/matches/replays?limit=18" + (before ? "&before=" + encodeURIComponent(before) : "");
      const { status, body } = await invoke<{ status: number; body: FilmPage }>("hub_api", {
        method: "GET", path, body: null,
      });
      if (status !== 200 || !body?.replays) {
        setError({ unavailable: true });
        return;
      }
      setPage((old) => before && old ? { ...body, replays: old.replays.concat(body.replays) } : body);
    } catch (e) {
      setError(String(e));
    } finally {
      setLoading(false);
    }
  }, []);
  useEffect(() => { void load(); }, [load]);

  return (
    <>
      <div className="flex items-center justify-between gap-3 text-[13px] text-text-secondary">
        <p>{t("play.community.open", "Open a film to review its bookmarks or install it for in-game playback.")}</p>
        <button className="subtle-button" onClick={() => void load()} disabled={loading}>
          <RefreshCw size={14} className={loading ? "animate-spin" : ""} /> {t("play.refresh", "Refresh")}
        </button>
      </div>
      {error && <ErrorNote>{typeof error === "string" ? error
        : t("play.community.unavailable", "Error: Could not load shared films from the Hub.")}</ErrorNote>}
      {!page && loading && <div className="empty"><Spinner className="h-5 w-5" /> {t("play.community.loading", "Loading community films…")}</div>}
      {page && page.replays.length === 0 && <div className="empty">{t("play.community.empty", "No films have been shared yet.")}</div>}
      <div className="grid gap-2.5">
        {page?.replays.map((film) => (
          <button key={film.id} className="film-row" onClick={() => onOpen(film.id)}>
            <Thumbnail url={film.cover_url} duration={film.duration_ms} />
            <span className="film-description">
              <strong>{film.map_title ?? film.map_code} · {modeName(film.game_type, GAME_TYPE_NAMES[film.game_type] ?? film.game_type)}</strong>
              <span>{[film.uploader?.name, sharedDate(film.created_at), formatMib(film.compressed_bytes)].filter(Boolean).join(" · ")}</span>
              <span>{film.film_name}</span>
            </span>
            <span className="film-buttons">
              {film.bookmarks.length > 0 && <span><Bookmark size={13} /> {film.bookmarks.length}</span>}
              <span className="subtle-button"><Download size={15} /> {t("play.community.view", "View film")}</span>
            </span>
          </button>
        ))}
      </div>
      {page?.next && (
        <button className="subtle-button self-center" disabled={loading} onClick={() => void load(page.next)}>{t("play.community.more", "Load more films")}</button>
      )}
    </>
  );
}

function RecordingDetails({ film, onClose, onShare, onPlay }: {
  film: LocalFilm;
  onClose: () => void;
  onShare: () => void;
  onPlay: () => void;
}) {
  const player = useReplayPlayer();
  const [bookmarks, setBookmarks] = useState<ReplayBookmark[] | null>(null);
  const [error, setError] = useState("");
  const { user, openUrl } = useHub();
  useEffect(() => {
    if (!film.bookmark_count) return;
    void invoke<ReplayBookmark[]>("local_replay_bookmarks", { filmName: film.film_name, profile: film.profile })
      .then(setBookmarks, (e) => setError(String(e)));
  }, [film]);

  return (
    <Dialog title={t("play.film.details", "Recording details")} onClose={onClose}>
      <div className="space-y-4 text-[13px] text-text-secondary">
        <div className="rounded-lg border border-border-subtle bg-surface-primary p-3">
          <p className="font-medium text-text-primary break-all">{film.film_name}</p>
          <p className="mt-1">{[film.map_code, film.game_type && modeName(film.game_type), film.duration_ms && formatDuration(film.duration_ms),
            formatMib(film.bytes)].filter(Boolean).join(" · ")}</p>
          <p className="mt-1 text-xs select-text break-all">{film.path}</p>
        </div>
        {error && <ErrorNote>{replayMessage(error)}</ErrorNote>}
        {film.bookmark_count > 0 && !bookmarks && !error && <p role="status">{t("play.film.reading", "Reading bookmarks…")}</p>}
        {bookmarks?.length ? (
          <div>
            <h3 className="text-text-primary font-semibold">{t("play.film.bookmarks", "Bookmarks ({count})", { count: bookmarks.length })}</h3>
            <BookmarkList items={bookmarks} />
          </div>
        ) : null}
        {film.upload_issue && !film.uploaded_url && <p className="text-mjolnir-gold">{replayMessage(film.upload_issue)}</p>}
        {film.play_issue ? <p className="text-mjolnir-gold">{replayMessage(film.play_issue)}</p> : <p>{film.profile
          ? rich("play.film.profile", "Play opens this film directly from {folder} without switching save folders.", { folder: <strong className="text-text-primary">{film.profile}</strong> })
          : t("play.film.signin_playback", "Playback opens in Halo after sign-in. You need the same map and compatible mods.")}</p>}
        <div className="flex flex-wrap items-center justify-end gap-2">
          <button className="subtle-button" onClick={() => void revealItemInDir(film.path).catch((e) => setError(String(e)))}>
            <FolderOpen size={15} /> {t("play.film.explorer", "Show in Explorer")}
          </button>
          {film.uploaded_url ? (
            <button className="subtle-button" onClick={() => openUrl(film.uploaded_url!)}>{t("play.film.view_hub", "View on Hub")} <ArrowUpRight size={14} /></button>
          ) : user && !film.upload_issue && (
            <button className="subtle-button" onClick={onShare}><CloudUpload size={16} /> {t("play.film.upload", "Upload to Hub")}</button>
          )}
          <button className="gold-button" disabled={player.busy || !!film.play_issue || !film.map_code || !film.duration_ms} onClick={onPlay}>
            <Play size={14} fill="currentColor" /> {t("play.film.play", "Play")}
          </button>
        </div>
      </div>
    </Dialog>
  );
}
