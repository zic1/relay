import { FlaskConical, Minus, Radio, Pause, Play, Plus, Tag } from "lucide-react";
import { useCallback, useEffect, useMemo, useRef, useState, useSyncExternalStore } from "react";
import { AreaFrame } from "@/app/AreaFrame";
import { getArea } from "@/app/areas";
import { useNavigation } from "@/app/navigation";
import { Button } from "@/components/ui/button";
import { Kbd } from "@/components/ui/kbd";
import { Tooltip, TooltipContent, TooltipTrigger } from "@/components/ui/tooltip";
import { ipc } from "@/core/ipc/client";
import { cn } from "@/lib/utils";
import { clearCharacterCache } from "./art/character";
import { AgentDetails, Roster } from "./OfficeInspector";
import { OfficeCanvas, type OfficeCanvasHandle } from "./OfficeCanvas";
import { type Appearance, loadAgents, resetCustomization, saveCustomization, DEFAULT_AGENTS } from "./engine/agents";
import { OfficeEventBus } from "./engine/events";
import { Office } from "./engine/office";
import { type LiveAssignment, LiveAgentSource } from "./engine/liveSource";
import { SimulatedAgentSource } from "./engine/simulator";
import { ROOMS } from "./engine/world";

/** One office per app session; it keeps running state while you visit other areas (paused). */
function createOffice() {
  const office = new Office(loadAgents());
  const bus = new OfficeEventBus();
  bus.subscribe((event) => office.handle(event));
  const simulator = new SimulatedAgentSource(() => office.agents.map((a) => a.profile));
  const liveListeners = new Set<(a: LiveAssignment[]) => void>();
  const live = new LiveAgentSource(
    () => office.agents.map((a) => a.profile.id),
    ipc.agent.onEvent,
    (assignments) => {
      simulator.setLive(assignments.map((a) => a.agentId));
      for (const a of assignments) if (a.model) office.updateProfile(a.agentId, { model: a.model });
      for (const l of liveListeners) l(assignments);
    },
  );
  return { office, bus, simulator, live, liveListeners };
}

function usePageVisible() {
  const [visible, setVisible] = useState(!document.hidden);
  useEffect(() => {
    const onChange = () => setVisible(!document.hidden);
    document.addEventListener("visibilitychange", onChange);
    return () => document.removeEventListener("visibilitychange", onChange);
  }, []);
  return visible;
}

