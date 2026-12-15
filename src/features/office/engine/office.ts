/**
 * The office simulation: turns `OfficeEvent`s into where each character goes and what it does.
 * Framework-free; the React layer reads `snapshot()` and the renderer reads `agents` every frame.
 */
import type { AgentProfile, Appearance } from "./agents";
import { describeEvent, type EventOrigin, type OfficeEvent } from "./events";
import {
  buildWorld,
  type Dir,
  findPath,
  nearbyFreeTile,
  ROOMS,
  type RoomId,
  roomAt,
  type Spot,
  TILE,
  tileOf,
  WORLD_W,
  type World,
} from "./world";

/** What the agent is doing, as shown in the inspector and animated on screen. */
export type AgentState = "idle" | "walking" | "working" | "thinking" | "writing" | "talking" | "success" | "error";

export type BubbleKind = "thought" | "speech" | "error" | "success" | "mail" | "zzz";

export interface ActivityEntry {
  id: number;
  at: number;
  text: string;
  origin: EventOrigin;
  type: OfficeEvent["type"] | "office";
}

/** Work states the agent returns to after an interruption (a conversation, a walk). */
type WorkState = Extract<AgentState, "working" | "thinking" | "writing" | "error" | "idle">;

export interface AgentRuntime {
  profile: AgentProfile;
  x: number;
  y: number;
  dir: Dir;
  /** Waypoints in world px. */
  path: { x: number; y: number }[];
  state: AgentState;
  /** What to do once the current walk ends. */
  arrive: { state: AgentState; spot: Spot | null; facing?: Dir; faceAgent?: string } | null;
  spot: Spot | null;
  seated: boolean;
  work: WorkState;
  /** What the current work state is about (shown once any interruption ends). */
  workActivity: string;
  task: string | null;
  activity: string;
  /** Origin of the most recent event that changed this agent. */
  origin: EventOrigin | null;
  bubble: BubbleKind | null;
  /** Sim time when a short-lived bubble (mail) disappears; 0 = stays. */
  bubbleUntil: number;
  talkingWith: string | null;
  /** In a conversation, whether the listener has already answered. */
  answered: boolean;
  /** Sim time (ms) when a timed state ends. */
  until: number;
  stateSince: number;
  nextWander: number;
  /** Sim time until which a user-sent agent stays where it was sent; 0 = not held. */
  awayUntil: number;
  blinkAt: number;
  log: ActivityEntry[];
}

export interface AgentSnapshot {
  id: string;
  profile: AgentProfile;
  state: AgentState;
  task: string | null;
  activity: string;
  room: RoomId | null;
  origin: EventOrigin | null;
  talkingWith: string | null;
  log: ActivityEntry[];
}

const WALK_SPEED = 42; // px per second
const TALK_MS = 4200;
/** How long an agent the user sent to another room stays there. */
const AWAY_MS = 25_000;
const SUCCESS_MS = 2600;
const LOG_LIMIT = 40;

let entryId = 0;

export class Office {
  readonly world: World = buildWorld();
  readonly agents: AgentRuntime[];
  /** Simulation clock in ms; only advances while running. */
  time = 0;
  private listeners = new Set<() => void>();
  private cachedSnapshot: AgentSnapshot[] | null = null;
  private dirty = false;

  constructor(profiles: AgentProfile[]) {
    this.agents = profiles.map((profile, i) => {
      const seat = this.world.desks[profile.desk]?.seat ?? this.world.desks[0]!.seat;
      return {
        profile,
        x: seat.px,
        y: seat.py,
        dir: seat.facing,
        path: [],
        state: "idle",
        arrive: null,
        spot: seat,
        seated: true,
        work: "idle",
        workActivity: "At their desk",
        task: null,
        activity: "At their desk",
        origin: null,
        bubble: null,
        bubbleUntil: 0,
        talkingWith: null,
        answered: false,
        until: 0,
        stateSince: 0,
        nextWander: 4000 + i * 2500,
        awayUntil: 0,
        blinkAt: 1000 + i * 700,
        log: [],
      };
    });
  }

  // ── Subscriptions for the UI ────────────────────────────────────────────

  subscribe = (listener: () => void) => {
    this.listeners.add(listener);
    return () => this.listeners.delete(listener);
  };

