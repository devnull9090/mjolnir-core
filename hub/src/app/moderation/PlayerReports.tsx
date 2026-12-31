"use client";

/**
 * Player reports from multiplayer, grouped by the player reported, and the
 * matchmaking bans in force (docs/player_identity.md).
 *
 * A moderator reads every report against someone at once, with the match
 * each was filed from and whether the hub has both players in it, then
 * upholds or dismisses each and, if it comes to that, bans the player from
 * matchmaking for a while or for good. Dismissed reports leave the public
 * count on the player's profile; upheld ones stay in it.
 */
import { useCallback, useEffect, useState } from "react";
import Link from "next/link";
import { Ban, Check, ChevronDown, ChevronRight, MessageSquare, X } from "lucide-react";
import { AvatarImage } from "../components/ui/AvatarImage";
import { Select } from "../components/HubKit";

import type {
  BannedPlayer,
  HubClient,
  MatchChatLog,
  PlayerReportReason,
  ReportedPlayer,
  VoiceBlockCount,
} from "@mjolnir/hub-kit";

const REASONS: Record<PlayerReportReason, string> = {
  cheating: "Cheating",
  betraying: "Betraying",
  harassment: "Harassment",
  griefing: "Griefing / AFK",
  quitting: "Quitting",
  name: "Name or avatar",
  other: "Other",
};

const DURATIONS: [string, number | undefined][] = [
  ["1 day", 1],
  ["3 days", 3],
  ["7 days", 7],
  ["30 days", 30],
  ["Permanent", undefined],
];

const STATUSES = ["open", "upheld", "dismissed"] as const;
type Status = (typeof STATUSES)[number];

function when(sqlite: string | null): string {
  return sqlite ? sqlite.slice(0, 16).replace("T", " ") : "";
}

function until(expires: string | null): string {
  return expires ? `until ${when(expires)} UTC` : "permanently";
}

/** The placeholder disc always renders; a stale avatar that 404s removes itself to show it. */
function PlayerAvatar({ url }: { url: string | null }) {
  return (
    <div className="relative w-9 h-9 shrink-0 overflow-hidden rounded-full border border-border bg-surface-card">
      {url && <AvatarImage src={url} className="absolute inset-0 h-full w-full object-cover" />}
    </div>
  );
}

/** m:ss into the match. */
function clock(ms: number): string {
  const s = Math.floor(ms / 1000);
  return `${Math.floor(s / 60)}:${String(s % 60).padStart(2, "0")}`;
}

/**
 * The match's chat as the host's game sent it, fetched when opened. Lines
 * the reported player sent stand out: by the account the host resolved for
 * them, or by the in-game name the reporter saw.
 */
function ChatLog({
  client,
  hostMatchId,
  count,
  subjectId,
  subjectName,
}: {
  client: HubClient;
  hostMatchId: string;
  count: number;
  subjectId: string;
  subjectName: string | null;
}) {
  const [open, setOpen] = useState(false);
  const [log, setLog] = useState<MatchChatLog | null>(null);
  const [error, setError] = useState<string | null>(null);

  const toggle = () => {
    const next = !open;
    setOpen(next);
    if (next && !log) {
      setError(null);
      client
        .getMatchChatLog(hostMatchId)
        .then(setLog)
        .catch((e: unknown) => setError(e instanceof Error ? e.message : String(e)));
    }
  };

  return (
    <div className="mt-1.5">
      <button
        onClick={toggle}
        className="flex items-center gap-1 text-[11px] font-semibold text-text-muted hover:text-foreground transition-colors cursor-pointer"
      >
        {open ? <ChevronDown className="w-3 h-3" /> : <ChevronRight className="w-3 h-3" />}
        <MessageSquare className="w-3 h-3" />
        Chat log ({count})
      </button>
      {open && (
        <div className="mt-1.5 max-h-72 overflow-y-auto rounded-md border border-border bg-surface px-2 py-1.5 font-mono text-[11px] leading-relaxed">
          {error ? (
            <p className="text-red-400">{error}</p>
          ) : !log ? (
            <p className="text-text-dim">Loading…</p>
          ) : log.lines.length === 0 ? (
            <p className="text-text-dim">Nobody said anything.</p>
          ) : (
            log.lines.map((l) => {
              const subject = l.user_id === subjectId || (!!subjectName && l.name === subjectName);
              const team = l.team === "red" ? "text-red-400" : l.team === "blue" ? "text-sky-400" : "text-text-muted";
              return (
                <div
                  key={l.seq}
                  className={`flex gap-2 px-1 rounded ${subject ? "bg-gold/15" : ""}`}
                >
                  <span className="text-text-dim shrink-0 tabular-nums">{clock(l.t_ms)}</span>
                  <span className="min-w-0 break-words">
                    {l.channel === "team" && <span className="text-text-dim">[TEAM] </span>}
                    <span
                      className={`font-semibold ${subject ? "text-gold" : team}`}
                      title={l.display_name ? `In game: ${l.name}` : undefined}
                    >
                      {l.display_name || l.name}
                    </span>
                    {/* The in-game name, where there is no hover to show it. */}
                    {l.display_name && l.display_name !== l.name && (
                      <span className="text-text-dim [@media(hover:hover)]:hidden"> ({l.name})</span>
                    )}
                    <span className="text-text-dim">: </span>
                    <span className="text-foreground whitespace-pre-wrap">{l.text}</span>
                  </span>
                </div>
              );
            })
          )}
        </div>
      )}
    </div>
  );
}

