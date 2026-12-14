/**
 * The office floor plan: tiles, furniture, named spots and pathfinding. Pure data and logic,
 * no drawing (see `art/`).
 */

export const TILE = 16;
export const WORLD_W = 36;
export const WORLD_H = 23;

export type TileKind = "cap" | "face" | "wood" | "carpet" | "tile";
export type RoomId = "studio" | "meeting" | "lounge";
export type Dir = "down" | "up" | "left" | "right";

export interface Room {
  id: RoomId;
  name: string;
  /** Floor area in tiles (inclusive). */
  x0: number;
  y0: number;
  x1: number;
  y1: number;
}

export const ROOMS: readonly Room[] = [
  { id: "studio", name: "Studio", x0: 1, y0: 3, x1: 19, y1: 21 },
  { id: "meeting", name: "Meeting room", x0: 21, y0: 3, x1: 34, y1: 10 },
  { id: "lounge", name: "Lounge", x0: 21, y0: 14, x1: 34, y1: 21 },
];

export type FurnitureKind =
  | "desk"
  | "bookshelf"
  | "plant"
  | "tallPlant"
  | "cooler"
  | "printer"
  | "meetingTable"
  | "chairDown"
  | "chairUp"
  | "chairLeft"
  | "chairRight"
  | "sofa"
  | "coffeeTable"
  | "counter"
  | "coffeeMachine"
  | "fridge"
  | "beanbag"
  | "lamp"
  | "cabinet";

export type WallDecoKind = "window" | "whiteboard" | "kanban" | "clock" | "tv" | "poster" | "shelf";
export type FloorDecoKind = "rug" | "rugRound";

export interface Furniture {
  kind: FurnitureKind;
  /** Top-left tile of the footprint. */
  x: number;
  y: number;
  w: number;
  h: number;
  /** Whether the footprint blocks walking. */
  solid: boolean;
  /** An invisible blocker (e.g. the sofa arms; the sofa itself is drawn once). */
  hidden?: boolean;
}

export interface WallDeco {
  kind: WallDecoKind;
  x: number;
  y: number;
  w: number;
}

export interface FloorDeco {
  kind: FloorDecoKind;
  x: number;
  y: number;
  w: number;
  h: number;
  color: string;
}

export type SpotKind = "desk" | "meeting" | "sofa" | "coffee" | "cooler" | "window" | "shelf" | "whiteboard" | "plant";

export interface Spot {
  id: string;
  kind: SpotKind;
  room: RoomId;
  /** Exact feet position in world pixels. */
  px: number;
  py: number;
  /** The tile to path to. */
  tx: number;
  ty: number;
  facing: Dir;
  seated: boolean;
}

export interface Desk {
  index: number;
  x: number;
  y: number;
  seat: Spot;
}

export interface World {
  tiles: TileKind[][];
  furniture: Furniture[];
  wallDecos: WallDeco[];
  floorDecos: FloorDeco[];
  desks: Desk[];
  spots: Spot[];
  walkable: boolean[][];
}

function spot(id: string, kind: SpotKind, room: RoomId, tx: number, ty: number, facing: Dir, seated: boolean, dx = 8, dy = 13): Spot {
  return { id, kind, room, tx, ty, px: tx * TILE + dx, py: ty * TILE + dy, facing, seated };
}

