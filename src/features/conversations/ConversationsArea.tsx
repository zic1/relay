import { MessageSquarePlus, Pencil, ScrollText, Trash2, X } from "lucide-react";
import { useEffect, useRef, useState } from "react";
import { AreaFrame } from "@/app/AreaFrame";
import { getArea } from "@/app/areas";
import { useNavigation } from "@/app/navigation";
import { Button } from "@/components/ui/button";
import type { Conversation } from "@/core/conversations/types";
import { sameModel } from "@/core/models/types";
import type { Workspace } from "@/core/workspace/types";
import { useProviders } from "@/features/providers/ProvidersProvider";
import { useWorkspace } from "@/features/workspace/WorkspaceProvider";
import { cn } from "@/lib/utils";
import { Composer } from "./Composer";
import { EmptyHint, MessageList } from "./MessageList";
import { ModelPicker } from "./ModelPicker";
import { type ConversationsState, useConversations } from "./useConversations";

function relativeTime(iso: string): string {
  const minutes = Math.round((Date.now() - new Date(iso).getTime()) / 60_000);
  if (minutes < 1) return "now";
  if (minutes < 60) return `${minutes}m`;
  const hours = Math.round(minutes / 60);
  if (hours < 24) return `${hours}h`;
  const days = Math.round(hours / 24);
  if (days < 7) return `${days}d`;
  return new Date(iso).toLocaleDateString();
}

function ConversationRow({ c, active, state }: { c: Conversation; active: boolean; state: ConversationsState }) {
  const [editing, setEditing] = useState(false);
  const [confirming, setConfirming] = useState(false);
  const [title, setTitle] = useState(c.title);

  if (editing) {
    return (
      <form
        className="px-1.5 py-1"
        onSubmit={(e) => {
          e.preventDefault();
          void state.rename(c.id, title).then(() => setEditing(false));
        }}
      >
        <input
          autoFocus
          value={title}
          maxLength={80}
          onChange={(e) => setTitle(e.target.value)}
          onBlur={() => setEditing(false)}
          onKeyDown={(e) => e.key === "Escape" && setEditing(false)}
          aria-label="Conversation title"
          className="h-7 w-full rounded-sm border border-ring bg-raised px-2 text-xs outline-none"
        />
      </form>
    );
  }

  if (confirming) {
    return (
      <div className="anim-pop mx-1.5 my-0.5 rounded-sm border border-destructive/40 bg-destructive/[0.06] px-2 py-1.5 text-xs">
        <p className="mb-1.5">Delete “{c.title || "New conversation"}”? Its messages are removed.</p>
        <div className="flex gap-1.5">
          <Button size="sm" variant="danger" onClick={() => void state.remove(c.id)}>
            Delete
          </Button>
          <Button size="sm" variant="ghost" onClick={() => setConfirming(false)}>
            Cancel
          </Button>
        </div>
      </div>
    );
  }

  return (
    <div
      className={cn(
        "anim-fade group relative mx-1.5 flex items-center rounded-sm transition-colors duration-100",
        active ? "bg-accent text-accent-foreground" : "text-muted-foreground hover:bg-white/[0.04] hover:text-foreground",
      )}
    >
      <button
        type="button"
        onClick={() => state.select(c.id)}
        aria-current={active || undefined}
        className="flex min-w-0 flex-1 items-center gap-2 px-2 py-1.5 text-left text-xs"
      >
        <span className="min-w-0 flex-1 truncate">{c.title || "New conversation"}</span>
        <span className="shrink-0 text-[11px] text-subtle-foreground group-focus-within:invisible group-hover:invisible">
          {relativeTime(c.updatedAt)}
        </span>
      </button>
      <div className="absolute right-1 flex items-center opacity-0 transition-opacity group-focus-within:opacity-100 group-hover:opacity-100">
        <button
          type="button"
          aria-label="Rename"
          className="rounded-sm p-1 text-subtle-foreground hover:bg-white/[0.08] hover:text-foreground"
          onClick={() => {
            setTitle(c.title);
            setEditing(true);
          }}
        >
          <Pencil className="size-3" />
        </button>
        <button
          type="button"
          aria-label="Delete"
          className="rounded-sm p-1 text-subtle-foreground hover:bg-white/[0.08] hover:text-destructive"
          onClick={() => setConfirming(true)}
        >
          <Trash2 className="size-3" />
        </button>
      </div>
    </div>
  );
}

