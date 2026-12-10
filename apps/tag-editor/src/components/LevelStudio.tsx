import { open as openDialog, save } from "@tauri-apps/plugin-dialog";
import { useEffect, useState } from "react";
import {
  api,
  type CacheMapSummary,
  type LevelJsonSummary,
  type RadiosityResultView,
} from "../lib/api";
import { RustViewport } from "./RustViewport";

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

  // `blam-cache` `.map` state
  const [mapSummary, setMapSummary] = useState<CacheMapSummary | null>(null);
  const [mapFilter, setMapFilter] = useState("");
  const [mapErr, setMapErr] = useState<string | null>(null);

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
    } catch (e) {
      setRadErr(String(e));
    } finally {
      setRadBusy(false);
    }
  }

  async function onOpenMap() {
    const picked = await openDialog({
      title: "Inspect classic Halo .map cache",
      filters: [{ name: "Halo Map Cache", extensions: ["map"] }],
    });
    if (!picked || Array.isArray(picked)) return;
    setMapErr(null);
    try {
      const sum = await api.cacheInspectMap(picked);
      setMapSummary(sum);
    } catch (e) {
      setMapErr(String(e));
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
        <div className="min-h-0 flex-1 overflow-y-auto p-6 font-mono text-xs">
          <div className="max-w-3xl space-y-4">
            <p className="text-text-secondary">
              Solve Halo CE lightmaps using <code className="text-mjolnir-gold">blam-radiosity</code>.{" "}
              Detected GPU adapter: <span className="text-accent-blue">{gpuName}</span>
            </p>
            <div className="grid gap-3">
              <div className="flex gap-2">
                <input
                  value={stagingDir}
                  onChange={(e) => setStagingDir(e.target.value)}
                  placeholder="Lightmap staging directory…"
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
                  placeholder="Scene geometry path…"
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
              <div className="flex flex-wrap items-center gap-4">
                <label className="flex items-center gap-2 text-text-secondary">
                  <span>Scale (1-4):</span>
                  <input
                    type="number"
                    min={1}
                    max={4}
                    value={scale}
                    onChange={(e) => setScale(Number(e.target.value))}
                    className="w-16 border border-border-subtle bg-surface-card px-2 py-1 text-text-primary outline-none focus:border-mjolnir-gold"
                  />
                </label>
                <label className="flex items-center gap-2 text-text-secondary">
                  <input
                    type="checkbox"
                    checked={useGpu}
                    onChange={(e) => setUseGpu(e.target.checked)}
                    className="accent-mjolnir-gold"
                  />
                  Use WebGPU Compute Hemicube Solver
                </label>
                <button
                  type="button"
                  disabled={radBusy || !stagingDir || !sceneFile}
                  onClick={() => void onRunRadiosity()}
                  className="ml-auto border border-mjolnir-gold/60 bg-mjolnir-gold/10 px-4 py-1.5 text-mjolnir-gold hover:bg-mjolnir-gold/20 disabled:opacity-40"
                >
                  {radBusy ? "baking…" : "bake lightmaps"}
                </button>
              </div>
            </div>
            {radErr && <p className="text-accent-red">{radErr}</p>}
            {radRes && (
              <div className="space-y-3 border border-border-subtle bg-surface-secondary/50 p-4">
                <p className="text-accent-green">
                  Solved via {radRes.backend}: {radRes.elements.toLocaleString()} elements ·{" "}
                  {radRes.vertices.toLocaleString()} vertices · {radRes.steps} bounces · residual{" "}
                  {radRes.residual.toFixed(5)} · {radRes.pages} lightmap pages
                </p>
                <div className="grid grid-cols-2 gap-3 sm:grid-cols-3">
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
        </div>
      )}

      {sub === "cache_map" && (
        <div className="flex min-h-0 flex-1 flex-col p-6 font-mono text-xs">
          <div className="flex items-center gap-3">
            <button
              type="button"
              onClick={() => void onOpenMap()}
              className="border border-mjolnir-gold/60 bg-mjolnir-gold/10 px-3 py-1.5 text-mjolnir-gold hover:bg-mjolnir-gold/20"
            >
              open classic .map cache…
            </button>
            {mapSummary && (
              <input
                value={mapFilter}
                onChange={(e) => setMapFilter(e.target.value)}
                placeholder="Filter tags…"
                className="ml-auto w-64 border border-border-subtle bg-surface-card px-2 py-1 text-text-primary outline-none focus:border-mjolnir-gold"
              />
            )}
          </div>
          {mapErr && <p className="mt-3 text-accent-red">{mapErr}</p>}
          {mapSummary && (
            <div className="mt-4 flex min-h-0 flex-1 flex-col gap-3">
              <div className="border border-border-subtle bg-surface-secondary/50 p-3 text-text-secondary">
                <p className="text-mjolnir-gold">
                  {mapSummary.title} ({mapSummary.build}) — {mapSummary.scenario_name || mapSummary.path}
                </p>
                <p className="mt-1 text-text-dim">
                  game slug: {mapSummary.game} · tags: {mapSummary.tag_count.toLocaleString()}
                  {mapSummary.stager ? ` · stager: ${mapSummary.stager}` : ""}
                </p>
              </div>
              <div className="min-h-0 flex-1 overflow-y-auto border border-border-subtle p-3">
                {mapSummary.sample_tags
                  .filter((t) => !mapFilter || t.toLowerCase().includes(mapFilter.toLowerCase()))
                  .map((t, i) => (
                    <div key={i} className="border-b border-border-subtle/40 py-1 text-text-secondary">
                      {t}
                    </div>
                  ))}
              </div>
            </div>
          )}
        </div>
      )}
    </div>
  );
}
