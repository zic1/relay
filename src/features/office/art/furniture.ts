/** Furniture sprites, drawn once and cached. Coordinates are world pixels relative to the footprint. */
import type { Dir, Furniture, FurnitureKind } from "../engine/world";
import { TILE } from "../engine/world";
import { C } from "./palette";
import { makeCanvas, outline, type Paint, painter, shade } from "./pixels";

export interface Sprite {
  canvas: HTMLCanvasElement;
  /** Offset of the canvas from the footprint's top-left corner, in px. */
  ox: number;
  oy: number;
}

const cache = new Map<string, Sprite>();

function build(key: string, w: number, h: number, ox: number, oy: number, drawFn: (p: Paint) => void, withOutline = true): Sprite {
  const hit = cache.get(key);
  if (hit) return hit;
  // One pixel of margin on every side for the outline.
  const { canvas, ctx } = makeCanvas(w + 2, h + 2);
  drawFn(painter(ctx, 1, 1));
  if (withOutline) outline(canvas, C.ink);
  const sprite = { canvas, ox: ox - 1, oy: oy - 1 };
  cache.set(key, sprite);
  return sprite;
}

/** A tiny deterministic random so decorations look varied but never change between frames. */
function rng(seed: number) {
  let s = seed * 9301 + 49297;
  return () => {
    s = (s * 9301 + 49297) % 233280;
    return s / 233280;
  };
}

export function furnitureSprite(f: Furniture): Sprite | null {
  const seed = f.x * 31 + f.y * 17;
  switch (f.kind) {
    case "desk":
      return desk(seed);
    case "bookshelf":
      return bookshelf(seed);
    case "cabinet":
      return cabinet(seed);
    case "plant":
      return plant(seed);
    case "tallPlant":
      return tallPlant(seed);
    case "cooler":
      return cooler();
    case "printer":
      return printer();
    case "meetingTable":
      return meetingTable();
    case "sofa":
      return sofa();
    case "coffeeTable":
      return coffeeTable();
    case "counter":
      return counter();
    case "coffeeMachine":
      return coffeeMachine();
    case "fridge":
      return fridge();
    case "beanbag":
      return beanbag(seed);
    case "lamp":
      return lamp();
    case "chairDown":
    case "chairUp":
    case "chairLeft":
    case "chairRight":
      return null; // chairs are drawn per seat, so they can sit in front of or behind the sitter
  }
}

/** Sort key: the bottom edge of the footprint. */
export function furnitureBase(f: Furniture): number {
  // The sofa sorts by its seat line, so someone sitting on it is drawn on top of it while anyone
  // standing behind it (north of the backrest) is still hidden by it.
  if (f.kind === "sofa") return f.y * TILE + 8;
  return (f.y + f.h) * TILE - (f.kind === "coffeeMachine" ? -1 : 0);
}

function desk(seed: number): Sprite {
  const r = rng(seed);
  const mug = ["#e0d6c2", "#d8616b", "#4e9bd8", "#e5a24a"][Math.floor(r() * 4)]!;
  const extra = Math.floor(r() * 3);
  return build(`desk-${mug}-${extra}`, 32, 30, 0, -14, (p) => {
    // Monitor (screen content is drawn live on top).
    p(14, 9, 4, 4, C.metal);
    p(10, 12, 12, 2, C.metalDark);
    p(5, 0, 22, 11, C.metalDark);
    p(6, 1, 20, 8, C.screenOff);
    p(5, 0, 22, 1, C.metal);
    // Desktop.
    p(0, 13, 32, 9, C.deskTop);
    p(0, 13, 32, 1, C.deskTopLight);
    p(0, 21, 32, 1, shade(C.deskTop, -0.12));
    // Keyboard and mouse.
    p(9, 15, 14, 4, C.metalDark);
    for (let k = 0; k < 6; k++) p(10 + k * 2, 16, 1, 1, C.metalLight);
    for (let k = 0; k < 5; k++) p(11 + k * 2, 17, 1, 1, C.metalLight);
    p(25, 16, 3, 3, C.metalLight);
    p(26, 16, 1, 1, C.metal);
    // Mug and papers or a little plant.
    p(2, 15, 3, 4, mug);
    p(5, 16, 1, 2, mug);
    p(2, 15, 3, 1, shade(mug, 0.2));
    if (extra === 0) {
      p(27, 14, 4, 5, C.paper);
      p(28, 15, 2, 1, C.paperLine);
      p(28, 17, 2, 1, C.paperLine);
    } else if (extra === 1) {
      p(27, 15, 4, 3, C.pot);
      p(26, 11, 6, 4, C.leaf);
      p(27, 10, 3, 2, C.leafLight);
    } else {
      p(26, 15, 5, 2, "#5b8fc2");
      p(26, 17, 5, 2, "#d8a04a");
    }
    // Front panel with a drawer, and legs.
    p(1, 22, 30, 6, C.deskFront);
    p(1, 22, 30, 1, C.deskFrontDark);
    p(20, 23, 9, 4, C.deskFrontDark);
    p(23, 25, 3, 1, C.metalLight);
    p(1, 28, 2, 2, C.deskFrontDark);
    p(29, 28, 2, 2, C.deskFrontDark);
  });
}

