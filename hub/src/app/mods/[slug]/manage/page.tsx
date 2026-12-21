"use client";

/**
 * Owner tools for one mod: the gallery, and the release pipeline — create
 * version, drop the .mjolnir archive, scan, publish. Scan findings render
 * inline so a rejection explains itself.
 *
 * The screenshot half is `<MediaUploader>` from the kit, the same component
 * the public mod page mounts, so drag-and-drop, previews and the upload queue
 * behave identically on both — an owner adding a screenshot here and a player
 * adding one there are doing the same thing.
 */
import { use, useCallback, useEffect, useState } from "react";
import Link from "next/link";
import { AlertTriangle, CheckCircle2, PackagePlus, Star, Trash2, UploadCloud } from "lucide-react";

import type { FileRules, Media } from "@mjolnir/hub-kit";
import { uploadReleaseArchive } from "@/lib/release-upload";
import { Navbar } from "../../../components/Navbar";
import { Footer } from "../../../components/Footer";
import { FileDropzone, MediaUploader, useHub } from "../../../components/HubKit";

/** `.mjolnir` is a zip; some browsers report it as one, most as nothing. */
const ARCHIVE_RULES: FileRules = { accept: ".mjolnir,.zip,application/zip" };

interface Mod {
  id: string;
  slug: string;
  name: string;
}

interface Release {
  id: string;
  version: string;
  status: string;
  chunk_count: number;
  findings: { level: string; code: string; message: string }[];
  review_reason?: string | null;
  sha256: string | null;
  file_size: number | null;
}

