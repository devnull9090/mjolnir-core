import { save } from "@tauri-apps/plugin-dialog";
import { useEffect, useState } from "react";
import { api, type MeshHeader } from "../lib/api";
import { useEditor } from "../stores/editor-store";
import { RustViewport } from "./RustViewport";

/**
 * The Unreal mesh viewer: a cooked StaticMesh/SkeletalMesh rendered by
 * the pure-Rust `blam-viewport` (`wgpu`) backend with decoded UE textures.
 */
export function MeshViewer() {
  const index = useEditor((s) => s.selectedMesh);
  const exportMesh = useEditor((s) => s.exportMesh);
  const meshName = useEditor((s) => {
    const tab = s.tabs.find((t) => t.id === s.activeTab);
    return tab?.label ?? "mesh";
  });

  const [header, setHeader] = useState<MeshHeader | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [loading, setLoading] = useState(false);
  const [wireframe, setWireframe] = useState(false);
  const [textured, setTextured] = useState(true);
  const [nanite, setNanite] = useState(true);
  const [shadows, setShadows] = useState(true);
  const [bloom, setBloom] = useState(true);
  const [wrote, setWrote] = useState<string | null>(null);
  const [renderNonce, setRenderNonce] = useState(0);

  const viewportId = "mesh-viewer";

  useEffect(() => {
    if (index === null) return;
    let stale = false;
    setLoading(true);
    setError(null);
    setHeader(null);
    setWrote(null);

    Promise.all([
      api.viewportOpenMesh(viewportId, index, nanite),
      api.readMesh(index).then((buffer) => {
        const view = new DataView(buffer);
        if (view.getUint32(0, true) !== 0x48534d55) {
          throw new Error("not a mesh payload");
        }
        const jsonLen = view.getUint32(4, true);
        return JSON.parse(new TextDecoder().decode(new Uint8Array(buffer, 8, jsonLen))) as MeshHeader;
      }),
    ])
      .then(([, hdr]) => {
        if (stale) return;
        setHeader(hdr);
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
    if (!header) return;
    void api
      .viewportSetOptions(viewportId, {
        render_mode: wireframe ? "wireframe" : "visuals",
        textured,
        atmosphere: {
          shadows_enabled: shadows,
          bloom_enabled: bloom,
        },
      })
      .then(() => setRenderNonce((n) => n + 1));
  }, [wireframe, textured, shadows, bloom, header]);

  async function onExportGlb() {
    const dest = await save({
      defaultPath: `${meshName.replace(/\.[^.]*$/, "")}.glb`,
      filters: [{ name: "glTF binary", extensions: ["glb"] }],
    });
    if (!dest) return;
    setWrote(null);
    const written = await exportMesh(dest);
    if (written !== null) setWrote(`wrote ${written.toLocaleString()} bytes`);
  }

  async function onScreenshot() {
    const dest = await save({
      defaultPath: `${meshName.replace(/\.[^.]*$/, "")}.png`,
      filters: [{ name: "PNG image", extensions: ["png"] }],
    });
    if (!dest) return;
    await api.viewportScreenshot(viewportId, dest, 1920, 1080);
    setWrote(`saved ${dest.split(/[\\/]/).pop()}`);
  }

  if (error) {
    return (
      <div className="flex min-h-0 flex-1 items-center justify-center px-8 text-center">
        <p className="max-w-lg text-sm text-accent-red">{error}</p>
      </div>
    );
  }
  if (loading || !header) {
    return (
      <div className="flex min-h-0 flex-1 items-center justify-center text-sm text-text-dim">
        Uploading cooked mesh to GPU…
      </div>
    );
  }

  return (
    <div className="flex min-h-0 flex-1 flex-col">
      <div className="flex flex-wrap items-center gap-2 border-b border-border-subtle px-4 py-2">
        <button
          type="button"
          onClick={() => setTextured(!textured)}
          aria-pressed={textured}
          className={`border px-1.5 py-0.5 font-mono text-[10px] ${
            textured
              ? "border-mjolnir-gold/60 bg-mjolnir-gold/10 text-mjolnir-gold"
              : "border-border-subtle text-text-dim hover:bg-surface-hover"
          }`}
        >
          textured
        </button>
        <button
          type="button"
          onClick={() => setWireframe(!wireframe)}
          aria-pressed={wireframe}
          className={`border px-1.5 py-0.5 font-mono text-[10px] ${
            wireframe
              ? "border-mjolnir-gold/60 bg-mjolnir-gold/10 text-mjolnir-gold"
              : "border-border-subtle text-text-dim hover:bg-surface-hover"
          }`}
        >
          wireframe
        </button>
        <button
          type="button"
          onClick={() => setNanite(!nanite)}
          aria-pressed={nanite}
          className={`border px-1.5 py-0.5 font-mono text-[10px] ${
            nanite
              ? "border-mjolnir-gold/60 bg-mjolnir-gold/10 text-mjolnir-gold"
              : "border-border-subtle text-text-dim hover:bg-surface-hover"
          }`}
        >
          nanite LOD0
        </button>
        <button
          type="button"
          onClick={() => setShadows(!shadows)}
          aria-pressed={shadows}
          className={`border px-1.5 py-0.5 font-mono text-[10px] ${
            shadows
              ? "border-mjolnir-gold/60 bg-mjolnir-gold/10 text-mjolnir-gold"
              : "border-border-subtle text-text-dim hover:bg-surface-hover"
          }`}
        >
          shadows
        </button>
        <button
          type="button"
          onClick={() => setBloom(!bloom)}
          aria-pressed={bloom}
          className={`border px-1.5 py-0.5 font-mono text-[10px] ${
            bloom
              ? "border-mjolnir-gold/60 bg-mjolnir-gold/10 text-mjolnir-gold"
              : "border-border-subtle text-text-dim hover:bg-surface-hover"
          }`}
        >
          bloom
        </button>
        <button
          type="button"
          onClick={() => void api.viewportCameraInput(viewportId, { op: "frame_scene" }).then(() => setRenderNonce((n) => n + 1))}
          className="border border-border-subtle px-1.5 py-0.5 font-mono text-[10px] text-text-dim hover:bg-surface-hover hover:text-text-secondary"
        >
          frame
        </button>
        <button
          type="button"
          onClick={() => void onExportGlb()}
          title="Write this mesh as glTF binary"
          className="border border-border-subtle px-1.5 py-0.5 font-mono text-[10px] text-text-dim hover:bg-surface-hover hover:text-mjolnir-gold"
        >
          export .glb…
        </button>
        <button
          type="button"
          onClick={() => void onScreenshot()}
          className="border border-border-subtle px-1.5 py-0.5 font-mono text-[10px] text-text-dim hover:bg-surface-hover hover:text-mjolnir-gold"
        >
          screenshot…
        </button>
        {wrote && <span className="font-mono text-[10px] text-accent-green">{wrote}</span>}
        <span className="ml-auto font-mono text-[10px] text-text-dim">
          {header.verts.toLocaleString()} verts · {header.tris.toLocaleString()} tris ·{" "}
          {header.nanite ? "Nanite, full detail" : `LOD ${header.lod}${header.lod > 0 ? " (Nanite fallback)" : ""}`}
        </span>
      </div>
      <div className="relative min-h-0 flex-1">
        <RustViewport viewportId={viewportId} renderNonce={renderNonce} />
      </div>
      <div className="border-t border-border-subtle px-4 py-1.5 font-mono text-[10px] text-text-dim">
        {header.materials.length === 0 && "no materials"}
        {header.materials.map((m, i) => (
          <span key={i} className="mr-3">
            {m.slot || `slot ${i}`} →{" "}
            {m.texture_path
              ? m.texture_path.split("/").pop()
              : m.material_path
                ? `${m.material_path.split("/").pop()} (no base colour found)`
                : "unresolved"}
          </span>
        ))}
      </div>
    </div>
  );
}
