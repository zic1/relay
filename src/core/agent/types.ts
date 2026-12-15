import type { CommandRun } from "../exec/types";
import type { ModelRef } from "../models/types";
import type { WorkspaceId, WorkspacePath } from "../workspace/types";

/**
 * Agent mode (M5, ADR-0008). These mirror `src-tauri/src/agent/types.rs`: the engine (OpenCode)
 * runs as a sidecar under Rust's control, and the WebView only sees Relay's normalized shapes.
 */

export type AgentSessionId = string & { readonly __brand: "AgentSessionId" };

export interface AgentSession {
  id: AgentSessionId;
  workspaceId: WorkspaceId;
  title: string;
  model: ModelRef;
  /** The agent is working on a request in this session. */
  busy: boolean;
  createdAt: string;
  updatedAt: string;
}

export type EngineStatus =
  /** The engine binary isn't installed (`npm run fetch:opencode`). */
  | { state: "missing"; message: string }
  | { state: "stopped" }
  | { state: "starting" }
  | { state: "ready"; version: string }
  | { state: "crashed"; error: string };

export interface EngineStatusEvent {
  workspaceId: WorkspaceId;
  status: EngineStatus;
}

// ── Transcript ───────────────────────────────────────────────────────────────

export type ToolStatus = "running" | "completed" | "failed";

export type Part =
  | { type: "text"; text: string }
  | { type: "reasoning"; text: string }
  | { type: "tool"; callId: string; tool: string; summary: string; status: ToolStatus; output: string };

export type TranscriptItem =
  | { role: "user"; id: string; text: string; at: number }
  | { role: "assistant"; id: string; modelId: string | null; parts: Part[]; finish: string | null; at: number }
  | { role: "idle"; id: string; outcome: string; at: number };

// ── Permissions (everything but commands, which use the command panel) ─────────

export interface FileChange {
  path: WorkspacePath;
  /** added | modified | deleted, as the engine reported it. */
  status: string;
  /** Unified diff. */
  patch: string;
  additions: number;
  deletions: number;
}

export type PermissionRequest =
  | { kind: "edit"; id: string; sessionId: AgentSessionId; files: FileChange[] }
  | { kind: "read"; id: string; sessionId: AgentSessionId; paths: string[]; reason: string }
  | { kind: "web"; id: string; sessionId: AgentSessionId; action: string; targets: string[] }
  /** An engine action Relay doesn't know, described as plainly as the request allows. */
  | { kind: "other"; id: string; sessionId: AgentSessionId; action: string; targets: string[] };

// ── Events ──────────────────────────────────────────────────────────────────

export type TurnOutcome = "completed" | "cancelled" | "failed";

export type AgentEvent =
  | { type: "turn-started" }
  | { type: "text-delta"; messageId: string; ordinal: number; text: string }
  | { type: "reasoning-delta"; messageId: string; ordinal: number; text: string }
  | { type: "tool-started"; messageId: string; callId: string; tool: string; summary: string }
  | { type: "tool-finished"; messageId: string; callId: string; ok: boolean; output: string }
  | { type: "permission-requested"; request: PermissionRequest }
  | { type: "permission-resolved"; requestId: string; approved: boolean }
  | { type: "turn-finished"; outcome: TurnOutcome; error: string | null }
  | { type: "session-updated"; session: AgentSession };

export interface AgentEventEnvelope {
  sessionId: AgentSessionId;
  workspaceId: WorkspaceId;
  event: AgentEvent;
}

// ── Action log ────────────────────────────────────────────────────────────

export interface AgentAction {
  id: string;
  sessionId: AgentSessionId;
  /** permission-granted | permission-denied | permission-refused | command-reason | stopped | model-changed | deleted */
  kind: string;
  /** Exact and human-readable. Never contains secrets. */
  detail: string;
  at: string;
}

export interface SessionLog {
  actions: AgentAction[];
  /** Commands the agent asked for in this session, in order (from the command audit). */
  commands: CommandRun[];
}

export interface AgentService {
  status(workspaceId: WorkspaceId): Promise<EngineStatus>;
  start(workspaceId: WorkspaceId): Promise<EngineStatus>;
  list(workspaceId: WorkspaceId): Promise<AgentSession[]>;
  create(workspaceId: WorkspaceId, model: ModelRef): Promise<AgentSession>;
  setModel(sessionId: AgentSessionId, model: ModelRef): Promise<AgentSession>;
  delete(sessionId: AgentSessionId): Promise<void>;
  transcript(sessionId: AgentSessionId): Promise<TranscriptItem[]>;
  log(sessionId: AgentSessionId): Promise<SessionLog>;
  prompt(sessionId: AgentSessionId, text: string): Promise<void>;
  stop(sessionId: AgentSessionId): Promise<void>;
  pendingPermissions(workspaceId: WorkspaceId): Promise<PermissionRequest[]>;
  reply(requestId: string, approve: boolean, message?: string): Promise<void>;
  onStatus(handler: (event: EngineStatusEvent) => void): Promise<() => void>;
  onEvent(handler: (event: AgentEventEnvelope) => void): Promise<() => void>;
}