function bookshelf(seed: number): Sprite {
  const r = rng(seed);
  return build(`shelf-${seed}`, 32, 36, 0, -20, (p) => {
    p(0, 0, 32, 36, shade(C.deskFront, -0.1));
    p(2, 2, 28, 32, shade(C.deskFront, -0.35));
    for (let row = 0; row < 3; row++) {
      const y = 3 + row * 11;
      let x = 3;
      while (x < 28) {
        const w = 2 + Math.floor(r() * 2);
        const h = 7 + Math.floor(r() * 3);
        if (r() < 0.12) {
          x += 3; // gap
          continue;
        }
        const color = C.book[Math.floor(r() * C.book.length)]!;
        p(x, y + (10 - h), w, h, color);
        p(x, y + (10 - h), w, 1, shade(color, 0.25));
        x += w;
      }
      p(2, y + 10, 28, 1, C.deskFront);
    }
    p(0, 0, 32, 1, C.deskTopLight);
  });
}

function cabinet(seed: number): Sprite {
  const r = rng(seed);
  const top = Math.floor(r() * 3);
  return build(`cabinet-${top}`, 32, 24, 0, -8, (p) => {
    p(0, 6, 32, 18, C.metal);
    p(0, 6, 32, 1, C.metalLight);
    for (const x of [1, 17]) {
      p(x, 9, 14, 6, C.metalLight);
      p(x, 16, 14, 6, C.metalLight);
      p(x + 5, 11, 4, 1, C.metalDark);
      p(x + 5, 18, 4, 1, C.metalDark);
    }
    if (top === 0) {
      p(4, 0, 9, 6, C.paper);
      p(5, 1, 7, 1, C.paperLine);
      p(18, 2, 10, 4, "#5b8fc2");
    } else if (top === 1) {
      p(22, 2, 6, 4, C.pot);
      p(21, -3, 8, 6, C.leaf);
      p(23, -4, 3, 2, C.leafLight);
      p(4, 3, 10, 3, "#d8a04a");
    } else {
      p(6, 1, 6, 5, "#e0d6c2");
      p(13, 3, 2, 2, "#e0d6c2");
    }
  });
}

function plant(seed: number): Sprite {
  const r = rng(seed);
  const flowers = r() < 0.4;
  return build(`plant-${flowers}`, 16, 22, 0, -6, (p) => {
    p(4, 15, 8, 7, C.pot);
    p(3, 14, 10, 2, shade(C.pot, 0.15));
    p(10, 16, 2, 6, C.potDark);
    p(3, 6, 10, 8, C.leaf);
    p(2, 8, 12, 5, C.leaf);
    p(5, 3, 6, 4, C.leaf);
    p(4, 4, 3, 3, C.leafLight);
    p(9, 7, 3, 2, C.leafLight);
    p(3, 10, 2, 2, C.leafDark);
    p(10, 11, 3, 2, C.leafDark);
    if (flowers) {
      p(5, 5, 2, 2, "#f0a5c0");
      p(10, 8, 2, 2, "#ffd76a");
      p(7, 10, 2, 2, "#f0a5c0");
    }
  });
}

function tallPlant(_seed: number): Sprite {
  return build("tallPlant", 18, 32, -1, -16, (p) => {
    p(5, 24, 8, 8, "#d9d0bd");
    p(4, 23, 10, 2, "#ece5d6");
    p(11, 25, 2, 7, "#b9b0a0");
    p(8, 12, 2, 12, C.leafDark);
    // Big leaves.
    p(2, 2, 7, 6, C.leaf);
    p(3, 1, 4, 2, C.leafLight);
    p(10, 5, 7, 6, C.leaf);
    p(12, 4, 4, 2, C.leafLight);
    p(1, 10, 7, 6, C.leaf);
    p(2, 11, 3, 2, C.leafLight);
    p(10, 13, 7, 6, C.leaf);
    p(13, 13, 3, 2, C.leafLight);
    p(6, 6, 5, 5, C.leafDark);
    p(4, 14, 3, 1, C.leafDark);
    p(12, 17, 3, 1, C.leafDark);
  });
}