export function OfficeArea() {
  const area = getArea("office");
  const { active } = useNavigation();
  const [{ office, bus, simulator, live, liveListeners }] = useState(createOffice);
  const [liveAgents, setLiveAgents] = useState<LiveAssignment[]>([]);
  const agents = useSyncExternalStore(office.subscribe, office.snapshot);
  const [selectedId, setSelectedId] = useState<string | null>(null);
  const [paused, setPaused] = useState(false);
  const [showNames, setShowNames] = useState(true);
  const canvasRef = useRef<OfficeCanvasHandle>(null);
  const visible = usePageVisible();
  const onScreen = active === "office" && visible;

  // Real sessions are followed all the time, so the office is current when you come back.
  useEffect(() => {
    if (!ipc.isAvailable()) return;
    liveListeners.add(setLiveAgents);
    live.start(bus.publish);
    return () => {
      live.stop();
      liveListeners.delete(setLiveAgents);
    };
  }, [live, liveListeners, bus]);

  // The simulation only runs while you're looking at it.
  useEffect(() => {
    simulator.start(bus.publish);
    return () => simulator.stop();
  }, [simulator, bus]);
  useEffect(() => {
    simulator.setPaused(paused || !onScreen);
  }, [simulator, paused, onScreen]);

  // Space pauses, Escape deselects.
  useEffect(() => {
    if (!onScreen) return;
    const onKeyDown = (e: KeyboardEvent) => {
      const el = e.target as HTMLElement | null;
      if (el && (el.tagName === "INPUT" || el.tagName === "TEXTAREA" || el.isContentEditable)) return;
      if (e.key === " " && !e.ctrlKey && !e.metaKey && !e.altKey) {
        e.preventDefault();
        setPaused((p) => !p);
      } else if (e.key === "Escape") setSelectedId(null);
    };
    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, [onScreen]);

  const selected = useMemo(() => agents.find((a) => a.id === selectedId) ?? null, [agents, selectedId]);

  const customize = useCallback(
    (id: string, change: { name?: string; appearance?: Appearance }) => {
      saveCustomization(id, change);
      office.updateProfile(id, change);
    },
    [office],
  );

  const reset = useCallback(
    (id: string) => {
      resetCustomization(id);
      const original = DEFAULT_AGENTS.find((a) => a.id === id);
      if (original) office.updateProfile(id, { name: original.name, appearance: original.appearance });
      clearCharacterCache();
    },
    [office],
  );

  const select = (id: string | null) => {
    setSelectedId(id);
    if (id) canvasRef.current?.focusAgent(id);
  };

  return (
    <AreaFrame
      area={area}
      meta={
        <span className="inline-flex items-center gap-1.5">
        {liveAgents.length > 0 && (
          <span className="anim-pop inline-flex items-center gap-1 rounded-sm bg-success/10 px-1.5 py-px text-2xs font-medium text-success">
            <Radio className="size-3" /> {liveAgents.length} live
          </span>
        )}
        {liveAgents.length < agents.length && (
        <Tooltip>
          <TooltipTrigger asChild>
            <span className="inline-flex cursor-default items-center gap-1 rounded-sm bg-warning/10 px-1.5 py-px text-2xs font-medium text-warning">
              <FlaskConical className="size-3" /> Simulated activity
            </span>
          </TooltipTrigger>
          <TooltipContent className="max-w-72 leading-relaxed">
            {liveAgents.length > 0
              ? "Agents marked live follow your agent sessions. The others are a demo: they aren't connected to any model and never touch your workspace."
              : "These agents are a demo: they aren't connected to any model and never touch your workspace. When you start an agent session, it takes over one of them."}
          </TooltipContent>
        </Tooltip>
        )}
        </span>
      }
    >
      <div className="flex h-full min-h-0">
        <div className="relative min-w-0 flex-1 overflow-hidden bg-[#16131d]">
          <OfficeCanvas
            ref={canvasRef}
            office={office}
            running={onScreen}
            paused={paused}
            selectedId={selectedId}
            showNames={showNames}
            onSelect={(id) => setSelectedId(id)}
          />

          {/* Toolbar over the canvas. */}
          <div className="pointer-events-none absolute inset-x-3 top-3 flex items-start justify-between gap-3">
            <div className="pointer-events-auto flex items-center gap-1 rounded-md border border-border-strong bg-panel/90 p-0.5 shadow-lg shadow-black/30 backdrop-blur">
              {ROOMS.map((room) => (
                <button
                  key={room.id}
                  type="button"
                  onClick={() => canvasRef.current?.focusRoom(room.id)}
                  className="rounded-sm px-2 py-1 text-xs text-muted-foreground hover:bg-white/[0.06] hover:text-foreground"
                >
                  {room.name}
                </button>
              ))}
              <span className="mx-0.5 h-4 w-px bg-border-strong" />
              <Button size="icon" variant="ghost" aria-label="Zoom out" onClick={() => canvasRef.current?.zoom(-1)}>
                <Minus />
              </Button>
              <Button size="icon" variant="ghost" aria-label="Zoom in" onClick={() => canvasRef.current?.zoom(1)}>
                <Plus />
              </Button>
            </div>
            <div className="pointer-events-auto flex items-center gap-1 rounded-md border border-border-strong bg-panel/90 p-0.5 shadow-lg shadow-black/30 backdrop-blur">
              <Button
                size="icon"
                variant="ghost"
                aria-label={showNames ? "Hide name tags" : "Show name tags"}
                aria-pressed={showNames}
                title={showNames ? "Hide name tags" : "Show name tags"}
                className={cn(showNames && "text-foreground")}
                onClick={() => setShowNames((v) => !v)}
              >
                <Tag />
              </Button>
              <Button size="sm" variant="ghost" onClick={() => setPaused((p) => !p)} title="Pause or resume (Space)">
                {paused ? <Play /> : <Pause />}
                {paused ? "Resume" : "Pause"}
              </Button>
            </div>
          </div>

          {paused && (
            <div className="pointer-events-none absolute inset-x-0 bottom-4 flex justify-center">
              <span className="rounded-md border border-border-strong bg-panel/90 px-3 py-1.5 text-xs text-muted-foreground shadow-lg">
                Paused · press <Kbd>Space</Kbd> to resume
              </span>
            </div>
          )}
        </div>

        <aside className="flex w-80 shrink-0 flex-col border-l bg-panel" aria-label="Agent inspector">
          <div className="border-b p-2">
            <Roster agents={agents} selectedId={selectedId} onSelect={select} />
          </div>
          <div className="min-h-0 flex-1 overflow-auto p-4">
            {selected ? (
              <AgentDetails
                key={selected.id}
                agent={selected}
                nameOf={office.nameOf}
                onSendTo={(room) => office.sendTo(selected.id, room)}
                onCustomize={(change) => customize(selected.id, change)}
                onReset={() => reset(selected.id)}
              />
            ) : (
              <div className="pt-6 text-center text-xs leading-relaxed text-subtle-foreground">
                Click an agent in the office or in the list
                <br />
                to see what they&apos;re doing.
              </div>
            )}
          </div>
        </aside>
      </div>
    </AreaFrame>
  );
}
