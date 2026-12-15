import { AlertTriangle, ChevronRight, File, Pencil, RotateCcw, Scissors } from "lucide-react";
import { useEffect, useLayoutEffect, useRef, useState } from "react";
import { Button } from "@/components/ui/button";
import type { Message } from "@/core/conversations/types";
import type { ModelDescriptor } from "@/core/models/types";
import { sameModel } from "@/core/models/types";
import { cn } from "@/lib/utils";
import { formatSize } from "./Composer";
import { CopyButton, Markdown } from "./Markdown";

function formatCount(n: number) {
  return n >= 10_000 ? `${Math.round(n / 1000)}K` : n >= 1000 ? `${(n / 1000).toFixed(1)}K` : String(n);
}

/** Inline editor for one of the user's earlier messages. */
function EditMessage({
  message,
  later,
  onSave,
  onCancel,
}: {
  message: Message;
  later: number;
  onSave: (text: string) => Promise<boolean>;
  onCancel: () => void;
}) {
  const [text, setText] = useState(message.content);
  const [saving, setSaving] = useState(false);
  const area = useRef<HTMLTextAreaElement>(null);
  useLayoutEffect(() => {
    const el = area.current;
    if (!el) return;
    el.style.height = "auto";
    el.style.height = `${Math.min(el.scrollHeight, 320)}px`;
  }, [text]);
  useEffect(() => {
    const el = area.current;
    el?.focus();
    el?.setSelectionRange(el.value.length, el.value.length);
  }, []);
  const canSave = !saving && (text.trim() !== "" || message.attachments.length > 0) && text.trim() !== message.content.trim();
  const save = async () => {
    if (!canSave) return;
    setSaving(true);
    if (!(await onSave(text))) setSaving(false);
  };
  return (
    <div className="anim-pop w-full max-w-[85%] rounded-lg border border-ring bg-raised p-2">
      <textarea
        ref={area}
        value={text}
        rows={1}
        aria-label="Edit message"
        onChange={(e) => setText(e.target.value)}
        onKeyDown={(e) => {
          if (e.key === "Escape") onCancel();
          if (e.key === "Enter" && !e.shiftKey && !e.nativeEvent.isComposing) {
            e.preventDefault();
            void save();
          }
        }}
        className="block w-full resize-none bg-transparent px-1 py-0.5 text-[13.5px] leading-relaxed outline-none"
      />
      <div className="mt-2 flex items-center gap-2">
        <p className="min-w-0 flex-1 text-[11px] text-subtle-foreground">
          {later > 0
            ? `Sending removes the ${later} message${later === 1 ? "" : "s"} after this one.`
            : "Sends the changed message and asks again."}
        </p>
        <Button size="sm" variant="ghost" onClick={onCancel}>
          Cancel
        </Button>
        <Button size="sm" variant="primary" disabled={!canSave} onClick={() => void save()}>
          Send
        </Button>
      </div>
    </div>
  );
}

function UserMessage({
  message,
  later,
  canEdit,
  onEdit,
}: {
  message: Message;
  later: number;
  canEdit: boolean;
  onEdit: (text: string) => Promise<boolean>;
}) {
  const [editing, setEditing] = useState(false);
  if (editing) {
    return (
      <div className="flex flex-col items-end">
        <EditMessage
          message={message}
          later={later}
          onCancel={() => setEditing(false)}
          onSave={async (text) => {
            const ok = await onEdit(text);
            if (ok) setEditing(false);
            return ok;
          }}
        />
      </div>
    );
  }
  return (
    <div className="anim-rise group flex flex-col items-end gap-1.5">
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
      <div className="flex items-center gap-1 opacity-0 transition-opacity group-hover:opacity-100 focus-within:opacity-100">
        {message.content && <CopyButton text={message.content} />}
        {canEdit && (
          <button
            type="button"
            onClick={() => setEditing(true)}
            className="inline-flex items-center gap-1 rounded-sm px-1.5 py-0.5 text-[11px] text-subtle-foreground hover:bg-white/[0.06] hover:text-foreground"
          >
            <Pencil className="size-3" />
            Edit
          </button>
        )}
      </div>
    </div>
  );
}

function errorHint(message: Message): string | null {
  const e = message.error;
  if (!e) return null;
  switch (e.kind) {
    case "auth":
      return "Check this provider's API key in Providers.";
    case "rate-limit":
      return e.retryAfterMs ? `The provider asks to wait about ${Math.ceil(e.retryAfterMs / 1000)} s before retrying.` : "Wait a moment, then retry.";
    case "network":
      return message.content ? null : "Check your connection, then retry.";
    case "server":
      return "This is on the provider's side; retrying often works.";
    default:
      return null;
  }
}

function StatusNote({ message, onOpenProviders }: { message: Message; onOpenProviders: () => void }) {
  if (message.status === "error") {
    const hint = errorHint(message);
    return (
      <div role="alert" className="anim-pop mt-2 flex items-start gap-2 rounded-md border border-destructive/40 bg-destructive/[0.06] px-3 py-2 text-xs">
        <AlertTriangle className="mt-px size-3.5 shrink-0 text-destructive" />
        <div className="min-w-0 flex-1 break-words">
          <p>{message.error?.message ?? "The answer failed."}</p>
          {hint && <p className="mt-1 text-muted-foreground">{hint}</p>}
        </div>
        {message.error?.kind === "auth" && (
          <Button size="sm" variant="secondary" onClick={onOpenProviders}>
            Open Providers
          </Button>
        )}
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
  onOpenProviders,
}: {
  message: Message;
  model: ModelDescriptor | undefined;
  isLast: boolean;
  onRetry: () => void;
  onOpenProviders: () => void;
}) {
  const failed = message.status === "error" || message.status === "cancelled";
  const streaming = message.status === "streaming";
  const waiting = streaming && !message.content && !message.reasoning;
  return (
    <div className="anim-rise group">
      <div className="mb-1 text-[11px] text-subtle-foreground">{model?.displayName ?? message.model?.modelId ?? "Model"}</div>
      {!!message.contextOmitted && (
        <p className="mb-2 flex items-center gap-1.5 text-[11px] text-subtle-foreground">
          <Scissors className="size-3 shrink-0" />
          {message.contextOmitted} earlier message{message.contextOmitted === 1 ? " wasn't" : "s weren't"} sent with this request: they
          didn't fit in the model's context window.
        </p>
      )}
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
      <StatusNote message={message} onOpenProviders={onOpenProviders} />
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
              {failed ? "Retry" : "Regenerate"}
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
  onEdit,
  onOpenProviders,
  empty,
}: {
  messages: Message[];
  models: ModelDescriptor[];
  onRetry: (message: Message) => void;
  onEdit: (message: Message, text: string) => Promise<boolean>;
  onOpenProviders: () => void;
  empty: React.ReactNode;
}) {
  const busy = messages.some((m) => m.status === "streaming");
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
              <UserMessage
                key={m.id}
                message={m}
                later={messages.length - i - 1}
                canEdit={!busy}
                onEdit={(text) => onEdit(m, text)}
              />
            ) : (
              <AssistantMessage
                key={m.id}
                message={m}
                model={m.model ? models.find((d) => sameModel(d, m.model!)) : undefined}
                isLast={i === messages.length - 1}
                onRetry={() => onRetry(m)}
                onOpenProviders={onOpenProviders}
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

