import { useCallback, useEffect, useRef, type ReactNode } from "react";
import {
  api,
  decodeViewportFrame,
  type CameraView,
  type GizmoAxis,
  type GizmoTransformResult,
  type PickTarget,
  type RayHit,
  type ViewportCameraMode,
} from "../lib/api";

type Props = {
  viewportId: string;
  /** Increment whenever the caller mutates the Rust-side scene, camera, or options. */
  renderNonce: number;
  cameraMode?: ViewportCameraMode;
  gizmoEnabled?: boolean;
  placeMode?: boolean;
  onPlaceClick?: (hit: RayHit) => void;
  onPick?: (target: PickTarget, mods: { shiftKey: boolean; altKey: boolean }) => void;
  onGizmoTransform?: (res: GizmoTransformResult, phase: "drag" | "end") => void;
  onRayHit?: (hit: RayHit | null) => void;
  onCameraMove?: (cam: CameraView) => void;
  className?: string;
  children?: ReactNode;
};

/**
 * Interactive `<canvas>` backed by the pure-Rust `blam-viewport` (`wgpu`) offscreen
 * renderer. Streams binary `[u32 w][u32 h][RGBA8]` frames over Tauri IPC with
 * coalesced scheduling, GPU picking, 3D gizmo drag, and Orbit / Fly / Walk input.
 */
