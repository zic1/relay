import { createContext, useCallback, useContext, useEffect, useMemo, useState } from "react";
import { ipc } from "@/core/ipc/client";
import { errorMessage } from "@/core/ipc/errors";
import type { CommandId, CommandOutputEvent, CommandRun, ExecPolicy, OutputChunk } from "@/core/exec/types";
import type { TerminalId } from "@/core/terminal/types";
import { isLive } from "@/core/exec/types";
import { useWorkspace } from "@/features/workspace/WorkspaceProvider";

/**
 * Frontend state for the Commands terminal. It is a *view* of the Rust command service: commands
 * you type run immediately; agent commands wait for approval in Rust. The scrollback lives only
 * in this session, like a terminal; nothing here is a stored history.
 */
interface CommandsContextValue {
  available: boolean;
  /** This session's commands for the current workspace, oldest first (terminal order). */
  runs: CommandRun[];
  /** Agent requests waiting for approval in the current workspace. */
  pendingCount: number;
  runningCount: number;
  outputs: Record<string, OutputChunk[] | undefined>;
  panelOpen: boolean;
  setPanelOpen: (open: boolean | ((prev: boolean) => boolean)) => void;
  /** The panel's visible tab: the Commands log or one interactive terminal. */
  panelTab: PanelTab;
  setPanelTab: (tab: PanelTab) => void;
  submit: (command: string, cwd: string) => Promise<CommandRun>;
  approve: (id: CommandId) => Promise<void>;
  reject: (id: CommandId) => Promise<void>;
  cancel: (id: CommandId) => Promise<void>;
  /** Clears the scrollback (commands still running or awaiting approval stay). */
  clear: () => void;
  busyId: CommandId | null;
  actionError: { id: CommandId; message: string } | null;
  dismissActionError: () => void;
  policy: ExecPolicy | null;
  setPolicy: (policy: ExecPolicy) => Promise<void>;
}

export type PanelTab = "commands" | TerminalId;

const CommandsContext = createContext<CommandsContextValue | null>(null);

/** Per-run cap for output kept in memory. */
const MAX_OUTPUT_CHARS = 600_000;
/** Scrollback cap: the oldest finished commands drop off. */
const MAX_RUNS = 200;

function appendOutput(prev: OutputChunk[] | undefined, chunk: OutputChunk): OutputChunk[] {
  const next = prev ? [...prev] : [];
  const last = next.at(-1);
  if (last && last.stream === chunk.stream) next[next.length - 1] = { ...last, text: last.text + chunk.text };
  else next.push(chunk);
  let total = next.reduce((n, c) => n + c.text.length, 0);
  while (total > MAX_OUTPUT_CHARS && next.length > 1) total -= next.shift()?.text.length ?? 0;
  return next;
}

