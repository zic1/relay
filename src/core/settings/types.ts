import type { ModelRef } from "../models/types";

export type Motion = "system" | "reduce";

export interface Appearance {
  /** One of ZOOM_STEPS. Applied by Rust to the window. */
  zoomPercent: number;
  /** Editor, diff and terminal font size in CSS pixels. */
  codeFontSize: number;
  motion: Motion;
}

export const ZOOM_STEPS = [80, 90, 100, 110, 125, 150] as const;
export const CODE_FONT_MIN = 11;
export const CODE_FONT_MAX = 20;
export const DEFAULT_APPEARANCE: Appearance = { zoomPercent: 100, codeFontSize: 13, motion: "system" };

export type UsagePeriod = "day" | "week" | "month" | "all";

export interface UsageRow extends ModelRef {
  providerName: string | null;
  modelName: string | null;
  source: "chat" | "agent";
  requests: number;
  inputTokens: number;
  outputTokens: number;
  reasoningTokens: number;
  cacheReadTokens: number;
  cacheWriteTokens: number;
  /** Sum of the known costs, in US dollars. */
  costUsd: number | null;
  /** Some requests had no price: `costUsd` is a lower bound. */
  costIncomplete: boolean;
}

export interface UsageSummary {
  rows: UsageRow[];
  recordedSince: string | null;
}

export interface StorageCounts {
  conversations: number;
  messages: number;
  attachmentBytes: number;
  agentSessions: number;
  agentActions: number;
  commandRuns: number;
  agentChanges: number;
  usageEvents: number;
}

export interface StorageInfo {
  dataDir: string;
  databaseBytes: number;
  engineBytes: number;
  counts: StorageCounts;
}

export type Cleanup =
  | { kind: "command-log"; olderThanDays: number | null }
  | { kind: "agent-changes"; olderThanDays: number | null }
  | { kind: "usage" };

export interface SettingsService {
  appearance(): Promise<Appearance>;
  setAppearance(a: Appearance): Promise<Appearance>;
  usage(period: UsagePeriod): Promise<UsageSummary>;
  storage(): Promise<StorageInfo>;
  /** Returns how many records were removed. */
  clear(what: Cleanup): Promise<number>;
  compact(): Promise<void>;
}
