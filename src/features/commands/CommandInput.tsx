import { useEffect, useRef, useState } from "react";
import { ipc } from "@/core/ipc/client";
import { errorMessage, IpcError } from "@/core/ipc/errors";
import type { WorkspaceId } from "@/core/workspace/types";
import { useCommands } from "./CommandsProvider";
import { useFocusOnOpen } from "./CommandPanel";

/**
 * The prompt line. Enter runs the command right away (it's your own action, like a terminal).
 * Only commands Relay would never run, and shell syntax, are flagged before you press Enter.
 */
export function CommandInput({ workspaceId, workspaceName }: { workspaceId: WorkspaceId; workspaceName: string }) {
  const { submit, runs, cancel } = useCommands();
  const [command, setCommand] = useState("");
  const [cwd, setCwd] = useState("");
  const [hint, setHint] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [submitting, setSubmitting] = useState(false);
  const [recall, setRecall] = useState<string[]>([]);
  const recallIndex = useRef(-1);
  const inputRef = useRef<HTMLInputElement>(null);
  useFocusOnOpen(inputRef);

  // Flag blocked commands and shell syntax while typing (same Rust classifier that gates runs).
  useEffect(() => {
    if (!command.trim()) {
      setHint(null);
      return;
    }
    let cancelled = false;
    const t = setTimeout(() => {
      ipc.commands.preview(workspaceId, command, cwd).then(
        (p) => !cancelled && setHint(p.risk === "blocked" ? `Relay won't run this: ${p.reasons[0] ?? p.summary}` : null),
        (err) => !cancelled && setHint(errorMessage(err)),
      );
    }, 150);
    return () => {
      cancelled = true;
      clearTimeout(t);
    };
  }, [command, cwd, workspaceId]);

  const run = async () => {
    const line = command.trim();
    if (!line || submitting) return;
    setSubmitting(true);
    setError(null);
    try {
      await submit(command, cwd.replace(/^\/+|\/+$/g, ""));
      setRecall((h) => [command, ...h.filter((c) => c !== command)].slice(0, 100));
      recallIndex.current = -1;
      setCommand("");
    } catch (err) {
      setError(err instanceof IpcError && err.kind === "invalid-path" ? `Folder: ${err.message}` : errorMessage(err));
    } finally {
      setSubmitting(false);
      inputRef.current?.focus();
    }
  };

  const step = (delta: 1 | -1) => {
    const next = recallIndex.current + delta;
    if (next < -1 || next >= recall.length) return;
    recallIndex.current = next;
    setCommand(next === -1 ? "" : (recall[next] ?? ""));
  };

  const message = error ?? hint;

  return (
    <div className="border-t bg-background font-mono text-xs">
      {message && (
        <div role={error ? "alert" : undefined} className={error ? "px-4 pt-1.5 text-destructive" : "px-4 pt-1.5 text-warning"}>
          {message}
        </div>
      )}
      <form
        className="flex h-9 items-center gap-2 px-4"
        onSubmit={(e) => {
          e.preventDefault();
          void run();
        }}
      >
        <label className="flex shrink-0 items-center text-subtle-foreground" title="Working folder inside the workspace">
          {workspaceName}/
          <input
            value={cwd}
            onChange={(e) => setCwd(e.target.value)}
            spellCheck={false}
            aria-label="Working folder"
            style={{ width: `${Math.max(1, cwd.length) + 1}ch` }}
            className="bg-transparent text-muted-foreground outline-none"
          />
        </label>
        <span className="text-primary">›</span>
        <input
          ref={inputRef}
          value={command}
          onChange={(e) => {
            setCommand(e.target.value);
            setError(null);
          }}
          onKeyDown={(e) => {
            const el = e.currentTarget;
            if (e.key === "c" && (e.ctrlKey || e.metaKey) && el.selectionStart === el.selectionEnd) {
              // Ctrl+C with nothing selected stops the newest running command, like a terminal.
              const running = [...runs].reverse().find((r) => r.status === "running");
              if (running) {
                e.preventDefault();
                void cancel(running.id);
              }
            } else if (e.key === "Enter" && !e.nativeEvent.isComposing) {
              // The form has two fields and no submit button, so Enter doesn't submit it by itself.
              e.preventDefault();
              void run();
            } else if (e.key === "ArrowUp") {
              e.preventDefault();
              step(1);
            } else if (e.key === "ArrowDown") {
              e.preventDefault();
              step(-1);
            }
          }}
          placeholder="git status, npm run build, cargo test…"
          spellCheck={false}
          autoComplete="off"
          aria-label="Command"
          className="min-w-0 flex-1 bg-transparent text-foreground outline-none placeholder:text-subtle-foreground"
        />
      </form>
    </div>
  );
}
