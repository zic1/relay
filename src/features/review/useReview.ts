import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { errorMessage } from "@/core/ipc/errors";
import { ipc } from "@/core/ipc/client";
import type { AgentChangeId, AgentChangeSet, FileDiff, HunkId, RepoStatus } from "@/core/review/types";
import type { WorkspaceId, WorkspacePath } from "@/core/workspace/types";

/** What the diff pane shows: a Git file in one section, or one recorded agent edit. */
export type Selection =
  | { source: "staged" | "unstaged"; path: WorkspacePath }
  | { source: "agent"; changeId: AgentChangeId; path: WorkspacePath };

export function selectionKey(s: Selection): string {
  return s.source === "agent" ? `agent:${s.changeId}` : `${s.source}:${s.path}`;
}

export type DiffState =
  | { state: "loading"; key: string }
  | { state: "ready"; key: string; diff: FileDiff }
  | { state: "error"; key: string; message: string };

export type Notice =
  | { kind: "undo"; undoId: string; path: WorkspacePath }
  | { kind: "info"; text: string }
  | { kind: "error"; text: string };

/** Events and focus changes arriving within this window cause one refresh. */
const REFRESH_DEBOUNCE_MS = 200;

/**
 * Review state for one workspace. Everything is computed by Rust; this hook only asks again
 * when something may have changed (files or the repository on disk, window focus, after an
 * action) and keeps the selection pointing at the same file when it moves between sections.
 */
export function useReview(workspaceId: WorkspaceId) {
  const [status, setStatus] = useState<RepoStatus | null>(null);
  const [statusError, setStatusError] = useState<string | null>(null);
  const [changeSets, setChangeSets] = useState<AgentChangeSet[]>([]);
  const [selection, setSelection] = useState<Selection | null>(null);
  const [diff, setDiff] = useState<DiffState | null>(null);
  const [busy, setBusy] = useState(false);
  const [notice, setNotice] = useState<Notice | null>(null);

  const selectionRef = useRef(selection);
  selectionRef.current = selection;
  // Answers to older requests are dropped.
  const statusGen = useRef(0);
  const diffGen = useRef(0);

  const loadDiff = useCallback(
    async (sel: Selection | null, quiet: boolean) => {
      const gen = ++diffGen.current;
      if (!sel) {
        setDiff(null);
        return;
      }
      const key = selectionKey(sel);
      if (!quiet) setDiff({ state: "loading", key });
      try {
        const d =
          sel.source === "agent"
            ? await ipc.review.agentDiff(workspaceId, sel.changeId)
            : await ipc.review.diff(workspaceId, sel.path, sel.source === "staged");
        if (gen === diffGen.current) setDiff({ state: "ready", key, diff: d });
      } catch (err) {
        if (gen === diffGen.current) setDiff({ state: "error", key, message: errorMessage(err) });
      }
    },
    [workspaceId],
  );

  const refresh = useCallback(async () => {
    const gen = ++statusGen.current;
    let next: RepoStatus;
    try {
      const [s, sets] = await Promise.all([ipc.review.status(workspaceId), ipc.review.agentChanges(workspaceId)]);
      if (gen !== statusGen.current) return;
      next = s;
      setStatus(s);
      setChangeSets(sets);
      setStatusError(null);
    } catch (err) {
      if (gen === statusGen.current) setStatusError(errorMessage(err));
      return;
    }
    // Follow the selected file to the section it is in now, or drop it.
    const sel = selectionRef.current;
    let kept: Selection | null = sel;
    if (sel && sel.source !== "agent") {
      const staged = next.state === "ready" ? next.staged : [];
      const unstaged = next.state === "ready" ? next.unstaged : [];
      const inSame = (sel.source === "staged" ? staged : unstaged).some((f) => f.path === sel.path);
      const inOther = (sel.source === "staged" ? unstaged : staged).some((f) => f.path === sel.path);
      kept = inSame ? sel : inOther ? { source: sel.source === "staged" ? "unstaged" : "staged", path: sel.path } : null;
    }
    if (kept !== sel) setSelection(kept);
    await loadDiff(kept, kept !== null && sel !== null && selectionKey(kept) === selectionKey(sel));
  }, [workspaceId, loadDiff]);

  const timer = useRef<number | undefined>(undefined);
  const scheduleRefresh = useCallback(() => {
    window.clearTimeout(timer.current);
    timer.current = window.setTimeout(() => void refresh(), REFRESH_DEBOUNCE_MS);
  }, [refresh]);

  useEffect(() => {
    void refresh();
    let disposed = false;
    const unlisten: Array<() => void> = [];
    const keep = (fn: () => void) => (disposed ? fn() : unlisten.push(fn));
    void ipc
      .onFsChanged((e) => {
        if (e.workspaceId === workspaceId) scheduleRefresh();
      })
      .then(keep);
    void ipc.review
      .onGitChanged((id) => {
        if (id === workspaceId) scheduleRefresh();
      })
      .then(keep);
    // Changes made while Relay wasn't looking (another Git client, an editor).
    window.addEventListener("focus", scheduleRefresh);
    return () => {
      disposed = true;
      window.clearTimeout(timer.current);
      window.removeEventListener("focus", scheduleRefresh);
      for (const fn of unlisten) fn();
    };
  }, [workspaceId, refresh, scheduleRefresh]);

  const select = useCallback(
    (sel: Selection) => {
      setSelection(sel);
      void loadDiff(sel, false);
    },
    [loadDiff],
  );

  /** Runs one action, reports its error, and refreshes whatever happened. */
  const run = useCallback(
    async (action: () => Promise<void>) => {
      setBusy(true);
      try {
        await action();
      } catch (err) {
        setNotice({ kind: "error", text: errorMessage(err) });
      } finally {
        setBusy(false);
        await refresh();
      }
    },
    [refresh],
  );

  const actions = useMemo(
    () => ({
      stage: (path: WorkspacePath, hunkId?: HunkId) => run(() => ipc.review.stage(workspaceId, path, hunkId)),
      unstage: (path: WorkspacePath, hunkId?: HunkId) => run(() => ipc.review.unstage(workspaceId, path, hunkId)),
      discard: (path: WorkspacePath, hunkId?: HunkId) =>
        run(async () => {
          const result = await ipc.review.discard(workspaceId, path, hunkId);
          setNotice(
            result.kind === "restored"
              ? { kind: "undo", undoId: result.undoId, path }
              : { kind: "info", text: `Moved ${path} to the trash.` },
          );
        }),
      undo: (undoId: string) =>
        run(async () => {
          const path = await ipc.review.undoDiscard(workspaceId, undoId);
          setNotice({ kind: "info", text: `Put back the discarded changes in ${path}.` });
        }),
      dismissNotice: () => setNotice(null),
    }),
    [run, workspaceId],
  );

  return { status, statusError, changeSets, selection, select, diff, busy, notice, actions, refresh };
}
