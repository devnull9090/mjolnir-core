"use client";

import { useRef, useState } from "react";
import Link from "next/link";
import { ArrowUpRight, Download, ExternalLink, Film } from "lucide-react";

const downloads = "https://releases.mjolnircore.com/workshops/signal/1.1.0";

const installs = [
  { path: "/mods/mjolnir-signal", title: "MJOLNIRSignal", label: "Script mod", detail: "Binds your Spartan and runs the objective." },
  { path: "/mods/signal-scenes", title: "Signal Scenes", label: "Content mod", detail: "Adds both drone performances and cameras." },
];

const recordings = [
  {
    id: "studio-to-game",
    title: "Studio to game",
    description: "Watch Sequencer on the left and the live player on the right. The drone waits for the player to approach.",
    poster: "reel",
    duration: "0:22",
    height: 940,
    chapters: [[0, "Intro"], [6.77, "Gameplay"], [13.54, "Outro"], [18.51, "Restored"]],
  },
  {
    id: "armor-comparison",
    title: "Compare armor",
    description: "Two solo runs, aligned at the first cut. Timberwolf is on the left, Splintered Warden on the right. Audio follows Timberwolf.",
    poster: "comparison",
    duration: "0:24",
    height: 884,
    chapters: [[0, "Armor"], [3.64, "Intro"], [9.57, "Gameplay"], [16.42, "Outro"], [21.4, "Restored"]],
  },
] as const;