function cooler(): Sprite {
  return build("cooler", 16, 28, 0, -12, (p) => {
    p(4, 0, 8, 10, C.glass);
    p(5, 1, 2, 7, C.glassLight);
    p(6, 9, 4, 2, "#7fb9d6");
    p(3, 11, 10, 15, C.fridge);
    p(3, 11, 10, 1, "#eef1f6");
    p(11, 12, 2, 14, C.fridgeDark);
    p(5, 15, 2, 2, "#5b8fc2");
    p(9, 15, 2, 2, C.error);
    p(5, 19, 6, 1, C.fridgeDark);
    p(4, 26, 8, 2, C.metalDark);
  });
}

function printer(): Sprite {
  return build("printer", 32, 24, 0, -8, (p) => {
    // Stand.
    p(2, 12, 28, 12, C.deskFront);
    p(2, 12, 28, 1, C.deskTopLight);
    p(4, 15, 24, 7, C.deskFrontDark);
    // Printer.
    p(6, 2, 20, 10, C.fridge);
    p(6, 2, 20, 1, "#eef1f6");
    p(8, 0, 16, 3, C.paper);
    p(9, 6, 14, 2, C.metalDark);
    p(22, 4, 2, 1, C.success);
    p(24, 4, 1, 1, "#4e9bd8");
  });
}

function meetingTable(): Sprite {
  return build("meetingTable", 96, 34, 0, -2, (p) => {
    p(2, 2, 92, 22, C.deskTop);
    p(0, 4, 96, 18, C.deskTop);
    p(2, 2, 92, 1, C.deskTopLight);
    p(4, 4, 88, 1, shade(C.deskTop, 0.08));
    // Front edge.
    p(0, 22, 96, 6, C.deskFront);
    p(2, 28, 92, 1, C.deskFrontDark);
    p(10, 28, 3, 6, C.deskFrontDark);
    p(83, 28, 3, 6, C.deskFrontDark);
    // Things on the table: laptops, notes, a water jug.
    p(12, 8, 12, 8, C.metalDark);
    p(13, 9, 10, 6, C.screenOn);
    p(14, 10, 5, 1, C.screenGlow);
    p(14, 12, 7, 1, C.accent);
    p(60, 9, 10, 7, C.paper);
    p(61, 11, 6, 1, C.paperLine);
    p(61, 13, 7, 1, C.paperLine);
    p(72, 12, 9, 6, C.paper);
    p(46, 6, 4, 8, C.glass);
    p(47, 7, 1, 5, C.glassLight);
    p(34, 13, 3, 3, "#e0d6c2");
    p(84, 7, 3, 3, "#d8616b");
  });
}

function sofa(): Sprite {
  return build("sofa", 64, 26, 0, -12, (p) => {
    // Back.
    p(2, 0, 60, 12, C.sofaDark);
    p(2, 0, 60, 1, C.sofa);
    p(4, 2, 27, 9, C.sofa);
    p(33, 2, 27, 9, C.sofa);
    p(5, 3, 10, 2, C.sofaLight);
    p(34, 3, 10, 2, C.sofaLight);
    // Seat cushions.
    p(6, 12, 26, 8, C.sofaLight);
    p(32, 12, 26, 8, C.sofaLight);
    p(31, 12, 2, 8, C.sofa);
    p(6, 19, 52, 2, C.sofa);
    // Arms.
    p(0, 6, 7, 17, C.sofa);
    p(57, 6, 7, 17, C.sofa);
    p(0, 6, 7, 2, C.sofaLight);
    p(57, 6, 7, 2, C.sofaLight);
    p(6, 21, 52, 3, C.sofaDark);
    p(2, 23, 3, 3, C.ink);
    p(59, 23, 3, 3, C.ink);
    // A cushion.
    p(48, 8, 8, 7, "#e5a24a");
    p(49, 9, 3, 2, "#f1c27a");
  });
}

function coffeeTable(): Sprite {
  return build("coffeeTable", 32, 16, 0, 0, (p) => {
    p(1, 2, 30, 8, C.deskTop);
    p(1, 2, 30, 1, C.deskTopLight);
    p(1, 10, 30, 3, C.deskFront);
    p(2, 13, 2, 3, C.deskFrontDark);
    p(28, 13, 2, 3, C.deskFrontDark);
    p(5, 4, 8, 5, "#5b8fc2");
    p(6, 5, 5, 1, "#a8c8e8");
    p(19, 4, 3, 4, "#e0d6c2");
    p(24, 5, 3, 3, "#d8616b");
  });
}

