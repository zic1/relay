import { useCallback, useEffect, useState } from "react";
import { ipc } from "@/core/ipc/client";
import { errorMessage } from "@/core/ipc/errors";
import type { TerminalId, TerminalInfo } from "@/core/terminal/types";
import type { WorkspaceId } from "@/core/workspace/types";

/** The interactive terminals of one workspace, kept in step with Rust. */
export function useTerminals(workspaceId: WorkspaceId) {
  const [terminals, setTerminals] = useState<TerminalInfo[]>([]);
  const [error, setError] = useState<string | null>(null);
  const [creating, setCreating] = useState(false);

  useEffect(() => {
    if (!ipc.isAvailable()) return;
    let disposed = false;
    let unlisten: (() => void) | undefined;
    void ipc.terminals
      .onUpdated((info) => {
        if (info.workspaceId !== workspaceId) return;
        setTerminals((list) => {
          const known = list.some((t) => t.id === info.id);
          return known ? list.map((t) => (t.id === info.id ? info : t)) : [...list, info];
        });
      })
      .then((u) => (disposed ? u() : (unlisten = u)));
    // Terminals still running from before a reload of the window.
    ipc.terminals.list(workspaceId).then(
      (list) => !disposed && setTerminals(list),
      () => undefined,
    );
    return () => {
      disposed = true;
      unlisten?.();
    };
  }, [workspaceId]);

  const create = useCallback(
    async (cols = 120, rows = 30): Promise<TerminalInfo | null> => {
      setCreating(true);
      setError(null);
      try {
        const info = await ipc.terminals.create(workspaceId, cols, rows);
        setTerminals((list) => (list.some((t) => t.id === info.id) ? list : [...list, info]));
        return info;
      } catch (err) {
        setError(errorMessage(err));
        return null;
      } finally {
        setCreating(false);
      }
    },
    [workspaceId],
  );

  const close = useCallback(async (id: TerminalId) => {
    setTerminals((list) => list.filter((t) => t.id !== id));
    try {
      await ipc.terminals.close(id);
    } catch {
      // Already gone (it ended and was cleaned up): nothing to do.
    }
  }, []);

  return { terminals, create, close, creating, error, setError };
}