function BanForm({
  busy,
  onBan,
}: {
  busy: boolean;
  onBan: (reason: string, days: number | undefined) => void;
}) {
  const [reason, setReason] = useState("");
  const [duration, setDuration] = useState(2);
  return (
    <form
      onSubmit={(e) => {
        e.preventDefault();
        if (reason.trim()) onBan(reason.trim(), DURATIONS[duration][1]);
      }}
      className="flex flex-wrap gap-2 mt-3"
    >
      <input
        type="text"
        value={reason}
        onChange={(e) => setReason(e.target.value)}
        maxLength={500}
        placeholder="Why (the player sees this)"
        className="flex-1 min-w-48 rounded-lg border border-border bg-surface-card px-3 py-1.5 text-xs text-foreground placeholder:text-text-dim focus:outline-none focus:border-gold"
      />
      <Select
        value={String(duration)}
        onChange={(v) => setDuration(Number(v))}
        options={DURATIONS.map(([label], i) => ({ value: String(i), label }))}
        ariaLabel="Ban duration"
        size="sm"
        className="w-32"
      />
      <button
        type="submit"
        disabled={busy || !reason.trim()}
        className="flex items-center gap-1.5 px-3 py-1.5 text-xs font-semibold rounded-lg bg-red-500/15 text-red-400 hover:bg-red-500/25 disabled:opacity-40 transition-colors cursor-pointer"
      >
        <Ban className="w-3.5 h-3.5" />
        Ban from matchmaking
      </button>
    </form>
  );
}

