/**
 * Procedural pixel-art characters. Each frame is drawn once into a small canvas (16×24 design
 * pixels plus a margin for the outline) and cached by appearance, direction, pose and frame.
 */
import { type Appearance, appearanceKey } from "../engine/agents";
import type { Dir } from "../engine/world";
import { C } from "./palette";
import { makeCanvas, mirrored, outline, type Paint, painter, shade } from "./pixels";

export type Pose =
  | "stand"
  | "walk"
  /** Seated at a desk, back to the viewer, typing. */
  | "type"
  /** Seated, facing the viewer, hand on chin. */
  | "think"
  /** Seated sideways, writing on a notepad. */
  | "write"
  /** Seated, at rest. */
  | "sit"
  | "talk"
  | "cheer"
  | "slump";

export const SPRITE_W = 20;
export const SPRITE_H = 29;
/** Where the feet are inside the sprite canvas. */
export const ANCHOR_X = 10;
export const ANCHOR_Y = 26;

const OX = 2;
const OY = 3;

const cache = new Map<string, HTMLCanvasElement>();

export function characterSprite(a: Appearance, dir: Dir, pose: Pose, frame: number, blink: boolean): HTMLCanvasElement {
  const key = `${appearanceKey(a)}|${dir}|${pose}|${frame}|${blink ? 1 : 0}`;
  const hit = cache.get(key);
  if (hit) return hit;
  let sprite: HTMLCanvasElement;
  if (dir === "right") {
    sprite = mirrored(characterSprite(a, "left", pose, frame, blink));
  } else {
    const { canvas, ctx } = makeCanvas(SPRITE_W, SPRITE_H);
    draw(painter(ctx, OX, OY), a, dir, pose, frame, blink);
    outline(canvas, C.ink);
    sprite = canvas;
  }
  if (cache.size > 4000) cache.clear();
  cache.set(key, sprite);
  return sprite;
}

/** Drops cached frames (after appearance changes the old ones are simply never used again). */
export function clearCharacterCache() {
  cache.clear();
}

interface Colors {
  skin: string;
  skinShade: string;
  blush: string;
  hair: string;
  hairLight: string;
  hairDark: string;
  outfit: string;
  outfitLight: string;
  outfitDark: string;
  pants: string;
  shoe: string;
  accent: string;
  accentDark: string;
}

function colors(a: Appearance): Colors {
  return {
    skin: a.skin,
    skinShade: shade(a.skin, -0.16),
    blush: shade(mixRed(a.skin), -0.02),
    hair: a.hairColor,
    hairLight: shade(a.hairColor, 0.22),
    hairDark: shade(a.hairColor, -0.25),
    outfit: a.outfit,
    outfitLight: shade(a.outfit, 0.18),
    outfitDark: shade(a.outfit, -0.22),
    pants: "#3b3d52",
    shoe: "#272331",
    accent: a.accent,
    accentDark: shade(a.accent, -0.3),
  };
}

function mixRed(hex: string): string {
  const r = Number.parseInt(hex.slice(1, 3), 16);
  const g = Number.parseInt(hex.slice(3, 5), 16);
  const b = Number.parseInt(hex.slice(5, 7), 16);
  const m = (v: number, t: number) => Math.round(v + (t - v) * 0.28);
  return `#${[m(r, 232), m(g, 120), m(b, 130)].map((v) => v.toString(16).padStart(2, "0")).join("")}`;
}

function draw(p: Paint, a: Appearance, dir: Dir, pose: Pose, frame: number, blink: boolean) {
  const c = colors(a);
  const seated = pose === "type" || pose === "think" || pose === "write" || pose === "sit";
  // Vertical offset of the upper body: breathing, walking bob, jumping, slumping, sitting.
  let lift = 0;
  if (pose === "walk") lift = frame % 2 === 1 ? -1 : 0;
  if (pose === "stand" || pose === "talk" || pose === "sit") lift = frame >= 2 ? 1 : 0; // breathing
  if (pose === "cheer") lift = frame % 2 === 0 ? -2 : 0;
  if (pose === "slump") lift = 1;
  if (pose === "type") lift = frame % 2;
  const seatDrop = seated ? 2 : 0;
  const by = lift + seatDrop;

  if (dir === "down") front(p, c, a, pose, frame, blink, by, seated);
  else if (dir === "up") back(p, c, a, pose, frame, by, seated);
  else side(p, c, a, pose, frame, blink, by, seated);
}

