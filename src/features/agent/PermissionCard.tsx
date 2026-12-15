import { Check, FilePen, FileWarning, Globe, HelpCircle, X } from "lucide-react";
import { useEffect, useRef, useState } from "react";
import { Button } from "@/components/ui/button";
import type { FileChange, PermissionRequest } from "@/core/agent/types";
import { cn } from "@/lib/utils";

/** A unified diff, line by line. Shown in full: the user approves exactly this. */
function Diff({ change }: { change: FileChange }) {
  const lines = change.patch.split("\n");
  return (
    <div className="overflow-hidden rounded-md border">
      <div className="flex items-center gap-2 border-b bg-white/[0.02] px-2.5 py-1.5 text-xs">
        <span className="selectable min-w-0 flex-1 truncate font-mono">{change.path}</span>
        <span className="shrink-0 text-2xs text-subtle-foreground uppercase">{change.status}</span>
        <span className="shrink-0 font-mono text-[11px] text-success">+{change.additions}</span>
        <span className="shrink-0 font-mono text-[11px] text-destructive">−{change.deletions}</span>
      </div>
      {change.patch.trim() ? (
        <pre className="selectable max-h-80 overflow-auto bg-canvas py-1 font-mono text-[11.5px] leading-5">
          {lines.map((line, i) => {
            const meta = line.startsWith("+++") || line.startsWith("---") || line.startsWith("Index:") || line.startsWith("===");
            return (
              <div
                // biome-ignore lint/suspicious/noArrayIndexKey: diff lines keep their order
                key={i}
                className={cn(
                  "px-2.5 whitespace-pre-wrap break-all",
                  meta && "text-subtle-foreground",
                  !meta && line.startsWith("+") && "bg-success/10 text-success",
                  !meta && line.startsWith("-") && "bg-destructive/10 text-destructive",
                  line.startsWith("@@") && "text-primary/80",
                )}
              >
                {line || " "}
              </div>
            );
          })}
        </pre>
      ) : (
        <p className="px-2.5 py-2 text-xs text-subtle-foreground">The engine sent no diff for this file.</p>
      )}
    </div>
  );
}

function header(request: PermissionRequest): { icon: typeof FilePen; title: string } {
  switch (request.kind) {
    case "edit":
      return { icon: FilePen, title: request.files.length === 1 ? "The agent wants to change a file" : `The agent wants to change ${request.files.length} files` };
    case "read":
      return { icon: FileWarning, title: "The agent wants to read a sensitive file" };
    case "web":
      return { icon: Globe, title: `The agent wants to ${request.action.toLowerCase()}` };
    case "other":
      return { icon: HelpCircle, title: "The agent asks for something Relay doesn't recognize" };
  }
}

/**
 * Asks about one engine permission request. Approving allows this one request only: Relay never
 * grants a standing permission, so the next edit asks again.
 */
export function PermissionCard({
  request,
  onReply,
}: {
  request: PermissionRequest;
  onReply: (approve: boolean, message?: string) => Promise<unknown>;
}) {
  const [busy, setBusy] = useState(false);
  const [note, setNote] = useState("");
  const [rejecting, setRejecting] = useState(false);
  const rejectRef = useRef<HTMLButtonElement>(null);
  const { icon: Icon, title } = header(request);

  // Focus "Reject" (the safe choice) so Enter never approves by accident.
  useEffect(() => rejectRef.current?.focus({ preventScroll: true }), []);

  const reply = async (approve: boolean, message?: string) => {
    setBusy(true);
    try {
      await onReply(approve, message);
    } finally {
      setBusy(false);
    }
  };

  return (
    <section aria-label={title} className="anim-rise rounded-lg border border-warning/30 bg-panel">
      <header className="flex items-center gap-2 border-b px-4 py-2.5">
        <span className="size-1.5 animate-pulse rounded-full bg-warning" aria-hidden />
        <Icon className="size-4 text-muted-foreground" strokeWidth={1.8} />
        <h3 className="text-[13px] font-medium">{title}</h3>
      </header>

      <div className="space-y-2.5 px-4 py-3 text-xs">
        {request.kind === "edit" && request.files.map((f) => <Diff key={f.path} change={f} />)}
        {request.kind === "read" && (
          <>
            <ul className="selectable space-y-0.5 font-mono">
              {request.paths.map((p) => (
                <li key={p}>{p}</li>
              ))}
            </ul>
            <p className="text-muted-foreground">{request.reason} What the agent reads is sent to the model's provider.</p>
          </>
        )}
        {(request.kind === "web" || request.kind === "other") && (
          <>
            {request.kind === "other" && (
              <p>
                Action: <span className="selectable font-mono">{request.action}</span>
              </p>
            )}
            <ul className="selectable space-y-0.5 font-mono break-all">
              {request.targets.length ? request.targets.map((t) => <li key={t}>{t}</li>) : <li className="text-subtle-foreground">(no details given)</li>}
            </ul>
            {request.kind === "web" && <p className="text-muted-foreground">The engine connects to the internet for this, from your computer.</p>}
          </>
        )}
        {rejecting && (
          <form
            className="anim-drop flex gap-2"
            onSubmit={(e) => {
              e.preventDefault();
              void reply(false, note);
            }}
          >
            <input
              autoFocus
              value={note}
              onChange={(e) => setNote(e.target.value)}
              placeholder="Tell the agent what to do instead (optional)"
              maxLength={500}
              className="h-7 min-w-0 flex-1 rounded-md border border-border-strong bg-raised px-2 text-xs outline-none focus:border-ring"
            />
            <Button size="md" variant="secondary" type="submit" disabled={busy}>
              Send
            </Button>
          </form>
        )}
      </div>

      <footer className="flex items-center justify-end gap-2 rounded-b-lg border-t px-4 py-2.5">
        <span className="mr-auto text-2xs text-subtle-foreground">Allows this request only. Nothing happens until you approve.</span>
        <Button
          ref={rejectRef}
          size="md"
          variant="secondary"
          disabled={busy}
          onClick={() => (rejecting ? void reply(false, note) : setRejecting(true))}
        >
          <X /> Reject
        </Button>
        <Button size="md" variant="primary" disabled={busy} onClick={() => void reply(true)}>
          <Check /> {request.kind === "edit" ? "Apply change" : "Allow once"}
        </Button>
      </footer>
    </section>
  );
}
