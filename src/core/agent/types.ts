import type { ModelRef } from "../models/types";
import type { TokenUsage } from "../providers/types";
import type { ChangeSet, WorkspaceId, WorkspacePath } from "../workspace/types";

export type AgentSessionId = string & { readonly __brand: "AgentSessionId" };
export type EngineId = "opencode" | (string & {});

export type SessionMode =
  /** Plain conversation, no tools. Works with any model. */
  | "chat"
  /** Tools enabled; requires `capabilities.toolCalling`. */
  | "agent";

export interface AgentSession {
  id: AgentSessionId;
  workspaceId: WorkspaceId;
  engineId: EngineId;
  mode: SessionMode;
  model: ModelRef;
  title: string;
  createdAt: string;
  updatedAt: string;
}

// ── Permissions ──────────────────────────────────────────────────────────

export type RiskLevel = "read" | "write" | "destructive" | "network";

export type PermissionRequest =
  | {
      kind: "command";
      id: string;
      command: string;
      cwd: WorkspacePath;
      risk: RiskLevel;
      /** Why the agent wants to run it, if it said. */
      reason?: string;
    }
  | { kind: "edit"; id: string; paths: WorkspacePath[]; changeSetId: string }
  | { kind: "fetch"; id: string; url: string }
  /** An engine permission Relay does not recognize. Rejected unless the user approves it. */
  | { kind: "other"; id: string; engineType: string; summary: string };

export type PermissionDecision =
  | { decision: "allow-once" }
  /** Creates a stored rule; shown and revocable in Settings → Permissions. */
  | { decision: "allow-always"; scope: "session" | "workspace" }
  | { decision: "deny"; message?: string };

// ── Events emitted by an engine, normalized ─────────────────────────────────

export type AgentEvent =
  | { type: "turn-started"; turnId: string }
  | { type: "text-delta"; turnId: string; text: string }
  | { type: "reasoning-delta"; turnId: string; text: string }
  | { type: "tool-started"; turnId: string; callId: string; tool: string; summary: string }
  | { type: "tool-finished"; turnId: string; callId: string; ok: boolean; output: string }
  | { type: "permission-requested"; turnId: string; request: PermissionRequest }
  | { type: "changes-proposed"; turnId: string; changeSet: ChangeSet }
  | { type: "usage"; turnId: string; usage: TokenUsage }
  | { type: "turn-finished"; turnId: string; outcome: "completed" | "cancelled" | "failed"; error?: string }
  | { type: "engine-status"; status: EngineStatus };

export type EngineStatus =
  | { state: "stopped" }
  | { state: "starting" }
  | { state: "ready"; version: string }
  | { state: "crashed"; error: string; restartable: boolean };

// ── Action log (append-only) ─────────────────────────────────────────────────

export type AgentActionKind =
  | "file-read"
  | "file-write"
  | "command-requested"
  | "command-executed"
  | "permission-granted"
  | "permission-denied"
  | "change-accepted"
  | "change-rejected";

export interface AgentAction {
  id: string;
  sessionId: AgentSessionId;
  turnId: string;
  kind: AgentActionKind;
  /** Human-readable, exact (e.g. the full command line). */
  detail: string;
  at: string;
}

// ── Engine contract ───────────────────────────────────────────────────────

export interface CreateSessionInput {
  workspaceId: WorkspaceId;
  mode: SessionMode;
  model: ModelRef;
  title?: string;
}

export interface PromptInput {
  sessionId: AgentSessionId;
  text: string;
  /** Files the user attached explicitly as context. */
  attachments?: WorkspacePath[];
}

/**
 * An agent engine (OpenCode first). Implementations live in `engines/<id>`
 * and reach their backend through Rust (ADR-0001), never directly over HTTP.
 */
export interface AgentEngine {
  readonly id: EngineId;
  status(): Promise<EngineStatus>;
  start(workspaceId: WorkspaceId): Promise<void>;
  stop(workspaceId: WorkspaceId): Promise<void>;

  createSession(input: CreateSessionInput): Promise<AgentSession>;
  listSessions(workspaceId: WorkspaceId): Promise<AgentSession[]>;
  deleteSession(id: AgentSessionId): Promise<void>;
  setModel(id: AgentSessionId, model: ModelRef): Promise<void>;

  /** Starts a turn; progress arrives via `subscribe`. Resolves with the turn id. */
  prompt(input: PromptInput): Promise<string>;
  cancel(id: AgentSessionId): Promise<void>;
  respondToPermission(id: AgentSessionId, requestId: string, decision: PermissionDecision): Promise<void>;

  subscribe(id: AgentSessionId, onEvent: (event: AgentEvent) => void): Promise<() => void>;
}
