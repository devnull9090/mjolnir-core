"use client";

import { Avatar, type Player } from "@mjolnir/hub-kit";
import { VolumeX } from "lucide-react";
import { useEffect, useState } from "react";
import { useHub } from "../components/HubKit";

/** Keyed by listener so an account change also discards the loaded list. */
export function VoiceBlocks({ listener }: { listener: string }) {
  const { client } = useHub();
  const [players, setPlayers] = useState<Player[] | null>(null);
  const [removed, setRemoved] = useState<Set<string>>(new Set());
  const [busy, setBusy] = useState<string | null>(null);
  const [error, setError] = useState("");
  const [attempt, setAttempt] = useState(0);

  useEffect(() => {
    let active = true;
    client.listMyVoiceBlocks().then((data) => {
      if (!active) return;
      if (data.listener_id !== listener) {
        setError("Your account changed. Reload to see the current account.");
        return;
      }
      setPlayers(data.players);
    }).catch(() => {
      if (active) setError("Couldn’t load your voice blocks.");
    });
    return () => { active = false; };
  }, [client, listener, attempt]);

  async function toggle(id: string) {
    if (busy) return;
    setBusy(id);
    setError("");
    try {
      const { blocked } = await client.setVoiceBlock(listener, id, removed.has(id));
      setRemoved((previous) => {
        const next = new Set(previous);
        if (blocked) next.delete(id);
        else next.add(id);
        return next;
      });
    } catch {
      setError("Couldn’t save your change. Please try again.");
    } finally {
      setBusy(null);
    }
  }

  return (
    <section aria-labelledby="voice-blocks" className="mt-8 border-t border-border pt-6">
      <h2 id="voice-blocks" className="flex items-center gap-2 text-xl font-bold text-foreground">
        <VolumeX className="size-5 text-gold" aria-hidden />
        Voice blocks
      </h2>
      <p className="mt-2 text-sm text-text-muted">
        Block a player’s voice from their lobby card or the in-game scoreboard. Only you can see your list.
        Moderators see how many people block each player. Changes here can take up to five minutes to reach an online game.
      </p>
      {error && (
        <p role="alert" className="mt-3 text-sm text-red-400">
          {error}
          {!players && (
            <button type="button" className="ml-2 text-gold underline" onClick={() => { setError(""); setAttempt(attempt + 1); }}>
              Retry
            </button>
          )}
        </p>
      )}
      {!players && !error && <p className="mt-4 text-sm text-text-dim">Loading…</p>}
      {players?.length === 0 && <p className="mt-4 text-sm text-text-dim">No saved voice blocks.</p>}
      {players && players.length > 0 && (
        <ul className="mt-4 max-h-96 divide-y divide-border overflow-auto rounded-xl border border-border">
          {players.map((p) => {
            const unblocked = removed.has(p.id);
            return (
              <li key={p.id} className="flex items-center gap-2 px-2 py-3 text-sm sm:gap-3 sm:px-4">
                <Avatar url={p.avatar_url} />
                <div className="min-w-0 flex-1 wrap-anywhere">
                  <p className="font-semibold text-foreground">{p.name}</p>
                  <p className="text-xs text-text-muted">@{p.username}</p>
                  <span role="status" className="text-xs text-text-muted empty:hidden">
                    {busy === p.id ? "Saving…" : unblocked ? "Unblocked" : ""}
                  </span>
                </div>
                <button
                  type="button"
                  className="min-h-10 rounded-lg border border-border px-3 font-semibold text-gold hover:bg-surface-raised disabled:opacity-60"
                  disabled={busy !== null}
                  onClick={() => toggle(p.id)}
                  aria-label={`${unblocked ? "Undo unblock for" : "Unblock"} ${p.name} (@${p.username})`}
                >
                  {unblocked ? "Undo" : "Unblock"}
                </button>
              </li>
            );
          })}
        </ul>
      )}
    </section>
  );
}
