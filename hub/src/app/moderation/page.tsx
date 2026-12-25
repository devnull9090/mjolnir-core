"use client";

/**
 * The moderator's desk: gallery submissions and shared looks awaiting review, releases held
 * for a moderator, players reported from multiplayer and their matchmaking
 * bans, and the report queue. Every button here is a moderator-only API call — the
 * server enforces the role; this page just refuses to render for anyone
 * else so nobody stares at a wall of 403s.
 *
 * Admins additionally get the user directory: every registered account
 * with its Discord ID, findable by ID or name, the launcher's crash reports,
 * the developer logs players sent and players' /bench runs.
 *
 * One tab a desk, so the page is not one long scroll; the URL's hash names
 * the tab (/moderation#crashes), and a tab's data loads when it opens
 * except the counts the tab bar shows.
 */
import { useCallback, useEffect, useState } from "react";
import Link from "next/link";
import { Check, Copy, Search, ShieldCheck, X } from "lucide-react";

import { PageShell } from "../components/ui";
import { useHub } from "../components/HubKit";
import type { AdminUser, HiddenMod, QueuedMedia, Report } from "@mjolnir/hub-kit";
import { formatBytes } from "@mjolnir/hub-kit";
import { PlayerReports } from "./PlayerReports";
import { Looks } from "./Looks";
import { Releases } from "./Releases";
import { Crashes } from "./Crashes";
import { Logs } from "./Logs";
import { Benches } from "./Benches";

type Tab = "gallery" | "looks" | "releases" | "players" | "hidden" | "reports" | "users" | "crashes" | "logs" | "benchmarks";

const TABS: { key: Tab; label: string; admin?: boolean }[] = [
  { key: "gallery", label: "Gallery" },
  { key: "looks", label: "Looks" },
  { key: "releases", label: "Releases" },
  { key: "players", label: "Players" },
  { key: "hidden", label: "Hidden mods" },
  { key: "reports", label: "Reports" },
  { key: "users", label: "Users", admin: true },
  { key: "crashes", label: "Crashes", admin: true },
  { key: "logs", label: "Logs", admin: true },
  { key: "benchmarks", label: "Benchmarks", admin: true },
];

