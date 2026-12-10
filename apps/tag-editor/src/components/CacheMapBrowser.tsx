import { open as openDialog } from "@tauri-apps/plugin-dialog";
import { useMemo, useState } from "react";
import {
  api,
  type CacheOpenView,
  type CacheTagRow,
  type H2PreviewReport,
  type H2StageReport,
  type H2TagDetail,
  type ViewportCameraMode,
  type ViewportRenderMode,
} from "../lib/api";
import { RustViewport } from "./RustViewport";

/**
 * Multi-game Halo `.map` explorer (`blam-cache`):
 * - Auto-detects Halo 1 / 2 / 3 / ODST / Reach / 4 / H2A headers
 * - Full tag browser, bitmap PNG decoder (`textures.dat`), `<audio>` sound player (`sounds_*.dat`),
 *   3D textured BSP & `mode` model viewport (`blam-viewport`), and one-click `h2::stage` conversion.
 */
export function CacheMapBrowser({
  onOpenStagedInRadiosity,
}: {
  onOpenStagedInRadiosity?: (dir: string) => void;
}) {
  const viewportId = "cache-3d";
  const [mapView, setMapView] = useState<CacheOpenView | null>(null);
  const [groupFilter, setGroupFilter] = useState<string>("all");
  const [query, setQuery] = useState("");
  const [selectedTag, setSelectedTag] = useState<CacheTagRow | null>(null);
  const [detail, setDetail] = useState<H2TagDetail | null>(null);
  const [subBitmap, setSubBitmap] = useState(0);
  const [previewRep, setPreviewRep] = useState<H2PreviewReport | null>(null);
  const [stageRep, setStageRep] = useState<H2StageReport | null>(null);
  const [stagingBusy, setStagingBusy] = useState(false);
  const [loading3d, setLoading3d] = useState(false);
  const [renderNonce, setRenderNonce] = useState(0);
  const [renderMode, setRenderMode] = useState<ViewportRenderMode>("visuals");
  const [cameraMode, setCameraMode] = useState<ViewportCameraMode>("orbit");
  const [error, setError] = useState<string | null>(null);

  async function onOpenMap() {
    const picked = await openDialog({
      title: "Open Halo .map cache (Halo 1 / 2 / 3 / ODST / Reach / 4)",
      filters: [{ name: "Halo Map Cache", extensions: ["map"] }],
    });
    if (!picked || Array.isArray(picked)) return;
    setError(null);
    setDetail(null);
    setSelectedTag(null);
    setPreviewRep(null);
    setStageRep(null);
    try {
      const view = await api.cacheOpenMap(picked);
      setMapView(view);
      setGroupFilter("all");
    } catch (e) {
      setError(String(e));
    }
  }

  async function onSelectTag(row: CacheTagRow, sub = 0) {
    if (!mapView) return;
    setSelectedTag(row);
    setSubBitmap(sub);
    setError(null);
    try {
      const d = await api.cacheInspectH2Tag(mapView.path, row.index, sub);
      setDetail(d);
    } catch (e) {
      setError(String(e));
    }
  }

  async function onPreview3d(tagIdx: number | null) {
    if (!mapView) return;
    setLoading3d(true);
    setError(null);
    try {
      const rep = await api.cachePreviewH23d(viewportId, mapView.path, tagIdx);
      setPreviewRep(rep);
      setRenderNonce((n) => n + 1);
    } catch (e) {
      setError(String(e));
    } finally {
      setLoading3d(false);
    }
  }

  async function onStageMap() {
    if (!mapView) return;
    const dest = await openDialog({
      directory: true,
      title: "Choose staging output folder for Halo 2 -> CE/UE conversion",
    });
    if (!dest || Array.isArray(dest)) return;
    setStagingBusy(true);
    setError(null);
    try {
      const rep = await api.cacheStageH2Map(mapView.path, dest);
      setStageRep(rep);
    } catch (e) {
      setError(String(e));
    } finally {
      setStagingBusy(false);
    }
  }

  const filteredTags = useMemo(() => {
    if (!mapView) return [];
    const q = query.trim().toLowerCase();
    return mapView.tags.filter((t) => {
      if (groupFilter !== "all" && t.group !== groupFilter) return false;
      if (q && !t.name.toLowerCase().includes(q) && !t.group.toLowerCase().includes(q)) {
        return false;
      }
      return true;
    });
  }, [mapView, groupFilter, query]);

  return (
    <div className="flex min-h-0 flex-1 flex-col font-mono text-xs">
      <div className="flex flex-wrap items-center gap-2 border-b border-border-subtle px-4 py-2">
        <button
          type="button"
          onClick={() => void onOpenMap()}
          className="border border-mjolnir-gold/60 bg-mjolnir-gold/10 px-3 py-1 text-mjolnir-gold hover:bg-mjolnir-gold/20"
        >
          open .map cache…
        </button>
        {mapView && (
          <>
            <span className="border border-accent-blue/50 bg-accent-blue/10 px-2 py-0.5 text-[11px] text-accent-blue">
              {mapView.title} ({mapView.build})
            </span>
            <span className="text-text-secondary">
              {mapView.map_name || mapView.scenario_name} ·{" "}
              {mapView.tag_count.toLocaleString()} tags
              {mapView.has_textures_dat ? " · textures.dat" : ""}
            </span>
            {mapView.can_preview_3d && (
              <button
                type="button"
                disabled={loading3d}
                onClick={() => void onPreview3d(null)}
                className="ml-auto border border-mjolnir-gold/60 bg-mjolnir-gold/10 px-2.5 py-1 text-mjolnir-gold hover:bg-mjolnir-gold/20 disabled:opacity-40"
              >
                {loading3d ? "loading 3D…" : "preview BSP in 3D"}
              </button>
            )}
            {mapView.can_stage && (
              <button
                type="button"
                disabled={stagingBusy}
                onClick={() => void onStageMap()}
                className="border border-accent-green/60 bg-accent-green/10 px-2.5 py-1 text-accent-green hover:bg-accent-green/20 disabled:opacity-40"
              >
                {stagingBusy ? "staging…" : "stage map for conversion…"}
              </button>
            )}
          </>
        )}
      </div>

      {error && (
        <p className="border-b border-border-subtle bg-accent-red/5 px-4 py-1.5 text-accent-red">
          {error}
        </p>
      )}

      {stageRep && (
        <div className="flex flex-wrap items-center gap-3 border-b border-accent-green/40 bg-accent-green/5 px-4 py-2 text-[11px]">
          <span className="text-accent-green">
            Staged → {stageRep.output_dir}: {stageRep.bsp_surfaces.toLocaleString()} BSP +{" "}
            {stageRep.instance_surfaces.toLocaleString()} instanced surfaces ·{" "}
            {stageRep.instances} instances · {stageRep.placements} placements
          </span>
          {onOpenStagedInRadiosity && (
            <button
              type="button"
              onClick={() => onOpenStagedInRadiosity(stageRep.output_dir)}
              className="ml-auto border border-mjolnir-gold/60 bg-mjolnir-gold/10 px-2.5 py-0.5 text-mjolnir-gold hover:bg-mjolnir-gold/20"
            >
              Open Staged Map in Radiosity 3D →
            </button>
          )}
        </div>
      )}

      {!mapView ? (
        <div className="flex min-h-0 flex-1 items-center justify-center p-8 text-center text-text-dim">
          Open a `.map` cache from Halo 1, 2 (MCC), 3, ODST, Reach, or 4 to inspect tags, decode
          bitmaps/audio, preview Halo 2 BSPs/models in 3D, or stage maps for conversion.
        </div>
      ) : (
        <div className="grid min-h-0 flex-1 grid-cols-1 lg:grid-cols-12">
          {/* Left: groups + tag browser */}
          <div className="flex min-h-0 flex-col border-r border-border-subtle lg:col-span-5">
            <div className="flex flex-wrap items-center gap-1.5 border-b border-border-subtle p-2">
              <input
                value={query}
                onChange={(e) => setQuery(e.target.value)}
                placeholder="Filter tags…"
                className="flex-1 border border-border-subtle bg-surface-card px-2 py-1 text-text-primary outline-none focus:border-mjolnir-gold"
              />
              <select
                value={groupFilter}
                onChange={(e) => setGroupFilter(e.target.value)}
                className="border border-border-subtle bg-surface-card px-2 py-1 text-text-primary outline-none focus:border-mjolnir-gold"
              >
                <option value="all">all groups ({mapView.tag_count})</option>
                {mapView.groups.map((g) => (
                  <option key={g.group} value={g.group}>
                    {g.group} ({g.count})
                  </option>
                ))}
              </select>
            </div>
            <div className="min-h-0 flex-1 overflow-y-auto">
              {filteredTags.slice(0, 1500).map((t) => (
                <button
                  key={`${t.index}-${t.datum}`}
                  type="button"
                  onClick={() => void onSelectTag(t, 0)}
                  className={`flex w-full items-center gap-2 border-b border-border-subtle/40 px-3 py-1 text-left text-[11px] hover:bg-surface-hover ${
                    selectedTag?.index === t.index
                      ? "bg-mjolnir-gold/10 text-text-primary"
                      : "text-text-secondary"
                  }`}
                >
                  <span className="w-10 shrink-0 text-mjolnir-gold">{t.group}</span>
                  <span className="min-w-0 flex-1 truncate" title={t.name}>
                    {t.name || `<datum ${t.datum.toString(16)}>`}
                  </span>
                  {t.shared && (
                    <span className="shrink-0 text-[9px] text-accent-blue">shared</span>
                  )}
                </button>
              ))}
            </div>
          </div>

          {/* Right: 3D Viewport + Tag Detail */}
          <div className="flex min-h-0 flex-col lg:col-span-7">
            {previewRep && (
              <div className="flex h-[55%] min-h-[260px] flex-col border-b border-border-subtle">
                <div className="flex flex-wrap items-center gap-2 border-b border-border-subtle px-3 py-1 text-[11px]">
                  <span className="text-mjolnir-gold">{previewRep.name}</span>
                  <span className="text-text-dim">
                    {previewRep.triangles.toLocaleString()} tris · {previewRep.submeshes} batches ·{" "}
                    {previewRep.textures} textures
                  </span>
                  <div className="ml-auto flex gap-1">
                    {(["visuals", "wireframe"] as const).map((m) => (
                      <button
                        key={m}
                        type="button"
                        onClick={() => {
                          setRenderMode(m);
                          void api
                            .viewportSetOptions(viewportId, { render_mode: m })
                            .then(() => setRenderNonce((n) => n + 1));
                        }}
                        className={`border px-1.5 py-0.5 text-[10px] ${
                          renderMode === m
                            ? "border-mjolnir-gold text-mjolnir-gold"
                            : "border-border-subtle text-text-dim"
                        }`}
                      >
                        {m}
                      </button>
                    ))}
                    {(["orbit", "fly"] as const).map((cm) => (
                      <button
                        key={cm}
                        type="button"
                        onClick={() => {
                          setCameraMode(cm);
                          void api
                            .viewportCameraInput(viewportId, { op: "set_mode", mode: cm })
                            .then(() => setRenderNonce((n) => n + 1));
                        }}
                        className={`border px-1.5 py-0.5 text-[10px] ${
                          cameraMode === cm
                            ? "border-mjolnir-gold text-mjolnir-gold"
                            : "border-border-subtle text-text-dim"
                        }`}
                      >
                        {cm}
                      </button>
                    ))}
                  </div>
                </div>
                <div className="min-h-0 flex-1">
                  <RustViewport
                    viewportId={viewportId}
                    renderNonce={renderNonce}
                    cameraMode={cameraMode}
                  />
                </div>
              </div>
            )}

            <div className="min-h-0 flex-1 overflow-y-auto p-4">
              {!detail ? (
                <p className="text-text-dim">
                  {mapView.game === "halo2"
                    ? "Select a tag from the left to inspect its bytes, decode bitmaps/audio, or preview 3D models (`mode` / `sbsp`)."
                    : `${mapView.title} container detected (${mapView.build}). Tag parsing & 3D preview currently target Halo 2 MCC .map caches.`}
                </p>
              ) : (
                <div className="space-y-3">
                  <div className="flex flex-wrap items-center gap-2 border-b border-border-subtle pb-2">
                    <span className="text-mjolnir-gold">[{detail.group}]</span>
                    <span className="text-text-primary">{detail.name}</span>
                    <span className="text-text-dim">
                      datum {detail.datum.toString(16)} · {detail.size.toLocaleString()} bytes ·{" "}
                      {detail.resident_file}
                    </span>
                    {detail.can_preview_3d && (
                      <button
                        type="button"
                        disabled={loading3d}
                        onClick={() => void onPreview3d(detail.index)}
                        className="ml-auto border border-mjolnir-gold/60 bg-mjolnir-gold/10 px-2.5 py-0.5 text-mjolnir-gold hover:bg-mjolnir-gold/20"
                      >
                        preview this {detail.group} in 3D
                      </button>
                    )}
                  </div>

                  {detail.note && <p className="text-mjolnir-gold">{detail.note}</p>}

                  {detail.bitmaps.length > 0 && (
                    <div className="space-y-2 border border-border-subtle bg-surface-secondary/40 p-3">
                      <div className="flex flex-wrap items-center gap-2">
                        <span className="text-text-secondary">
                          Bitmap submaps ({detail.bitmaps.length}):
                        </span>
                        {detail.bitmaps.map((b) => (
                          <button
                            key={b.index}
                            type="button"
                            onClick={() =>
                              selectedTag && void onSelectTag(selectedTag, b.index)
                            }
                            className={`border px-2 py-0.5 text-[10px] ${
                              subBitmap === b.index
                                ? "border-mjolnir-gold text-mjolnir-gold"
                                : "border-border-subtle text-text-dim hover:bg-surface-hover"
                            }`}
                          >
                            #{b.index} {b.width}×{b.height} {b.format}
                          </button>
                        ))}
                      </div>
                      {detail.bitmap_png && (
                        <img
                          src={detail.bitmap_png}
                          alt={detail.name}
                          className="max-h-72 border border-border-subtle bg-black object-contain"
                        />
                      )}
                    </div>
                  )}

                  {detail.sound_audio_uri && (
                    <div className="space-y-2 border border-border-subtle bg-surface-secondary/40 p-3">
                      <p className="text-text-secondary">
                        Audio: {detail.sound_codec} · {detail.sound_rate} Hz ·{" "}
                        {detail.sound_channels}ch
                      </p>
                      <audio controls src={detail.sound_audio_uri} className="w-full" />
                    </div>
                  )}

                  <div>
                    <p className="mb-1 text-[10px] uppercase tracking-wider text-text-dim">
                      Root struct bytes (up to 512B)
                    </p>
                    <pre className="overflow-x-auto border border-border-subtle bg-surface-primary p-2.5 text-[11px] leading-snug text-text-secondary">
                      {detail.hex_preview}
                    </pre>
                  </div>
                </div>
              )}
            </div>
          </div>
        </div>
      )}
    </div>
  );
}