export function PlayerReports({
  client,
  onError,
}: {
  client: HubClient;
  onError: (message: string | null) => void;
}) {
  const [status, setStatus] = useState<Status>("open");
  const [players, setPlayers] = useState<ReportedPlayer[] | null>(null);
  const [bans, setBans] = useState<BannedPlayer[] | null>(null);
  const [blocks, setBlocks] = useState<VoiceBlockCount[] | "error" | null>(null);
  const [voiceRefresh, setVoiceRefresh] = useState(0);
  const [busy, setBusy] = useState<string | null>(null);

  const fail = useCallback((e: unknown) => onError(e instanceof Error ? e.message : String(e)), [onError]);

  // Counts are independent of the selected report status.
  useEffect(() => {
    let active = true;
    client.listVoiceBlockCounts().then((rows) => {
      if (active) setBlocks(rows);
    }).catch(() => {
      if (active) setBlocks("error");
    });
    return () => { active = false; };
  }, [client, voiceRefresh]);

  const load = useCallback(() => {
    client.listPlayerReports(status).then(setPlayers).catch(fail);
    client.listMatchmakingBans().then(setBans).catch(fail);
  }, [client, status, fail]);

  useEffect(load, [load]);

  const act = async (key: string, run: () => Promise<unknown>) => {
    setBusy(key);
    onError(null);
    try {
      await run();
      load();
      setVoiceRefresh((value) => value + 1);
    } catch (e) {
      fail(e);
    } finally {
      setBusy(null);
    }
  };

  return (
    <>
      <section className="mb-12">
        <div className="flex flex-wrap items-center gap-3 mb-3">
          <h2 className="text-sm font-bold uppercase text-text-dim">
            Player reports{players ? ` · ${players.length}` : ""}
          </h2>
          <div className="flex gap-1 ml-auto">
            {STATUSES.map((s) => (
              <button
                key={s}
                onClick={() => {
                  if (s === status) return;
                  setPlayers(null);
                  setStatus(s);
                }}
                className={`px-2.5 py-1 text-xs font-semibold rounded-lg capitalize transition-colors cursor-pointer ${
                  s === status ? "bg-gold/15 text-gold" : "text-text-muted hover:text-foreground"
                }`}
              >
                {s}
              </button>
            ))}
          </div>
        </div>

        {players === null ? (
          <p className="text-text-dim text-sm">Loading…</p>
        ) : players.length === 0 ? (
          <p className="text-text-dim text-sm">
            {status === "open" ? "No players reported." : `No ${status} reports.`}
          </p>
        ) : (
          <div className="space-y-4">
            {players.map((p) => (
              <div key={p.player.id} className="rounded-lg border border-border p-4">
                <div className="flex flex-wrap items-center gap-3">
                  <PlayerAvatar url={p.player.avatar_url} />
                  <div className="min-w-0">
                    <Link
                      href={`/users/${p.player.id}`}
                      className="text-sm font-semibold text-gold hover:underline"
                    >
                      {p.player.name}
                    </Link>
                    <p className="text-xs text-text-dim">
                      @{p.player.username} · {p.open_reports} open · {p.counted_reports} public
                      {p.voice_blocks > 0 && ` · ${p.voice_blocks} voice ${p.voice_blocks === 1 ? "block" : "blocks"}`}
                    </p>
                    {/* In the row, not only the chip's tooltip: a touch screen has no hover. */}
                    {p.ban?.reason && <p className="text-xs text-red-400 break-words">Banned for: {p.ban.reason}</p>}
                  </div>
                  {p.ban && (
                    <span
                      title={p.ban.reason}
                      className="ml-auto px-2 py-0.5 rounded text-[10px] font-bold uppercase bg-red-500/15 text-red-400"
                    >
                      Banned {until(p.ban.expires_at)}
                    </span>
                  )}
                </div>

                <div className="mt-3 space-y-2">
                  {p.reports.map((r) => (
                    <div key={r.id} className="rounded-md bg-surface-card px-3 py-2">
                      <div className="flex flex-wrap items-center gap-2 text-xs">
                        <span className="px-2 py-0.5 rounded text-[10px] font-bold uppercase bg-red-500/15 text-red-400">
                          {REASONS[r.reason] ?? r.reason}
                        </span>
                        <span className="text-text-dim">
                          by{" "}
                          <Link href={`/users/${r.reporter.id}`} className="text-text-muted hover:underline">
                            {r.reporter.name}
                          </Link>{" "}
                          · {when(r.created_at)}
                          {r.subject_name && <> · seen as “{r.subject_name}”</>}
                        </span>
                        {r.match_id ? (
                          <Link href={`/matches/${r.match_id}`} className="text-gold hover:underline">
                            match
                            {r.reporter_in_match === false || r.subject_in_match === false
                              ? " (a player is not linked to it)"
                              : ""}
                          </Link>
                        ) : r.host_match_id ? (
                          <span className="text-text-dim">match not on the hub</span>
                        ) : null}
                        {r.status !== "open" && (
                          <span className="text-text-dim">
                            · {r.status} by {r.decided_by ?? "?"} {when(r.decided_at)}
                            {r.decision_note && <> — {r.decision_note}</>}
                          </span>
                        )}
                        {r.status === "open" && (
                          <span className="ml-auto flex gap-1.5">
                            <button
                              onClick={() => act(r.id, () => client.decidePlayerReport(r.id, "uphold"))}
                              disabled={busy === r.id}
                              title="Agree with it; it stays in the public count"
                              className="flex items-center gap-1 px-2 py-1 text-[11px] font-semibold rounded-lg bg-green-500/15 text-green-400 hover:bg-green-500/25 disabled:opacity-40 transition-colors cursor-pointer"
                            >
                              <Check className="w-3 h-3" />
                              Uphold
                            </button>
                            <button
                              onClick={() => act(r.id, () => client.decidePlayerReport(r.id, "dismiss"))}
                              disabled={busy === r.id}
                              title="Unfounded; it leaves the public count"
                              className="flex items-center gap-1 px-2 py-1 text-[11px] font-semibold rounded-lg bg-surface text-text-muted hover:text-foreground disabled:opacity-40 transition-colors cursor-pointer"
                            >
                              <X className="w-3 h-3" />
                              Dismiss
                            </button>
                          </span>
                        )}
                      </div>
                      {r.detail && <p className="text-sm text-text-muted mt-1.5 whitespace-pre-wrap break-words">{r.detail}</p>}
                      {r.host_match_id && !!r.chat_lines && (
                        <ChatLog
                          client={client}
                          hostMatchId={r.host_match_id}
                          count={r.chat_lines}
                          subjectId={p.player.id}
                          subjectName={r.subject_name}
                        />
                      )}
                    </div>
                  ))}
                </div>

                {p.ban ? (
                  <button
                    onClick={() => act(p.player.id, () => client.liftMatchmakingBan(p.player.id))}
                    disabled={busy === p.player.id}
                    className="mt-3 px-3 py-1.5 text-xs font-semibold rounded-lg bg-surface-card text-text-muted hover:text-foreground disabled:opacity-40 transition-colors cursor-pointer"
                  >
                    Lift ban
                  </button>
                ) : (
                  <BanForm
                    busy={busy === p.player.id}
                    onBan={(reason, days) =>
                      act(p.player.id, () => client.banFromMatchmaking(p.player.id, reason, days))
                    }
                  />
                )}
              </div>
            ))}
          </div>
        )}
      </section>

      <section className="mb-12">
        <h2 className="text-sm font-bold uppercase text-text-dim mb-2">Voice blocks</h2>
        <p className="text-sm text-text-dim mb-3">
          Each count shows how many distinct accounts currently block this player’s voice.
          Use it alongside reports when reviewing possible abuse. Blocks alone never trigger a ban.
        </p>
        {blocks === "error" ? (
          <p role="alert" className="text-sm text-red-400">
            Couldn’t load the voice block counts.{" "}
            <button
              type="button"
              className="text-gold underline"
              onClick={() => { setBlocks(null); setVoiceRefresh((value) => value + 1); }}
            >
              Retry
            </button>
          </p>
        ) : blocks === null ? (
          <p className="text-text-dim text-sm">Loading…</p>
        ) : blocks.length === 0 ? (
          <p className="text-text-dim text-sm">No active voice blocks.</p>
        ) : (
          <div className="max-h-96 overflow-auto rounded-lg border border-border">
            <table className="w-full text-left text-sm">
              <caption className="sr-only">Up to 100 players with the most active voice blocks</caption>
              <thead className="text-xs uppercase text-text-dim">
                <tr>
                  <th scope="col" className="px-4 py-3">Player</th>
                  <th scope="col" className="px-4 py-3 text-right">Voice blocks</th>
                </tr>
              </thead>
              <tbody>
                {blocks.map(({ player, voice_blocks }) => (
                  <tr key={player.id} className="border-t border-border">
                    <td className="px-4 py-2">
                      <Link href={`/users/${player.id}`} className="font-semibold text-gold hover:underline wrap-anywhere">
                        {player.name}
                      </Link>
                      <span className="ml-2 text-xs text-text-dim break-all">@{player.username}</span>
                    </td>
                    <td className="px-4 py-2 text-right font-semibold tabular-nums">{voice_blocks}</td>
                  </tr>
                ))}
              </tbody>
            </table>
          </div>
        )}
      </section>

      <section className="mb-12">
        <h2 className="text-sm font-bold uppercase text-text-dim mb-3">
          Matchmaking bans{bans ? ` · ${bans.length}` : ""}
        </h2>
        {bans === null ? (
          <p className="text-text-dim text-sm">Loading…</p>
        ) : bans.length === 0 ? (
          <p className="text-text-dim text-sm">Nobody is banned.</p>
        ) : (
          <div className="space-y-2">
            {bans.map((b) => (
              <div key={b.id} className="rounded-lg border border-border p-3 flex flex-wrap items-center gap-3">
                <PlayerAvatar url={b.player.avatar_url} />
                <div className="min-w-0 flex-1">
                  <Link href={`/users/${b.player.id}`} className="text-sm font-semibold text-gold hover:underline">
                    {b.player.name}
                  </Link>
                  <p className="text-xs text-text-dim break-words">
                    {until(b.expires_at)} · by {b.banned_by ?? "?"} on {when(b.created_at)} — {b.reason}
                  </p>
                </div>
                <button
                  onClick={() => act(b.player.id, () => client.liftMatchmakingBan(b.player.id))}
                  disabled={busy === b.player.id}
                  className="px-3 py-1.5 text-xs font-semibold rounded-lg bg-surface-card text-text-muted hover:text-foreground disabled:opacity-40 transition-colors cursor-pointer"
                >
                  Lift
                </button>
              </div>
            ))}
          </div>
        )}
      </section>
    </>
  );
}
