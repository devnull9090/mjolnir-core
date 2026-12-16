import Link from "next/link";
import { AlertTriangle, ArrowRight } from "lucide-react";
import { DiscordIcon } from "./icons";
import { DISCORD_URL } from "@/lib/marketing";

const CU5_BLOG_PATH = "/blog/cu5-firefight-under-the-hood";

/**
 * Contextual notice placed on multiplayer-facing pages (/multiplayer, /games,
 * /download) explaining why online modded multiplayer is paused on CU5 and
 * what still works today.
 */
export function Cu5MultiplayerNotice({ className = "" }: { className?: string }) {
  return (
    <aside
      aria-label="CU5 multiplayer status"
      className={`rounded-2xl border border-accent-red/35 bg-gradient-to-br from-accent-red/12 via-surface-card/90 to-surface p-5 sm:p-6 ${className}`}
    >
      <div className="flex items-start gap-3.5">
        <span
          aria-hidden="true"
          className="mt-0.5 flex size-10 shrink-0 items-center justify-center rounded-xl border border-accent-red/35 bg-accent-red/15 text-[#ff8b85]"
        >
          <AlertTriangle className="size-5" />
        </span>
        <div className="min-w-0 flex-1">
          <div className="flex flex-wrap items-center gap-2">
            <span className="rounded border border-accent-red/35 bg-accent-red/15 px-2 py-0.5 font-mono text-[10px] font-semibold uppercase tracking-[0.16em] text-[#ff9b96]">
              CU5 Status · Online Multiplayer Blocked
            </span>
          </div>
          <h2 className="mt-2.5 text-base font-bold text-foreground sm:text-lg">
            Modded online multiplayer is currently blocked by CU5&apos;s Easy Anti-Cheat.
          </h2>
          <p className="mt-2 text-sm leading-6 text-slate-300">
            Halo: Campaign Evolved&apos;s December 15 Firefight Update (CU5) added Easy Anti-Cheat and
            now kicks <code className="rounded bg-background/70 px-1.5 py-0.5 font-mono text-xs text-foreground">-noeac</code>{" "}
            clients out of online sessions (including PlayFab and dedicated servers).{" "}
            <strong className="font-semibold text-foreground">
              MJOLNIR Core will never bypass or tamper with Easy Anti-Cheat.
            </strong>{" "}
            Solo custom maps, Slayer, Forge, and Theater still work on CU5 via{" "}
            <strong className="font-semibold text-foreground">Launcher v0.29.0</strong> (with
            automatic EAC set-aside protection for vanilla Firefight), while online multiplayer is
            on hold until we receive a response from Halo Studios on an MCC-style &ldquo;Anti-Cheat
            Disabled&rdquo; custom-game option.
          </p>
          <div className="mt-4 flex flex-wrap items-center gap-4 text-sm font-semibold">
            <Link
              href={CU5_BLOG_PATH}
              className="inline-flex items-center gap-1.5 text-[#ff9b96] transition-colors hover:text-white hover:underline"
            >
              Read our CU5 &amp; dedicated server findings <ArrowRight aria-hidden="true" className="size-4" />
            </Link>
            <Link
              href={DISCORD_URL}
              target="_blank"
              className="inline-flex items-center gap-1.5 text-text-muted transition-colors hover:text-gold"
            >
              <DiscordIcon className="size-4" /> Follow updates on Discord
            </Link>
          </div>
        </div>
      </div>
    </aside>
  );
}
