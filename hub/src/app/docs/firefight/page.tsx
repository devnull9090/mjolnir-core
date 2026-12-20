import type { Metadata } from "next";
import Link from "next/link";
import { ArrowUpRight, Crosshair } from "lucide-react";
import { FirefightExplorer } from "./FirefightExplorer";

export const metadata: Metadata = {
  title: "Firefight wave planner and CU5 data | MJOLNIR Docs",
  description: "Explore Firefight squad composition, AI tasks, wave progress, kill incidents, medals and HUD keys.",
  alternates: { canonical: "/docs/firefight" },
};

const links = [
  ["AI and wave selection", "/docs/notes/firefight-ai"],
  ["Kill feed and scoring", "/docs/notes/firefight-hud"],
  ["Personal AI feed", "/docs/guides/firefight-feed"],
  ["Check a level", "/docs/guides/firefight-encounters"],
  ["Evidence and downloads", "/docs/notes/cu5-firefight#reference-tables"],
];

export default function FirefightPage() {
  return (
    <main id="main" className="mx-auto max-w-4xl">
      <header className="mb-7">
        <div className="mb-3 flex items-center gap-2 font-mono text-xs uppercase tracking-widest text-gold">
          <Crosshair size={16} aria-hidden /> CU5 <span className="text-text-muted">/ Revision 1174353</span>
        </div>
        <h1 className="text-3xl font-black sm:text-4xl">Firefight planner</h1>
        <p className="mt-3 max-w-2xl text-sm leading-relaxed text-silver sm:text-base">
          Trace a squad from its wave pool to the enemies it can request, check when reinforcements
          are due, or look up the HUD events behind a kill.
        </p>
        <div className="mt-4 flex flex-wrap gap-x-5 gap-y-2">
          {links.map(([title, href]) => (
            <Link key={href} href={href} className="inline-flex items-center gap-1 text-sm text-gold hover:underline">
              {title}<ArrowUpRight size={14} aria-hidden />
            </Link>
          ))}
        </div>
      </header>
      <FirefightExplorer />
      <p className="mt-7 border-t border-border pt-5 text-sm leading-relaxed text-text-muted">
        Derived from stock Windows data. The planner estimates authored requests. Map scripts, placement
        sites and the simulation can change the result. No game session or account is required.
      </p>
    </main>
  );
}
