import { save } from "@tauri-apps/plugin-dialog";
import { useEffect, useMemo, useState } from "react";
import {
  api,
  type ModelAnimationsView,
  type ModelGeometry,
  type RenderMeshRef,
  type ViewportRenderMode,
} from "../lib/api";
import { useEditor } from "../stores/editor-store";
import { RustViewport } from "./RustViewport";

/**
 * The Model view backed by `blam-viewport` + `blam-jmad` animation playback.
 * Combines textured Unreal meshes, simulation collision shells, bone hierarchy,
 * and interactive keyframe scrubbing.
 */
export function ModelViewer() {
  const index = useEditor((s) => s.selectedTag);
  const [geometry, setGeometry] = useState<ModelGeometry | null>(null);
  const [renderRefs, setRenderRefs] = useState<RenderMeshRef[]>([]);
  const [anims, setAnims] = useState<ModelAnimationsView | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [loading, setLoading] = useState(false);

  const [renderMode, setRenderMode] = useState<ViewportRenderMode>("hybrid");
  const [showRender, setShowRender] = useState(true);
  const [showCollision, setShowCollision] = useState(true);
  const [showSkeleton, setShowSkeleton] = useState(true);
  const [showMarkers, setShowMarkers] = useState(false);
  const [showInvisible, setShowInvisible] = useState(false);
  const [nanite, setNanite] = useState(false);
  const [shadows, setShadows] = useState(true);
  const [bloom, setBloom] = useState(true);

  const [clipIdx, setClipIdx] = useState<number>(-1);
  const [frame, setFrame] = useState(0);
  const [totalFrames, setTotalFrames] = useState(1);
  const [playing, setPlaying] = useState(false);
  const [looping, setLooping] = useState(true);
  const [animError, setAnimError] = useState<string | null>(null);
  const [renderNonce, setRenderNonce] = useState(0);

  const viewportId = "model-viewer";

  useEffect(() => {
    if (index === null) return;
    let stale = false;
    setLoading(true);
    setError(null);
    setGeometry(null);
    setRenderRefs([]);
    setAnims(null);
    setClipIdx(-1);
    setFrame(0);
    setPlaying(false);
    setAnimError(null);

    void api
      .objectRenderModel(index)
      .then((refs) => {
        if (!stale) setRenderRefs(refs);
      })
      .catch(() => {});

    void api
      .modelAnimations(index)
      .then((a) => {
        if (!stale) setAnims(a);
      })
      .catch(() => {});

    Promise.all([api.readModelGeometry(index), api.viewportOpenModel(viewportId, index, nanite)])
      .then(([g]) => {
        if (stale) return;
        setGeometry(g);
        const hasRender = g.nodes.length > 0;
        if (hasRender) setShowCollision(g.meshes.length > 0);
        setRenderNonce((n) => n + 1);
      })
      .catch((e) => {
        if (!stale) setError(String(e));
      })
      .finally(() => {
        if (!stale) setLoading(false);
      });

    return () => {
      stale = true;
    };
  }, [index, nanite]);

  useEffect(() => {
    if (!geometry) return;
    void api
      .viewportSetOptions(viewportId, {
        render_mode: renderMode,
        textured: true,
        layers: {
          unreal_visuals: showRender,
          collision_bsp: showCollision,
          invisible_surfaces: showInvisible,
          placements: false,
          spawn_points: false,
          player_starts: false,
          trigger_volumes: false,
          navmesh: false,
          live_entities: false,
          skeleton: showSkeleton,
          markers: showMarkers,
          hidden_categories: [],
        },
        atmosphere: {
          shadows_enabled: shadows,
          bloom_enabled: bloom,
        },
      })
      .then(() => setRenderNonce((n) => n + 1));
  }, [renderMode, showRender, showCollision, showSkeleton, showMarkers, showInvisible, shadows, bloom, geometry]);

  // Playback loop at ~30 fps when an animation clip is active.
  useEffect(() => {
    if (!playing || totalFrames <= 1 || clipIdx < 0) return;
    const id = window.setInterval(() => {
      setFrame((prev) => {
        const next = prev + 1;
        if (next >= totalFrames) {
          if (!looping) {
            setPlaying(false);
            return prev;
          }
          return 0;
        }
        return next;
      });
    }, 33);
    return () => window.clearInterval(id);
  }, [playing, totalFrames, looping, clipIdx]);

  useEffect(() => {
    if (clipIdx < 0) return;
    void api
      .viewportSetAnimationFrame(viewportId, frame)
      .then(() => setRenderNonce((n) => n + 1))
      .catch(() => {});
  }, [frame, clipIdx]);

  async function selectClip(nextClip: number) {
    setPlaying(false);
    setAnimError(null);
    if (nextClip < 0 || !anims) {
      setClipIdx(-1);
      setFrame(0);
      setTotalFrames(1);
      if (index !== null) {
        await api.viewportOpenModel(viewportId, index, nanite);
        setRenderNonce((n) => n + 1);
      }
      return;
    }
    try {
      const info = await api.viewportLoadAnimation(viewportId, anims.jmad_index, nextClip);
      setClipIdx(nextClip);
      setTotalFrames(Math.max(1, info.frames));
      setFrame(0);
      setRenderNonce((n) => n + 1);
    } catch (e) {
      setAnimError(String(e));
    }
  }

  async function onScreenshot() {
    const dest = await save({
      defaultPath: "model-pose.png",
      filters: [{ name: "PNG image", extensions: ["png"] }],
    });
    if (!dest) return;
    await api.viewportScreenshot(viewportId, dest, 1920, 1080);
  }

  const stats = useMemo(() => {
    let verts = 0;
    let tris = 0;
    for (const m of geometry?.meshes ?? []) {
      verts += m.positions.length / 3;
      tris += m.indices.length / 3;
    }
    return { verts, tris };
  }, [geometry]);

  if (loading) {
    return (
      <div className="flex min-h-0 flex-1 items-center justify-center text-sm text-text-dim">
        Loading model &amp; animations…
      </div>
    );
  }
  if (error) {
    return (
      <div className="flex min-h-0 flex-1 items-center justify-center px-8 text-center">
        <p className="max-w-lg text-sm text-accent-red">{error}</p>
      </div>
    );
  }
  if (!geometry) return <div className="min-h-0 flex-1" />;

  const playableClips = anims?.clips.filter((c) => c.kind !== 2) ?? [];

  return (
    <div className="flex min-h-0 flex-1 flex-col">
      <div className="flex flex-wrap items-center gap-2 border-b border-border-subtle px-4 py-2">
        {(["hybrid", "visuals", "collision", "wireframe"] as const).map((m) => (
          <button
            key={m}
            type="button"
            onClick={() => setRenderMode(m)}
            aria-pressed={renderMode === m}
            className={`border px-1.5 py-0.5 font-mono text-[10px] ${
              renderMode === m
                ? "border-mjolnir-gold/60 bg-mjolnir-gold/10 text-mjolnir-gold"
                : "border-border-subtle text-text-dim hover:bg-surface-hover"
            }`}
          >
            {m}
          </button>
        ))}
        <span className="mx-1 h-4 w-px bg-border-subtle" />
        {renderRefs.length > 0 && (
          <Toggle on={showRender} onClick={() => setShowRender(!showRender)} label={`render · ${renderRefs.length}`} />
        )}
        <Toggle
          on={showCollision}
          onClick={() => setShowCollision(!showCollision)}
          label="collision"
          disabled={geometry.meshes.length === 0}
        />
        <Toggle
          on={showSkeleton}
          onClick={() => setShowSkeleton(!showSkeleton)}
          label={`skeleton · ${geometry.nodes.length}`}
          disabled={geometry.nodes.length === 0}
        />
        <Toggle
          on={showMarkers}
          onClick={() => setShowMarkers(!showMarkers)}
          label={`markers · ${geometry.marker_groups.reduce((n, g) => n + g.markers.length, 0)}`}
          disabled={geometry.marker_groups.length === 0}
        />
        <Toggle
          on={showInvisible}
          onClick={() => setShowInvisible(!showInvisible)}
          label="invisible surfaces"
        />
        <Toggle on={nanite} onClick={() => setNanite(!nanite)} label="nanite LOD0" />
        <Toggle on={shadows} onClick={() => setShadows(!shadows)} label="shadows" />
        <Toggle on={bloom} onClick={() => setBloom(!bloom)} label="bloom" />
        {geometry.nodes.length > 0 && renderRefs.length > 0 && !nanite && (
          <span className="border border-accent-green/40 bg-accent-green/10 px-1.5 py-0.5 font-mono text-[9px] text-accent-green">
            GPU skinned
          </span>
        )}
        <button
          type="button"
          onClick={() => void api.viewportCameraInput(viewportId, { op: "frame_scene" }).then(() => setRenderNonce((n) => n + 1))}
          className="border border-border-subtle px-1.5 py-0.5 font-mono text-[10px] text-text-dim hover:bg-surface-hover"
        >
          frame
        </button>
        <button
          type="button"
          onClick={() => void onScreenshot()}
          className="border border-border-subtle px-1.5 py-0.5 font-mono text-[10px] text-text-dim hover:bg-surface-hover hover:text-mjolnir-gold"
        >
          screenshot…
        </button>
        <span className="ml-auto font-mono text-[10px] text-text-dim">
          {stats.verts.toLocaleString()} verts · {stats.tris.toLocaleString()} tris
        </span>
      </div>

      {anims && playableClips.length > 0 && (
        <div className="flex flex-wrap items-center gap-2 border-b border-border-subtle bg-surface-secondary/50 px-4 py-1.5 font-mono text-[10px]">
          <span className="uppercase tracking-wider text-text-dim">anim:</span>
          <select
            value={clipIdx}
            onChange={(e) => void selectClip(Number(e.target.value))}
            className="max-w-72 border border-border-subtle bg-surface-card px-2 py-0.5 text-text-primary outline-none focus:border-mjolnir-gold"
          >
            <option value={-1}>— rest pose —</option>
            {playableClips.map((c) => (
              <option key={c.index} value={c.index}>
                {c.name} ({c.frames}f{c.kind === 3 ? ", repl" : ""})
              </option>
            ))}
          </select>
          {clipIdx >= 0 && (
            <>
              <button
                type="button"
                onClick={() => setPlaying(!playing)}
                className="border border-mjolnir-gold/60 bg-mjolnir-gold/10 px-2 py-0.5 text-mjolnir-gold hover:bg-mjolnir-gold/20"
              >
                {playing ? "pause" : "play"}
              </button>
              <Toggle on={looping} onClick={() => setLooping(!looping)} label="loop" />
              <input
                type="range"
                min={0}
                max={Math.max(0, totalFrames - 1)}
                value={frame}
                onChange={(e) => {
                  setPlaying(false);
                  setFrame(Number(e.target.value));
                }}
                className="w-48 accent-mjolnir-gold"
              />
              <span className="text-text-secondary">
                {frame + 1}/{totalFrames}
              </span>
            </>
          )}
          {animError && <span className="text-accent-red">{animError}</span>}
        </div>
      )}

      <div className="relative min-h-0 flex-1">
        <RustViewport viewportId={viewportId} renderNonce={renderNonce} />
      </div>
    </div>
  );
}

function Toggle({
  on,
  onClick,
  label,
  title,
  disabled = false,
}: {
  on: boolean;
  onClick: () => void;
  label: string;
  title?: string;
  disabled?: boolean;
}) {
  return (
    <button
      type="button"
      onClick={onClick}
      disabled={disabled}
      title={title}
      aria-pressed={on}
      className={`border px-1.5 py-0.5 font-mono text-[10px] disabled:opacity-35 ${
        on
          ? "border-mjolnir-gold/60 bg-mjolnir-gold/10 text-mjolnir-gold"
          : "border-border-subtle text-text-dim hover:bg-surface-hover"
      }`}
    >
      {label}
    </button>
  );
}
