import { FolderOpen, FolderX, GitBranch, X } from "lucide-react";
import { Button } from "@/components/ui/button";
import type { Workspace } from "@/core/workspace/types";
import { cn } from "@/lib/utils";
import { useWorkspace } from "./WorkspaceProvider";

function relativeTime(iso: string): string {
  const diff = Date.now() - new Date(iso).getTime();
  const minutes = Math.round(diff / 60_000);
  if (minutes < 1) return "just now";
  if (minutes < 60) return `${minutes} min ago`;
  const hours = Math.round(minutes / 60);
  if (hours < 24) return `${hours} h ago`;
  return new Date(iso).toLocaleDateString();
}

/** Shown when no workspace is open: open a folder or pick a recent one. */
export function WorkspacePicker() {
  const { backendAvailable, recent, busy, pick, open, forget } = useWorkspace();

  return (
    <div className="flex h-full items-start justify-center overflow-auto px-8 pt-[12vh] pb-12">
      <div className="anim-rise w-full max-w-lg">
        <h2 className="mb-1.5 text-base font-medium tracking-tight">Open a project</h2>
        <p className="mb-5 leading-relaxed text-muted-foreground">
          Relay can only read and change files inside folders you open here. You can remove a folder's access at any time.
        </p>
        <Button variant="primary" onClick={() => void pick()} disabled={!backendAvailable || busy}>
          <FolderOpen />
          Open folder…
        </Button>
        {!backendAvailable && (
          <p className="mt-3 text-xs text-subtle-foreground">Opening folders needs the desktop app; this is a browser preview.</p>
        )}

        {recent.length > 0 && (
          <section className="mt-10">
            <h3 className="mb-1 text-xs font-medium uppercase tracking-wider text-subtle-foreground">Recent</h3>
            <ul className="divide-y border-y">
              {recent.map((ws, i) => (
                <RecentRow key={ws.id} index={i} ws={ws} disabled={busy} onOpen={() => void open(ws.id)} onForget={() => void forget(ws.id)} />
              ))}
            </ul>
          </section>
        )}
      </div>
    </div>
  );
}

function RecentRow({
  ws,
  index,
  disabled,
  onOpen,
  onForget,
}: { ws: Workspace; index: number; disabled: boolean; onOpen: () => void; onForget: () => void }) {
  return (
    <li className="anim-rise group flex items-center gap-2" style={{ animationDelay: `${Math.min(index, 8) * 30}ms` }}>
      <button
        type="button"
        disabled={disabled || !ws.available}
        onClick={onOpen}
        className={cn(
          "flex min-w-0 flex-1 items-center gap-3 py-2.5 pr-2 text-left outline-none",
          "focus-visible:ring-1 focus-visible:ring-ring",
          ws.available ? "hover:text-foreground" : "cursor-not-allowed opacity-50",
        )}
      >
        {ws.available ? (
          <FolderOpen className="size-4 shrink-0 text-subtle-foreground" strokeWidth={1.5} />
        ) : (
          <FolderX className="size-4 shrink-0 text-subtle-foreground" strokeWidth={1.5} />
        )}
        <div className="min-w-0 flex-1">
          <div className="flex items-center gap-1.5">
            <span className="truncate">{ws.name}</span>
            {ws.isGitRepo && <GitBranch className="size-3 shrink-0 text-subtle-foreground" aria-label="Git repository" />}
          </div>
          <div className="truncate font-mono text-2xs text-subtle-foreground">
            {ws.available ? ws.rootPath : `Missing: ${ws.rootPath}`}
          </div>
        </div>
        <span className="shrink-0 text-2xs text-subtle-foreground">{relativeTime(ws.lastOpenedAt)}</span>
      </button>
      <Button
        variant="ghost"
        size="icon"
        aria-label={`Remove access to ${ws.name}`}
        title="Remove access (files are not deleted)"
        disabled={disabled}
        onClick={onForget}
        className="opacity-0 group-focus-within:opacity-100 group-hover:opacity-100"
      >
        <X />
      </Button>
    </li>
  );
}
