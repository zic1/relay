import { useMemo } from "react";
import type { DiffLine, FileDiff, Hunk } from "@/core/review/types";
import { highlight, languageForPath, TOKEN_CLASS } from "@/lib/highlight";
import { cn } from "@/lib/utils";

export type DiffMode = "unified" | "split";

/** Longest line that is highlighted; longer ones show as plain text. */
const MAX_LINE_HIGHLIGHT = 2_000;

function Code({ lang, line }: { lang: string; line: DiffLine | null }) {
  if (!line) return null;
  const tokens = highlight(lang, line.text, MAX_LINE_HIGHLIGHT);
  return (
    <>
      {tokens.map((t, i) => (
        <span key={i} className={TOKEN_CLASS[t.kind]}>
          {t.text}
        </span>
      ))}
      {line.noNewline && (
        <span className="ml-2 font-sans text-2xs text-subtle-foreground select-none">no newline at end</span>
      )}
    </>
  );
}

const ROW_TONE = {
  context: "",
  add: "bg-success/[0.09]",
  delete: "bg-destructive/[0.10]",
} as const;

const SIGN = { context: " ", add: "+", delete: "-" } as const;

function LineNo({ n }: { n: number | null }) {
  return (
    <td className="w-[1%] border-r border-border/60 px-2 text-right align-top whitespace-nowrap text-subtle-foreground/80 select-none tabular-nums">
      {n ?? ""}
    </td>
  );
}

function UnifiedHunk({ hunk, lang }: { hunk: Hunk; lang: string }) {
  return (
    <>
      {hunk.lines.map((line, i) => (
        <tr key={i} className={ROW_TONE[line.kind]}>
          <LineNo n={line.oldNo} />
          <LineNo n={line.newNo} />
          <td
            className={cn(
              "w-4 pl-2 align-top select-none",
              line.kind === "add" && "text-success",
              line.kind === "delete" && "text-destructive",
            )}
          >
            {SIGN[line.kind]}
          </td>
          <td className="pr-4 align-top whitespace-pre">
            <Code lang={lang} line={line} />
          </td>
        </tr>
      ))}
    </>
  );
}

type SplitRow = { left: DiffLine | null; right: DiffLine | null };

/** Context lines sit on both sides; a run of removals and additions is paired line by line. */
export function splitRows(lines: DiffLine[]): SplitRow[] {
  const rows: SplitRow[] = [];
  let dels: DiffLine[] = [];
  let adds: DiffLine[] = [];
  const flush = () => {
    for (let k = 0; k < Math.max(dels.length, adds.length); k++) {
      rows.push({ left: dels[k] ?? null, right: adds[k] ?? null });
    }
    dels = [];
    adds = [];
  };
  for (const line of lines) {
    if (line.kind === "context") {
      flush();
      rows.push({ left: line, right: line });
    } else if (line.kind === "delete") {
      // A removal after additions starts a new run.
      if (adds.length > 0) flush();
      dels.push(line);
    } else {
      adds.push(line);
    }
  }
  flush();
  return rows;
}

function SplitSide({ line, lang, side }: { line: DiffLine | null; lang: string; side: "left" | "right" }) {
  return (
    <>
      <LineNo n={side === "left" ? (line?.oldNo ?? null) : (line?.newNo ?? null)} />
      <td
        className={cn(
          "w-1/2 max-w-0 overflow-hidden px-2 align-top whitespace-pre",
          side === "left" && "border-r border-border/60",
          line ? ROW_TONE[line.kind] : "bg-white/[0.015]",
        )}
      >
        <Code lang={lang} line={line} />
      </td>
    </>
  );
}

function SplitHunk({ hunk, lang }: { hunk: Hunk; lang: string }) {
  const rows = useMemo(() => splitRows(hunk.lines), [hunk.lines]);
  return (
    <>
      {rows.map((row, i) => (
        <tr key={i}>
          <SplitSide line={row.left} lang={lang} side="left" />
          <SplitSide line={row.right} lang={lang} side="right" />
        </tr>
      ))}
    </>
  );
}

/**
 * One file's diff. `hunkActions` renders the buttons in each hunk's header; it is left out
 * where nothing can be done (agent change sets, conflicted files).
 */
export function DiffView({
  diff,
  mode,
  hunkActions,
}: {
  diff: FileDiff;
  mode: DiffMode;
  hunkActions?: (hunk: Hunk) => React.ReactNode;
}) {
  const lang = useMemo(() => languageForPath(diff.path), [diff.path]);

  if (diff.binary) return <DiffNote>Binary file: no text diff to show.</DiffNote>;
  if (diff.tooLarge) return <DiffNote>This diff is too large to show.</DiffNote>;
  if (diff.hunks.length === 0) return <DiffNote>No changes in the text (for example, only the file mode changed).</DiffNote>;

  return (
    <table className="w-full border-collapse font-mono text-[length:var(--code-font-size,13px)] leading-[1.6]">
      {diff.hunks.map((hunk) => (
        <tbody key={hunk.id} className="border-b border-border/60">
          <tr className="sticky top-0 z-[1] bg-panel">
            <td colSpan={4} className="border-y border-border/60 px-2 py-0.5">
              <div className="flex items-center gap-2">
                <span className="min-w-0 flex-1 truncate text-2xs text-info/80">{hunk.header}</span>
                {hunkActions?.(hunk)}
              </div>
            </td>
          </tr>
          {mode === "unified" ? <UnifiedHunk hunk={hunk} lang={lang} /> : <SplitHunk hunk={hunk} lang={lang} />}
        </tbody>
      ))}
    </table>
  );
}

export function DiffNote({ children }: { children: React.ReactNode }) {
  return <div className="px-4 py-6 text-xs text-muted-foreground">{children}</div>;
}
