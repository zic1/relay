/**
 * The office is driven only by these events. The renderer never invents activity on its own:
 * idle wandering is the one exception, and it only happens while an agent has nothing to do.
 *
 * Today the events come from `SimulatedAgentSource`. Real Relay agents will publish the same
 * events through `relayAgentEventToOffice` (see `relayAdapter.ts`) once agent mode lands (M5).
 */

/** Where an event came from. The UI labels every simulated event as such. */
export type EventOrigin = "simulated" | "live";

/** What kind of tool an agent used; decides the animation (typing vs. writing notes). */
export type ToolKind = "edit" | "read" | "search" | "command" | "web" | "notes" | "other";

interface EventBase {
  agentId: string;
  /** `Date.now()` when the event happened. */
  at: number;
  origin: EventOrigin;
}

export type OfficeEvent = EventBase &
  (
    | { type: "agent.started"; task: string }
    | { type: "agent.thinking"; summary?: string }
    | { type: "agent.tool_called"; tool: string; kind: ToolKind; summary: string }
    | { type: "agent.message_sent"; to: string; summary?: string }
    | { type: "agent.message_received"; from: string; summary?: string }
    | { type: "agent.task_completed"; summary?: string }
    | { type: "agent.error"; message: string }
    /** The agent has nothing to do (between tasks). */
    | { type: "agent.idle" }
  );

export type OfficeEventType = OfficeEvent["type"];

export type OfficeEventListener = (event: OfficeEvent) => void;

/** Anything that produces office events: the simulator now, real agent sessions later. */
export interface OfficeEventSource {
  readonly origin: EventOrigin;
  start(publish: OfficeEventListener): void;
  stop(): void;
  /** Sources may pause their own clock while the office is paused. */
  setPaused?(paused: boolean): void;
}

/** A minimal pub/sub hub. Sources publish into it; the office simulation subscribes. */
export class OfficeEventBus {
  private listeners = new Set<OfficeEventListener>();

  publish = (event: OfficeEvent) => {
    for (const listener of this.listeners) listener(event);
  };

  subscribe(listener: OfficeEventListener): () => void {
    this.listeners.add(listener);
    return () => this.listeners.delete(listener);
  }
}

/** Short human-readable description of an event, for the activity log. */
export function describeEvent(event: OfficeEvent, nameOf: (id: string) => string): string {
  switch (event.type) {
    case "agent.started":
      return `Started: ${event.task}`;
    case "agent.thinking":
      return event.summary ? `Thinking: ${event.summary}` : "Thinking";
    case "agent.tool_called":
      return `${event.tool}: ${event.summary}`;
    case "agent.message_sent":
      return `Messaged ${nameOf(event.to)}${event.summary ? `: ${event.summary}` : ""}`;
    case "agent.message_received":
      return `Message from ${nameOf(event.from)}${event.summary ? `: ${event.summary}` : ""}`;
    case "agent.task_completed":
      return event.summary ? `Completed: ${event.summary}` : "Completed the task";
    case "agent.error":
      return `Error: ${event.message}`;
    case "agent.idle":
      return "Idle";
  }
}
