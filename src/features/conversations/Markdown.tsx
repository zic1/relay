import { Check, Copy } from "lucide-react";
import { Fragment, useMemo, useState } from "react";
import { cn } from "@/lib/utils";
import { highlight, TOKEN_CLASS } from "@/lib/highlight";

/**
 * A small Markdown renderer for model answers: fenced code, headings, lists, quotes, tables,
 * rules and inline code/bold/italic/strike/links. It builds React elements only (never HTML
 * strings), so nothing in an answer can inject markup or script. Links are shown, not
 * followed: clicking one would navigate the app window itself.
 */

type Block =
  | { type: "code"; lang: string; text: string }
  | { type: "heading"; level: number; text: string }
  | { type: "rule" }
  | { type: "quote"; blocks: Block[] }
  | { type: "list"; ordered: boolean; start: number; items: Block[][] }
  | { type: "table"; head: string[]; rows: string[][]; align: Array<"left" | "center" | "right" | null> }
  | { type: "paragraph"; text: string };

const FENCE = /^(\s{0,3})(`{3,}|~{3,})\s*([^\s`]*)/;
const HEADING = /^\s{0,3}(#{1,6})\s+(.*?)\s*#*\s*$/;
const RULE = /^\s{0,3}([-*_])(\s*\1){2,}\s*$/;
const QUOTE = /^\s{0,3}>\s?/;
const ITEM = /^(\s*)([-*+]|\d{1,9}[.)])\s+(.*)$/;
const TABLE_SEP = /^\s*\|?\s*:?-+:?\s*(\|\s*:?-+:?\s*)*\|?\s*$/;

function indentOf(line: string) {
  return line.length - line.trimStart().length;
}

function splitRow(line: string): string[] {
  let s = line.trim();
  if (s.startsWith("|")) s = s.slice(1);
  if (s.endsWith("|") && !s.endsWith("\\|")) s = s.slice(0, -1);
  return s.split(/(?<!\\)\|/).map((c) => c.trim().replace(/\\\|/g, "|"));
}

function startsBlock(line: string, next: string | undefined) {
  return (
    FENCE.test(line) ||
    HEADING.test(line) ||
    RULE.test(line) ||
    QUOTE.test(line) ||
    ITEM.test(line) ||
    (line.includes("|") && next !== undefined && TABLE_SEP.test(next))
  );
}

export function parseBlocks(lines: string[]): Block[] {
  const blocks: Block[] = [];
  let i = 0;
  while (i < lines.length) {
    const line = lines[i]!;
    if (!line.trim()) {
      i++;
      continue;
    }

    const fence = FENCE.exec(line);
    if (fence) {
      const marker = fence[2]!;
      const body: string[] = [];
      i++;
      // An unclosed fence (an answer still streaming) runs to the end.
      while (i < lines.length && !lines[i]!.trimStart().startsWith(marker)) {
        body.push(lines[i]!);
        i++;
      }
      i++;
      blocks.push({ type: "code", lang: fence[3] ?? "", text: body.join("\n") });
      continue;
    }

    const heading = HEADING.exec(line);
    if (heading) {
      blocks.push({ type: "heading", level: heading[1]!.length, text: heading[2]! });
      i++;
      continue;
    }

    if (RULE.test(line)) {
      blocks.push({ type: "rule" });
      i++;
      continue;
    }

    if (QUOTE.test(line)) {
      const body: string[] = [];
      while (i < lines.length && lines[i]!.trim() && QUOTE.test(lines[i]!)) {
        body.push(lines[i]!.replace(QUOTE, ""));
        i++;
      }
      blocks.push({ type: "quote", blocks: parseBlocks(body) });
      continue;
    }

    const item = ITEM.exec(line);
    if (item) {
      const base = item[1]!.length;
      const ordered = /\d/.test(item[2]!);
      const items: string[][] = [];
      while (i < lines.length) {
        const l = lines[i]!;
        const m = ITEM.exec(l);
        if (m && m[1]!.length === base && /\d/.test(m[2]!) === ordered) {
          items.push([m[3]!]);
          i++;
          continue;
        }
        if (!l.trim()) {
          // A blank line continues the list only if more of it follows.
          const next = lines[i + 1];
          if (next !== undefined && (indentOf(next) > base || (ITEM.exec(next)?.[1]?.length ?? -1) === base)) {
            items[items.length - 1]!.push("");
            i++;
            continue;
          }
          break;
        }
        if (indentOf(l) > base) {
          items[items.length - 1]!.push(l.slice(Math.min(indentOf(l), base + 2)));
          i++;
          continue;
        }
        break;
      }
      blocks.push({
        type: "list",
        ordered,
        start: ordered ? Number.parseInt(item[2]!, 10) : 1,
        items: items.map((body) => parseBlocks(body)),
      });
      continue;
    }

    if (line.includes("|") && i + 1 < lines.length && TABLE_SEP.test(lines[i + 1]!)) {
      const head = splitRow(line);
      const align = splitRow(lines[i + 1]!).map((c) =>
        c.startsWith(":") && c.endsWith(":") ? "center" : c.endsWith(":") ? "right" : c.startsWith(":") ? "left" : null,
      );
      const rows: string[][] = [];
      i += 2;
      while (i < lines.length && lines[i]!.trim() && lines[i]!.includes("|")) {
        rows.push(splitRow(lines[i]!));
        i++;
      }
      blocks.push({ type: "table", head, rows, align });
      continue;
    }

    const para: string[] = [line.trim()];
    i++;
    while (i < lines.length && lines[i]!.trim() && !startsBlock(lines[i]!, lines[i + 1])) {
      para.push(lines[i]!.trim());
      i++;
    }
    blocks.push({ type: "paragraph", text: para.join("\n") });
  }
  return blocks;
}

