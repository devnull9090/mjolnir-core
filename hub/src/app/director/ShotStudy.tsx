"use client";

import Image from "next/image";
import Link from "next/link";
import { useState } from "react";
import { ArrowRight, Check, ChevronDown, Copy, Download, Music2, Play, Smartphone } from "lucide-react";
import { cameraCommands, moveSet, type Film, type Mark } from "./films";

function Command({ line }: { line: string }) {
  const [status, setStatus] = useState<"Copy" | "Copied" | "Select text">("Copy");

  async function copy() {
    try {
      await navigator.clipboard.writeText(line);
      setStatus("Copied");
    } catch {
      setStatus("Select text");
    }
  }

  return (
    <div className="flex items-center justify-between gap-2 border-t border-border py-1">
      <code className="min-w-0 select-all font-mono text-xs leading-6 break-words text-silver">{line}</code>
      <button
        type="button"
        aria-label={`Copy ${line}`}
        onClick={copy}
        onBlur={() => setStatus("Copy")}
        className="inline-flex min-h-11 shrink-0 cursor-pointer items-center gap-1 text-xs font-semibold text-gold hover:underline"
      >
        {status === "Copied" ? <Check aria-hidden className="size-4" /> : <Copy aria-hidden className="size-4" />}
        <span role="status">{status}</span>
      </button>
    </div>
  );
}

function CameraSettings({ film, mark }: { film: Film; mark: Mark }) {
  const [angle, setAngle] = useState<"wide" | "portrait">("wide");
  const [origin, setOrigin] = useState(() => film.stageOrigin?.map(String));
  const pose = film.stageOrigin && origin ? moveSet(mark[angle], film.stageOrigin, origin) : mark[angle];

  return (
    <details className="group/settings mt-5 border-y border-border">
      <summary className="flex min-h-12 cursor-pointer list-none items-center justify-between gap-2 py-2 text-sm font-semibold text-silver hover:text-gold [&::-webkit-details-marker]:hidden">
        Try frame {mark.frame} in FlyCam
        <ChevronDown aria-hidden className="size-4 group-open/settings:rotate-180" />
      </summary>
      <div className="grid gap-x-10 gap-y-3 pb-5 md:grid-cols-[2fr_3fr]">
        <div className="text-sm leading-6 text-text-muted">
          <p>
            <Link href="/docs/guides/director-first-film" className="text-gold hover:underline">Set up FlyCam</Link> on{" "}
            {film.map === "Snow Gulch" ? <Link href="/mods/ce-snow-gulch" className="text-gold hover:underline">{film.map}</Link> : film.map}.
            {" "}Match the viewport shape and enter one line at a time. These commands place just the camera.
            Press <strong className="text-silver">F8</strong> to exit.
          </p>
          {origin && (
            <fieldset className="mt-3 min-w-0">
              <legend className="font-semibold text-silver">Move the kitchen cameras</legend>
              <p>We built the galley above the map. To try these angles on your own set, enter the floor coordinates below the center of your counter in centimetres.</p>
              <div className="mt-2 grid grid-cols-3 gap-2">
                {origin.map((value, i) => (
                  <label key={i} className="font-mono text-xs text-silver">
                    {"XYZ"[i]}
                    <input
                      className="mt-1 min-h-10 w-full rounded-md border border-border-bright bg-surface px-2 text-base"
                      type="number"
                      step="any"
                      value={value}
                      onChange={(e) => setOrigin(origin.map((v, j) => i === j ? e.target.value : v))}
                    />
                  </label>
                ))}
              </div>
              <button type="button" className="min-h-11 cursor-pointer font-semibold text-gold hover:underline"
                onClick={() => setOrigin(film.stageOrigin?.map(String))}>
                Restore filming coordinates
              </button>
            </fieldset>
          )}
        </div>
        <div className="min-w-0">
          <div className="mb-2 flex gap-1" role="group" aria-label="Camera settings">
            {(["wide", "portrait"] as const).map((view) => (
              <button
                key={view}
                type="button"
                aria-pressed={view === angle}
                onClick={() => setAngle(view)}
                className="min-h-10 cursor-pointer rounded-md px-3 text-sm font-semibold text-text-muted hover:text-foreground aria-pressed:bg-surface-raised aria-pressed:text-gold"
              >
                {view === "wide" ? "16:9 wide" : "9:16 portrait"}
              </button>
            ))}
          </div>
          {pose ? cameraCommands(pose).map((line) => <Command key={line} line={line} />) : (
            <p role="status" className="text-sm text-silver">Enter a number for each of X, Y and Z to get the commands.</p>
          )}
        </div>
      </div>
    </details>
  );
}

const watchLink = "inline-flex min-h-11 items-center gap-2 text-sm font-semibold text-gold hover:underline";

