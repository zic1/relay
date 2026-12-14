import { ChevronRight, CornerDownLeft, FolderOpen } from "lucide-react";
import { useEffect, useRef, useState } from "react";
import { Button } from "@/components/ui/button";
import { ipc } from "@/core/ipc/client";
import { errorMessage, IpcError } from "@/core/ipc/errors";
import type { CommandPreview } from "@/core/exec/types";
import type { WorkspaceId } from "@/core/workspace/types";
import { useCommands } from "./CommandsProvider";
import { RiskBadge } from "./labels";

type PreviewState =
  | { kind: "empty" }
  | { kind: "ok"; preview: CommandPreview }
  | { kind: "invalid"; message: string };

/**
 * Command line with live classification. Submitting creates a *request*; whether it runs
 * right away is decided in Rust by the policy, never here.
 */
export function CommandInput({ workspaceId }: { workspaceId: WorkspaceId }) {
  const { submit, policy } = useCommands();
  const [command, setCommand] = useState("");
  const [cwd, setCwd] = useState("");
  const [preview, setPreview] = useState<PreviewState>({ kind: "empty" });
  const [submitting, setSubmitting] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [history, setHistory] = useState<string[]>([]);
  const historyIndex = useRef(-1);
  const inputRef = useRef<HTMLInputElement>(null);

  // Debounced preview: the classification comes from Rust, the same code that gates execution.
  useEffect(() => {
    if (!command.trim()) {
      setPreview({ kind: "empty" });
      return;
    }
    let cancelled = false;
    const t = setTimeout(() => {
      ipc.commands.preview(workspaceId, command, cwd).then(
        (p) => !cancelled && setPreview({ kind: "ok", preview: p }),
        (err) => !cancelled && setPreview({ kind: "invalid", message: errorMessage(err) }),
      );
    }, 120);
    return () => {
      cancelled = true;
      clearTimeout(t);
    };
  }, [command, cwd, workspaceId]);

  const blocked = preview.kind === "ok" && preview.preview.risk === "blocked";
  const autoRuns = preview.kind === "ok" && preview.preview.risk === "read" && policy?.readOnly === "auto";
  const canSubmit = command.trim() !== "" && preview.kind !== "invalid" && !blocked && !submitting;

  const onSubmit = async () => {
    if (!canSubmit) return;
    setSubmitting(true);
    setError(null);
    try {
      await submit(command, cwd.replace(/^\/+|\/+$/g, ""));
      setHistory((h) => [command, ...h.filter((c) => c !== command)].slice(0, 50));
      historyIndex.current = -1;
      setCommand("");
    } catch (err) {
      setError(err instanceof IpcError && err.kind === "invalid-path" ? `Working directory: ${err.message}` : errorMessage(err));
    } finally {
      setSubmitting(false);
      inputRef.current?.focus();
    }
  };

  const recall = (delta: 1 | -1) => {
    const next = historyIndex.current + delta;
    if (next < -1 || next >= history.length) return;
    historyIndex.current = next;
    setCommand(next === -1 ? "" : (history[next] ?? ""));
  };

  return (
    <div className="border-t bg-panel">
      {(preview.kind !== "empty" || error) && (
        <div className="flex min-h-7 items-center gap-2 px-3 pt-1.5 text-xs">
          {error ? (
            <span role="alert" className="text-destructive">{error}</span>
          ) : preview.kind === "invalid" ? (
            <span className="text-warning">{preview.message}</span>
          ) : preview.kind === "ok" ? (
            <>
              <RiskBadge risk={preview.preview.risk} />
              <span className="truncate text-muted-foreground" title={preview.preview.reasons.join("\n")}>
                {blocked ? (preview.preview.reasons[0] ?? preview.preview.summary) : preview.preview.summary}
              </span>
            </>
          ) : null}
        </div>
      )}
      <form
        className="flex items-center gap-2 px-3 py-2"
        onSubmit={(e) => {
          e.preventDefault();
          void onSubmit();
        }}
      >
        <label className="flex h-7 items-center gap-1 rounded-sm border bg-canvas px-1.5 text-xs text-subtle-foreground focus-within:border-primary/50" title="Working directory, relative to the workspace root">
          <FolderOpen className="size-3.5" />
          <span className="font-mono">/</span>
          <input
            value={cwd}
            onChange={(e) => setCwd(e.target.value)}
            placeholder="root"
            spellCheck={false}
            aria-label="Working directory"
            className="w-20 bg-transparent font-mono text-foreground outline-none placeholder:text-subtle-foreground"
          />
        </label>
        <div className="flex h-7 min-w-0 flex-1 items-center gap-1.5 rounded-sm border bg-canvas px-2 focus-within:border-primary/50">
          <ChevronRight className="size-3.5 shrink-0 text-primary" />
          <input
            ref={inputRef}
            value={command}
            onChange={(e) => {
              setCommand(e.target.value);
              setError(null);
            }}
            onKeyDown={(e) => {
              if (e.key === "ArrowUp") {
                e.preventDefault();
                recall(1);
              } else if (e.key === "ArrowDown") {
                e.preventDefault();
                recall(-1);
              }
            }}
            placeholder="Type a command, e.g. git status or npm run build"
            spellCheck={false}
            autoComplete="off"
            aria-label="Command"
            className="min-w-0 flex-1 bg-transparent font-mono text-xs outline-none placeholder:font-sans placeholder:text-subtle-foreground"
          />
        </div>
        <Button type="submit" size="md" variant={autoRuns ? "primary" : "secondary"} disabled={!canSubmit} className="h-7">
          {autoRuns ? "Run" : "Review"}
          <CornerDownLeft className="opacity-60" />
        </Button>
      </form>
    </div>
  );
}
