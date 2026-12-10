import { open as openDialog, save } from "@tauri-apps/plugin-dialog";
import { useEffect, useMemo, useRef, useState } from "react";
import {
  api,
  type CameraView,
  type GizmoMode,
  type GizmoTransformResult,
  type LiveWorldSnapshot,
  type NavmeshStats,
  type PickTarget,
  type RayHit,
  type ScenarioCellChoice,
  type ScenarioOpenReport,
  type ScenarioSpawnPoint,
  type ScenarioSquad,
  type ScenarioSquadCell,
  type ScenarioWorldView,
  type ViewportCameraMode,
  type ViewportRenderMode,
  type WorldCellInfo,
} from "../lib/api";
import { useEditor } from "../stores/editor-store";
import { RustViewport } from "./RustViewport";

const SPAWN_POINTS_MAX = 32;
const DUP_STEP = 0.6;

const BLOCK_LABELS: Record<string, string> = {
  "invisible structure": "invisible surfaces",
  "object names": "names",
  "player starting locations": "player starts",
  "trigger volumes": "triggers",
  scenery: "scenery",
  bipeds: "bipeds",
  vehicles: "vehicles",
  equipment: "equipment",
  weapons: "weapons",
  crates: "crates",
};

export function ScenarioViewer() {
  const index = useEditor((s) => s.selectedTag);
  const [view, setView] = useState<ScenarioWorldView | null>(null);
  const [openReport, setOpenReport] = useState<ScenarioOpenReport | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [progress, setProgress] = useState<string | null>(null);

  useEffect(() => {
    if (index === null) return;
    let stale = false;
    setView(null);
    setOpenReport(null);
    setError(null);
    setProgress("opening scenario in blam-viewport…");

    Promise.all([
      api.readScenarioLayout(index),
      api.viewportOpenScenario("scenario-world", index),
    ])
      .then(([v, rep]) => {
        if (stale) return;
        setView(v);
        setOpenReport(rep);
        setProgress(null);
      })
      .catch((e) => {
        if (!stale) {
          setError(String(e));
          setProgress(null);
        }
      });

    return () => {
      stale = true;
    };
  }, [index]);

  if (error) {
    return (
      <div className="flex min-h-0 flex-1 items-center justify-center px-8 text-center">
        <p className="max-w-lg text-sm text-accent-red">{error}</p>
      </div>
    );
  }
  if (progress || !view || !openReport || index === null) {
    return (
      <div className="flex min-h-0 flex-1 items-center justify-center text-sm text-text-dim">
        {progress ?? "Preparing Sapien viewport…"}
      </div>
    );
  }
  return <ScenarioWorld key={index} scenarioIndex={index} view={view} openReport={openReport} />;
}