export function ShotStudy({ film, eager }: { film: Film; eager: boolean }) {
  const [mark, selectMark] = useState(() => film.marks.find((m) => m.frame === film.openingFrame) ?? film.marks[0]);
  const { frame } = mark;
  const base = `/director/${film.id}`;
  const titleId = `title-${film.id}`;

  return (
    <section id={film.id} aria-labelledby={titleId} className="scroll-mt-28 border-t border-border pt-6">
      <div className="mb-4 flex flex-wrap items-end justify-between gap-x-5 gap-y-1">
        <div>
          <p className="mb-1 font-mono text-xs font-bold tracking-widest text-gold uppercase">
            {film.label}
          </p>
          <h2 id={titleId} className="text-2xl font-bold tracking-tight text-balance sm:text-3xl">{film.title}</h2>
          {film.inspiration && (
            <p className="mt-1 text-sm leading-6 text-silver">
              Inspired by the{" "}
              <a href={film.inspiration.clip} target="_blank" rel="noreferrer" className="text-gold hover:underline">original clip</a>
              {" "}shared by{" "}
              <a href={film.inspiration.profile} target="_blank" rel="noreferrer" className="text-gold hover:underline">{film.inspiration.creator}</a>
              {" "}on X.
            </p>
          )}
        </div>
        {film.youtube ? (
          <div className="flex flex-wrap gap-x-6">
            <a className={watchLink} href={film.youtube.wide} target="_blank" rel="noreferrer">
              <Play className="size-4" aria-hidden />Watch in 4K<span className="sr-only"> on YouTube, {film.title}</span>
            </a>
            <a className={watchLink} href={film.youtube.short} target="_blank" rel="noreferrer">
              <Smartphone className="size-4" aria-hidden />Watch Short<span className="sr-only"> on YouTube, {film.title}</span>
            </a>
            {film.tiktok && (
              <a className={watchLink} href={film.tiktok} target="_blank" rel="noreferrer">
                <Music2 className="size-4" aria-hidden />TikTok<span className="sr-only">, {film.title}</span>
              </a>
            )}
          </div>
        ) : (
          <p className="font-mono text-sm text-silver">{film.frames} frames · {(film.frames / 30).toFixed(2)} s</p>
        )}
      </div>

      <div className="grid items-center gap-5 lg:grid-cols-[minmax(0,2.3fr)_minmax(0,1fr)] lg:gap-8">
        <div className="min-w-0">
          {/* At equal height, two uncropped 16:9 and 9:16 images have a 256:81 width ratio. */}
          <div className="grid grid-cols-[256fr_81fr] gap-2">
            {(["wide", "portrait"] as const).map((view) => (
              <figure key={view}>
                <Image
                  unoptimized
                  src={`${base}-${frame}-${view}.webp`}
                  width={view === "wide" ? 1152 : 432}
                  height={view === "wide" ? 648 : 768}
                  loading={eager ? "eager" : "lazy"}
                  alt={`${mark.subject}, ${view} frame ${frame}`}
                  className="h-auto w-full rounded-md"
                />
                <figcaption className="mt-2 flex flex-col gap-x-2 font-mono text-xs text-text-muted sm:flex-row">
                  {view === "wide" ? "16:9" : "9:16"}
                  <span className="whitespace-nowrap text-silver" title="Horizontal field of view">
                    <span className="sr-only">Horizontal field of view </span>
                    {mark[view][6]}°<span className="hidden sm:inline"> FOV</span>
                  </span>
                </figcaption>
              </figure>
            ))}
          </div>
          <div className="mt-4 grid grid-cols-3 gap-2 sm:grid-cols-6" role="group" aria-label={`Choose a shot from ${film.title}`}>
            {film.marks.map((m) => (
              <button
                key={m.frame}
                type="button"
                aria-pressed={m.frame === frame}
                onClick={() => selectMark(m)}
                className="group/shot cursor-pointer overflow-hidden rounded-md border border-border-bright bg-surface text-xs font-semibold text-silver hover:border-gold/70 aria-pressed:border-gold aria-pressed:bg-gold aria-pressed:text-background"
              >
                <Image unoptimized src={`${base}-${m.frame}-wide.webp`} alt="" width={1152} height={648}
                  className="h-auto w-full opacity-70 group-hover/shot:opacity-100 group-aria-pressed/shot:opacity-100" />
                <span className="block py-1.5">{m.label}<span className="sr-only"> frame {m.frame}</span></span>
              </button>
            ))}
          </div>
        </div>

        <div>
          <div aria-live="polite" aria-atomic="true">
            <p className="font-mono text-xs font-semibold tracking-wider text-gold uppercase">
              Frame {frame} &nbsp; / &nbsp; {(frame / 30).toFixed(2)} s &nbsp; / &nbsp; 30 fps
            </p>
            <h3 className="mt-2 text-xl font-bold text-balance">{mark.title}</h3>
            <p className="mt-3 text-sm leading-6 text-silver">{mark.note}</p>
          </div>
          <div className="mt-5 flex flex-wrap gap-x-5 gap-y-1 lg:flex-col lg:items-start">
            <Link href={film.guide} className={watchLink}>
              Read the breakdown<span className="sr-only"> for {film.title}</span><ArrowRight aria-hidden className="size-4" />
            </Link>
            <a href={`/director/${film.sheet}`} download className="inline-flex min-h-11 items-center gap-2 text-sm font-semibold text-silver hover:text-gold">
              <Download aria-hidden className="size-4" />Shot list (CSV)<span className="sr-only"> for {film.title}</span>
            </a>
          </div>
        </div>
      </div>
      <CameraSettings film={film} mark={mark} />
    </section>
  );
}