export function buildWorld(): World {
  const tiles: TileKind[][] = Array.from({ length: WORLD_H }, () => Array<TileKind>(WORLD_W).fill("cap"));
  const fill = (x0: number, y0: number, x1: number, y1: number, kind: TileKind) => {
    for (let y = y0; y <= y1; y++) for (let x = x0; x <= x1; x++) tiles[y]![x] = kind;
  };

  // Rooms: a two-tile wall face above each floor.
  fill(1, 1, 19, 2, "face");
  fill(1, 3, 19, 21, "wood");
  fill(21, 1, 34, 2, "face");
  fill(21, 3, 34, 10, "carpet");
  fill(21, 12, 34, 13, "face");
  fill(21, 14, 34, 21, "tile");
  // Doorways.
  fill(20, 7, 20, 8, "wood");
  fill(20, 17, 20, 18, "wood");
  fill(27, 11, 28, 13, "carpet");

  const furniture: Furniture[] = [];
  const put = (kind: FurnitureKind, x: number, y: number, w = 1, h = 1, solid = true) =>
    furniture.push({ kind, x, y, w, h, solid });

  // ── Studio ──
  const desks: Desk[] = [];
  for (const y of [7, 12]) {
    for (const x of [3, 7, 11, 15]) {
      put("desk", x, y, 2, 1);
      const index = desks.length;
      // Seat between the two chair tiles, facing the monitor.
      desks.push({ index, x, y, seat: spot(`desk-${index}`, "desk", "studio", x, y + 1, "up", true, 16, 10) });
    }
  }
  put("bookshelf", 1, 3, 2, 1);
  put("bookshelf", 3, 3, 2, 1);
  put("plant", 8, 3);
  put("plant", 12, 3);
  put("cabinet", 16, 3, 2, 1);
  put("tallPlant", 19, 3);
  put("lamp", 1, 9);
  put("cooler", 19, 10);
  put("beanbag", 3, 18);
  put("beanbag", 6, 18);
  put("lamp", 1, 17);
  put("printer", 16, 17, 2, 1);
  put("tallPlant", 1, 21);
  put("plant", 10, 21);
  put("plant", 19, 21);
  put("tallPlant", 13, 17);

  // ── Meeting room ──
  put("meetingTable", 25, 5, 6, 2);
  for (const x of [26, 29]) {
    put("chairDown", x, 4, 1, 1, false);
    put("chairUp", x, 7, 1, 1, false);
  }
  put("chairRight", 24, 5, 1, 2, false);
  put("chairLeft", 31, 5, 1, 2, false);
  put("tallPlant", 21, 3);
  put("tallPlant", 34, 3);
  put("plant", 34, 10);
  put("cabinet", 21, 9, 2, 1);

  // ── Lounge ──
  put("counter", 21, 14, 5, 1);
  put("coffeeMachine", 23, 14, 1, 1, false);
  put("fridge", 26, 14);
  put("bookshelf", 31, 14, 2, 1);
  put("tallPlant", 34, 14);
  // The sofa's two middle tiles are seats; only the arms block walking.
  put("sofa", 24, 18, 4, 1, false);
  furniture.push({ kind: "cabinet", x: 24, y: 18, w: 1, h: 1, solid: true, hidden: true });
  furniture.push({ kind: "cabinet", x: 27, y: 18, w: 1, h: 1, solid: true, hidden: true });
  put("coffeeTable", 25, 20, 2, 1);
  put("lamp", 29, 18);
  put("beanbag", 32, 19);
  put("plant", 21, 21);
  put("plant", 34, 21);

  const wallDecos: WallDeco[] = [
    { kind: "window", x: 5, y: 1, w: 2 },
    { kind: "window", x: 9, y: 1, w: 2 },
    { kind: "window", x: 13, y: 1, w: 2 },
    { kind: "clock", x: 15, y: 1, w: 1 },
    { kind: "kanban", x: 16, y: 1, w: 3 },
    { kind: "whiteboard", x: 22, y: 1, w: 4 },
    { kind: "tv", x: 29, y: 1, w: 3 },
    { kind: "poster", x: 33, y: 1, w: 1 },
    { kind: "shelf", x: 21, y: 12, w: 3 },
    { kind: "window", x: 29, y: 12, w: 2 },
    { kind: "poster", x: 33, y: 12, w: 1 },
  ];

  const floorDecos: FloorDeco[] = [
    { kind: "rugRound", x: 2, y: 16, w: 6, h: 5, color: "#3f6f73" },
    { kind: "rug", x: 23, y: 17, w: 6, h: 5, color: "#6b5aa8" },
    { kind: "rug", x: 24, y: 4, w: 8, h: 5, color: "#4b4f66" },
  ];

  const spots: Spot[] = [
    ...desks.map((d) => d.seat),
    spot("meet-n1", "meeting", "meeting", 26, 4, "down", true),
    spot("meet-n2", "meeting", "meeting", 29, 4, "down", true),
    spot("meet-s1", "meeting", "meeting", 26, 7, "up", true, 8, 10),
    spot("meet-s2", "meeting", "meeting", 29, 7, "up", true, 8, 10),
    spot("meet-w", "meeting", "meeting", 24, 5, "right", true, 8, 20),
    spot("meet-e", "meeting", "meeting", 31, 5, "left", true, 8, 20),
    spot("whiteboard", "whiteboard", "meeting", 23, 3, "up", false, 16, 13),
    spot("sofa-1", "sofa", "lounge", 25, 18, "down", true, 8, 11),
    spot("sofa-2", "sofa", "lounge", 26, 18, "down", true, 8, 11),
    spot("coffee", "coffee", "lounge", 23, 15, "up", false),
    spot("fridge", "coffee", "lounge", 26, 15, "up", false),
    spot("lounge-window", "window", "lounge", 29, 14, "up", false, 16, 13),
    spot("lounge-books", "shelf", "lounge", 31, 15, "up", false, 16, 13),
    spot("cooler", "cooler", "studio", 19, 11, "up", false),
    spot("window-1", "window", "studio", 5, 4, "up", false, 16, 13),
    spot("window-2", "window", "studio", 13, 4, "up", false, 16, 13),
    spot("shelf", "shelf", "studio", 2, 4, "up", false, 16, 13),
    spot("rug", "plant", "studio", 4, 18, "down", false, 16, 13),
    spot("printer", "plant", "studio", 16, 18, "up", false, 16, 13),
  ];

  const walkable = tiles.map((row) => row.map((t) => t !== "cap" && t !== "face"));
  for (const f of furniture) {
    if (!f.solid) continue;
    for (let y = f.y; y < f.y + f.h; y++) for (let x = f.x; x < f.x + f.w; x++) walkable[y]![x] = false;
  }

  return { tiles, furniture, wallDecos, floorDecos, desks, spots, walkable };
}

