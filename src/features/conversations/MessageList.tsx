import { AlertTriangle, ChevronRight, File, RotateCcw } from "lucide-react";
import { useEffect, useLayoutEffect, useRef } from "react";
import type { Message } from "@/core/conversations/types";
import type { ModelDescriptor } from "@/core/models/types";
import { sameModel } from "@/core/models/types";
import { cn } from "@/lib/utils";
import { formatSize } from "./Composer";
import { CopyButton, Markdown } from "./Markdown";

function formatCount(n: number) {
  return n >= 10_000 ? `${Math.round(n / 1000)}K` : n >= 1000 ? `${(n / 1000).toFixed(1)}K` : String(n);
}

function UserMessage({ message }: { message: Message }) {
  return (
    <div className="anim-rise flex flex-col items-end gap-1.5">
      {message.content && (
        <div className="max-w-[85%] rounded-lg border bg-raised px-3 py-2 text-[13.5px] leading-relaxed whitespace-pre-wrap break-words">
          {message.content}
        </div>
      )}
      {message.attachments.length > 0 && (
        <div className="flex max-w-[85%] flex-wrap justify-end gap-1.5">
          {message.attachments.map((a) => (
            <span
              key={a.path}
              title={`Sent as it was then (${formatSize(a.sizeBytes)})`}
              className="flex max-w-full items-center gap-1 rounded-sm border px-1.5 py-0.5 font-mono text-[11px] text-muted-foreground"
            >
              <File className="size-3 shrink-0 text-subtle-foreground" />
              <span className="truncate">{a.path}</span>
            </span>
          ))}
        </div>
      )}
    </div>
  );
}

function StatusNote({ message }: { message: Message }) {
  if (message.status === "error") {
    return (
      <div role="alert" className="anim-pop mt-2 flex items-start gap-2 rounded-md border border-destructive/40 bg-destructive/[0.06] px-3 py-2 text-xs">
        <AlertTriangle className="mt-px size-3.5 shrink-0 text-destructive" />
        <span className="break-words">{message.error?.message ?? "The answer failed."}</span>
      </div>
    );
  }
  const note =
    message.status === "cancelled"
      ? "Stopped."
      : message.stopReason === "refusal"
        ? "The provider declined to answer this."
        : message.stopReason === "max-tokens"
          ? "The answer reached the model's length limit and was cut off."
          : null;
  return note ? <p className="mt-2 text-xs text-subtle-foreground">{note}</p> : null;
}

function AssistantMessage({
  message,
  model,
  isLast,
  onRetry,
}: {
  message: Message;
  model: ModelDescriptor | undefined;
  isLast: boolean;
  onRetry: () => void;
}) {
  const streaming = message.status === "streaming";
  const waiting = streaming && !message.content && !message.reasoning;
  return (
    <div className="anim-rise group">
      <div className="mb-1 text-[11px] text-subtle-foreground">{model?.displayName ?? message.model?.modelId ?? "Model"}</div>
      {message.reasoning && (
        <details className="mb-2 rounded-md border bg-panel/60 text-xs" open={streaming && !message.content}>
          <summary className="flex cursor-default list-none items-center gap-1 px-2.5 py-1.5 text-muted-foreground select-none [&::-webkit-details-marker]:hidden">
            <ChevronRight className="size-3 transition-[rotate] duration-150 ease-out [details[open]>summary>&]:rotate-90" />
            {streaming && !message.content ? "Thinking…" : "Thinking"}
          </summary>
          <div className="anim-drop max-h-64 overflow-auto border-t px-3 py-2 whitespace-pre-wrap text-muted-foreground">{message.reasoning}</div>
        </details>
      )}
      {waiting && <p className="text-[13px] text-subtle-foreground">Waiting for the model…</p>}
      {message.content && <Markdown text={message.content} />}
      {streaming && message.content && <span aria-hidden className="ml-0.5 inline-block h-3.5 w-1.5 animate-pulse bg-primary/70 align-middle" />}
      <StatusNote message={message} />
      {!streaming && (
        <div className="mt-1.5 flex items-center gap-1 text-[11px] text-subtle-foreground">
          {message.content && <CopyButton text={message.content} className="-ml-1.5" />}
          {isLast && (
            <button
              type="button"
              onClick={onRetry}
              className="inline-flex items-center gap-1 rounded-sm px-1.5 py-0.5 hover:bg-white/[0.06] hover:text-foreground"
            >
              <RotateCcw className="size-3" />
              Retry
            </button>
          )}
          {message.usage && (
            <span className="ml-auto opacity-0 transition-opacity group-hover:opacity-100">
              {formatCount(message.usage.inputTokens)} in · {formatCount(message.usage.outputTokens)} out
            </span>
          )}
        </div>
      )}
    </div>
  );
}

/** The conversation, scrolled to the end while the reader is at the end. */
export function MessageList({
  messages,
  models,
  onRetry,
  empty,
}: {
  messages: Message[];
  models: ModelDescriptor[];
  onRetry: (message: Message) => void;
  empty: React.ReactNode;
}) {
  const scroller = useRef<HTMLDivElement>(null);
  const atEnd = useRef(true);
  const lastId = messages[messages.length - 1]?.id;

  const onScroll = () => {
    const el = scroller.current;
    if (el) atEnd.current = el.scrollHeight - el.scrollTop - el.clientHeight < 48;
  };

  useLayoutEffect(() => {
    const el = scroller.current;
    if (el && atEnd.current) el.scrollTop = el.scrollHeight;
  });

  // A new message (sent or switched conversation) always scrolls to the end.
  useEffect(() => {
    atEnd.current = true;
    const el = scroller.current;
    if (el) el.scrollTop = el.scrollHeight;
  }, [lastId]);

  return (
    <div ref={scroller} onScroll={onScroll} className="min-h-0 flex-1 overflow-y-auto">
      {messages.length === 0 ? (
        empty
      ) : (
        <div className="mx-auto flex max-w-3xl flex-col gap-6 px-4 py-6">
          {messages.map((m, i) =>
            m.role === "user" ? (
              <UserMessage key={m.id} message={m} />
            ) : (
              <AssistantMessage
                key={m.id}
                message={m}
                model={m.model ? models.find((d) => sameModel(d, m.model!)) : undefined}
                isLast={i === messages.length - 1}
                onRetry={() => onRetry(m)}
              />
            ),
          )}
        </div>
      )}
    </div>
  );
}

export function EmptyHint({ title, children, className }: { title: string; children?: React.ReactNode; className?: string }) {
  return (
    <div className={cn("flex h-full flex-col items-center justify-center px-8 text-center", className)}>
      <p className="mb-1 text-sm font-medium">{title}</p>
      {children && <div className="max-w-sm text-xs leading-relaxed text-muted-foreground">{children}</div>}
    </div>
  );
}

