import { invoke as tauriInvoke, isTauri } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import type {
  AgentEventEnvelope,
  AgentService,
  AgentSession,
  AgentSessionId,
  EngineStatus,
  EngineStatusEvent,
  PermissionRequest,
  SessionLog,
  TranscriptItem,
} from "../agent/types";
import type {
  ChatDeltaEvent,
  Conversation,
  ConversationId,
  ConversationService,
  Message,
  MessageId,
  SendResult,
} from "../conversations/types";
import type {
  CommandDetail,
  CommandId,
  CommandOutputEvent,
  CommandPreview,
  CommandRun,
  CommandService,
  ExecPolicy,
} from "../exec/types";
import type { ModelCapabilities, ModelDescriptor, ModelId, ModelRef } from "../models/types";
import type {
  DefaultModels,
  ProviderConfig,
  ProviderId,
  ProviderInput,
  ProviderService,
  ProviderStatus,
} from "../providers/types";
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
import type {
  AgentChangeId,
  AgentChangeSet,
  DiscardResult,
  FileDiff,
  HunkId,
  RepoStatus,
  ReviewService,
} from "../review/types";
import type {
  Appearance,
  Cleanup,
  SettingsService,
  StorageInfo,
  UsagePeriod,
  UsageSummary,
} from "../settings/types";
import type {
  TerminalId,
  TerminalInfo,
  TerminalOutputEvent,
  TerminalService,
  TerminalSnapshot,
} from "../terminal/types";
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
  app_set_unsaved: { args: { unsaved: boolean }; result: null };
  app_quit: { args: Record<string, never>; result: null };
  settings_appearance: { args: Record<string, never>; result: Appearance };
  settings_set_appearance: { args: { appearance: Appearance }; result: Appearance };
  usage_summary: { args: { period: UsagePeriod }; result: UsageSummary };
  storage_info: { args: Record<string, never>; result: StorageInfo };
  storage_clear: { args: { what: Cleanup }; result: number };
  storage_compact: { args: Record<string, never>; result: null };
  review_status: { args: Ws; result: RepoStatus };
  review_diff: { args: Ws & { path: WorkspacePath; staged: boolean }; result: FileDiff };
  review_stage: { args: Ws & { path: WorkspacePath; hunkId: HunkId | null }; result: null };
  review_unstage: { args: Ws & { path: WorkspacePath; hunkId: HunkId | null }; result: null };
  review_discard: { args: Ws & { path: WorkspacePath; hunkId: HunkId | null }; result: DiscardResult };
  review_undo_discard: { args: Ws & { undoId: string }; result: WorkspacePath };
  review_agent_changes: { args: Ws; result: AgentChangeSet[] };
  review_agent_diff: { args: Ws & { changeId: AgentChangeId }; result: FileDiff };
  terminal_create: { args: Ws & { cols: number; rows: number }; result: TerminalInfo };
  terminal_list: { args: Ws; result: TerminalInfo[] };
  terminal_snapshot: { args: { id: TerminalId }; result: TerminalSnapshot };
  terminal_write: { args: { id: TerminalId; data: string }; result: null };
  terminal_resize: { args: { id: TerminalId; cols: number; rows: number }; result: null };
  terminal_close: { args: { id: TerminalId }; result: null };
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
  command_preview: { args: Ws & { command: string; cwd: string }; result: CommandPreview };
  command_request: {
    args: Ws & { command: string; cwd: string; timeoutSecs: number | null };
    result: CommandRun;
  };
  command_approve: { args: { id: CommandId }; result: CommandRun };
  command_reject: { args: { id: CommandId }; result: CommandRun };
  command_cancel: { args: { id: CommandId }; result: CommandRun };
  command_live: { args: Record<string, never>; result: CommandRun[] };
  command_get: { args: { id: CommandId }; result: CommandDetail };
  exec_policy_get: { args: Record<string, never>; result: ExecPolicy };
  exec_policy_set: { args: { policy: ExecPolicy }; result: ExecPolicy };
  provider_list: { args: Record<string, never>; result: ProviderConfig[] };
  provider_create: { args: { input: ProviderInput; apiKey: string | null }; result: ProviderConfig };
  provider_update: { args: { id: ProviderId; input: ProviderInput }; result: ProviderConfig };
  provider_set_enabled: { args: { id: ProviderId; enabled: boolean }; result: ProviderConfig };
  provider_set_key: { args: { id: ProviderId; apiKey: string }; result: ProviderConfig };
  provider_remove_key: { args: { id: ProviderId }; result: ProviderConfig };
  provider_delete: { args: { id: ProviderId }; result: null };
  provider_test: {
    args: { id: ProviderId };
    result: Exclude<ProviderStatus, { state: "unchecked" } | { state: "checking" }>;
  };
  models_list: { args: Record<string, never>; result: ModelDescriptor[] };
  models_refresh: { args: { providerId: ProviderId }; result: ModelDescriptor[] };
  model_add: {
    args: { providerId: ProviderId; modelId: string; displayName: string; capabilities: ModelCapabilities };
    result: ModelDescriptor;
  };
  model_set_capabilities: {
    args: { providerId: ProviderId; modelId: ModelId; capabilities: ModelCapabilities | null };
    result: ModelDescriptor;
  };
  model_delete: { args: { providerId: ProviderId; modelId: ModelId }; result: null };
  model_defaults_get: { args: Record<string, never>; result: DefaultModels };
  model_defaults_set: { args: { defaults: DefaultModels }; result: DefaultModels };
  conversation_list: { args: Ws; result: Conversation[] };
  conversation_create: { args: Ws & { model: ModelRef | null }; result: Conversation };
  conversation_rename: { args: { id: ConversationId; title: string }; result: Conversation };
  conversation_set_model: { args: { id: ConversationId; model: ModelRef }; result: Conversation };
  conversation_set_instructions: { args: { id: ConversationId; instructions: string }; result: Conversation };
  conversation_delete: { args: { id: ConversationId }; result: null };
  conversation_messages: { args: { id: ConversationId }; result: Message[] };
  chat_send: {
    args: { conversationId: ConversationId; text: string; attachments: WorkspacePath[] };
    result: SendResult;
  };
  chat_edit: { args: { messageId: MessageId; text: string }; result: SendResult };
  chat_cancel: { args: { messageId: MessageId }; result: Message };
  chat_retry: { args: { messageId: MessageId }; result: Message };
  agent_status: { args: Ws; result: EngineStatus };
  agent_start: { args: Ws; result: EngineStatus };
  agent_session_list: { args: Ws; result: AgentSession[] };
  agent_session_create: { args: Ws & { model: ModelRef }; result: AgentSession };
  agent_session_set_model: { args: { sessionId: AgentSessionId; model: ModelRef }; result: AgentSession };
  agent_session_delete: { args: { sessionId: AgentSessionId }; result: null };
  agent_transcript: { args: { sessionId: AgentSessionId }; result: TranscriptItem[] };
  agent_session_log: { args: { sessionId: AgentSessionId }; result: SessionLog };
  agent_prompt: { args: { sessionId: AgentSessionId; text: string }; result: null };
  agent_stop: { args: { sessionId: AgentSessionId }; result: null };
  agent_permissions_pending: { args: Ws; result: PermissionRequest[] };
  agent_permission_reply: { args: { requestId: string; approve: boolean; message: string | null }; result: null };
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

