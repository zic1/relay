import { useAppearance } from "@/features/settings/AppearanceProvider";
import { Fragment, useCallback, useImperativeHandle, useLayoutEffect, useMemo, useRef } from "react";
import { highlight, TOKEN_CLASS } from "@/lib/highlight";
import { cn } from "@/lib/utils";

/** Highlighting re-runs on every keystroke; beyond this a file is edited as plain text. */
const MAX_HIGHLIGHT_CHARS = 200_000;
/** Line height for a code font size, in whole pixels so the gutter and text stay aligned. */
function lineHeightFor(fontSize: number): number {
  return Math.round(fontSize * 1.6);
}
const PAD_Y = 12;

export interface CodeEditorHandle {
  focus: () => void;
}

interface CodeEditorProps {
  value: string;
  onChange: (value: string) => void;
  /** Grammar key from `languageForPath`; "" for plain text. */
  language: string;
  label: string;
  onSave: () => void;
  onCursor: (line: number, column: number) => void;
  ref?: React.Ref<CodeEditorHandle>;
}

/** Leading spaces/tabs of the line that contains `index`. */
function lineAt(text: string, index: number) {
  const start = text.lastIndexOf("\n", index - 1) + 1;
  const endRaw = text.indexOf("\n", index);
  const end = endRaw === -1 ? text.length : endRaw;
  return { start, end, line: text.slice(start, end) };
}

function indentUnitOf(text: string) {
  return /\n\t/.test(text) ? "\t" : "  ";
}

/**
 * Replaces the selection through the browser's editing command so the change joins the
 * textarea's own undo history (Ctrl+Z / Ctrl+Y keep working). Falls back to setRangeText.
 */
function insertText(el: HTMLTextAreaElement, text: string) {
  el.focus();
  if (!document.execCommand("insertText", false, text)) {
    el.setRangeText(text, el.selectionStart, el.selectionEnd, "end");
    el.dispatchEvent(new Event("input", { bubbles: true }));
  }
}

/**
 * A dependable code editor without an editor library: a native textarea for editing (so
 * selection, IME, undo and every platform shortcut behave normally) over a highlighted copy of
 * the same text, with a line-number gutter. Both layers share one font and box, and the outer
 * element scrolls them together.
 */
