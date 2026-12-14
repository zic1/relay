import { Search, Square, SquareTerminal, X } from "lucide-react";
import { useEffect, useMemo, useRef, useState } from "react";
import { Button } from "@/components/ui/button";
import { Kbd } from "@/components/ui/kbd";
import { modKeyLabel } from "@/app/navigation";
import type { CommandRun } from "@/core/exec/types";
import { isLive } from "@/core/exec/types";
import type { WorkspaceId } from "@/core/workspace/types";
import { cn } from "@/lib/utils";
import { ApprovalCard } from "./ApprovalCard";
import { CommandInput } from "./CommandInput";
import { useCommands } from "./CommandsProvider";
import { cwdLabel, formatClock, formatDuration, RiskBadge, StatusLabel } from "./labels";
import { TerminalOutput } from "./TerminalOutput";

const HEIGHT_KEY = "relay.commands.height";
const MIN_HEIGHT = 180;

/** Docked at the bottom of the workspace: request, approve, watch and review commands. */
export function CommandPanel({ workspaceId }: { workspaceId: WorkspaceId }) {
  const { runs, selectedId, select, setPanelOpen, pendingCount, runningCount } = useCommands();
  const [height, setHeight] = useState(() => Number(localStorage.getItem(HEIGHT_KEY)) || 360);
  const [filter, setFilter] = useState("");
  const panelRef = useRef<HTMLDivElement>(null);

  const visible = useMemo(() => {
    const q = filter.trim().toLowerCase();
    return q ? runs.filter((r) => `${r.command} ${r.status} ${r.risk} ${r.cwd}`.toLowerCase().includes(q)) : runs;
  }, [runs, filter]);
  const pending = visible.filter((r) => r.status === "awaiting-approval");
  const others = visible.filter((r) => r.status !== "awaiting-approval");

  // Default selection: the oldest request still waiting, otherwise the newest run.
  useEffect(() => {
    if (selectedId && runs.some((r) => r.id === selectedId)) return;
    const next = runs.filter((r) => r.status === "awaiting-approval").at(-1) ?? runs[0];
    if (next) select(next.id);
  }, [runs, selectedId, select]);

  const selected = runs.find((r) => r.id === selectedId) ?? null;

  const startResize = (e: React.PointerEvent) => {
    e.preventDefault();
    const startY = e.clientY;
    const startH = height;
    const max = Math.max(MIN_HEIGHT, (panelRef.current?.parentElement?.clientHeight ?? 800) - 120);
    const onMove = (ev: PointerEvent) => setHeight(Math.min(max, Math.max(MIN_HEIGHT, startH + startY - ev.clientY)));
    const onUp = () => {
      window.removeEventListener("pointermove", onMove);
      window.removeEventListener("pointerup", onUp);
      setHeight((h) => {
        localStorage.setItem(HEIGHT_KEY, String(h));
        return h;
      });
    };
    window.addEventListener("pointermove", onMove);
    window.addEventListener("pointerup", onUp);
  };

  return (
    <div ref={panelRef} style={{ height }} className="relative flex shrink-0 flex-col border-t bg-background">
      {/* biome-ignore lint/a11y/noStaticElementInteractions: pointer-only resize handle; the panel also has a fixed default size */}
      <div onPointerDown={startResize} className="absolute inset-x-0 -top-1 z-10 h-2 cursor-row-resize" aria-hidden />
      <header className="flex h-8 shrink-0 items-center gap-2 border-b px-3">
        <SquareTerminal className="size-3.5 text-muted-foreground" />
        <h2 className="text-xs font-medium">Commands</h2>
        {pendingCount > 0 && <span className="rounded-sm bg-warning/15 px-1.5 text-2xs text-warning">{pendingCount} awaiting approval</span>}
        {runningCount > 0 && <span className="rounded-sm bg-primary/15 px-1.5 text-2xs text-primary">{runningCount} running</span>}
        <span className="ml-auto text-2xs text-subtle-foreground">
          <Kbd>{modKeyLabel}</Kbd> <Kbd>`</Kbd>
        </span>
        <Button size="icon" variant="ghost" aria-label="Close commands panel" onClick={() => setPanelOpen(false)}>
          <X />
        </Button>
      </header>

      <div className="flex min-h-0 flex-1">
        <aside className="flex w-72 shrink-0 flex-col border-r" aria-label="Command history">
          <div className="flex h-8 shrink-0 items-center gap-1.5 border-b px-2.5">
            <Search className="size-3 text-subtle-foreground" />
            <input
              value={filter}
              onChange={(e) => setFilter(e.target.value)}
              placeholder="Filter history"
              aria-label="Filter history"
              className="min-w-0 flex-1 bg-transparent text-xs outline-none placeholder:text-subtle-foreground"
            />
          </div>
          <RunList pending={pending} others={others} selectedId={selectedId} onSelect={select} filtered={filter.trim() !== ""} />
        </aside>
        <div className="flex min-w-0 flex-1 flex-col">
          {selected ? (
            <RunDetail key={selected.id} run={selected} />
          ) : (
            <div className="flex flex-1 flex-col items-center justify-center gap-1 px-6 text-center text-xs text-subtle-foreground">
              <SquareTerminal className="mb-1 size-5" strokeWidth={1.4} />
              <p>Commands run in this workspace without a shell.</p>
              <p>You'll see exactly what will run and approve it before anything that can change files, use the network or delete data.</p>
            </div>
          )}
        </div>
      </div>
      <CommandInput workspaceId={workspaceId} />
    </div>
  );
}

function RunList({
  pending,
  others,
  selectedId,
  onSelect,
  filtered,
}: {
  pending: CommandRun[];
  others: CommandRun[];
  selectedId: string | null;
  onSelect: (id: CommandRun["id"]) => void;
  filtered: boolean;
}) {
  const { hasMoreHistory, loadOlder, historyError } = useCommands();
  return (
    <div className="min-h-0 flex-1 overflow-auto py-1" role="listbox" aria-label="Commands">
      {historyError && <p className="px-3 py-2 text-xs text-destructive">Couldn't load history: {historyError}</p>}
      {pending.length > 0 && <GroupLabel>Needs approval</GroupLabel>}
      {pending.map((r) => (
        <RunRow key={r.id} run={r} selected={r.id === selectedId} onSelect={onSelect} />
      ))}
      {others.length > 0 && pending.length > 0 && <GroupLabel>History</GroupLabel>}
      {others.map((r) => (
        <RunRow key={r.id} run={r} selected={r.id === selectedId} onSelect={onSelect} />
      ))}
      {pending.length + others.length === 0 && (
        <p className="px-3 py-3 text-xs text-subtle-foreground">{filtered ? "No matching commands." : "No commands yet in this workspace."}</p>
      )}
      {hasMoreHistory && !filtered && (
        <button type="button" onClick={() => void loadOlder()} className="w-full px-3 py-2 text-left text-xs text-primary hover:underline">
          Load older commands
        </button>
      )}
    </div>
  );
}

function GroupLabel({ children }: { children: React.ReactNode }) {
  return <div className="px-3 pt-2 pb-1 text-2xs font-medium tracking-wider text-subtle-foreground uppercase">{children}</div>;
}

function RunRow({ run, selected, onSelect }: { run: CommandRun; selected: boolean; onSelect: (id: CommandRun["id"]) => void }) {
  return (
    <button
      type="button"
      role="option"
      aria-selected={selected}
      onClick={() => onSelect(run.id)}
      className={cn(
        "flex w-full flex-col gap-0.5 border-l-2 border-transparent px-2.5 py-1.5 text-left hover:bg-white/[0.03]",
        selected && "border-primary bg-accent/60 hover:bg-accent/60",
      )}
    >
      <span className="truncate font-mono text-xs" title={run.command}>
        {run.command}
      </span>
      <span className="flex items-center gap-2 text-2xs text-subtle-foreground">
        <StatusLabel status={run.status} exitCode={run.exitCode} className="text-2xs [&_svg]:size-3" />
        <span className="ml-auto">{formatClock(run.requestedAt)}</span>
      </span>
    </button>
  );
}

function RunDetail({ run }: { run: CommandRun }) {
  const { outputs, approve, reject, cancel, busyId, actionError, dismissActionError } = useCommands();
  const live = isLive(run.status);
  const [now, setNow] = useState(Date.now());

  useEffect(() => {
    if (run.status !== "running") return;
    const t = setInterval(() => setNow(Date.now()), 500);
    return () => clearInterval(t);
  }, [run.status]);

  const awaiting = run.status === "awaiting-approval" || run.status === "blocked";
  const duration = formatDuration(run.startedAt, run.finishedAt, now);

  return (
    <div className="flex min-h-0 flex-1 flex-col">
      <div className="flex shrink-0 items-center gap-3 border-b px-3 py-1.5">
        <StatusLabel status={run.status} exitCode={run.exitCode} />
        <RiskBadge risk={run.risk} />
        <span className="min-w-0 truncate font-mono text-2xs text-subtle-foreground" title={run.cwd}>
          {cwdLabel(run.cwd)}
        </span>
        <span className="ml-auto flex shrink-0 items-center gap-3 text-2xs text-subtle-foreground">
          {run.origin === "agent" && <span>by agent</span>}
          <span title={`Requested ${run.requestedAt}`}>{formatClock(run.requestedAt)}</span>
          {duration && <span className="font-mono">{duration}</span>}
          {run.decision === "auto-approved" && <span title="Read-only commands run without asking (Settings → Command permissions)">auto-approved</span>}
        </span>
        {run.status === "running" && (
          <Button size="sm" variant="secondary" disabled={busyId === run.id} onClick={() => void cancel(run.id)}>
            <Square className="fill-current" /> Stop
          </Button>
        )}
      </div>

      {actionError?.id === run.id && (
        <div role="alert" className="flex items-center gap-3 border-b bg-destructive/10 px-3 py-1.5 text-xs text-destructive">
          <span className="selectable flex-1">{actionError.message}</span>
          <button type="button" aria-label="Dismiss" onClick={dismissActionError}>
            <X className="size-3.5" />
          </button>
        </div>
      )}
      {run.error && run.status === "error" && (
        <div role="alert" className="border-b bg-destructive/10 px-3 py-1.5 text-xs text-destructive">
          <span className="selectable">{run.error}</span>
        </div>
      )}

      {awaiting ? (
        <div className="min-h-0 flex-1 overflow-auto">
          <ApprovalCard
            run={run}
            busy={busyId === run.id}
            onApprove={() => void approve(run.id)}
            onReject={() => void reject(run.id)}
          />
        </div>
      ) : (
        <>
          <div className="shrink-0 border-b px-3 py-1.5 font-mono text-xs selectable" title={run.summary}>
            <span className="text-primary">›</span> {run.command}
          </div>
          <div className="min-h-0 flex-1">
            <TerminalOutput
              chunks={run.startedAt ? outputs[run.id] : (outputs[run.id] ?? [])}
              live={live}
              truncated={run.outputTruncated}
              emptyText={run.status === "rejected" ? `Rejected. ${run.error ?? "Nothing was run."}` : run.status === "interrupted" ? "Relay closed before this command finished." : "No output."}
            />
          </div>
        </>
      )}
    </div>
  );
}