const commands: CommandService = {
  preview: (workspaceId, command, cwd) => invoke("command_preview", { workspaceId, command, cwd }),
  request: (workspaceId, command, cwd, timeoutSecs) =>
    invoke("command_request", { workspaceId, command, cwd, timeoutSecs: timeoutSecs ?? null }),
  approve: (id) => invoke("command_approve", { id }),
  reject: (id) => invoke("command_reject", { id }),
  cancel: (id) => invoke("command_cancel", { id }),
  live: () => invoke("command_live", {}),
  get: (id) => invoke("command_get", { id }),
  getPolicy: () => invoke("exec_policy_get", {}),
  setPolicy: (policy) => invoke("exec_policy_set", { policy }),
};

const providers: ProviderService = {
  list: () => invoke("provider_list", {}),
  create: (input, apiKey) => invoke("provider_create", { input, apiKey }),
  update: (id, input) => invoke("provider_update", { id, input }),
  setEnabled: (id, enabled) => invoke("provider_set_enabled", { id, enabled }),
  setKey: (id, apiKey) => invoke("provider_set_key", { id, apiKey }),
  removeKey: (id) => invoke("provider_remove_key", { id }),
  delete: async (id) => void (await invoke("provider_delete", { id })),
  test: (id) => invoke("provider_test", { id }),
  listModels: () => invoke("models_list", {}),
  refreshModels: (providerId) => invoke("models_refresh", { providerId }),
  addModel: (providerId, modelId, displayName, capabilities) =>
    invoke("model_add", { providerId, modelId, displayName, capabilities }),
  setCapabilities: (providerId, modelId, capabilities) =>
    invoke("model_set_capabilities", { providerId, modelId, capabilities }),
  deleteModel: async (providerId, modelId) => void (await invoke("model_delete", { providerId, modelId })),
  getDefaults: () => invoke("model_defaults_get", {}),
  setDefaults: (defaults) => invoke("model_defaults_set", { defaults }),
};

