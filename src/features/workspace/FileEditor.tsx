import { AlertTriangle, FileWarning, Loader2 } from "lucide-react";
import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { Button } from "@/components/ui/button";
import { ipc } from "@/core/ipc/client";
import { toIpcError } from "@/core/ipc/errors";
import type { FileContent, WorkspaceId, WorkspacePath } from "@/core/workspace/types";
import { languageForPath } from "@/lib/highlight";
import { cn } from "@/lib/utils";
import { CodeEditor } from "./CodeEditor";
import { detectLineEnding, toEditorText, toFileText } from "./lineEndings";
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
 * File editor with conflict-safe saving. Every save sends the hash that was read; Rust refuses
 * the write if the file changed on disk in the meantime. Changes made elsewhere (terminal,
 * agents, other apps) arrive through the workspace watcher and are re-checked whenever Relay
 * regains focus, so an unchanged editor never shows stale text and an edited one says so.
 */
export function FileEditor({ workspaceId, path, onDirtyChange, saveRef }: FileEditorProps) {
  const [load, setLoad] = useState<LoadState>({ status: "loading" });
  const [draft, setDraft] = useState("");
  const [disk, setDisk] = useState<DiskState>("in-sync");
  const [saving, setSaving] = useState(false);
  const [saveError, setSaveError] = useState<string | null>(null);
  const [cursor, setCursor] = useState({ line: 1, column: 1 });
  const language = useMemo(() => languageForPath(path), [path]);

  const file = load.status === "ready" ? load.file : null;
  // The editor works in "\n"; the file keeps its own line ending (see lineEndings.ts).
  const original = useMemo(() => (file?.text == null ? null : toEditorText(file.text)), [file]);
  const lineEnding = useMemo(() => detectLineEnding(file?.text ?? ""), [file]);
  const dirty = original != null && draft !== original;
  const stateRef = useRef({ file, dirty, saving });
  stateRef.current = { file, dirty, saving };

  useEffect(() => onDirtyChange(dirty), [dirty, onDirtyChange]);

  /** Compares the editor with the file on disk: reloads a clean editor, flags an edited one. */
  const recheck = useCallback(async () => {
    const { file: current, dirty: isDirty, saving: isSaving } = stateRef.current;
    if (isSaving || !current) return;
    try {
      const latest = await ipc.files.readFile(workspaceId, path);
      if (latest.sha256 === current.sha256) return;
      if (isDirty) setDisk("changed");
      else {
        setLoad({ status: "ready", file: latest });
        setDraft(toEditorText(latest.text ?? ""));
        setDisk("in-sync");
      }
    } catch (err) {
      if (toIpcError(err).kind === "not-found") {
        if (isDirty) setDisk("deleted");
        else setLoad({ status: "missing" });
      }
    }
  }, [workspaceId, path]);

  // The watcher can miss changes (network drives, sleep); look again when Relay regains focus.
  useEffect(() => {
    const onFocus = () => void recheck();
    window.addEventListener("focus", onFocus);
    return () => window.removeEventListener("focus", onFocus);
  }, [recheck]);

  const read = useCallback(async () => {
    try {
      const content = await ipc.files.readFile(workspaceId, path);
      setLoad({ status: "ready", file: content });
      setDraft(toEditorText(content.text ?? ""));
      setDisk("in-sync");
      setSaveError(null);
    } catch (err) {
      const e = toIpcError(err);
      setLoad(e.kind === "not-found" ? { status: "missing" } : { status: "error", message: e.message });
      setDisk("in-sync");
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
        // Our own write is ignored (the save result updates state); anything else is
        // reloaded if the editor is clean, or flagged if it has unsaved edits.
        void recheck();
      })
      .then((fn) => (disposed ? fn() : (unlisten = fn)));
    return () => {
      disposed = true;
      unlisten?.();
    };
  }, [workspaceId, path, recheck]);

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
        const written = await ipc.files.writeFile(workspaceId, path, toFileText(draft, lineEnding), expected);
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
    [workspaceId, path, draft, lineEnding],
  );

  useEffect(() => {
    saveRef.current = () => save(false);
  }, [save, saveRef]);

  const onSaveShortcut = () => {
    if (dirty && disk === "in-sync" && !saving) void save();
  };
  const onCursor = useCallback((line: number, column: number) => setCursor({ line, column }), []);

  return (
    <div className="anim-rise flex min-h-0 min-w-0 flex-1 flex-col">
      <div className="flex h-10 shrink-0 items-center gap-3 border-b px-4">
        <div className="selectable min-w-0 flex-1 truncate font-mono text-xs text-muted-foreground">
          {path}
          {dirty && <span className="anim-pop ml-2 inline-block text-warning" aria-label="Unsaved changes">●</span>}
        </div>
        {file?.text != null && (
          <span className="hidden shrink-0 font-mono text-2xs text-subtle-foreground md:inline" aria-live="off">
            Ln {cursor.line}, Col {cursor.column} · {lineEnding === "\r\n" ? "CRLF" : "LF"} · {language || "text"}
          </span>
        )}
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
          <Button size="sm" variant="secondary" onClick={() => void read()}>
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
          <CodeEditor
            value={draft}
            onChange={setDraft}
            language={language}
            label={`Contents of ${path}`}
            onSave={onSaveShortcut}
            onCursor={onCursor}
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

