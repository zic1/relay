import { useCallback, useEffect, useRef, useState } from "react";
import type { Conversation, ConversationId, Message, MessageId } from "@/core/conversations/types";
import { ipc } from "@/core/ipc/client";
import { errorMessage } from "@/core/ipc/errors";
import type { ModelRef } from "@/core/models/types";
import type { WorkspaceId, WorkspacePath } from "@/core/workspace/types";

function byRecent(a: Conversation, b: Conversation) {
  return b.updatedAt.localeCompare(a.updatedAt);
}

function upsert(list: Conversation[], c: Conversation): Conversation[] {
  return [c, ...list.filter((x) => x.id !== c.id)].sort(byRecent);
}

interface Live {
  content: string;
  reasoning: string;
  /** Next delta number expected. */
  seq: number;
}

/**
 * Conversations of one workspace and the messages of the selected one.
 *
 * Streaming text arrives as numbered deltas and is collected in `live` (outside React state,
 * so ordering checks see every delta at once). A gap means a delta was missed, e.g. while the
 * list was loading; the list is then reloaded, and Rust returns the text received so far.
 * A message's final event can arrive before the call that created it returns; it waits in
 * `finished` until the message shows up.
 */
export function useConversations(workspaceId: WorkspaceId) {
  const [conversations, setConversations] = useState<Conversation[]>([]);
  const [loaded, setLoaded] = useState(false);
  const [selectedId, setSelectedId] = useState<ConversationId | null>(null);
  const [messages, setMessages] = useState<Message[]>([]);
  const [error, setError] = useState<string | null>(null);
  const selectedRef = useRef<ConversationId | null>(null);
  selectedRef.current = selectedId;
  const live = useRef(new Map<MessageId, Live>());
  const finished = useRef(new Map<MessageId, Message>());

  /** Brings a message from a command result up to date with events already received. */
  const reconcile = useCallback((m: Message): Message => {
    const done = finished.current.get(m.id);
    if (done) {
      finished.current.delete(m.id);
      live.current.delete(m.id);
      return done;
    }
    if (m.status !== "streaming") {
      live.current.delete(m.id);
      return m;
    }
    const entry = live.current.get(m.id);
    const seq = m.deltaSeq ?? 0;
    if (entry && entry.seq >= seq) return { ...m, content: entry.content, reasoning: entry.reasoning };
    live.current.set(m.id, { content: m.content, reasoning: m.reasoning, seq });
    return m;
  }, []);

  const loadMessages = useCallback(
    async (id: ConversationId) => {
      try {
        const list = await ipc.conversations.messages(id);
        if (selectedRef.current === id) setMessages(list.map(reconcile));
      } catch (err) {
        setError(errorMessage(err));
      }
    },
    [reconcile],
  );

  useEffect(() => {
    let cancelled = false;
    setLoaded(false);
    ipc.conversations
      .list(workspaceId)
      .then((list) => {
        if (cancelled) return;
        setConversations(list);
        setSelectedId(list[0]?.id ?? null);
        setLoaded(true);
      })
      .catch((err) => {
        if (cancelled) return;
        setError(errorMessage(err));
        setLoaded(true);
      });
    return () => {
      cancelled = true;
    };
  }, [workspaceId]);

  useEffect(() => {
    setMessages([]);
    if (selectedId) void loadMessages(selectedId);
  }, [selectedId, loadMessages]);

  useEffect(() => {
    let disposed = false;
    const unlisteners: Array<() => void> = [];
    const keep = (p: Promise<() => void>) =>
      p.then((un) => (disposed ? un() : unlisteners.push(un))).catch(() => undefined);

    keep(
      ipc.conversations.onDelta((event) => {
        if (event.conversationId !== selectedRef.current) return;
        let entry = live.current.get(event.messageId);
        if (!entry && event.seq === 0) {
          entry = { content: "", reasoning: "", seq: 0 };
          live.current.set(event.messageId, entry);
        }
        if (!entry || event.seq > entry.seq) {
          void loadMessages(event.conversationId);
          return;
        }
        if (event.seq < entry.seq) return;
        entry.content += event.text;
        entry.reasoning += event.reasoning;
        entry.seq += 1;
        const { content, reasoning } = entry;
        setMessages((list) =>
          list.map((m) => (m.id === event.messageId && m.status === "streaming" ? { ...m, content, reasoning } : m)),
        );
      }),
    );
    keep(
      ipc.conversations.onMessage((message) => {
        live.current.delete(message.id);
        if (message.conversationId !== selectedRef.current) return;
        finished.current.set(message.id, message);
        setMessages((list) =>
          list.map((m) => {
            if (m.id !== message.id) return m;
            finished.current.delete(message.id);
            return message;
          }),
        );
      }),
    );
    return () => {
      disposed = true;
      unlisteners.forEach((un) => un());
    };
  }, [loadMessages]);

  const run = useCallback(async <T,>(action: () => Promise<T>): Promise<T | undefined> => {
    try {
      setError(null);
      return await action();
    } catch (err) {
      setError(errorMessage(err));
      return undefined;
    }
  }, []);

  const create = useCallback(
    (model: ModelRef | null) =>
      run(async () => {
        const c = await ipc.conversations.create(workspaceId, model);
        setConversations((list) => upsert(list, c));
        setSelectedId(c.id);
        return c;
      }),
    [run, workspaceId],
  );

  const rename = useCallback(
    (id: ConversationId, title: string) =>
      run(async () => {
        const c = await ipc.conversations.rename(id, title);
        setConversations((list) => list.map((x) => (x.id === id ? c : x)));
      }),
    [run],
  );

  const setModel = useCallback(
    (id: ConversationId, model: ModelRef) =>
      run(async () => {
        const c = await ipc.conversations.setModel(id, model);
        setConversations((list) => list.map((x) => (x.id === id ? c : x)));
      }),
    [run],
  );

  const setInstructions = useCallback(
    (id: ConversationId, instructions: string) =>
      run(async () => {
        const c = await ipc.conversations.setInstructions(id, instructions);
        setConversations((list) => list.map((x) => (x.id === id ? c : x)));
        return c;
      }),
    [run],
  );

  const remove = useCallback(
    (id: ConversationId) =>
      run(async () => {
        await ipc.conversations.delete(id);
        setConversations((list) => {
          const next = list.filter((x) => x.id !== id);
          if (selectedRef.current === id) setSelectedId(next[0]?.id ?? null);
          return next;
        });
      }),
    [run],
  );

  /** Resolves true when the message was accepted, so the composer can clear. */
  const send = useCallback(
    async (text: string, attachments: WorkspacePath[]) => {
      const id = selectedRef.current;
      if (!id) return false;
      const result = await run(() => ipc.conversations.send(id, text, attachments));
      if (!result) return false;
      setConversations((list) => upsert(list, result.conversation));
      if (selectedRef.current === id) {
        setMessages((list) => [...list, result.user, reconcile(result.assistant)]);
      }
      return true;
    },
    [run, reconcile],
  );

  /** Resolves true when the edit was accepted. Messages after the edited one are dropped. */
  const edit = useCallback(
    async (messageId: MessageId, text: string) => {
      const id = selectedRef.current;
      if (!id) return false;
      const result = await run(() => ipc.conversations.edit(messageId, text));
      if (!result) return false;
      setConversations((list) => upsert(list, result.conversation));
      if (selectedRef.current === id) {
        setMessages((list) => [...list.filter((m) => m.seq < result.user.seq), result.user, reconcile(result.assistant)]);
      }
      return true;
    },
    [run, reconcile],
  );

  const cancel = useCallback(
    (messageId: MessageId) =>
      run(async () => {
        const m = reconcile(await ipc.conversations.cancel(messageId));
        setMessages((list) => list.map((x) => (x.id === m.id ? m : x)));
      }),
    [run, reconcile],
  );

  const retry = useCallback(
    (messageId: MessageId) =>
      run(async () => {
        const m = reconcile(await ipc.conversations.retry(messageId));
        setMessages((list) => [...list.filter((x) => x.id !== messageId), m]);
      }),
    [run, reconcile],
  );

  const selected = conversations.find((c) => c.id === selectedId) ?? null;
  const streaming = messages.find((m) => m.status === "streaming") ?? null;

  return {
    conversations,
    loaded,
    selected,
    select: setSelectedId,
    messages,
    streaming,
    error,
    dismissError: () => setError(null),
    create,
    rename,
    setModel,
    setInstructions,
    remove,
    send,
    edit,
    cancel,
    retry,
  };
}

export type ConversationsState = ReturnType<typeof useConversations>;