  snapshot = (): AgentSnapshot[] => {
    if (!this.cachedSnapshot) {
      this.cachedSnapshot = this.agents.map((a) => {
        const t = tileOf(a.x, a.y);
        return {
          id: a.profile.id,
          profile: a.profile,
          state: a.state,
          task: a.task,
          activity: a.activity,
          room: roomAt(t.x, t.y),
          origin: a.origin,
          talkingWith: a.talkingWith,
          log: a.log,
        };
      });
    }
    return this.cachedSnapshot;
  };

  private changed() {
    this.cachedSnapshot = null;
    this.dirty = true;
  }

  /** Notifies the UI at most once per call (called once per frame, and after events). */
  flush() {
    if (!this.dirty) return;
    this.dirty = false;
    for (const l of this.listeners) l();
  }

  agent(id: string): AgentRuntime | undefined {
    return this.agents.find((a) => a.profile.id === id);
  }

  nameOf = (id: string) => this.agent(id)?.profile.name ?? id;

  // ── Customization ───────────────────────────────────────────────────────

  updateProfile(id: string, change: { name?: string; appearance?: Appearance; model?: string }) {
    const a = this.agent(id);
    if (!a) return;
    a.profile = {
      ...a.profile,
      ...(change.name ? { name: change.name } : {}),
      ...(change.appearance ? { appearance: change.appearance } : {}),
      ...(change.model ? { model: change.model } : {}),
    };
    this.changed();
    this.flush();
  }

  // ── Events ──────────────────────────────────────────────────────────────

  handle(event: OfficeEvent) {
    const a = this.agent(event.agentId);
    if (!a) return;
    a.origin = event.origin;
    this.log(a, describeEvent(event, this.nameOf), event.origin, event.type);

    switch (event.type) {
      case "agent.started":
        a.task = event.task;
        if (!a.talkingWith) a.bubble = null;
        this.goWork(a, "thinking", "Reading the task");
        break;
      case "agent.thinking":
        this.goWork(a, "thinking", event.summary ? `Thinking about ${event.summary}` : "Thinking");
        break;
      case "agent.tool_called":
        this.goWork(a, event.kind === "notes" ? "writing" : "working", `${event.tool}: ${event.summary}`);
        break;
      case "agent.message_sent":
        this.startConversation(a, event.to, event.summary);
        break;
      case "agent.message_received":
        // The sender walks over when it sent the message from inside the office; otherwise the
        // message just arrives.
        if (this.agent(event.from)?.talkingWith !== a.profile.id && a.state !== "talking") {
          this.setBubble(a, "mail", 2500);
        }
        break;
      case "agent.task_completed":
        a.work = "idle";
        a.workActivity = "Task completed";
        if (a.talkingWith) break; // no celebration in the middle of a conversation
        this.setState(a, "success", "Task completed", SUCCESS_MS);
        a.bubble = "success";
        break;
      case "agent.error":
        a.work = "error";
        a.workActivity = event.message;
        if (!a.path.length && a.state !== "talking") this.setState(a, "error", event.message);
        else if (a.state !== "talking") a.activity = event.message;
        if (!a.talkingWith) a.bubble = "error";
        break;
      case "agent.idle":
        a.task = null;
        a.work = "idle";
        a.workActivity = "Taking a break";
        if (!a.talkingWith && a.state !== "success") {
          this.setState(a, "idle", "Taking a break");
          a.bubble = null;
          a.nextWander = this.time + 1500;
        }
        break;
    }
    this.changed();
    this.flush();
  }

  private log(a: AgentRuntime, text: string, origin: EventOrigin, type: ActivityEntry["type"]) {
    a.log = [{ id: ++entryId, at: Date.now(), text, origin, type }, ...a.log].slice(0, LOG_LIMIT);
  }

  private setState(a: AgentRuntime, state: AgentState, activity: string, durationMs = 0) {
    a.state = state;
    a.activity = activity;
    a.stateSince = this.time;
    a.until = durationMs ? this.time + durationMs : 0;
    this.changed();
  }

  private setBubble(a: AgentRuntime, bubble: BubbleKind, ms: number) {
    a.bubble = bubble;
    a.bubbleUntil = this.time + ms;
  }

  private deskOf(a: AgentRuntime): Spot {
    return this.world.desks[a.profile.desk]?.seat ?? this.world.desks[0]!.seat;
  }