// ── Front ─────────────────────────────────────────────────────────────────

function front(p: Paint, c: Colors, a: Appearance, pose: Pose, frame: number, blink: boolean, by: number, seated: boolean) {
  // Legs and shoes.
  if (seated) {
    p(5, 18 + by - 1, 2, 2, c.pants);
    p(9, 18 + by - 1, 2, 2, c.pants);
    p(5, 20 + by - 1, 2, 1, c.shoe);
    p(9, 20 + by - 1, 2, 1, c.shoe);
  } else {
    const jump = pose === "cheer" && frame % 2 === 0 ? -2 : 0;
    const lUp = pose === "walk" && frame === 1 ? 1 : 0;
    const rUp = pose === "walk" && frame === 3 ? 1 : 0;
    p(5, 18 + jump, 2, 4 - lUp, c.pants);
    p(9, 18 + jump, 2, 4 - rUp, c.pants);
    p(5, 22 + jump - lUp, 2, 1, c.shoe);
    p(9, 22 + jump - rUp, 2, 1, c.shoe);
  }

  // Torso.
  const t = 12 + by;
  p(4, t, 8, 6, c.outfit);
  p(4, t, 1, 6, c.outfitLight);
  p(11, t, 1, 6, c.outfitDark);
  p(4, t + 5, 8, 1, c.outfitDark);
  p(7, t, 2, 1, c.skin); // neckline
  p(6, t, 1, 1, c.outfitLight);
  p(9, t, 1, 1, c.outfitLight);

  // Arms.
  if (pose === "cheer") {
    p(2, t - 4, 2, 5, c.outfit);
    p(12, t - 4, 2, 5, c.outfit);
    p(2, t - 5, 2, 1, c.skin);
    p(12, t - 5, 2, 1, c.skin);
  } else if (pose === "think") {
    p(3, t, 1, 5, c.outfitDark);
    p(3, t + 5, 1, 1, c.skin);
    // Hand on chin.
    p(12, t, 1, 2, c.outfitDark);
    p(10, t - 1, 2, 2, c.outfit);
    p(9, t - 2, 2, 1, c.skin);
  } else {
    const swing = pose === "walk" ? (frame === 1 ? -1 : frame === 3 ? 1 : 0) : 0;
    const droop = pose === "slump" ? 1 : 0;
    p(3, t + swing + droop, 1, 5, c.outfitDark);
    p(12, t - swing + droop, 1, 5, c.outfitDark);
    p(3, t + 5 + swing + droop, 1, 1, c.skin);
    p(12, t + 5 - swing + droop, 1, 1, c.skin);
  }

  // Head.
  const h = 2 + by;
  p(4, h, 8, 10, c.skin);
  p(3, h + 1, 10, 8, c.skin);
  p(11, h + 2, 1, 8, c.skinShade);
  p(12, h + 2, 1, 6, c.skinShade);
  p(4, h + 7, 1, 1, c.blush);
  p(11, h + 7, 1, 1, c.blush);

  // Eyes.
  if (blink || pose === "slump") {
    p(5, h + 6, 1, 1, C.ink);
    p(10, h + 6, 1, 1, C.ink);
  } else if (pose === "cheer") {
    // Happy closed eyes: ^ ^
    p(4, h + 6, 1, 1, C.ink);
    p(5, h + 5, 1, 1, C.ink);
    p(6, h + 6, 1, 1, C.ink);
    p(9, h + 6, 1, 1, C.ink);
    p(10, h + 5, 1, 1, C.ink);
    p(11, h + 6, 1, 1, C.ink);
  } else {
    const look = pose === "think" ? -1 : 0;
    p(5, h + 5 + look, 1, 2, C.ink);
    p(10, h + 5 + look, 1, 2, C.ink);
  }

  // Mouth.
  if (pose === "talk" && frame % 2 === 0) p(7, h + 8, 2, 1, "#7a2f3a");
  else if (pose === "cheer") {
    p(6, h + 8, 4, 1, "#7a2f3a");
    p(7, h + 9, 2, 1, "#c45a6a");
  } else if (pose === "slump") {
    p(7, h + 8, 2, 1, C.inkSoft);
    p(6, h + 9, 1, 1, C.inkSoft);
    p(9, h + 9, 1, 1, C.inkSoft);
  } else p(7, h + 8, 2, 1, shade(c.skin, -0.3));

  hairFront(p, c, a.hair, h);
  accessoryFront(p, c, a, h);
}

