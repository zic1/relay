import {
  ChevronRight,
  File,
  FilePlus,
  Folder,
  FolderOpen,
  FolderPlus,
  GitBranch,
  Link2,
  Loader2,
  Pencil,
  RefreshCw,
  Trash2,
  X,
} from "lucide-react";
import { useEffect, useRef, useState } from "react";
import { Button } from "@/components/ui/button";
import { Tooltip, TooltipContent, TooltipTrigger } from "@/components/ui/tooltip";
import { ipc } from "@/core/ipc/client";
import { errorMessage } from "@/core/ipc/errors";
import type { FileEntry, Workspace, WorkspacePath } from "@/core/workspace/types";
import { cn } from "@/lib/utils";
import { baseName, joinPath, parentOf, ROOT, validateName } from "./paths";
import { type DirState, useFileTree } from "./useFileTree";

type Draft =
  | { mode: "create"; kind: "file" | "directory"; parent: WorkspacePath }
  | { mode: "rename"; path: WorkspacePath };

interface ExplorerProps {
  workspace: Workspace;
  openPath: WorkspacePath | null;
  onOpenFile: (path: WorkspacePath) => void;
  /** Called after a rename or delete so an open editor can follow or close. */
  onPathMoved: (from: WorkspacePath, to: WorkspacePath | null) => void;
  onClose: () => void;
}

export function Explorer({ workspace, openPath, onOpenFile, onPathMoved, onClose }: ExplorerProps) {
  const tree = useFileTree(workspace.id);
  const [selected, setSelected] = useState<FileEntry | null>(null);
  const [draft, setDraft] = useState<Draft | null>(null);
  const [confirmDelete, setConfirmDelete] = useState<WorkspacePath | null>(null);
  const [error, setError] = useState<string | null>(null);

  const targetDir: WorkspacePath = !selected
    ? ROOT
    : selected.kind === "directory"
      ? selected.path
      : parentOf(selected.path);

  const startCreate = (kind: "file" | "directory") => {
    tree.expand(targetDir);
    setDraft({ mode: "create", kind, parent: targetDir });
  };

  const attempt = async (action: () => Promise<void>) => {
    setError(null);
    try {
      await action();
      return true;
    } catch (err) {
      setError(errorMessage(err));
      return false;
    }
  };

  const submitDraft = async (name: string): Promise<boolean> => {
    if (!draft) return true;
    const problem = validateName(name);
    if (problem) {
      setError(problem);
      return false;
    }
    const clean = name.trim();
    if (draft.mode === "create") {
      const path = joinPath(draft.parent, clean);
      const ok = await attempt(async () => {
        if (draft.kind === "file") await ipc.files.writeFile(workspace.id, path, "", null);
        else await ipc.files.createDir(workspace.id, path);
        await tree.loadDir(draft.parent, { quiet: true });
      });
      if (ok) {
        setDraft(null);
        if (draft.kind === "file") onOpenFile(path);
        else tree.expand(path);
      }
      return ok;
    } else {
      const to = joinPath(parentOf(draft.path), clean);
      if (to === draft.path) {
        setDraft(null);
        return true;
      }
      const ok = await attempt(async () => {
        await ipc.files.rename(workspace.id, draft.path, to);
        tree.forgetSubtree(draft.path);
        await tree.loadDir(parentOf(draft.path), { quiet: true });
      });
      if (ok) {
        onPathMoved(draft.path, to);
        setDraft(null);
        setSelected(null);
      }
      return ok;
    }
  };

  const doDelete = async (path: WorkspacePath) => {
    const ok = await attempt(async () => {
      await ipc.files.delete(workspace.id, path);
      tree.forgetSubtree(path);
      await tree.loadDir(parentOf(path), { quiet: true });
    });
    setConfirmDelete(null);
    if (ok) {
      onPathMoved(path, null);
      setSelected(null);
    }
  };

  const rowProps = {
    tree,
    selected,
    openPath,
    draft,
    confirmDelete,
    onSelect: (entry: FileEntry) => {
      setSelected(entry);
      if (entry.kind === "directory") tree.toggle(entry.path);
      else onOpenFile(entry.path);
    },
    onRename: (entry: FileEntry) => setDraft({ mode: "rename", path: entry.path }),
    onAskDelete: (entry: FileEntry) => setConfirmDelete(entry.path),
    onConfirmDelete: doDelete,
    onCancelDelete: () => setConfirmDelete(null),
    onSubmitDraft: submitDraft,
    onCancelDraft: () => setDraft(null),
  };

  return (
    <aside aria-label="Explorer" className="flex w-64 shrink-0 flex-col border-r bg-panel">
      <div className="flex h-10 shrink-0 items-center gap-1 border-b pr-1.5 pl-3">
        <div className="min-w-0 flex-1" title={workspace.rootPath}>
          <div className="flex items-center gap-1.5 truncate text-[13px] font-medium">
            {workspace.name}
            {workspace.isGitRepo && <GitBranch className="size-3 text-subtle-foreground" aria-label="Git repository" />}
          </div>
        </div>
        <ToolbarButton label="New file" onClick={() => startCreate("file")}>
          <FilePlus />
        </ToolbarButton>
        <ToolbarButton label="New folder" onClick={() => startCreate("directory")}>
          <FolderPlus />
        </ToolbarButton>
        <ToolbarButton label="Refresh" onClick={tree.refreshAll}>
          <RefreshCw />
        </ToolbarButton>
        <ToolbarButton label="Close workspace" onClick={onClose}>
          <X />
        </ToolbarButton>
      </div>

      <div
        role="tree"
        aria-label="Files"
        className="min-h-0 flex-1 overflow-auto py-1"
        onClick={(e) => e.target === e.currentTarget && setSelected(null)}
      >
        <DirChildren path={ROOT} depth={0} {...rowProps} />
      </div>

      {error && (
        <div role="alert" className="anim-rise flex items-start gap-2 border-t bg-destructive/10 px-3 py-2 text-xs text-destructive">
          <span className="selectable min-w-0 flex-1 break-words">{error}</span>
          <button type="button" aria-label="Dismiss" onClick={() => setError(null)} className="shrink-0 opacity-70 hover:opacity-100">
            <X className="size-3.5" />
          </button>
        </div>
      )}
    </aside>
  );
}

