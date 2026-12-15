import type { ModelRef } from "../models/types";
import type { ProviderError, StopReason, TokenUsage } from "../providers/types";
import type { WorkspaceId, WorkspacePath } from "../workspace/types";

export type ConversationId = string & { readonly __brand: "ConversationId" };
export type MessageId = string & { readonly __brand: "MessageId" };

export interface Conversation {
  id: ConversationId;
  workspaceId: WorkspaceId;
  /** Empty until the first message gives it one. */
  title: string;
  /** The model new answers come from; null until one is chosen. */
  model: ModelRef | null;
  /** Standing instructions, sent as the model's system prompt; never shown as a message. */
  instructions: string;
  createdAt: string;
  updatedAt: string;
}

export type MessageRole = "user" | "assistant";

export type MessageStatus =
  /** An answer still arriving. */
  | "streaming"
  | "complete"
  /** Stopped by the user; keeps the text that had arrived. */
  | "cancelled"
  | "error";

export interface AttachmentInfo {
  path: WorkspacePath;
  sizeBytes: number;
  sha256: string;
}

export interface Message {
  id: MessageId;
  conversationId: ConversationId;
  seq: number;
  role: MessageRole;
  content: string;
  reasoning: string;
  status: MessageStatus;
  /** For answers: the model that wrote it. */
  model: ModelRef | null;
  usage: TokenUsage | null;
  stopReason: StopReason | null;
  error: ProviderError | null;
  attachments: AttachmentInfo[];
  /** For answers: earlier messages left out of the request to fit the model's context window. */
  contextOmitted?: number;
  createdAt: string;
  /** For an answer still streaming: how many delta events `content` already includes. */
  deltaSeq?: number;
}

/** New text for a streaming answer. Events for one message are numbered from 0. */
export interface ChatDeltaEvent {
  conversationId: ConversationId;
  messageId: MessageId;
  seq: number;
  text: string;
  reasoning: string;
}

export interface SendResult {
  conversation: Conversation;
  user: Message;
  assistant: Message;
}

/**
 * Conversations, backed by Rust (src-tauri/src/chat). Answers stream as `ChatDeltaEvent`s and
 * end with a message event. Attachments are workspace paths; Rust reads them and sends them
 * only to the conversation's model.
 */
export interface ConversationService {
  list(workspaceId: WorkspaceId): Promise<Conversation[]>;
  create(workspaceId: WorkspaceId, model: ModelRef | null): Promise<Conversation>;
  rename(id: ConversationId, title: string): Promise<Conversation>;
  setModel(id: ConversationId, model: ModelRef): Promise<Conversation>;
  setInstructions(id: ConversationId, instructions: string): Promise<Conversation>;
  delete(id: ConversationId): Promise<void>;
  messages(id: ConversationId): Promise<Message[]>;
  send(id: ConversationId, text: string, attachments: WorkspacePath[]): Promise<SendResult>;
  /** Replaces one of your earlier messages and answers again; the messages after it are removed. */
  edit(messageId: MessageId, text: string): Promise<SendResult>;
  cancel(messageId: MessageId): Promise<Message>;
  retry(messageId: MessageId): Promise<Message>;
  onDelta(handler: (event: ChatDeltaEvent) => void): Promise<() => void>;
  onMessage(handler: (message: Message) => void): Promise<() => void>;
}
