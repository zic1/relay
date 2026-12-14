import { ChevronDown, FlaskConical, RotateCcw } from "lucide-react";
import { useState } from "react";
import { Button } from "@/components/ui/button";
import { cn } from "@/lib/utils";
import { Avatar } from "./Avatar";
import {
  ACCESSORIES,
  type AgentProfile,
  type Appearance,
  DEFAULT_AGENTS,
  HAIR_COLORS,
  HAIR_STYLES,
  OUTFIT_COLORS,
  SKIN_TONES,
} from "./engine/agents";
import type { AgentSnapshot, AgentState } from "./engine/office";
import { ROOMS, type RoomId } from "./engine/world";

export const STATE_META: Record<AgentState, { label: string; className: string }> = {
  idle: { label: "Idle", className: "bg-white/[0.06] text-muted-foreground" },
  walking: { label: "Walking", className: "bg-info/15 text-info" },
  working: { label: "Working", className: "bg-primary/15 text-primary" },
  thinking: { label: "Thinking", className: "bg-primary/15 text-primary" },
  writing: { label: "Writing notes", className: "bg-primary/15 text-primary" },
  talking: { label: "Talking", className: "bg-info/15 text-info" },
  success: { label: "Task done", className: "bg-success/15 text-success" },
  error: { label: "Error", className: "bg-destructive/15 text-destructive" },
};

export function StateChip({ state }: { state: AgentState }) {
  const meta = STATE_META[state];
  return <span className={cn("rounded-sm px-1.5 py-px text-2xs font-medium", meta.className)}>{meta.label}</span>;
}

export function Roster({
  agents,
  selectedId,
  onSelect,
}: {
  agents: AgentSnapshot[];
  selectedId: string | null;
  onSelect: (id: string) => void;
}) {
  return (
    <ul className="space-y-px" aria-label="Agents">
      {agents.map((a) => (
        <li key={a.id}>
          <button
            type="button"
            onClick={() => onSelect(a.id)}
            aria-current={selectedId === a.id ? "true" : undefined}
            className={cn(
              "flex w-full items-center gap-2.5 rounded-md px-2 py-1 text-left hover:bg-white/[0.04]",
              selectedId === a.id && "bg-white/[0.06]",
            )}
          >
            <span className="flex size-8 shrink-0 items-end justify-center overflow-hidden rounded-sm bg-canvas">
              <Avatar appearance={a.profile.appearance} scale={1.6} crop />
            </span>
            <span className="min-w-0 flex-1">
              <span className="flex items-center gap-1.5">
                <span className="truncate text-[13px] font-medium">{a.profile.name}</span>
                <span className="truncate text-2xs text-subtle-foreground">{a.profile.role}</span>
              </span>
              <span className="block truncate text-2xs text-muted-foreground">{a.activity}</span>
            </span>
            <StateChip state={a.state} />
          </button>
        </li>
      ))}
    </ul>
  );
}

const time = (at: number) => new Date(at).toLocaleTimeString([], { hour: "2-digit", minute: "2-digit", second: "2-digit" });

export function AgentDetails({
  agent,
  nameOf,
  onSendTo,
  onCustomize,
  onReset,
}: {
  agent: AgentSnapshot;
  nameOf: (id: string) => string;
  onSendTo: (room: RoomId) => void;
  onCustomize: (change: { name?: string; appearance?: Appearance }) => void;
  onReset: () => void;
}) {
  const [customizing, setCustomizing] = useState(false);
  const p = agent.profile;
  const room = ROOMS.find((r) => r.id === agent.room)?.name;

  return (
    <div className="space-y-4">
      <div className="flex items-end gap-3">
        <div className="flex h-[92px] w-[76px] shrink-0 items-end justify-center rounded-md border bg-[#211c2c] pb-1">
          <Avatar appearance={p.appearance} scale={3} />
        </div>
        <div className="min-w-0 pb-1">
          <h3 className="truncate text-base font-medium tracking-tight">{p.name}</h3>
          <p className="text-xs text-muted-foreground">{p.role}</p>
          <p className="mt-1 truncate font-mono text-2xs text-subtle-foreground" title="Model assigned to this agent">
            {p.model}
          </p>
        </div>
      </div>

      <dl className="space-y-2.5 text-xs">
        <div className="flex items-center justify-between gap-2">
          <dt className="text-subtle-foreground">Status</dt>
          <dd className="flex items-center gap-1.5">
            <StateChip state={agent.state} />
            {room && <span className="text-subtle-foreground">· {room}</span>}
          </dd>
        </div>
        <div>
          <dt className="mb-0.5 text-subtle-foreground">Task</dt>
          <dd className="text-foreground">{agent.task ?? <span className="text-muted-foreground">No task right now</span>}</dd>
        </div>
        <div>
          <dt className="mb-0.5 text-subtle-foreground">Doing</dt>
          <dd className="text-foreground">
            {agent.activity}
            {agent.talkingWith && <span className="text-muted-foreground"> (with {nameOf(agent.talkingWith)})</span>}
          </dd>
        </div>
      </dl>

      {agent.origin === "simulated" && (
        <p className="flex gap-1.5 rounded-md border border-warning/20 bg-warning/[0.06] px-2.5 py-2 text-2xs leading-relaxed text-warning/90">
          <FlaskConical className="mt-px size-3 shrink-0" />
          This activity is simulated. {p.name} isn&apos;t connected to {p.model} or to your workspace.
        </p>
      )}

      <div>
        <h4 className="mb-1.5 text-2xs font-medium uppercase tracking-wider text-subtle-foreground">Go to</h4>
        <div className="flex gap-1">
          {ROOMS.map((r) => (
            <Button key={r.id} size="sm" variant="secondary" onClick={() => onSendTo(r.id)} disabled={agent.state === "talking"}>
              {r.id === "studio" ? "Desk" : r.name}
            </Button>
          ))}
        </div>
      </div>

      <div>
        <h4 className="mb-1.5 text-2xs font-medium uppercase tracking-wider text-subtle-foreground">Recent activity</h4>
        {agent.log.length === 0 ? (
          <p className="text-xs text-muted-foreground">Nothing yet.</p>
        ) : (
          <ol className="max-h-44 space-y-1 overflow-auto overscroll-contain pr-1">
            {agent.log.slice(0, 20).map((entry) => (
              <li key={entry.id} className="flex gap-2 text-xs leading-snug">
                <span className="shrink-0 font-mono text-2xs leading-[18px] text-subtle-foreground">{time(entry.at)}</span>
                <span className="min-w-0 flex-1 text-muted-foreground">{entry.text}</span>
                {entry.origin === "simulated" && (
                  <span className="h-fit shrink-0 rounded-sm bg-warning/10 px-1 text-[10px] text-warning/80" title="Simulated event">
                    sim
                  </span>
                )}
              </li>
            ))}
          </ol>
        )}
      </div>

      <div className="border-t pt-3">
        <button
          type="button"
          onClick={() => setCustomizing((v) => !v)}
          aria-expanded={customizing}
          className="flex w-full items-center justify-between text-2xs font-medium uppercase tracking-wider text-subtle-foreground hover:text-foreground"
        >
          Customize appearance
          <ChevronDown className={cn("size-3.5 transition-transform", customizing && "rotate-180")} />
        </button>
        {customizing && <Customizer profile={p} onChange={onCustomize} onReset={onReset} />}
      </div>
    </div>
  );
}

