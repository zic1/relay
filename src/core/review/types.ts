import type { AgentSessionId } from "../agent/types";
import type { WorkspaceId, WorkspacePath } from "../workspace/types";

export type ChangeKind = "added" | "modified" | "deleted" | "renamed" | "typechange" | "untracked" | "conflicted";

export interface ChangedFile {
  path: WorkspacePath;
  kind: ChangeKind;
  /** Absent when there were too many files to count. */
  additions: number | null;
  deletions: number | null;
  binary: boolean;
}

export type RepoStatus =
  | { state: "not-repository" }
  | { state: "unsupported"; reason: string }
  | {
      state: "ready";
      branch: string | null;
      /** Short commit id; null before the first commit. */
      head: string | null;
      /** "merge", "rebase"... while one is in progress. */
      operation: string | null;
      staged: ChangedFile[];
      unstaged: ChangedFile[];
      truncated: boolean;
    };

export type LineKind = "context" | "add" | "delete";

export interface DiffLine {
  kind: LineKind;
  oldNo: number | null;
  newNo: number | null;
  text: string;
  noNewline: boolean;
}

export type HunkId = string & { readonly __brand: "HunkId" };

export interface Hunk {
  /** Content-based: Rust only applies a hunk whose content still matches. */
  id: HunkId;
  header: string;
  oldStart: number;
  oldLines: number;
  newStart: number;
  newLines: number;
  lines: DiffLine[];
}

export interface FileDiff {
  path: WorkspacePath;
  binary: boolean;
  tooLarge: boolean;
  additions: number;
  deletions: number;
  hunks: Hunk[];
}

export type DiscardResult = { kind: "restored"; undoId: string } | { kind: "trashed" };

export type AgentChangeId = string & { readonly __brand: "AgentChangeId" };

export interface AgentChangeFile {
  id: AgentChangeId;
  path: WorkspacePath;
  status: string;
  additions: number;
  deletions: number;
  at: string;
}

/** The edits approved during one prompt of an agent session. */
export interface AgentChangeSet {
  turnId: string | null;
  sessionId: AgentSessionId;
  sessionTitle: string | null;
  prompt: string | null;
  at: string;
  files: AgentChangeFile[];
}

export interface ReviewService {
  status(workspaceId: WorkspaceId): Promise<RepoStatus>;
  diff(workspaceId: WorkspaceId, path: WorkspacePath, staged: boolean): Promise<FileDiff>;
  stage(workspaceId: WorkspaceId, path: WorkspacePath, hunkId?: HunkId): Promise<void>;
  unstage(workspaceId: WorkspaceId, path: WorkspacePath, hunkId?: HunkId): Promise<void>;
  discard(workspaceId: WorkspaceId, path: WorkspacePath, hunkId?: HunkId): Promise<DiscardResult>;
  undoDiscard(workspaceId: WorkspaceId, undoId: string): Promise<WorkspacePath>;
  agentChanges(workspaceId: WorkspaceId): Promise<AgentChangeSet[]>;
  agentDiff(workspaceId: WorkspaceId, changeId: AgentChangeId): Promise<FileDiff>;
  /** The repository's index, HEAD or refs changed on disk. */
  onGitChanged(handler: (workspaceId: WorkspaceId) => void): Promise<() => void>;
}
