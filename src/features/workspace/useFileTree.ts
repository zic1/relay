import { useCallback, useEffect, useRef, useState } from "react";
import { ipc } from "@/core/ipc/client";
import { errorMessage } from "@/core/ipc/errors";
import type { FileEntry, WorkspaceId, WorkspacePath } from "@/core/workspace/types";
import { isWithin, parentOf, ROOT } from "./paths";

export type DirState =
  | { status: "loading" }
  | { status: "ready"; entries: FileEntry[] }
  | { status: "error"; message: string };

/**
 * Lazily loaded directory tree for one workspace. Directories are fetched when first
 * expanded and re-fetched when the Rust watcher reports changes inside them.
 */
export function useFileTree(workspaceId: WorkspaceId) {
  const [dirs, setDirs] = useState<Map<string, DirState>>(new Map());
  const [expanded, setExpanded] = useState<Set<string>>(new Set([ROOT]));
  const dirsRef = useRef(dirs);
  dirsRef.current = dirs;

  const loadDir = useCallback(
    async (path: WorkspacePath, { quiet = false } = {}) => {
      if (!quiet) setDirs((prev) => new Map(prev).set(path, { status: "loading" }));
      try {
        const entries = await ipc.files.listDir(workspaceId, path);
        setDirs((prev) => new Map(prev).set(path, { status: "ready", entries }));
      } catch (err) {
        setDirs((prev) => {
          const next = new Map(prev);
          // A directory that vanished is simply dropped from the cache.
          if (quiet) next.delete(path);
          else next.set(path, { status: "error", message: errorMessage(err) });
          return next;
        });
      }
    },
    [workspaceId],
  );

  useEffect(() => {
    void loadDir(ROOT);
  }, [loadDir]);

  // Re-read the loaded parent directory of every changed path.
  useEffect(() => {
    let unlisten: (() => void) | undefined;
    let disposed = false;
    void ipc
      .onFsChanged((event) => {
        if (event.workspaceId !== workspaceId) return;
        const stale = new Set<WorkspacePath>();
        for (const p of event.paths) {
          const parent = parentOf(p);
          if (dirsRef.current.has(parent)) stale.add(parent);
          if (dirsRef.current.has(p)) stale.add(p);
        }
        for (const dir of stale) void loadDir(dir, { quiet: true });
      })
      .then((fn) => (disposed ? fn() : (unlisten = fn)));
    return () => {
      disposed = true;
      unlisten?.();
    };
  }, [workspaceId, loadDir]);

  const toggle = useCallback(
    (path: WorkspacePath) => {
      setExpanded((prev) => {
        const next = new Set(prev);
        if (next.has(path)) {
          next.delete(path);
        } else {
          next.add(path);
          if (!dirsRef.current.has(path)) void loadDir(path);
        }
        return next;
      });
    },
    [loadDir],
  );

  const expand = useCallback(
    (path: WorkspacePath) => {
      setExpanded((prev) => (prev.has(path) ? prev : new Set(prev).add(path)));
      if (!dirsRef.current.has(path)) void loadDir(path);
    },
    [loadDir],
  );

  /** Re-fetch everything currently loaded. */
  const refreshAll = useCallback(() => {
    for (const path of dirsRef.current.keys()) void loadDir(path as WorkspacePath, { quiet: true });
  }, [loadDir]);

  /** Drops cached state under a path that was renamed or deleted. */
  const forgetSubtree = useCallback((path: WorkspacePath) => {
    setDirs((prev) => new Map([...prev].filter(([p]) => !isWithin(p, path) || p === "")));
    setExpanded((prev) => new Set([...prev].filter((p) => !isWithin(p, path) || p === "")));
  }, []);

  return { dirs, expanded, toggle, expand, loadDir, refreshAll, forgetSubtree };
}