function Customizer({
  profile,
  onChange,
  onReset,
}: {
  profile: AgentProfile;
  onChange: (change: { name?: string; appearance?: Appearance }) => void;
  onReset: () => void;
}) {
  const a = profile.appearance;
  const set = (patch: Partial<Appearance>) => onChange({ appearance: { ...a, ...patch } });
  const original = DEFAULT_AGENTS.find((d) => d.id === profile.id);

  return (
    <div className="mt-3 space-y-3">
      <label className="block">
        <span className="mb-1 block text-2xs text-subtle-foreground">Name</span>
        <input
          key={profile.id}
          defaultValue={profile.name}
          maxLength={24}
          onBlur={(e) => {
            const name = e.target.value.trim();
            if (name && name !== profile.name) onChange({ name });
          }}
          onKeyDown={(e) => e.key === "Enter" && e.currentTarget.blur()}
          className="h-7 w-full rounded-md border border-input bg-canvas px-2 text-xs outline-none focus:border-primary/60"
        />
      </label>
      <Swatches label="Skin" colors={SKIN_TONES} value={a.skin} onPick={(skin) => set({ skin })} />
      <Chips label="Hair" options={HAIR_STYLES} value={a.hair} onPick={(hair) => set({ hair })} />
      <Swatches label="Hair color" colors={HAIR_COLORS} value={a.hairColor} onPick={(hairColor) => set({ hairColor })} />
      <Swatches label="Outfit" colors={OUTFIT_COLORS} value={a.outfit} onPick={(outfit) => set({ outfit })} />
      <Chips label="Accessory" options={ACCESSORIES} value={a.accessory} onPick={(accessory) => set({ accessory })} />
      {a.accessory !== "none" && a.accessory !== "glasses" && (
        <Swatches label="Accessory color" colors={OUTFIT_COLORS} value={a.accent} onPick={(accent) => set({ accent })} />
      )}
      {original && (
        <Button size="sm" variant="ghost" onClick={onReset}>
          <RotateCcw /> Reset to {original.name}&apos;s defaults
        </Button>
      )}
    </div>
  );
}

function Swatches({
  label,
  colors,
  value,
  onPick,
}: {
  label: string;
  colors: readonly string[];
  value: string;
  onPick: (color: string) => void;
}) {
  return (
    <fieldset>
      <legend className="mb-1 text-2xs text-subtle-foreground">{label}</legend>
      <div className="flex flex-wrap gap-1">
        {colors.map((color) => (
          <button
            key={color}
            type="button"
            aria-label={`${label} ${color}`}
            aria-pressed={value === color}
            onClick={() => onPick(color)}
            className={cn(
              "size-5 rounded-sm border border-black/30 transition-transform hover:scale-110",
              value === color && "ring-2 ring-primary ring-offset-1 ring-offset-panel",
            )}
            style={{ background: color }}
          />
        ))}
      </div>
    </fieldset>
  );
}

function Chips<T extends string>({
  label,
  options,
  value,
  onPick,
}: {
  label: string;
  options: readonly T[];
  value: T;
  onPick: (option: T) => void;
}) {
  return (
    <fieldset>
      <legend className="mb-1 text-2xs text-subtle-foreground">{label}</legend>
      <div className="flex flex-wrap gap-1">
        {options.map((option) => (
          <button
            key={option}
            type="button"
            aria-pressed={value === option}
            onClick={() => onPick(option)}
            className={cn(
              "rounded-sm border px-1.5 py-0.5 text-2xs capitalize",
              value === option ? "border-primary/50 bg-primary/15 text-primary" : "border-border-strong text-muted-foreground hover:text-foreground",
            )}
          >
            {option}
          </button>
        ))}
      </div>
    </fieldset>
  );
}
