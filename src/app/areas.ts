import {
  Building2,
  FolderTree,
  GitCompareArrows,
  type LucideIcon,
  MessagesSquare,
  PlugZap,
  Settings2,
  Workflow,
} from "lucide-react";

export type AreaId = "workspace" | "conversations" | "agent" | "review" | "office" | "providers" | "settings";

export interface AreaDefinition {
  id: AreaId;
  label: string;
  icon: LucideIcon;
  /** Matched against KeyboardEvent.key while Ctrl/⌘ is held. */
  shortcutKey: string;
  /** Rail group: primary areas sit at the top, system areas at the bottom. */
  group: "primary" | "system";
}

export const AREAS: readonly AreaDefinition[] = [
  { id: "workspace", label: "Workspace", icon: FolderTree, shortcutKey: "1", group: "primary" },
  { id: "conversations", label: "Conversations", icon: MessagesSquare, shortcutKey: "2", group: "primary" },
  { id: "agent", label: "Agent", icon: Workflow, shortcutKey: "3", group: "primary" },
  { id: "review", label: "Review", icon: GitCompareArrows, shortcutKey: "4", group: "primary" },
  { id: "office", label: "Office", icon: Building2, shortcutKey: "6", group: "primary" },
  { id: "providers", label: "Providers", icon: PlugZap, shortcutKey: "5", group: "system" },
  { id: "settings", label: "Settings", icon: Settings2, shortcutKey: ",", group: "system" },
];

export function getArea(id: AreaId): AreaDefinition {
  const area = AREAS.find((a) => a.id === id);
  if (!area) throw new Error(`Unknown area: ${id}`);
  return area;
}
