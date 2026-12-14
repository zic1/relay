/** Who sits in the office and what they look like. */

export const SKIN_TONES = ["#f6d3b8", "#e8b48f", "#c98e66", "#9c6644", "#6e4530"] as const;
export const HAIR_COLORS = ["#2b2230", "#5a3a2a", "#a0643a", "#e0b25c", "#c9c2d6", "#d86a4e", "#7a5bd6", "#3f8f86"] as const;
export const OUTFIT_COLORS = ["#7c6cf0", "#4e9bd8", "#4fb08a", "#e5a24a", "#d8616b", "#5b5f73", "#e0d6c2", "#c46fc0"] as const;
export const HAIR_STYLES = ["short", "bob", "long", "spiky", "bun", "curly", "buzz"] as const;
export const ACCESSORIES = ["none", "glasses", "headphones", "cap", "beanie"] as const;

export type HairStyle = (typeof HAIR_STYLES)[number];
export type Accessory = (typeof ACCESSORIES)[number];

export interface Appearance {
  skin: string;
  hair: HairStyle;
  hairColor: string;
  outfit: string;
  accessory: Accessory;
  /** Used for the headphones, cap and beanie. */
  accent: string;
}

export interface AgentProfile {
  id: string;
  name: string;
  role: string;
  /** Display label of the model the agent runs on. */
  model: string;
  appearance: Appearance;
  /** Index into the world's desks. */
  desk: number;
}

/**
 * The example cast for the simulation. They are not connected to any model: the model label
 * shows what a real agent profile carries, and the UI marks the whole office as simulated.
 */
export const DEFAULT_AGENTS: readonly AgentProfile[] = [
  {
    id: "juniper",
    name: "Juniper",
    role: "Planner",
    model: "Claude Opus 5.5",
    desk: 0,
    appearance: { skin: "#e8b48f", hair: "bob", hairColor: "#7a5bd6", outfit: "#7c6cf0", accessory: "glasses", accent: "#2b2230" },
  },
  {
    id: "atlas",
    name: "Atlas",
    role: "Builder",
    model: "Claude Sonnet 5.5",
    desk: 1,
    appearance: { skin: "#9c6644", hair: "buzz", hairColor: "#2b2230", outfit: "#e5a24a", accessory: "headphones", accent: "#4e9bd8" },
  },
  {
    id: "mika",
    name: "Mika",
    role: "Reviewer",
    model: "Claude Haiku 5.5",
    desk: 2,
    appearance: { skin: "#f6d3b8", hair: "long", hairColor: "#e0b25c", outfit: "#4fb08a", accessory: "none", accent: "#d8616b" },
  },
  {
    id: "rook",
    name: "Rook",
    role: "Tester",
    model: "Llama 3.1 8B (Ollama)",
    desk: 4,
    appearance: { skin: "#c98e66", hair: "spiky", hairColor: "#d86a4e", outfit: "#5b5f73", accessory: "beanie", accent: "#d8616b" },
  },
  {
    id: "wren",
    name: "Wren",
    role: "Researcher",
    model: "Claude Sonnet 5.5",
    desk: 5,
    appearance: { skin: "#6e4530", hair: "curly", hairColor: "#2b2230", outfit: "#d8616b", accessory: "none", accent: "#e5a24a" },
  },
];

const STORAGE_KEY = "relay.office.customizations";

type Customizations = Record<string, { name?: string; appearance?: Partial<Appearance> }>;

function readCustomizations(): Customizations {
  try {
    const raw = localStorage.getItem(STORAGE_KEY);
    return raw ? (JSON.parse(raw) as Customizations) : {};
  } catch {
    return {};
  }
}

/** The cast with the user's saved names and appearance applied. */
export function loadAgents(): AgentProfile[] {
  const saved = readCustomizations();
  return DEFAULT_AGENTS.map((agent) => {
    const custom = saved[agent.id];
    return {
      ...agent,
      name: custom?.name?.trim() || agent.name,
      appearance: { ...agent.appearance, ...custom?.appearance },
    };
  });
}

export function saveCustomization(id: string, change: { name?: string; appearance?: Partial<Appearance> }) {
  const saved = readCustomizations();
  const current = saved[id] ?? {};
  saved[id] = {
    name: change.name ?? current.name,
    appearance: { ...current.appearance, ...change.appearance },
  };
  localStorage.setItem(STORAGE_KEY, JSON.stringify(saved));
}

export function resetCustomization(id: string) {
  const saved = readCustomizations();
  delete saved[id];
  localStorage.setItem(STORAGE_KEY, JSON.stringify(saved));
}

export function appearanceKey(a: Appearance): string {
  return `${a.skin}|${a.hair}|${a.hairColor}|${a.outfit}|${a.accessory}|${a.accent}`;
}