// ── Inline ──────────────────────────────────────────────────────────────────

const INLINE: Array<{ kind: "code" | "link" | "bold" | "strike" | "italic"; re: RegExp }> = [
  { kind: "code", re: /(`+)([^`]|[^`][\s\S]*?[^`])\1(?!`)/ },
  { kind: "link", re: /\[([^\]\n]+)\]\(([^)\s]+)(?:\s+"[^"]*")?\)/ },
  { kind: "bold", re: /\*\*(?=\S)([\s\S]*?\S)\*\*|__(?=\S)([\s\S]*?\S)__/ },
  { kind: "strike", re: /~~(?=\S)([\s\S]*?\S)~~/ },
  { kind: "italic", re: /\*(?=[^\s*])([\s\S]*?[^\s*])\*|(?<![\w])_(?=[^\s_])([\s\S]*?[^\s_])_(?![\w])/ },
];

function textWithBreaks(text: string, key: string) {
  const parts = text.split("\n");
  return parts.map((part, i) => (
    <Fragment key={`${key}-${i}`}>
      {part}
      {i < parts.length - 1 && <br />}
    </Fragment>
  ));
}

export function renderInline(text: string, key = "i"): React.ReactNode[] {
  let best: { kind: (typeof INLINE)[number]["kind"]; match: RegExpExecArray } | null = null;
  for (const { kind, re } of INLINE) {
    const match = re.exec(text);
    if (match && (!best || match.index < best.match.index)) best = { kind, match };
  }
  if (!best) return textWithBreaks(text, key);
  const { kind, match } = best;
  const before = text.slice(0, match.index);
  const after = text.slice(match.index + match[0].length);
  let node: React.ReactNode;
  switch (kind) {
    case "code":
      node = (
        <code key={key} className="rounded-sm bg-white/[0.07] px-1 py-px font-mono text-[0.9em]">
          {match[2]!.trim() || match[2]}
        </code>
      );
      break;
    case "link":
      node = (
        <span key={key} className="text-primary underline decoration-primary/40 underline-offset-2" title={match[2]}>
          {renderInline(match[1]!, `${key}l`)}
        </span>
      );
      break;
    case "bold":
      node = (
        <strong key={key} className="font-semibold text-foreground">
          {renderInline(match[1] ?? match[2]!, `${key}b`)}
        </strong>
      );
      break;
    case "strike":
      node = <s key={key}>{renderInline(match[1]!, `${key}s`)}</s>;
      break;
    case "italic":
      node = <em key={key}>{renderInline(match[1] ?? match[2]!, `${key}e`)}</em>;
      break;
  }
  return [...textWithBreaks(before, `${key}a`), node, ...renderInline(after, `${key}n`)];
}

// ── Rendering ───────────────────────────────────────────────────────────────

export function CopyButton({ text, label = "Copy", className }: { text: string; label?: string; className?: string }) {
  const [copied, setCopied] = useState(false);
  return (
    <button
      type="button"
      className={cn(
        "inline-flex items-center gap-1 rounded-sm px-1.5 py-0.5 text-[11px] text-subtle-foreground hover:bg-white/[0.06] hover:text-foreground",
        className,
      )}
      onClick={() => {
        void navigator.clipboard.writeText(text).then(() => {
          setCopied(true);
          setTimeout(() => setCopied(false), 1200);
        });
      }}
    >
      {copied ? <Check className="size-3" /> : <Copy className="size-3" />}
      {copied ? "Copied" : label}
    </button>
  );
}

function CodeBlock({ lang, text }: { lang: string; text: string }) {
  const tokens = useMemo(() => highlight(lang, text), [lang, text]);
  return (
    <div className="my-3 overflow-hidden rounded-md border bg-canvas">
      <div className="flex h-7 items-center justify-between border-b px-2.5">
        <span className="font-mono text-[11px] text-subtle-foreground">{lang || "text"}</span>
        <CopyButton text={text} />
      </div>
      <pre className="overflow-x-auto px-3 py-2.5 font-mono text-[12.5px] leading-relaxed">
        <code>
          {tokens.map((t, i) =>
            t.kind === "plain" ? (
              <Fragment key={i}>{t.text}</Fragment>
            ) : (
              <span key={i} className={TOKEN_CLASS[t.kind]}>
                {t.text}
              </span>
            ),
          )}
        </code>
      </pre>
    </div>
  );
}

const HEADING_CLASS = ["", "text-lg", "text-base", "text-[15px]", "text-sm", "text-sm", "text-sm"];

function BlockView({ block, k }: { block: Block; k: string }) {
  switch (block.type) {
    case "code":
      return <CodeBlock lang={block.lang} text={block.text} />;
    case "heading":
      return (
        <p role="heading" aria-level={block.level} className={cn("mt-4 mb-2 font-semibold tracking-tight first:mt-0", HEADING_CLASS[block.level])}>
          {renderInline(block.text, k)}
        </p>
      );
    case "rule":
      return <hr className="my-4 border-border-strong" />;
    case "quote":
      return (
        <blockquote className="my-3 border-l-2 border-border-strong pl-3 text-muted-foreground">
          <Blocks blocks={block.blocks} k={k} />
        </blockquote>
      );
    case "list": {
      const Tag = block.ordered ? "ol" : "ul";
      return (
        <Tag
          start={block.ordered ? block.start : undefined}
          className={cn("my-2 space-y-1 pl-5", block.ordered ? "list-decimal" : "list-disc", "marker:text-subtle-foreground")}
        >
          {block.items.map((item, i) => (
            <li key={i} className="pl-0.5 [&>p]:my-0">
              <Blocks blocks={item} k={`${k}-${i}`} />
            </li>
          ))}
        </Tag>
      );
    }
    case "table":
      return (
        <div className="my-3 overflow-x-auto">
          <table className="w-full border-collapse text-[13px]">
            <thead>
              <tr>
                {block.head.map((cell, i) => (
                  <th key={i} className="border-b border-border-strong px-2.5 py-1.5 text-left font-medium" style={{ textAlign: block.align[i] ?? undefined }}>
                    {renderInline(cell, `${k}h${i}`)}
                  </th>
                ))}
              </tr>
            </thead>
            <tbody>
              {block.rows.map((row, r) => (
                <tr key={r} className="border-b last:border-0">
                  {block.head.map((_, c) => (
                    <td key={c} className="px-2.5 py-1.5 align-top" style={{ textAlign: block.align[c] ?? undefined }}>
                      {renderInline(row[c] ?? "", `${k}r${r}c${c}`)}
                    </td>
                  ))}
                </tr>
              ))}
            </tbody>
          </table>
        </div>
      );
    case "paragraph":
      return <p className="my-2 first:mt-0 last:mb-0">{renderInline(block.text, k)}</p>;
  }
}

function Blocks({ blocks, k }: { blocks: Block[]; k: string }) {
  return (
    <>
      {blocks.map((b, i) => (
        <BlockView key={i} block={b} k={`${k}.${i}`} />
      ))}
    </>
  );
}

export function Markdown({ text, className }: { text: string; className?: string }) {
  const blocks = parseBlocks(text.replace(/\r\n?/g, "\n").split("\n"));
  return (
    <div className={cn("text-[13.5px] leading-relaxed break-words", className)}>
      <Blocks blocks={blocks} k="m" />
    </div>
  );
}
