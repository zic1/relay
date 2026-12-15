import { useCallback, useEffect, useRef, useState } from "react";
import type {
  AgentEvent,
  AgentSession,
  AgentSessionId,
  EngineStatus,
  Part,
  PermissionRequest,
  TranscriptItem,
} from "@/core/agent/types";
import { ipc } from "@/core/ipc/client";
import { errorMessage } from "@/core/ipc/errors";
import type { ModelRef } from "@/core/models/types";
import type { WorkspaceId } from "@/core/workspace/types";

function byRecent(a: AgentSession, b: AgentSession) {
  return b.updatedAt.localeCompare(a.updatedAt);
}

function upsert(list: AgentSession[], s: AgentSession): AgentSession[] {
  return [s, ...list.filter((x) => x.id !== s.id)].sort(byRecent);
}

/** Applies one streaming event to the transcript. The full history is reloaded when a turn ends. */
export function applyEvent(items: TranscriptItem[], event: AgentEvent): TranscriptItem[] {
  if (event.type !== "text-delta" && event.type !== "reasoning-delta" && event.type !== "tool-started" && event.type !== "tool-finished") {
    return items;
  }
  const index = items.findIndex((i) => i.role === "assistant" && i.id === event.messageId);
  const current =
    index >= 0
      ? (items[index] as Extract<TranscriptItem, { role: "assistant" }>)
      : { role: "assistant" as const, id: event.messageId, modelId: null, parts: [], finish: null, at: Date.now() };
  const parts: Part[] = [...current.parts];

  switch (event.type) {
    case "text-delta":
    case "reasoning-delta": {
      const kind = event.type === "text-delta" ? "text" : "reasoning";
      const last = parts.at(-1);
      if (last && last.type === kind) parts[parts.length - 1] = { ...last, text: last.text + event.text };
      else parts.push({ type: kind, text: event.text });
      break;
    }
    case "tool-started":
      if (!parts.some((p) => p.type === "tool" && p.callId === event.callId)) {
        parts.push({ type: "tool", callId: event.callId, tool: event.tool, summary: event.summary, status: "running", output: "" });
      }
      break;
    case "tool-finished": {
      const i = parts.findIndex((p) => p.type === "tool" && p.callId === event.callId);
      if (i >= 0) {
        const p = parts[i] as Extract<Part, { type: "tool" }>;
        parts[i] = { ...p, status: event.ok ? "completed" : "failed", output: event.output };
      }
      break;
    }
  }
  const next = { ...current, parts };
  return index >= 0 ? items.map((it, i) => (i === index ? next : it)) : [...items, next];
}

/**
 * Agent sessions of one workspace, the selected session's transcript, and what the agent is
 * waiting on. Rust is the source of truth: this only reflects its events and reloads history
 * from the engine whenever a request ends.
 */