function ToolbarButton({ label, onClick, children }: { label: string; onClick: () => void; children: React.ReactNode }) {
  return (
    <Tooltip>
      <TooltipTrigger asChild>
        <Button variant="ghost" size="icon" aria-label={label} onClick={onClick}>
          {children}
        </Button>
      </TooltipTrigger>
      <TooltipContent side="bottom">{label}</TooltipContent>
    </Tooltip>
  );
}

interface RowSharedProps {
  tree: ReturnType<typeof useFileTree>;
  selected: FileEntry | null;
  openPath: WorkspacePath | null;
  draft: Draft | null;
  confirmDelete: WorkspacePath | null;
  onSelect: (entry: FileEntry) => void;
  onRename: (entry: FileEntry) => void;
  onAskDelete: (entry: FileEntry) => void;
  onConfirmDelete: (path: WorkspacePath) => void;
  onCancelDelete: () => void;
  onSubmitDraft: (name: string) => Promise<boolean>;
  onCancelDraft: () => void;
}

const indent = (depth: number) => ({ paddingLeft: 8 + depth * 12 });

function DirChildren({ path, depth, ...shared }: RowSharedProps & { path: WorkspacePath; depth: number }) {
  const state: DirState | undefined = shared.tree.dirs.get(path);
  const creating = shared.draft?.mode === "create" && shared.draft.parent === path ? shared.draft : null;

  return (
    <div role="group" className="anim-drop">
      {creating && (
        <NameInput
          depth={depth}
          icon={creating.kind === "file" ? File : Folder}
          initial=""
          onSubmit={shared.onSubmitDraft}
          onCancel={shared.onCancelDraft}
        />
      )}
      {(!state || state.status === "loading") && (
        <div className="anim-fade-late flex h-6 items-center gap-1.5 text-xs text-subtle-foreground" style={indent(depth + 1)}>
          <Loader2 className="size-3 animate-spin" /> Loading…
        </div>
      )}
      {state?.status === "error" && (
        <div className="selectable py-1 pr-2 text-xs text-destructive" style={indent(depth + 1)}>
          {state.message}
        </div>
      )}
      {state?.status === "ready" && state.entries.length === 0 && !creating && (
        <div className="h-6 text-xs leading-6 text-subtle-foreground" style={indent(depth + 1)}>
          Empty
        </div>
      )}
      {state?.status === "ready" &&
        state.entries.map((entry) => <Row key={entry.path} entry={entry} depth={depth} {...shared} />)}
    </div>
  );
}

