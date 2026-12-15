/**
 * Real agent sessions in the office (M5). Each session that shows activity takes over one office
 * agent: from then on that agent only moves for the session (the simulator leaves it alone), its
 * events are tagged `origin: "live"`, and its profile shows the session's model.
 */
import type { AgentEventEnvelope, AgentSessionId } from "@/core/agent/types";
import { relayAgentEventToOffice } from "./relayAdapter";
import type { OfficeEventListener, OfficeEventSource } from "./events";

export interface LiveAssignment {
  agentId: string;
  sessionId: AgentSessionId;
  title: string;
  model: string;
}

export class LiveAgentSource implements OfficeEventSource {
  readonly origin = "live" as const;
  private publish: OfficeEventListener | null = null;
  private bySession = new Map<AgentSessionId, LiveAssignment>();
  private lastActive = new Map<string, number>();
  private unsubscribe: (() => void) | null = null;

  constructor(
    /** Office agent ids, in the order they should be taken. */
    private agentIds: () => string[],
    /** Subscribes to Rust's agent events. */
    private subscribe: (handler: (e: AgentEventEnvelope) => void) => Promise<() => void>,
    /** Called whenever the set of live agents changes. */
    private onAssign: (assignments: LiveAssignment[]) => void,
  ) {}

  start(publish: OfficeEventListener) {
    this.publish = publish;
    let stopped = false;
    void this.subscribe((e) => this.handle(e)).then(
      (un) => (stopped ? un() : (this.unsubscribe = un)),
      () => undefined,
    );
    this.unsubscribe = () => {
      stopped = true;
    };
  }

  stop() {
    this.unsubscribe?.();
    this.unsubscribe = null;
    this.publish = null;
  }

  assignments(): LiveAssignment[] {
    return [...this.bySession.values()];
  }

  private assign(e: AgentEventEnvelope): LiveAssignment | null {
    const existing = this.bySession.get(e.sessionId);
    if (existing) return existing;
    const taken = new Set([...this.bySession.values()].map((a) => a.agentId));
    const ids = this.agentIds();
    let agentId = ids.find((id) => !taken.has(id));
    if (!agentId) {
      // Every desk is taken: the least recently active session gives its agent up.
      const oldest = [...this.bySession.values()].sort(
        (a, b) => (this.lastActive.get(a.agentId) ?? 0) - (this.lastActive.get(b.agentId) ?? 0),
      )[0];
      if (!oldest) return null;
      this.bySession.delete(oldest.sessionId);
      agentId = oldest.agentId;
    }
    const a: LiveAssignment = { agentId, sessionId: e.sessionId, title: "Agent session", model: "" };
    this.bySession.set(e.sessionId, a);
    this.onAssign(this.assignments());
    return a;
  }

  private handle(e: AgentEventEnvelope) {
    if (!this.publish) return;
    const ev = e.event;
    if (ev.type === "session-updated") {
      const a = this.bySession.get(e.sessionId);
      if (a) {
        a.title = ev.session.title;
        a.model = ev.session.model.modelId;
        this.onAssign(this.assignments());
      }
      return;
    }
    const office = relayAgentEventToOffice("", ev);
    if (!office) return;
    const a = this.assign(e);
    if (!a) return;
    this.lastActive.set(a.agentId, Date.now());
    if (office.type === "agent.started" && a.title !== "Agent session") office.task = a.title;
    this.publish({ ...office, agentId: a.agentId });
  }
}
