import { forwardRef, useEffect, useImperativeHandle, useRef } from "react";
import type { Office } from "./engine/office";
import { ROOMS, type RoomId, TILE, WORLD_H, WORLD_W } from "./engine/world";
import { type Camera, OfficeRenderer, type ViewState } from "./render";

export interface OfficeCanvasHandle {
  focusRoom: (room: RoomId) => void;
  focusAgent: (id: string) => void;
  zoom: (delta: 1 | -1) => void;
}

const WORLD_PX_W = WORLD_W * TILE;
const WORLD_PX_H = WORLD_H * TILE;
const MAX_SCALE = 6;

/**
 * The office viewport. Runs its render loop only while `running` (area visible and window not
 * hidden); while paused it redraws only when something on screen changes (hover, camera).
 */
export const OfficeCanvas = forwardRef<
  OfficeCanvasHandle,
  {
    office: Office;
    running: boolean;
    paused: boolean;
    selectedId: string | null;
    showNames: boolean;
    onSelect: (id: string | null) => void;
  }
>(function OfficeCanvas({ office, running, paused, selectedId, showNames, onSelect }, ref) {
  const containerRef = useRef<HTMLDivElement>(null);
  const canvasRef = useRef<HTMLCanvasElement>(null);
  const rendererRef = useRef<OfficeRenderer | null>(null);
  const cam = useRef<Camera & { manual: boolean }>({ x: 0, y: 0, scale: 2, manual: false });
  const target = useRef<{ x: number; y: number; t0: number; from: { x: number; y: number } } | null>(null);
  const view = useRef<ViewState>({ hoverId: null, selectedId, showNames });
  const dirty = useRef(true);
  const size = useRef({ w: 0, h: 0, dpr: 1 });

  view.current.selectedId = selectedId;
  view.current.showNames = showNames;
  dirty.current = true;

  if (!rendererRef.current) rendererRef.current = new OfficeRenderer(office);

  const clamp = () => {
    const c = cam.current;
    const vw = size.current.w / c.scale;
    const vh = size.current.h / c.scale;
    c.x = vw >= WORLD_PX_W ? (WORLD_PX_W - vw) / 2 : Math.max(0, Math.min(WORLD_PX_W - vw, c.x));
    c.y = vh >= WORLD_PX_H ? (WORLD_PX_H - vh) / 2 : Math.max(0, Math.min(WORLD_PX_H - vh, c.y));
  };

  const centerOn = (wx: number, wy: number, animate: boolean) => {
    const c = cam.current;
    const x = wx - size.current.w / c.scale / 2;
    const y = wy - size.current.h / c.scale / 2;
    if (animate) target.current = { x, y, t0: performance.now(), from: { x: c.x, y: c.y } };
    else {
      c.x = x;
      c.y = y;
      clamp();
    }
    dirty.current = true;
  };

  const fitScale = () => {
    const { w, h } = size.current;
    // Fill the width, but never so small that the art turns to mush.
    const byWidth = w / WORLD_PX_W;
    const byHeight = h / WORLD_PX_H;
    return Math.max(1, Math.min(MAX_SCALE, Math.round(Math.max(byWidth, byHeight * 0.9))));
  };

  useImperativeHandle(ref, () => ({
    focusRoom: (room) => {
      const r = ROOMS.find((x) => x.id === room);
      if (!r) return;
      cam.current.manual = true;
      centerOn(((r.x0 + r.x1 + 1) / 2) * TILE, ((r.y0 + r.y1 + 1) / 2) * TILE - 8, true);
    },
    focusAgent: (id) => {
      const a = office.agent(id);
      if (!a) return;
      cam.current.manual = true;
      centerOn(a.x, a.y - 12, true);
    },
    zoom: (delta) => zoomAt(delta, size.current.w / 2, size.current.h / 2),
  }));

  const zoomAt = (delta: 1 | -1, sx: number, sy: number) => {
    const c = cam.current;
    const next = Math.max(1, Math.min(MAX_SCALE, c.scale + delta));
    if (next === c.scale) return;
    const wx = c.x + sx / c.scale;
    const wy = c.y + sy / c.scale;
    c.scale = next;
    c.x = wx - sx / next;
    c.y = wy - sy / next;
    c.manual = true;
    target.current = null;
    clamp();
    dirty.current = true;
  };

  // Size the canvas to its container in device pixels.
  useEffect(() => {
    const el = containerRef.current;
    const canvas = canvasRef.current;
    if (!el || !canvas) return;
    const resize = () => {
      const dpr = window.devicePixelRatio || 1;
      const w = Math.max(1, Math.floor(el.clientWidth * dpr));
      const h = Math.max(1, Math.floor(el.clientHeight * dpr));
      canvas.width = w;
      canvas.height = h;
      const prev = size.current;
      const first = prev.w === 0;
      const c = cam.current;
      // What the user is looking at now, so a resize keeps it in the middle.
      const midX = c.x + prev.w / c.scale / 2;
      const midY = c.y + prev.h / c.scale / 2;
      size.current = { w, h, dpr };
      if (first || !c.manual) {
        c.scale = fitScale();
        // Start looking at the studio's desks.
        centerOn(10 * TILE, 12 * TILE, false);
      } else {
        c.x = midX - w / c.scale / 2;
        c.y = midY - h / c.scale / 2;
      }
      clamp();
      dirty.current = true;
    };
    const observer = new ResizeObserver(resize);
    observer.observe(el);
    resize();
    return () => observer.disconnect();
    // biome-ignore lint/correctness/useExhaustiveDependencies: set up once
  }, []);

  // The loop.
  useEffect(() => {
    if (!running) return;
    const canvas = canvasRef.current;
    const ctx = canvas?.getContext("2d");
    if (!canvas || !ctx) return;
    let frame = 0;
    let last = performance.now();
    const tick = (now: number) => {
      const dt = Math.min(50, now - last);
      last = now;
      if (!paused) {
        office.update(dt);
        dirty.current = true;
      }
      const t = target.current;
      if (t) {
        const k = Math.min(1, (now - t.t0) / 450);
        const ease = 1 - (1 - k) ** 3;
        cam.current.x = t.from.x + (t.x - t.from.x) * ease;
        cam.current.y = t.from.y + (t.y - t.from.y) * ease;
        clamp();
        if (k >= 1) target.current = null;
        dirty.current = true;
      }
      if (dirty.current) {
        dirty.current = false;
        rendererRef.current!.render(ctx, cam.current, view.current, size.current.dpr);
      }
      office.flush();
      frame = requestAnimationFrame(tick);
    };
    frame = requestAnimationFrame(tick);
    return () => cancelAnimationFrame(frame);
  }, [running, paused, office]);

  // Pointer: hover, click to select, drag to pan, wheel to zoom.
  const drag = useRef<{ x: number; y: number; cx: number; cy: number; moved: boolean } | null>(null);
  const toWorld = (e: { clientX: number; clientY: number }) => {
    const rect = canvasRef.current!.getBoundingClientRect();
    const { dpr } = size.current;
    const sx = (e.clientX - rect.left) * dpr;
    const sy = (e.clientY - rect.top) * dpr;
    const c = cam.current;
    return { sx, sy, wx: c.x + sx / c.scale, wy: c.y + sy / c.scale };
  };

  return (
    <div ref={containerRef} className="absolute inset-0 overflow-hidden">
      <canvas
        ref={canvasRef}
        aria-label="Relay Office: pixel-art view of the agents. Use the agent list to inspect them."
        role="img"
        className="block h-full w-full cursor-grab active:cursor-grabbing"
        style={{ imageRendering: "pixelated" }}
        onPointerDown={(e) => {
          e.currentTarget.setPointerCapture(e.pointerId);
          drag.current = { x: e.clientX, y: e.clientY, cx: cam.current.x, cy: cam.current.y, moved: false };
        }}
        onPointerMove={(e) => {
          const d = drag.current;
          if (d) {
            const dx = e.clientX - d.x;
            const dy = e.clientY - d.y;
            if (!d.moved && Math.hypot(dx, dy) > 4) d.moved = true;
            if (d.moved) {
              const s = cam.current.scale / size.current.dpr;
              cam.current.x = d.cx - dx / s;
              cam.current.y = d.cy - dy / s;
              cam.current.manual = true;
              target.current = null;
              clamp();
              dirty.current = true;
              return;
            }
          }
          const { wx, wy } = toWorld(e);
          const hover = rendererRef.current!.pick(wx, wy);
          if (hover !== view.current.hoverId) {
            view.current.hoverId = hover;
            e.currentTarget.style.cursor = hover ? "pointer" : "";
            dirty.current = true;
          }
        }}
        onPointerUp={(e) => {
          const d = drag.current;
          drag.current = null;
          if (d?.moved) return;
          const { wx, wy } = toWorld(e);
          onSelect(rendererRef.current!.pick(wx, wy));
        }}
        onPointerLeave={() => {
          if (view.current.hoverId) {
            view.current.hoverId = null;
            dirty.current = true;
          }
        }}
        onWheel={(e) => {
          const { sx, sy } = toWorld(e);
          zoomAt(e.deltaY < 0 ? 1 : -1, sx, sy);
        }}
      />
    </div>
  );
});
