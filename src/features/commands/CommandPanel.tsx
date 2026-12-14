import { Bot, Eraser, LoaderCircle, Square, SquareTerminal, X } from "lucide-react";
import { useEffect, useLayoutEffect, useRef, useState } from "react";
import { modKeyLabel } from "@/app/navigation";
import { Button } from "@/components/ui/button";
import { Kbd } from "@/components/ui/kbd";
import type { CommandRun, OutputChunk } from "@/core/exec/types";
import type { WorkspaceId } from "@/core/workspace/types";
import { cn } from "@/lib/utils";
import { ApprovalCard } from "./ApprovalCard";
import { CommandInput } from "./CommandInput";
import { useCommands } from "./CommandsProvider";

const HEIGHT_KEY = "relay.commands.height";
const MIN_HEIGHT = 160;

/**
 * Terminal-style panel docked under the workspace. Commands you type run right away; requests
 * from agents appear inline as approval cards. Scrollback is per session, not a history.
 */
export function CommandPanel({ workspaceId, workspaceName }: { workspaceId: WorkspaceId; workspaceName: string }) {
  const { runs, outputs, setPanelOpen, clear, pendingCount, runningCount, cancel } = useCommands();
  const latestRunning = [...runs].reverse().find((r) => r.status === "running");
  const [height, setHeight] = useState(() => Number(localStorage.getItem(HEIGHT_KEY)) || 340);
  const panelRef = useRef<HTMLDivElement>(null);
  const scrollRef = useRef<HTMLDivElement>(null);
  const stick = useRef(true);

  // Follow new output while the user is at the bottom, like a terminal.
  // biome-ignore lint/correctness/useExhaustiveDependencies: re-run whenever content changes
  useLayoutEffect(() => {
    const el = scrollRef.current;
    if (el && stick.current) el.scrollTop = el.scrollHeight;
  }, [runs, outputs]);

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
    <div ref={panelRef} style={{ height }} className="relative flex shrink-0 flex-col border-t bg-canvas">
      {/* biome-ignore lint/a11y/noStaticElementInteractions: pointer-only resize handle; the panel also has a fixed default size */}
      <div onPointerDown={startResize} className="absolute inset-x-0 -top-1 z-10 h-2 cursor-row-resize" aria-hidden />
      <header className="flex h-8 shrink-0 items-center gap-2 border-b bg-background px-3">
        <SquareTerminal className="size-3.5 text-muted-foreground" />
        <h2 className="text-xs font-medium">Terminal</h2>
        {pendingCount > 0 && (
          <span className="rounded-sm bg-warning/15 px-1.5 text-2xs text-warning">
            {pendingCount} agent request{pendingCount === 1 ? "" : "s"} awaiting approval
          </span>
        )}
        {runningCount > 0 && <span className="rounded-sm bg-primary/15 px-1.5 text-2xs text-primary">{runningCount} running</span>}
        {latestRunning && (
          <button
            type="button"
            onClick={() => void cancel(latestRunning.id)}
            title={`Stop  (Ctrl+C)`}
            className="inline-flex items-center gap-1 rounded-sm px-1.5 py-0.5 text-2xs text-muted-foreground hover:bg-white/[0.06] hover:text-foreground"
          >
            <Square className="size-2.5 fill-current" /> Stop
          </button>
        )}
        <span className="ml-auto text-2xs text-subtle-foreground">
          <Kbd>{modKeyLabel}</Kbd> <Kbd>`</Kbd>
        </span>
        <Button size="icon" variant="ghost" aria-label="Clear terminal" title="Clear" onClick={clear}>
          <Eraser />
        </Button>
        <Button size="icon" variant="ghost" aria-label="Close terminal" onClick={() => setPanelOpen(false)}>
          <X />
        </Button>
      </header>

      <div
        ref={scrollRef}
        onScroll={(e) => {
          const el = e.currentTarget;
          stick.current = el.scrollHeight - el.scrollTop - el.clientHeight < 24;
        }}
        className="selectable min-h-0 flex-1 overflow-auto py-2 font-mono text-xs leading-[1.55]"
        aria-label="Terminal output"
        role="log"
      >
        {runs.length === 0 && (
          <p className="px-4 pb-1 text-subtle-foreground">
            Commands run directly in {workspaceName}, without a shell. Pipes, &amp;&amp; and redirection aren&apos;t available.
          </p>
        )}
        {runs.map((run) => (
          <Entry key={run.id} run={run} output={outputs[run.id]} workspaceName={workspaceName} />
        ))}
      </div>
      <CommandInput workspaceId={workspaceId} workspaceName={workspaceName} />
    </div>
  );
}

function Entry({ run, output, workspaceName }: { run: CommandRun; output: OutputChunk[] | undefined; workspaceName: string }) {
  const { approve, reject, cancel, busyId, actionError, dismissActionError } = useCommands();
  const agent = run.origin === "agent";

  return (
    <div className="px-4 pb-1.5">
      <div className="flex items-center gap-2">
        <span className="shrink-0 text-subtle-foreground">
          {workspaceName}
          {run.cwd && `/${run.cwd}`}
        </span>
        <span className="text-primary">›</span>
        <span className="min-w-0 break-all text-foreground">{run.command}</span>
        {agent && (
          <span className="inline-flex shrink-0 items-center gap-1 rounded-sm bg-primary/15 px-1 font-sans text-2xs text-primary">
            <Bot className="size-3" /> agent
          </span>
        )}
        <span className="ml-auto flex shrink-0 items-center gap-2 font-sans text-2xs">
          {run.status === "running" && (
            <>
              <LoaderCircle className="size-3 animate-spin text-primary" />
              <button
                type="button"
                onClick={() => void cancel(run.id)}
                disabled={busyId === run.id}
                className="inline-flex items-center gap-1 rounded-sm px-1.5 py-0.5 text-muted-foreground hover:bg-white/[0.06] hover:text-foreground"
              >
                <Square className="size-2.5 fill-current" /> Stop
              </button>
            </>
          )}
          {run.status === "failed" && run.exitCode != null && <span className="text-destructive">exit {run.exitCode}</span>}
        </span>
      </div>

      {actionError?.id === run.id && (
        <div role="alert" className="mt-1 flex items-center gap-2 font-sans text-destructive">
          <span className="flex-1">{actionError.message}</span>
          <button type="button" aria-label="Dismiss" onClick={dismissActionError}>
            <X className="size-3.5" />
          </button>
        </div>
      )}

      {run.status === "awaiting-approval" ? (
        <div className="my-1 font-sans">
          <ApprovalCard run={run} busy={busyId === run.id} onApprove={() => void approve(run.id)} onReject={() => void reject(run.id)} />
        </div>
      ) : run.status === "blocked" ? (
        <div className="text-destructive">Blocked: {run.reasons[0] ?? run.summary}</div>
      ) : run.status === "rejected" ? (
        <div className="italic text-subtle-foreground">Rejected. {run.error ?? "Nothing was run."}</div>
      ) : run.status === "interrupted" ? (
        <div className="italic text-subtle-foreground">Relay closed before this finished.</div>
      ) : (
        <Output chunks={output} />
      )}
    </div>
  );
}

function Output({ chunks }: { chunks: OutputChunk[] | undefined }) {
  if (!chunks?.length) return null;
  return (
    <pre className="whitespace-pre-wrap break-words">
      {chunks.map((c, i) => (
        <span
          // biome-ignore lint/suspicious/noArrayIndexKey: chunks are append-only
          key={i}
          className={cn(c.stream === "stderr" && "text-destructive/90", c.stream === "system" && "italic text-subtle-foreground")}
        >
          {c.stream === "system" && i > 0 && !chunks[i - 1]?.text.endsWith("\n") ? `\n${c.text}` : c.text}
        </span>
      ))}
    </pre>
  );
}

/** Focuses the prompt when the panel opens. */
export function useFocusOnOpen(ref: React.RefObject<HTMLInputElement | null>) {
  useEffect(() => {
    ref.current?.focus({ preventScroll: true });
  }, [ref]);
}