  /** Go to the desk (if not there) and then work in `state`. */
  private goWork(a: AgentRuntime, state: WorkState, activity: string) {
    a.work = state;
    a.workActivity = activity;
    if (a.talkingWith) return; // resumes after the conversation
    a.activity = activity;
    const desk = this.deskOf(a);
    a.bubble = state === "thinking" ? "thought" : null;
    if (this.time < a.awayUntil) {
      // The user sent them somewhere: stay put until the hold ends.
      a.activity = `${activity} (away from desk)`;
      this.changed();
      return;
    }
    if (a.spot?.id === desk.id && !a.path.length) {
      this.applyWork(a, desk);
    } else {
      this.walkTo(a, desk, { state, spot: desk });
      a.activity = `${activity} (heading to desk)`;
    }
  }

  /** Sitting at the desk in the current work state. */
  private applyWork(a: AgentRuntime, desk: Spot) {
    a.seated = true;
    a.spot = desk;
    switch (a.work) {
      case "thinking":
        a.dir = "down"; // swivels round to think
        a.bubble = "thought";
        break;
      case "writing":
        a.dir = desk.px < 13 * TILE ? "right" : "left";
        a.bubble = null;
        break;
      case "error":
        a.dir = "down";
        a.bubble = "error";
        break;
      default:
        a.dir = "up";
        if (a.bubble === "thought") a.bubble = null;
    }
    this.setState(a, a.work, a.workActivity);
  }

  private startConversation(a: AgentRuntime, toId: string, summary?: string) {
    const b = this.agent(toId);
    if (!b || b === a) return;
    if (b.talkingWith && b.talkingWith !== a.profile.id) {
      // Busy in another conversation: the message is just sent.
      this.setBubble(a, "speech", 1800);
      return;
    }
    const taken = this.occupiedTiles(a);
    const bt = tileOf(b.x, b.y);
    const at = tileOf(a.x, a.y);
    const target = nearbyFreeTile(this.world, bt, taken, at);
    a.activity = `Going to talk with ${b.profile.name}${summary ? ` about ${summary}` : ""}`;
    if (!target) {
      // Nowhere to stand: talk from where they are.
      this.beginTalk(a, b);
      return;
    }
    this.walkTo(
      a,
      { px: target.x * TILE + 8, py: target.y * TILE + 13, tx: target.x, ty: target.y, facing: "down", seated: false, id: "talk", kind: "plant", room: "studio" },
      { state: "talking", spot: null, faceAgent: b.profile.id },
    );
    a.talkingWith = b.profile.id;
    this.changed();
  }

  private beginTalk(a: AgentRuntime, b: AgentRuntime) {
    a.talkingWith = b.profile.id;
    b.talkingWith = a.profile.id;
    a.dir = faceToward(a, b);
    // The listener turns round on their chair, or stops if they were walking.
    if (b.path.length) {
      b.path = [];
      b.arrive = null;
      b.spot = null;
      b.seated = false;
    }
    b.dir = faceToward(b, a);
    this.setState(a, "talking", `Talking with ${b.profile.name}`, TALK_MS);
    // Only the one who started the conversation keeps time.
    this.setState(b, "talking", `Talking with ${a.profile.name}`);
    a.answered = false;
    a.bubble = "speech";
    b.bubble = null;
  }

  private endTalk(a: AgentRuntime) {
    const partnerId = a.talkingWith;
    a.talkingWith = null;
    a.bubble = null;
    this.resume(a);
    const b = partnerId ? this.agent(partnerId) : undefined;
    if (b && b.talkingWith === a.profile.id) {
      b.talkingWith = null;
      b.bubble = null;
      this.resume(b);
    }
  }

  /** Back to whatever the agent was doing before an interruption. */
  private resume(a: AgentRuntime) {
    if (a.work === "idle") {
      this.setState(a, "idle", a.task ? "Waiting" : "Taking a break");
      if (!a.seated) a.nextWander = this.time + 800;
      return;
    }
    const desk = this.deskOf(a);
    if (a.spot?.id === desk.id) this.applyWork(a, desk);
    else this.walkTo(a, desk, { state: a.work, spot: desk });
  }

  private occupiedTiles(except: AgentRuntime): Set<number> {
    const taken = new Set<number>();
    for (const o of this.agents) {
      if (o === except) continue;
      const t = tileOf(o.x, o.y);
      taken.add(t.y * WORLD_W + t.x);
      const last = o.path.at(-1);
      if (last) {
        const lt = tileOf(last.x, last.y);
        taken.add(lt.y * WORLD_W + lt.x);
      }
    }
    return taken;
  }

