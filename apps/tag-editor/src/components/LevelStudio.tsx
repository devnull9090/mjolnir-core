import { open as openDialog, save } from "@tauri-apps/plugin-dialog";
import { useEffect, useState } from "react";
import {
  api,
  type LevelJsonSummary,
  type RadiosityPreviewReport,
  type RadiosityResultView,
} from "../lib/api";
import { RustViewport } from "./RustViewport";
import { CacheMapBrowser } from "./CacheMapBrowser";

type SubTab = "level_json" | "radiosity" | "cache_map";

/**
 * Multi-tool Sapien / Forge workbench hosting:
 * - `.level.json` 3D Custom Level Studio rendered with `blam-viewport`
 * - `blam-radiosity` GPU/CPU lightmap solver & page preview
 * - `blam-cache` classic Halo `.map` container & tag-table inspector
 */
export function LevelStudio({ initialSubTab = "level_json" }: { initialSubTab?: SubTab }) {
  const [sub, setSub] = useState<SubTab>(initialSubTab);

  // `.level.json` Studio state
  const [levelPath, setLevelPath] = useState<string | null>(null);
  const [levelSummary, setLevelSummary] = useState<LevelJsonSummary | null>(null);
  const [rawJson, setRawJson] = useState("");
  const [levelErr, setLevelErr] = useState<string | null>(null);
  const [renderNonce, setRenderNonce] = useState(0);

  // `blam-radiosity` state
  const [gpuName, setGpuName] = useState<string>("checking…");
  const [stagingDir, setStagingDir] = useState("");
  const [sceneFile, setSceneFile] = useState("");
  const [scale, setScale] = useState(1);
  const [useGpu, setUseGpu] = useState(true);
  const [radBusy, setRadBusy] = useState(false);
  const [radRes, setRadRes] = useState<RadiosityResultView | null>(null);
  const [radErr, setRadErr] = useState<string | null>(null);
  const [radChannel, setRadChannel] = useState<"total" | "sun" | "ambient" | "potential">("total");
  const [rad3dRep, setRad3dRep] = useState<RadiosityPreviewReport | null>(null);
  const [rad3dNonce, setRad3dNonce] = useState(0);

  useEffect(() => {
    void api.radiosityCheckGpu().then(setGpuName).catch(() => setGpuName("CPU fallback"));
  }, []);

  async function onOpenLevelJson() {
    const picked = await openDialog({
      title: "Open .level.json custom level",
      filters: [{ name: "Level JSON", extensions: ["json"] }],
    });
    if (!picked || Array.isArray(picked)) return;
    setLevelErr(null);
    try {
      const s = await api.viewportOpenLevelJson("level-studio", picked);
      setLevelPath(picked);
      setLevelSummary(s);
      setRawJson(s.raw_json);
      setRenderNonce((n) => n + 1);
    } catch (e) {
      setLevelErr(String(e));
    }
  }

  async function onSaveLevelJson() {
    const dest =
      levelPath ??
      (await save({
        defaultPath: "custom.level.json",
        filters: [{ name: "Level JSON", extensions: ["json"] }],
      }));
    if (!dest) return;
    setLevelErr(null);
    try {
      const s = await api.levelJsonSave(dest, rawJson);
      setLevelPath(dest);
      setLevelSummary(s);
      await api.viewportOpenLevelJson("level-studio", dest);
      setRenderNonce((n) => n + 1);
    } catch (e) {
      setLevelErr(String(e));
    }
  }

  async function onPickRadStaging() {
    const picked = await openDialog({ directory: true, title: "Select staging directory" });
    if (typeof picked === "string") setStagingDir(picked);
  }

  async function onPickRadScene() {
    const picked = await openDialog({
      title: "Select lightmap scene file",
      filters: [{ name: "JSON / OBJ", extensions: ["json", "obj"] }],
    });
    if (typeof picked === "string") setSceneFile(picked);
  }

  async function onRunRadiosity() {
    setRadBusy(true);
    setRadErr(null);
    setRadRes(null);
    try {
      const res = await api.radiositySolve(stagingDir, sceneFile, scale, useGpu);
      setRadRes(res);
      setRadChannel("total");
      try {
        const rep = await api.viewportOpenRadiosityPreview("radiosity-3d", "total");
        setRad3dRep(rep);
        setRad3dNonce((n) => n + 1);
      } catch {
        // Preview optional if empty
      }
    } catch (e) {
      setRadErr(String(e));
    } finally {
      setRadBusy(false);
    }
  }

  async function onSwitchRadChannel(ch: "total" | "sun" | "ambient" | "potential") {
    setRadChannel(ch);
    setRadErr(null);
    try {
      const rep = await api.viewportOpenRadiosityPreview("radiosity-3d", ch);
      setRad3dRep(rep);
      setRad3dNonce((n) => n + 1);
    } catch (e) {
      setRadErr(String(e));
    }
  }

  async function onPreviewStagingIn3d() {
    if (!stagingDir.trim()) return;
    setRadErr(null);
    try {
      const rep = await api.radiosityPreviewStaging("radiosity-3d", stagingDir);
      setRad3dRep(rep);
      setRad3dNonce((n) => n + 1);
    } catch (e) {
      setRadErr(String(e));
    }
  }

  async function onOpenStagedInRadiosity(dir: string) {
    setStagingDir(dir);
    setSub("radiosity");
    setRadErr(null);
    try {
      const rep = await api.radiosityPreviewStaging("radiosity-3d", dir);
      setRad3dRep(rep);
      setRad3dNonce((n) => n + 1);
    } catch (e) {
      setRadErr(String(e));
    }
  }

  return (
    <div className="flex min-h-0 flex-1 flex-col">
      <div className="flex items-center gap-2 border-b border-border-subtle px-6 py-2.5 font-mono text-xs">
        {(
          [
            ["level_json", ".level.json 3D Studio"],
            ["radiosity", "Lightmap Radiosity"],
            ["cache_map", "Classic .map Inspector"],
          ] as const
        ).map(([id, label]) => (
          <button
            key={id}
            type="button"
            onClick={() => setSub(id)}
            className={`border px-2.5 py-1 ${
              sub === id
                ? "border-mjolnir-gold bg-mjolnir-gold/10 text-mjolnir-gold"
                : "border-border-subtle text-text-dim hover:bg-surface-hover hover:text-text-secondary"
            }`}
          >
            {label}
          </button>
        ))}
      </div>

      {sub === "level_json" && (
        <div className="flex min-h-0 flex-1 flex-col">
          <div className="flex flex-wrap items-center gap-2 border-b border-border-subtle px-4 py-2 font-mono text-xs">
            <button
              type="button"
              onClick={() => void onOpenLevelJson()}
              className="border border-border-subtle px-2 py-1 text-text-secondary hover:bg-surface-hover"
            >
              open .level.json…
            </button>
            <button
              type="button"
              disabled={!rawJson}
              onClick={() => void onSaveLevelJson()}
              className="border border-mjolnir-gold/60 bg-mjolnir-gold/10 px-2 py-1 text-mjolnir-gold hover:bg-mjolnir-gold/20 disabled:opacity-40"
            >
              save &amp; reload 3D
            </button>
            {levelSummary && (
              <span className="ml-auto text-[11px] text-text-dim">
                {levelSummary.name} · canvas: {levelSummary.canvas || "blank"} ·{" "}
                {levelSummary.placements} placements · {levelSummary.spawns} spawns
              </span>
            )}
          </div>
          {levelErr && (
            <p className="border-b border-border-subtle px-4 py-1.5 font-mono text-xs text-accent-red">
              {levelErr}
            </p>
          )}
          <div className="grid min-h-0 flex-1 grid-cols-1 lg:grid-cols-3">
            <div className="min-h-0 lg:col-span-2">
              {levelSummary ? (
                <RustViewport viewportId="level-studio" renderNonce={renderNonce} />
              ) : (
                <div className="flex h-full items-center justify-center font-mono text-xs text-text-dim">
                  Open a `.level.json` file to preview placements &amp; spawns on its scenario canvas.
                </div>
              )}
            </div>
            <div className="flex min-h-0 flex-col border-l border-border-subtle">
              <div className="border-b border-border-subtle px-3 py-1.5 font-mono text-[10px] uppercase tracking-wider text-text-dim">
                Level Recipe JSON
              </div>
              <textarea
                value={rawJson}
                onChange={(e) => setRawJson(e.target.value)}
                spellCheck={false}
                placeholder='{"name": "Arena", "canvas": "a30", "vehicles": [], "spawns": []}'
                className="min-h-0 flex-1 resize-none bg-surface-secondary/50 p-3 font-mono text-[11px] text-text-primary outline-none"
              />
            </div>
          </div>
        </div>
      )}

      {sub === "radiosity" && (
        <div className="grid min-h-0 flex-1 grid-cols-1 font-mono text-xs lg:grid-cols-5">
          <div className="min-h-0 space-y-4 overflow-y-auto p-5 lg:col-span-2">
            <p className="text-text-secondary">
              Solve &amp; inspect lightmaps using <code className="text-mjolnir-gold">blam-radiosity</code>.{" "}
              GPU: <span className="text-accent-blue">{gpuName}</span>
            </p>
            <div className="grid gap-3">
              <div className="flex gap-2">
                <input
                  value={stagingDir}
                  onChange={(e) => setStagingDir(e.target.value)}
                  placeholder="Lightmap / map staging directory…"
                  className="flex-1 border border-border-subtle bg-surface-card px-2 py-1.5 text-text-primary outline-none focus:border-mjolnir-gold"
                />
                <button
                  type="button"
                  onClick={() => void onPickRadStaging()}
                  className="border border-border-subtle px-3 py-1.5 text-text-secondary hover:bg-surface-hover"
                >
                  browse…
                </button>
              </div>
              <div className="flex gap-2">
                <input
                  value={sceneFile}
                  onChange={(e) => setSceneFile(e.target.value)}
                  placeholder="Scene glTF path (optional for Staging Preview)…"
                  className="flex-1 border border-border-subtle bg-surface-card px-2 py-1.5 text-text-primary outline-none focus:border-mjolnir-gold"
                />
                <button
                  type="button"
                  onClick={() => void onPickRadScene()}
                  className="border border-border-subtle px-3 py-1.5 text-text-secondary hover:bg-surface-hover"
                >
                  browse…
                </button>
              </div>
              <div className="flex flex-wrap items-center gap-3">
                <label className="flex items-center gap-1.5 text-text-secondary">
                  <span>Scale:</span>
                  <input
                    type="number"
                    min={1}
                    max={4}
                    value={scale}
                    onChange={(e) => setScale(Number(e.target.value))}
                    className="w-14 border border-border-subtle bg-surface-card px-2 py-1 text-text-primary outline-none focus:border-mjolnir-gold"
                  />
                </label>
                <label className="flex items-center gap-1.5 text-text-secondary">
                  <input
                    type="checkbox"
                    checked={useGpu}
                    onChange={(e) => setUseGpu(e.target.checked)}
                    className="accent-mjolnir-gold"
                  />
                  WebGPU Solver
                </label>
                <div className="ml-auto flex gap-2">
                  <button
                    type="button"
                    disabled={!stagingDir.trim()}
                    onClick={() => void onPreviewStagingIn3d()}
                    className="border border-border-subtle px-3 py-1.5 text-text-secondary hover:border-mjolnir-gold hover:text-mjolnir-gold disabled:opacity-40"
                  >
                    preview staged 3D
                  </button>
                  <button
                    type="button"
                    disabled={radBusy || !stagingDir || !sceneFile}
                    onClick={() => void onRunRadiosity()}
                    className="border border-mjolnir-gold/60 bg-mjolnir-gold/10 px-3 py-1.5 text-mjolnir-gold hover:bg-mjolnir-gold/20 disabled:opacity-40"
                  >
                    {radBusy ? "baking…" : "bake lightmaps"}
                  </button>
                </div>
              </div>
            </div>
            {radErr && <p className="text-accent-red">{radErr}</p>}
            {radRes && (
              <div className="space-y-3 border border-border-subtle bg-surface-secondary/50 p-3">
                <p className="text-accent-green">
                  Solved via {radRes.backend}: {radRes.elements.toLocaleString()} elements ·{" "}
                  {radRes.vertices.toLocaleString()} verts · {radRes.steps} bounces · residual{" "}
                  {radRes.residual.toFixed(5)} · {radRes.pages} pages
                </p>
                <div className="flex flex-wrap gap-1.5">
                  {(
                    [
                      ["total", "Full Lightmap"],
                      ["sun", "Sun Visibility"],
                      ["ambient", "Ambient + Bounce"],
                      ["potential", "Sun Potential"],
                    ] as const
                  ).map(([ch, label]) => (
                    <button
                      key={ch}
                      type="button"
                      onClick={() => void onSwitchRadChannel(ch)}
                      className={`border px-2 py-0.5 text-[11px] ${
                        radChannel === ch
                          ? "border-mjolnir-gold bg-mjolnir-gold/15 text-mjolnir-gold"
                          : "border-border-subtle text-text-secondary hover:bg-surface-hover"
                      }`}
                    >
                      {label}
                    </button>
                  ))}
                </div>
                <div className="grid grid-cols-2 gap-2">
                  {radRes.page_previews.map((src, i) => (
                    <img
                      key={i}
                      src={src}
                      alt={`Lightmap page ${i}`}
                      className="border border-border-subtle bg-black object-contain"
                    />
                  ))}
                </div>
              </div>
            )}
          </div>
          <div className="flex min-h-0 flex-col border-l border-border-subtle lg:col-span-3">
            <div className="flex items-center justify-between border-b border-border-subtle px-3 py-1.5 text-[11px] text-text-dim">
              <span>3D Lightmap Preview</span>
              {rad3dRep && (
                <span className="text-mjolnir-gold">
                  {rad3dRep.channel} · {rad3dRep.triangles.toLocaleString()} tris · {rad3dRep.pages} pages
                </span>
              )}
            </div>
            <div className="min-h-0 flex-1">
              {rad3dNonce > 0 ? (
                <RustViewport viewportId="radiosity-3d" renderNonce={rad3dNonce} />
              ) : (
                <div className="flex h-full items-center justify-center px-6 text-center text-text-dim">
                  Run a lightmap bake or click "preview staged 3D" on a staged directory to inspect baked lighting in 3D.
                </div>
              )}
            </div>
          </div>
        </div>
      )}

      {sub === "cache_map" && (
        <CacheMapBrowser onOpenStagedInRadiosity={(dir) => void onOpenStagedInRadiosity(dir)} />
      )}
    </div>
  );
}
