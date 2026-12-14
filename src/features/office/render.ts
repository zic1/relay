/**
 * Draws one frame: everything is composed at 1 world pixel = 1 canvas pixel into a buffer, then
 * scaled up by a whole number onto the visible canvas so the pixel art stays crisp.
 */
import { renderBackground } from "./art/background";
import { ANCHOR_X, ANCHOR_Y, characterSprite, type Pose } from "./art/character";
import { chairSprite, furnitureBase, furnitureSprite } from "./art/furniture";
import { C } from "./art/palette";
import { makeCanvas } from "./art/pixels";
import type { AgentRuntime, Office } from "./engine/office";
import { type Desk, type Dir, type Spot, TILE, WORLD_H, WORLD_W } from "./engine/world";

export interface Camera {
  /** World px at the top-left corner of the view. */
  x: number;
  y: number;
  /** Device pixels per world pixel (a whole number). */
  scale: number;
}

export interface ViewState {
  hoverId: string | null;
  selectedId: string | null;
  /** Show name tags for everyone, not only the hovered and selected agent. */
  showNames: boolean;
}

type Drawable = { sortY: number; draw: (ctx: CanvasRenderingContext2D) => void };

export class OfficeRenderer {
  private background: HTMLCanvasElement;
  private buffer: { canvas: HTMLCanvasElement; ctx: CanvasRenderingContext2D };
  private seats: Spot[];

  constructor(private office: Office) {
    this.background = renderBackground(office.world);
    this.buffer = makeCanvas(WORLD_W * TILE, WORLD_H * TILE);
    this.seats = office.world.spots.filter((s) => s.seated && (s.kind === "desk" || s.kind === "meeting"));
  }

  render(target: CanvasRenderingContext2D, cam: Camera, view: ViewState, dpr: number) {
    const { ctx } = this.buffer;
    const time = this.office.time;
    ctx.drawImage(this.background, 0, 0);

    const items: Drawable[] = [];
    for (const f of this.office.world.furniture) {
      if (f.hidden) continue;
      const sprite = furnitureSprite(f);
      if (!sprite) continue;
      const x = f.x * TILE + sprite.ox;
      const y = f.y * TILE + sprite.oy;
      const desk = f.kind === "desk" ? this.office.world.desks.find((d) => d.x === f.x && d.y === f.y) : undefined;
      items.push({
        sortY: furnitureBase(f),
        draw: (c) => {
          c.drawImage(sprite.canvas, x, y);
          if (desk) this.drawScreen(c, desk, time);
        },
      });
    }

    // Chairs: in front of a sitter who faces away from us, behind one who faces us.
    for (const seat of this.seats) {
      const sitter = this.office.agents.find((a) => a.spot?.id === seat.id && a.seated && !a.path.length);
      const facing: Dir = sitter ? (seat.kind === "desk" && sitter.dir !== "up" ? sitter.dir : seat.facing) : seat.facing;
      const sprite = chairSprite(facing);
      const inFront = facing === "up";
      items.push({
        sortY: seat.py + (inFront ? 0.5 : -0.5),
        draw: (c) => c.drawImage(sprite.canvas, Math.round(seat.px + sprite.ox), Math.round(seat.py + sprite.oy)),
      });
    }

    for (const a of this.office.agents) {
      items.push({ sortY: a.y, draw: (c) => this.drawAgent(c, a, view, time) });
    }

    items.sort((p, q) => p.sortY - q.sortY);
    for (const item of items) item.draw(ctx);
    this.drawClock(ctx);
    this.drawSteam(ctx, time);
    this.drawLight(ctx);
    for (const a of this.office.agents) this.drawBubble(ctx, a, time);

    // Present.
    const { canvas } = target;
    target.imageSmoothingEnabled = false;
    target.fillStyle = "#16131d";
    target.fillRect(0, 0, canvas.width, canvas.height);
    const s = cam.scale;
    target.drawImage(this.buffer.canvas, Math.round(-cam.x * s), Math.round(-cam.y * s), WORLD_W * TILE * s, WORLD_H * TILE * s);
    this.drawLabels(target, cam, view, dpr);
  }

  // ── Characters ──────────────────────────────────────────────────────────

  private poseOf(a: AgentRuntime): { pose: Pose; dir: Dir } {
    if (a.path.length) return { pose: "walk", dir: a.dir };
    switch (a.state) {
      case "working":
        return { pose: a.seated ? "type" : "stand", dir: a.seated ? "up" : a.dir };
      case "thinking":
        return { pose: a.seated ? "think" : "stand", dir: "down" };
      case "writing":
        return { pose: a.seated ? "write" : "stand", dir: a.dir === "up" || a.dir === "down" ? "left" : a.dir };
      case "talking":
        return { pose: a.bubble === "speech" ? "talk" : a.seated ? "sit" : "stand", dir: a.dir };
      case "success":
        return { pose: "cheer", dir: "down" };
      case "error":
        return { pose: "slump", dir: "down" };
      default:
        return { pose: a.seated ? "sit" : "stand", dir: a.dir };
    }
  }

