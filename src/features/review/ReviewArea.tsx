import { AlertTriangle, Bot, Columns2, GitBranch, Loader2, RefreshCw, Rows2, Undo2, X } from "lucide-react";
import { useEffect, useState } from "react";
import { AreaFrame } from "@/app/AreaFrame";
import { getArea } from "@/app/areas";
import { useNavigation } from "@/app/navigation";
import { Button } from "@/components/ui/button";
import type { AgentChangeSet, ChangedFile, ChangeKind, Hunk, HunkId, RepoStatus } from "@/core/review/types";
import type { Workspace, WorkspacePath } from "@/core/workspace/types";
import { EmptyHint } from "@/features/conversations/MessageList";
import { useWorkspace } from "@/features/workspace/WorkspaceProvider";
import { cn } from "@/lib/utils";
import { type DiffMode, DiffNote, DiffView } from "./DiffView";
import { type Selection, selectionKey, useReview } from "./useReview";

const MODE_KEY = "relay.review.diffMode";

function useDiffMode(): [DiffMode, (m: DiffMode) => void] {
  const [mode, setMode] = useState<DiffMode>(() => (localStorage.getItem(MODE_KEY) === "split" ? "split" : "unified"));
  return [
    mode,
    (m) => {
      localStorage.setItem(MODE_KEY, m);
      setMode(m);
    },
  ];
}

const KIND_LABEL: Record<ChangeKind, { letter: string; tone: string; title: string }> = {
  added: { letter: "A", tone: "text-success", title: "Added" },
  modified: { letter: "M", tone: "text-warning", title: "Modified" },
  deleted: { letter: "D", tone: "text-destructive", title: "Deleted" },
  renamed: { letter: "R", tone: "text-info", title: "Renamed" },
  typechange: { letter: "T", tone: "text-info", title: "Type changed" },
  untracked: { letter: "U", tone: "text-success", title: "Untracked (new)" },
  conflicted: { letter: "!", tone: "text-destructive", title: "Conflicted" },
};

function splitPath(path: string): [string, string] {
  const i = path.lastIndexOf("/");
  return i === -1 ? [path, ""] : [path.slice(i + 1), path.slice(0, i)];
}

function Counts({ additions, deletions }: { additions: number | null; deletions: number | null }) {
  if (additions === null || deletions === null) return null;
  return (
    <span className="shrink-0 font-mono text-2xs tabular-nums">
      {additions > 0 && <span className="text-success">+{additions}</span>}
      {additions > 0 && deletions > 0 && " "}
      {deletions > 0 && <span className="text-destructive">−{deletions}</span>}
    </span>
  );
}

function FileRow({
  name,
  dir,
  selected,
  onSelect,
  badge,
  counts,
}: {
  name: string;
  dir: string;
  selected: boolean;
  onSelect: () => void;
  badge: React.ReactNode;
  counts: React.ReactNode;
}) {
  return (
    <button
      type="button"
      onClick={onSelect}
      aria-current={selected || undefined}
      title={dir ? `${dir}/${name}` : name}
      className={cn(
        "flex h-6 w-full min-w-0 items-center gap-2 rounded-sm px-2 text-left text-xs",
        selected ? "bg-accent text-foreground" : "text-muted-foreground hover:bg-white/[0.04] hover:text-foreground",
      )}
    >
      {badge}
      <span className="min-w-0 flex-1 truncate">
        <span className="text-foreground/90">{name}</span>
        {dir && <span className="ml-1.5 text-2xs text-subtle-foreground">{dir}</span>}
      </span>
      {counts}
    </button>
  );
}

function SectionTitle({ children, count }: { children: React.ReactNode; count?: number }) {
  return (
    <div className="flex items-center gap-2 px-2 pt-3 pb-1 text-2xs font-medium tracking-wide text-subtle-foreground uppercase">
      <span className="flex-1">{children}</span>
      {count !== undefined && <span className="tabular-nums">{count}</span>}
    </div>
  );
}

