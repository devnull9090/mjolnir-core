import type { Metadata } from "next";
import Link from "next/link";
import { ArrowRight, Clapperboard } from "lucide-react";
import { ButtonLink, PageHeader, PageShell } from "../components/ui";
import { films } from "./films";
import { ShotStudy } from "./ShotStudy";

const title = "Director | MJOLNIR Core";
const description = "Make a film in Halo Campaign Evolved. Compare the wide and portrait shots in Grass Detail and Overlook, try the cameras in Blood Gulch and edit a playable scene in Unreal.";
const image = {
  url: "/director/part-1-360-wide.webp",
  width: 1152,
  height: 648,
  alt: "The muzzle flash lights up Mac’s visor in Blood Gulch",
};

export const metadata: Metadata = {
  title,
  description,
  alternates: { canonical: "/director" },
  openGraph: { title, description, url: "/director", siteName: "MJOLNIR Core", type: "website", images: [image] },
  twitter: { card: "summary_large_image", title, description, images: [image] },
};

export default function DirectorPage() {
  return (
    <PageShell>
      <PageHeader
        eyebrow="MJOLNIR Core"
        title="Director"
        description="Film your own scene in Halo Campaign Evolved. Pick a shot from Grass Detail or Overlook, compare both cameras and try the move in Blood Gulch with FlyCam."
        actions={
          <ButtonLink href="/docs/guides/director-first-film">
            <Clapperboard aria-hidden className="size-4" />Make your first film
          </ButtonLink>
        }
      >
        <nav aria-label="Director" className="flex flex-wrap gap-x-6 gap-y-2 text-sm font-semibold text-silver">
          {films.map((film) => (
            <a key={film.id} href={`#${film.id}`} className="hover:text-gold">{film.navLabel}</a>
          ))}
          <Link href="/docs/guides/signal-workshop" className="hover:text-gold">Signal Workshop</Link>
        </nav>
      </PageHeader>

      <div className="space-y-12">
        {films.map((film, i) => <ShotStudy key={film.id} film={film} eager={i === 0} />)}
      </div>

      <section aria-labelledby="workshop" className="mt-12 grid gap-5 rounded-lg border border-border bg-surface p-6 md:grid-cols-[1fr_auto] md:items-center">
        <div>
          <h2 id="workshop" className="text-xl font-bold">Put your Spartan in a playable scene</h2>
          <p className="mt-2 max-w-2xl text-sm leading-6 text-silver">
            Signal Workshop includes two drone performances and a UE 5.5 project. Change the lens,
            rehearse the cut in Sequencer and try it in a private match. The films above used
            custom character, prop and vehicle animation beyond the Signal sample.
          </p>
        </div>
        <Link href="/docs/guides/signal-workshop" className="inline-flex min-h-11 items-center gap-2 text-sm font-semibold text-gold hover:underline">
          Open Signal Workshop <ArrowRight aria-hidden className="size-4" />
        </Link>
      </section>
    </PageShell>
  );
}
