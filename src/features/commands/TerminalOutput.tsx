import { useEffect, useRef, useState } from "react";
import type { OutputChunk } from "@/core/exec/types";
import { cn } from "@/lib/utils";

/** Read-only terminal view. Output arrives already stripped of ANSI codes and redacted. */
export function TerminalOutput({
  chunks,
  live,
  truncated,
  emptyText,
}: {
  chunks: OutputChunk[] | undefined;
  live: boolean;
  truncated: boolean;
  emptyText: string;
}) {
  const ref = useRef<HTMLPreElement>(null);
  const [stick, setStick] = useState(true);

  // Follow new output while the user is at the bottom.
  useEffect(() => {
    const el = ref.current;
    if (el && stick) el.scrollTop = el.scrollHeight;
  });

  if (chunks === undefined && !live) {
    return <div className="flex h-full items-center justify-center text-xs text-subtle-foreground">Loading output…</div>;
  }

  return (
    <pre
      ref={ref}
      aria-label="Command output"
      aria-live={live ? "polite" : undefined}
      onScroll={(e) => {
        const el = e.currentTarget;
        setStick(el.scrollHeight - el.scrollTop - el.clientHeight < 24);
      }}
      className="selectable h-full overflow-auto bg-canvas px-4 py-3 font-mono text-xs leading-[1.55] whitespace-pre-wrap break-words"
    >
      {truncated && (
        <span className="mb-2 block text-subtle-foreground italic">Earlier output was trimmed (only the last 512 KB are kept).{"\n"}</span>
      )}
      {(chunks ?? []).length === 0 && !live && <span className="text-subtle-foreground italic">{emptyText}</span>}
      {(chunks ?? []).map((c, i) => (
        <span
          // biome-ignore lint/suspicious/noArrayIndexKey: chunks are append-only
          key={i}
          className={cn(c.stream === "stderr" && "text-destructive/90", c.stream === "system" && "text-subtle-foreground italic")}
        >
          {c.stream === "system" && i > 0 && !chunks?.[i - 1]?.text.endsWith("\n") ? `\n${c.text}` : c.text}
        </span>
      ))}
      {live && <span className="ml-px inline-block h-3.5 w-1.5 translate-y-0.5 animate-pulse bg-primary/70" aria-hidden />}
    </pre>
  );
}