  private drawAgent(ctx: CanvasRenderingContext2D, a: AgentRuntime, view: ViewState, time: number) {
    const { pose, dir } = this.poseOf(a);
    const period = pose === "walk" ? 140 : pose === "type" ? 120 : pose === "talk" ? 180 : pose === "cheer" ? 170 : pose === "write" ? 200 : 650;
    // Offset each agent's animation so they don't move in lockstep.
    const phase = a.profile.id.length * 97 + a.profile.desk * 131;
    const frame = Math.floor((time + phase) / period) % 4;
    const blink = time >= a.blinkAt - 140 && time < a.blinkAt;
    const x = Math.round(a.x);
    const y = Math.round(a.y);

    if (!a.seated) {
      ctx.fillStyle = C.shadow;
      ctx.beginPath();
      ctx.ellipse(x, y + 0.5, 5.5, 2.2, 0, 0, Math.PI * 2);
      ctx.fill();
    }
    const selected = view.selectedId === a.profile.id;
    if (selected || view.hoverId === a.profile.id) {
      ctx.strokeStyle = selected ? C.accent : "rgba(255,255,255,0.45)";
      ctx.lineWidth = 1;
      ctx.beginPath();
      ctx.ellipse(x + 0.5, y + 0.5, 8, 3.5, 0, 0, Math.PI * 2);
      ctx.stroke();
    }

    const sprite = characterSprite(a.profile.appearance, dir, pose, frame, blink);
    ctx.drawImage(sprite, x - ANCHOR_X, y - ANCHOR_Y);

    // Success sparkles.
    if (a.state === "success") {
      const t = (time - a.stateSince) / 1000;
      for (let i = 0; i < 5; i++) {
        const angle = i * 1.26 + t * 2.2;
        const r = 9 + ((t * 10 + i * 3) % 6);
        const sx = Math.round(x + Math.cos(angle) * r);
        const sy = Math.round(y - 14 + Math.sin(angle) * r * 0.7);
        ctx.fillStyle = i % 2 ? C.spark : "#ffffff";
        ctx.fillRect(sx, sy, 1, 1);
        if ((Math.floor(t * 8) + i) % 3 === 0) {
          ctx.fillRect(sx - 1, sy, 3, 1);
          ctx.fillRect(sx, sy - 1, 1, 3);
        }
      }
    }
    // Error: a little sweat drop.
    if (a.state === "error") {
      const drop = Math.floor(time / 300) % 6;
      ctx.fillStyle = "#9fd3f0";
      ctx.fillRect(x + 6, y - 21 + Math.min(drop, 3), 1, 2);
      ctx.fillRect(x + 5, y - 20 + Math.min(drop, 3), 1, 1);
    }
  }

  // ── Bubbles ─────────────────────────────────────────────────────────────