function counter(): Sprite {
  return build("counter", 80, 28, 0, -12, (p) => {
    // Upper cabinets on the wall.
    p(0, 0, 80, 1, C.ink);
    // Countertop.
    p(0, 4, 80, 8, "#e9e3d8");
    p(0, 4, 80, 1, "#f6f2ea");
    p(0, 11, 80, 1, "#b9b0a0");
    // Sink.
    p(52, 6, 14, 4, C.metal);
    p(53, 7, 12, 2, C.metalDark);
    p(58, 1, 2, 5, C.metalLight);
    p(58, 1, 5, 1, C.metalLight);
    // Things on the counter.
    p(6, 1, 6, 6, "#d8616b");
    p(7, 2, 4, 1, "#e98a92");
    p(70, 2, 6, 5, C.pot);
    p(69, -2, 8, 5, C.leaf);
    p(14, 4, 4, 3, "#e0d6c2");
    p(19, 4, 4, 3, "#4e9bd8");
    // Cupboards.
    p(0, 12, 80, 14, C.deskFront);
    for (let x = 1; x < 80; x += 16) {
      p(x, 13, 15, 12, shade(C.deskFront, 0.08));
      p(x + 6, 18, 3, 1, C.metalLight);
    }
    p(0, 26, 80, 2, C.deskFrontDark);
  });
}

function coffeeMachine(): Sprite {
  return build("coffeeMachine", 14, 16, 1, -17, (p) => {
    p(1, 0, 12, 14, C.metalDark);
    p(1, 0, 12, 1, C.metal);
    p(2, 2, 10, 3, C.metal);
    p(9, 3, 2, 1, C.success);
    p(4, 6, 6, 1, C.ink);
    p(5, 10, 4, 4, "#e0d6c2");
    p(9, 11, 1, 2, "#e0d6c2");
    p(0, 14, 14, 2, C.metal);
  });
}

function fridge(): Sprite {
  return build("fridge", 16, 34, 0, -18, (p) => {
    p(1, 0, 14, 34, C.fridge);
    p(1, 0, 14, 1, "#eef1f6");
    p(13, 1, 2, 33, C.fridgeDark);
    p(1, 12, 14, 1, C.fridgeDark);
    p(3, 4, 1, 5, C.metal);
    p(3, 15, 1, 8, C.metal);
    // Magnets and a note.
    p(7, 17, 4, 5, "#ffe8a3");
    p(8, 18, 2, 1, C.paperLine);
    p(6, 4, 2, 2, "#d8616b");
    p(9, 6, 2, 2, "#4e9bd8");
  });
}

function beanbag(seed: number): Sprite {
  const color = seed % 2 ? "#e5a24a" : "#4fb08a";
  return build(`beanbag-${color}`, 18, 14, -1, 2, (p) => {
    p(2, 3, 14, 10, color);
    p(1, 6, 16, 6, color);
    p(4, 1, 10, 4, color);
    p(5, 2, 4, 2, shade(color, 0.3));
    p(3, 11, 12, 2, shade(color, -0.25));
  });
}

function lamp(): Sprite {
  return build("lamp", 16, 32, 0, -16, (p) => {
    p(3, 0, 10, 8, "#f1dfb6");
    p(2, 6, 12, 2, "#e0c99a");
    p(4, 1, 3, 4, "#fff3d6");
    p(7, 8, 2, 20, C.metalDark);
    p(4, 28, 8, 3, C.metalDark);
  });
}

/** Office chair seen from the front (sitter faces down) or from behind (sitter faces up/side). */
export function chairSprite(facing: Dir): Sprite {
  return build(`chair-${facing}`, 14, 16, -7, -13, (p) => {
    if (facing === "up") {
      // Backrest toward the viewer, covering the sitter's lower back only.
      p(2, 5, 10, 6, C.chair);
      p(3, 6, 8, 1, C.chairLight);
      p(5, 11, 4, 1, C.metalDark);
      p(2, 12, 10, 1, C.metal);
      p(1, 13, 3, 2, C.ink);
      p(10, 13, 3, 2, C.ink);
    } else if (facing === "down") {
      p(2, 0, 10, 7, C.chair);
      p(3, 1, 8, 1, C.chairLight);
      p(1, 7, 12, 4, C.chairLight);
      p(1, 10, 12, 1, C.chair);
      p(6, 11, 2, 2, C.metalDark);
      p(2, 13, 10, 1, C.metal);
      p(1, 14, 3, 2, C.ink);
      p(10, 14, 3, 2, C.ink);
    } else {
      // Side view, facing left (mirror with "right" by drawing the back on the other side).
      const back = facing === "left" ? 9 : 2;
      p(back, 0, 3, 10, C.chair);
      p(2, 8, 10, 3, C.chairLight);
      p(6, 11, 2, 2, C.metalDark);
      p(2, 13, 10, 1, C.metal);
      p(1, 14, 3, 2, C.ink);
      p(10, 14, 3, 2, C.ink);
    }
  });
}

export type { FurnitureKind };
