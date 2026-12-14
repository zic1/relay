export type WorkspaceId = string & { readonly __brand: "WorkspaceId" };

/** Path relative to a workspace root, always with forward slashes. */
export type WorkspacePath = string & { readonly __brand: "WorkspacePath" };

export interface Workspace {
  id: WorkspaceId;
  name: string;
  /** Absolute, canonical root path on disk. Every file access is checked against it in Rust. */
  rootPath: string;
  isGitRepo: boolean;
  /** False when the folder was moved or deleted since it was approved. */
  available: boolean;
  lastOpenedAt: string;
}

export type FileKind = "file" | "directory" | "symlink";

export interface FileEntry {
  path: WorkspacePath;
  name: string;
  kind: FileKind;
  sizeBytes: number | null;
  modifiedAt: string | null;
  /** Ignored by .gitignore / Relay ignore rules; shown dimmed, excluded from context. */
  ignored: boolean;
}

export interface FileContent {
  path: WorkspacePath;
  /** null when the file is binary or over the size limit. */
  text: string | null;
  encoding: "utf-8" | "binary" | "too-large";
  sizeBytes: number;
  /** Hash of the content read, used to detect conflicting writes. */
  sha256: string;
}

/**
 * Debounced notice that something changed at these paths (created, modified, removed
 * or renamed). Consumers re-read what they show rather than trusting an event kind.
 */
export interface FsChangedEvent {
  workspaceId: WorkspaceId;
  paths: WorkspacePath[];
}

// ── Change review ─────────────────────────────────────────────────────────

export type ChangeStatus = "added" | "modified" | "deleted" | "renamed";
export type ReviewDecision = "pending" | "accepted" | "rejected";

export interface DiffHunk {
  id: string;
  oldStart: number;
  oldLines: number;
  newStart: number;
  newLines: number;
  /** Unified-diff lines including their leading " ", "+" or "-". */
  lines: string[];
  decision: ReviewDecision;
}

export interface FileChange {
  path: WorkspacePath;
  previousPath?: WorkspacePath;
  status: ChangeStatus;
  hunks: DiffHunk[];
  binary: boolean;
  decision: ReviewDecision;
}

export type ChangeSetOrigin =
  | { kind: "agent"; sessionId: string; turnId: string }
  | { kind: "git-working-tree" };

export interface ChangeSet {
  id: string;
  workspaceId: WorkspaceId;
  origin: ChangeSetOrigin;
  files: FileChange[];
  createdAt: string;
}

/**
 * Contract the Rust workspace module fulfils over IPC (see core/ipc/client.ts).
 * There is deliberately no "open this absolute path" call: a folder becomes a
 * workspace only when the user picks it in the native dialog.
 */
export interface WorkspaceService {
  /** Native folder picker; resolves null if the user cancels. */
  pick(): Promise<Workspace | null>;
  open(id: WorkspaceId): Promise<Workspace>;
  close(id: WorkspaceId): Promise<void>;
  listRecent(): Promise<Workspace[]>;
  /** Revokes the approval. Never touches files. */
  forget(id: WorkspaceId): Promise<void>;
}

export interface FileService {
  listDir(id: WorkspaceId, path: WorkspacePath): Promise<FileEntry[]>;
  readFile(id: WorkspaceId, path: WorkspacePath): Promise<FileContent>;
  /**
   * `expectedSha256` is the hash last read: null creates a new file (fails if it exists);
   * a hash fails with a `conflict` error if the file changed on disk.
   */
  writeFile(id: WorkspaceId, path: WorkspacePath, text: string, expectedSha256: string | null): Promise<FileContent>;
  createDir(id: WorkspaceId, path: WorkspacePath): Promise<void>;
  rename(id: WorkspaceId, from: WorkspacePath, to: WorkspacePath): Promise<void>;
  /** Moves the entry to the OS trash / Recycle Bin. */
  delete(id: WorkspaceId, path: WorkspacePath): Promise<void>;
}
