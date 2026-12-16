import type { WorkspaceId } from "../workspace/types";

/** Mirrors `exec::types` / `exec::classify` / `exec::policy` in src-tauri (ADR-0004). */

export type CommandId = string & { readonly __brand: "CommandId" };

/** Ordered by severity. `blocked` can never run. */
export type Risk = "read" | "write" | "network" | "destructive" | "blocked";

export type Decision = "pending" | "auto-approved" | "approved" | "rejected" | "denied";

export type RunStatus =
  | "awaiting-approval"
  | "blocked"
  | "rejected"
  | "running"
  | "succeeded"
  | "failed"
  | "cancelled"
  | "timed-out"
  | "error"
  | "interrupted";

export type Origin = "user" | "agent";

/** A command request and its lifecycle. `command` and `args` are redacted copies. */
export interface CommandRun {
  id: CommandId;
  workspaceId: WorkspaceId;
  workspaceName: string;
  origin: Origin;
  /** The agent session that asked (agent commands only). */
  sessionId: string | null;
  command: string;
  program: string;
  args: string[];
  /** Workspace-relative working directory; "" is the workspace root. */
  cwd: string;
  risk: Risk;
  summary: string;
  reasons: string[];
  decision: Decision;
  status: RunStatus;
  exitCode: number | null;
  error: string | null;
  timeoutSecs: number;
  requestedAt: string;
  decidedAt: string | null;
  startedAt: string | null;
  finishedAt: string | null;
  outputTruncated: boolean;
}

export type OutputStream = "stdout" | "stderr" | "system";

export interface OutputChunk {
  stream: OutputStream;
  text: string;
}

export interface CommandDetail {
  run: CommandRun;
  output: OutputChunk[];
}

export interface CommandOutputEvent {
  id: CommandId;
  stream: OutputStream;
  text: string;
}

/** Classification of a command line without recording or running it. */
export interface CommandPreview {
  program: string;
  args: string[];
  risk: Risk;
  summary: string;
  reasons: string[];
}

export type ReadOnlyMode = "ask" | "auto";

/** Rules can only make agent commands stricter; there is no "allow" (ADR-0012). */
export type RuleAction = "ask" | "block";

export interface CommandRule {
  /** A command prefix, e.g. `git push`: same program, arguments starting with these. */
  pattern: string;
  action: RuleAction;
}

export interface ExecPolicy {
  readOnly: ReadOnlyMode;
  defaultTimeoutSecs: number;
  rules: CommandRule[];
}

export const LIVE_STATUSES: readonly RunStatus[] = ["awaiting-approval", "running"];

export function isLive(status: RunStatus): boolean {
  return LIVE_STATUSES.includes(status);
}

export interface CommandService {
  preview(workspaceId: WorkspaceId, command: string, cwd: string): Promise<CommandPreview>;
  request(workspaceId: WorkspaceId, command: string, cwd: string, timeoutSecs?: number): Promise<CommandRun>;
  /** Agent requests only: commands the user types run immediately. Only ever references a
   * pending request; the argv that runs is the one Rust stored. */
  approve(id: CommandId): Promise<CommandRun>;
  reject(id: CommandId): Promise<CommandRun>;
  cancel(id: CommandId): Promise<CommandRun>;
  live(): Promise<CommandRun[]>;
  get(id: CommandId): Promise<CommandDetail>;
  getPolicy(): Promise<ExecPolicy>;
  setPolicy(policy: ExecPolicy): Promise<ExecPolicy>;
}