export function isWalkable(world: World, x: number, y: number): boolean {
  return world.walkable[y]?.[x] === true;
}

export function tileOf(px: number, py: number): { x: number; y: number } {
  return { x: Math.floor(px / TILE), y: Math.floor((py - 1) / TILE) };
}

export function roomAt(tx: number, ty: number): RoomId | null {
  for (const r of ROOMS) if (tx >= r.x0 && tx <= r.x1 && ty >= r.y0 && ty <= r.y1) return r.id;
  // Doorways belong to the studio side.
  return tx === 20 ? "studio" : null;
}

/** A* on the tile grid (4 directions). Returns tiles from (excluding) start to (including) goal. */
export function findPath(
  world: World,
  start: { x: number; y: number },
  goal: { x: number; y: number },
  blocked?: Set<number>,
): { x: number; y: number }[] | null {
  const key = (x: number, y: number) => y * WORLD_W + x;
  const goalKey = key(goal.x, goal.y);
  const open: number[] = [key(start.x, start.y)];
  const came = new Map<number, number>();
  const g = new Map<number, number>([[open[0]!, 0]]);
  const h = (k: number) => Math.abs((k % WORLD_W) - goal.x) + Math.abs(Math.floor(k / WORLD_W) - goal.y);
  const f = new Map<number, number>([[open[0]!, h(open[0]!)]]);
  const closed = new Set<number>();

  while (open.length) {
    let bestIndex = 0;
    for (let i = 1; i < open.length; i++) if ((f.get(open[i]!) ?? 1e9) < (f.get(open[bestIndex]!) ?? 1e9)) bestIndex = i;
    const current = open.splice(bestIndex, 1)[0]!;
    if (current === goalKey) {
      const path: { x: number; y: number }[] = [];
      let k: number | undefined = current;
      while (k !== undefined && k !== key(start.x, start.y)) {
        path.push({ x: k % WORLD_W, y: Math.floor(k / WORLD_W) });
        k = came.get(k);
      }
      return path.reverse();
    }
    closed.add(current);
    const cx = current % WORLD_W;
    const cy = Math.floor(current / WORLD_W);
    for (const [dx, dy] of [
      [1, 0],
      [-1, 0],
      [0, 1],
      [0, -1],
    ] as const) {
      const nx = cx + dx;
      const ny = cy + dy;
      const nk = key(nx, ny);
      if (closed.has(nk)) continue;
      if (nk !== goalKey && (!isWalkable(world, nx, ny) || blocked?.has(nk))) continue;
      if (nk === goalKey && !isWalkable(world, nx, ny)) continue;
      const tentative = (g.get(current) ?? 0) + 1;
      if (tentative < (g.get(nk) ?? Number.POSITIVE_INFINITY)) {
        came.set(nk, current);
        g.set(nk, tentative);
        f.set(nk, tentative + h(nk));
        if (!open.includes(nk)) open.push(nk);
      }
    }
  }
  return null;
}

/** The free walkable tile closest to `around` (excluding `around` itself), for meeting someone. */
export function nearbyFreeTile(
  world: World,
  around: { x: number; y: number },
  taken: Set<number>,
  from: { x: number; y: number },
): { x: number; y: number } | null {
  let best: { x: number; y: number; d: number } | null = null;
  for (const [dx, dy] of [
    [-1, 0],
    [1, 0],
    [0, 1],
    [0, -1],
    [-2, 0],
    [2, 0],
    [-1, 1],
    [1, 1],
    [0, 2],
  ] as const) {
    const x = around.x + dx;
    const y = around.y + dy;
    if (!isWalkable(world, x, y) || taken.has(y * WORLD_W + x)) continue;
    // Prefer side-by-side positions, then the shortest walk.
    const d = Math.abs(dy) * 4 + Math.abs(dx) + (Math.abs(x - from.x) + Math.abs(y - from.y)) * 0.05;
    if (!best || d < best.d) best = { x, y, d };
  }
  return best;
}
