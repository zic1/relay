import { AlertTriangle, ArrowUp, Bot, Loader2, Play, ScrollText, Square, Trash2, X } from "lucide-react";
import { useState } from "react";
import { AreaFrame } from "@/app/AreaFrame";
import { getArea } from "@/app/areas";
import { useNavigation } from "@/app/navigation";
import { Button } from "@/components/ui/button";
import type { AgentSession, EngineStatus } from "@/core/agent/types";
import { canRunAgent, type ModelRef, sameModel } from "@/core/models/types";
import type { Workspace } from "@/core/workspace/types";
import { ApprovalCard } from "@/features/commands/ApprovalCard";
import { useCommands } from "@/features/commands/CommandsProvider";
import { EmptyHint } from "@/features/conversations/MessageList";
import { ModelPicker } from "@/features/conversations/ModelPicker";
import { useProviders } from "@/features/providers/ProvidersProvider";
import { useWorkspace } from "@/features/workspace/WorkspaceProvider";
import { cn } from "@/lib/utils";
import { ActionLog } from "./ActionLog";
import { PermissionCard } from "./PermissionCard";
import { Transcript } from "./Transcript";
import { type AgentState, useAgent } from "./useAgent";

function EngineBadge({ status }: { status: EngineStatus | null }) {
  if (!status) return null;
  const meta: Record<EngineStatus["state"], { label: string; tone: string }> = {
    missing: { label: "Engine not installed", tone: "text-warning" },
    stopped: { label: "Engine idle", tone: "text-subtle-foreground" },
    starting: { label: "Engine starting…", tone: "text-primary" },
    ready: { label: "Engine ready", tone: "text-success" },
    crashed: { label: "Engine stopped", tone: "text-destructive" },
  };
  const m = meta[status.state];
  return (
    <span
      className={cn("inline-flex items-center gap-1 text-2xs", m.tone)}
      title={status.state === "ready" ? `OpenCode ${status.version}` : undefined}
    >
      <span className={cn("size-1.5 rounded-full bg-current", status.state === "starting" && "animate-pulse")} aria-hidden />
      {m.label}
    </span>
  );
}

