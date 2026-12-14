/** The static layer: floors, walls, wall decorations, rugs and light. Rendered once per world. */
import { TILE, type TileKind, WORLD_H, WORLD_W, type World } from "../engine/world";
import { C } from "./palette";
import { makeCanvas, type Paint, painter, shade } from "./pixels";

export function renderBackground(world: World): HTMLCanvasElement {
  const { canvas, ctx } = makeCanvas(WORLD_W * TILE, WORLD_H * TILE);
  const p = painter(ctx);
  const at = (x: number, y: number): TileKind | undefined => world.tiles[y]?.[x];

  for (let y = 0; y < WORLD_H; y++) {
    for (let x = 0; x < WORLD_W; x++) {
      const kind = at(x, y)!;
      const px = x * TILE;
      const py = y * TILE;
      switch (kind) {
        case "wood":
          wood(p, px, py, x, y);
          break;
        case "carpet":
          carpet(p, px, py, x, y);
          break;
        case "tile":
          kitchenTile(p, px, py);
          break;
        case "face":
          face(p, px, py, x, y, at(x, y + 1) !== "face");
          break;
        case "cap":
          cap(p, px, py, at, x, y);
          break;
      }
    }
  }

  // Soft shadow where floors meet the wall above and the walls to the side.
  for (let y = 0; y < WORLD_H; y++) {
    for (let x = 0; x < WORLD_W; x++) {
      const k = at(x, y);
      if (k !== "wood" && k !== "carpet" && k !== "tile") continue;
      const px = x * TILE;
      const py = y * TILE;
      const above = at(x, y - 1);
      if (above === "face" || above === "cap") {
        ctx.fillStyle = "rgba(20, 14, 30, 0.28)";
        ctx.fillRect(px, py, TILE, 3);
        ctx.fillStyle = "rgba(20, 14, 30, 0.12)";
        ctx.fillRect(px, py + 3, TILE, 3);
      }
      if (at(x - 1, y) === "cap") {
        ctx.fillStyle = "rgba(20, 14, 30, 0.22)";
        ctx.fillRect(px, py, 3, TILE);
      }
      if (at(x + 1, y) === "cap") {
        ctx.fillStyle = "rgba(20, 14, 30, 0.12)";
        ctx.fillRect(px + TILE - 2, py, 2, TILE);
      }
    }
  }

  for (const rug of world.floorDecos) drawRug(ctx, p, rug.x * TILE, rug.y * TILE, rug.w * TILE, rug.h * TILE, rug.color, rug.kind === "rugRound");
  for (const deco of world.wallDecos) wallDeco(p, ctx, deco.kind, deco.x * TILE, deco.y * TILE, deco.w * TILE);

  // Sunlight falling from the windows onto the floor.
  for (const deco of world.wallDecos) {
    if (deco.kind !== "window") continue;
    const x = deco.x * TILE;
    const y = (deco.y + 2) * TILE;
    ctx.fillStyle = C.sunlight;
    ctx.beginPath();
    ctx.moveTo(x + 2, y);
    ctx.lineTo(x + deco.w * TILE - 2, y);
    ctx.lineTo(x + deco.w * TILE + 22, y + 58);
    ctx.lineTo(x + 26, y + 58);
    ctx.closePath();
    ctx.fill();
    ctx.fillStyle = "rgba(255, 236, 190, 0.05)";
    ctx.beginPath();
    ctx.moveTo(x + 6, y);
    ctx.lineTo(x + deco.w * TILE - 6, y);
    ctx.lineTo(x + deco.w * TILE + 10, y + 34);
    ctx.lineTo(x + 22, y + 34);
    ctx.closePath();
    ctx.fill();
  }
  return canvas;
}

function hash(x: number, y: number): number {
  let h = x * 374761393 + y * 668265263;
  h = (h ^ (h >>> 13)) * 1274126177;
  return ((h ^ (h >>> 16)) >>> 0) / 4294967295;
}

function wood(p: Paint, px: number, py: number, x: number, y: number) {
  // Four planks per tile, seams staggered.
  for (let row = 0; row < 4; row++) {
    const v = hash(x, y * 4 + row);
    const color = v < 0.3 ? C.woodDark : v > 0.75 ? C.woodLight : C.wood;
    p(px, py + row * 4, TILE, 4, color);
    p(px, py + row * 4 + 3, TILE, 1, C.woodSeam);
    const seam = (Math.floor(v * 97) + (row % 2) * 8) % TILE;
    if ((x + row) % 2 === 0) p(px + seam, py + row * 4, 1, 3, C.woodSeam);
    if (hash(x * 7, y * 3 + row) > 0.86) p(px + ((seam + 5) % 14), py + row * 4 + 1, 2, 1, shade(color, -0.08));
  }
}

function carpet(p: Paint, px: number, py: number, x: number, y: number) {
  p(px, py, TILE, TILE, C.carpet);
  for (let i = 0; i < 6; i++) {
    const v = hash(x * 13 + i, y * 7 + i);
    p(px + Math.floor(v * 15), py + Math.floor(hash(x + i, y * 31) * 15), 1, 1, i % 2 ? C.carpetLight : C.carpetDark);
  }
}

