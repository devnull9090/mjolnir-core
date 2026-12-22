"use client";

import { useState } from "react";
import { useRouter } from "next/navigation";
import { Check, Heart, Link2 } from "lucide-react";
import { ActionButton, ErrorNote, type LookReportReason } from "@mjolnir/hub-kit";

import { Select, useHub } from "../../components/HubKit";

const BUTTON =
  "inline-flex min-h-10 cursor-pointer items-center justify-center gap-2 rounded-lg border border-border-bright bg-surface px-4 text-sm font-semibold text-foreground transition-all hover:border-gold/60 hover:text-gold disabled:opacity-60";

export function LikeButton({ id, liked, count }: { id: string; liked: boolean; count: number }) {
  const { client, user, signIn } = useHub();
  const [state, setState] = useState({ liked, like_count: count });
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);

  const toggle = async () => {
    if (!user) return signIn();
    setBusy(true);
    setError(null);
    try {
      setState(await client.likeLook(id, !state.liked));
    } catch (e) {
      setError(e instanceof Error ? e.message : String(e));
    } finally {
      setBusy(false);
    }
  };

  return (
    <>
      {error && <ErrorNote>{error}</ErrorNote>}
      <button
        type="button"
        onClick={() => void toggle()}
        disabled={busy}
        aria-pressed={state.liked}
        title={user ? undefined : "Sign in to like this"}
        className={BUTTON}
      >
        <Heart aria-hidden className={`h-4 w-4 ${state.liked ? "fill-gold text-gold" : ""}`} />
        Like
        <span className="tabular-nums text-text-muted">{state.like_count}</span>
      </button>
    </>
  );
}

export function CopyLink({ path }: { path: string }) {
  const [copied, setCopied] = useState(false);
  const copy = async () => {
    try {
      await navigator.clipboard.writeText(window.location.origin + path);
      setCopied(true);
      setTimeout(() => setCopied(false), 1800);
    } catch {
      // Clipboard access denied; the address bar has the same link.
    }
  };
  return (
    <button type="button" onClick={() => void copy()} className={BUTTON}>
      {copied ? <Check aria-hidden className="h-4 w-4 text-accent-green" /> : <Link2 aria-hidden className="h-4 w-4" />}
      <span aria-live="polite">{copied ? "Copied" : "Copy link"}</span>
    </button>
  );
}

const REASONS: { value: LookReportReason; label: string }[] = [
  { value: "nsfw", label: "The picture is not suitable" },
  { value: "name", label: "The name or description is offensive" },
  { value: "stolen", label: "Copied from someone else" },
  { value: "broken", label: "It does not work in game" },
  { value: "spam", label: "Spam" },
  { value: "other", label: "Something else" },
];

export function LookReport({ id }: { id: string }) {
  const { client, user, signIn } = useHub();
  const router = useRouter();
  const [state, setState] = useState<"closed" | "open" | "busy" | "done">("closed");
  const [reason, setReason] = useState<LookReportReason>("nsfw");
  const [detail, setDetail] = useState("");
  const [error, setError] = useState<string | null>(null);

  if (state === "done") return <p className="text-sm text-text-muted">Reported. A moderator will look.</p>;
  if (state === "closed") {
    return (
      <button
        type="button"
        onClick={() => (user ? setState("open") : signIn())}
        title={user ? undefined : "Sign in to report"}
        className="inline-flex min-h-9 cursor-pointer items-center text-sm text-text-muted hover:text-team-red"
      >
        Report this look
      </button>
    );
  }

  const submit = async () => {
    setState("busy");
    setError(null);
    try {
      await client.reportLook(id, reason, detail.trim());
      setState("done");
      // Enough reports take the look down, and the page with it.
      router.refresh();
    } catch (e) {
      setError(e instanceof Error ? e.message : String(e));
      setState("open");
    }
  };

  return (
    <div className="max-w-md space-y-3 rounded-xl border border-border p-4">
      <h2 className="text-sm font-semibold text-foreground">What is wrong with this look?</h2>
      <Select value={reason} onChange={setReason} options={REASONS} ariaLabel="Reason" className="w-full" />
      <textarea
        value={detail}
        onChange={(e) => setDetail(e.target.value)}
        rows={3}
        maxLength={2000}
        aria-label="Details"
        placeholder="Anything that helps a moderator (optional)"
        className="w-full rounded-lg border border-border bg-background px-3 py-2 text-sm text-foreground placeholder:text-text-muted focus:border-gold/60"
      />
      {error && <ErrorNote>{error}</ErrorNote>}
      <div className="flex gap-2">
        <ActionButton tone="danger" size="sm" onClick={() => void submit()} disabled={state === "busy"}>
          Send report
        </ActionButton>
        <ActionButton tone="neutral" size="sm" onClick={() => setState("closed")}>
          Cancel
        </ActionButton>
      </div>
    </div>
  );
}