  private drawBubble(ctx: CanvasRenderingContext2D, a: AgentRuntime, time: number) {
    if (!a.bubble || a.path.length) return;
    const x = Math.round(a.x);
    const top = Math.round(a.y) - (a.seated ? 34 : 36);
    const bob = Math.floor(time / 500) % 2;
    const bx = x - 2;
    const by = top - bob;
    const w = 15;
    const h = 11;
    const edge = a.bubble === "error" ? C.error : C.bubbleEdge;

    const box = () => {
      ctx.fillStyle = edge;
      ctx.fillRect(bx + 1, by, w - 2, h);
      ctx.fillRect(bx, by + 1, w, h - 2);
      ctx.fillStyle = C.bubble;
      ctx.fillRect(bx + 1, by + 1, w - 2, h - 2);
    };

    if (a.bubble === "thought") {
      box();
      ctx.fillStyle = edge;
      ctx.fillRect(bx + 1, by + h + 1, 3, 2);
      ctx.fillRect(bx - 1, by + h + 4, 2, 2);
      ctx.fillStyle = C.bubble;
      ctx.fillRect(bx + 2, by + h + 1, 1, 1);
      const dots = 1 + (Math.floor(time / 380) % 3);
      ctx.fillStyle = C.ink;
      for (let i = 0; i < dots; i++) ctx.fillRect(bx + 3 + i * 4, by + 5, 2, 2);
      return;
    }

    box();
    // Tail toward the speaker.
    ctx.fillStyle = edge;
    ctx.fillRect(bx + 2, by + h, 3, 1);
    ctx.fillRect(bx + 2, by + h + 1, 1, 2);
    ctx.fillStyle = C.bubble;
    ctx.fillRect(bx + 3, by + h - 1, 1, 1);

    switch (a.bubble) {
      case "speech": {
        // Abstract scribbles: the office shows that agents talk, never what they say.
        const k = Math.floor(time / 220) % 3;
        ctx.fillStyle = "#6f6880";
        ctx.fillRect(bx + 3, by + 3, 6 + k, 1);
        ctx.fillRect(bx + 3, by + 5, 9 - k, 1);
        ctx.fillRect(bx + 3, by + 7, 4 + ((k + 1) % 3) * 2, 1);
        break;
      }
      case "error":
        ctx.fillStyle = C.error;
        ctx.fillRect(bx + 7, by + 2, 2, 5);
        ctx.fillRect(bx + 7, by + 8, 2, 1);
        break;
      case "success":
        ctx.fillStyle = C.spark;
        ctx.fillRect(bx + 7, by + 2, 1, 7);
        ctx.fillRect(bx + 4, by + 5, 7, 1);
        ctx.fillRect(bx + 6, by + 4, 3, 3);
        ctx.fillStyle = "#ffffff";
        ctx.fillRect(bx + 7, by + 5, 1, 1);
        break;
      case "mail":
        ctx.fillStyle = "#e5a24a";
        ctx.fillRect(bx + 3, by + 3, 9, 6);
        ctx.fillStyle = "#f6d9a8";
        ctx.fillRect(bx + 4, by + 4, 7, 4);
        ctx.fillStyle = "#c4822f";
        ctx.fillRect(bx + 4, by + 4, 1, 1);
        ctx.fillRect(bx + 5, by + 5, 1, 1);
        ctx.fillRect(bx + 6, by + 6, 3, 1);
        ctx.fillRect(bx + 9, by + 5, 1, 1);
        ctx.fillRect(bx + 10, by + 4, 1, 1);
        break;
      case "zzz":
        ctx.fillStyle = "#6f6880";
        ctx.fillRect(bx + 4, by + 3, 4, 1);
        ctx.fillRect(bx + 6, by + 4, 1, 1);
        ctx.fillRect(bx + 5, by + 5, 1, 1);
        ctx.fillRect(bx + 4, by + 6, 4, 1);
        break;
    }
  }

  // ── Live details ────────────────────────────────────────────────────────

  private drawScreen(ctx: CanvasRenderingContext2D, desk: Desk, time: number) {
    {
      const sx = desk.x * TILE + 6;
      const sy = desk.y * TILE - 13;
      const owner = this.office.agents.find((a) => a.profile.desk === desk.index);
      const atDesk = owner && owner.spot?.id === desk.seat.id && !owner.path.length;
      if (!owner || !atDesk || owner.state === "idle") {
        // Asleep: a dim screen with a slow wandering dot.
        ctx.fillStyle = C.screenOff;
        ctx.fillRect(sx, sy, 20, 8);
        if (owner) {
          const t = Math.floor(time / 900) + desk.index * 5;
          ctx.fillStyle = "#3a4a6a";
          ctx.fillRect(sx + 2 + (t * 7) % 16, sy + 1 + (t * 3) % 6, 1, 1);
        }
        return;
      }
      ctx.fillStyle = owner.state === "error" ? "#3a1f2a" : C.screenOn;
      ctx.fillRect(sx, sy, 20, 8);
      if (owner.state === "error") {
        const on = Math.floor(time / 400) % 2 === 0;
        ctx.fillStyle = on ? C.error : "#8a3640";
        ctx.fillRect(sx + 2, sy + 2, 16, 1);
        ctx.fillRect(sx + 2, sy + 5, 9, 1);
        return;
      }
      const scrolling = owner.state === "working";
      const offset = scrolling ? Math.floor(time / 180) : Math.floor(desk.index * 3);
      const colors = [C.screenGlow, C.accent, "#e5c07b", C.success, "#c5c8d6"];
      for (let row = 0; row < 4; row++) {
        const n = offset + row + desk.index * 11;
        const indent = (n * 7) % 3;
        const len = 3 + ((n * 13) % 11);
        ctx.fillStyle = colors[(n * 5) % colors.length]!;
        ctx.fillRect(sx + 2 + indent * 2, sy + 1 + row * 2, Math.min(len, 16 - indent * 2), 1);
      }
      if (owner.state === "writing" || owner.state === "thinking") {
        // Cursor blinking on a paused editor.
        if (Math.floor(time / 500) % 2 === 0) {
          ctx.fillStyle = "#ffffff";
          ctx.fillRect(sx + 12, sy + 5, 1, 2);
        }
      }
      // Glow on the desk.
      ctx.fillStyle = "rgba(126, 200, 227, 0.06)";
      ctx.fillRect(sx - 2, sy + 9, 24, 8);
    }
  }

