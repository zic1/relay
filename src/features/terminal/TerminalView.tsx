import { FitAddon } from "@xterm/addon-fit";
import { type ITheme, Terminal } from "@xterm/xterm";
import "@xterm/xterm/css/xterm.css";
import { useEffect, useRef } from "react";
import { useAppearance } from "@/features/settings/AppearanceProvider";
import { ipc } from "@/core/ipc/client";
import type { TerminalId, TerminalOutputEvent } from "@/core/terminal/types";

/** Colours matching Relay's graphite tokens (xterm.js needs sRGB values, not oklch). */
const THEME: ITheme = {
  background: "#141418",
  foreground: "#e6e6ea",
  cursor: "#b49cf5",
  cursorAccent: "#141418",
  selectionBackground: "rgba(180, 156, 245, 0.30)",
  black: "#1d1d22",
  red: "#f0716b",
  green: "#6fcf97",
  yellow: "#e9c46a",
  blue: "#6aa9f0",
  magenta: "#b49cf5",
  cyan: "#5ec8d6",
  white: "#cfcfd6",
  brightBlack: "#6b6b76",
  brightRed: "#ff8f8a",
  brightGreen: "#8ee0ad",
  brightYellow: "#f3d488",
  brightBlue: "#8cbff7",
  brightMagenta: "#c9b6fa",
  brightCyan: "#82dbe6",
  brightWhite: "#f4f4f7",
};

/** Same cap as Rust's MAX_INPUT_BYTES; larger pastes are sent in pieces, in order. */
const MAX_WRITE = 32 * 1024;
const IS_WINDOWS = navigator.userAgent.includes("Windows");

interface TerminalViewProps {
  id: TerminalId;
  active: boolean;
  /** The shell set the window title (often its current folder). */
  onTitle: (title: string) => void;
  onError: (message: string) => void;
}

/**
 * One interactive terminal: xterm.js draws it, Rust owns the PTY. Output arrives as numbered
 * events; on mount (or after a missed event) the view redraws from Rust's scrollback and
 * continues from its `nextSeq`, so nothing is lost or doubled. Input is sent in order.
 */
export function TerminalView({ id, active, onTitle, onError }: TerminalViewProps) {
  const host = useRef<HTMLDivElement>(null);
  const term = useRef<Terminal | null>(null);
  const fit = useRef<FitAddon | null>(null);
  const { appearance } = useAppearance();
  const fontSize = useRef(appearance.codeFontSize);
  fontSize.current = appearance.codeFontSize;
  const callbacks = useRef({ onTitle, onError });
  callbacks.current = { onTitle, onError };

  useEffect(() => {
    const el = host.current;
    if (!el) return;
    const t = new Terminal({
      fontFamily: '"JetBrains Mono Variable", "Cascadia Code", Consolas, monospace',
      fontSize: fontSize.current,
      lineHeight: 1.2,
      cursorBlink: true,
      scrollback: 10_000,
      theme: THEME,
      allowProposedApi: false,
      windowsPty: IS_WINDOWS ? { backend: "conpty" } : undefined,
    });
    const f = new FitAddon();
    t.loadAddon(f);
    t.open(el);
    term.current = t;
    fit.current = f;

    let disposed = false;
    // Input goes out one call at a time so keystrokes can't overtake each other.
    let sending: Promise<void> = Promise.resolve();
    const send = (data: string) => {
      for (let i = 0; i < data.length; i += MAX_WRITE) {
        const piece = data.slice(i, i + MAX_WRITE);
        sending = sending.then(() =>
          ipc.terminals.write(id, piece).catch((err: unknown) => {
            if (!disposed) callbacks.current.onError(err instanceof Error ? err.message : String(err));
          }),
        );
      }
    };

    t.attachCustomKeyEventHandler((e) => {
      if (e.type !== "keydown") return true;
      const mod = e.ctrlKey || e.metaKey;
      // Ctrl+C copies when text is selected (like Windows Terminal); otherwise it interrupts.
      if (mod && e.key.toLowerCase() === "c" && (e.shiftKey || t.hasSelection())) {
        if (t.hasSelection()) void navigator.clipboard.writeText(t.getSelection());
        t.clearSelection();
        e.preventDefault();
        return false;
      }
      // Ctrl+V / Ctrl+Shift+V: let the browser paste; xterm sends the pasted text.
      if (mod && e.key.toLowerCase() === "v") return false;
      // Relay's own shortcuts (toggle panel, switch areas) aren't sent to the shell.
      if (mod && !e.altKey && (e.code === "Backquote" || /^[1-9,]$/.test(e.key))) return false;
      return true;
    });

    const subscriptions = [
      t.onData(send),
      t.onBinary(send),
      t.onTitleChange((title) => callbacks.current.onTitle(title)),
    ];

    let resizeTimer = 0;
    subscriptions.push(
      t.onResize(({ cols, rows }) => {
        window.clearTimeout(resizeTimer);
        resizeTimer = window.setTimeout(() => {
          ipc.terminals.resize(id, cols, rows).catch(() => undefined);
        }, 60);
      }),
    );

    // Output: queue events until the snapshot says where to start, then apply in order.
    let expected = -1;
    let queue: TerminalOutputEvent[] = [];
    let reloading = false;
    const apply = (e: TerminalOutputEvent) => {
      if (e.seq < expected) return;
      if (e.seq > expected) {
        void reload();
        return;
      }
      t.write(e.data);
      expected += 1;
    };
    const reload = async () => {
      if (reloading) return;
      reloading = true;
      expected = -1;
      try {
        const snap = await ipc.terminals.snapshot(id);
        if (disposed) return;
        t.reset();
        t.write(snap.scrollback);
        expected = snap.nextSeq;
        const pending = queue.sort((a, b) => a.seq - b.seq);
        queue = [];
        reloading = false;
        for (const e of pending) apply(e);
      } catch (err) {
        reloading = false;
        if (!disposed) callbacks.current.onError(err instanceof Error ? err.message : String(err));
      }
    };
    let unlisten: (() => void) | undefined;
    void ipc.terminals
      .onOutput((e) => {
        if (e.id !== id) return;
        if (expected < 0) queue.push(e);
        else apply(e);
      })
      .then((u) => {
        if (disposed) u();
        else {
          unlisten = u;
          void reload();
        }
      });

    // Fit to the panel whenever it is visible and changes size.
    const observer = new ResizeObserver(() => {
      if (el.offsetWidth > 0 && el.offsetHeight > 0) f.fit();
    });
    observer.observe(el);

    return () => {
      disposed = true;
      window.clearTimeout(resizeTimer);
      observer.disconnect();
      unlisten?.();
      for (const s of subscriptions) s.dispose();
      t.dispose();
      term.current = null;
      fit.current = null;
    };
  }, [id]);

  // Becoming visible: size to the panel and take the keyboard.
  useEffect(() => {
    if (!active) return;
    const frame = requestAnimationFrame(() => {
      if (host.current && host.current.offsetWidth > 0) fit.current?.fit();
      term.current?.focus();
    });
    return () => cancelAnimationFrame(frame);
  }, [active]);

  // Settings → Appearance: new size, same screen.
  useEffect(() => {
    const t = term.current;
    if (!t || t.options.fontSize === appearance.codeFontSize) return;
    t.options.fontSize = appearance.codeFontSize;
    if (host.current && host.current.offsetWidth > 0) fit.current?.fit();
  }, [appearance.codeFontSize]);

  return <div ref={host} hidden={!active} className="relay-terminal h-full w-full px-2 pt-1.5" />;
}
