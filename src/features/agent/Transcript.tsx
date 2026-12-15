import {
  AlertTriangle,
  Check,
  ChevronRight,
  FilePen,
  FileSearch,
  Globe,
  Loader2,
  Search,
  SquareTerminal,
  Wrench,
  X,
} from "lucide-react";
import { useEffect, useLayoutEffect, useRef } from "react";
import type { Part, TranscriptItem } from "@/core/agent/types";
import { CopyButton, Markdown } from "@/features/conversations/Markdown";

const TOOL_LABELS: Record<string, { label: string; icon: typeof Wrench }> = {
  relay_run_command: { label: "Run", icon: SquareTerminal },
  read: { label: "Read", icon: FileSearch },
  glob: { label: "Find files", icon: Search },
  grep: { label: "Search", icon: Search },
  edit: { label: "Edit", icon: FilePen },
  write: { label: "Write", icon: FilePen },
  webfetch: { label: "Open page", icon: Globe },
  websearch: { label: "Web search", icon: Globe },
};

function ToolCall({ part }: { part: Extract<Part, { type: "tool" }> }) {
  const meta = TOOL_LABELS[part.tool] ?? { label: part.tool || "Tool", icon: Wrench };
  const Icon = meta.icon;
  return (
    <details className="anim-rise rounded-md border bg-panel/60 text-xs">
      <summary className="flex cursor-default list-none items-center gap-2 px-2.5 py-1.5 select-none [&::-webkit-details-marker]:hidden">
        <ChevronRight className="size-3 shrink-0 text-subtle-foreground transition-[rotate] duration-150 ease-out [details[open]>summary>&]:rotate-90" />
        <Icon className="size-3.5 shrink-0 text-muted-foreground" />
        <span className="shrink-0 text-muted-foreground">{meta.label}</span>
        <span className="min-w-0 flex-1 truncate font-mono text-[11.5px]">{part.summary}</span>
        {part.status === "running" && <Loader2 className="size-3 shrink-0 animate-spin text-primary" aria-label="Running" />}
        {part.status === "completed" && <Check className="anim-pop size-3 shrink-0 text-success" aria-label="Done" />}
        {part.status === "failed" && <X className="anim-pop size-3 shrink-0 text-destructive" aria-label="Failed" />}
      </summary>
      <div className="anim-drop border-t px-3 py-2">
        {part.output ? (
          <pre className="selectable max-h-72 overflow-auto font-mono text-[11.5px] leading-5 whitespace-pre-wrap break-words text-muted-foreground">
            {part.output}
          </pre>
        ) : (
          <p className="text-subtle-foreground">{part.status === "running" ? "Waiting…" : "No output."}</p>
        )}
      </div>
    </details>
  );
}

function AssistantItem({ item, live }: { item: Extract<TranscriptItem, { role: "assistant" }>; live: boolean }) {
  const text = item.parts
    .flatMap((p) => (p.type === "text" ? [p.text] : []))
    .join("\n\n")
    .trim();
  return (
    <div className="anim-rise flex flex-col gap-2">
      {item.modelId && <div className="text-[11px] text-subtle-foreground">{item.modelId}</div>}
      {item.parts.map((p, i) => {
        switch (p.type) {
          case "text":
            // biome-ignore lint/suspicious/noArrayIndexKey: parts keep their order
            return p.text.trim() ? <Markdown key={i} text={p.text} /> : null;
          case "reasoning":
            return p.text.trim() ? (
              // biome-ignore lint/suspicious/noArrayIndexKey: parts keep their order
              <details key={i} className="rounded-md border bg-panel/60 text-xs" open={live && i === item.parts.length - 1}>
                <summary className="flex cursor-default list-none items-center gap-1 px-2.5 py-1.5 text-muted-foreground select-none [&::-webkit-details-marker]:hidden">
                  <ChevronRight className="size-3 transition-[rotate] duration-150 ease-out [details[open]>summary>&]:rotate-90" />
                  Thinking
                </summary>
                <div className="anim-drop max-h-64 overflow-auto border-t px-3 py-2 whitespace-pre-wrap text-muted-foreground">{p.text}</div>
              </details>
            ) : null;
          case "tool":
            return <ToolCall key={p.callId} part={p} />;
        }
      })}
      {!live && text && (
        <div className="flex text-[11px] text-subtle-foreground">
          <CopyButton text={text} className="-ml-1.5" />
        </div>
      )}
    </div>
  );
}

/** The session's history, scrolled to the end while the reader is at the end. */
export function Transcript({
  items,
  busy,
  error,
  footer,
  empty,
}: {
  items: TranscriptItem[];
  busy: boolean;
  error: string | null;
  /** Shown after the last message (approvals the agent is waiting on). */
  footer?: React.ReactNode;
  empty: React.ReactNode;
}) {
  const scroller = useRef<HTMLDivElement>(null);
  const atEnd = useRef(true);
  // A turn stopped before it produced anything leaves an empty message: nothing to show.
  const visible = items.filter((i) => i.role === "user" || (i.role === "assistant" && (i.parts.length > 0 || (busy && i === items.at(-1)))));
  const lastId = visible.at(-1)?.id;

  const onScroll = () => {
    const el = scroller.current;
    if (el) atEnd.current = el.scrollHeight - el.scrollTop - el.clientHeight < 48;
  };
  useLayoutEffect(() => {
    const el = scroller.current;
    if (el && atEnd.current) el.scrollTop = el.scrollHeight;
  });
  useEffect(() => {
    atEnd.current = true;
    const el = scroller.current;
    if (el) el.scrollTop = el.scrollHeight;
  }, [lastId]);

  const last = visible.at(-1);
  const waiting = busy && !footer && (!last || last.role === "user");

  return (
    <div ref={scroller} onScroll={onScroll} className="min-h-0 flex-1 overflow-y-auto">
      {visible.length === 0 && !busy && !footer ? (
        empty
      ) : (
        <div className="mx-auto flex max-w-3xl flex-col gap-6 px-4 py-6">
          {visible.map((item) =>
            item.role === "user" ? (
              <div key={item.id} className="anim-rise flex justify-end">
                <div className="max-w-[85%] rounded-lg border bg-raised px-3 py-2 text-[13.5px] leading-relaxed whitespace-pre-wrap break-words">
                  {item.text}
                </div>
              </div>
            ) : item.role === "assistant" ? (
              <AssistantItem key={item.id} item={item} live={busy && item === last} />
            ) : null,
          )}
          {waiting && (
            <p className="anim-fade-late flex items-center gap-2 text-[13px] text-subtle-foreground">
              <Loader2 className="size-3.5 animate-spin" /> The agent is working…
            </p>
          )}
          {footer}
          {error && (
            <div role="alert" className="anim-pop flex items-start gap-2 rounded-md border border-destructive/40 bg-destructive/[0.06] px-3 py-2 text-xs">
              <AlertTriangle className="mt-px size-3.5 shrink-0 text-destructive" />
              <span className="break-words">{error}</span>
            </div>
          )}
        </div>
      )}
    </div>
  );
}