export function SignalWorkshop({ base }: { base: string }) {
  const [selected, select] = useState(0);
  const [chapter, highlight] = useState(0);
  const player = useRef<HTMLVideoElement>(null);
  const film = recordings[selected];
  const src = `${base}/${film.id}.mp4`;

  function jump(seconds: number) {
    const video = player.current;
    if (!video) return;
    video.currentTime = seconds;
    // A browser can require the user to resume via the native controls.
    void video.play().catch(() => {});
  }

  return (
    <section aria-label="Signal downloads and recordings" className="mb-8">
      <div className="mb-6 rounded-lg border border-border-bright bg-surface p-4 sm:p-5">
        <h2 className="text-lg font-bold">Play with your Spartan</h2>
        <p className="mt-1 text-sm leading-6 text-silver">
          Get both mods in the <Link className="font-semibold text-gold hover:underline" href="/download">MJOLNIR Launcher</Link>.
          No Unreal installation needed.
        </p>
        <div className="mt-4 grid gap-3 sm:grid-cols-2">
          {installs.map(({ path, title, label, detail }, index) => (
            <Link key={path} href={path}
              className="rounded-md border border-border-bright bg-surface-raised p-3 hover:border-gold focus-visible:outline-2 focus-visible:outline-gold">
              <span className="block font-mono text-xs uppercase tracking-wider text-silver">0{index + 1} / {label}</span>
              <span className="mt-1 flex items-center justify-between gap-2 font-bold text-gold">
                {title} <ArrowUpRight aria-hidden className="size-4 shrink-0" />
              </span>
              <span className="mt-1 block text-sm leading-5 text-silver">{detail}</span>
            </Link>
          ))}
        </div>
        <p className="mt-4 text-sm leading-6 text-silver">
          Enable FlyCam 1.4+ and Lobby. Host private Slayer alone on Blood Gulch.
          On foot, press <strong className="text-gold">Ctrl+F10</strong> or <strong className="text-gold">Shift+F10</strong>.
          Walk up to the drone to finish.
        </p>
      </div>
      <h2 className="mb-3 text-lg font-bold">Edit the shots</h2>
      <div className="flex flex-col gap-3 text-sm font-bold sm:flex-row sm:flex-wrap">
        <a href={`${downloads}/SignalStudio-UE55.zip`}
          className="inline-flex min-h-11 items-center justify-center gap-2 rounded-md bg-gold px-4 py-3 text-background hover:bg-yellow-300">
          <Download aria-hidden className="size-4 shrink-0" />
          UE 5.5 project <span className="text-xs font-medium">4.8 MiB</span>
        </a>
        <a href={`${downloads}/Signal-Workshop-UE55.zip`}
          className="inline-flex min-h-11 items-center justify-center gap-2 rounded-md border border-border-bright bg-surface-raised px-4 py-3 hover:border-gold">
          <Download aria-hidden className="size-4 shrink-0" />
          Offline workshop <span className="text-xs font-medium text-silver">63 MiB</span>
        </a>
      </div>
      <p className="mt-3 text-sm leading-6 text-silver">
        The offline workshop includes the project, videos and export commands.
        For a local build, get the{" "}
        <a href="https://github.com/devnull9090/mjolnir-core/tree/main/examples/director"
          className="font-semibold text-gold hover:underline">Studio tools</a>.
      </p>

      <nav aria-label="Workshop steps" className="mt-3 flex flex-wrap gap-x-5 gap-y-1 text-sm font-semibold text-gold">
        <a href="#play-it-first" className="py-2 hover:underline">Play instructions</a>
        <a href="#make-one-camera-edit" className="py-2 hover:underline">Camera edit</a>
        <a href="#export-a-shot-and-play-it" className="py-2 hover:underline">Export and install</a>
        <a href="#troubleshooting" className="py-2 hover:underline">Troubleshooting</a>
      </nav>
      <div className="mt-4 overflow-hidden rounded-lg border border-border-bright bg-surface">
        <div role="group" aria-label="Recording" className="grid grid-cols-2">
          {recordings.map((item, index) => (
            <button key={item.id} type="button" aria-pressed={index === selected}
              onClick={() => {
                if (index === selected) return;
                player.current?.pause();
                select(index);
                highlight(0);
              }}
              className="flex cursor-pointer flex-wrap items-center justify-center gap-x-2 gap-y-1 border-b-2 border-transparent px-2 py-3 text-sm font-semibold text-silver hover:bg-surface-hover focus-visible:-outline-offset-4 aria-pressed:border-gold aria-pressed:bg-surface-card aria-pressed:text-gold">
              <Film aria-hidden className="hidden size-4 sm:block" />
              {item.title} <span className="font-mono text-xs">{item.duration}</span>
            </button>
          ))}
        </div>
        <video key={film.id} ref={player} aria-label={film.title}
          controls playsInline preload="none" width={1920} height={film.height}
          src={src} poster={`${base}/${film.poster}.jpg`}
          className="block h-auto w-full bg-black"
          onTimeUpdate={(e) => {
            const seconds = e.currentTarget.currentTime;
            highlight(Math.max(0, film.chapters.filter(([at]) => at <= seconds).length - 1));
          }}>
          <track kind="captions" srcLang="en" label="English" src={`/signal/${film.id}.vtt`} />
        </video>
        <div role="group" aria-label="Jump to a chapter"
          className="flex flex-wrap border-y border-border-bright">
          {film.chapters.map(([at, label], i) => (
            <button key={label} type="button" onClick={() => jump(at)}
              aria-current={chapter === i ? "step" : undefined}
              className="min-w-24 flex-1 cursor-pointer px-2 py-2 text-xs font-semibold text-silver hover:bg-surface-hover focus-visible:-outline-offset-4 aria-[current=step]:bg-surface-card aria-[current=step]:text-gold">
              <span className="block font-mono font-normal">0:{String(Math.floor(at)).padStart(2, "0")}</span>
              {label}
            </button>
          ))}
        </div>
        <div className="flex flex-wrap items-center justify-between gap-3 px-4 py-3 text-sm leading-6">
          <p aria-live="polite" className="min-w-0 flex-[1_1_22rem] text-silver">{film.description}</p>
          <a className="inline-flex items-center gap-1 font-semibold text-gold hover:underline"
            href={src} target="_blank" rel="noreferrer">
            Open MP4 <ExternalLink aria-hidden className="size-3.5" />
          </a>
        </div>
      </div>
    </section>
  );
}