  private walkTo(a: AgentRuntime, spot: Spot, arrive: NonNullable<AgentRuntime["arrive"]>) {
    const start = this.standingTile(a);
    const tiles = findPath(this.world, start, { x: spot.tx, y: spot.ty });
    a.spot = null;
    a.seated = false;
    a.arrive = arrive;
    if (!tiles) {
      // Unreachable (should not happen with this floor plan): teleport rather than get stuck.
      a.x = spot.px;
      a.y = spot.py;
      this.arrived(a);
      return;
    }
    a.path = tiles.map((t) => ({ x: t.x * TILE + 8, y: t.y * TILE + 13 }));
    a.path.push({ x: spot.px, y: spot.py });
    this.setState(a, "walking", a.activity);
  }

  /** The walkable tile the agent is standing on (seats behind desks count as walkable). */
  private standingTile(a: AgentRuntime) {
    const t = tileOf(a.x, a.y);
    if (this.world.walkable[t.y]?.[t.x]) return t;
    const spot = a.spot;
    return spot ? { x: spot.tx, y: spot.ty } : t;
  }

  private arrived(a: AgentRuntime) {
    const arrive = a.arrive;
    a.arrive = null;
    if (!arrive) {
      this.setState(a, "idle", a.activity);
      return;
    }
    a.spot = arrive.spot;
    a.seated = arrive.spot?.seated ?? false;
    if (arrive.spot) a.dir = arrive.spot.facing;
    if (arrive.faceAgent) {
      const b = this.agent(arrive.faceAgent);
      if (b) {
        this.beginTalk(a, b);
        return;
      }
    }
    if (arrive.state === "idle") {
      const here = arrive.spot ? idleActivity(arrive.spot) : "Taking a break";
      this.setState(a, "idle", a.work !== "idle" && this.time < a.awayUntil ? `${a.workActivity} (away from desk)` : here);
      a.nextWander = this.time + 7000 + Math.random() * 9000;
      return;
    }
    if (arrive.spot && arrive.spot.kind === "desk") this.applyWork(a, arrive.spot);
    else this.setState(a, arrive.state, a.activity);
  }

  // ── Movement commands from the UI ───────────────────────────────────────

  /** Sends an agent to a room (visual only). They stay there for AWAY_MS, then go back to any ongoing work. */
  sendTo(id: string, room: RoomId) {
    const a = this.agent(id);
    if (!a || a.state === "talking") return;
    const reserved = this.reservedSpots(a);
    const choices = this.world.spots.filter((s) => s.room === room && s.kind !== "desk" && !reserved.has(s.id));
    const desk = this.deskOf(a);
    const target = room === "studio" ? desk : choices[Math.floor(Math.random() * choices.length)];
    if (!target) return;
    a.awayUntil = room === "studio" ? 0 : this.time + AWAY_MS;
    a.nextWander = Math.max(a.nextWander, a.awayUntil);
    this.log(a, `Sent to the ${ROOMS.find((r) => r.id === room)?.name ?? room}`, "live", "office");
    if (target.id === desk.id && a.work !== "idle") this.walkTo(a, desk, { state: a.work, spot: desk });
    else this.walkTo(a, target, { state: "idle", spot: target });
    a.activity = `Walking to the ${ROOMS.find((r) => r.id === room)?.name.toLowerCase() ?? room}`;
    this.changed();
    this.flush();
  }

  private reservedSpots(except: AgentRuntime): Set<string> {
    const ids = new Set<string>();
    for (const o of this.agents) {
      if (o === except) continue;
      if (o.spot) ids.add(o.spot.id);
      if (o.arrive?.spot) ids.add(o.arrive.spot.id);
      ids.add(this.deskOf(o).id);
    }
    return ids;
  }

  // ── Per-frame update ────────────────────────────────────────────────────

