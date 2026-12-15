import { AlertTriangle, Bot, Eraser, ListChecks, LoaderCircle, Plus, Square, SquareTerminal, X } from "lucide-react";
import { useCallback, useEffect, useLayoutEffect, useRef, useState } from "react";
import { modKeyLabel } from "@/app/navigation";
import { Button } from "@/components/ui/button";
import { Kbd } from "@/components/ui/kbd";
import type { CommandRun, OutputChunk } from "@/core/exec/types";
import type { TerminalId, TerminalInfo } from "@/core/terminal/types";
import type { WorkspaceId } from "@/core/workspace/types";
import { TerminalView } from "@/features/terminal/TerminalView";
import { useTerminals } from "@/features/terminal/useTerminals";
import { cn } from "@/lib/utils";
import { ApprovalCard } from "./ApprovalCard";
import { CommandInput } from "./CommandInput";
import { useCommands } from "./CommandsProvider";

const HEIGHT_KEY = "relay.commands.height";
const MIN_HEIGHT = 160;

/**
 * The panel docked under the workspace. The **Commands** tab runs single commands without a
 * shell and shows agent requests as approval cards (M2). Each other tab is an interactive
 * shell on a PTY (M7, ADR-0010), started by the user in the workspace root.
 */
export function CommandPanel({
  workspaceId,
  workspaceName,
  open,
}: {
  workspaceId: WorkspaceId;
  workspaceName: string;
  open: boolean;
}) {
  const { setPanelOpen, panelTab, setPanelTab, pendingCount } = useCommands();
  const { terminals, create, close, creating, error, setError } = useTerminals(workspaceId);
  const [titles, setTitles] = useState<Record<string, string>>({});
  const [height, setHeight] = useState(() => Number(localStorage.getItem(HEIGHT_KEY)) || 340);
  const panelRef = useRef<HTMLDivElement>(null);
  const active = panelTab === "commands" ? null : terminals.find((t) => t.id === panelTab) ?? null;

  // A closed or vanished terminal falls back to the Commands tab.
  useEffect(() => {
    if (panelTab !== "commands" && !terminals.some((t) => t.id === panelTab)) setPanelTab("commands");
  }, [panelTab, terminals, setPanelTab]);

  const newTerminal = useCallback(async () => {
    setPanelOpen(true);
    const info = await create();
    if (info) setPanelTab(info.id);
  }, [create, setPanelOpen, setPanelTab]);

  const closeTerminal = useCallback(
    (t: TerminalInfo) => {
      const index = terminals.findIndex((x) => x.id === t.id);
      const next = terminals[index + 1] ?? terminals[index - 1];
      void close(t.id);
      if (panelTab === t.id) setPanelTab(next ? next.id : "commands");
    },
    [terminals, close, panelTab, setPanelTab],
  );

  // Ctrl+Shift+` opens a new terminal (Ctrl+` toggles the panel, in CommandsProvider).
  useEffect(() => {
    const onKeyDown = (e: KeyboardEvent) => {
      if ((e.ctrlKey || e.metaKey) && e.shiftKey && !e.altKey && e.code === "Backquote") {
        e.preventDefault();
        void newTerminal();
      }
    };
    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, [newTerminal]);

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

  const onTabKeyDown = (e: React.KeyboardEvent) => {
    if (e.key !== "ArrowRight" && e.key !== "ArrowLeft") return;
    const ids: Array<"commands" | TerminalId> = ["commands", ...terminals.map((t) => t.id)];
    const i = ids.indexOf(panelTab);
    const next = ids[(i + (e.key === "ArrowRight" ? 1 : ids.length - 1)) % ids.length];
    if (next) {
      e.preventDefault();
      setPanelTab(next);
      requestAnimationFrame(() => document.getElementById(`panel-tab-${next}`)?.focus());
    }
  };

  return (
    <div ref={panelRef} hidden={!open} style={{ height }} className="relative shrink-0 flex-col border-t bg-canvas [&:not([hidden])]:flex">
      {/* biome-ignore lint/a11y/noStaticElementInteractions: pointer-only resize handle; the panel also has a fixed default size */}
      <div onPointerDown={startResize} className="absolute inset-x-0 -top-1 z-10 h-2 cursor-row-resize" aria-hidden />
      <header className="flex h-8 shrink-0 items-center gap-1 border-b bg-background pr-2 pl-1.5">
        <div role="tablist" aria-label="Terminal tabs" onKeyDown={onTabKeyDown} className="flex min-w-0 items-center gap-0.5 overflow-x-auto">
          <PanelTab id="commands" selected={panelTab === "commands"} onSelect={() => setPanelTab("commands")}>
            <ListChecks className="size-3.5" />
            Commands
            {pendingCount > 0 && (
              <span className="rounded-sm bg-warning/15 px-1 text-2xs text-warning" title="Agent requests awaiting approval">
                {pendingCount}
              </span>
            )}
          </PanelTab>
          {terminals.map((t, i) => (
            <PanelTab
              key={t.id}
              id={t.id}
              selected={panelTab === t.id}
              onSelect={() => setPanelTab(t.id)}
              onClose={() => closeTerminal(t)}
              title={titles[t.id] || t.cwd}
            >
              <SquareTerminal className="size-3.5" />
              {t.shell} {terminals.length > 1 ? i + 1 : ""}
              {t.status.state === "exited" && <span className="text-2xs text-subtle-foreground">ended</span>}
            </PanelTab>
          ))}
        </div>
        <button
          type="button"
          aria-label="New terminal"
          title="New terminal  (Ctrl+Shift+`)"
          disabled={creating}
          onClick={() => void newTerminal()}
          className="inline-flex size-6 shrink-0 items-center justify-center rounded-sm text-muted-foreground transition-colors hover:bg-white/[0.06] hover:text-foreground disabled:opacity-40"
        >
          {creating ? <LoaderCircle className="size-3.5 animate-spin" /> : <Plus className="size-3.5" />}
        </button>
        <div className="ml-auto flex min-w-0 items-center gap-2">
          {active ? <TerminalStatusLine info={active} title={titles[active.id]} /> : <CommandsToolbar />}
          <span className="hidden shrink-0 text-2xs text-subtle-foreground sm:inline">
            <Kbd>{modKeyLabel}</Kbd> <Kbd>`</Kbd>
          </span>
          <Button size="icon" variant="ghost" aria-label="Hide panel" title="Hide panel" onClick={() => setPanelOpen(false)}>
            <X />
          </Button>
        </div>
      </header>

      {error && (
        <div role="alert" className="anim-drop flex items-center gap-2 border-b bg-destructive/10 px-3 py-1.5 text-xs text-destructive">
          <AlertTriangle className="size-3.5 shrink-0" />
          <span className="selectable min-w-0 flex-1">{error}</span>
          <button type="button" aria-label="Dismiss" onClick={() => setError(null)}>
            <X className="size-3.5" />
          </button>
        </div>
      )}

      <div className="relative min-h-0 flex-1">
        <div role="tabpanel" aria-labelledby="panel-tab-commands" hidden={panelTab !== "commands"} className="h-full flex-col [&:not([hidden])]:flex">
          <CommandsView workspaceId={workspaceId} workspaceName={workspaceName} onNewTerminal={() => void newTerminal()} />
        </div>
        {terminals.map((t) => (
          <div key={t.id} role="tabpanel" aria-labelledby={`panel-tab-${t.id}`} hidden={panelTab !== t.id} className="h-full flex-col [&:not([hidden])]:flex">
            <div className="min-h-0 flex-1">
              <TerminalView
                id={t.id}
                active={open && panelTab === t.id}
                onTitle={(title) =>
                  // Windows sets the title to the shell's own path at start; only keep real titles.
                  setTitles((prev) => ({ ...prev, [t.id]: /\.exe$/i.test(title.trim()) ? "" : title }))
                }
                onError={setError}
              />
            </div>
            {t.status.state === "exited" && (
              <div className="anim-drop flex shrink-0 items-center gap-3 border-t bg-background px-3 py-1.5 text-xs">
                <span className={cn("flex-1", t.status.code ? "text-destructive" : "text-muted-foreground")}>
                  {t.shell} ended
                  {t.status.code != null ? ` with exit code ${t.status.code}` : ""}. Its output stays until you close the tab.
                </span>
                <Button size="sm" variant="secondary" onClick={() => void newTerminal()}>
                  New terminal
                </Button>
                <Button size="sm" variant="ghost" onClick={() => closeTerminal(t)}>
                  Close
                </Button>
              </div>
            )}
          </div>
        ))}
      </div>
    </div>
  );
}

function PanelTab({
  id,
  selected,
  onSelect,
  onClose,
  title,
  children,
}: {
  id: string;
  selected: boolean;
  onSelect: () => void;
  onClose?: () => void;
  title?: string;
  children: React.ReactNode;
}) {
  return (
    <div
      className={cn(
        "group flex h-6 shrink-0 items-center rounded-sm text-xs transition-colors",
        selected ? "bg-accent text-accent-foreground" : "text-muted-foreground hover:bg-white/[0.04] hover:text-foreground",
      )}
    >
      <button
        type="button"
        role="tab"
        id={`panel-tab-${id}`}
        aria-selected={selected}
        tabIndex={selected ? 0 : -1}
        title={title}
        onClick={onSelect}
        onAuxClick={(e) => e.button === 1 && onClose?.()}
        className="flex h-full items-center gap-1.5 pr-1.5 pl-2"
      >
        {children}
      </button>
      {onClose && (
        <button
          type="button"
          aria-label="Close terminal"
          title="Close terminal (ends its programs)"
          onClick={onClose}
          className={cn(
            "mr-0.5 rounded-sm p-0.5 text-subtle-foreground transition-opacity group-focus-within:opacity-100 group-hover:opacity-100 hover:bg-white/[0.08] hover:text-foreground",
            !selected && "opacity-0",
          )}
        >
          <X className="size-3" />
        </button>
      )}
    </div>
  );
}

function TerminalStatusLine({ info, title }: { info: TerminalInfo; title: string | undefined }) {
  return (
    <span className="flex min-w-0 items-center gap-2 text-2xs text-subtle-foreground">
      {info.elevated && (
        <span className="shrink-0 rounded-sm bg-warning/15 px-1.5 text-warning" title="Relay is running as administrator, so this shell is too.">
          administrator
        </span>
      )}
      <span className="selectable min-w-0 truncate font-mono" title={`Started in ${info.cwd}`}>
        {title && title !== info.shell ? title : info.cwd}
      </span>
      {info.status.state === "running" ? (
        <span className="inline-flex shrink-0 items-center gap-1 text-success">
          <span className="size-1.5 rounded-full bg-success" /> running
        </span>
      ) : (
        <span className="shrink-0">ended</span>
      )}
    </span>
  );
}

function CommandsToolbar() {
  const { runs, runningCount, cancel, clear } = useCommands();
  const latestRunning = [...runs].reverse().find((r) => r.status === "running");
  return (
    <>
      {runningCount > 0 && <span className="rounded-sm bg-primary/15 px-1.5 text-2xs text-primary">{runningCount} running</span>}
      {latestRunning && (
        <button
          type="button"
          onClick={() => void cancel(latestRunning.id)}
          title="Stop"
          className="inline-flex items-center gap-1 rounded-sm px-1.5 py-0.5 text-2xs text-muted-foreground hover:bg-white/[0.06] hover:text-foreground"
        >
          <Square className="size-2.5 fill-current" /> Stop
        </button>
      )}
      <Button size="icon" variant="ghost" aria-label="Clear commands" title="Clear" onClick={clear}>
        <Eraser />
      </Button>
    </>
  );
}

/** The M2 command log: single commands without a shell, and agent requests for approval. */
function CommandsView({
  workspaceId,
  workspaceName,
  onNewTerminal,
}: {
  workspaceId: WorkspaceId;
  workspaceName: string;
  onNewTerminal: () => void;
}) {
  const { runs, outputs } = useCommands();
  const scrollRef = useRef<HTMLDivElement>(null);
  const stick = useRef(true);

  // Follow new output while the user is at the bottom, like a terminal.
  // biome-ignore lint/correctness/useExhaustiveDependencies: re-run whenever content changes
  useLayoutEffect(() => {
    const el = scrollRef.current;
    if (el && stick.current) el.scrollTop = el.scrollHeight;
  }, [runs, outputs]);

  return (
    <>
      <div
        ref={scrollRef}
        onScroll={(e) => {
          const el = e.currentTarget;
          stick.current = el.scrollHeight - el.scrollTop - el.clientHeight < 24;
        }}
        className="selectable min-h-0 flex-1 overflow-auto py-2 font-mono text-xs leading-[1.55]"
        aria-label="Command output"
        role="log"
      >
        {runs.length === 0 && (
          <p className="px-4 pb-1 font-sans text-subtle-foreground">
            Single commands run here directly in {workspaceName}, without a shell, and agent requests wait here for your
            approval. For an interactive shell,{" "}
            <button type="button" onClick={onNewTerminal} className="text-primary hover:underline">
              open a terminal
            </button>
            .
          </p>
        )}
        {runs.map((run) => (
          <Entry key={run.id} run={run} output={outputs[run.id]} workspaceName={workspaceName} />
        ))}
      </div>
      <CommandInput workspaceId={workspaceId} workspaceName={workspaceName} />
    </>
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

/** Focuses the prompt when the panel opens on the Commands tab. */
export function useFocusOnOpen(ref: React.RefObject<HTMLInputElement | null>) {
  const { panelOpen, panelTab } = useCommands();
  useEffect(() => {
    if (panelOpen && panelTab === "commands") ref.current?.focus({ preventScroll: true });
  }, [ref, panelOpen, panelTab]);
}