function kitchenTile(p: Paint, px: number, py: number) {
  for (let i = 0; i < 2; i++) {
    for (let j = 0; j < 2; j++) {
      p(px + i * 8, py + j * 8, 8, 8, (i + j) % 2 ? C.tile : C.tileLight);
    }
  }
  p(px, py + 7, TILE, 1, C.tileDark);
  p(px, py + 15, TILE, 1, C.tileDark);
  p(px + 7, py, 1, TILE, C.tileDark);
  p(px + 15, py, 1, TILE, C.tileDark);
}

function wallColors(x: number, y: number): { base: string; light: string } {
  if (x >= 21 && y >= 11) return { base: C.wallLounge, light: C.wallLoungeLight };
  if (x >= 21) return { base: C.wallMeeting, light: C.wallMeetingLight };
  return { base: C.wall, light: C.wallLight };
}

function face(p: Paint, px: number, py: number, x: number, y: number, bottom: boolean) {
  const { base, light } = wallColors(x, y);
  p(px, py, TILE, TILE, base);
  // Vertical panelling.
  if (x % 2 === 0) p(px, py, 1, TILE, shade(base, -0.08));
  if (!bottom) {
    p(px, py, TILE, 2, light);
    p(px, py + 2, TILE, 1, shade(light, -0.06));
  } else {
    // Chair rail and baseboard.
    p(px, py + 3, TILE, 1, shade(base, 0.1));
    p(px, py + 12, TILE, 4, C.baseboard);
    p(px, py + 12, TILE, 1, shade(C.baseboard, 0.25));
  }
}

function cap(p: Paint, px: number, py: number, at: (x: number, y: number) => TileKind | undefined, x: number, y: number) {
  p(px, py, TILE, TILE, C.capTop);
  const below = at(x, y + 1);
  const isFloor = (k: TileKind | undefined) => k === "wood" || k === "carpet" || k === "tile";
  // A lighter lip where the wall top meets a wall face or a floor.
  if (below === "face") p(px, py + TILE - 2, TILE, 2, C.capEdge);
  if (isFloor(below)) {
    p(px, py + TILE - 5, TILE, 5, C.wallDark);
    p(px, py + TILE - 5, TILE, 1, C.capEdge);
  }
  if (isFloor(at(x - 1, y)) || at(x - 1, y) === "face") p(px, py, 2, TILE, C.capEdge);
  if (isFloor(at(x + 1, y)) || at(x + 1, y) === "face") p(px + TILE - 2, py, 2, TILE, C.capEdge);
  if (isFloor(at(x, y - 1))) p(px, py, TILE, 1, C.capEdge);
}

function drawRug(ctx: CanvasRenderingContext2D, p: Paint, x: number, y: number, w: number, h: number, color: string, round: boolean) {
  if (round) {
    ctx.fillStyle = shade(color, -0.2);
    ctx.beginPath();
    ctx.ellipse(x + w / 2, y + h / 2, w / 2, h / 2, 0, 0, Math.PI * 2);
    ctx.fill();
    ctx.fillStyle = color;
    ctx.beginPath();
    ctx.ellipse(x + w / 2, y + h / 2, w / 2 - 3, h / 2 - 3, 0, 0, Math.PI * 2);
    ctx.fill();
    ctx.strokeStyle = shade(color, 0.25);
    ctx.lineWidth = 1;
    ctx.beginPath();
    ctx.ellipse(x + w / 2, y + h / 2, w / 2 - 8, h / 2 - 8, 0, 0, Math.PI * 2);
    ctx.stroke();
    return;
  }
  p(x + 2, y + 2, w - 4, h - 4, shade(color, -0.22));
  p(x + 4, y + 4, w - 8, h - 8, color);
  p(x + 8, y + 8, w - 16, 1, shade(color, 0.25));
  p(x + 8, y + h - 9, w - 16, 1, shade(color, 0.25));
  p(x + 8, y + 8, 1, h - 16, shade(color, 0.25));
  p(x + w - 9, y + 8, 1, h - 16, shade(color, 0.25));
  // Fringe.
  for (let i = x + 4; i < x + w - 4; i += 3) {
    p(i, y, 1, 2, shade(color, 0.15));
    p(i, y + h - 2, 1, 2, shade(color, 0.15));
  }
}