  private drawClock(ctx: CanvasRenderingContext2D) {
    const deco = this.office.world.wallDecos.find((d) => d.kind === "clock");
    if (!deco) return;
    const cx = deco.x * TILE + 8;
    const cy = deco.y * TILE + 12;
    const now = new Date();
    const minutes = now.getMinutes() + now.getSeconds() / 60;
    const hours = (now.getHours() % 12) + minutes / 60;
    pixelLine(ctx, cx, cy, minutes / 60, 5, C.ink);
    pixelLine(ctx, cx, cy, hours / 12, 3, C.error);
  }

  private drawSteam(ctx: CanvasRenderingContext2D, time: number) {
    const someone = this.office.agents.some((a) => a.spot?.kind === "coffee" && !a.path.length);
    if (!someone) return;
    const machine = this.office.world.furniture.find((f) => f.kind === "coffeeMachine");
    if (!machine) return;
    const x = machine.x * TILE + 7;
    const y = machine.y * TILE - 18;
    for (let i = 0; i < 3; i++) {
      const t = (time / 600 + i / 3) % 1;
      ctx.fillStyle = `rgba(255,255,255,${0.55 * (1 - t)})`;
      ctx.fillRect(Math.round(x + Math.sin((t + i) * 6) * 1.5), Math.round(y - t * 9), 1, 2);
    }
  }

  private drawLight(ctx: CanvasRenderingContext2D) {
    for (const f of this.office.world.furniture) {
      if (f.kind !== "lamp" || f.hidden) continue;
      const x = f.x * TILE + 8;
      const y = f.y * TILE - 10;
      const g = ctx.createRadialGradient(x, y, 2, x, y + 14, 40);
      g.addColorStop(0, "rgba(255, 214, 150, 0.16)");
      g.addColorStop(1, "rgba(255, 214, 150, 0)");
      ctx.fillStyle = g;
      ctx.fillRect(x - 44, y - 30, 88, 90);
    }
  }

  // ── Crisp overlays in screen space ──────────────────────────────────────

  private drawLabels(ctx: CanvasRenderingContext2D, cam: Camera, view: ViewState, dpr: number) {
    const s = cam.scale;
    ctx.save();
    ctx.font = `${Math.round(10.5 * dpr)}px "Inter Variable", system-ui, sans-serif`;
    ctx.textAlign = "center";
    ctx.textBaseline = "middle";
    for (const a of this.office.agents) {
      const featured = view.selectedId === a.profile.id || view.hoverId === a.profile.id;
      if (!featured && !view.showNames) continue;
      const sx = (a.x - cam.x) * s;
      const sy = (a.y - cam.y - (a.seated ? 25 : 28)) * s - 6 * dpr;
      const label = a.profile.name;
      const w = ctx.measureText(label).width + 10 * dpr;
      const h = 16 * dpr;
      const hasBubble = a.bubble && !a.path.length;
      const y = hasBubble ? sy - 15 * s : sy;
      ctx.globalAlpha = featured ? 1 : 0.78;
      ctx.fillStyle = featured ? "rgba(32, 26, 48, 0.92)" : "rgba(22, 18, 32, 0.72)";
      roundRect(ctx, sx - w / 2, y - h / 2, w, h, 4 * dpr);
      ctx.fill();
      if (view.selectedId === a.profile.id) {
        ctx.strokeStyle = "rgba(157, 140, 255, 0.8)";
        ctx.lineWidth = dpr;
        ctx.stroke();
      }
      ctx.fillStyle = "#ece9f3";
      ctx.fillText(label, sx, y + 0.5 * dpr);
    }
    ctx.restore();
  }

  /** The agent under a point in world coordinates, topmost first. */
  pick(wx: number, wy: number): string | null {
    let best: AgentRuntime | null = null;
    for (const a of this.office.agents) {
      const top = a.y - (a.seated ? 22 : 24);
      if (wx >= a.x - 7 && wx <= a.x + 7 && wy >= top && wy <= a.y + 2) {
        if (!best || a.y > best.y) best = a;
      }
    }
    return best?.profile.id ?? null;
  }
}

function pixelLine(ctx: CanvasRenderingContext2D, cx: number, cy: number, turn: number, length: number, color: string) {
  const angle = turn * Math.PI * 2 - Math.PI / 2;
  ctx.fillStyle = color;
  for (let i = 0; i <= length; i++) {
    ctx.fillRect(Math.round(cx + Math.cos(angle) * i), Math.round(cy + Math.sin(angle) * i), 1, 1);
  }
}

function roundRect(ctx: CanvasRenderingContext2D, x: number, y: number, w: number, h: number, r: number) {
  ctx.beginPath();
  ctx.moveTo(x + r, y);
  ctx.arcTo(x + w, y, x + w, y + h, r);
  ctx.arcTo(x + w, y + h, x, y + h, r);
  ctx.arcTo(x, y + h, x, y, r);
  ctx.arcTo(x, y, x + w, y, r);
  ctx.closePath();
}