function hairFront(p: Paint, c: Colors, style: Appearance["hair"], h: number) {
  const { hair, hairLight, hairDark } = c;
  switch (style) {
    case "short":
      p(4, h - 1, 8, 1, hair);
      p(3, h, 10, 3, hair);
      p(3, h + 3, 5, 1, hair);
      p(10, h + 3, 3, 1, hair);
      p(3, h + 4, 1, 2, hair);
      p(12, h + 4, 1, 2, hair);
      p(5, h, 3, 1, hairLight);
      break;
    case "bob":
      p(4, h - 1, 8, 1, hair);
      p(3, h, 10, 4, hair);
      p(2, h + 2, 1, 8, hair);
      p(13, h + 2, 1, 8, hair);
      p(3, h + 4, 1, 6, hair);
      p(12, h + 4, 1, 6, hair);
      p(2, h + 9, 2, 1, hairDark);
      p(12, h + 9, 2, 1, hairDark);
      p(7, h + 3, 1, 1, c.skin);
      p(5, h, 4, 1, hairLight);
      break;
    case "long":
      p(4, h - 1, 8, 1, hair);
      p(3, h, 10, 3, hair);
      p(3, h + 3, 4, 1, hair);
      p(10, h + 3, 3, 1, hair);
      p(2, h + 2, 2, 13, hair);
      p(12, h + 2, 2, 13, hair);
      p(2, h + 13, 2, 2, hairDark);
      p(12, h + 13, 2, 2, hairDark);
      p(5, h, 4, 1, hairLight);
      break;
    case "spiky":
      p(4, h - 2, 1, 1, hair);
      p(7, h - 3, 1, 2, hair);
      p(10, h - 2, 1, 1, hair);
      p(3, h - 1, 10, 4, hair);
      p(3, h + 3, 1, 1, hair);
      p(5, h + 3, 2, 1, hair);
      p(9, h + 3, 1, 1, hair);
      p(11, h + 3, 2, 1, hair);
      p(3, h + 4, 1, 1, hair);
      p(12, h + 4, 1, 1, hair);
      p(5, h - 1, 2, 1, hairLight);
      p(8, h, 2, 1, hairLight);
      break;
    case "bun":
      p(6, h - 3, 4, 2, hair);
      p(7, h - 3, 1, 1, hairLight);
      p(4, h - 1, 8, 1, hair);
      p(3, h, 10, 3, hair);
      p(3, h + 3, 3, 1, hair);
      p(11, h + 3, 2, 1, hair);
      p(3, h + 4, 1, 3, hair);
      p(12, h + 4, 1, 3, hair);
      p(5, h, 3, 1, hairLight);
      break;
    case "curly":
      p(3, h - 2, 10, 1, hair);
      p(2, h - 1, 12, 4, hair);
      p(1, h, 1, 2, hair);
      p(14, h, 1, 2, hair);
      p(2, h + 3, 2, 1, hair);
      p(5, h + 3, 2, 1, hair);
      p(9, h + 3, 2, 1, hair);
      p(12, h + 3, 2, 1, hair);
      p(2, h + 4, 1, 4, hair);
      p(13, h + 4, 1, 4, hair);
      p(4, h - 1, 2, 1, hairLight);
      p(8, h - 2, 2, 1, hairLight);
      p(11, h, 1, 1, hairLight);
      p(3, h + 1, 1, 1, hairDark);
      p(10, h + 2, 1, 1, hairDark);
      break;
    case "buzz":
      p(4, h - 1, 8, 1, hairDark);
      p(3, h, 10, 2, hairDark);
      p(3, h + 2, 1, 2, hairDark);
      p(12, h + 2, 1, 2, hairDark);
      p(5, h, 3, 1, hair);
      break;
  }
}

