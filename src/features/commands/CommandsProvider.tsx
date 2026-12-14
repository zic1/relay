import { createContext, useCallback, useContext, useEffect, useMemo, useRef, useState } from "react";
import { ipc } from "@/core/ipc/client";
import { errorMessage } from "@/core/ipc/errors";
import type {
  CommandId,
  CommandOutputEvent,
  CommandRun,
  ExecPolicy,
  OutputChunk,
} from "@/core/exec/types";
import { isLive } from "@/core/exec/types";
import type { WorkspaceId } from "@/core/workspace/types";
import { useWorkspace } from "@/features/workspace/WorkspaceProvider";

/**
 * Frontend state for command execution. This is a *view* of the Rust command service:
 * every action is a request to Rust, and runs only change when Rust says so (events).
 */
interface CommandsContextValue {
  available: boolean;
  /** Runs for the current workspace, newest first. */
  runs: CommandRun[];
  pendingCount: number;
  runningCount: number;
  outputs: Record<string, OutputChunk[] | undefined>;
  selectedId: CommandId | null;
  select: (id: CommandId | null) => void;
  panelOpen: boolean;
  setPanelOpen: (open: boolean | ((prev: boolean) => boolean)) => void;
  hasMoreHistory: boolean;
  loadOlder: () => Promise<void>;
  historyError: string | null;
  submit: (command: string, cwd: string) => Promise<CommandRun>;
  approve: (id: CommandId) => Promise<void>;
  reject: (id: CommandId) => Promise<void>;
  cancel: (id: CommandId) => Promise<void>;
  /** Id of the run an action is in flight for, to disable its buttons. */
  busyId: CommandId | null;
  actionError: { id: CommandId; message: string } | null;
  dismissActionError: () => void;
  policy: ExecPolicy | null;
  setPolicy: (policy: ExecPolicy) => Promise<void>;
}

const CommandsContext = createContext<CommandsContextValue | null>(null);

const HISTORY_PAGE = 100;
/** Per-run cap for output kept in memory (the backend stores at most 512 KB). */
const MAX_OUTPUT_CHARS = 600_000;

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
  const [selectedId, setSelectedId] = useState<CommandId | null>(null);
  const [panelOpen, setPanelOpen] = useState(false);
  const [hasMoreHistory, setHasMoreHistory] = useState(false);
  const [historyError, setHistoryError] = useState<string | null>(null);
  const [busyId, setBusyId] = useState<CommandId | null>(null);
  const [actionError, setActionError] = useState<{ id: CommandId; message: string } | null>(null);
  const [policy, setPolicyState] = useState<ExecPolicy | null>(null);

  const upsert = useCallback((runs: CommandRun[]) => {
    if (runs.length === 0) return;
    setById((prev) => {
      const next = { ...prev };
      for (const r of runs) next[r.id] = r;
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
    // Anything pending or running from before a reload.
    void ipc.commands.live().then(upsert, () => undefined);
    void ipc.commands.getPolicy().then(setPolicyState, () => undefined);
    return () => {
      disposed = true;
      if (frame) cancelAnimationFrame(frame);
      for (const u of unlisten) u();
    };
  }, [available, upsert]);

  // History for the open workspace.
  useEffect(() => {
    if (!available || !workspaceId) return;
    let cancelled = false;
    setHistoryError(null);
    setSelectedId(null);
    ipc.commands.history(workspaceId, null, HISTORY_PAGE).then(
      (runs) => {
        if (cancelled) return;
        upsert(runs);
        setHasMoreHistory(runs.length === HISTORY_PAGE);
      },
      (err) => !cancelled && setHistoryError(errorMessage(err)),
    );
    return () => {
      cancelled = true;
    };
  }, [available, workspaceId, upsert]);

  const runs = useMemo(
    () =>
      Object.values(byId)
        .filter((r) => r.workspaceId === workspaceId)
        .sort((a, b) => b.requestedAt.localeCompare(a.requestedAt)),
    [byId, workspaceId],
  );

  const loadOlder = useCallback(async () => {
    if (!workspaceId) return;
    const oldest = runs.at(-1)?.requestedAt ?? null;
    try {
      const older = await ipc.commands.history(workspaceId, oldest, HISTORY_PAGE);
      upsert(older);
      setHasMoreHistory(older.length === HISTORY_PAGE);
    } catch (err) {
      setHistoryError(errorMessage(err));
    }
  }, [workspaceId, runs, upsert]);

  // Fetch stored output when a finished run is selected and we don't have it yet.
  const loadedRef = useRef(new Set<string>());
  const select = useCallback(
    (id: CommandId | null) => {
      setSelectedId(id);
      if (!id || loadedRef.current.has(id)) return;
      loadedRef.current.add(id);
      ipc.commands.get(id).then(
        (detail) => {
          upsert([detail.run]);
          // For a running command, output streamed since the fetch started wins over the snapshot.
          setOutputs((prev) =>
            isLive(detail.run.status) && prev[id] ? prev : { ...prev, [id]: detail.output },
          );
        },
        () => loadedRef.current.delete(id),
      );
    },
    [upsert],
  );

  // When a selected run finishes, replace streamed output with the stored copy once.
  const selectedRun = selectedId ? byId[selectedId] : undefined;
  useEffect(() => {
    if (selectedRun && !isLive(selectedRun.status) && !loadedRef.current.has(selectedRun.id) && outputs[selectedRun.id] === undefined) {
      select(selectedRun.id);
    }
  }, [selectedRun, outputs, select]);

  const act = useCallback(
    async (id: CommandId, action: (id: CommandId) => Promise<CommandRun>) => {
      setBusyId(id);
      setActionError(null);
      try {
        upsert([await action(id)]);
      } catch (err) {
        setActionError({ id, message: errorMessage(err) });
        // Our view may be stale (e.g. already decided elsewhere): resync this run.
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
      const run = await ipc.commands.request(workspaceId as WorkspaceId, command, cwd);
      upsert([run]);
      setSelectedId(run.id);
      setPanelOpen(true);
      return run;
    },
    [workspaceId, upsert],
  );

  const setPolicy = useCallback(async (next: ExecPolicy) => {
    setPolicyState(await ipc.commands.setPolicy(next));
  }, []);

  const pendingCount = runs.filter((r) => r.status === "awaiting-approval").length;
  const runningCount = runs.filter((r) => r.status === "running").length;

  // Ctrl+` toggles the panel (like most editors).
  useEffect(() => {
    const onKeyDown = (e: KeyboardEvent) => {
      if ((e.ctrlKey || e.metaKey) && !e.altKey && !e.shiftKey && e.key === "`") {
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
      selectedId,
      select,
      panelOpen,
      setPanelOpen,
      hasMoreHistory,
      loadOlder,
      historyError,
      submit,
      approve: (id) => act(id, ipc.commands.approve),
      reject: (id) => act(id, ipc.commands.reject),
      cancel: (id) => act(id, ipc.commands.cancel),
      busyId,
      actionError,
      dismissActionError: () => setActionError(null),
      policy,
      setPolicy,
    }),
    [
      available,
      runs,
      pendingCount,
      runningCount,
      outputs,
      selectedId,
      select,
      panelOpen,
      hasMoreHistory,
      loadOlder,
      historyError,
      submit,
      act,
      busyId,
      actionError,
      policy,
      setPolicy,
    ],
  );

  return <CommandsContext.Provider value={value}>{children}</CommandsContext.Provider>;
}

export function useCommands(): CommandsContextValue {
  const ctx = useContext(CommandsContext);
  if (!ctx) throw new Error("useCommands must be used inside CommandsProvider");
  return ctx;
}