export function useAgent(workspaceId: WorkspaceId) {
  const [status, setStatus] = useState<EngineStatus | null>(null);
  const [sessions, setSessions] = useState<AgentSession[]>([]);
  const [loaded, setLoaded] = useState(false);
  const [selectedId, setSelectedId] = useState<AgentSessionId | null>(null);
  const [transcript, setTranscript] = useState<TranscriptItem[]>([]);
  const [transcriptLoading, setTranscriptLoading] = useState(false);
  const [permissions, setPermissions] = useState<PermissionRequest[]>([]);
  const [lastError, setLastError] = useState<{ sessionId: AgentSessionId; message: string } | null>(null);
  const [error, setError] = useState<string | null>(null);
  const selectedRef = useRef<AgentSessionId | null>(null);
  selectedRef.current = selectedId;
  /** Bumped when the action log should be reloaded. */
  const [logVersion, setLogVersion] = useState(0);

  const run = useCallback(async <T,>(action: () => Promise<T>): Promise<T | undefined> => {
    try {
      setError(null);
      return await action();
    } catch (err) {
      setError(errorMessage(err));
      return undefined;
    }
  }, []);

  const loadTranscript = useCallback(async (id: AgentSessionId) => {
    setTranscriptLoading(true);
    try {
      const items = await ipc.agent.transcript(id);
      if (selectedRef.current === id) setTranscript(items);
    } catch (err) {
      if (selectedRef.current === id) setError(errorMessage(err));
    } finally {
      if (selectedRef.current === id) setTranscriptLoading(false);
    }
  }, []);

  useEffect(() => {
    let cancelled = false;
    setLoaded(false);
    void Promise.all([ipc.agent.status(workspaceId), ipc.agent.list(workspaceId), ipc.agent.pendingPermissions(workspaceId)])
      .then(([st, list, pending]) => {
        if (cancelled) return;
        setStatus(st);
        setSessions(list);
        setPermissions(pending);
        setSelectedId(list[0]?.id ?? null);
      })
      .catch((err) => !cancelled && setError(errorMessage(err)))
      .finally(() => !cancelled && setLoaded(true));
    return () => {
      cancelled = true;
    };
  }, [workspaceId]);

  useEffect(() => {
    setTranscript([]);
    setLastError(null);
    if (selectedId) void loadTranscript(selectedId);
  }, [selectedId, loadTranscript]);

  useEffect(() => {
    let disposed = false;
    const unlisten: Array<() => void> = [];
    const keep = (p: Promise<() => void>) => p.then((u) => (disposed ? u() : unlisten.push(u))).catch(() => undefined);

    keep(
      ipc.agent.onStatus((e) => {
        if (e.workspaceId !== workspaceId) return;
        setStatus(e.status);
        if (e.status.state === "crashed") setSessions((list) => list.map((s) => ({ ...s, busy: false })));
      }),
    );
    keep(
      ipc.agent.onEvent(({ sessionId, workspaceId: ws, event }) => {
        if (ws !== workspaceId) return;
        switch (event.type) {
          case "turn-started":
            setSessions((list) => list.map((s) => (s.id === sessionId ? { ...s, busy: true } : s)));
            break;
          case "turn-finished":
            setSessions((list) =>
              list.map((s) => (s.id === sessionId ? { ...s, busy: false, updatedAt: new Date().toISOString() } : s)).sort(byRecent),
            );
            setPermissions((list) => list.filter((p) => p.sessionId !== sessionId));
            if (event.outcome === "failed") setLastError({ sessionId, message: event.error ?? "The agent stopped with an error." });
            if (sessionId === selectedRef.current) void loadTranscript(sessionId);
            setLogVersion((v) => v + 1);
            break;
          case "session-updated":
            setSessions((list) => upsert(list, event.session));
            break;
          case "permission-requested":
            setPermissions((list) => [...list.filter((p) => p.id !== event.request.id), event.request]);
            break;
          case "permission-resolved":
            setPermissions((list) => list.filter((p) => p.id !== event.requestId));
            setLogVersion((v) => v + 1);
            break;
          default:
            if (sessionId === selectedRef.current) setTranscript((items) => applyEvent(items, event));
        }
      }),
    );
    return () => {
      disposed = true;
      unlisten.forEach((u) => u());
    };
  }, [workspaceId, loadTranscript]);

  const selected = sessions.find((s) => s.id === selectedId) ?? null;

  return {
    status,
    sessions,
    loaded,
    selected,
    transcript,
    transcriptLoading,
    permissions,
    lastError: lastError && lastError.sessionId === selectedId ? lastError.message : null,
    error,
    logVersion,
    dismissError: () => setError(null),
    select: setSelectedId,
    start: () => run(async () => setStatus(await ipc.agent.start(workspaceId))),
    create: (model: ModelRef) =>
      run(async () => {
        const s = await ipc.agent.create(workspaceId, model);
        setSessions((list) => upsert(list, s));
        setSelectedId(s.id);
        return s;
      }),
    setModel: (id: AgentSessionId, model: ModelRef) =>
      run(async () => {
        const s = await ipc.agent.setModel(id, model);
        setSessions((list) => list.map((x) => (x.id === id ? s : x)));
        setLogVersion((v) => v + 1);
      }),
    remove: (id: AgentSessionId) =>
      run(async () => {
        await ipc.agent.delete(id);
        setSessions((list) => {
          const next = list.filter((s) => s.id !== id);
          if (selectedRef.current === id) setSelectedId(next[0]?.id ?? null);
          return next;
        });
      }),
    prompt: async (id: AgentSessionId, text: string) => {
      setLastError(null);
      setTranscript((items) => [...items, { role: "user", id: `local-${Date.now()}`, text, at: Date.now() }]);
      setSessions((list) => list.map((s) => (s.id === id ? { ...s, busy: true } : s)));
      const ok = await run(async () => {
        await ipc.agent.prompt(id, text);
        return true;
      });
      if (!ok) {
        setSessions((list) => list.map((s) => (s.id === id ? { ...s, busy: false } : s)));
        void loadTranscript(id);
      }
      return !!ok;
    },
    stop: (id: AgentSessionId) => run(() => ipc.agent.stop(id)),
    reply: (request: PermissionRequest, approve: boolean, message?: string) =>
      run(async () => {
        await ipc.agent.reply(request.id, approve, message);
        setPermissions((list) => list.filter((p) => p.id !== request.id));
        setLogVersion((v) => v + 1);
      }),
  };
}

export type AgentState = ReturnType<typeof useAgent>;