function accessoryFront(p: Paint, c: Colors, a: Appearance, h: number) {
  switch (a.accessory) {
    case "glasses":
      p(4, h + 4, 3, 1, C.ink);
      p(9, h + 4, 3, 1, C.ink);
      p(4, h + 5, 1, 2, C.ink);
      p(6, h + 5, 1, 2, C.ink);
      p(9, h + 5, 1, 2, C.ink);
      p(11, h + 5, 1, 2, C.ink);
      p(7, h + 4, 2, 1, C.ink);
      break;
    case "headphones":
      p(3, h - 2, 10, 1, c.accentDark);
      p(2, h - 1, 1, 3, c.accentDark);
      p(13, h - 1, 1, 3, c.accentDark);
      p(1, h + 3, 2, 4, c.accent);
      p(13, h + 3, 2, 4, c.accent);
      p(1, h + 6, 2, 1, c.accentDark);
      p(13, h + 6, 2, 1, c.accentDark);
      break;
    case "cap":
      p(4, h - 2, 8, 1, c.accent);
      p(3, h - 1, 10, 3, c.accent);
      p(5, h - 1, 3, 1, shade(c.accent, 0.25));
      p(2, h + 2, 12, 1, c.accentDark);
      break;
    case "beanie":
      p(7, h - 4, 2, 1, shade(c.accent, 0.35));
      p(4, h - 3, 8, 1, c.accent);
      p(3, h - 2, 10, 3, c.accent);
      p(5, h - 2, 1, 3, c.accentDark);
      p(8, h - 2, 1, 3, c.accentDark);
      p(11, h - 2, 1, 3, c.accentDark);
      p(3, h + 1, 10, 2, shade(c.accent, 0.2));
      break;
    case "none":
      break;
  }
}

// ── Back ──────────────────────────────────────────────────────────────────

function back(p: Paint, c: Colors, a: Appearance, pose: Pose, frame: number, by: number, seated: boolean) {
  if (!seated) {
    const lUp = pose === "walk" && frame === 1 ? 1 : 0;
    const rUp = pose === "walk" && frame === 3 ? 1 : 0;
    p(5, 18, 2, 4 - lUp, c.pants);
    p(9, 18, 2, 4 - rUp, c.pants);
    p(5, 22 - lUp, 2, 1, c.shoe);
    p(9, 22 - rUp, 2, 1, c.shoe);
  } else {
    p(5, 18 + by - 1, 6, 2, c.pants);
  }

  const t = 12 + by;
  p(4, t, 8, 6, c.outfit);
  p(4, t, 1, 6, c.outfitDark);
  p(11, t, 1, 6, c.outfitLight);
  p(4, t + 5, 8, 1, c.outfitDark);
  p(7, t + 1, 2, 3, c.outfitDark); // seam

  if (pose === "type") {
    // Elbows out, hands on the keyboard (hidden in front of the body).
    const left = frame % 2 === 0 ? 0 : 1;
    p(3, t + left, 1, 3, c.outfitDark);
    p(12, t + 1 - left, 1, 3, c.outfitDark);
    p(2, t + 2 + left, 1, 1, c.skin);
    p(13, t + 3 - left, 1, 1, c.skin);
  } else {
    const swing = pose === "walk" ? (frame === 1 ? 1 : frame === 3 ? -1 : 0) : 0;
    p(3, t + swing, 1, 5, c.outfitDark);
    p(12, t - swing, 1, 5, c.outfitDark);
    p(3, t + 5 + swing, 1, 1, c.skin);
    p(12, t + 5 - swing, 1, 1, c.skin);
  }

  // Head from behind: mostly hair.
  const h = 2 + by;
  p(4, h, 8, 10, c.skin);
  p(3, h + 1, 10, 8, c.skin);
  p(3, h + 4, 1, 2, c.skinShade); // ears
  p(12, h + 4, 1, 2, c.skinShade);
  hairBack(p, c, a.hair, h);
  accessoryBack(p, c, a, h);
}

function hairBack(p: Paint, c: Colors, style: Appearance["hair"], h: number) {
  const { hair, hairLight, hairDark } = c;
  switch (style) {
    case "short":
    case "bun":
      p(4, h - 1, 8, 1, hair);
      p(3, h, 10, 8, hair);
      p(4, h + 8, 8, 1, hair);
      p(5, h, 3, 1, hairLight);
      p(4, h + 7, 8, 1, hairDark);
      if (style === "bun") {
        p(6, h - 3, 4, 3, hair);
        p(7, h - 3, 2, 1, hairLight);
      }
      break;
    case "bob":
      p(4, h - 1, 8, 1, hair);
      p(3, h, 10, 9, hair);
      p(2, h + 2, 12, 8, hair);
      p(2, h + 9, 12, 1, hairDark);
      p(5, h, 4, 1, hairLight);
      break;
    case "long":
      p(4, h - 1, 8, 1, hair);
      p(3, h, 10, 10, hair);
      p(2, h + 2, 12, 13, hair);
      p(3, h + 14, 10, 1, hairDark);
      p(7, h + 4, 1, 9, hairDark);
      p(5, h, 4, 1, hairLight);
      break;
    case "spiky":
      p(4, h - 2, 1, 1, hair);
      p(7, h - 3, 1, 2, hair);
      p(10, h - 2, 1, 1, hair);
      p(3, h - 1, 10, 9, hair);
      p(4, h + 8, 8, 1, hairDark);
      p(6, h, 2, 1, hairLight);
      break;
    case "curly":
      p(3, h - 2, 10, 1, hair);
      p(2, h - 1, 12, 10, hair);
      p(1, h, 1, 7, hair);
      p(14, h, 1, 7, hair);
      p(3, h + 9, 10, 1, hair);
      p(4, h, 2, 1, hairLight);
      p(9, h - 1, 2, 1, hairLight);
      p(5, h + 4, 1, 1, hairDark);
      p(10, h + 6, 1, 1, hairDark);
      p(7, h + 2, 1, 1, hairDark);
      break;
    case "buzz":
      p(4, h - 1, 8, 1, hairDark);
      p(3, h, 10, 7, hairDark);
      p(6, h, 3, 1, hair);
      break;
  }
}

