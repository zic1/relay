import { Check, MessageSquareText, Octagon, Shuffle, SquareTerminal, Trash2, X } from "lucide-react";
import { useEffect, useState } from "react";
import type { AgentAction, AgentSessionId, SessionLog } from "@/core/agent/types";
import { ipc } from "@/core/ipc/client";
import { errorMessage } from "@/core/ipc/errors";
import { formatClock, StatusLabel } from "@/features/commands/labels";
import { cn } from "@/lib/utils";

const ACTION_META: Record<string, { label: string; icon: typeof Check; tone: string }> = {
  "permission-granted": { label: "Approved", icon: Check, tone: "text-success" },
  "permission-denied": { label: "Rejected", icon: X, tone: "text-destructive" },
  "permission-refused": { label: "Refused by Relay", icon: Octagon, tone: "text-destructive" },
  "command-reason": { label: "Command requested", icon: MessageSquareText, tone: "text-muted-foreground" },
  stopped: { label: "Stopped", icon: Octagon, tone: "text-warning" },
  "model-changed": { label: "Model changed", icon: Shuffle, tone: "text-muted-foreground" },
  deleted: { label: "Deleted", icon: Trash2, tone: "text-muted-foreground" },
};

type Entry =
  | { at: string; kind: "action"; action: AgentAction }
  | { at: string; kind: "command"; run: SessionLog["commands"][number] };

/**
 * Everything decided in a session, in order: each command the agent asked for (with its outcome)
 * and each permission answered. Read from Relay's own records, not from the engine.
 */
export function ActionLog({ sessionId, version }: { sessionId: AgentSessionId; version: number }) {
  const [log, setLog] = useState<SessionLog | null>(null);
  const [error, setError] = useState<string | null>(null);

  // biome-ignore lint/correctness/useExhaustiveDependencies: `version` triggers the reload
  useEffect(() => {
    let cancelled = false;
    ipc.agent.log(sessionId).then(
      (l) => !cancelled && setLog(l),
      (err) => !cancelled && setError(errorMessage(err)),
    );
    return () => {
      cancelled = true;
    };
  }, [sessionId, version]);

  if (error) return <p className="p-3 text-xs text-destructive">{error}</p>;
  if (!log) return <p className="anim-fade-late p-3 text-xs text-subtle-foreground">Loading…</p>;

  const entries: Entry[] = [
    ...log.actions.map((a) => ({ at: a.at, kind: "action" as const, action: a })),
    ...log.commands.map((r) => ({ at: r.requestedAt, kind: "command" as const, run: r })),
  ].sort((a, b) => a.at.localeCompare(b.at));

  if (entries.length === 0) {
    return (
      <p className="p-3 text-xs leading-relaxed text-subtle-foreground">
        Nothing yet. Commands the agent asks for and every approval or rejection are recorded here.
      </p>
    );
  }

  return (
    <ol className="space-y-1 p-2">
      {entries.map((e) => {
        if (e.kind === "command") {
          return (
            <li key={`c-${e.run.id}`} className="anim-fade rounded-md px-2 py-1.5 text-xs hover:bg-white/[0.03]">
              <div className="flex items-center gap-1.5">
                <SquareTerminal className="size-3.5 shrink-0 text-muted-foreground" />
                <span className="text-muted-foreground">Command</span>
                <StatusLabel status={e.run.status} exitCode={e.run.exitCode} className="ml-auto" />
              </div>
              <p className="selectable mt-0.5 font-mono text-[11.5px] break-all">{e.run.command}</p>
              <p className="mt-0.5 text-2xs text-subtle-foreground">{formatClock(e.run.requestedAt)}</p>
            </li>
          );
        }
        const meta = ACTION_META[e.action.kind] ?? { label: e.action.kind, icon: Check, tone: "text-muted-foreground" };
        const Icon = meta.icon;
        return (
          <li key={`a-${e.action.id}`} className="anim-fade rounded-md px-2 py-1.5 text-xs hover:bg-white/[0.03]">
            <div className="flex items-center gap-1.5">
              <Icon className={cn("size-3.5 shrink-0", meta.tone)} />
              <span className={meta.tone}>{meta.label}</span>
              <span className="ml-auto text-2xs text-subtle-foreground">{formatClock(e.action.at)}</span>
            </div>
            <p className="selectable mt-0.5 break-words text-muted-foreground">{e.action.detail}</p>
          </li>
        );
      })}
    </ol>
  );
}
