import Link from "next/link";
import { Logo } from "./Logo";
import { Download } from "lucide-react";
import { MobileNav } from "./MobileNav";
import { AuthButton } from "./AuthButton";
import { DiscordIcon, GitHubIcon } from "./icons";
import { NavLinks } from "./NavLinks";
import { NavbarShell } from "./NavbarShell";

/* ── Status Banner ───────────────────────────────────────────────────── */

export function AlphaBanner() {
  return (
    <div
      role="status"
      className="bg-gradient-to-r from-accent-red/22 via-accent-red/12 to-accent-red/22 border-b border-accent-red/35"
    >
      <Link
        href="/blog/cu5-firefight-under-the-hood"
        className="group max-w-6xl mx-auto px-3 sm:px-6 py-2 flex flex-wrap items-center justify-center gap-x-2 gap-y-0.5 text-xs sm:text-sm text-center"
      >
        <span className="relative flex size-2 shrink-0 items-center justify-center" aria-hidden="true">
          <span className="mj-live-ring absolute inline-flex size-full rounded-full bg-accent-red/80" />
          <span className="relative inline-flex size-1.5 rounded-full bg-accent-red" />
        </span>
        <span className="font-mono text-[11px] uppercase tracking-[0.14em] text-[#ff9b96] font-semibold">
          Multiplayer Blocked
        </span>
        <span className="text-text-muted hidden sm:inline">—</span>
        <span className="text-slate-200">
          CU5 Easy Anti-Cheat blocks modded online play while we await a response from Halo Studios
          <span className="hidden md:inline"> (solo &amp; Forge work via -noeac)</span>.
        </span>
        <span className="text-[#ff9b96] group-hover:text-white group-hover:underline font-semibold whitespace-nowrap">
          Read update →
        </span>
      </Link>
    </div>
  );
}

/* ── Navbar ───────────────────────────────────────────────────────────── */

export function Navbar() {
  return (
    <NavbarShell>
      <AlphaBanner />
      <div className="max-w-6xl mx-auto px-4 sm:px-6 h-14 sm:h-16 flex items-center justify-between gap-4">
        {/* Brand */}
        <Link href="/" aria-label="MJOLNIR Core home" className="group flex items-center gap-2.5 shrink-0">
          <Logo className="w-8 h-8 transition-transform duration-200 group-hover:scale-105 motion-reduce:transition-none" />
          <span className="text-lg font-bold tracking-wide text-gold">MJOLNIR</span>
          <span className="text-xs text-text-muted font-medium">CORE</span>
        </Link>

        {/* Primary desktop navigation (5 clean slots) */}
        <div className="hidden lg:flex items-center">
          <NavLinks />
        </div>

        {/* Actions: socials, primary Download CTA, and Account chip/menu */}
        <div className="hidden lg:flex items-center gap-2.5 shrink-0">
          <div className="flex items-center gap-0.5">
            <Link
              href="https://discord.gg/9gxYZsByW9"
              target="_blank"
              title="Discord"
              aria-label="Discord"
              className="rounded-lg p-2 text-text-muted transition-colors hover:bg-surface-raised/70 hover:text-foreground"
            >
              <DiscordIcon className="w-[18px] h-[18px]" />
            </Link>
            <Link
              href="https://github.com/devnull9090/mjolnir-core"
              target="_blank"
              title="GitHub"
              aria-label="GitHub"
              className="rounded-lg p-2 text-text-muted transition-colors hover:bg-surface-raised/70 hover:text-foreground"
            >
              <GitHubIcon className="w-[18px] h-[18px]" />
            </Link>
          </div>

          <span aria-hidden="true" className="h-5 w-px bg-border" />

          <Link
            href="/download"
            className="mj-sheen px-3.5 py-2 text-sm font-semibold rounded-lg bg-gradient-to-r from-gold to-[#c49635] text-background hover:brightness-110 active:scale-[0.98] transition-all shadow-md shadow-gold/15 flex items-center gap-2 whitespace-nowrap"
          >
            <Download className="w-4 h-4" />
            Download
          </Link>

          <AuthButton />
        </div>

        {/* Mobile hamburger */}
        <MobileNav />
      </div>
    </NavbarShell>
  );
}