function wallDeco(p: Paint, ctx: CanvasRenderingContext2D, kind: string, x: number, y: number, w: number) {
  switch (kind) {
    case "window": {
      p(x + 1, y + 3, w - 2, 23, C.ink);
      p(x + 2, y + 4, w - 4, 21, C.capEdge);
      p(x + 3, y + 5, w - 6, 18, C.sky);
      p(x + 3, y + 5, w - 6, 6, C.skyLight);
      // Clouds and a skyline.
      p(x + 6, y + 9, 7, 2, "#ffffff");
      p(x + 8, y + 8, 4, 1, "#ffffff");
      p(x + 19, y + 12, 6, 2, "#eaf6fc");
      p(x + 3, y + 18, 5, 5, "#6d8fb0");
      p(x + 9, y + 16, 4, 7, "#5f80a2");
      p(x + 14, y + 19, 6, 4, "#6d8fb0");
      p(x + 21, y + 17, 6, 6, "#5f80a2");
      p(x + w / 2 - 1, y + 5, 2, 18, C.capEdge);
      p(x + 3, y + 13, w - 6, 1, C.capEdge);
      // Sill.
      p(x, y + 25, w, 3, "#e9e3d8");
      p(x, y + 27, w, 1, "#b9b0a0");
      // A little plant on the sill.
      p(x + 3, y + 22, 4, 3, C.pot);
      p(x + 2, y + 19, 6, 3, C.leaf);
      return;
    }
    case "whiteboard": {
      p(x + 2, y + 3, w - 4, 22, C.metalLight);
      p(x + 3, y + 4, w - 6, 19, "#f4f6f8");
      const lines: [number, number, number, string][] = [
        [6, 8, 18, "#4e9bd8"],
        [6, 11, 12, "#4e9bd8"],
        [6, 15, 22, C.error],
        [36, 8, 16, C.success],
        [36, 12, 10, C.success],
      ];
      for (const [lx, ly, lw, color] of lines) p(x + lx, y + ly, lw, 1, color);
      // A little diagram.
      p(x + 34, y + 16, 6, 4, "#d8a04a");
      p(x + 44, y + 16, 6, 4, "#d8a04a");
      p(x + 40, y + 18, 4, 1, C.ink);
      p(x + 2, y + 25, w - 4, 2, C.metal);
      p(x + 10, y + 24, 4, 1, C.error);
      p(x + 16, y + 24, 4, 1, "#4e9bd8");
      return;
    }
    case "kanban": {
      p(x + 2, y + 3, w - 4, 24, "#c79a6a");
      p(x + 3, y + 4, w - 6, 22, "#d9b183");
      const cols = 3;
      const colW = Math.floor((w - 8) / cols);
      const notes = ["#ffe08a", "#a8e0c0", "#f5b5c8", "#a8c8f0"];
      for (let c = 0; c < cols; c++) {
        const cx = x + 4 + c * colW;
        p(cx, y + 5, colW - 2, 2, shade("#d9b183", -0.2));
        const n = c === 0 ? 3 : c === 1 ? 2 : 4;
        for (let i = 0; i < n; i++) {
          const nx = cx + (i % 2) * 7;
          const ny = y + 9 + Math.floor(i / 2) * 7;
          p(nx, ny, 6, 5, notes[(c + i) % notes.length]!);
          p(nx + 1, ny + 2, 4, 1, "rgba(0,0,0,0.15)");
        }
      }
      return;
    }
    case "clock": {
      ctx.fillStyle = C.ink;
      ctx.beginPath();
      ctx.arc(x + 8, y + 12, 7, 0, Math.PI * 2);
      ctx.fill();
      ctx.fillStyle = "#f4f1ea";
      ctx.beginPath();
      ctx.arc(x + 8, y + 12, 6, 0, Math.PI * 2);
      ctx.fill();
      p(x + 8, y + 7, 1, 1, C.ink);
      p(x + 8, y + 17, 1, 1, C.ink);
      p(x + 3, y + 12, 1, 1, C.ink);
      p(x + 13, y + 12, 1, 1, C.ink);
      return;
    }
    case "tv": {
      p(x + 2, y + 4, w - 4, 20, C.ink);
      p(x + 3, y + 5, w - 6, 17, "#1c1830");
      // The Relay mark, softly glowing.
      p(x + w / 2 - 5, y + 9, 10, 2, C.accent);
      p(x + w / 2 - 5, y + 11, 2, 7, C.accent);
      p(x + w / 2 + 3, y + 11, 2, 3, C.accent);
      p(x + w / 2 - 3, y + 13, 6, 2, C.accent);
      p(x + w / 2 + 1, y + 15, 2, 3, C.accent);
      p(x + w / 2 - 4, y + 25, 8, 2, C.metalDark);
      return;
    }
    case "poster": {
      p(x + 2, y + 4, 12, 18, C.ink);
      p(x + 3, y + 5, 10, 16, "#2f2a4a");
      p(x + 4, y + 13, 8, 7, "#7c6cf0");
      p(x + 6, y + 9, 4, 4, C.spark);
      p(x + 4, y + 17, 8, 3, "#4fb08a");
      return;
    }
    case "shelf": {
      p(x, y + 14, w, 2, C.deskFront);
      p(x, y + 14, w, 1, C.deskTopLight);
      p(x + 4, y + 8, 4, 6, "#e0d6c2");
      p(x + 9, y + 9, 4, 5, "#d8616b");
      p(x + 14, y + 7, 3, 7, "#4e9bd8");
      p(x + 20, y + 10, 5, 4, C.pot);
      p(x + 19, y + 5, 7, 5, C.leaf);
      p(x + 30, y + 6, 10, 8, "#5b8fc2");
      p(x + 31, y + 7, 8, 1, "#a8c8e8");
      return;
    }
  }
}
