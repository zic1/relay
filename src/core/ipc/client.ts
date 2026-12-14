import { invoke as tauriInvoke, isTauri } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import type {
  FileContent,
  FileEntry,
  FileService,
  FsChangedEvent,
  Workspace,
  WorkspaceId,
  WorkspacePath,
  WorkspaceService,
} from "../workspace/types";
import { IpcError, toIpcError } from "./errors";

/**
 * The only module allowed to import @tauri-apps/api (see docs/ARCHITECTURE.md §3).
 * Every command is declared here with its argument and result types; argument keys
 * are camelCase and Tauri maps them to the Rust snake_case parameters.
 */
export interface AppInfo {
  name: string;
  version: string;
  tauriVersion: string;
  os: string;
  arch: string;
  debug: boolean;
}

type Ws = { workspaceId: WorkspaceId };

interface Commands {
  app_info: { args: Record<string, never>; result: AppInfo };
  workspace_pick: { args: Record<string, never>; result: Workspace | null };
  workspace_open: { args: { id: WorkspaceId }; result: Workspace };
  workspace_close: { args: { id: WorkspaceId }; result: null };
  workspace_list_recent: { args: Record<string, never>; result: Workspace[] };
  workspace_forget: { args: { id: WorkspaceId }; result: null };
  fs_list_dir: { args: Ws & { path: WorkspacePath }; result: FileEntry[] };
  fs_read_file: { args: Ws & { path: WorkspacePath }; result: FileContent };
  fs_write_file: {
    args: Ws & { path: WorkspacePath; text: string; expectedSha256: string | null };
    result: FileContent;
  };
  fs_create_dir: { args: Ws & { path: WorkspacePath }; result: null };
  fs_rename: { args: Ws & { from: WorkspacePath; to: WorkspacePath }; result: null };
  fs_delete: { args: Ws & { path: WorkspacePath }; result: null };
}

function ensureTauri() {
  if (!isTauri()) {
    throw new IpcError("not-in-tauri", "Relay's backend is only available inside the desktop app.");
  }
}

async function invoke<K extends keyof Commands>(
  command: K,
  args: Commands[K]["args"],
): Promise<Commands[K]["result"]> {
  ensureTauri();
  try {
    return await tauriInvoke<Commands[K]["result"]>(command, args);
  } catch (err) {
    throw toIpcError(err);
  }
}

const workspaces: WorkspaceService = {
  pick: () => invoke("workspace_pick", {}),
  open: (id) => invoke("workspace_open", { id }),
  close: async (id) => void (await invoke("workspace_close", { id })),
  listRecent: () => invoke("workspace_list_recent", {}),
  forget: async (id) => void (await invoke("workspace_forget", { id })),
};

const files: FileService = {
  listDir: (workspaceId, path) => invoke("fs_list_dir", { workspaceId, path }),
  readFile: (workspaceId, path) => invoke("fs_read_file", { workspaceId, path }),
  writeFile: (workspaceId, path, text, expectedSha256) =>
    invoke("fs_write_file", { workspaceId, path, text, expectedSha256 }),
  createDir: async (workspaceId, path) => void (await invoke("fs_create_dir", { workspaceId, path })),
  rename: async (workspaceId, from, to) => void (await invoke("fs_rename", { workspaceId, from, to })),
  delete: async (workspaceId, path) => void (await invoke("fs_delete", { workspaceId, path })),
};

/** Must match FS_CHANGED_EVENT in src-tauri/src/workspace/watcher.rs. */
const FS_CHANGED_EVENT = "workspace-fs-changed";

export const ipc = {
  isAvailable: isTauri,
  appInfo: () => invoke("app_info", {}),
  workspaces,
  files,
  onFsChanged: async (handler: (event: FsChangedEvent) => void): Promise<() => void> => {
    ensureTauri();
    return listen<FsChangedEvent>(FS_CHANGED_EVENT, (e) => handler(e.payload));
  },
};