function accessoryBack(p: Paint, c: Colors, a: Appearance, h: number) {
  switch (a.accessory) {
    case "headphones":
      p(3, h - 2, 10, 1, c.accentDark);
      p(2, h - 1, 1, 3, c.accentDark);
      p(13, h - 1, 1, 3, c.accentDark);
      p(1, h + 3, 2, 4, c.accent);
      p(13, h + 3, 2, 4, c.accent);
      break;
    case "cap":
      p(4, h - 2, 8, 1, c.accent);
      p(3, h - 1, 10, 4, c.accent);
      p(6, h + 2, 4, 1, c.accentDark);
      break;
    case "beanie":
      p(7, h - 4, 2, 1, shade(c.accent, 0.35));
      p(4, h - 3, 8, 1, c.accent);
      p(3, h - 2, 10, 3, c.accent);
      p(5, h - 2, 1, 3, c.accentDark);
      p(8, h - 2, 1, 3, c.accentDark);
      p(11, h - 2, 1, 3, c.accentDark);
      p(3, h + 1, 10, 2, shade(c.accent, 0.2));
      break;
    default:
      break;
  }
}

// ── Side (facing left; right is mirrored) ─────────────────────────────────

function side(p: Paint, c: Colors, a: Appearance, pose: Pose, frame: number, blink: boolean, by: number, seated: boolean) {
  if (seated) {
    // Thighs forward, shins down.
    p(4, 17 + by, 5, 2, c.pants);
    p(4, 19 + by, 2, 2, c.pants);
    p(3, 21 + by, 3, 1, c.shoe);
  } else {
    const stride = pose === "walk" ? [0, 2, 0, -2][frame] ?? 0 : 0;
    // Back leg first, then front leg.
    p(7 - stride, 18, 2, 4, shade(c.pants, -0.12));
    p(7 - stride, 22, 2, 1, c.shoe);
    p(7 + stride, 18, 2, 4, c.pants);
    p(6 + stride, 22, 3, 1, c.shoe);
  }

  const t = 12 + by;
  p(5, t, 6, 6, c.outfit);
  p(5, t, 1, 6, c.outfitLight);
  p(10, t, 1, 6, c.outfitDark);
  p(5, t + 5, 6, 1, c.outfitDark);

  if (pose === "write") {
    // Notepad held in front, pencil moving.
    p(1, t + 1, 4, 5, C.paper);
    p(2, t + 2, 2, 1, C.paperLine);
    p(2, t + 4, 2, 1, C.paperLine);
    p(5, t + 2, 2, 2, c.outfitDark);
    const px = 1 + (frame % 3);
    p(px, t, 1, 2, "#e0b14a");
    p(px, t + 2, 1, 1, c.skin);
  } else if (pose === "cheer") {
    p(7, t - 4, 2, 5, c.outfit);
    p(7, t - 5, 2, 1, c.skin);
  } else if (pose === "talk") {
    const gesture = frame % 2 === 0 ? 1 : 0;
    p(6, t, 2, 3, c.outfitDark);
    p(4, t + 2 - gesture, 2, 2, c.outfitDark);
    p(3, t + 2 - gesture, 1, 1, c.skin);
  } else {
    const swing = pose === "walk" ? [0, -2, 0, 2][frame] ?? 0 : 0;
    const droop = pose === "slump" ? 1 : 0;
    p(7 + swing, t + droop, 2, 5, c.outfitDark);
    p(7 + swing, t + 5 + droop, 2, 1, c.skin);
  }

  // Head facing left.
  const h = 2 + by;
  p(4, h, 8, 10, c.skin);
  p(3, h + 2, 1, 6, c.skin); // nose side
  p(10, h + 2, 2, 7, c.skinShade);
  p(4, h + 7, 1, 1, c.blush);
  if (blink || pose === "slump") p(5, h + 6, 1, 1, C.ink);
  else if (pose === "cheer") {
    p(4, h + 6, 1, 1, C.ink);
    p(5, h + 5, 1, 1, C.ink);
  } else p(5, h + 5, 1, 2, C.ink);
  if (pose === "talk" && frame % 2 === 0) p(4, h + 8, 2, 1, "#7a2f3a");
  else if (pose === "cheer") p(4, h + 8, 2, 1, "#7a2f3a");
  else p(4, h + 8, 1, 1, shade(c.skin, -0.3));

  hairSide(p, c, a.hair, h);
  accessorySide(p, c, a, h);
}

