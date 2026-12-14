# ADR-0005: Relay Office is a Canvas 2D view driven by agent events

Status: accepted · 2026-12-14

## Context
Relay Office (Ctrl+6) shows agents as characters in a small pixel-art studio: they type at their
desks, think, take notes, walk over to talk, celebrate and slump on errors. Until M5 there is no
agent engine, so the office runs on simulated activity, but it has to be able to show real agents
later without being rewritten. It must not slow down or interfere with the rest of Relay.

## Options considered
- **Phaser 3.** A full game framework: scenes, tilemaps, sprite animation, physics and input.
  It adds about 1 MB of JavaScript and runs its own game loop and renderer next to React. Most
  of it (physics, audio, scene management, asset loader) would go unused, because the office is
  one screen with about twenty sprites.
- **PixiJS.** A WebGL renderer; smaller than Phaser but still a dependency and a second scene
  graph. It's built for thousands of sprites, which the office doesn't need.
- **Plain Canvas 2D (chosen).** One `<canvas>`, a requestAnimationFrame loop and procedural pixel
  art. No dependency, and full control over when the loop runs.

## Decision
The office is an isolated feature in `src/features/office/` with three layers:

```
engine/   framework-free: no React, no canvas
  events.ts       OfficeEvent union, OfficeEventSource interface, OfficeEventBus
  office.ts       Office: agents' state machine, movement (A*), conversations, activity log
  world.ts        tile map, rooms, furniture, spots (desks, sofa, meeting chairs…), pathfinding
  agents.ts       default agents and appearance customisation (localStorage)
  simulator.ts    SimulatedAgentSource: plausible fake activity, origin "simulated"
  relayAdapter.ts relayAgentEventToOffice(): core AgentEvent → OfficeEvent, origin "live"
art/      procedural pixel art, drawn once into cached offscreen canvases
render.ts OfficeRenderer: depth-sorted composition, screens, bubbles, labels, hit-testing
*.tsx     React: canvas host (camera, input), inspector, roster, customiser
```

- **Rendering.** Each frame is composed at 1 world pixel = 1 buffer pixel into a small offscreen
  buffer, then scaled by a whole number onto the visible canvas with smoothing off, so pixels
  stay square at every zoom. The static room (floors, walls, wall decorations) is drawn once.
  Sprites and furniture are sorted by their base y so characters pass in front of and behind
  desks correctly. Name labels are drawn afterwards at screen resolution so they stay sharp.
- **Performance.** The loop runs only while the Office area is visible and the window is in the
  foreground. While paused, it redraws only when something changes (selection, camera). The
  simulator pauses with it. React re-renders the side panel only when the office publishes a new
  snapshot, at most once per frame.
- **Events, not scripts.** Characters never act on their own initiative beyond idle wandering.
  Everything an agent "does" comes from an `OfficeEvent` on the bus:

  | Event | In the office |
  |---|---|
  | `agent.started` | walks to their desk, reads the task (thought bubble) |
  | `agent.thinking` | swivels round, thought bubble |
  | `agent.tool_called` | types at the computer, or writes on paper for note/plan tools |
  | `agent.message_sent` | walks over to the recipient; they face each other and take turns speaking |
  | `agent.message_received` | a small envelope (if the sender didn't walk over) |
  | `agent.task_completed` | celebrates, then rests |
  | `agent.error` | slumps at the desk; the screen flashes red |
  | `agent.idle` | free to wander to the sofa, kitchen, window or bookshelf |

## Simulated vs. live activity
Every event carries `origin: "simulated" | "live"`, and the office keeps it for every entry in an
agent's activity log. While the simulator is the only source:
- the Office header shows a **Simulated activity** badge;
- the inspector says plainly that the agent is not connected to its model or the workspace;
- every activity log line is tagged `sim`.

Speech and thought bubbles show abstract scribbles, never text, and task names come from a fixed
list of generic examples. The office never puts words in an agent's mouth or implies that agents
are collaborating when they aren't. User actions (sending an agent to a room) are logged
separately and never change an agent's work.

## Connecting real agents (M5)
1. Add an `OfficeEventSource` whose `origin` is `"live"`. It subscribes to the agent engine's
   session events (`core/agent`), maps each one with `relayAgentEventToOffice(agentId, event, task)`
   and publishes the non-null results to the bus. A `message_sent` from orchestration (one agent
   handing work to another) maps to `agent.message_sent`, with `to` set to the recipient agent's id.
2. Agent profiles (name, model, desk, appearance) come from the orchestrator's agent list instead
   of `DEFAULT_AGENTS`. The appearance customisations are already keyed by agent id.
3. In `OfficeArea.createOffice()`, start the live source and stop the simulator whenever a real
   engine is attached (or keep the simulator only for agents with no live session). The inspector
   warning and `sim` tags follow each event's origin, so they go away on their own; show the
   header badge only while the simulator runs.

The office, renderer and art don't change: they only consume `OfficeEvent`s.

## Consequences
- + No new dependency; the feature adds about 70 kB of minified JS. Nothing runs while the
  area is hidden.
- + The engine layer is testable without a DOM, and any event source can drive it.
- − Pixel art is code, not image files: changing a sprite means editing drawing code. A sprite
  sheet can replace a single `art/` module later without touching the rest.
- − Canvas content isn't reachable by screen readers. The roster and inspector carry the same
  information as accessible HTML.
