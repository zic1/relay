import { createContext, useCallback, useContext, useEffect, useMemo, useState } from "react";
import { ipc } from "@/core/ipc/client";
import { errorMessage } from "@/core/ipc/errors";
import type { Workspace, WorkspaceId } from "@/core/workspace/types";

interface WorkspaceContextValue {
  /** False in a plain browser preview, where there is no Rust backend. */
  backendAvailable: boolean;
  current: Workspace | null;
  recent: Workspace[];
  busy: boolean;
  error: string | null;
  pick: () => Promise<void>;
  open: (id: WorkspaceId) => Promise<void>;
  close: () => Promise<void>;
  forget: (id: WorkspaceId) => Promise<void>;
  dismissError: () => void;
}

const WorkspaceContext = createContext<WorkspaceContextValue | null>(null);
const LAST_WORKSPACE_KEY = "relay.workspace.last";

export function WorkspaceProvider({ children }: { children: React.ReactNode }) {
  const backendAvailable = ipc.isAvailable();
  const [current, setCurrent] = useState<Workspace | null>(null);
  const [recent, setRecent] = useState<Workspace[]>([]);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);

  const refreshRecent = useCallback(async () => {
    setRecent(await ipc.workspaces.listRecent());
  }, []);

  const run = useCallback(async (action: () => Promise<void>) => {
    setBusy(true);
    setError(null);
    try {
      await action();
    } catch (err) {
      setError(errorMessage(err));
    } finally {
      setBusy(false);
    }
  }, []);

  const activate = useCallback(
    async (ws: Workspace) => {
      if (current && current.id !== ws.id) await ipc.workspaces.close(current.id);
      setCurrent(ws);
      localStorage.setItem(LAST_WORKSPACE_KEY, ws.id);
      await refreshRecent();
    },
    [current, refreshRecent],
  );

  const pick = useCallback(
    () =>
      run(async () => {
        const ws = await ipc.workspaces.pick();
        if (ws) await activate(ws);
      }),
    [run, activate],
  );

  const open = useCallback(
    (id: WorkspaceId) => run(async () => activate(await ipc.workspaces.open(id))),
    [run, activate],
  );

  const close = useCallback(
    () =>
      run(async () => {
        if (!current) return;
        await ipc.workspaces.close(current.id);
        setCurrent(null);
        localStorage.removeItem(LAST_WORKSPACE_KEY);
        await refreshRecent();
      }),
    [run, current, refreshRecent],
  );

  const forget = useCallback(
    (id: WorkspaceId) =>
      run(async () => {
        await ipc.workspaces.forget(id);
        if (current?.id === id) setCurrent(null);
        if (localStorage.getItem(LAST_WORKSPACE_KEY) === id) localStorage.removeItem(LAST_WORKSPACE_KEY);
        await refreshRecent();
      }),
    [run, current, refreshRecent],
  );

  // On launch: load recents and reopen the last workspace if it is still approved and present.
  useEffect(() => {
    if (!backendAvailable) return;
    let cancelled = false;
    void (async () => {
      try {
        const list = await ipc.workspaces.listRecent();
        if (cancelled) return;
        setRecent(list);
        const lastId = localStorage.getItem(LAST_WORKSPACE_KEY);
        const last = list.find((w) => w.id === lastId && w.available);
        if (last) {
          const ws = await ipc.workspaces.open(last.id);
          if (!cancelled) setCurrent(ws);
        }
      } catch (err) {
        if (!cancelled) setError(errorMessage(err));
      }
    })();
    return () => {
      cancelled = true;
    };
  }, [backendAvailable]);

  const value = useMemo(
    () => ({
      backendAvailable,
      current,
      recent,
      busy,
      error,
      pick,
      open,
      close,
      forget,
      dismissError: () => setError(null),
    }),
    [backendAvailable, current, recent, busy, error, pick, open, close, forget],
  );
  return <WorkspaceContext.Provider value={value}>{children}</WorkspaceContext.Provider>;
}

export function useWorkspace(): WorkspaceContextValue {
  const ctx = useContext(WorkspaceContext);
  if (!ctx) throw new Error("useWorkspace must be used inside WorkspaceProvider");
  return ctx;
}