function GitSection({
  title,
  files,
  source,
  selection,
  onSelect,
}: {
  title: string;
  files: ChangedFile[];
  source: "staged" | "unstaged";
  selection: Selection | null;
  onSelect: (s: Selection) => void;
}) {
  if (files.length === 0) return null;
  const selected = selection ? selectionKey(selection) : null;
  return (
    <div>
      <SectionTitle count={files.length}>{title}</SectionTitle>
      {files.map((f) => {
        const [name, dir] = splitPath(f.path);
        const k = KIND_LABEL[f.kind];
        return (
          <FileRow
            key={f.path}
            name={name}
            dir={dir}
            selected={selected === `${source}:${f.path}`}
            onSelect={() => onSelect({ source, path: f.path })}
            badge={
              <span className={cn("w-3 shrink-0 font-mono text-2xs font-semibold", k.tone)} title={k.title}>
                {k.letter}
              </span>
            }
            counts={f.binary ? <span className="text-2xs text-subtle-foreground">bin</span> : <Counts {...f} />}
          />
        );
      })}
    </div>
  );
}

function formatTime(iso: string): string {
  const d = new Date(iso);
  return Number.isNaN(d.getTime()) ? "" : d.toLocaleString(undefined, { dateStyle: "short", timeStyle: "short" });
}

function AgentSection({
  sets,
  selection,
  onSelect,
}: {
  sets: AgentChangeSet[];
  selection: Selection | null;
  onSelect: (s: Selection) => void;
}) {
  if (sets.length === 0) return null;
  const selected = selection ? selectionKey(selection) : null;
  return (
    <div>
      <SectionTitle>Agent changes</SectionTitle>
      {sets.map((set) => (
        <div key={`${set.sessionId}:${set.turnId ?? "none"}`} className="mb-1.5">
          <div className="flex items-start gap-1.5 px-2 py-1" title={set.prompt ?? undefined}>
            <Bot className="mt-px size-3 shrink-0 text-primary/80" aria-hidden />
            <div className="min-w-0 flex-1">
              <p className="line-clamp-2 text-xs text-foreground/90">
                {set.prompt ?? <span className="text-muted-foreground italic">Earlier edits</span>}
              </p>
              <p className="truncate text-2xs text-subtle-foreground">
                {set.sessionTitle ?? "Deleted session"} · {formatTime(set.at)}
              </p>
            </div>
          </div>
          {set.files.map((f) => {
            const [name, dir] = splitPath(f.path);
            return (
              <FileRow
                key={f.id}
                name={name}
                dir={dir}
                selected={selected === `agent:${f.id}`}
                onSelect={() => onSelect({ source: "agent", changeId: f.id, path: f.path })}
                badge={<span className="w-3 shrink-0" />}
                counts={<Counts additions={f.additions} deletions={f.deletions} />}
              />
            );
          })}
        </div>
      ))}
    </div>
  );
}

type Confirm = { path: WorkspacePath; hunkId?: HunkId; untracked: boolean };

function ConfirmDiscard({
  confirm,
  onConfirm,
  onCancel,
}: {
  confirm: Confirm;
  onConfirm: () => void;
  onCancel: () => void;
}) {
  const what = confirm.hunkId ? "this change" : "all unstaged changes";
  return (
    <div role="alertdialog" className="flex items-center gap-3 border-b border-destructive/30 bg-destructive/[0.07] px-4 py-2 text-xs">
      <AlertTriangle className="size-3.5 shrink-0 text-destructive" aria-hidden />
      <p className="min-w-0 flex-1">
        {confirm.untracked
          ? `Move ${confirm.path} to the trash? It isn't tracked by Git, so Git can't bring it back.`
          : `Discard ${what} in ${confirm.path}? The file goes back to its staged version; you can undo this right after.`}
      </p>
      <Button size="sm" variant="ghost" onClick={onCancel} autoFocus>
        Cancel
      </Button>
      <Button size="sm" variant="danger" onClick={onConfirm}>
        {confirm.untracked ? "Move to trash" : "Discard"}
      </Button>
    </div>
  );
}

function ModeToggle({ mode, setMode }: { mode: DiffMode; setMode: (m: DiffMode) => void }) {
  return (
    <div className="flex rounded-sm border border-border p-px" role="group" aria-label="Diff layout">
      {(
        [
          ["unified", Rows2, "Unified"],
          ["split", Columns2, "Side by side"],
        ] as const
      ).map(([m, Icon, label]) => (
        <button
          key={m}
          type="button"
          aria-pressed={mode === m}
          title={label}
          onClick={() => setMode(m)}
          className={cn(
            "flex h-5 items-center gap-1 rounded-[3px] px-1.5 text-2xs",
            mode === m ? "bg-accent text-foreground" : "text-muted-foreground hover:text-foreground",
          )}
        >
          <Icon className="size-3" aria-hidden />
          {label}
        </button>
      ))}
    </div>
  );
}