const MAX_INSTRUCTIONS = 20_000;

/** Standing instructions for one conversation, sent as the model's system prompt. */
function InstructionsPanel({
  conversation,
  onSave,
  onClose,
}: {
  conversation: Conversation;
  onSave: (text: string) => Promise<unknown>;
  onClose: () => void;
}) {
  const [text, setText] = useState(conversation.instructions);
  const [saving, setSaving] = useState(false);
  const area = useRef<HTMLTextAreaElement>(null);
  useEffect(() => area.current?.focus(), []);
  const changed = text.trim() !== conversation.instructions;
  const save = async () => {
    setSaving(true);
    const result = await onSave(text);
    setSaving(false);
    if (result) onClose();
  };
  return (
    <div className="anim-drop shrink-0 border-b bg-panel/40 px-4 py-3">
      <label htmlFor="conversation-instructions" className="mb-1 block text-xs font-medium">
        Instructions
      </label>
      <p className="mb-2 text-[11px] text-subtle-foreground">
        Sent to the model with every message in this conversation, as its system prompt. They aren't shown as a message
        and apply to answers from now on.
      </p>
      <textarea
        id="conversation-instructions"
        ref={area}
        value={text}
        maxLength={MAX_INSTRUCTIONS}
        rows={4}
        placeholder="For example: answer briefly, and use TypeScript in examples."
        onChange={(e) => setText(e.target.value)}
        onKeyDown={(e) => {
          if (e.key === "Escape") onClose();
          if (e.key === "Enter" && (e.ctrlKey || e.metaKey) && changed) void save();
        }}
        className="block max-h-60 min-h-20 w-full resize-y rounded-md border bg-raised px-2.5 py-2 text-[13px] leading-relaxed outline-none focus:border-ring"
      />
      <div className="mt-2 flex items-center justify-end gap-2">
        <Button size="sm" variant="ghost" onClick={onClose}>
          Cancel
        </Button>
        <Button size="sm" variant="primary" disabled={!changed || saving} onClick={() => void save()}>
          Save
        </Button>
      </div>
    </div>
  );
}