function SessionRow({ s, active, state }: { s: AgentSession; active: boolean; state: AgentState }) {
  const [confirming, setConfirming] = useState(false);
  if (confirming) {
    return (
      <div className="anim-pop mx-1.5 my-0.5 rounded-sm border border-destructive/40 bg-destructive/[0.06] px-2 py-1.5 text-xs">
        <p className="mb-1.5">Delete “{s.title}”? Its history is removed; the action log is kept.</p>
        <div className="flex gap-1.5">
          <Button size="sm" variant="danger" onClick={() => void state.remove(s.id)}>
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
        onClick={() => state.select(s.id)}
        aria-current={active || undefined}
        className="flex min-w-0 flex-1 items-center gap-2 px-2 py-1.5 text-left text-xs"
      >
        {s.busy ? (
          <Loader2 className="size-3 shrink-0 animate-spin text-primary" aria-label="Working" />
        ) : (
          <Bot className="size-3 shrink-0 text-subtle-foreground" />
        )}
        <span className="min-w-0 flex-1 truncate">{s.title}</span>
      </button>
      <button
        type="button"
        aria-label={`Delete session “${s.title}”`}
        title="Delete session"
        className="absolute right-1 rounded-sm p-1 text-subtle-foreground opacity-0 group-hover:opacity-100 hover:bg-white/[0.08] hover:text-destructive focus-visible:opacity-100"
        onClick={() => setConfirming(true)}
      >
        <Trash2 className="size-3" />
      </button>
    </div>
  );
}

function Composer({
  busy,
  disabledReason,
  onSend,
  onStop,
}: {
  busy: boolean;
  disabledReason: string | null;
  onSend: (text: string) => Promise<boolean>;
  onStop: () => void;
}) {
  const [text, setText] = useState("");
  const [sending, setSending] = useState(false);
  const canSend = !disabledReason && !busy && !sending && text.trim().length > 0;

  const send = async () => {
    if (!canSend) return;
    setSending(true);
    const value = text;
    setText("");
    const ok = await onSend(value);
    if (!ok) setText(value);
    setSending(false);
  };

  return (
    <div className="shrink-0 border-t px-4 py-3">
      <div className="mx-auto max-w-3xl">
        <div className="rounded-lg border border-border-strong bg-raised focus-within:border-ring">
          <textarea
            value={text}
            onChange={(e) => setText(e.target.value)}
            onKeyDown={(e) => {
              if (e.key === "Enter" && !e.shiftKey) {
                e.preventDefault();
                void send();
              }
            }}
            rows={3}
            disabled={!!disabledReason}
            placeholder={disabledReason ?? (busy ? "The agent is working. Stop it to change course." : "Describe what the agent should do…")}
            aria-label="Instructions for the agent"
            className="block w-full resize-none bg-transparent px-3 py-2 text-[13.5px] leading-relaxed outline-none placeholder:text-subtle-foreground disabled:opacity-60"
          />
          <div className="flex items-center gap-2 px-2 pb-2">
            <span className="text-2xs text-subtle-foreground">
              The agent reads files in this workspace freely. Edits, commands and web access wait for you.
            </span>
            <span className="ml-auto" />
            {busy ? (
              <Button size="sm" variant="secondary" onClick={onStop}>
                <Square className="fill-current" /> Stop
              </Button>
            ) : (
              <Button size="sm" variant="primary" disabled={!canSend} onClick={() => void send()} aria-label="Send">
                <ArrowUp /> Send
              </Button>
            )}
          </div>
        </div>
      </div>
    </div>
  );
}

function Agent({ workspace }: { workspace: Workspace }) {
  const state = useAgent(workspace.id);
  const { providers, models, loaded: providersLoaded } = useProviders();
  const commands = useCommands();
  const { navigate } = useNavigation();
  const [showLog, setShowLog] = useState(false);
  const [newModel, setNewModel] = useState<ModelRef | null>(null);
  const [creating, setCreating] = useState(false);
  const { selected, status } = state;

  const agentModels = models.filter((m) => canRunAgent(m) && providers.some((p) => p.enabled && p.id === m.providerId));
  const pickedModel = newModel ?? selected?.model ?? agentModels[0] ?? null;
  const pickedUsable = !!pickedModel && agentModels.some((m) => sameModel(m, pickedModel));
  const sessionModelUsable = !!selected && agentModels.some((m) => sameModel(m, selected.model));

  const sessionPermissions = state.permissions.filter((p) => p.sessionId === selected?.id);
  const waitingCommands = commands.runs.filter((r) => r.sessionId === selected?.id && r.status === "awaiting-approval");

  const missing = status?.state === "missing";
  const disabledReason = missing
    ? "The agent engine isn't installed."
    : !sessionModelUsable
      ? "This session's model isn't available for agent mode. Pick another above."
      : null;

  const newSession = () => {
    if (!pickedModel || !pickedUsable || creating) return;
    setCreating(true);
    void state.create({ providerId: pickedModel.providerId, modelId: pickedModel.modelId }).finally(() => setCreating(false));
  };

  return (
    <div className="flex h-full min-h-0">
      <aside className="flex w-60 shrink-0 flex-col border-r bg-panel/40">
        <div className="space-y-1.5 p-2">
          <ModelPicker value={pickedModel} onChange={setNewModel} filter={canRunAgent} className="w-full max-w-none" />
          <Button variant="secondary" size="sm" className="w-full justify-start" onClick={newSession} disabled={!pickedUsable || missing || creating}>
            <Bot />
            New agent session
          </Button>
        </div>
        <nav aria-label="Agent sessions" className="min-h-0 flex-1 overflow-y-auto pb-2">
          {state.loaded && state.sessions.length === 0 && (
            <p className="px-3 py-2 text-xs text-subtle-foreground">No agent sessions in {workspace.name} yet.</p>
          )}
          {state.sessions.map((s) => (
            <SessionRow key={s.id} s={s} active={s.id === selected?.id} state={state} />
          ))}
        </nav>
        <div className="flex items-center gap-2 border-t px-3 py-2">
          <EngineBadge status={status} />
          {status && (status.state === "stopped" || status.state === "crashed") && (
            <Button size="sm" variant="ghost" className="ml-auto" onClick={() => void state.start()}>
              <Play /> Start
            </Button>
          )}
        </div>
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
        {missing && (
          <div className="anim-drop flex items-start gap-2 border-b border-warning/30 bg-warning/[0.06] px-4 py-2 text-xs">
            <AlertTriangle className="mt-px size-3.5 shrink-0 text-warning" />
            <span>{status.message}</span>
          </div>
        )}
        {status?.state === "crashed" && (
          <div className="anim-drop flex items-start gap-2 border-b border-destructive/30 bg-destructive/[0.05] px-4 py-2 text-xs">
            <AlertTriangle className="mt-px size-3.5 shrink-0 text-destructive" />
            <span className="min-w-0 flex-1 break-words">{status.error}</span>
          </div>
        )}

        {selected ? (
          <div className="flex min-h-0 flex-1">
            <div className="flex min-w-0 flex-1 flex-col">
              <div className="flex h-10 shrink-0 items-center gap-3 border-b px-4">
                <h2 className="min-w-0 flex-1 truncate text-[13px] font-medium">{selected.title}</h2>
                <ModelPicker
                  value={selected.model}
                  onChange={(m) => void state.setModel(selected.id, m)}
                  filter={canRunAgent}
                />
                <Button
                  size="sm"
                  variant="ghost"
                  aria-pressed={showLog}
                  className={cn(showLog && "bg-white/[0.06] text-foreground")}
                  onClick={() => setShowLog((v) => !v)}
                >
                  <ScrollText /> Action log
                </Button>
              </div>
              <Transcript
                items={state.transcript}
                busy={selected.busy}
                error={state.lastError}
                footer={
                  sessionPermissions.length > 0 || waitingCommands.length > 0 ? (
                    <div className="flex flex-col gap-3">
                      {waitingCommands.map((r) => (
                        <div key={r.id}>
                          <ApprovalCard
                            run={r}
                            busy={commands.busyId === r.id}
                            onApprove={() => void commands.approve(r.id)}
                            onReject={() => void commands.reject(r.id)}
                            className="m-0"
                          />
                          {commands.actionError?.id === r.id && (
                            <p role="alert" className="anim-drop mt-1.5 text-xs text-destructive">
                              {commands.actionError.message}
                            </p>
                          )}
                        </div>
                      ))}
                      {sessionPermissions.map((p) => (
                        <PermissionCard key={p.id} request={p} onReply={(approve, message) => state.reply(p, approve, message)} />
                      ))}
                    </div>
                  ) : null
                }
                empty={
                  <EmptyHint title="What should the agent do?">
                    It can read {workspace.name}, propose edits and ask to run commands. You see each edit as a diff and
                    each command exactly as it will run, and nothing changes until you approve.
                  </EmptyHint>
                }
              />
              <Composer
                key={selected.id}
                busy={selected.busy}
                disabledReason={disabledReason}
                onSend={(text) => state.prompt(selected.id, text)}
                onStop={() => void state.stop(selected.id)}
              />
            </div>
            {showLog && (
              <aside aria-label="Action log" className="anim-fade flex w-80 shrink-0 flex-col border-l bg-panel">
                <div className="flex h-10 shrink-0 items-center border-b px-3 text-xs font-medium">Action log</div>
                <div className="min-h-0 flex-1 overflow-y-auto">
                  <ActionLog sessionId={selected.id} version={state.logVersion + commands.runs.length} />
                </div>
              </aside>
            )}
          </div>
        ) : (
          state.loaded &&
          (providersLoaded && agentModels.length === 0 ? (
            <EmptyHint title="No model can run an agent yet">
              <p className="mb-3">
                Agent mode needs a model with tool calling. Connect a provider, or mark a model as able to call tools in
                Providers.
              </p>
              <Button size="sm" onClick={() => navigate("providers")}>
                Open Providers
              </Button>
            </EmptyHint>
          ) : (
            <EmptyHint title="Start an agent session">
              <p className="mb-3">
                Choose a model on the left. The agent works in {workspace.name} only, and asks before it changes a file
                or runs a command.
              </p>
              <Button size="sm" variant="primary" onClick={newSession} disabled={!pickedUsable || missing || creating}>
                <Bot />
                New agent session
              </Button>
            </EmptyHint>
          ))
        )}
      </section>
    </div>
  );
}

export function AgentArea() {
  const area = getArea("agent");
  const { current } = useWorkspace();
  const { navigate } = useNavigation();
  return (
    <AreaFrame area={area} meta={current?.name}>
      {current ? (
        <Agent key={current.id} workspace={current} />
      ) : (
        <EmptyHint title="Open a project first">
          <p className="mb-3">The agent works inside one workspace and can't reach files outside it.</p>
          <Button size="sm" onClick={() => navigate("workspace")}>
            Open a folder
          </Button>
        </EmptyHint>
      )}
    </AreaFrame>
  );
}