/** Must match EVENT_DELTA / EVENT_MESSAGE in src-tauri/src/commands/chat.rs. */
const CHAT_DELTA_EVENT = "chat-delta";
const CHAT_MESSAGE_EVENT = "chat-message";

const conversations: ConversationService = {
  list: (workspaceId) => invoke("conversation_list", { workspaceId }),
  create: (workspaceId, model) => invoke("conversation_create", { workspaceId, model }),
  rename: (id, title) => invoke("conversation_rename", { id, title }),
  setModel: (id, model) => invoke("conversation_set_model", { id, model }),
  setInstructions: (id, instructions) => invoke("conversation_set_instructions", { id, instructions }),
  delete: async (id) => void (await invoke("conversation_delete", { id })),
  messages: (id) => invoke("conversation_messages", { id }),
  send: (conversationId, text, attachments) => invoke("chat_send", { conversationId, text, attachments }),
  edit: (messageId, text) => invoke("chat_edit", { messageId, text }),
  cancel: (messageId) => invoke("chat_cancel", { messageId }),
  retry: (messageId) => invoke("chat_retry", { messageId }),
  onDelta: async (handler) => {
    ensureTauri();
    return listen<ChatDeltaEvent>(CHAT_DELTA_EVENT, (e) => handler(e.payload));
  },
  onMessage: async (handler) => {
    ensureTauri();
    return listen<Message>(CHAT_MESSAGE_EVENT, (e) => handler(e.payload));
  },
};

/** Must match EVENT_STATUS / EVENT_AGENT in src-tauri/src/commands/agent.rs. */
const AGENT_STATUS_EVENT = "agent-status";
const AGENT_EVENT = "agent-event";

const agent: AgentService = {
  status: (workspaceId) => invoke("agent_status", { workspaceId }),
  start: (workspaceId) => invoke("agent_start", { workspaceId }),
  list: (workspaceId) => invoke("agent_session_list", { workspaceId }),
  create: (workspaceId, model) => invoke("agent_session_create", { workspaceId, model }),
  setModel: (sessionId, model) => invoke("agent_session_set_model", { sessionId, model }),
  delete: async (sessionId) => void (await invoke("agent_session_delete", { sessionId })),
  transcript: (sessionId) => invoke("agent_transcript", { sessionId }),
  log: (sessionId) => invoke("agent_session_log", { sessionId }),
  prompt: async (sessionId, text) => void (await invoke("agent_prompt", { sessionId, text })),
  stop: async (sessionId) => void (await invoke("agent_stop", { sessionId })),
  pendingPermissions: (workspaceId) => invoke("agent_permissions_pending", { workspaceId }),
  reply: async (requestId, approve, message) =>
    void (await invoke("agent_permission_reply", { requestId, approve, message: message ?? null })),
  onStatus: async (handler) => {
    ensureTauri();
    return listen<EngineStatusEvent>(AGENT_STATUS_EVENT, (e) => handler(e.payload));
  },
  onEvent: async (handler) => {
    ensureTauri();
    return listen<AgentEventEnvelope>(AGENT_EVENT, (e) => handler(e.payload));
  },
};

/** Must match EVENT_UPDATED / EVENT_OUTPUT in src-tauri/src/commands/exec.rs. */
const COMMAND_UPDATED_EVENT = "command-updated";
const COMMAND_OUTPUT_EVENT = "command-output";

/** Must match EVENT_OUTPUT / EVENT_UPDATED in src-tauri/src/commands/terminal.rs. */
const TERMINAL_OUTPUT_EVENT = "terminal-output";
const TERMINAL_UPDATED_EVENT = "terminal-updated";

