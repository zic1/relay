import { FileText, X } from "lucide-react";
import { useCallback, useEffect, useRef, useState } from "react";
import { AreaFrame } from "@/app/AreaFrame";
import { getArea } from "@/app/areas";
import { useNavigation } from "@/app/navigation";
import { ipc } from "@/core/ipc/client";
import { Button } from "@/components/ui/button";
import { CommandPanel } from "@/features/commands/CommandPanel";
import { useCommands } from "@/features/commands/CommandsProvider";
import type { WorkspacePath } from "@/core/workspace/types";
import { Explorer } from "./Explorer";
import { FileEditor } from "./FileEditor";
import { isWithin } from "./paths";
import { WorkspacePicker } from "./WorkspacePicker";
import { useWorkspace } from "./WorkspaceProvider";

export function WorkspaceArea() {
  const area = getArea("workspace");
  const { current, error, dismissError, close } = useWorkspace();

  return (
    <AreaFrame area={area} meta={current ? <span className="font-mono">{current.rootPath}</span> : undefined}>
      <div className="flex h-full flex-col">
        {error && (
          <div role="alert" className="anim-drop flex items-center gap-3 border-b bg-destructive/10 px-4 py-2 text-xs text-destructive">
            <span className="selectable flex-1">{error}</span>
            <button type="button" aria-label="Dismiss" onClick={dismissError}>
              <X className="size-3.5" />
            </button>
          </div>
        )}
        <div className="min-h-0 flex-1">
          {current ? <OpenWorkspace key={current.id} onClose={() => void close()} /> : <WorkspacePicker />}
        </div>
      </div>
    </AreaFrame>
  );
}

function OpenWorkspace({ onClose }: { onClose: () => void }) {
  const { current } = useWorkspace();
  const { panelOpen } = useCommands();
  const [openPath, setOpenPath] = useState<WorkspacePath | null>(null);
  const [dirty, setDirty] = useState(false);
  /** A file the user asked to open while the current one has unsaved changes. */
  const [pending, setPending] = useState<{ path: WorkspacePath | null; then?: () => void } | null>(null);
  const saveRef = useRef<(() => Promise<boolean>) | null>(null);
  const { navigate } = useNavigation();

  // Closing the window with unsaved edits asks first (Rust holds the close until we answer).
  useEffect(() => {
    if (!ipc.isAvailable()) return;
    void ipc.setUnsaved(dirty).catch(() => undefined);
  }, [dirty]);
  useEffect(() => () => void ipc.setUnsaved(false).catch(() => undefined), []);
  useEffect(() => {
    if (!ipc.isAvailable()) return;
    let disposed = false;
    let unlisten: (() => void) | undefined;
    void ipc
      .onCloseRequested(() => {
        navigate("workspace");
        setPending({ path: null, then: () => void ipc.quit() });
      })
      .then((u) => (disposed ? u() : (unlisten = u)));
    return () => {
      disposed = true;
      unlisten?.();
    };
  }, [navigate]);

  const requestOpen = useCallback(
    (path: WorkspacePath | null, then?: () => void) => {
      if (path === openPath && !then) return;
      if (dirty) setPending({ path, then });
      else {
        setOpenPath(path);
        then?.();
      }
    },
    [dirty, openPath],
  );

  const resolvePending = async (choice: "save" | "discard" | "cancel") => {
    if (!pending) return;
    if (choice === "save" && !(await saveRef.current?.())) return;
    if (choice !== "cancel") {
      setDirty(false);
      setOpenPath(pending.path);
      pending.then?.();
    }
    setPending(null);
  };

  const onPathMoved = useCallback(
    (from: WorkspacePath, to: WorkspacePath | null) => {
      if (!openPath || !isWithin(openPath, from)) return;
      if (to) {
        // Renamed (or a parent folder was): follow the file.
        setOpenPath(`${to}${openPath.slice(from.length)}` as WorkspacePath);
      } else if (!dirty) {
        // Deleted with nothing unsaved: close it. With unsaved edits the editor shows
        // a "deleted on disk" notice so the user can still recreate the file.
        setOpenPath(null);
      }
    },
    [openPath, dirty],
  );

  if (!current) return null;

  return (
    <div className="flex h-full flex-col">
      <div className="flex min-h-0 flex-1">
        <Explorer
          workspace={current}
          openPath={openPath}
          onOpenFile={(p) => requestOpen(p)}
          onPathMoved={onPathMoved}
          onClose={() => requestOpen(null, onClose)}
        />
        <div className="flex min-w-0 flex-1 flex-col">
          {pending && (
            <div role="alertdialog" aria-label="Unsaved changes" className="flex items-center gap-3 border-b bg-warning/10 px-4 py-2 text-xs">
              <span className="flex-1">
                <span className="font-mono">{openPath}</span> has unsaved changes.
              </span>
              <Button size="sm" variant="primary" onClick={() => void resolvePending("save")}>
                Save
              </Button>
              <Button size="sm" variant="secondary" onClick={() => void resolvePending("discard")}>
                Discard
              </Button>
              <Button size="sm" variant="ghost" onClick={() => void resolvePending("cancel")}>
                Cancel
              </Button>
            </div>
          )}
          {openPath ? (
            <FileEditor
              key={openPath}
              workspaceId={current.id}
              path={openPath}
              onDirtyChange={setDirty}
              saveRef={saveRef}
            />
          ) : (
            <div className="flex h-full flex-col items-center justify-center gap-2 text-xs text-subtle-foreground">
              <FileText className="size-5" strokeWidth={1.4} />
              Select a file to view or edit it.
            </div>
          )}
        </div>
      </div>
      {/* Stays mounted while hidden so terminals keep their screens and scrollback. */}
      <CommandPanel workspaceId={current.id} workspaceName={current.name} open={panelOpen} />
    </div>
  );
}
