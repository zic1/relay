import { ArrowUp, ChevronRight, File, FileWarning, Folder, Paperclip, Square, X } from "lucide-react";
import { useEffect, useRef, useState } from "react";
import { Button } from "@/components/ui/button";
import { ipc } from "@/core/ipc/client";
import { errorMessage } from "@/core/ipc/errors";
import type { FileEntry, WorkspaceId, WorkspacePath } from "@/core/workspace/types";
import { cn } from "@/lib/utils";

/** Names of files that usually hold secrets. Attaching one is allowed but flagged. */
const SECRET_FILE =
  /(^|\/)(\.env(\.[^/]*)?|[^/]*\.(pem|key|p12|pfx|keystore|jks)|id_(rsa|dsa|ecdsa|ed25519)|credentials(\.json)?|\.npmrc|\.pypirc|\.netrc|secrets?\.[^/]+)$/i;

export function looksSecret(path: string) {
  return SECRET_FILE.test(path);
}

const MAX_ATTACHMENTS = 20;

/** Browses the workspace (through the scoped file commands) to pick files to attach. */
function AttachPicker({
  workspaceId,
  selected,
  onToggle,
  onClose,
}: {
  workspaceId: WorkspaceId;
  selected: WorkspacePath[];
  onToggle: (path: WorkspacePath) => void;
  onClose: () => void;
}) {
  const [dir, setDir] = useState("");
  const [entries, setEntries] = useState<FileEntry[] | null>(null);
  const [filter, setFilter] = useState("");
  const [error, setError] = useState<string | null>(null);
  const ref = useRef<HTMLDivElement>(null);

  useEffect(() => {
    let cancelled = false;
    setEntries(null);
    setFilter("");
    ipc.files
      .listDir(workspaceId, dir as WorkspacePath)
      .then((list) => !cancelled && setEntries(list))
      .catch((err) => !cancelled && setError(errorMessage(err)));
    return () => {
      cancelled = true;
    };
  }, [workspaceId, dir]);

  useEffect(() => {
    const onDown = (e: MouseEvent) => {
      if (ref.current && !ref.current.contains(e.target as Node)) onClose();
    };
    const onKey = (e: KeyboardEvent) => e.key === "Escape" && onClose();
    document.addEventListener("mousedown", onDown);
    document.addEventListener("keydown", onKey);
    return () => {
      document.removeEventListener("mousedown", onDown);
      document.removeEventListener("keydown", onKey);
    };
  }, [onClose]);

  const crumbs = dir ? dir.split("/") : [];
  const shown = (entries ?? [])
    .filter((e) => e.kind === "directory" || e.kind === "file")
    .filter((e) => e.name.toLowerCase().includes(filter.toLowerCase()))
    .sort((a, b) => (a.kind === b.kind ? a.name.localeCompare(b.name) : a.kind === "directory" ? -1 : 1));

  return (
    <div
      ref={ref}
      role="dialog"
      aria-label="Attach files"
      className="anim-pop absolute bottom-full left-0 z-20 mb-2 flex max-h-80 w-96 origin-bottom-left flex-col overflow-hidden rounded-md border border-border-strong bg-popover shadow-xl"
    >
      <div className="flex flex-wrap items-center gap-0.5 border-b px-2 py-1.5 text-xs">
        <button type="button" className="rounded-sm px-1 text-muted-foreground hover:text-foreground" onClick={() => setDir("")}>
          Workspace
        </button>
        {crumbs.map((c, i) => (
          <span key={i} className="flex items-center gap-0.5">
            <ChevronRight className="size-3 text-subtle-foreground" />
            <button
              type="button"
              className="rounded-sm px-1 text-muted-foreground hover:text-foreground"
              onClick={() => setDir(crumbs.slice(0, i + 1).join("/"))}
            >
              {c}
            </button>
          </span>
        ))}
      </div>
      <input
        autoFocus
        value={filter}
        onChange={(e) => setFilter(e.target.value)}
        placeholder="Filter this folder"
        className="border-b bg-transparent px-2.5 py-1.5 text-xs outline-none placeholder:text-subtle-foreground"
      />
      <ul className="min-h-0 flex-1 overflow-auto py-1">
        {error && <li className="px-2.5 py-1 text-xs text-destructive">{error}</li>}
        {!entries && !error && <li className="px-2.5 py-1 text-xs text-subtle-foreground">Loading…</li>}
        {entries && shown.length === 0 && <li className="px-2.5 py-1 text-xs text-subtle-foreground">Nothing here.</li>}
        {shown.map((e) => {
          const checked = selected.includes(e.path);
          return (
            <li key={e.path}>
              <button
                type="button"
                className={cn(
                  "flex w-full items-center gap-2 px-2.5 py-1 text-left text-xs hover:bg-white/[0.05]",
                  e.ignored && "opacity-55",
                  checked && "text-primary",
                )}
                onClick={() => (e.kind === "directory" ? setDir(e.path) : onToggle(e.path))}
              >
                {e.kind === "directory" ? (
                  <Folder className="size-3.5 shrink-0 text-subtle-foreground" />
                ) : (
                  <File className="size-3.5 shrink-0 text-subtle-foreground" />
                )}
                <span className="min-w-0 flex-1 truncate">{e.name}</span>
                {e.kind === "file" && checked && <span className="text-[11px]">Attached</span>}
                {e.kind === "file" && e.sizeBytes != null && !checked && (
                  <span className="text-[11px] text-subtle-foreground">{formatSize(e.sizeBytes)}</span>
                )}
              </button>
            </li>
          );
        })}
      </ul>
    </div>
  );
}