const terminals: TerminalService = {
  create: (workspaceId, cols, rows) => invoke("terminal_create", { workspaceId, cols, rows }),
  list: (workspaceId) => invoke("terminal_list", { workspaceId }),
  snapshot: (id) => invoke("terminal_snapshot", { id }),
  write: async (id, data) => void (await invoke("terminal_write", { id, data })),
  resize: async (id, cols, rows) => void (await invoke("terminal_resize", { id, cols, rows })),
  close: async (id) => void (await invoke("terminal_close", { id })),
  onOutput: async (handler) => {
    ensureTauri();
    return listen<TerminalOutputEvent>(TERMINAL_OUTPUT_EVENT, (e) => handler(e.payload));
  },
  onUpdated: async (handler) => {
    ensureTauri();
    return listen<TerminalInfo>(TERMINAL_UPDATED_EVENT, (e) => handler(e.payload));
  },
};

/** Must match EVENT_CLOSE_REQUESTED in src-tauri/src/commands/app.rs. */
const CLOSE_REQUESTED_EVENT = "app-close-requested";

/** Must match FS_CHANGED_EVENT in src-tauri/src/workspace/watcher.rs. */
const FS_CHANGED_EVENT = "workspace-fs-changed";

/** Must match GIT_CHANGED_EVENT in src-tauri/src/workspace/watcher.rs. */
const GIT_CHANGED_EVENT = "workspace-git-changed";

const review: ReviewService = {
  status: (workspaceId) => invoke("review_status", { workspaceId }),
  diff: (workspaceId, path, staged) => invoke("review_diff", { workspaceId, path, staged }),
  stage: async (workspaceId, path, hunkId) =>
    void (await invoke("review_stage", { workspaceId, path, hunkId: hunkId ?? null })),
  unstage: async (workspaceId, path, hunkId) =>
    void (await invoke("review_unstage", { workspaceId, path, hunkId: hunkId ?? null })),
  discard: (workspaceId, path, hunkId) => invoke("review_discard", { workspaceId, path, hunkId: hunkId ?? null }),
  undoDiscard: (workspaceId, undoId) => invoke("review_undo_discard", { workspaceId, undoId }),
  agentChanges: (workspaceId) => invoke("review_agent_changes", { workspaceId }),
  agentDiff: (workspaceId, changeId) => invoke("review_agent_diff", { workspaceId, changeId }),
  onGitChanged: async (handler) => {
    ensureTauri();
    return listen<{ workspaceId: WorkspaceId }>(GIT_CHANGED_EVENT, (e) => handler(e.payload.workspaceId));
  },
};

const settings: SettingsService = {
  appearance: () => invoke("settings_appearance", {}),
  setAppearance: (appearance) => invoke("settings_set_appearance", { appearance }),
  usage: (period) => invoke("usage_summary", { period }),
  storage: () => invoke("storage_info", {}),
  clear: (what) => invoke("storage_clear", { what }),
  compact: async () => void (await invoke("storage_compact", {})),
};

export const ipc = {
  isAvailable: isTauri,
  appInfo: () => invoke("app_info", {}),
  /** Tells Rust whether closing the window would lose unsaved edits. */
  setUnsaved: async (unsaved: boolean) => void (await invoke("app_set_unsaved", { unsaved })),
  quit: async () => void (await invoke("app_quit", {})),
  onCloseRequested: async (handler: () => void): Promise<() => void> => {
    ensureTauri();
    return listen(CLOSE_REQUESTED_EVENT, () => handler());
  },
  terminals,
  review,
  settings,
  workspaces,
  files,
  commands,
  providers,
  conversations,
  agent,
  onFsChanged: async (handler: (event: FsChangedEvent) => void): Promise<() => void> => {
    ensureTauri();
    return listen<FsChangedEvent>(FS_CHANGED_EVENT, (e) => handler(e.payload));
  },
  onCommandUpdated: async (handler: (run: CommandRun) => void): Promise<() => void> => {
    ensureTauri();
    return listen<CommandRun>(COMMAND_UPDATED_EVENT, (e) => handler(e.payload));
  },
  onCommandOutput: async (handler: (event: CommandOutputEvent) => void): Promise<() => void> => {
    ensureTauri();
    return listen<CommandOutputEvent>(COMMAND_OUTPUT_EVENT, (e) => handler(e.payload));
  },
};