function Row({ entry, depth, ...shared }: RowSharedProps & { entry: FileEntry; depth: number }) {
  const isDir = entry.kind === "directory";
  const isOpen = shared.tree.expanded.has(entry.path);
  const renaming = shared.draft?.mode === "rename" && shared.draft.path === entry.path;
  const confirming = shared.confirmDelete === entry.path;
  const Icon = isDir ? (isOpen ? FolderOpen : Folder) : entry.kind === "symlink" ? Link2 : File;

  if (renaming) {
    return (
      <NameInput
        depth={depth}
        icon={Icon}
        initial={entry.name}
        onSubmit={shared.onSubmitDraft}
        onCancel={shared.onCancelDraft}
      />
    );
  }

  if (confirming) {
    return (
      <div className="anim-fade flex h-7 items-center gap-1.5 bg-destructive/10 pr-1.5 text-xs" style={indent(depth)} title={`Move ${entry.path} to the Recycle Bin`}>
        <span className="min-w-0 flex-1 truncate">
          Move to Recycle Bin?
        </span>
        <Button size="sm" variant="danger" onClick={() => shared.onConfirmDelete(entry.path)} autoFocus>
          Move
        </Button>
        <Button size="sm" variant="ghost" onClick={shared.onCancelDelete}>
          Cancel
        </Button>
      </div>
    );
  }

  return (
    <>
      <div
        role="treeitem"
        aria-expanded={isDir ? isOpen : undefined}
        aria-selected={shared.selected?.path === entry.path}
        tabIndex={0}
        onClick={() => shared.onSelect(entry)}
        onKeyDown={(e) => {
          if (e.key === "Enter") shared.onSelect(entry);
          else if (e.key === "F2") shared.onRename(entry);
          else if (e.key === "Delete") shared.onAskDelete(entry);
        }}
        className={cn(
          "group flex h-6 cursor-default items-center gap-1.5 pr-1 text-[13px] outline-none transition-colors duration-100",
          "hover:bg-white/[0.04] focus-visible:bg-white/[0.05] focus-visible:ring-1 focus-visible:ring-ring focus-visible:ring-inset",
          shared.selected?.path === entry.path && "bg-white/[0.06]",
          shared.openPath === entry.path && "text-primary",
          entry.ignored && "opacity-50",
        )}
        style={indent(depth)}
        title={entry.path}
      >
        <ChevronRight
          className={cn(
            "size-3 shrink-0 text-subtle-foreground transition-[rotate] duration-150 ease-out",
            !isDir && "invisible",
            isOpen && "rotate-90",
          )}
        />
        <Icon key={isDir ? String(isOpen) : undefined} className={cn("size-3.5 shrink-0 text-subtle-foreground", isDir && "anim-pop")} strokeWidth={1.6} />
        <span className="min-w-0 flex-1 truncate">{entry.name}</span>
        <span className="hidden shrink-0 items-center group-focus-within:flex group-hover:flex">
          <RowAction label="Rename" onClick={() => shared.onRename(entry)}>
            <Pencil />
          </RowAction>
          <RowAction label="Move to Recycle Bin" onClick={() => shared.onAskDelete(entry)}>
            <Trash2 />
          </RowAction>
        </span>
      </div>
      {isDir && isOpen && <DirChildren path={entry.path} depth={depth + 1} {...shared} />}
    </>
  );
}

function RowAction({ label, onClick, children }: { label: string; onClick: () => void; children: React.ReactNode }) {
  return (
    <button
      type="button"
      aria-label={label}
      title={label}
      onClick={(e) => {
        e.stopPropagation();
        onClick();
      }}
      className="flex size-5 items-center justify-center rounded-sm text-subtle-foreground hover:bg-white/[0.08] hover:text-foreground [&_svg]:size-3"
    >
      {children}
    </button>
  );
}

function NameInput({
  depth,
  icon: Icon,
  initial,
  onSubmit,
  onCancel,
}: {
  depth: number;
  icon: React.ComponentType<{ className?: string }>;
  initial: string;
  onSubmit: (name: string) => Promise<boolean>;
  onCancel: () => void;
}) {
  const ref = useRef<HTMLInputElement>(null);
  // Enter followed by the blur that unmounting can cause must not submit twice.
  const done = useRef(false);
  const submit = async (value: string) => {
    if (done.current) return;
    done.current = true;
    // On failure the input stays open, so allow another attempt.
    if (!(await onSubmit(value))) done.current = false;
  };
  const cancel = () => {
    if (done.current) return;
    done.current = true;
    onCancel();
  };
  useEffect(() => {
    const el = ref.current;
    if (!el) return;
    el.focus();
    // Select the name without its extension, like most file managers.
    const dot = initial.lastIndexOf(".");
    el.setSelectionRange(0, dot > 0 ? dot : initial.length);
  }, [initial]);

  return (
    <div className="anim-drop flex h-6 items-center gap-1.5 pr-1.5" style={indent(depth)}>
      <span className="size-3 shrink-0" />
      <Icon className="size-3.5 shrink-0 text-subtle-foreground" />
      <input
        ref={ref}
        defaultValue={initial}
        aria-label={initial ? `Rename ${baseName(initial)}` : "Name"}
        spellCheck={false}
        onKeyDown={(e) => {
          if (e.key === "Enter") void submit(e.currentTarget.value);
          if (e.key === "Escape") cancel();
        }}
        onBlur={(e) => {
          // Switching to another window also blurs the input: keep it open for when the user comes back.
          if (!document.hasFocus()) return;
          // Clicking elsewhere in Relay commits a changed name (like most file managers), otherwise cancels.
          const value = e.currentTarget.value.trim();
          if (value && value !== initial) void submit(value);
          else cancel();
        }}
        className="h-5 min-w-0 flex-1 rounded-sm border border-primary/60 bg-canvas px-1 text-[13px] outline-none"
      />
    </div>
  );
}
