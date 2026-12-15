import type { WorkspaceId } from "../workspace/types";

export type TerminalId = string & { readonly __brand: "TerminalId" };

export type TerminalStatus = { state: "running" } | { state: "exited"; code: number | null };

/** An interactive shell on a PTY, started by the user in a workspace (ADR-0010). */
export interface TerminalInfo {
  id: TerminalId;
  workspaceId: WorkspaceId;
  /** The shell's name, e.g. "pwsh". */
  shell: string;
  /** Absolute folder the shell started in: the workspace root. */
  cwd: string;
  status: TerminalStatus;
  /** Relay itself runs as administrator/root, so this shell does too. */
  elevated: boolean;
  cols: number;
  rows: number;
  createdAt: string;
}

export interface TerminalOutputEvent {
  id: TerminalId;
  /** Numbered from 0 per terminal; a snapshot's `nextSeq` continues the count. */
  seq: number;
  data: string;
}

export interface TerminalSnapshot {
  info: TerminalInfo;
  scrollback: string;
  nextSeq: number;
}

/**
 * Interactive terminals, backed by Rust (src-tauri/src/terminal). Rust picks the shell and the
 * folder; the WebView only names a workspace and sends what the user types.
 */
export interface TerminalService {
  create(workspaceId: WorkspaceId, cols: number, rows: number): Promise<TerminalInfo>;
  list(workspaceId: WorkspaceId): Promise<TerminalInfo[]>;
  snapshot(id: TerminalId): Promise<TerminalSnapshot>;
  write(id: TerminalId, data: string): Promise<void>;
  resize(id: TerminalId, cols: number, rows: number): Promise<void>;
  close(id: TerminalId): Promise<void>;
  onOutput(handler: (event: TerminalOutputEvent) => void): Promise<() => void>;
  onUpdated(handler: (info: TerminalInfo) => void): Promise<() => void>;
}