function ScenarioWorld({
  scenarioIndex,
  view,
  openReport,
}: {
  scenarioIndex: number;
  view: ScenarioWorldView;
  openReport: ScenarioOpenReport;
}) {
  const viewportId = "scenario-world";
  const [curLayout, setCurLayout] = useState(view.layout);
  const exportLevel = useEditor((s) => s.exportLevel);

  const [renderMode, setRenderMode] = useState<ViewportRenderMode>("hybrid");
  const [cameraMode, setCameraMode] = useState<ViewportCameraMode>("orbit");
  const [gizmoMode, setGizmoMode] = useState<GizmoMode>("translate");
  const [hidden, setHidden] = useState<Set<string>>(
    () => new Set(["invisible structure", "trigger volumes"]),
  );

  const [renderNonce, setRenderNonce] = useState(1);
  const [saving, setSaving] = useState<string | null>(null);
  const [exporting, setExporting] = useState<string | null>(null);
  const [selected, setSelected] = useState<PickTarget>({ kind: "none" });
  const [rayHit, setRayHit] = useState<RayHit | null>(null);
  const [camInfo, setCamInfo] = useState<CameraView | null>(null);

  // Sapien Palette Placement Brush & Transform Clipboard
  const [paletteDrawer, setPaletteDrawer] = useState(false);
  const [placing, setPlacing] = useState<{
    categoryIdx: number;
    block: string;
    paletteIdx: number;
    label: string;
  } | null>(null);
  const [alignToNormal, setAlignToNormal] = useState(false);
  const [copiedTransform, setCopiedTransform] = useState<{
    position: [number, number, number];
    rotation: [number, number, number];
  } | null>(null);

  // Navmesh overlay
  const [navStats, setNavStats] = useState<NavmeshStats | null>(null);
  const [showNavmesh, setShowNavmesh] = useState(false);
  const [navLoading, setNavLoading] = useState(false);

  // Lighting & Atmosphere PBR controls
  const [shadowsEnabled, setShadowsEnabled] = useState(true);
  const [bloomEnabled, setBloomEnabled] = useState(true);
  const [skyFogEnabled, setSkyFogEnabled] = useState(true);
  const [sunPreset, setSunPreset] = useState<"mission" | "noon" | "sunset" | "night">("mission");

  // World Partition Unreal cells
  const [cellsDrawer, setCellsDrawer] = useState(false);
  const [cells, setCells] = useState<WorldCellInfo[]>([]);
  const [cellFilter, setCellFilter] = useState("");
  const [cellsBusy, setCellsBusy] = useState(false);
  const [cellsNote, setCellsNote] = useState<string | null>(null);

  // Live Simulation "God View"
  const [liveGodView, setLiveGodView] = useState(false);
  const [liveSnap, setLiveSnap] = useState<LiveWorldSnapshot | null>(null);
  const [liveNote, setLiveNote] = useState<string | null>(null);

  // Mutable squads copy for spawn duplication & cell edits
  const squadsRef = useRef<ScenarioSquad[]>(structuredClone(curLayout.squads));
  const [squadsVersion, setSquadsVersion] = useState(0);
  const [layoutVersion, setLayoutVersion] = useState(0);

  async function refreshWorldScene() {
    const [fresh] = await Promise.all([
      api.readScenarioLayout(scenarioIndex),
      api.viewportOpenScenario(viewportId, scenarioIndex),
    ]);
    setCurLayout(fresh.layout);
    squadsRef.current = structuredClone(fresh.layout.squads);
    setSquadsVersion((v) => v + 1);
    setRenderNonce((n) => n + 1);
  }

  // Load cell list once for this scenario
  useEffect(() => {
    void api
      .viewportListCells(viewportId, scenarioIndex)
      .then(setCells)
      .catch(() => {});
  }, [scenarioIndex]);

  // Sync render mode + layer toggles + atmosphere into `blam-viewport`
  useEffect(() => {
    const hiddenCats = [...hidden].filter(
      (k) =>
        k !== "invisible structure" &&
        k !== "trigger volumes" &&
        k !== "spawns" &&
        k !== "player starts" &&
        k !== "unreal visuals" &&
        k !== "collision bsp",
    );
    const presetAtmo =
      sunPreset === "noon"
        ? {
            sun_dir: [0.35, 0.25, 0.90] as [number, number, number],
            sun_color: [1.0, 0.97, 0.92] as [number, number, number],
            sun_intensity: 4.8,
            sky_zenith: [0.11, 0.25, 0.56] as [number, number, number],
            sky_horizon: [0.40, 0.56, 0.74] as [number, number, number],
            fog_color: [0.36, 0.48, 0.62] as [number, number, number],
            fog_density: 0.0009,
            exposure: 1.0,
          }
        : sunPreset === "sunset"
          ? {
              sun_dir: [-0.72, 0.62, 0.24] as [number, number, number],
              sun_color: [1.0, 0.52, 0.20] as [number, number, number],
              sun_intensity: 4.4,
              sky_zenith: [0.06, 0.11, 0.28] as [number, number, number],
              sky_horizon: [0.64, 0.28, 0.12] as [number, number, number],
              fog_color: [0.44, 0.22, 0.12] as [number, number, number],
              fog_density: 0.0014,
              exposure: 1.08,
            }
          : sunPreset === "night"
            ? {
                sun_dir: [0.45, -0.55, 0.70] as [number, number, number],
                sun_color: [0.34, 0.48, 0.85] as [number, number, number],
                sun_intensity: 1.5,
                sky_zenith: [0.012, 0.022, 0.06] as [number, number, number],
                sky_horizon: [0.04, 0.065, 0.13] as [number, number, number],
                fog_color: [0.03, 0.05, 0.095] as [number, number, number],
                fog_density: 0.0014,
                exposure: 1.2,
              }
            : {
                sun_dir: [0.58, 0.36, 0.73] as [number, number, number],
                sun_color: [1.0, 0.94, 0.84] as [number, number, number],
                sun_intensity: 4.6,
                sky_zenith: [0.12, 0.24, 0.52] as [number, number, number],
                sky_horizon: [0.38, 0.52, 0.68] as [number, number, number],
                fog_color: [0.34, 0.44, 0.56] as [number, number, number],
                fog_density: 0.0010,
                exposure: 1.02,
              };
    void api
      .viewportSetOptions(viewportId, {
        render_mode: renderMode,
        textured: true,
        layers: {
          unreal_visuals: !hidden.has("unreal visuals"),
          collision_bsp: !hidden.has("collision bsp"),
          invisible_surfaces: !hidden.has("invisible structure"),
          placements: true,
          spawn_points: !hidden.has("spawns"),
          player_starts: !hidden.has("player starts"),
          trigger_volumes: !hidden.has("trigger volumes"),
          navmesh: showNavmesh,
          live_entities: liveGodView,
          skeleton: false,
          markers: false,
          hidden_categories: hiddenCats,
        },
        atmosphere: {
          ...presetAtmo,
          shadows_enabled: shadowsEnabled,
          bloom_enabled: bloomEnabled,
          sky_enabled: skyFogEnabled,
          fog_enabled: skyFogEnabled,
        },
      })
      .then(() => setRenderNonce((n) => n + 1));
  }, [renderMode, hidden, showNavmesh, liveGodView, shadowsEnabled, bloomEnabled, skyFogEnabled, sunPreset]);

  // Sync gizmo mode
  useEffect(() => {
    void api
      .viewportGizmo(viewportId, { op: "set_mode", mode: gizmoMode })
      .then(() => setRenderNonce((n) => n + 1));
  }, [gizmoMode]);

  // Live God View 250ms poller
  useEffect(() => {
    if (!liveGodView) return;
    let alive = true;
    const tick = async () => {
      try {
        const [sync, snap] = await Promise.all([
          api.livePushToViewport(viewportId),
          api.liveWorldSnapshot(false),
        ]);
        if (!alive) return;
        setLiveSnap(snap);
        setLiveNote(
          sync.in_mission
            ? `${sync.entity_count} live objects`
            : sync.error ?? (sync.running ? "menu / not in mission" : "game not running"),
        );
        setRenderNonce((n) => n + 1);
      } catch (e) {
        if (alive) setLiveNote(String(e));
      }
    };
    void tick();
    const id = window.setInterval(() => void tick(), 250);
    return () => {
      alive = false;
      window.clearInterval(id);
    };
  }, [liveGodView]);

  function afterTagEdit() {
    useEditor.setState((s) => ({
      dirtyTags: { ...s.dirtyTags, [scenarioIndex]: true },
    }));
    const store = useEditor.getState();
    if (store.project) void store.refreshProject();
  }

  async function writeBack(edits: [string, string][]): Promise<boolean> {
    setSaving("saving…");
    try {
      for (const [path, value] of edits) {
        await api.setField(scenarioIndex, path, value);
      }
      afterTagEdit();
      setSaving(null);
      return true;
    } catch (e) {
      setSaving(String(e));
      return false;
    }
  }

  function commitGizmoTransform(res: GizmoTransformResult) {
    const tgt = res.target;
    if (tgt.kind === "placement") {
      const cat = curLayout.categories[tgt.category];
      const pl = cat?.placements.find((p) => p.element === tgt.element);
      if (!cat || !pl) return;
      pl.position = res.position;
      pl.rotation = res.rotation;
      const block = `${cat.block}[${pl.element}]`;
      void writeBack([
        [`${block}.object data.position`, vec(res.position)],
        [`${block}.object data.rotation`, vec(res.rotation)],
      ]);
    } else if (tgt.kind === "spawn") {
      const sq = squadsRef.current[tgt.squad];
      const sp = sq?.spawn_points.find((p) => p.element === tgt.point);
      if (!sq || !sp) return;
      sp.position = res.position;
      sp.facing = [res.rotation[0], sp.facing[1]];
      const base = `squads[${sq.element}].spawn points[${sp.element}]`;
      void writeBack([
        [`${base}.position`, vec(sp.position)],
        [`${base}.facing (yaw, pitch)`, `(${fmt(sp.facing[0])}, ${fmt(sp.facing[1])})`],
      ]);
    } else if (tgt.kind === "trigger_volume") {
      const tv = curLayout.trigger_volumes[tgt.index];
      if (!tv) return;
      tv.position = res.position;
      if (res.extents) tv.extents = res.extents;
      if (res.forward) tv.forward = res.forward;
      if (res.up) tv.up = res.up;
      const base = `trigger volumes[${tgt.index}]`;
      const edits: [string, string][] = [[`${base}.position`, vec(tv.position)]];
      if (res.extents) edits.push([`${base}.extents`, vec(res.extents)]);
      if (res.forward) edits.push([`${base}.forward`, vec(res.forward)]);
      if (res.up) edits.push([`${base}.up`, vec(res.up)]);
      void writeBack(edits);
    }
    setLayoutVersion((v) => v + 1);
  }

  async function onPlaceAtHit(hit: RayHit) {
    if (!placing) return;
    setSaving(`placing ${placing.label}…`);
    setRayHit(hit);
    try {
      const added = await api.addElement(scenarioIndex, placing.block);
      const idxMatch = /#(\d+)/.exec(added.after);
      const catCur = curLayout.categories[placing.categoryIdx];
      const newElem = idxMatch
        ? Math.max(0, Number(idxMatch[1]) - 1)
        : catCur?.placements.length ?? 0;
      const rot: [number, number, number] = alignToNormal
        ? [
            0,
            -Math.asin(Math.max(-1, Math.min(1, hit.normal[0]))),
            Math.atan2(hit.normal[1], Math.max(1e-4, hit.normal[2])),
          ]
        : [0, 0, 0];
      const prefix = `${placing.block}[${newElem}]`;
      const ok = await writeBack([
        [`${prefix}.type`, String(placing.paletteIdx)],
        [`${prefix}.object data.position`, vec(hit.position)],
        [`${prefix}.object data.rotation`, vec(rot)],
      ]);
      if (ok) {
        await refreshWorldScene();
        setSelected({
          kind: "placement",
          category: placing.categoryIdx,
          element: newElem,
        });
        setSaving(`placed ${placing.label}`);
      }
    } catch (e) {
      setSaving(String(e));
    }
  }

  async function onDuplicatePlacement() {
    if (selected.kind !== "placement") return;
    const cat = curLayout.categories[selected.category];
    const pl = cat?.placements.find((p) => p.element === selected.element);
    if (!cat || !pl) return;
    setSaving("duplicating placement…");
    try {
      await api.duplicateElement(scenarioIndex, cat.block, pl.element);
      const newElem = pl.element + 1;
      const offsetPos: [number, number, number] = [
        pl.position[0] + DUP_STEP,
        pl.position[1],
        pl.position[2],
      ];
      await writeBack([
        [`${cat.block}[${newElem}].object data.position`, vec(offsetPos)],
      ]);
      await refreshWorldScene();
      setSelected({ kind: "placement", category: selected.category, element: newElem });
      setSaving(`duplicated ${cat.block}[${newElem}]`);
    } catch (e) {
      setSaving(String(e));
    }
  }

  async function onDeleteSelected() {
    if (selected.kind === "placement") {
      const cat = curLayout.categories[selected.category];
      if (!cat) return;
      setSaving("removing placement…");
      try {
        await api.removeElement(scenarioIndex, cat.block, selected.element);
        afterTagEdit();
        await refreshWorldScene();
        setSelected({ kind: "none" });
        setSaving("removed placement");
      } catch (e) {
        setSaving(String(e));
      }
    } else if (selected.kind === "spawn") {
      const sq = squadsRef.current[selected.squad];
      if (!sq) return;
      setSaving("removing spawn point…");
      try {
        await api.removeElement(
          scenarioIndex,
          `squads[${sq.element}].spawn points`,
          selected.point,
        );
        afterTagEdit();
        await refreshWorldScene();
        setSelected({ kind: "none" });
        setSaving("removed spawn point");
      } catch (e) {
        setSaving(String(e));
      }
    }
  }

  function onCopyTransform() {
    if (selected.kind === "placement") {
      const pl = curLayout.categories[selected.category]?.placements.find(
        (x) => x.element === selected.element,
      );
      if (pl) {
        setCopiedTransform({ position: [...pl.position], rotation: [...pl.rotation] });
        setSaving("copied placement transform");
      }
    } else if (selected.kind === "spawn") {
      const sp = squadsRef.current[selected.squad]?.spawn_points.find(
        (x) => x.element === selected.point,
      );
      if (sp) {
        setCopiedTransform({
          position: [...sp.position],
          rotation: [sp.facing[0], sp.facing[1], 0],
        });
        setSaving("copied spawn transform");
      }
    } else if (selected.kind === "trigger_volume") {
      const tv = curLayout.trigger_volumes[selected.index];
      if (tv) {
        setCopiedTransform({ position: [...tv.position], rotation: [0, 0, 0] });
        setSaving("copied trigger position");
      }
    }
  }

  async function onPasteTransform() {
    if (!copiedTransform) return;
    if (selected.kind !== "placement" && selected.kind !== "spawn") return;
    const res = await api.viewportGizmo(viewportId, {
      op: "set_selected_transform",
      position: copiedTransform.position,
      rotation: copiedTransform.rotation,
      scale: null,
    });
    if (res) {
      commitGizmoTransform(res);
      setRenderNonce((n) => n + 1);
      setSaving("pasted transform");
    }
  }

  async function onTeleportPlayer(pos: [number, number, number]) {
    try {
      const msg = await api.liveTeleportPlayer(0, [pos[0], pos[1], pos[2] + 0.35]);
      setLiveNote(msg);
      setSaving(msg);
    } catch (e) {
      setLiveNote(String(e));
    }
  }

  async function onMoveLiveEntity(handle: number, pos: [number, number, number]) {
    try {
      const msg = await api.liveMoveObject(handle, [pos[0], pos[1], pos[2] + 0.35]);
      setLiveNote(msg);
      setSaving(msg);
    } catch (e) {
      setLiveNote(String(e));
    }
  }

  // Hotkeys while ScenarioViewer is open: Ctrl+D duplicate, Delete remove, Ctrl+Shift+C/V transform copy/paste.
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      const el = document.activeElement;
      if (el && ["INPUT", "TEXTAREA", "SELECT"].includes(el.tagName)) return;
      if (e.ctrlKey && !e.shiftKey && e.key.toLowerCase() === "d") {
        if (selected.kind === "placement") {
          e.preventDefault();
          void onDuplicatePlacement();
        } else if (selected.kind === "spawn") {
          e.preventDefault();
          void onDuplicateSpawn();
        }
      } else if (e.key === "Delete") {
        if (selected.kind === "placement" || selected.kind === "spawn") {
          e.preventDefault();
          void onDeleteSelected();
        }
      } else if (e.ctrlKey && e.shiftKey && e.key.toLowerCase() === "c") {
        e.preventDefault();
        onCopyTransform();
      } else if (e.ctrlKey && e.shiftKey && e.key.toLowerCase() === "v") {
        e.preventDefault();
        void onPasteTransform();
      } else if (e.key === "Escape" && placing) {
        setPlacing(null);
      }
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  });

  async function onSnapToFloor() {
    const res = await api.viewportSnapSelectedToFloor(viewportId);
    if (res) {
      commitGizmoTransform(res);
      setRenderNonce((n) => n + 1);
    }
  }

  async function onDuplicateSpawn() {
    if (selected.kind !== "spawn") return;
    const sq = squadsRef.current[selected.squad];
    const pIdx = sq?.spawn_points.findIndex((p) => p.element === selected.point) ?? -1;
    if (!sq || pIdx < 0) return;
    const p = sq.spawn_points[pIdx];
    const list = `squads[${sq.element}].spawn points`;
    const yaw = p.facing[0];
    const position: [number, number, number] = [
      p.position[0] - Math.sin(yaw) * DUP_STEP,
      p.position[1] + Math.cos(yaw) * DUP_STEP,
      p.position[2],
    ];
    setSaving("duplicating…");
    try {
      await api.duplicateElement(scenarioIndex, list, p.element);
      for (const q of sq.spawn_points) if (q.element > p.element) q.element += 1;
      const copy: ScenarioSpawnPoint = { ...p, element: p.element + 1, name: "", position };
      sq.spawn_points.splice(pIdx + 1, 0, copy);
      setSquadsVersion((v) => v + 1);
      afterTagEdit();
      await writeBack([
        [`${list}[${copy.element}].position`, vec(position)],
        [`${list}[${copy.element}].name`, ""],
      ]);
      await api.viewportOpenScenario(viewportId, scenarioIndex);
      setSelected({ kind: "spawn", squad: selected.squad, point: copy.element });
      setRenderNonce((n) => n + 1);
    } catch (e) {
      setSaving(String(e));
    }
  }

  async function onSetCellCount(squadIdx: number, cellIdx: number, count: number) {
    const sq = squadsRef.current[squadIdx];
    const cell = sq?.cells[cellIdx];
    if (!sq || !cell || count < 0) return;
    const prev = cell.normal_count;
    cell.normal_count = count;
    setSquadsVersion((v) => v + 1);
    const ok = await writeBack([
      [`squads[${sq.element}].cells[${cellIdx}].normal diff count`, String(count)],
    ]);
    if (!ok) {
      cell.normal_count = prev;
      setSquadsVersion((v) => v + 1);
    }
  }

  async function onToggleNavmesh() {
    if (showNavmesh) {
      setShowNavmesh(false);
      return;
    }
    if (navStats) {
      setShowNavmesh(true);
      return;
    }
    setNavLoading(true);
    try {
      const stats = await api.viewportLoadNavmesh(viewportId, scenarioIndex);
      setNavStats(stats);
      setShowNavmesh(true);
      setRenderNonce((n) => n + 1);
    } catch (e) {
      setSaving(String(e));
    } finally {
      setNavLoading(false);
    }
  }

  async function onLoadCellBatch(pkgs: string[]) {
    if (pkgs.length === 0) return;
    setCellsBusy(true);
    try {
      const rep = await api.viewportLoadCells(viewportId, pkgs);
      setCellsNote(
        `+${rep.loaded_cells} cells, +${rep.placements_added.toLocaleString()} instances`,
      );
      const refreshed = await api.viewportListCells(viewportId, scenarioIndex);
      setCells(refreshed);
      setRenderNonce((n) => n + 1);
    } catch (e) {
      setCellsNote(String(e));
    } finally {
      setCellsBusy(false);
    }
  }

  async function onStreamNearCamera() {
    setCellsBusy(true);
    try {
      const rep = await api.viewportStreamAroundCamera(viewportId, 140, 24);
      setCellsNote(
        `streamed +${rep.loaded_cells} cells (+${rep.placements_added.toLocaleString()} meshes · ${rep.total_loaded_cells}/${rep.total_mission_cells})`,
      );
      const refreshed = await api.viewportListCells(viewportId, scenarioIndex);
      setCells(refreshed);
      setRenderNonce((n) => n + 1);
    } catch (e) {
      setCellsNote(String(e));
    } finally {
      setCellsBusy(false);
    }
  }

  async function onUnloadCell(cellId: string) {
    await api.viewportUnloadCell(viewportId, cellId);
    setCells((prev) => prev.map((c) => (c.id === cellId ? { ...c, loaded: false } : c)));
    setRenderNonce((n) => n + 1);
  }

  async function onCameraToPlayer() {
    try {
      await api.liveSyncCamera(viewportId, 0);
      setRenderNonce((n) => n + 1);
    } catch (e) {
      setLiveNote(String(e));
    }
  }

  async function onMoveSelectedToPlayer() {
    if (selected.kind !== "placement" && selected.kind !== "spawn") return;
    try {
      const player = await api.livePlayerPose(0);
      if (!player.position) {
        setLiveNote("player position unavailable");
        return;
      }
      const res = await api.viewportGizmo(viewportId, {
        op: "set_selected_transform",
        position: player.position,
        rotation: null,
        scale: null,
      });
      if (res) {
        commitGizmoTransform(res);
        setRenderNonce((n) => n + 1);
      }
    } catch (e) {
      setLiveNote(String(e));
    }
  }

  async function onExportLevel() {
    const dest = await openDialog({ directory: true, title: "Folder for the level's .glb files" });
    if (!dest || Array.isArray(dest)) return;
    setExporting("exporting level geometry…");
    const summary = await exportLevel(dest, false, false);
    if (!summary) {
      setExporting(null);
      return;
    }
    const mb = (summary.bytes / 1_048_576).toFixed(0);
    setExporting(
      `wrote ${summary.files} of ${summary.cells} cells, ${summary.placements.toLocaleString()} placements, ${mb} MB`,
    );
  }

  async function onScreenshot() {
    const dest = await save({
      defaultPath: `${openReport.mission}-sapien.png`,
      filters: [{ name: "PNG image", extensions: ["png"] }],
    });
    if (!dest) return;
    await api.viewportScreenshot(viewportId, dest, 1920, 1080);
    setSaving(`saved ${dest.split(/[\\/]/).pop()}`);
  }

  const toggleLayer = (name: string) => {
    setHidden((prev) => {
      const next = new Set(prev);
      if (next.has(name)) next.delete(name);
      else next.add(name);
      return next;
    });
  };

  const categoryToggles: [string, string][] = useMemo(() => {
    const rows: [string, string][] = [];
    for (const c of curLayout.categories) {
      if (c.placements.length > 0) rows.push([c.block, BLOCK_LABELS[c.block] ?? c.block]);
    }
    if (curLayout.squads.length > 0) rows.push(["spawns", "spawns"]);
    if (curLayout.player_starts.length > 0) rows.push(["player starts", "player starts"]);
    if (curLayout.trigger_volumes.length > 0) rows.push(["trigger volumes", "triggers"]);
    rows.push(["invisible structure", "invisible"]);
    return rows;
  }, [curLayout]);

  const paletteCategories = useMemo(
    () =>
      curLayout.categories
        .map((c, idx) => ({ idx, block: c.block, palette: c.palette }))
        .filter((c) => c.palette.length > 0),
    [curLayout],
  );

  const triggerInfo = useMemo(() => {
    if (selected.kind !== "trigger_volume") return null;
    const tv = curLayout.trigger_volumes[selected.index];
    return tv ? { index: selected.index, tv } : null;
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [selected, curLayout, layoutVersion]);

  const spawnInfo = useMemo(() => {
    if (selected.kind !== "spawn") return null;
    const squad = squadsRef.current[selected.squad];
    const point = squad?.spawn_points.find((p) => p.element === selected.point);
    if (!squad || !point) return null;
    const cell = point.cell >= 0 ? squad.cells[point.cell] : undefined;
    const cellPoints = squad.spawn_points.filter((p) => p.cell === point.cell).length;
    return {
      squad,
      point,
      cell,
      cellPoints,
      full: squad.spawn_points.length >= SPAWN_POINTS_MAX,
    };
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [selected, squadsVersion]);

  const selectedInfo = useMemo(() => {
    if (selected.kind !== "placement") return null;
    const cat = curLayout.categories[selected.category];
    const p = cat?.placements.find((x) => x.element === selected.element);
    if (!cat || !p) return null;
    const palette = p.palette >= 0 ? cat.palette[p.palette] : undefined;
    const name = p.name >= 0 ? curLayout.object_names[p.name] : undefined;
    return { cat, p, palette, name };
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [selected, curLayout, layoutVersion]);

  const selectedLive = useMemo(() => {
    if (selected.kind !== "live_entity" || !liveSnap) return null;
    return liveSnap.objects[selected.index] ?? null;
  }, [selected, liveSnap]);

  const filteredCells = useMemo(() => {
    const q = cellFilter.trim().toLowerCase();
    return cells.filter(
      (c) => !q || c.id.toLowerCase().includes(q) || c.package.toLowerCase().includes(q),
    );
  }, [cells, cellFilter]);

  const loadedCount = cells.filter((c) => c.loaded).length;

  return (
    <div className="flex min-h-0 flex-1 flex-col">
      {/* Row 1: Sapien Render Mode, Camera Mode, Transform Gizmo, Actions */}
      <div className="flex flex-wrap items-center gap-1.5 border-b border-border-subtle px-3 py-1.5">
        <span className="font-mono text-[10px] uppercase tracking-wider text-text-dim">view:</span>
        {(["hybrid", "visuals", "collision", "wireframe"] as const).map((m) => (
          <ChipButton
            key={m}
            active={renderMode === m}
            onClick={() => setRenderMode(m)}
            label={m}
          />
        ))}
        <span className="mx-1 h-4 w-px bg-border-subtle" />
        <span className="font-mono text-[10px] uppercase tracking-wider text-text-dim">cam:</span>
        {(["orbit", "fly", "walk"] as const).map((cm) => (
          <ChipButton
            key={cm}
            active={cameraMode === cm}
            onClick={() => {
              setCameraMode(cm);
              void api
                .viewportCameraInput(viewportId, { op: "set_mode", mode: cm })
                .then((c) => {
                  setCamInfo(c);
                  setRenderNonce((n) => n + 1);
                });
            }}
            label={cm === "fly" ? "fly (WASD)" : cm === "walk" ? "walk (MC)" : "orbit"}
          />
        ))}
        <ChipButton
          active={false}
          onClick={() =>
            void api
              .viewportCameraInput(viewportId, { op: "frame_scene" })
              .then(() => setRenderNonce((n) => n + 1))
          }
          label="frame"
        />
        <span className="mx-1 h-4 w-px bg-border-subtle" />
        <ChipButton active={gizmoMode === "translate"} onClick={() => setGizmoMode("translate")} label="move" />
        <ChipButton active={gizmoMode === "rotate"} onClick={() => setGizmoMode("rotate")} label="rotate" />
        <ChipButton active={gizmoMode === "scale"} onClick={() => setGizmoMode("scale")} label="scale" />
        <ChipButton
          active={paletteDrawer}
          onClick={() => {
            setPaletteDrawer((v) => !v);
            if (paletteDrawer) setPlacing(null);
          }}
          label={placing ? `place: ${tagName(placing.label)}` : "palette"}
        />
        <button
          type="button"
          disabled={selected.kind !== "placement" && selected.kind !== "spawn" && selected.kind !== "trigger_volume"}
          onClick={() => void onSnapToFloor()}
          title="Snap selected placement, spawn, or trigger onto the SBSP floor directly underneath"
          className="border border-border-subtle px-1.5 py-0.5 font-mono text-[10px] text-text-secondary hover:bg-surface-hover hover:text-mjolnir-gold disabled:opacity-35"
        >
          snap floor
        </button>
        <span className="mx-1 h-4 w-px bg-border-subtle" />
        <ChipButton
          active={showNavmesh}
          onClick={() => void onToggleNavmesh()}
          label={navLoading ? "navmesh…" : navStats ? `navmesh (${navStats.sectors.toLocaleString()})` : "AI navmesh"}
        />
        <ChipButton
          active={cellsDrawer}
          onClick={() => setCellsDrawer((v) => !v)}
          label={`UE cells (${loadedCount}/${cells.length})`}
        />
        <button
          type="button"
          disabled={cellsBusy}
          onClick={() => void onStreamNearCamera()}
          title="Load closest World Partition cells around the active camera"
          className="border border-border-subtle px-1.5 py-0.5 font-mono text-[10px] text-text-secondary hover:bg-surface-hover hover:text-mjolnir-gold disabled:opacity-40"
        >
          {cellsBusy ? "streaming…" : "stream near cam"}
        </button>
        <ChipButton active={shadowsEnabled} onClick={() => setShadowsEnabled((v) => !v)} label="shadows" />
        <ChipButton active={bloomEnabled} onClick={() => setBloomEnabled((v) => !v)} label="bloom" />
        <ChipButton active={skyFogEnabled} onClick={() => setSkyFogEnabled((v) => !v)} label="sky/fog" />
        <select
          value={sunPreset}
          onChange={(e) => setSunPreset(e.target.value as typeof sunPreset)}
          title="Lighting mood preset"
          className="border border-border-subtle bg-surface-card px-1.5 py-0.5 font-mono text-[10px] text-text-secondary outline-none focus:border-mjolnir-gold"
        >
          <option value="mission">sun: mission</option>
          <option value="noon">sun: noon</option>
          <option value="sunset">sun: sunset</option>
          <option value="night">sun: night</option>
        </select>
        <ChipButton
          active={liveGodView}
          onClick={() => setLiveGodView((v) => !v)}
          label="live god view"
        />
        <button
          type="button"
          onClick={() => void onScreenshot()}
          className="ml-auto border border-border-subtle px-1.5 py-0.5 font-mono text-[10px] text-text-dim hover:bg-surface-hover hover:text-mjolnir-gold"
        >
          screenshot…
        </button>
        <button
          type="button"
          onClick={onExportLevel}
          className="border border-border-subtle px-1.5 py-0.5 font-mono text-[10px] text-text-dim hover:bg-surface-hover"
        >
          export .glb…
        </button>
      </div>

      {/* Row 2: Layer & Category Toggles + Status */}
      <div className="flex flex-wrap items-center gap-1.5 border-b border-border-subtle bg-surface-secondary/40 px-3 py-1">
        {categoryToggles.map(([name, label]) => (
          <ChipButton
            key={name}
            active={!hidden.has(name)}
            onClick={() => toggleLayer(name)}
            label={label}
          />
        ))}
        {exporting && <span className="ml-2 font-mono text-[10px] text-accent-blue">{exporting}</span>}
        {saving && <span className="ml-auto font-mono text-[10px] text-mjolnir-gold">{saving}</span>}
        {!saving && camInfo && (
          <span className="ml-auto font-mono text-[10px] text-text-dim">
            cam ({camInfo.position.map((v) => v.toFixed(1)).join(", ")})
          </span>
        )}
      </div>

      {/* Optional Live Simulation Control Bar */}
      {liveGodView && (
        <div className="flex flex-wrap items-center gap-2 border-b border-accent-green/30 bg-accent-green/5 px-3 py-1.5 font-mono text-[10px]">
          <span className="uppercase tracking-wider text-accent-green">god view:</span>
          <span className="text-text-secondary">{liveNote ?? "connecting…"}</span>
          {liveSnap?.in_mission && (
            <>
              <button
                type="button"
                onClick={() => void onCameraToPlayer()}
                className="border border-accent-green/50 px-1.5 py-0.5 text-accent-green hover:bg-accent-green/10"
              >
                camera → player
              </button>
              <button
                type="button"
                disabled={selected.kind !== "placement" && selected.kind !== "spawn"}
                onClick={() => void onMoveSelectedToPlayer()}
                className="border border-border-subtle px-1.5 py-0.5 text-text-secondary hover:bg-surface-hover disabled:opacity-35"
              >
                move selected → player
              </button>
              <button
                type="button"
                disabled={!rayHit}
                onClick={() => rayHit && void onTeleportPlayer(rayHit.position)}
                title="Teleport live player biped in running game to last raycast hit (Shift+click)"
                className="border border-mjolnir-gold/50 px-1.5 py-0.5 text-mjolnir-gold hover:bg-mjolnir-gold/10 disabled:opacity-35"
              >
                teleport player → hit
              </button>
              <button
                type="button"
                disabled={!selectedInfo && !spawnInfo && !triggerInfo}
                onClick={() => {
                  const p =
                    selectedInfo?.p.position ?? spawnInfo?.point.position ?? triggerInfo?.tv.position;
                  if (p) void onTeleportPlayer(p);
                }}
                className="border border-mjolnir-gold/50 px-1.5 py-0.5 text-mjolnir-gold hover:bg-mjolnir-gold/10 disabled:opacity-35"
              >
                teleport player → selected
              </button>
            </>
          )}
        </div>
      )}

      {/* Main Viewport + Optional Side Drawers */}
      <div className="relative flex min-h-0 flex-1">
        {paletteDrawer && (
          <div className="flex w-64 shrink-0 flex-col border-r border-border-subtle bg-surface-secondary font-mono text-[10px]">
            <div className="flex items-center justify-between border-b border-border-subtle px-3 py-2">
              <span className="uppercase tracking-wider text-mjolnir-gold">
                Palette Brush
              </span>
              <button
                type="button"
                onClick={() => {
                  setPaletteDrawer(false);
                  setPlacing(null);
                }}
                className="text-text-dim hover:text-text-primary"
              >
                ×
              </button>
            </div>
            <div className="flex items-center justify-between border-b border-border-subtle px-3 py-1.5 text-text-secondary">
              <label className="flex cursor-pointer items-center gap-1.5">
                <input
                  type="checkbox"
                  checked={alignToNormal}
                  onChange={(e) => setAlignToNormal(e.target.checked)}
                />
                align to normal
              </label>
              {placing && (
                <button
                  type="button"
                  onClick={() => setPlacing(null)}
                  className="text-accent-red hover:underline"
                >
                  stop placing
                </button>
              )}
            </div>
            <div className="min-h-0 flex-1 overflow-y-auto p-1.5">
              {paletteCategories.map((cat) => (
                <div key={cat.block} className="mb-2">
                  <div className="px-1.5 py-0.5 text-[9px] uppercase tracking-wider text-text-dim">
                    {BLOCK_LABELS[cat.block] ?? cat.block} ({cat.palette.length})
                  </div>
                  {cat.palette.map((entry, pIdx) => {
                    const active =
                      placing?.categoryIdx === cat.idx && placing.paletteIdx === pIdx;
                    return (
                      <button
                        key={`${cat.block}-${pIdx}`}
                        type="button"
                        onClick={() =>
                          setPlacing(
                            active
                              ? null
                              : {
                                  categoryIdx: cat.idx,
                                  block: cat.block,
                                  paletteIdx: pIdx,
                                  label: entry || `#${pIdx}`,
                                },
                          )
                        }
                        title={entry}
                        className={`block w-full truncate px-2 py-0.5 text-left ${
                          active
                            ? "bg-mjolnir-gold/20 text-mjolnir-gold"
                            : "text-text-secondary hover:bg-surface-hover"
                        }`}
                      >
                        {tagName(entry || `#${pIdx}`)}
                      </button>
                    );
                  })}
                </div>
              ))}
            </div>
          </div>
        )}
        <div className="relative min-h-0 flex-1">
          <RustViewport
            viewportId={viewportId}
            renderNonce={renderNonce}
            cameraMode={cameraMode}
            gizmoEnabled={
              selected.kind === "placement" ||
              selected.kind === "spawn" ||
              selected.kind === "trigger_volume"
            }
            placeMode={placing !== null}
            onPlaceClick={(hit) => void onPlaceAtHit(hit)}
            onPick={(target) => {
              if (target.kind !== "gizmo_axis") setSelected(target);
            }}
            onGizmoTransform={(res, phase) => {
              if (phase === "end") commitGizmoTransform(res);
            }}
            onRayHit={(hit) => setRayHit(hit)}
            onCameraMove={setCamInfo}
          />

          {/* Selection HUD */}
          {selectedInfo && (
            <div className="absolute right-2 top-2 w-72 border border-border-subtle bg-surface-primary/90 p-2 font-mono text-[10px]">
              <p className="text-mjolnir-gold">
                {selectedInfo.cat.block}[{selectedInfo.p.element}]
              </p>
              {selectedInfo.name && <p className="text-text-secondary">name: {selectedInfo.name}</p>}
              {selectedInfo.palette && (
                <p className="truncate text-text-secondary" title={selectedInfo.palette}>
                  {selectedInfo.palette}
                </p>
              )}
              <p className="mt-1 text-text-dim">
                pos: ({selectedInfo.p.position.map((v) => v.toFixed(2)).join(", ")})
              </p>
              <div className="mt-1.5 flex flex-wrap gap-1">
                <button
                  type="button"
                  onClick={() => void onDuplicatePlacement()}
                  className="border border-border-subtle px-1.5 py-0.5 text-text-secondary hover:bg-surface-hover hover:text-mjolnir-gold"
                >
                  dup (Ctrl+D)
                </button>
                <button
                  type="button"
                  onClick={onCopyTransform}
                  className="border border-border-subtle px-1.5 py-0.5 text-text-secondary hover:bg-surface-hover"
                >
                  copy xform
                </button>
                <button
                  type="button"
                  disabled={!copiedTransform}
                  onClick={() => void onPasteTransform()}
                  className="border border-border-subtle px-1.5 py-0.5 text-text-secondary hover:bg-surface-hover disabled:opacity-40"
                >
                  paste xform
                </button>
                <button
                  type="button"
                  onClick={() => void onDeleteSelected()}
                  className="border border-accent-red/40 px-1.5 py-0.5 text-accent-red hover:bg-accent-red/10"
                >
                  del
                </button>
              </div>
              <p className="mt-1 text-text-dim">
                drag gizmo axes or press snap floor; edits autosave
              </p>
            </div>
          )}

          {triggerInfo && (
            <div className="absolute right-2 top-2 w-80 border border-mjolnir-gold/50 bg-surface-primary/90 p-2 font-mono text-[10px]">
              <p className="text-mjolnir-gold">
                trigger volumes[{triggerInfo.index}] — {triggerInfo.tv.name || "unnamed"}
              </p>
              <p className="mt-1 text-text-dim">
                pos: ({triggerInfo.tv.position.map((v) => v.toFixed(2)).join(", ")})
              </p>
              <div className="mt-1 grid grid-cols-3 gap-1">
                {(["X", "Y", "Z"] as const).map((axis, k) => (
                  <label key={axis} className="flex flex-col text-text-dim">
                    <span>ext {axis}</span>
                    <input
                      type="number"
                      step={0.5}
                      min={0.1}
                      value={Number(triggerInfo.tv.extents[k].toFixed(2))}
                      onChange={(e) => {
                        const val = Math.max(0.1, Number(e.target.value) || 0.1);
                        const nextExt: [number, number, number] = [...triggerInfo.tv.extents] as [
                          number,
                          number,
                          number,
                        ];
                        nextExt[k] = val;
                        const center = triggerWorldCenter(
                          triggerInfo.tv.position,
                          triggerInfo.tv.forward,
                          triggerInfo.tv.up,
                          nextExt,
                        );
                        void api
                          .viewportGizmo(viewportId, {
                            op: "set_selected_transform",
                            position: center,
                            rotation: null,
                            scale: null,
                            extents: nextExt,
                          })
                          .then((res) => {
                            if (res) {
                              commitGizmoTransform(res);
                              setRenderNonce((n) => n + 1);
                            }
                          });
                      }}
                      className="border border-border-subtle bg-surface-card px-1 py-0.5 text-text-primary"
                    />
                  </label>
                ))}
              </div>
              <p className="mt-1 text-text-dim">
                Use move / rotate / scale gizmo to adjust volume in 3D
              </p>
            </div>
          )}

          {selected.kind === "spawn" && spawnInfo && (
            <div className="absolute right-2 top-2 w-80 border border-border-subtle bg-surface-primary/90 p-2 font-mono text-[10px]">
              <p className="text-mjolnir-gold">
                squads[{spawnInfo.squad.element}].spawn points[{spawnInfo.point.element}]
              </p>
              <p className="truncate text-text-secondary" title={spawnInfo.squad.name}>
                squad: {spawnInfo.squad.name || <em>unnamed</em>}
              </p>
              {spawnInfo.point.name && (
                <p className="truncate text-text-secondary">point: {spawnInfo.point.name}</p>
              )}
              {spawnInfo.cell ? (
                <div className="mt-1 flex items-center gap-1.5 text-text-secondary">
                  <span className="min-w-0 truncate" title={spawnInfo.cell.name}>
                    cell {spawnInfo.cell.name || spawnInfo.point.cell}:
                  </span>
                  <button
                    type="button"
                    className="border border-border-subtle px-1 hover:bg-surface-hover disabled:opacity-40"
                    disabled={spawnInfo.cell.normal_count <= 0}
                    onClick={() =>
                      void onSetCellCount(
                        selected.squad,
                        spawnInfo.point.cell,
                        spawnInfo.cell!.normal_count - 1,
                      )
                    }
                  >
                    −
                  </button>
                  <span className="text-text-primary">{spawnInfo.cell.normal_count}</span>
                  <button
                    type="button"
                    className="border border-border-subtle px-1 hover:bg-surface-hover"
                    onClick={() =>
                      void onSetCellCount(
                        selected.squad,
                        spawnInfo.point.cell,
                        spawnInfo.cell!.normal_count + 1,
                      )
                    }
                  >
                    +
                  </button>
                  <span className="text-text-dim">
                    actors · {spawnInfo.cellPoints} pt{spawnInfo.cellPoints === 1 ? "" : "s"}
                  </span>
                </div>
              ) : (
                <p className="mt-1 text-text-dim">no designer cell</p>
              )}
              {spawnInfo.cell && <CellContents cell={spawnInfo.cell} point={spawnInfo.point} />}
              <div className="mt-1.5 flex items-center gap-2">
                <button
                  type="button"
                  className="border border-border-subtle px-1.5 py-0.5 text-text-secondary hover:bg-surface-hover hover:text-mjolnir-gold disabled:opacity-40"
                  disabled={spawnInfo.full}
                  onClick={() => void onDuplicateSpawn()}
                >
                  dup
                </button>
                <span className="text-text-dim">drag gizmo · rotate turns facing</span>
              </div>
            </div>
          )}

          {selectedLive && (
            <div className="absolute right-2 top-2 w-72 border border-accent-green/40 bg-surface-primary/90 p-2 font-mono text-[10px]">
              <p className="text-accent-green">
                live {selectedLive.kind} #{selectedLive.index} {selectedLive.is_player ? "(PLAYER)" : ""}
              </p>
              <p className="truncate text-text-secondary" title={selectedLive.tag_path}>
                {selectedLive.tag_path}
              </p>
              <p className="mt-1 text-text-dim">
                pos: ({selectedLive.position.map((v) => v.toFixed(2)).join(", ")})
              </p>
              {selectedLive.health !== null && (
                <p className="text-text-secondary">health: {(selectedLive.health * 100).toFixed(0)}%</p>
              )}
              {rayHit && (
                <button
                  type="button"
                  onClick={() => void onMoveLiveEntity(selectedLive.handle, rayHit.position)}
                  className="mt-1.5 border border-accent-green/50 px-1.5 py-0.5 text-accent-green hover:bg-accent-green/10"
                >
                  move entity → ray hit
                </button>
              )}
            </div>
          )}

          {rayHit && (
            <div className="absolute bottom-8 left-2 border border-accent-blue/40 bg-surface-primary/90 px-2 py-1 font-mono text-[10px] text-text-secondary">
              <span className="text-accent-blue">raytest ({rayHit.source}): </span>
              pos ({rayHit.position.map((v) => v.toFixed(2)).join(", ")}) · mat {rayHit.material} · surf{" "}
              {rayHit.surface}
            </div>
          )}

          {showNavmesh && navStats && (
            <div className="absolute bottom-8 right-2 border border-accent-blue/40 bg-surface-primary/90 px-2 py-1 font-mono text-[10px] text-text-dim">
              navmesh ({navStats.source}): {navStats.sectors.toLocaleString()} sectors ·{" "}
              {navStats.links.toLocaleString()} links · {navStats.components} components
            </div>
          )}

          <p className="pointer-events-none absolute bottom-2 left-2 font-mono text-[10px] text-text-dim">
            click: pick · drag: orbit · middle/Alt+drag: pan · right-click: focus · Shift+click: raytest · WASD/QE (click viewport first): fly/walk
          </p>
        </div>

        {/* World Partition Unreal Cell Streamer Drawer */}
        {cellsDrawer && (
          <div className="flex w-72 shrink-0 flex-col border-l border-border-subtle bg-surface-secondary">
            <div className="flex items-center justify-between border-b border-border-subtle px-3 py-2 font-mono text-[10px]">
              <span className="uppercase tracking-wider text-mjolnir-gold">
                Unreal World Cells ({loadedCount}/{cells.length})
              </span>
              <button
                type="button"
                onClick={() => setCellsDrawer(false)}
                className="text-text-dim hover:text-text-primary"
              >
                ×
              </button>
            </div>
            <div className="flex flex-col gap-1.5 border-b border-border-subtle p-2 font-mono text-[10px]">
              <input
                value={cellFilter}
                onChange={(e) => setCellFilter(e.target.value)}
                placeholder="Filter cell ID…"
                className="border border-border-subtle bg-surface-card px-2 py-1 text-text-primary outline-none focus:border-mjolnir-gold"
              />
              <div className="flex gap-1.5">
                <button
                  type="button"
                  disabled={cellsBusy}
                  onClick={() =>
                    void onLoadCellBatch(
                      filteredCells
                        .filter((c) => !c.loaded)
                        .slice(0, 30)
                        .map((c) => c.package),
                    )
                  }
                  className="flex-1 border border-mjolnir-gold/60 bg-mjolnir-gold/10 py-1 text-mjolnir-gold hover:bg-mjolnir-gold/20 disabled:opacity-40"
                >
                  {cellsBusy ? "streaming…" : "stream +30 cells"}
                </button>
                <button
                  type="button"
                  disabled={cellsBusy}
                  onClick={() =>
                    void onLoadCellBatch(
                      filteredCells
                        .filter((c) => !c.loaded)
                        .slice(0, 100)
                        .map((c) => c.package),
                    )
                  }
                  className="border border-border-subtle px-2 py-1 text-text-secondary hover:bg-surface-hover disabled:opacity-40"
                >
                  +100
                </button>
              </div>
              {cellsNote && <span className="text-accent-green">{cellsNote}</span>}
            </div>
            <div className="min-h-0 flex-1 overflow-y-auto font-mono text-[10px]">
              {filteredCells.slice(0, 300).map((c) => (
                <div
                  key={c.package}
                  className="flex items-center gap-2 border-b border-border-subtle/50 px-2 py-1"
                >
                  <span
                    className={`min-w-0 flex-1 truncate ${c.loaded ? "text-mjolnir-gold" : "text-text-dim"}`}
                    title={c.package}
                  >
                    {c.id}
                  </span>
                  {c.loaded ? (
                    <button
                      type="button"
                      onClick={() => void onUnloadCell(c.id)}
                      className="text-text-dim hover:text-accent-red"
                    >
                      unload
                    </button>
                  ) : (
                    <button
                      type="button"
                      disabled={cellsBusy}
                      onClick={() => void onLoadCellBatch([c.package])}
                      className="text-accent-blue hover:underline disabled:opacity-40"
                    >
                      load
                    </button>
                  )}
                </div>
              ))}
            </div>
          </div>
        )}
      </div>
    </div>
  );
}

function ChipButton({
  active,
  onClick,
  label,
}: {
  active: boolean;
  onClick: () => void;
  label: string;
}) {
  return (
    <button
      type="button"
      onClick={onClick}
      aria-pressed={active}
      className={`border px-1.5 py-0.5 font-mono text-[10px] ${
        active
          ? "border-mjolnir-gold/60 bg-mjolnir-gold/10 text-mjolnir-gold"
          : "border-border-subtle text-text-dim hover:bg-surface-hover"
      }`}
    >
      {label}
    </button>
  );
}

function fmt(v: number): string {
  return Number.isFinite(v) ? v.toFixed(6) : "0";
}

function tagName(path: string): string {
  return path.split(/[\\/]/).pop() || path;
}

function describeChoices(choices: ScenarioCellChoice[]): string | null {
  const named = choices.filter((c) => c.path !== "");
  if (named.length === 0) return null;
  if (named.length === 1) return tagName(named[0].path);
  const total = named.reduce((n, c) => n + Math.max(c.chance, 0), 0);
  return named
    .map((c) =>
      total > 0
        ? `${tagName(c.path)} ${Math.round((Math.max(c.chance, 0) / total) * 100)}%`
        : tagName(c.path),
    )
    .join(" · ");
}

function CellContents({ cell, point }: { cell: ScenarioSquadCell; point: ScenarioSpawnPoint }) {
  const rows: [string, string | null, string?][] = [
    ["actor", describeChoices(cell.characters), point.character],
    ["weapon", describeChoices(cell.weapons), point.weapon],
    ["secondary", describeChoices(cell.secondary_weapons)],
    ["equipment", describeChoices(cell.equipment)],
    ["vehicle", cell.vehicle ? tagName(cell.vehicle) : null, point.vehicle],
  ];
  return (
    <div className="mt-1 border-l border-border-subtle pl-2 text-text-secondary">
      {rows.map(([label, value, override]) =>
        value || override ? (
          <p key={label} className="truncate" title={value ?? undefined}>
            <span className="text-text-dim">{label}: </span>
            {override ? (
              <>
                {tagName(override)}
                <span className="text-text-dim"> (this point{value ? `; cell: ${value}` : ""})</span>
              </>
            ) : (
              value
            )}
          </p>
        ) : null,
      )}
      {cell.upgrade && cell.upgrade !== "normal" && (
        <p>
          <span className="text-text-dim">upgrade: </span>
          {cell.upgrade}
        </p>
      )}
    </div>
  );
}

function vec(v: [number, number, number]): string {
  return `(${fmt(v[0])}, ${fmt(v[1])}, ${fmt(v[2])})`;
}

function norm3(v: [number, number, number]): [number, number, number] {
  const l = Math.hypot(v[0], v[1], v[2]) || 1;
  return [v[0] / l, v[1] / l, v[2] / l];
}

function cross3(a: [number, number, number], b: [number, number, number]): [number, number, number] {
  return [
    a[1] * b[2] - a[2] * b[1],
    a[2] * b[0] - a[0] * b[2],
    a[0] * b[1] - a[1] * b[0],
  ];
}

function triggerWorldCenter(
  pos: [number, number, number],
  forward: [number, number, number],
  up: [number, number, number],
  extents: [number, number, number],
): [number, number, number] {
  const fwd = norm3(forward);
  const upN = norm3(up);
  const left = norm3(cross3(upN, fwd));
  const upO = norm3(cross3(fwd, left));
  return [
    pos[0] + fwd[0] * (extents[0] * 0.5) + left[0] * (extents[1] * 0.5) + upO[0] * (extents[2] * 0.5),
    pos[1] + fwd[1] * (extents[0] * 0.5) + left[1] * (extents[1] * 0.5) + upO[1] * (extents[2] * 0.5),
    pos[2] + fwd[2] * (extents[0] * 0.5) + left[2] * (extents[1] * 0.5) + upO[2] * (extents[2] * 0.5),
  ];
}