export function CommandsProvider({ children }: { children: React.ReactNode }) {
  const { current } = useWorkspace();
  const available = ipc.isAvailable();
  const workspaceId = current?.id ?? null;

  const [byId, setById] = useState<Record<string, CommandRun>>({});
  const [outputs, setOutputs] = useState<Record<string, OutputChunk[] | undefined>>({});
  const [panelOpen, setPanelOpen] = useState(false);
  const [panelTab, setPanelTab] = useState<PanelTab>("commands");
  const [busyId, setBusyId] = useState<CommandId | null>(null);
  const [actionError, setActionError] = useState<{ id: CommandId; message: string } | null>(null);
  const [policy, setPolicyState] = useState<ExecPolicy | null>(null);

  const upsert = useCallback((runs: CommandRun[]) => {
    if (runs.length === 0) return;
    setById((prev) => {
      const next = { ...prev };
      for (const r of runs) next[r.id] = r;
      const all = Object.values(next);
      if (all.length > MAX_RUNS) {
        const drop = all
          .filter((r) => !isLive(r.status))
          .sort((a, b) => a.requestedAt.localeCompare(b.requestedAt))
          .slice(0, all.length - MAX_RUNS);
        for (const r of drop) delete next[r.id];
      }
      return next;
    });
  }, []);

  // Live events from Rust. Output is batched per animation frame to keep rendering cheap.
  useEffect(() => {
    if (!available) return;
    let disposed = false;
    const unlisten: (() => void)[] = [];
    let queue: CommandOutputEvent[] = [];
    let frame = 0;
    const flush = () => {
      frame = 0;
      const batch = queue;
      queue = [];
      setOutputs((prev) => {
        const next = { ...prev };
        for (const e of batch) next[e.id] = appendOutput(next[e.id], { stream: e.stream, text: e.text });
        return next;
      });
    };
    void ipc.onCommandUpdated((run) => upsert([run])).then((u) => (disposed ? u() : unlisten.push(u)));
    void ipc
      .onCommandOutput((e) => {
        queue.push(e);
        if (!frame) frame = requestAnimationFrame(flush);
      })
      .then((u) => (disposed ? u() : unlisten.push(u)));
    // Commands still running or awaiting approval from before a reload, with their output so far.
    void ipc.commands.live().then(
      (runs) => {
        upsert(runs);
        for (const r of runs) {
          ipc.commands.get(r.id).then(
            (d) => setOutputs((prev) => (prev[r.id] ? prev : { ...prev, [r.id]: d.output })),
            () => undefined,
          );
        }
      },
      () => undefined,
    );
    void ipc.commands.getPolicy().then(setPolicyState, () => undefined);
    return () => {
      disposed = true;
      if (frame) cancelAnimationFrame(frame);
      for (const u of unlisten) u();
    };
  }, [available, upsert]);

  const runs = useMemo(
    () =>
      Object.values(byId)
        .filter((r) => r.workspaceId === workspaceId)
        .sort((a, b) => a.requestedAt.localeCompare(b.requestedAt)),
    [byId, workspaceId],
  );

  const act = useCallback(
    async (id: CommandId, action: (id: CommandId) => Promise<CommandRun>) => {
      setBusyId(id);
      setActionError(null);
      try {
        upsert([await action(id)]);
      } catch (err) {
        setActionError({ id, message: errorMessage(err) });
        ipc.commands.get(id).then((d) => upsert([d.run]), () => undefined);
      } finally {
        setBusyId(null);
      }
    },
    [upsert],
  );

  const submit = useCallback(
    async (command: string, cwd: string) => {
      if (!workspaceId) throw new Error("No workspace is open.");
      const run = await ipc.commands.request(workspaceId, command, cwd);
      upsert([run]);
      setPanelOpen(true);
      return run;
    },
    [workspaceId, upsert],
  );

  const clear = useCallback(() => {
    setById((prev) => Object.fromEntries(Object.entries(prev).filter(([, r]) => isLive(r.status))));
    setOutputs((prev) => Object.fromEntries(Object.entries(prev).filter(([id]) => byId[id] && isLive(byId[id].status))));
  }, [byId]);

  const setPolicy = useCallback(async (next: ExecPolicy) => {
    setPolicyState(await ipc.commands.setPolicy(next));
  }, []);

  const pendingCount = runs.filter((r) => r.status === "awaiting-approval").length;
  const runningCount = runs.filter((r) => r.status === "running").length;

  // An agent asking for approval opens the panel so the request is seen.
  useEffect(() => {
    if (pendingCount > 0) {
      setPanelOpen(true);
      setPanelTab("commands");
    }
  }, [pendingCount]);

  // Ctrl+` toggles the panel (like most editors).
  useEffect(() => {
    const onKeyDown = (e: KeyboardEvent) => {
      if ((e.ctrlKey || e.metaKey) && !e.altKey && !e.shiftKey && e.code === "Backquote") {
        e.preventDefault();
        setPanelOpen((open) => !open);
      }
    };
    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, []);

  const value = useMemo<CommandsContextValue>(
    () => ({
      available,
      runs,
      pendingCount,
      runningCount,
      outputs,
      panelOpen,
      setPanelOpen,
      panelTab,
      setPanelTab,
      submit,
      approve: (id) => act(id, ipc.commands.approve),
      reject: (id) => act(id, ipc.commands.reject),
      cancel: (id) => act(id, ipc.commands.cancel),
      clear,
      busyId,
      actionError,
      dismissActionError: () => setActionError(null),
      policy,
      setPolicy,
    }),
    [available, runs, pendingCount, runningCount, outputs, panelOpen, panelTab, submit, act, clear, busyId, actionError, policy, setPolicy],
  );

  return <CommandsContext.Provider value={value}>{children}</CommandsContext.Provider>;
}

export function useCommands(): CommandsContextValue {
  const ctx = useContext(CommandsContext);
  if (!ctx) throw new Error("useCommands must be used inside CommandsProvider");
  return ctx;
}
