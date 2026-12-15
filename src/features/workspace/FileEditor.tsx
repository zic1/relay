import { AlertTriangle, FileWarning, Loader2 } from "lucide-react";
import { useCallback, useEffect, useRef, useState } from "react";
import { Button } from "@/components/ui/button";
import { ipc } from "@/core/ipc/client";
import { toIpcError } from "@/core/ipc/errors";
import type { FileContent, WorkspaceId, WorkspacePath } from "@/core/workspace/types";
import { cn } from "@/lib/utils";
import { isWithin } from "./paths";

type LoadState =
  | { status: "loading" }
  | { status: "ready"; file: FileContent }
  | { status: "missing" }
  | { status: "error"; message: string };

/** Set when the file on disk no longer matches what the editor last read. */
type DiskState = "in-sync" | "changed" | "deleted";

interface FileEditorProps {
  workspaceId: WorkspaceId;
  path: WorkspacePath;
  onDirtyChange: (dirty: boolean) => void;
  /** Exposes `save` so the parent can "save and continue". */
  saveRef: React.RefObject<(() => Promise<boolean>) | null>;
}

/**
 * Plain-text editor with conflict-safe saving. Every save sends the hash that was read;
 * Rust refuses the write if the file changed on disk in the meantime.
 * (A code editor with highlighting replaces the textarea in M6.)
 */
