import Link from "next/link";
import { ArrowRight, CheckCircle } from "lucide-react";

export const CU5_MULTIPLAYER_POST = "/blog/cu5-multiplayer-is-back";

// An empty public game list is an invitation to host, not a service outage.
export function MultiplayerSetupLink() {
  return (
    <Link
      href="/multiplayer#setup"
      className="inline-flex items-center gap-2.5 rounded-full border border-gold/40 bg-background/75 px-3.5 py-1.5 font-mono text-[11px] font-medium uppercase tracking-[0.14em] text-gold backdrop-blur-md transition-colors hover:border-gold/70 hover:text-white"
    >
      How to start a lobby
      <ArrowRight className="size-3.5" aria-hidden="true" />
    </Link>
  );
}

export function Cu5MultiplayerNotice({ className = "" }: { className?: string }) {
  return (
    <aside
      aria-label="CU5 multiplayer status"
      className={`flex items-start gap-3 rounded-2xl border border-accent-green/25 bg-accent-green/5 p-5 sm:p-6 ${className}`}
    >
      <CheckCircle className="mt-0.5 size-5 shrink-0 text-accent-green" aria-hidden="true" />
      <div>
        <h2 className="text-base font-bold text-foreground sm:text-lg">
          MJOLNIR lobbies work again on CU5
        </h2>
        <p className="mt-1 text-sm leading-6 text-slate-300">
          On Steam, open the MJOLNIR launcher. If you set mods aside, choose <strong>Restore Mods</strong>{" "}
          on Home first. Choose <strong>Updates → Update all</strong> and install the same map as your
          friends. Select <strong>Launch EXE directly</strong> in Settings, then launch and join from
          Multiplayer. For protected Firefight, set mods aside and start through the store.
        </p>
        <Link
          href={CU5_MULTIPLAYER_POST}
          className="mt-2 inline-flex items-center gap-1.5 text-sm font-semibold text-accent-green hover:underline"
        >
          Read the multiplayer update
          <ArrowRight className="size-3.5" aria-hidden="true" />
        </Link>
      </div>
    </aside>
  );
}