function Conversations({ workspace }: { workspace: Workspace }) {
  const state = useConversations(workspace.id);
  const { providers, models, loaded: providersLoaded } = useProviders();
  const { navigate } = useNavigation();
  const { selected, messages, streaming } = state;
  const [instructionsOpen, setInstructionsOpen] = useState(false);
  useEffect(() => setInstructionsOpen(false), [selected?.id]);

  const hasModels = models.some((m) => providers.some((p) => p.enabled && p.id === m.providerId));
  const model = selected?.model ? models.find((m) => sameModel(m, selected.model!)) : undefined;
  const provider = model ? providers.find((p) => p.id === model.providerId) : undefined;
  const usable = !!model && !!provider?.enabled;

  const disabledReason = !selected
    ? "Start a conversation first."
    : !selected.model
      ? "Choose a model to start."
      : !usable
        ? "This conversation's model isn't available. Choose another."
        : null;

  const newConversation = () => void state.create(selected?.model ?? null);

  return (
    <div className="flex h-full min-h-0">
      <aside className="flex w-60 shrink-0 flex-col border-r bg-panel/40">
        <div className="p-2">
          <Button variant="secondary" size="sm" className="w-full justify-start" onClick={newConversation}>
            <MessageSquarePlus />
            New conversation
          </Button>
        </div>
        <nav aria-label="Conversations" className="min-h-0 flex-1 overflow-y-auto pb-2">
          {state.loaded && state.conversations.length === 0 && (
            <p className="px-3 py-2 text-xs text-subtle-foreground">No conversations in {workspace.name} yet.</p>
          )}
          {state.conversations.map((c) => (
            <ConversationRow key={c.id} c={c} active={c.id === selected?.id} state={state} />
          ))}
        </nav>
      </aside>

      <section className="flex min-w-0 flex-1 flex-col">
        {state.error && (
          <div role="alert" className="anim-drop flex items-start gap-2 border-b border-destructive/40 bg-destructive/[0.06] px-4 py-2 text-xs">
            <span className="min-w-0 flex-1 break-words">{state.error}</span>
            <button type="button" aria-label="Dismiss" onClick={state.dismissError} className="text-subtle-foreground hover:text-foreground">
              <X className="size-3.5" />
            </button>
          </div>
        )}

        {selected ? (
          <>
            <div className="flex h-10 shrink-0 items-center gap-3 border-b px-4">
              <h2 className="min-w-0 flex-1 truncate text-[13px] font-medium">{selected.title || "New conversation"}</h2>
              <Button
                size="sm"
                variant="ghost"
                aria-expanded={instructionsOpen}
                aria-label={selected.instructions ? "Instructions (set)" : "Instructions"}
                className={cn(selected.instructions && "text-primary")}
                onClick={() => setInstructionsOpen((o) => !o)}
              >
                <ScrollText />
                Instructions
              </Button>
              <ModelPicker value={selected.model} onChange={(m) => void state.setModel(selected.id, m)} />
            </div>
            {instructionsOpen && (
              <InstructionsPanel
                key={selected.id}
                conversation={selected}
                onSave={(text) => state.setInstructions(selected.id, text)}
                onClose={() => setInstructionsOpen(false)}
              />
            )}
            <MessageList
              messages={messages}
              models={models}
              onRetry={(m) => void state.retry(m.id)}
              onEdit={(m, text) => state.edit(m.id, text)}
              onOpenProviders={() => navigate("providers")}
              empty={
                providersLoaded && !hasModels ? (
                  <EmptyHint title="No models yet">
                    <p className="mb-3">Connect a provider and fetch its models to start chatting.</p>
                    <Button size="sm" onClick={() => navigate("providers")}>
                      Open Providers
                    </Button>
                  </EmptyHint>
                ) : (
                  <EmptyHint title="Ask anything about your project">
                    Attach files from {workspace.name} to give the model context. Only the files you attach are sent, and
                    only to the model you choose above.
                  </EmptyHint>
                )
              }
            />
            <Composer
              key={selected.id}
              workspaceId={workspace.id}
              disabledReason={disabledReason}
              destination={model && provider ? `${provider.name} · ${model.displayName}` : null}
              streaming={!!streaming}
              onSend={state.send}
              onStop={() => streaming && void state.cancel(streaming.id)}
            />
          </>
        ) : (
          state.loaded && (
            <EmptyHint title="Start a conversation">
              <p className="mb-3">Chat with any connected model about {workspace.name}. History is kept on this computer.</p>
              <Button size="sm" variant="primary" onClick={newConversation}>
                <MessageSquarePlus />
                New conversation
              </Button>
            </EmptyHint>
          )
        )}
      </section>
    </div>
  );
}

export function ConversationsArea() {
  const area = getArea("conversations");
  const { current } = useWorkspace();
  const { navigate } = useNavigation();
  return (
    <AreaFrame area={area} meta={current?.name}>
      {current ? (
        <Conversations key={current.id} workspace={current} />
      ) : (
        <EmptyHint title="Open a project first">
          <p className="mb-3">Conversations belong to a workspace, and files you attach come from it.</p>
          <Button size="sm" onClick={() => navigate("workspace")}>
            Open a folder
          </Button>
        </EmptyHint>
      )}
    </AreaFrame>
  );
}