function fileOf(status: RepoStatus | null, sel: Selection | null): ChangedFile | null {
  if (!status || status.state !== "ready" || !sel || sel.source === "agent") return null;
  return (sel.source === "staged" ? status.staged : status.unstaged).find((f) => f.path === sel.path) ?? null;
}

function Review({ workspace }: { workspace: Workspace }) {
  const { status, statusError, changeSets, selection, select, diff, busy, notice, actions, refresh } = useReview(
    workspace.id,
  );
  const [mode, setMode] = useDiffMode();
  const [confirm, setConfirm] = useState<Confirm | null>(null);

  // A pending confirmation belongs to the file it was asked about.
  const selKey = selection ? selectionKey(selection) : null;
  useEffect(() => setConfirm(null), [selKey]);

  // The undo offer stays for a while; the backup itself stays until Relay closes.
  useEffect(() => {
    if (!notice) return;
    const t = window.setTimeout(actions.dismissNotice, notice.kind === "undo" ? 20_000 : 6_000);
    return () => window.clearTimeout(t);
  }, [notice, actions]);

  if (statusError && !status) {
    return (
      <EmptyHint title="Couldn't read the repository">
        <p className="mb-3">{statusError}</p>
        <Button size="sm" onClick={() => void refresh()}>
          Try again
        </Button>
      </EmptyHint>
    );
  }
  if (!status) {
    return (
      <div className="flex h-full items-center justify-center text-subtle-foreground">
        <Loader2 className="size-4 animate-spin" aria-label="Loading" />
      </div>
    );
  }

  const ready = status.state === "ready" ? status : null;
  const file = fileOf(status, selection);
  const noGitChanges = ready !== null && ready.staged.length === 0 && ready.unstaged.length === 0;

  const hunkActions = (() => {
    if (!selection || selection.source === "agent" || !file || file.kind === "conflicted" || busy) return undefined;
    const path = selection.path;
    if (selection.source === "staged") {
      return (hunk: Hunk) => (
        <Button size="sm" variant="ghost" onClick={() => void actions.unstage(path, hunk.id)}>
          Unstage
        </Button>
      );
    }
    const untracked = file.kind === "untracked";
    return (hunk: Hunk) => (
      <>
        {!untracked && (
          <Button size="sm" variant="ghost" onClick={() => setConfirm({ path, hunkId: hunk.id, untracked: false })}>
            Discard
          </Button>
        )}
        <Button size="sm" variant="ghost" className="text-success" onClick={() => void actions.stage(path, hunk.id)}>
          Stage
        </Button>
      </>
    );
  })();

  return (
    <div className="flex h-full min-h-0">
      <aside className="flex w-72 shrink-0 flex-col border-r">
        <div className="flex h-8 shrink-0 items-center gap-2 border-b px-3 text-2xs text-muted-foreground">
          {ready ? (
            <>
              <GitBranch className="size-3 shrink-0" aria-hidden />
              <span className="min-w-0 truncate text-foreground/90">{ready.branch ?? "detached HEAD"}</span>
              <span className="font-mono text-subtle-foreground">{ready.head ?? "no commits yet"}</span>
              {ready.operation && <span className="text-warning">{ready.operation} in progress</span>}
            </>
          ) : (
            <span>No Git repository</span>
          )}
          <span className="flex-1" />
          <Button size="icon" variant="ghost" title="Refresh" aria-label="Refresh" onClick={() => void refresh()}>
            <RefreshCw />
          </Button>
        </div>
        <div className="min-h-0 flex-1 overflow-y-auto px-1.5 pb-3">
          {status.state === "not-repository" && (
            <p className="px-2 pt-3 text-xs leading-relaxed text-muted-foreground">
              This folder isn't a Git repository, so there are no Git changes to review. Relay only uses a
              repository whose root is the workspace folder.
            </p>
          )}
          {status.state === "unsupported" && (
            <p className="px-2 pt-3 text-xs leading-relaxed text-warning">{status.reason}</p>
          )}
          {ready && (
            <>
              <GitSection title="Staged" files={ready.staged} source="staged" selection={selection} onSelect={select} />
              <GitSection title="Changes" files={ready.unstaged} source="unstaged" selection={selection} onSelect={select} />
              {noGitChanges && <p className="px-2 pt-3 text-xs text-muted-foreground">No uncommitted changes.</p>}
              {ready.truncated && (
                <p className="px-2 pt-2 text-2xs text-warning">Too many changed files; only the first ones are listed.</p>
              )}
            </>
          )}
          <AgentSection sets={changeSets} selection={selection} onSelect={select} />
        </div>
      </aside>

      <div className="flex min-w-0 flex-1 flex-col">
        {selection ? (
          <>
            <div className="flex h-8 shrink-0 items-center gap-2 border-b px-3">
              <span className="min-w-0 flex-1 truncate font-mono text-xs" title={selection.path}>
                {selection.path}
                <span className="ml-2 font-sans text-2xs text-subtle-foreground">
                  {selection.source === "staged"
                    ? "Staged (HEAD → index)"
                    : selection.source === "unstaged"
                      ? "Unstaged (index → working tree)"
                      : "Agent edit, as approved"}
                </span>
              </span>
              {busy && <Loader2 className="size-3.5 animate-spin text-subtle-foreground" aria-label="Working" />}
              {file && selection.source === "unstaged" && file.kind !== "conflicted" && (
                <Button
                  size="sm"
                  variant="ghost"
                  disabled={busy}
                  onClick={() => setConfirm({ path: file.path, untracked: file.kind === "untracked" })}
                >
                  {file.kind === "untracked" ? "Move to trash…" : "Discard file…"}
                </Button>
              )}
              {file && selection.source === "unstaged" && (
                <Button size="sm" disabled={busy} onClick={() => void actions.stage(file.path)}>
                  {file.kind === "conflicted" ? "Mark resolved" : "Stage file"}
                </Button>
              )}
              {file && selection.source === "staged" && (
                <Button size="sm" disabled={busy} onClick={() => void actions.unstage(file.path)}>
                  Unstage file
                </Button>
              )}
              <ModeToggle mode={mode} setMode={setMode} />
            </div>
            {confirm && (
              <ConfirmDiscard
                confirm={confirm}
                onCancel={() => setConfirm(null)}
                onConfirm={() => {
                  setConfirm(null);
                  void actions.discard(confirm.path, confirm.hunkId);
                }}
              />
            )}
            {file?.kind === "conflicted" && (
              <DiffNote>
                This file has merge conflicts. Resolve them in the editor, then mark it resolved. Per-change
                actions are off until then.
              </DiffNote>
            )}
            <div className="min-h-0 flex-1 overflow-auto">
              {!diff || diff.key !== selectionKey(selection) || diff.state === "loading" ? (
                <div className="flex justify-center py-8 text-subtle-foreground">
                  <Loader2 className="size-4 animate-spin" aria-label="Loading diff" />
                </div>
              ) : diff.state === "error" ? (
                <DiffNote>
                  <span className="text-destructive">{diff.message}</span>
                </DiffNote>
              ) : (
                <DiffView diff={diff.diff} mode={mode} hunkActions={hunkActions} />
              )}
            </div>
          </>
        ) : (
          <EmptyHint title={(ready === null || noGitChanges) && changeSets.length === 0 ? "Nothing to review" : "Select a file"}>
            {ready
              ? "Changes in the working tree and the edits you approved for the agent show here."
              : "Edits you approved for the agent show here."}
          </EmptyHint>
        )}
      </div>

      {notice && (
        <div
          role="status"
          className={cn(
            "fixed right-4 bottom-10 z-20 flex max-w-md items-center gap-3 rounded-md border bg-popover px-3 py-2 text-xs shadow-lg",
            notice.kind === "error" && "border-destructive/40",
          )}
        >
          <span className={cn("min-w-0 flex-1", notice.kind === "error" && "text-destructive")}>
            {notice.kind === "undo" ? `Discarded changes in ${notice.path}.` : notice.text}
          </span>
          {notice.kind === "undo" && (
            <Button size="sm" disabled={busy} onClick={() => void actions.undo(notice.undoId)}>
              <Undo2 />
              Undo
            </Button>
          )}
          <Button size="icon" variant="ghost" aria-label="Dismiss" onClick={actions.dismissNotice}>
            <X />
          </Button>
        </div>
      )}
    </div>
  );
}

export function ReviewArea() {
  const area = getArea("review");
  const { current } = useWorkspace();
  const { navigate } = useNavigation();
  return (
    <AreaFrame area={area} meta={current?.name}>
      {current ? (
        <Review key={current.id} workspace={current} />
      ) : (
        <EmptyHint title="Open a project first">
          <p className="mb-3">Review shows the Git changes and approved agent edits of the open workspace.</p>
          <Button size="sm" onClick={() => navigate("workspace")}>
            Open a folder
          </Button>
        </EmptyHint>
      )}
    </AreaFrame>
  );
}