export function RustViewport({
  viewportId,
  renderNonce,
  cameraMode = "orbit",
  gizmoEnabled = false,
  placeMode = false,
  onPlaceClick,
  onPick,
  onGizmoTransform,
  onRayHit,
  onCameraMove,
  className = "",
  children,
}: Props) {
  const containerRef = useRef<HTMLDivElement>(null);
  const canvasRef = useRef<HTMLCanvasElement>(null);
  const sizeRef = useRef<{ w: number; h: number }>({ w: 800, h: 480 });

  const inFlightRef = useRef(false);
  const dirtyRef = useRef(false);
  const destroyedRef = useRef(false);

  const scheduleRender = useCallback(() => {
    if (destroyedRef.current) return;
    if (inFlightRef.current) {
      dirtyRef.current = true;
      return;
    }
    const { w, h } = sizeRef.current;
    if (w < 4 || h < 4) return;
    inFlightRef.current = true;
    dirtyRef.current = false;

    void api
      .viewportRender(viewportId, w, h)
      .then((buf) => {
        if (destroyedRef.current) return;
        const { width, height, rgba } = decodeViewportFrame(buf);
        const canvas = canvasRef.current;
        if (canvas && width > 0 && height > 0) {
          if (canvas.width !== width) canvas.width = width;
          if (canvas.height !== height) canvas.height = height;
          const ctx = canvas.getContext("2d");
          if (ctx) {
            const img = new ImageData(new Uint8ClampedArray(rgba), width, height);
            ctx.putImageData(img, 0, 0);
          }
        }
      })
      .catch(() => {
        // Session may not be open yet during transition; next renderNonce will draw.
      })
      .finally(() => {
        inFlightRef.current = false;
        if (dirtyRef.current && !destroyedRef.current) {
          scheduleRender();
        }
      });
  }, [viewportId]);

  // Trigger render on external scene updates.
  useEffect(() => {
    destroyedRef.current = false;
    scheduleRender();
  }, [renderNonce, scheduleRender]);

  // Keep canvas dimensions locked to its container (capped nicely for crisp 60fps streaming).
  useEffect(() => {
    const el = containerRef.current;
    if (!el) return;
    const updateSize = () => {
      const rect = el.getBoundingClientRect();
      const w = Math.max(64, Math.min(1600, Math.round(rect.width)));
      const h = Math.max(64, Math.min(1000, Math.round(rect.height)));
      if (w !== sizeRef.current.w || h !== sizeRef.current.h) {
        sizeRef.current = { w, h };
        scheduleRender();
      }
    };
    updateSize();
    const ro = new ResizeObserver(updateSize);
    ro.observe(el);
    return () => ro.disconnect();
  }, [scheduleRender]);

  useEffect(() => {
    return () => {
      destroyedRef.current = true;
    };
  }, []);

  // Drag state.
  const dragRef = useRef<{
    kind: "none" | "orbit" | "pan" | "gizmo";
    lastX: number;
    lastY: number;
    downX: number;
    downY: number;
    moved: boolean;
    button: number;
    shiftKey: boolean;
    altKey: boolean;
  }>({
    kind: "none",
    lastX: 0,
    lastY: 0,
    downX: 0,
    downY: 0,
    moved: false,
    button: 0,
    shiftKey: false,
    altKey: false,
  });

  const lastHoverAtRef = useRef(0);
  const lastHoveredAxisRef = useRef<GizmoAxis | null>(null);
  const lastGizmoResultRef = useRef<GizmoTransformResult | null>(null);

  const localCoords = (clientX: number, clientY: number) => {
    const canvas = canvasRef.current;
    if (!canvas) return { px: 0, py: 0, w: sizeRef.current.w, h: sizeRef.current.h };
    const rect = canvas.getBoundingClientRect();
    const scaleX = sizeRef.current.w / Math.max(1, rect.width);
    const scaleY = sizeRef.current.h / Math.max(1, rect.height);
    return {
      px: Math.max(0, Math.min(sizeRef.current.w - 1, (clientX - rect.left) * scaleX)),
      py: Math.max(0, Math.min(sizeRef.current.h - 1, (clientY - rect.top) * scaleY)),
      w: sizeRef.current.w,
      h: sizeRef.current.h,
    };
  };

  async function onPointerDown(e: React.PointerEvent<HTMLCanvasElement>) {
    canvasRef.current?.focus();
    const { px, py, w, h } = localCoords(e.clientX, e.clientY);
    e.currentTarget.setPointerCapture(e.pointerId);

    if (e.button === 1 || (e.button === 0 && e.altKey)) {
      dragRef.current = {
        kind: "pan",
        lastX: e.clientX,
        lastY: e.clientY,
        downX: e.clientX,
        downY: e.clientY,
        moved: false,
        button: e.button,
        shiftKey: e.shiftKey,
        altKey: e.altKey,
      };
      return;
    }

    if (e.button === 0 && gizmoEnabled) {
      try {
        const hit = await api.viewportPick(viewportId, Math.round(px), Math.round(py), w, h);
        if (hit.kind === "gizmo_axis") {
          dragRef.current = {
            kind: "gizmo",
            lastX: e.clientX,
            lastY: e.clientY,
            downX: e.clientX,
            downY: e.clientY,
            moved: false,
            button: e.button,
            shiftKey: e.shiftKey,
            altKey: e.altKey,
          };
          lastGizmoResultRef.current = null;
          await api.viewportGizmo(viewportId, {
            op: "begin",
            axis: hit.axis,
            px,
            py,
            width: w,
            height: h,
          });
          scheduleRender();
          return;
        }
      } catch {
        // Ignore pick error while camera rotates.
      }
    }

    dragRef.current = {
      kind: e.button === 2 || e.button === 0 ? "orbit" : "none",
      lastX: e.clientX,
      lastY: e.clientY,
      downX: e.clientX,
      downY: e.clientY,
      moved: false,
      button: e.button,
      shiftKey: e.shiftKey,
      altKey: e.altKey,
    };
  }

  function onPointerMove(e: React.PointerEvent<HTMLCanvasElement>) {
    const d = dragRef.current;
    if (d.kind === "none") {
      if (gizmoEnabled && onPick) {
        const now = performance.now();
        if (now - lastHoverAtRef.current > 75) {
          lastHoverAtRef.current = now;
          const { px, py, w, h } = localCoords(e.clientX, e.clientY);
          void api
            .viewportPick(viewportId, Math.round(px), Math.round(py), w, h)
            .then((hit) => {
              const axis = hit.kind === "gizmo_axis" ? hit.axis : null;
              if (axis !== lastHoveredAxisRef.current) {
                lastHoveredAxisRef.current = axis;
                void api.viewportGizmo(viewportId, { op: "hover", axis }).then(scheduleRender);
              }
            })
            .catch(() => {});
        }
      }
      return;
    }

    const dx = e.clientX - d.lastX;
    const dy = e.clientY - d.lastY;
    d.lastX = e.clientX;
    d.lastY = e.clientY;
    if (Math.hypot(e.clientX - d.downX, e.clientY - d.downY) > 3) {
      d.moved = true;
    }

    if (d.kind === "gizmo") {
      const { px, py, w, h } = localCoords(e.clientX, e.clientY);
      void api
        .viewportGizmo(viewportId, { op: "update", px, py, width: w, height: h })
        .then((res) => {
          if (res) {
            lastGizmoResultRef.current = res;
            onGizmoTransform?.(res, "drag");
          }
          scheduleRender();
        });
    } else if (d.kind === "pan") {
      void api.viewportCameraInput(viewportId, { op: "pan", dx, dy }).then((cam) => {
        onCameraMove?.(cam);
        scheduleRender();
      });
    } else if (d.kind === "orbit") {
      void api.viewportCameraInput(viewportId, { op: "orbit", dx, dy }).then((cam) => {
        onCameraMove?.(cam);
        scheduleRender();
      });
    }
  }

  function onPointerUp(e: React.PointerEvent<HTMLCanvasElement>) {
    const d = dragRef.current;
    dragRef.current = { ...d, kind: "none" };
    if (e.currentTarget.hasPointerCapture(e.pointerId)) {
      e.currentTarget.releasePointerCapture(e.pointerId);
    }

    if (d.kind === "gizmo") {
      void api.viewportGizmo(viewportId, { op: "end" }).then((res) => {
        const finalRes = res ?? lastGizmoResultRef.current;
        if (finalRes) onGizmoTransform?.(finalRes, "end");
        lastGizmoResultRef.current = null;
        scheduleRender();
      });
      return;
    }

    if (!d.moved && d.button === 0) {
      const { px, py, w, h } = localCoords(e.clientX, e.clientY);
      if (placeMode && !d.shiftKey && onPlaceClick) {
        void api.viewportRaycastScreen(viewportId, px, py, w, h, false).then((hit) => {
          if (hit) onPlaceClick(hit);
          scheduleRender();
        });
        return;
      }
      if (d.shiftKey && onRayHit) {
        void api.viewportRaycastScreen(viewportId, px, py, w, h, false).then((hit) => {
          onRayHit(hit);
          scheduleRender();
        });
        return;
      }
      if (onPick) {
        void api
          .viewportPick(viewportId, Math.round(px), Math.round(py), w, h)
          .then((target) => {
            onPick(target, { shiftKey: d.shiftKey, altKey: d.altKey });
            scheduleRender();
          });
      }
    } else if (!d.moved && d.button === 2) {
      // Right-click focuses camera onto surface under cursor in Sapien style.
      const { px, py, w, h } = localCoords(e.clientX, e.clientY);
      void api
        .viewportCameraInput(viewportId, { op: "focus_screen", px, py, width: w, height: h })
        .then((cam) => {
          onCameraMove?.(cam);
          scheduleRender();
        });
    }
  }

  function onWheel(e: React.WheelEvent<HTMLCanvasElement>) {
    e.preventDefault();
    void api.viewportCameraInput(viewportId, { op: "zoom", delta: e.deltaY }).then((cam) => {
      onCameraMove?.(cam);
      scheduleRender();
    });
  }

  // WASD / QE / Shift keyboard Fly & Walk loop when canvas is focused.
  const keysRef = useRef<Set<string>>(new Set());
  useEffect(() => {
    let raf = 0;
    let last = performance.now();

    const step = (now: number) => {
      const dt = Math.min(0.1, (now - last) / 1000);
      last = now;
      const keys = keysRef.current;
      let fwd = 0;
      let rgt = 0;
      let up = 0;
      if (keys.has("KeyW") || keys.has("ArrowUp")) fwd += 1;
      if (keys.has("KeyS") || keys.has("ArrowDown")) fwd -= 1;
      if (keys.has("KeyD") || keys.has("ArrowRight")) rgt += 1;
      if (keys.has("KeyA") || keys.has("ArrowLeft")) rgt -= 1;
      if (keys.has("KeyE") || keys.has("Space")) up += 1;
      if (keys.has("KeyQ") || keys.has("ControlLeft")) up -= 1;

      if (fwd !== 0 || rgt !== 0 || up !== 0) {
        const boost = keys.has("ShiftLeft") || keys.has("ShiftRight");
        void api
          .viewportCameraInput(viewportId, {
            op: "fly",
            forward: fwd,
            right: rgt,
            up,
            boost,
            dt,
          })
          .then((cam) => {
            onCameraMove?.(cam);
            scheduleRender();
          });
      }
      if (keys.size > 0) {
        raf = requestAnimationFrame(step);
      } else {
        raf = 0;
      }
    };

    const ensureLoop = () => {
      if (raf === 0 && keysRef.current.size > 0) {
        last = performance.now();
        raf = requestAnimationFrame(step);
      }
    };

    const canvas = canvasRef.current;
    if (!canvas) return;
    const onKeyDown = (e: KeyboardEvent) => {
      if (["KeyW", "KeyA", "KeyS", "KeyD", "KeyQ", "KeyE", "ShiftLeft", "ShiftRight", "Space", "ArrowUp", "ArrowDown", "ArrowLeft", "ArrowRight"].includes(e.code)) {
        e.preventDefault();
        keysRef.current.add(e.code);
        ensureLoop();
      }
    };
    const onKeyUp = (e: KeyboardEvent) => {
      keysRef.current.delete(e.code);
    };
    const onBlur = () => {
      keysRef.current.clear();
    };
    canvas.addEventListener("keydown", onKeyDown);
    canvas.addEventListener("keyup", onKeyUp);
    canvas.addEventListener("blur", onBlur);
    return () => {
      if (raf) cancelAnimationFrame(raf);
      canvas.removeEventListener("keydown", onKeyDown);
      canvas.removeEventListener("keyup", onKeyUp);
      canvas.removeEventListener("blur", onBlur);
    };
  }, [viewportId, cameraMode, onCameraMove, scheduleRender]);

  return (
    <div ref={containerRef} className={`relative h-full w-full overflow-hidden bg-[#1a2029] ${className}`}>
      <canvas
        ref={canvasRef}
        tabIndex={0}
        onPointerDown={(e) => void onPointerDown(e)}
        onPointerMove={onPointerMove}
        onPointerUp={onPointerUp}
        onWheel={onWheel}
        onContextMenu={(e) => e.preventDefault()}
        className="h-full w-full cursor-crosshair outline-none"
      />
      {children}
    </div>
  );
}
