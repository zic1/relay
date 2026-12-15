/**
 * How real agent activity reaches the office (M5). Rust sends normalized `AgentEvent`s
 * (`core/agent/types.ts`); `LiveAgentSource` gives each session an office agent and publishes
 * what this maps them to.
 */
import type { AgentEvent } from "@/core/agent/types";
import type { OfficeEvent, ToolKind } from "./events";

export function relayAgentEventToOffice(agentId: string, event: AgentEvent, task?: string): OfficeEvent | null {
  const base = { agentId, at: Date.now(), origin: "live" as const };
  switch (event.type) {
    case "turn-started":
      return { ...base, type: "agent.started", task: task ?? "New request" };
    case "reasoning-delta":
      return { ...base, type: "agent.thinking" };
    case "tool-started":
      return { ...base, type: "agent.tool_called", tool: event.tool, kind: toolKind(event.tool), summary: event.summary };
    case "tool-finished":
      return event.ok ? null : { ...base, type: "agent.error", message: firstLine(event.output) || "A tool failed" };
    case "turn-finished":
      if (event.outcome === "completed") return { ...base, type: "agent.task_completed" };
      if (event.outcome === "failed") return { ...base, type: "agent.error", message: event.error ?? "The turn failed" };
      return { ...base, type: "agent.idle" };
    // Text streaming, permissions and session updates don't move anyone.
    default:
      return null;
  }
}

function firstLine(text: string): string {
  return (text.split("\n").find((l) => l.trim()) ?? "").slice(0, 120);
}

/** Maps engine tool names (OpenCode's built-ins first) to an animation. */
export function toolKind(tool: string): ToolKind {
  const t = tool.toLowerCase();
  if (["edit", "write", "patch", "multiedit"].includes(t)) return "edit";
  if (["read", "list", "ls"].includes(t)) return "read";
  if (["grep", "glob", "search", "codesearch"].includes(t)) return "search";
  if (["bash", "shell", "command", "relay_run_command"].includes(t)) return "command";
  if (["webfetch", "websearch", "fetch"].includes(t)) return "web";
  if (["todowrite", "todoread", "plan", "note"].includes(t)) return "notes";
  return "other";
}