export default function ManagePage({ params }: { params: Promise<{ slug: string }> }) {
  const { slug } = use(params);
  const { client } = useHub();
  const [mod, setMod] = useState<Mod | null | undefined>(undefined);
  const [media, setMedia] = useState<Media[]>([]);
  const [releases, setReleases] = useState<Release[]>([]);
  /** Why the hub wouldn't list this mod's releases: signed out, or not yours. */
  const [denied, setDenied] = useState<401 | 403 | null>(null);
  const [version, setVersion] = useState("1.0.0");
  const [notes, setNotes] = useState("");
  const [upload, setUpload] = useState<{ id: string; message: string } | null>(null);
  const [banner, setBanner] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);

  const loadMedia = useCallback(
    () =>
      client
        .listMedia({ type: "mod", slug })
        .then(setMedia)
        .catch(() => {}),
    [client, slug],
  );

  const loadReleases = useCallback(async () => {
    const res = await fetch(`/api/v1/mods/${slug}/releases/all`).catch(() => null);
    if (res?.ok) {
      const body: { releases: Release[] } = await res.json();
      // A decided release's last scan still says it's waiting for a moderator.
      setReleases(
        body.releases.map((r) =>
          r.status === "pending"
            ? r
            : { ...r, findings: r.findings.filter((f) => f.code !== "awaiting_review") },
        ),
      );
      setDenied(null);
      return;
    }
    setReleases([]);
    if (res?.status === 401 || res?.status === 403) setDenied(res.status);
    else setBanner("Could not load this mod's releases.");
  }, [slug]);

  // All state updates land asynchronously from fetch resolutions; the rule's
  // static analysis cannot see through the async callees.
  /* eslint-disable react-hooks/set-state-in-effect */
  useEffect(() => {
    fetch(`/api/v1/mods/${slug}`)
      .then((r) => (r.ok ? r.json() : null))
      .then(setMod);
    void loadMedia();
    void loadReleases();
  }, [slug, loadMedia, loadReleases]);
  /* eslint-enable react-hooks/set-state-in-effect */

  // ── Screenshots ─────────────────────────────────────────────────────

  const deleteShot = async (id: string) => {
    try {
      await client.deleteMedia(id);
      void loadMedia();
    } catch (e) {
      setBanner(e instanceof Error ? e.message : String(e));
    }
  };

  const makeCover = async (id: string) => {
    try {
      await client.makeCover(id);
      void loadMedia();
    } catch (e) {
      setBanner(e instanceof Error ? e.message : String(e));
    }
  };

  /** The cover the hub, launcher and game show: the first approved screenshot. */
  const coverId = media.find((m) => m.status === "approved" && m.kind !== "video")?.id;

  // ── Releases ────────────────────────────────────────────────────────

  const createRelease = async () => {
    setBusy(true);
    setBanner(null);
    try {
      const res = await fetch(`/api/v1/mods/${slug}/releases`, {
        method: "POST",
        headers: { "Content-Type": "application/json" },
        body: JSON.stringify({ version, changelog_md: notes.trim() || undefined }),
      });
      if (!res.ok) {
        const body = await res.json().catch(() => ({}));
        throw new Error(body.message ?? body.error ?? "Could not create release");
      }
      setNotes("");
      await loadReleases();
    } catch (e) {
      setBanner(e instanceof Error ? e.message : String(e));
    } finally {
      setBusy(false);
    }
  };

  const uploadArchive = async (releaseId: string, file: File) => {
    setBusy(true);
    setBanner(null);
    try {
      await uploadReleaseArchive(releaseId, file, (message) => setUpload({ id: releaseId, message }));
    } catch (e) {
      setBanner(e instanceof Error ? e.message : String(e));
    } finally {
      setUpload(null);
      await loadReleases();
      setBusy(false);
    }
  };

  if (mod === undefined) {
    return (
      <>
        <Navbar />
        <main id="main" className="pt-40 pb-16 text-center text-text-dim">Loading…</main>
      </>
    );
  }
  if (mod === null) {
    return (
      <>
        <Navbar />
        <main id="main" className="pt-40 pb-16 text-center">
          <p className="text-text-muted">
            Not found, or you don&apos;t own this mod.{" "}
            <a href={`/api/v1/auth/discord?next=/mods/${slug}/manage`} className="text-gold hover:underline">
              Sign in
            </a>
          </p>
        </main>
      </>
    );
  }

  return (
    <>
      <Navbar />
      <main id="main" className="pt-32 md:pt-36 pb-16 px-6 max-w-3xl mx-auto">
        <p className="text-xs text-text-dim mb-1">
          <Link href={`/mods/${slug}`} className="hover:text-foreground">
            ← {mod.name}
          </Link>
        </p>
        <h1 className="text-3xl font-black text-foreground mb-8">Manage</h1>

        {banner && (
          <div className="mb-6 rounded-lg border border-red-500/40 bg-red-500/10 px-4 py-2 text-sm text-red-300">
            {banner}
          </div>
        )}

        {/* ── Gallery ── */}
        <section className="mb-12">
          <h2 className="text-sm font-bold uppercase text-text-dim mb-3">Gallery</h2>

          <MediaUploader
            owner={{ type: "mod", slug }}
            onUploaded={(m) => setMedia((prev) => [...prev, m])}
          />
          <p className="text-[11px] text-text-dim mt-2">
            Submissions are published once a moderator approves them.
          </p>

          {/* Uploaded */}
          {media.length > 0 && (
            <div className="mt-4 grid grid-cols-2 sm:grid-cols-3 gap-3">
              {media.map((m) => (
                <figure key={m.id} className="relative group">
                  {m.kind === "video" ? (
                    <video
                      src={m.url}
                      preload="metadata"
                      muted
                      className="rounded-lg border border-border aspect-video object-cover w-full"
                    />
                  ) : (
                    // eslint-disable-next-line @next/next/no-img-element
                    <img
                      src={m.url}
                      alt={m.alt_text}
                      className="rounded-lg border border-border aspect-video object-cover w-full"
                    />
                  )}
                  {m.status !== "approved" && (
                    <span
                      className={`absolute top-1.5 left-1.5 px-1.5 py-0.5 rounded text-[10px] font-bold uppercase ${
                        m.status === "pending"
                          ? "bg-yellow-500/15 text-yellow-400"
                          : "bg-red-500/15 text-red-400"
                      }`}
                    >
                      {m.status === "pending" ? "awaiting review" : "rejected"}
                    </span>
                  )}
                  <figcaption className="text-[11px] text-text-dim mt-1 truncate" title={m.alt_text}>
                    {m.alt_text}
                  </figcaption>
                  {m.id === coverId ? (
                    <span className="absolute bottom-6 left-1.5 px-1.5 py-0.5 rounded text-[10px] font-bold uppercase bg-accent-blue/20 text-accent-blue">
                      cover
                    </span>
                  ) : (
                    m.kind !== "video" &&
                    m.status === "approved" && (
                      <button
                        onClick={() => makeCover(m.id)}
                        aria-label={`Make ${m.alt_text} the cover`}
                        title="Make this the cover shown in the game and launcher"
                        className="absolute top-1.5 right-12 [@media(hover:hover)]:right-8 p-2.5 [@media(hover:hover)]:p-1 rounded bg-background/80 text-text-dim hover:text-accent-blue [@media(hover:hover)]:opacity-0 [@media(hover:hover)]:group-hover:opacity-100 [@media(hover:hover)]:focus:opacity-100 transition-opacity"
                      >
                        <Star className="w-3.5 h-3.5" />
                      </button>
                    )
                  )}
                  {/* Revealed on hover only where there is a hover; a touch screen always shows it. */}
                  <button
                    onClick={() => deleteShot(m.id)}
                    aria-label={`Delete ${m.alt_text}`}
                    className="absolute top-1.5 right-1.5 p-2.5 [@media(hover:hover)]:p-1 rounded bg-background/80 text-text-dim hover:text-red-400 [@media(hover:hover)]:opacity-0 [@media(hover:hover)]:group-hover:opacity-100 [@media(hover:hover)]:focus:opacity-100 transition-opacity"
                  >
                    <Trash2 className="w-3.5 h-3.5" />
                  </button>
                </figure>
              ))}
            </div>
          )}
        </section>

        {/* ── Releases ── */}
        <section>
          <h2 className="text-sm font-bold uppercase text-text-dim mb-3">Releases</h2>

          {denied === null && (
            <p className="mb-4 text-sm text-text-muted">
              Clear personal paths and author notes before you export. If a privacy check
              stops a release, fix the source and rebuild the archive.{" "}
              <Link href="/docs/guides/making-your-first-mod#before-you-upload" className="text-gold hover:underline">
                Upload checklist
              </Link>
            </p>
          )}

          {denied === 401 && (
            <p className="text-sm text-text-muted">
              <a href={`/api/v1/auth/discord?next=/mods/${slug}/manage`} className="text-gold hover:underline">
                Sign in
              </a>{" "}
              to see this mod&apos;s releases.
            </p>
          )}
          {denied === 403 && (
            <p className="text-sm text-text-muted">
              Only this mod&apos;s owner, authors and moderators can see its releases here.
            </p>
          )}

          {denied === null && (
            <div className="flex flex-wrap items-start gap-2 mb-4">
              <input
                aria-label="Release version"
                disabled={busy}
                value={version}
                onChange={(e) => setVersion(e.target.value)}
                pattern="\d+\.\d+\.\d+.*"
                className="w-28 px-3 py-2 text-sm font-mono rounded-lg bg-background border border-border text-foreground focus:border-gold/60 focus:outline-none"
                placeholder="1.0.0"
              />
              <textarea
                aria-label="Release notes"
                placeholder="Release notes (optional)"
                rows={2}
                maxLength={65536}
                value={notes}
                disabled={busy}
                onChange={(e) => setNotes(e.target.value)}
                className="min-w-48 flex-1 px-3 py-2 text-sm rounded-lg bg-background border border-border text-foreground focus:border-gold/60 focus:outline-none"
              />
              <button
                onClick={createRelease}
                disabled={busy}
                className="flex items-center gap-2 px-4 py-2 text-sm font-semibold rounded-lg bg-gold text-background hover:brightness-110 disabled:opacity-40 transition-all"
              >
                <PackagePlus className="w-4 h-4" />
                New release
              </button>
            </div>
          )}

          <div className="space-y-3">
            {releases.map((r) => (
              <div key={r.id} className="rounded-lg border border-border p-4">
                <div className="flex items-center justify-between mb-1">
                  <span className="font-mono text-sm text-foreground">v{r.version}</span>
                  <StatusChip
                    status={
                      r.status === "pending" && r.findings.some((f) => f.code === "awaiting_review")
                        ? "awaiting review"
                        : r.status
                    }
                  />
                </div>

                {upload?.id === r.id && (
                  <p role="status" className="mt-2 text-sm text-gold">{upload.message}</p>
                )}
                {(r.status === "pending" || r.status === "rejected") && (
                  <FileDropzone
                    className="mt-2"
                    rules={ARCHIVE_RULES}
                    multiple={false}
                    variant="inline"
                    busy={busy}
                    onFiles={(files, problems) => {
                      if (problems.length > 0) setBanner(problems.join(" "));
                      if (files[0]) void uploadArchive(r.id, files[0]);
                    }}
                    icon={<UploadCloud className="w-4 h-4 shrink-0 text-text-dim" />}
                    ariaLabel={`Upload the .mjolnir archive for v${r.version}`}
                    label={
                      r.status === "rejected"
                        ? "Drop a fixed .mjolnir archive here, or browse"
                        : "Drop the .mjolnir archive here, or browse"
                    }
                  />
                )}

                {r.status === "rejected" && r.review_reason && (
                  <p className="mt-2 text-xs text-red-300 whitespace-pre-wrap break-words">
                    Rejected by a moderator: {r.review_reason}
                  </p>
                )}

                {r.status === "published" && (
                  <p className="text-[11px] text-text-dim mt-1">
                    {r.chunk_count} chunk{r.chunk_count === 1 ? "" : "s"} indexed
                    {r.sha256 ? ` · sha256 ${r.sha256.slice(0, 16)}…` : ""}
                  </p>
                )}

                {r.findings.length > 0 && (
                  <ul className="mt-2 space-y-1">
                    {r.findings.map((f, i) => (
                      <li key={i} className="flex items-start gap-2 text-xs">
                        <AlertTriangle
                          className={`w-3.5 h-3.5 mt-0.5 shrink-0 ${
                            f.level === "error" ? "text-red-400" : "text-yellow-400"
                          }`}
                        />
                        <span className="min-w-0 break-words text-text-muted">
                          <span className="font-mono text-text-dim">{f.code}</span> {f.message}
                        </span>
                      </li>
                    ))}
                  </ul>
                )}
              </div>
            ))}
          </div>

          <p className="text-[11px] text-text-dim mt-4">
            Archive format:{" "}
            <Link href="/docs/notes/mjolnir-format" className="text-gold hover:underline">
              the .mjolnir spec
            </Link>
            . Your first published release takes the mod live.
          </p>
        </section>
      </main>
      <Footer />
    </>
  );
}

function StatusChip({ status }: { status: string }) {
  const styles: Record<string, string> = {
    published: "border-green-500/40 text-green-400",
    pending: "border-border text-text-dim",
    rejected: "border-red-500/40 text-red-400",
    yanked: "border-yellow-500/40 text-yellow-400",
  };
  return (
    <span
      className={`flex items-center gap-1 px-2 py-0.5 rounded text-[10px] font-bold uppercase border ${styles[status] ?? styles.pending}`}
    >
      {status === "published" && <CheckCircle2 className="w-3 h-3" />}
      {status}
    </span>
  );
}