export function CodeEditor({ value, onChange, language, label, onSave, onCursor, ref }: CodeEditorProps) {
  const { appearance } = useAppearance();
  const LINE_HEIGHT = lineHeightFor(appearance.codeFontSize);
  const area = useRef<HTMLTextAreaElement>(null);
  const scroller = useRef<HTMLDivElement>(null);
  const charWidth = useRef(7.5);

  useImperativeHandle(ref, () => ({ focus: () => area.current?.focus() }), []);

  const tokens = useMemo(() => highlight(language, value, MAX_HIGHLIGHT_CHARS), [language, value]);
  const lineCount = useMemo(() => {
    let n = 1;
    for (let i = value.indexOf("\n"); i !== -1; i = value.indexOf("\n", i + 1)) n += 1;
    return n;
  }, [value]);
  const gutter = useMemo(() => Array.from({ length: lineCount }, (_, i) => i + 1).join("\n"), [lineCount]);

  // Measure the monospace advance once, for keeping the caret in view horizontally.
  useLayoutEffect(() => {
    const el = area.current;
    if (!el) return;
    const ctx = document.createElement("canvas").getContext("2d");
    if (!ctx) return;
    ctx.font = getComputedStyle(el).font;
    charWidth.current = ctx.measureText("0".repeat(100)).width / 100 || 7.5;
  }, [appearance.codeFontSize]);

  /** The textarea never scrolls itself (it is as big as its text), so follow the caret here. */
  const reveal = useCallback(() => {
    const el = area.current;
    const box = scroller.current;
    if (!el || !box) return;
    const pos = el.selectionDirection === "backward" ? el.selectionStart : el.selectionEnd;
    const before = el.value.slice(0, pos);
    const line = before.split("\n").length - 1;
    const column = pos - (before.lastIndexOf("\n") + 1);
    onCursor(line + 1, column + 1);
    const top = PAD_Y + line * LINE_HEIGHT;
    if (top < box.scrollTop) box.scrollTop = top - PAD_Y;
    else if (top + LINE_HEIGHT > box.scrollTop + box.clientHeight) box.scrollTop = top + LINE_HEIGHT + PAD_Y - box.clientHeight;
    const gutterWidth = el.offsetLeft;
    const left = gutterWidth + 12 + column * charWidth.current;
    const visibleLeft = box.scrollLeft + gutterWidth + 8;
    if (left < visibleLeft) box.scrollLeft = Math.max(0, left - gutterWidth - 40);
    else if (left + 16 > box.scrollLeft + box.clientWidth) box.scrollLeft = left + 48 - box.clientWidth;
  }, [onCursor, LINE_HEIGHT]);

  const onKeyDown = (e: React.KeyboardEvent<HTMLTextAreaElement>) => {
    const el = e.currentTarget;
    const mod = e.ctrlKey || e.metaKey;
    if (mod && !e.altKey && e.key.toLowerCase() === "s") {
      e.preventDefault();
      onSave();
      return;
    }
    if (e.nativeEvent.isComposing) return;
    const text = el.value;
    const { selectionStart: s, selectionEnd: end } = el;
    const unit = indentUnitOf(text);

    if (e.key === "Tab" && !mod && !e.altKey) {
      e.preventDefault();
      const multiLine = text.slice(s, end).includes("\n");
      if (!multiLine && !e.shiftKey) {
        insertText(el, unit);
        return;
      }
      // Indent or outdent every selected line, as one undoable edit.
      const first = lineAt(text, s).start;
      const lastEnd = lineAt(text, Math.max(s, end - (end > s && text[end - 1] === "\n" ? 1 : 0))).end;
      const lines = text.slice(first, lastEnd).split("\n");
      const changed = lines.map((l) => {
        if (!e.shiftKey) return l.length ? unit + l : l;
        if (l.startsWith("\t")) return l.slice(1);
        return l.replace(new RegExp(`^ {1,${unit === "\t" ? 4 : unit.length}}`), "");
      });
      el.setSelectionRange(first, lastEnd);
      const block = changed.join("\n");
      insertText(el, block);
      el.setSelectionRange(first, first + block.length);
      return;
    }

    if (e.key === "Enter" && !mod && !e.altKey && !e.shiftKey) {
      // Keep the current line's indentation, one level deeper after an opening bracket or ":".
      const { start } = lineAt(text, s);
      const before = text.slice(start, s);
      const indent = before.match(/^[\t ]*/)?.[0] ?? "";
      const opens = /[{([]\s*$|:\s*$/.test(before);
      const closesNext = /^\s*[})\]]/.test(text.slice(end));
      e.preventDefault();
      if (opens && closesNext) {
        insertText(el, `\n${indent}${unit}\n${indent}`);
        const caret = s + 1 + indent.length + unit.length;
        el.setSelectionRange(caret, caret);
      } else {
        insertText(el, `\n${indent}${opens ? unit : ""}`);
      }
      reveal();
      return;
    }

    if (e.key === "Backspace" && s === end && s > 0) {
      // Delete one indentation level of spaces at once.
      const { start } = lineAt(text, s);
      const before = text.slice(start, s);
      if (unit !== "\t" && before.length > 0 && /^ +$/.test(before)) {
        e.preventDefault();
        const remove = before.length % unit.length || unit.length;
        el.setSelectionRange(s - remove, s);
        insertText(el, "");
      }
    }
  };

  return (
    <div ref={scroller} className="relative h-full overflow-auto bg-background">
      <div className="flex min-h-full w-max min-w-full font-mono text-[length:var(--code-font-size,13px)] [font-variant-ligatures:none] [tab-size:4]" style={{ lineHeight: `${LINE_HEIGHT}px` }}>
        <pre
          aria-hidden
          className="sticky left-0 z-10 m-0 shrink-0 bg-background pr-3 pl-4 text-right text-subtle-foreground/70 select-none"
          style={{ paddingTop: PAD_Y, paddingBottom: PAD_Y, minWidth: `${String(lineCount).length + 3}ch` }}
        >
          {gutter}
        </pre>
        <div className="relative min-w-0 flex-1">
          <pre aria-hidden className="m-0 pr-8 pl-3 whitespace-pre text-foreground" style={{ paddingTop: PAD_Y, paddingBottom: PAD_Y }}>
            {tokens.map((t, i) =>
              t.kind === "plain" ? (
                // biome-ignore lint/suspicious/noArrayIndexKey: tokens are rebuilt from the text each render
                <Fragment key={i}>{t.text}</Fragment>
              ) : (
                // biome-ignore lint/suspicious/noArrayIndexKey: as above
                <span key={i} className={TOKEN_CLASS[t.kind]}>
                  {t.text}
                </span>
              ),
            )}
            {/* Gives a trailing empty line its height, matching the textarea. */}{" "}
          </pre>
          <textarea
            ref={area}
            aria-label={label}
            value={value}
            onChange={(e) => onChange(e.target.value)}
            onKeyDown={onKeyDown}
            onKeyUp={reveal}
            onClick={reveal}
            onSelect={reveal}
            spellCheck={false}
            autoCapitalize="off"
            autoCorrect="off"
            autoComplete="off"
            wrap="off"
            className={cn(
              "absolute inset-0 block h-full w-full resize-none overflow-hidden bg-transparent pr-8 pl-3 whitespace-pre outline-none",
              "text-transparent caret-foreground selection:bg-primary/30",
            )}
            style={{ paddingTop: PAD_Y, paddingBottom: PAD_Y, font: "inherit", lineHeight: "inherit" }}
          />
        </div>
      </div>
    </div>
  );
}