  update(dtMs: number) {
    this.time += dtMs;
    for (const a of this.agents) {
      this.move(a, dtMs);
      if (a.bubbleUntil && this.time > a.bubbleUntil) {
        a.bubbleUntil = 0;
        if (a.bubble === "mail" || (a.bubble === "speech" && a.state !== "talking")) a.bubble = null;
      }
      if (a.until && this.time >= a.until) {
        a.until = 0;
        if (a.state === "talking") {
          if (a.talkingWith && this.agent(a.talkingWith)?.talkingWith === a.profile.id) {
            // Take turns: the listener answers once, then the conversation ends.
            const b = this.agent(a.talkingWith)!;
            if (a.bubble === "speech" && !a.answered) {
              a.answered = true;
              a.bubble = null;
              b.bubble = "speech";
              a.until = this.time + 2200;
              b.until = 0;
              continue;
            }
            a.answered = false;
          }
          this.endTalk(a);
        } else if (a.state === "success") {
          a.bubble = null;
          this.setState(a, "idle", a.task ? "Waiting" : "Finished; taking a break");
          a.task = null;
          a.nextWander = this.time + 2000;
        }
      }
      if (a.awayUntil && this.time >= a.awayUntil) {
        a.awayUntil = 0;
        if (a.work !== "idle" && a.state !== "talking" && !a.path.length) this.goWork(a, a.work, a.workActivity);
      }
      // Idle agents wander between pleasant spots now and then.
      if (a.state === "idle" && a.work === "idle" && !a.path.length && this.time >= a.nextWander) {
        this.wander(a);
      }
      if (this.time >= a.blinkAt) a.blinkAt = this.time + 2200 + Math.random() * 3800;
    }
  }

  private wander(a: AgentRuntime) {
    const reserved = this.reservedSpots(a);
    const options = this.world.spots.filter((s) => s.kind !== "desk" && !reserved.has(s.id) && s.id !== a.spot?.id);
    const desk = this.deskOf(a);
    const pool = Math.random() < 0.25 && a.spot?.id !== desk.id ? [desk] : options;
    const target = pool[Math.floor(Math.random() * pool.length)];
    if (!target) {
      a.nextWander = this.time + 5000;
      return;
    }
    a.activity = target.kind === "desk" ? "Heading back to their desk" : wanderActivity(target);
    this.walkTo(a, target, { state: "idle", spot: target });
  }

  private move(a: AgentRuntime, dtMs: number) {
    if (!a.path.length) return;
    let budget = (WALK_SPEED * dtMs) / 1000;
    while (budget > 0 && a.path.length) {
      const next = a.path[0]!;
      const dx = next.x - a.x;
      const dy = next.y - a.y;
      const dist = Math.hypot(dx, dy);
      if (dist > 0.01) {
        if (Math.abs(dx) > Math.abs(dy)) a.dir = dx > 0 ? "right" : "left";
        else a.dir = dy > 0 ? "down" : "up";
      }
      if (dist <= budget) {
        a.x = next.x;
        a.y = next.y;
        a.path.shift();
        budget -= dist;
      } else {
        a.x += (dx / dist) * budget;
        a.y += (dy / dist) * budget;
        budget = 0;
      }
    }
    if (!a.path.length) {
      this.arrived(a);
      this.changed();
    }
  }
}

function faceToward(a: { x: number; y: number }, b: { x: number; y: number }): Dir {
  const dx = b.x - a.x;
  const dy = b.y - a.y;
  if (Math.abs(dx) >= Math.abs(dy)) return dx >= 0 ? "right" : "left";
  return dy >= 0 ? "down" : "up";
}

function wanderActivity(spot: Spot): string {
  switch (spot.kind) {
    case "coffee":
      return "Getting a coffee";
    case "cooler":
      return "Getting some water";
    case "window":
      return "Looking out of the window";
    case "shelf":
      return "Browsing the bookshelf";
    case "sofa":
      return "Taking a break on the sofa";
    case "meeting":
      return "Sitting in the meeting room";
    case "whiteboard":
      return "Looking at the whiteboard";
    default:
      return "Stretching their legs";
  }
}

function idleActivity(spot: Spot): string {
  switch (spot.kind) {
    case "coffee":
      return "Having a coffee";
    case "cooler":
      return "At the water cooler";
    case "window":
      return "Looking out of the window";
    case "shelf":
      return "Browsing the bookshelf";
    case "sofa":
      return "Relaxing on the sofa";
    case "meeting":
      return "Sitting in the meeting room";
    case "whiteboard":
      return "Studying the whiteboard";
    case "desk":
      return "At their desk";
    default:
      return "Taking a break";
  }
}