export function formatSize(bytes: number) {
  if (bytes < 1024) return `${bytes} B`;
  if (bytes < 1024 * 1024) return `${Math.round(bytes / 1024)} KB`;
  return `${(bytes / 1024 / 1024).toFixed(1)} MB`;
}

export function Composer({
  workspaceId,
  disabledReason,
  destination,
  streaming,
  onSend,
  onStop,
}: {
  workspaceId: WorkspaceId;
  /** Why nothing can be sent right now (no model chosen…), or null. */
  disabledReason: string | null;
  /** Where messages go, e.g. "Anthropic · Claude Opus 5.5". */
  destination: string | null;
  streaming: boolean;
  onSend: (text: string, attachments: WorkspacePath[]) => Promise<boolean>;
  onStop: () => void;
}) {
  const [text, setText] = useState("");
  const [attachments, setAttachments] = useState<WorkspacePath[]>([]);
  const [picking, setPicking] = useState(false);
  const [sending, setSending] = useState(false);
  const areaRef = useRef<HTMLTextAreaElement>(null);

  useEffect(() => {
    const el = areaRef.current;
    if (!el) return;
    el.style.height = "auto";
    el.style.height = `${Math.min(el.scrollHeight, window.innerHeight * 0.4)}px`;
  }, [text]);

  const canSend = !disabledReason && !streaming && !sending && (text.trim() !== "" || attachments.length > 0);

  const submit = async () => {
    if (!canSend) return;
    setSending(true);
    const ok = await onSend(text, attachments);
    setSending(false);
    if (ok) {
      setText("");
      setAttachments([]);
    }
    areaRef.current?.focus();
  };

  const toggle = (path: WorkspacePath) =>
    setAttachments((list) =>
      list.includes(path) ? list.filter((p) => p !== path) : list.length >= MAX_ATTACHMENTS ? list : [...list, path],
    );

  const secret = attachments.filter(looksSecret);

  return (
    <div className="border-t bg-background px-4 pt-3 pb-3">
      <div className="mx-auto max-w-3xl">
        {attachments.length > 0 && (
          <div className="mb-2 flex flex-wrap gap-1.5">
            {attachments.map((p) => (
              <span
                key={p}
                className={cn(
                  "anim-pop flex max-w-full items-center gap-1 rounded-sm border bg-raised py-0.5 pr-0.5 pl-1.5 font-mono text-[11px]",
                  looksSecret(p) && "border-warning/50 text-warning",
                )}
              >
                {looksSecret(p) ? <FileWarning className="size-3 shrink-0" /> : <File className="size-3 shrink-0 text-subtle-foreground" />}
                <span className="truncate">{p}</span>
                <button
                  type="button"
                  aria-label={`Remove ${p}`}
                  className="rounded-sm p-0.5 text-subtle-foreground hover:bg-white/[0.08] hover:text-foreground"
                  onClick={() => toggle(p)}
                >
                  <X className="size-3" />
                </button>
              </span>
            ))}
          </div>
        )}
        {secret.length > 0 && (
          <p className="mb-2 text-xs text-warning">
            {secret.length === 1 ? `${secret[0]} looks like it may hold secrets.` : "Some attached files look like they may hold secrets."}{" "}
            Their full contents will be sent{destination ? ` to ${destination}` : ""}.
          </p>
        )}
        <div className="relative rounded-md border border-border-strong bg-raised focus-within:border-ring">
          <textarea
            ref={areaRef}
            rows={1}
            value={text}
            onChange={(e) => setText(e.target.value)}
            onKeyDown={(e) => {
              if (e.key === "Enter" && !e.shiftKey && !e.nativeEvent.isComposing) {
                e.preventDefault();
                void submit();
              }
            }}
            disabled={!!disabledReason}
            placeholder={disabledReason ?? "Ask about your project…"}
            aria-label="Message"
            className="block max-h-[40vh] min-h-[38px] w-full resize-none bg-transparent px-3 pt-2.5 pb-1 text-[13.5px] leading-relaxed outline-none placeholder:text-subtle-foreground disabled:opacity-60"
          />
          <div className="flex items-center gap-2 px-2 pb-2">
            <div className="relative">
              <Button
                variant="ghost"
                size="sm"
                disabled={!!disabledReason}
                onClick={() => setPicking((p) => !p)}
                aria-expanded={picking}
              >
                <Paperclip />
                Attach files
              </Button>
              {picking && (
                <AttachPicker
                  workspaceId={workspaceId}
                  selected={attachments}
                  onToggle={toggle}
                  onClose={() => setPicking(false)}
                />
              )}
            </div>
            <span className="min-w-0 flex-1 truncate text-[11px] text-subtle-foreground">
              {destination && !disabledReason ? `Sent to ${destination}` : ""}
            </span>
            {streaming ? (
              <Button variant="secondary" size="sm" onClick={onStop}>
                <Square className="fill-current" />
                Stop
              </Button>
            ) : (
              <Button variant="primary" size="icon" aria-label="Send" disabled={!canSend} onClick={() => void submit()}>
                <ArrowUp />
              </Button>
            )}
          </div>
        </div>
      </div>
    </div>
  );
}
