/**
 * Simulated activity for the demo cast. It produces the same `OfficeEvent`s a real agent will,
 * tagged `origin: "simulated"`, so the office cannot tell the difference and the UI can.
 *
 * It describes plausible *kinds* of work only. Nothing here talks to a model, reads the
 * workspace or claims to: conversations carry no content, just that two agents spoke.
 */
import type { AgentProfile } from "./agents";
import type { OfficeEvent, OfficeEventListener, OfficeEventSource, ToolKind } from "./events";

const TASKS: Record<string, string[]> = {
  Planner: ["Plan the settings screen", "Break down the export feature", "Outline the onboarding flow", "Plan the release checklist"],
  Builder: ["Build the search panel", "Add keyboard shortcuts", "Implement file previews", "Wire up the status bar"],
  Reviewer: ["Review the parser changes", "Review the new API surface", "Check the error messages", "Review the migration"],
  Tester: ["Write tests for the scheduler", "Reproduce the resize bug", "Test the import flow", "Check edge cases in paging"],
  Researcher: ["Compare caching strategies", "Survey diff algorithms", "Read up on CRDTs", "Benchmark JSON parsers"],
};

const TOOLS: { tool: string; kind: ToolKind; summaries: string[] }[] = [
  { tool: "edit", kind: "edit", summaries: ["updating a component", "refactoring a module", "fixing a type error", "renaming a function"] },
  { tool: "read", kind: "read", summaries: ["reading a source file", "reading the docs", "reading a test"] },
  { tool: "grep", kind: "search", summaries: ["searching for usages", "finding the entry point", "looking for TODOs"] },
  { tool: "bash", kind: "command", summaries: ["running the tests", "running the build", "running the linter"] },
  { tool: "webfetch", kind: "web", summaries: ["reading reference docs", "checking a changelog"] },
  { tool: "todowrite", kind: "notes", summaries: ["writing a plan", "updating the todo list", "jotting down findings"] },
];

const THOUGHTS = ["the approach", "edge cases", "the next step", "naming", "the trade-offs"];

const ERRORS = ["A test failed", "The build broke", "A command timed out", "Couldn't find the file it wanted"];

function pick<T>(items: readonly T[]): T {
  return items[Math.floor(Math.random() * items.length)]!;
}

function between(min: number, max: number) {
  return min + Math.random() * (max - min);
}

type Step = { delay: number; event: DistributiveOmit<OfficeEvent, "at" | "origin" | "agentId"> };
type DistributiveOmit<T, K extends PropertyKey> = T extends unknown ? Omit<T, K> : never;

/** Builds one task's worth of events for an agent. */
function script(agent: AgentProfile, others: AgentProfile[]): Step[] {
  const steps: Step[] = [];
  const task = pick(TASKS[agent.role] ?? TASKS.Builder!);
  steps.push({ delay: between(1000, 6000), event: { type: "agent.started", task } });
  steps.push({ delay: between(3500, 6000), event: { type: "agent.thinking", summary: pick(THOUGHTS) } });

  const count = Math.floor(between(3, 7));
  let talked = false;
  for (let i = 0; i < count; i++) {
    const roll = Math.random();
    if (!talked && others.length && roll < 0.22) {
      talked = true;
      const to = pick(others);
      steps.push({ delay: between(4000, 7000), event: { type: "agent.message_sent", to: to.id } });
      steps.push({ delay: 8000, event: { type: "agent.thinking", summary: pick(THOUGHTS) } });
      continue;
    }
    if (roll < 0.38) {
      steps.push({ delay: between(4000, 7000), event: { type: "agent.thinking", summary: pick(THOUGHTS) } });
      continue;
    }
    const t = pick(TOOLS);
    steps.push({ delay: between(4500, 9000), event: { type: "agent.tool_called", tool: t.tool, kind: t.kind, summary: pick(t.summaries) } });
  }

  if (Math.random() < 0.18) {
    steps.push({ delay: between(5000, 8000), event: { type: "agent.error", message: pick(ERRORS) } });
    steps.push({ delay: between(5000, 8000), event: { type: "agent.thinking", summary: "what went wrong" } });
    steps.push({ delay: between(4000, 7000), event: { type: "agent.tool_called", tool: "edit", kind: "edit", summary: "fixing the problem" } });
  }
  steps.push({ delay: between(5000, 9000), event: { type: "agent.task_completed", summary: task } });
  steps.push({ delay: 3000, event: { type: "agent.idle" } });
  // A break before the next task.
  steps.push({ delay: between(12000, 30000), event: { type: "agent.idle" } });
  return steps;
}

/** Drives every demo agent through endless simulated tasks on its own paused-aware clock. */
export class SimulatedAgentSource implements OfficeEventSource {
  readonly origin = "simulated" as const;
  private publish: OfficeEventListener | null = null;
  private timer: ReturnType<typeof setInterval> | null = null;
  private paused = false;
  private clock = 0;
  private queues = new Map<string, { at: number; step: Step }[]>();
  /** Agents driven by a real session: never scripted. */
  private live = new Set<string>();

  constructor(private agents: () => AgentProfile[]) {}

  start(publish: OfficeEventListener) {
    this.publish = publish;
    this.clock = 0;
    this.queues.clear();
    this.timer = setInterval(() => this.tick(100), 100);
  }

  stop() {
    if (this.timer) clearInterval(this.timer);
    this.timer = null;
    this.publish = null;
  }

  setPaused(paused: boolean) {
    this.paused = paused;
  }

  /** Hands these agents over to real sessions (and stops whatever they were pretending to do). */
  setLive(ids: Iterable<string>) {
    this.live = new Set(ids);
    for (const id of this.live) this.queues.delete(id);
  }

  private tick(ms: number) {
    if (this.paused || !this.publish) return;
    this.clock += ms;
    const agents = this.agents().filter((a) => !this.live.has(a.id));
    for (const agent of agents) {
      let queue = this.queues.get(agent.id);
      if (!queue?.length) {
        const others = agents.filter((a) => a.id !== agent.id);
        let at = this.clock;
        queue = script(agent, others).map((step) => {
          at += step.delay;
          return { at, step };
        });
        this.queues.set(agent.id, queue);
      }
      while (queue.length && queue[0]!.at <= this.clock) {
        const { step } = queue.shift()!;
        const base = { agentId: agent.id, at: Date.now(), origin: "simulated" as const };
        this.publish({ ...base, ...step.event } as OfficeEvent);
        if (step.event.type === "agent.message_sent") {
          this.publish({ agentId: step.event.to, at: Date.now(), origin: "simulated", type: "agent.message_received", from: agent.id });
        }
      }
    }
  }
}