function hairSide(p: Paint, c: Colors, style: Appearance["hair"], h: number) {
  const { hair, hairLight, hairDark } = c;
  switch (style) {
    case "short":
    case "bun":
      p(5, h - 1, 7, 1, hair);
      p(4, h, 9, 3, hair);
      p(4, h + 3, 2, 1, hair);
      p(8, h + 3, 5, 5, hair);
      p(9, h + 8, 3, 1, hairDark);
      p(6, h, 3, 1, hairLight);
      p(8, h + 5, 1, 2, c.skinShade); // ear
      if (style === "bun") {
        p(10, h - 3, 3, 3, hair);
        p(11, h - 3, 1, 1, hairLight);
      }
      break;
    case "bob":
      p(5, h - 1, 7, 1, hair);
      p(4, h, 9, 4, hair);
      p(7, h + 4, 7, 6, hair);
      p(7, h + 9, 7, 1, hairDark);
      p(6, h, 3, 1, hairLight);
      break;
    case "long":
      p(5, h - 1, 7, 1, hair);
      p(4, h, 9, 3, hair);
      p(4, h + 3, 2, 1, hair);
      p(8, h + 3, 5, 12, hair);
      p(9, h + 14, 4, 1, hairDark);
      p(10, h + 5, 1, 8, hairDark);
      p(6, h, 3, 1, hairLight);
      break;
    case "spiky":
      p(6, h - 2, 1, 1, hair);
      p(9, h - 3, 1, 2, hair);
      p(12, h - 2, 1, 1, hair);
      p(4, h - 1, 9, 4, hair);
      p(3, h + 1, 1, 2, hair);
      p(8, h + 3, 5, 4, hair);
      p(7, h - 1, 2, 1, hairLight);
      break;
    case "curly":
      p(4, h - 2, 9, 1, hair);
      p(3, h - 1, 11, 4, hair);
      p(7, h + 3, 8, 6, hair);
      p(2, h, 1, 2, hair);
      p(5, h - 1, 2, 1, hairLight);
      p(10, h + 4, 1, 1, hairDark);
      p(12, h + 7, 1, 1, hairDark);
      break;
    case "buzz":
      p(5, h - 1, 7, 1, hairDark);
      p(4, h, 9, 2, hairDark);
      p(9, h + 2, 4, 4, hairDark);
      p(8, h + 4, 1, 2, c.skinShade);
      break;
  }
}

function accessorySide(p: Paint, c: Colors, a: Appearance, h: number) {
  switch (a.accessory) {
    case "glasses":
      p(3, h + 4, 4, 1, C.ink);
      p(3, h + 5, 1, 2, C.ink);
      p(6, h + 5, 1, 2, C.ink);
      p(7, h + 4, 3, 1, C.ink);
      break;
    case "headphones":
      p(5, h - 2, 6, 1, c.accentDark);
      p(8, h + 2, 4, 5, c.accent);
      p(8, h + 6, 4, 1, c.accentDark);
      break;
    case "cap":
      p(5, h - 2, 7, 1, c.accent);
      p(4, h - 1, 9, 3, c.accent);
      p(1, h + 2, 6, 1, c.accentDark);
      break;
    case "beanie":
      p(9, h - 4, 2, 1, shade(c.accent, 0.35));
      p(5, h - 3, 7, 1, c.accent);
      p(4, h - 2, 9, 3, c.accent);
      p(4, h + 1, 9, 2, shade(c.accent, 0.2));
      break;
    default:
      break;
  }
}
