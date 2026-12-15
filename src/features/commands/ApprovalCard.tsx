import { Check, MonitorCog, ShieldAlert, X } from "lucide-react";
import { useEffect, useRef } from "react";
import { Button } from "@/components/ui/button";
import type { CommandRun } from "@/core/exec/types";
import { cn } from "@/lib/utils";
import { cwdLabel, RISK_META, RiskBadge } from "./labels";

/**
 * The approval screen. Shows exactly what Rust will execute: the program and each argument
 * as a separate token (no shell, so what you see is what runs), the working directory,
 * the classification and what the command is expected to do.
 */
export function ApprovalCard({
  run,
  busy,
  onApprove,
  onReject,
  className,
}: {
  run: CommandRun;
  busy: boolean;
  onApprove?: () => void;
  onReject?: () => void;
  className?: string;
}) {
  const blocked = run.status === "blocked";
  const destructive = run.risk === "destructive";
  const rejectRef = useRef<HTMLButtonElement>(null);

  // Focus "Reject" (the safe choice) so Enter never approves by accident.
  useEffect(() => {
    if (!blocked) rejectRef.current?.focus({ preventScroll: true });
  }, [blocked, run.id]);

  return (
    <section
      aria-label={blocked ? "Blocked command" : "Approve command"}
      className={cn(
        "anim-rise m-3 rounded-lg border bg-panel",
        destructive && "border-destructive/40",
        blocked && "border-destructive/50",
        className,
      )}
    >
      <header className="flex items-center gap-2 border-b px-4 py-2.5">
        {blocked ? (
          <ShieldAlert className="size-4 text-destructive" strokeWidth={1.8} />
        ) : (
          <span className="size-1.5 animate-pulse rounded-full bg-warning" aria-hidden />
        )}
        <h3 className="text-[13px] font-medium">
          {blocked ? "Relay won't run this command" : run.origin === "agent" ? "The agent wants to run a command" : "Run this command?"}
        </h3>
        <RiskBadge risk={run.risk} className="ml-auto" />
      </header>

      <div className="space-y-3 px-4 py-3">
        <Field label="Command">
          <div className="selectable flex flex-wrap gap-1 rounded-md border bg-canvas p-2 font-mono text-xs leading-5">
            <span className="rounded-sm bg-primary/15 px-1 text-primary">{run.program}</span>
            {run.args.map((arg, i) => (
              <span
                // biome-ignore lint/suspicious/noArrayIndexKey: argument order is the identity
                key={i}
                className={cn("rounded-sm bg-white/[0.04] px-1", arg === "" && "text-subtle-foreground italic")}
                title={`Argument ${i + 1}`}
              >
                {arg === "" ? "(empty)" : arg}
              </span>
            ))}
          </div>
        </Field>

        <div className="grid grid-cols-[auto_1fr] gap-x-6 gap-y-1.5 text-xs">
          <dt className="text-subtle-foreground">Working directory</dt>
          <dd className="selectable font-mono">
            {run.workspaceName}
            <span className="text-muted-foreground">{cwdLabel(run.cwd)}</span>
          </dd>
          <dt className="text-subtle-foreground">Classification</dt>
          <dd>
            {RISK_META[run.risk].label}: <span className="text-muted-foreground">{RISK_META[run.risk].description}</span>
          </dd>
          <dt className="text-subtle-foreground">Timeout</dt>
          <dd className="font-mono">{run.timeoutSecs} s</dd>
          <dt className="text-subtle-foreground">Requested by</dt>
          <dd>{run.origin === "agent" ? "Agent" : "You"}</dd>
        </div>

        <Field label="What it will do">
          <p className="text-[13px]">{run.summary}</p>
          {run.reasons.length > 0 && (
            <ul className="mt-1.5 space-y-0.5 text-xs text-muted-foreground">
              {run.reasons.map((r) => (
                <li key={r} className="flex gap-1.5">
                  <span aria-hidden>·</span>
                  {r}
                </li>
              ))}
            </ul>
          )}
        </Field>

        {destructive && !blocked && (
          <p className="flex items-center gap-2 rounded-md border border-destructive/30 bg-destructive/10 px-3 py-2 text-xs">
            <MonitorCog className="size-3.5 shrink-0 text-destructive" />
            After you approve, Relay will ask you to confirm once more in a system dialog.
          </p>
        )}
      </div>

      {!blocked && (
        <footer className="sticky bottom-0 flex items-center justify-end gap-2 rounded-b-lg border-t bg-panel px-4 py-2.5">
          <span className="mr-auto text-2xs text-subtle-foreground">Nothing runs until you approve.</span>
          <Button ref={rejectRef} size="md" variant="secondary" disabled={busy} onClick={onReject}>
            <X /> Reject
          </Button>
          <Button size="md" variant={destructive ? "danger" : "primary"} disabled={busy} onClick={onApprove}>
            <Check /> {destructive ? "Approve…" : "Approve and run"}
          </Button>
        </footer>
      )}
    </section>
  );
}

function Field({ label, children }: { label: string; children: React.ReactNode }) {
  return (
    <div>
      <div className="mb-1 text-2xs font-medium tracking-wider text-subtle-foreground uppercase">{label}</div>
      {children}
    </div>
  );
}