export function FileEditor({ workspaceId, path, onDirtyChange, saveRef }: FileEditorProps) {
  const [load, setLoad] = useState<LoadState>({ status: "loading" });
  const [draft, setDraft] = useState("");
  const [disk, setDisk] = useState<DiskState>("in-sync");
  const [saving, setSaving] = useState(false);
  const [saveError, setSaveError] = useState<string | null>(null);

  const file = load.status === "ready" ? load.file : null;
  const dirty = file?.text != null && draft !== file.text;
  const stateRef = useRef({ file, dirty, saving });
  stateRef.current = { file, dirty, saving };

  useEffect(() => onDirtyChange(dirty), [dirty, onDirtyChange]);

  const read = useCallback(async () => {
    try {
      const content = await ipc.files.readFile(workspaceId, path);
      setLoad({ status: "ready", file: content });
      setDraft(content.text ?? "");
      setDisk("in-sync");
      setSaveError(null);
    } catch (err) {
      const e = toIpcError(err);
      setLoad(e.kind === "not-found" ? { status: "missing" } : { status: "error", message: e.message });
    }
  }, [workspaceId, path]);

  useEffect(() => {
    setLoad({ status: "loading" });
    void read();
  }, [read]);

  // Follow changes made outside the editor (other apps, git, agents).
  useEffect(() => {
    let unlisten: (() => void) | undefined;
    let disposed = false;
    void ipc
      .onFsChanged(async (event) => {
        // A change to the file itself or to any folder above it (e.g. the folder was deleted).
        if (event.workspaceId !== workspaceId || !event.paths.some((p) => isWithin(path, p))) return;
        const { file: current, dirty: isDirty, saving: isSaving } = stateRef.current;
        if (isSaving) return; // our own write; the save result updates state
        if (!isDirty) {
          void read();
          return;
        }
        try {
          const latest = await ipc.files.readFile(workspaceId, path);
          if (latest.sha256 !== current?.sha256) setDisk("changed");
        } catch (err) {
          if (toIpcError(err).kind === "not-found") setDisk("deleted");
        }
      })
      .then((fn) => (disposed ? fn() : (unlisten = fn)));
    return () => {
      disposed = true;
      unlisten?.();
    };
  }, [workspaceId, path, read]);

  const save = useCallback(
    async (overwrite = false): Promise<boolean> => {
      const { file: current } = stateRef.current;
      if (!current || current.text == null) return false;
      setSaving(true);
      setSaveError(null);
      try {
        let expected: string | null = current.sha256;
        if (overwrite) {
          // Deliberately replace whatever is on disk now (user chose "Overwrite").
          try {
            expected = (await ipc.files.readFile(workspaceId, path)).sha256;
          } catch (err) {
            if (toIpcError(err).kind !== "not-found") throw err;
            expected = null; // recreate a deleted file
          }
        }
        const written = await ipc.files.writeFile(workspaceId, path, draft, expected);
        setLoad({ status: "ready", file: written });
        setDisk("in-sync");
        return true;
      } catch (err) {
        const e = toIpcError(err);
        if (e.kind === "conflict") setDisk(e.message.includes("deleted") ? "deleted" : "changed");
        else setSaveError(e.message);
        return false;
      } finally {
        setSaving(false);
      }
    },
    [workspaceId, path, draft],
  );

  useEffect(() => {
    saveRef.current = () => save(false);
  }, [save, saveRef]);

  const onKeyDown = (e: React.KeyboardEvent<HTMLTextAreaElement>) => {
    if ((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === "s") {
      e.preventDefault();
      if (dirty && disk === "in-sync") void save();
      return;
    }
    if (e.key === "Tab" && !e.shiftKey) {
      e.preventDefault();
      const el = e.currentTarget;
      const indentUnit = /\n\t/.test(draft) ? "\t" : "  ";
      const { selectionStart: s, selectionEnd: end } = el;
      const next = draft.slice(0, s) + indentUnit + draft.slice(end);
      setDraft(next);
      requestAnimationFrame(() => el.setSelectionRange(s + indentUnit.length, s + indentUnit.length));
    }
  };

  return (
    <div className="anim-rise flex min-h-0 min-w-0 flex-1 flex-col">
      <div className="flex h-10 shrink-0 items-center gap-3 border-b px-4">
        <div className="selectable min-w-0 flex-1 truncate font-mono text-xs text-muted-foreground">
          {path}
          {dirty && <span className="anim-pop ml-2 inline-block text-warning" aria-label="Unsaved changes">●</span>}
        </div>
        {file?.text != null && (
          <Button size="sm" variant={dirty ? "primary" : "secondary"} disabled={!dirty || saving || disk !== "in-sync"} onClick={() => void save()}>
            {saving && <Loader2 className="animate-spin" />}
            Save
          </Button>
        )}
      </div>

      {disk !== "in-sync" && (
        <div role="alert" className="anim-drop flex items-center gap-3 border-b bg-warning/10 px-4 py-2 text-xs">
          <AlertTriangle className="size-3.5 shrink-0 text-warning" />
          <span className="flex-1">
            {disk === "changed"
              ? "This file changed on disk while you were editing it."
              : "This file was deleted on disk while you were editing it."}
          </span>
          <Button size="sm" variant="secondary" onClick={() => void read()} disabled={disk === "deleted"}>
            Discard my changes
          </Button>
          <Button size="sm" variant="secondary" onClick={() => void save(true)}>
            {disk === "deleted" ? "Recreate with my version" : "Overwrite with my version"}
          </Button>
        </div>
      )}
      {saveError && (
        <div role="alert" className="anim-drop selectable border-b bg-destructive/10 px-4 py-2 text-xs text-destructive">
          Could not save: {saveError}
        </div>
      )}

      <div className="min-h-0 flex-1">
        {load.status === "loading" && (
          <div className="anim-fade-late h-full">
            <Centered>Loading…</Centered>
          </div>
        )}
        {load.status === "missing" && <Centered>This file no longer exists.</Centered>}
        {load.status === "error" && <Centered tone="error">{load.message}</Centered>}
        {file && file.text == null && (
          <Centered>
            <FileWarning className="mx-auto mb-2 size-5" strokeWidth={1.4} />
            {file.encoding === "too-large"
              ? `This file is ${(file.sizeBytes / 1024 / 1024).toFixed(1)} MB. Files over 2 MB are not opened in the editor.`
              : "This looks like a binary file, so it can't be shown as text."}
          </Centered>
        )}
        {file?.text != null && (
          <textarea
            aria-label={`Contents of ${path}`}
            value={draft}
            onChange={(e) => setDraft(e.target.value)}
            onKeyDown={onKeyDown}
            spellCheck={false}
            autoCapitalize="off"
            autoCorrect="off"
            wrap="off"
            className={cn(
              "block h-full w-full resize-none bg-background px-4 py-3 font-mono text-[12.5px] leading-[1.6] text-foreground outline-none",
              "[tab-size:4]",
            )}
          />
        )}
      </div>
    </div>
  );
}

function Centered({ children, tone }: { children: React.ReactNode; tone?: "error" }) {
  return (
    <div className={cn("selectable flex h-full items-center justify-center px-8 text-center text-xs text-muted-foreground", tone === "error" && "text-destructive")}>
      <div className="max-w-sm">{children}</div>
    </div>
  );
}