export default function ModerationPage() {
  const { client, user, ready, signIn } = useHub();
  const [queue, setQueue] = useState<QueuedMedia[] | null>(null);
  const [heldLooks, setHeldLooks] = useState<number | null>(null);
  const [heldReleases, setHeldReleases] = useState<number | null>(null);
  const [reports, setReports] = useState<Report[] | null>(null);
  const [hidden, setHidden] = useState<HiddenMod[] | null>(null);
  const [banner, setBanner] = useState<string | null>(null);
  const [busy, setBusy] = useState<string | null>(null);
  const [userQuery, setUserQuery] = useState("");
  const [users, setUsers] = useState<AdminUser[] | null>(null);
  const [userTotal, setUserTotal] = useState(0);
  const [copiedId, setCopiedId] = useState<string | null>(null);

  const isModerator = user !== null && user.role !== "user";
  const isAdmin = user !== null && user.role === "admin";

  const [tab, setTab] = useState<Tab>("gallery");
  useEffect(() => {
    const fromHash = () => {
      const h = window.location.hash.slice(1);
      if (TABS.some((t) => t.key === h)) setTab(h as Tab);
    };
    fromHash();
    window.addEventListener("hashchange", fromHash);
    return () => window.removeEventListener("hashchange", fromHash);
  }, []);
  const tabs = TABS.filter((t) => !t.admin || isAdmin);
  // An admin tab in a moderator's link falls back to the first.
  const active: Tab = tabs.some((t) => t.key === tab) ? tab : "gallery";
  const pick = (t: Tab) => {
    setTab(t);
    history.replaceState(null, "", `#${t}`);
  };

  const load = useCallback(() => {
    if (!isModerator) return;
    client
      .listModerationMedia("pending")
      .then(setQueue)
      .catch((e) => setBanner(e instanceof Error ? e.message : String(e)));
    client
      .listModerationLooks("images")
      .then((r) => setHeldLooks(r.length))
      .catch((e) => setBanner(e instanceof Error ? e.message : String(e)));
    client
      .listReleaseReviews("pending")
      .then((r) => setHeldReleases(r.length))
      .catch((e) => setBanner(e instanceof Error ? e.message : String(e)));
    client
      .listReports("open")
      .then(setReports)
      .catch((e) => setBanner(e instanceof Error ? e.message : String(e)));
    client
      .listHiddenMods()
      .then(setHidden)
      .catch((e) => setBanner(e instanceof Error ? e.message : String(e)));
  }, [client, isModerator]);

  useEffect(load, [load]);

  const searchUsers = useCallback(
    (q: string) => {
      if (!isAdmin) return;
      client
        .listUsers(q || undefined)
        .then((r) => {
          setUsers(r.users);
          setUserTotal(r.total);
        })
        .catch((e) => setBanner(e instanceof Error ? e.message : String(e)));
    },
    [client, isAdmin],
  );

  useEffect(() => searchUsers(""), [searchUsers]);

  const copyDiscordId = async (id: string) => {
    try {
      await navigator.clipboard.writeText(id);
      setCopiedId(id);
      setTimeout(() => setCopiedId((c) => (c === id ? null : c)), 1500);
    } catch {
      // Clipboard access denied; the ID is visible to select by hand.
    }
  };

  const decideMedia = async (id: string, action: "approve" | "reject") => {
    setBusy(id);
    setBanner(null);
    try {
      await client.decideMedia(id, action);
      setQueue((q) => (q ? q.filter((m) => m.id !== id) : q));
    } catch (e) {
      setBanner(e instanceof Error ? e.message : String(e));
    } finally {
      setBusy(null);
    }
  };

  // Resolves the report too: emptying the profile is the decision.
  const clearProfile = async (report: Report) => {
    setBusy(report.id);
    setBanner(null);
    try {
      await client.clearProfile(report.subject_id);
      await client.decideReport(report.id, "resolve");
      setReports((r) => (r ? r.filter((x) => x.id !== report.id) : r));
    } catch (e) {
      setBanner(e instanceof Error ? e.message : String(e));
    } finally {
      setBusy(null);
    }
  };

  const decideReport = async (id: string, action: "resolve" | "dismiss") => {
    setBusy(id);
    setBanner(null);
    try {
      await client.decideReport(id, action);
      setReports((r) => (r ? r.filter((x) => x.id !== id) : r));
    } catch (e) {
      setBanner(e instanceof Error ? e.message : String(e));
    } finally {
      setBusy(null);
    }
  };

  const decideMod = async (slug: string, action: "restore" | "remove") => {
    setBusy(slug);
    setBanner(null);
    try {
      await client.decideMod(slug, action);
      setHidden((h) => (h ? h.filter((m) => m.slug !== slug) : h));
    } catch (e) {
      setBanner(e instanceof Error ? e.message : String(e));
    } finally {
      setBusy(null);
    }
  };

  return (
    <PageShell width="6xl" className="touch-targets">
        <div className="flex items-center gap-3 mb-8">
          <ShieldCheck className="w-7 h-7 text-gold" />
          <h1 className="text-3xl font-black text-foreground">Moderation</h1>
        </div>

        {!ready ? (
          <p className="text-text-dim">Loading…</p>
        ) : !user ? (
          <p className="text-text-muted">
            <button onClick={signIn} className="text-gold hover:underline cursor-pointer">
              Sign in
            </button>{" "}
            to continue.
          </p>
        ) : !isModerator ? (
          <p className="text-text-muted">Moderators only.</p>
        ) : (
          <>
            {banner && (
              <div className="mb-6 rounded-lg border border-red-500/40 bg-red-500/10 px-4 py-2 text-sm text-red-300">
                {banner}
              </div>
            )}

            <nav role="tablist" className="-mx-4 mb-8 flex gap-x-1 overflow-x-auto border-b border-border px-4 pb-px sm:pb-0 sm:mx-0 sm:flex-wrap sm:overflow-visible sm:px-0">
              {tabs.map((t, i) => {
                const count =
                  t.key === "gallery" ? queue?.length : t.key === "looks" ? heldLooks : t.key === "releases" ? heldReleases : t.key === "hidden" ? hidden?.length : t.key === "reports" ? reports?.length : undefined;
                return (
                  <button
                    key={t.key}
                    role="tab"
                    aria-selected={active === t.key}
                    onClick={() => pick(t.key)}
                    className={`-mb-px shrink-0 whitespace-nowrap border-b-2 px-3 py-2.5 text-sm font-semibold transition-colors cursor-pointer sm:py-2 ${
                      t.admin && !tabs[i - 1]?.admin ? "ml-3" : ""
                    } ${
                      active === t.key
                        ? "border-gold text-gold"
                        : "border-transparent text-text-muted hover:text-foreground"
                    }`}
                  >
                    {t.label}
                    {count ? (
                      <span className="ml-1.5 rounded-full bg-surface-card px-1.5 py-0.5 text-[10px] text-text-muted">
                        {count}
                      </span>
                    ) : null}
                  </button>
                );
              })}
            </nav>

            {/* ── Gallery queue ── */}
            {active === "gallery" && (
            <section>
              <h2 className="text-sm font-bold uppercase text-text-dim mb-3">
                Gallery submissions{queue ? ` · ${queue.length}` : ""}
              </h2>

              {queue === null ? (
                <p className="text-text-dim text-sm">Loading…</p>
              ) : queue.length === 0 ? (
                <p className="text-text-dim text-sm">Queue is empty. Good.</p>
              ) : (
                <div className="space-y-4">
                  {queue.map((m) => (
                    <div key={m.id} className="rounded-lg border border-border p-4 flex flex-wrap gap-4">
                      {m.kind === "video" ? (
                        <video
                          src={m.url}
                          controls
                          preload="metadata"
                          className="w-full sm:w-64 rounded-lg border border-border"
                        />
                      ) : (
                        // eslint-disable-next-line @next/next/no-img-element
                        <img
                          src={m.url}
                          alt={m.alt_text}
                          className="w-full sm:w-64 rounded-lg border border-border object-cover"
                        />
                      )}
                      <div className="flex-1 min-w-48">
                        <p className="text-sm text-foreground mb-1 break-words">{m.alt_text}</p>
                        <p className="text-xs text-text-dim mb-3">
                          {m.kind} · {m.file_size ? formatBytes(m.file_size) : "size unknown"} · by{" "}
                          <span className="text-text-muted">{m.uploader}</span> · for{" "}
                          <Link
                            href={`/${m.owner.type}s/${m.owner.slug}`}
                            className="text-gold hover:underline"
                          >
                            {m.owner_name}
                          </Link>
                          {m.owner.type === "tool" && (
                            <span className="text-text-dim"> (tool)</span>
                          )}
                        </p>
                        <div className="flex gap-2">
                          <button
                            onClick={() => decideMedia(m.id, "approve")}
                            disabled={busy === m.id}
                            className="flex items-center gap-1.5 px-3 py-1.5 text-xs font-semibold rounded-lg bg-green-500/15 text-green-400 hover:bg-green-500/25 disabled:opacity-40 transition-colors cursor-pointer"
                          >
                            <Check className="w-3.5 h-3.5" />
                            Approve
                          </button>
                          <button
                            onClick={() => decideMedia(m.id, "reject")}
                            disabled={busy === m.id}
                            className="flex items-center gap-1.5 px-3 py-1.5 text-xs font-semibold rounded-lg bg-red-500/15 text-red-400 hover:bg-red-500/25 disabled:opacity-40 transition-colors cursor-pointer"
                          >
                            <X className="w-3.5 h-3.5" />
                            Reject
                          </button>
                        </div>
                      </div>
                    </div>
                  ))}
                </div>
              )}
            </section>
            )}

            {/* ── Shared looks: pictures, hidden, reported ── */}
            {active === "looks" && <Looks client={client} onError={setBanner} onPending={setHeldLooks} />}

            {/* ── Releases held for a moderator ── */}
            {active === "releases" && (
              <Releases client={client} onError={setBanner} onPending={setHeldReleases} />
            )}

            {/* ── Player reports and matchmaking bans ── */}
            {active === "players" && <PlayerReports client={client} onError={setBanner} />}

            {/* ── Hidden mods ── */}
            {active === "hidden" && (
            <section>
              <h2 className="text-sm font-bold uppercase text-text-dim mb-3">
                Hidden mods{hidden ? ` · ${hidden.length}` : ""}
              </h2>

              {hidden === null ? (
                <p className="text-text-dim text-sm">Loading…</p>
              ) : hidden.length === 0 ? (
                <p className="text-text-dim text-sm">Nothing is hidden.</p>
              ) : (
                <div className="space-y-3">
                  {hidden.map((m) => (
                    <div key={m.id} className="rounded-lg border border-border p-4">
                      <p className="text-sm mb-1">
                        <Link href={`/mods/${m.slug}`} className="text-gold hover:underline font-semibold">
                          {m.name}
                        </Link>{" "}
                        <span className="text-text-dim">
                          by <span className="text-text-muted">{m.owner}</span> ·{" "}
                          {m.open_reporters} account{m.open_reporters === 1 ? "" : "s"} with open
                          reports · hidden {m.hidden_at}
                        </span>
                      </p>
                      <div className="flex gap-2 mt-2">
                        <button
                          onClick={() => decideMod(m.slug, "restore")}
                          disabled={busy === m.slug}
                          className="px-3 py-1.5 text-xs font-semibold rounded-lg bg-green-500/15 text-green-400 hover:bg-green-500/25 disabled:opacity-40 transition-colors cursor-pointer"
                        >
                          Restore
                        </button>
                        <button
                          onClick={() => decideMod(m.slug, "remove")}
                          disabled={busy === m.slug}
                          className="px-3 py-1.5 text-xs font-semibold rounded-lg bg-red-500/15 text-red-400 hover:bg-red-500/25 disabled:opacity-40 transition-colors cursor-pointer"
                        >
                          Remove
                        </button>
                      </div>
                    </div>
                  ))}
                </div>
              )}
            </section>
            )}

            {/* ── Reports ── */}
            {active === "reports" && (
            <section>
              <h2 className="text-sm font-bold uppercase text-text-dim mb-3">
                Open reports{reports ? ` · ${reports.length}` : ""}
              </h2>

              {reports === null ? (
                <p className="text-text-dim text-sm">Loading…</p>
              ) : reports.length === 0 ? (
                <p className="text-text-dim text-sm">Nothing reported.</p>
              ) : (
                <div className="space-y-3">
                  {reports.map((r) => (
                    <div key={r.id} className="rounded-lg border border-border p-4">
                      <div className="flex flex-wrap items-center gap-2 mb-1">
                        <span className="px-2 py-0.5 rounded text-[10px] font-bold uppercase bg-red-500/15 text-red-400">
                          {r.reason}
                        </span>
                        <span className="text-xs text-text-dim">
                          {r.subject_type}{" "}
                          {r.subject_type === "user" ? (
                            <Link href={`/users/${r.subject_id}`} className="text-gold hover:underline">
                              profile
                            </Link>
                          ) : (
                            <span className="font-mono">{r.subject_id.slice(0, 8)}…</span>
                          )}{" "}
                          reported by <span className="text-text-muted">{r.reporter}</span>
                        </span>
                      </div>
                      {r.detail && <p className="text-sm text-text-muted mb-2 break-words">{r.detail}</p>}
                      <div className="flex gap-2">
                        <button
                          onClick={() => decideReport(r.id, "resolve")}
                          disabled={busy === r.id}
                          className="px-3 py-1.5 text-xs font-semibold rounded-lg bg-green-500/15 text-green-400 hover:bg-green-500/25 disabled:opacity-40 transition-colors cursor-pointer"
                        >
                          Resolve
                        </button>
                        <button
                          onClick={() => decideReport(r.id, "dismiss")}
                          disabled={busy === r.id}
                          className="px-3 py-1.5 text-xs font-semibold rounded-lg bg-surface-card text-text-muted hover:text-foreground disabled:opacity-40 transition-colors cursor-pointer"
                        >
                          Dismiss
                        </button>
                        {r.subject_type === "user" && (
                          <button
                            onClick={() => clearProfile(r)}
                            disabled={busy === r.id}
                            className="px-3 py-1.5 text-xs font-semibold rounded-lg bg-red-500/15 text-red-400 hover:bg-red-500/25 disabled:opacity-40 transition-colors cursor-pointer"
                          >
                            Remove bio and links
                          </button>
                        )}
                      </div>
                    </div>
                  ))}
                </div>
              )}
            </section>
            )}

            {/* ── User directory (admins) ── */}
            {isAdmin && active === "users" && (
              <section>
                <h2 className="text-sm font-bold uppercase text-text-dim mb-3">
                  Users{users ? ` · ${userTotal}` : ""}
                </h2>

                <form
                  onSubmit={(e) => {
                    e.preventDefault();
                    searchUsers(userQuery);
                  }}
                  className="flex gap-2 mb-4"
                >
                  <input
                    type="text"
                    value={userQuery}
                    onChange={(e) => setUserQuery(e.target.value)}
                    placeholder="Discord ID, username, or display name"
                    className="flex-1 rounded-lg border border-border bg-surface-card px-3 py-2 text-sm text-foreground placeholder:text-text-dim focus:outline-none focus:border-gold"
                  />
                  <button
                    type="submit"
                    className="flex items-center gap-1.5 px-3 py-2 text-xs font-semibold rounded-lg bg-gold/15 text-gold hover:bg-gold/25 transition-colors cursor-pointer"
                  >
                    <Search className="w-3.5 h-3.5" />
                    Search
                  </button>
                </form>

                {users === null ? (
                  <p className="text-text-dim text-sm">Loading…</p>
                ) : users.length === 0 ? (
                  <p className="text-text-dim text-sm">No accounts match.</p>
                ) : (
                  <div className="space-y-2">
                    {users.map((u) => (
                      <div
                        key={u.id}
                        className="rounded-lg border border-border p-3 flex flex-wrap items-center gap-3"
                      >
                        {u.avatar_url ? (
                          // eslint-disable-next-line @next/next/no-img-element
                          <img
                            src={u.avatar_url}
                            alt=""
                            className="w-8 h-8 rounded-full border border-border"
                          />
                        ) : (
                          <div className="w-8 h-8 rounded-full border border-border bg-surface-card" />
                        )}
                        <div className="min-w-40">
                          <p className="text-sm text-foreground font-semibold">
                            {u.display_name ?? u.discord_username}
                            {u.role !== "user" && (
                              <span className="ml-2 px-1.5 py-0.5 rounded text-[10px] font-bold uppercase bg-gold/15 text-gold align-middle">
                                {u.role}
                              </span>
                            )}
                            {u.banned_at && (
                              <span className="ml-2 px-1.5 py-0.5 rounded text-[10px] font-bold uppercase bg-red-500/15 text-red-400 align-middle">
                                banned
                              </span>
                            )}
                          </p>
                          <p className="text-xs text-text-dim">
                            @{u.discord_username} · joined {u.created_at.slice(0, 10)} · trust{" "}
                            {u.trust_level}
                          </p>
                        </div>
                        <button
                          onClick={() => copyDiscordId(u.discord_id)}
                          title="Copy Discord ID"
                          className="ml-auto flex items-center gap-1.5 px-2 py-1 text-xs font-mono rounded-lg bg-surface-card text-text-muted hover:text-foreground transition-colors cursor-pointer"
                        >
                          {copiedId === u.discord_id ? (
                            <Check className="w-3.5 h-3.5 text-green-400" />
                          ) : (
                            <Copy className="w-3.5 h-3.5" />
                          )}
                          {u.discord_id}
                        </button>
                      </div>
                    ))}
                    {userTotal > users.length && (
                      <p className="text-xs text-text-dim">
                        Showing {users.length} of {userTotal} — narrow the search to see the rest.
                      </p>
                    )}
                  </div>
                )}
              </section>
            )}

            {/* ── Crash reports from the launcher (admins) ── */}
            {isAdmin && active === "crashes" && <Crashes client={client} onError={setBanner} />}

            {/* ── Developer logs players sent from the launcher (admins) ── */}
            {isAdmin && active === "logs" && <Logs client={client} onError={setBanner} />}

            {/* ── Players' /bench runs (admins) ── */}
            {isAdmin && active === "benchmarks" && <Benches client={client} onError={setBanner} />}
          </>
        )}
    </PageShell>
  );
}
