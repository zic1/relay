import { ChevronRight, Plus, RefreshCw } from "lucide-react";
import { useMemo, useState } from "react";
import { Button } from "@/components/ui/button";
import { errorMessage } from "@/core/ipc/errors";
import type { CapabilitySource, ModelCapabilities, ModelDescriptor } from "@/core/models/types";
import { UNKNOWN_CAPABILITIES } from "@/core/models/types";
import type { ProviderConfig } from "@/core/providers/types";
import { cn } from "@/lib/utils";
import { useProviders } from "./ProvidersProvider";
import { ErrorText, Field, SectionTitle, formatTokens, inputClass } from "./ui";

const FLAGS: { key: keyof Omit<ModelCapabilities, "contextWindow" | "maxOutputTokens">; label: string; short: string }[] = [
  { key: "toolCalling", label: "Tool calling", short: "Tools" },
  { key: "parallelToolCalls", label: "Parallel tool calls", short: "Parallel" },
  { key: "vision", label: "Image input", short: "Vision" },
  { key: "reasoning", label: "Reasoning / thinking", short: "Reasoning" },
  { key: "structuredOutput", label: "Structured output (JSON schema)", short: "JSON" },
  { key: "streaming", label: "Streaming", short: "Streaming" },
  { key: "systemPrompt", label: "System prompt", short: "System" },
];

const SOURCE_LABEL: Record<CapabilitySource, string> = {
  user: "set by you",
  discovered: "from provider",
  builtin: "built-in",
  unknown: "unknown",
};

const CHIP_FLAGS = new Set(["toolCalling", "vision", "reasoning", "structuredOutput"]);

function Chips({ caps }: { caps: ModelCapabilities }) {
  const ctx = formatTokens(caps.contextWindow);
  return (
    <span className="flex flex-wrap gap-1">
      {FLAGS.filter((f) => CHIP_FLAGS.has(f.key) && caps[f.key]).map((f) => (
        <span key={f.key} className="rounded-sm bg-white/[0.06] px-1.5 py-px text-2xs text-muted-foreground">
          {f.short}
        </span>
      ))}
      {ctx && <span className="rounded-sm bg-white/[0.06] px-1.5 py-px font-mono text-2xs text-muted-foreground">{ctx}</span>}
    </span>
  );
}

function parseLimit(text: string): number | null | "invalid" {
  const t = text.trim().replace(/[,_\s]/g, "");
  if (!t) return null;
  const n = Number(t);
  return Number.isInteger(n) && n > 0 ? n : "invalid";
}

function CapabilityEditor({
  initial,
  onSave,
  saveLabel,
  extra,
}: {
  initial: ModelCapabilities;
  onSave: (caps: ModelCapabilities) => Promise<void>;
  saveLabel: string;
  extra?: React.ReactNode;
}) {
  const [caps, setCaps] = useState(initial);
  const [ctx, setCtx] = useState(initial.contextWindow?.toString() ?? "");
  const [maxOut, setMaxOut] = useState(initial.maxOutputTokens?.toString() ?? "");
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);

  const save = async () => {
    const contextWindow = parseLimit(ctx);
    const maxOutputTokens = parseLimit(maxOut);
    if (contextWindow === "invalid" || maxOutputTokens === "invalid") {
      setError("Token limits must be whole numbers, or empty if unknown.");
      return;
    }
    setBusy(true);
    setError(null);
    try {
      await onSave({ ...caps, contextWindow, maxOutputTokens });
    } catch (err) {
      setError(errorMessage(err));
    } finally {
      setBusy(false);
    }
  };

  return (
    <div className="space-y-3">
      <div className="grid grid-cols-2 gap-x-4 gap-y-1.5">
        {FLAGS.map((f) => (
          <label key={f.key} className="flex items-center gap-2 text-xs">
            <input
              type="checkbox"
              checked={caps[f.key]}
              onChange={(e) => setCaps((c) => ({ ...c, [f.key]: e.target.checked }))}
              className="accent-[var(--primary)]"
            />
            {f.label}
          </label>
        ))}
      </div>
      <div className="grid grid-cols-2 gap-3">
        <Field label="Context window (tokens)">
          <input className={cn(inputClass, "h-7 font-mono text-xs")} value={ctx} onChange={(e) => setCtx(e.target.value)} placeholder="unknown" inputMode="numeric" />
        </Field>
        <Field label="Max output (tokens)">
          <input className={cn(inputClass, "h-7 font-mono text-xs")} value={maxOut} onChange={(e) => setMaxOut(e.target.value)} placeholder="unknown" inputMode="numeric" />
        </Field>
      </div>
      {error && <ErrorText>{error}</ErrorText>}
      <div className="flex flex-wrap gap-2">
        <Button size="sm" variant="primary" onClick={() => void save()} disabled={busy}>
          {saveLabel}
        </Button>
        {extra}
      </div>
    </div>
  );
}

function ModelRow({ model, open, onToggle }: { model: ModelDescriptor; open: boolean; onToggle: () => void }) {
  const { setCapabilities, deleteModel } = useProviders();
  const [error, setError] = useState<string | null>(null);
  const run = (fn: () => Promise<void>) => fn().catch((err) => setError(errorMessage(err)));

  return (
    <li className="border-b last:border-b-0">
      <button
        type="button"
        onClick={onToggle}
        aria-expanded={open}
        className="flex w-full items-center gap-3 px-2 py-2 text-left hover:bg-white/[0.02]"
      >
        <ChevronRight className={cn("size-3.5 shrink-0 text-subtle-foreground transition-transform", open && "rotate-90")} />
        <span className="min-w-0 flex-1">
          <span className="block truncate text-[13px]">{model.displayName}</span>
          {model.displayName !== model.modelId && (
            <span className="selectable block truncate font-mono text-2xs text-subtle-foreground">{model.modelId}</span>
          )}
        </span>
        <Chips caps={model.capabilities} />
        <span className="w-24 shrink-0 text-right text-2xs text-subtle-foreground">
          {model.manual ? "added by you" : SOURCE_LABEL[model.capabilitySource]}
        </span>
      </button>
      {open && (
        <div className="border-t bg-white/[0.015] px-8 py-3">
          {model.capabilitySource === "unknown" && !model.manual && (
            <p className="mb-3 text-xs text-subtle-foreground">
              The provider doesn't say what this model supports, so Relay assumes nothing. Tick what it can do.
            </p>
          )}
          <CapabilityEditor
            key={`${model.capabilitySource}-${JSON.stringify(model.capabilities)}`}
            initial={model.capabilities}
            saveLabel="Save capabilities"
            onSave={(caps) => setCapabilities(model.providerId, model.modelId, caps)}
            extra={
              <>
                {model.capabilitySource === "user" && model.detected && (
                  <Button size="sm" variant="ghost" onClick={() => void run(() => setCapabilities(model.providerId, model.modelId, null))}>
                    Reset to detected values
                  </Button>
                )}
                {model.manual && (
                  <Button size="sm" variant="ghost" onClick={() => void run(() => deleteModel(model.providerId, model.modelId))}>
                    Remove model
                  </Button>
                )}
              </>
            }
          />
          {error && <div className="mt-2"><ErrorText>{error}</ErrorText></div>}
        </div>
      )}
    </li>
  );
}

function AddModel({ provider, onDone }: { provider: ProviderConfig; onDone: () => void }) {
  const { addModel } = useProviders();
  const [modelId, setModelId] = useState("");
  const [displayName, setDisplayName] = useState("");
  return (
    <div className="mb-3 rounded-md border p-3">
      <div className="mb-3 grid grid-cols-2 gap-3">
        <Field label="Model id" hint="Exactly as the provider names it.">
          <input className={cn(inputClass, "font-mono text-xs")} value={modelId} onChange={(e) => setModelId(e.target.value)} spellCheck={false} autoFocus />
        </Field>
        <Field label="Display name (optional)">
          <input className={inputClass} value={displayName} onChange={(e) => setDisplayName(e.target.value)} maxLength={80} />
        </Field>
      </div>
      <CapabilityEditor
        initial={UNKNOWN_CAPABILITIES}
        saveLabel="Add model"
        onSave={async (caps) => {
          await addModel(provider.id, modelId, displayName, caps);
          onDone();
        }}
        extra={
          <Button size="sm" variant="ghost" onClick={onDone}>
            Cancel
          </Button>
        }
      />
    </div>
  );
}

export function ModelList({ provider }: { provider: ProviderConfig }) {
  const { models, refresh, refreshing, refreshErrors } = useProviders();
  const [filter, setFilter] = useState("");
  const [openId, setOpenId] = useState<string | null>(null);
  const [adding, setAdding] = useState(false);

  const mine = useMemo(() => models.filter((m) => m.providerId === provider.id), [models, provider.id]);
  const shown = useMemo(() => {
    const q = filter.trim().toLowerCase();
    return q ? mine.filter((m) => m.modelId.toLowerCase().includes(q) || m.displayName.toLowerCase().includes(q)) : mine;
  }, [mine, filter]);
  const busy = refreshing[provider.id] ?? false;
  const refreshError = refreshErrors[provider.id];

  return (
    <section>
      <SectionTitle
        actions={
          <>
            <Button size="sm" variant="ghost" onClick={() => setAdding((v) => !v)}>
              <Plus /> Add model
            </Button>
            <Button size="sm" onClick={() => void refresh(provider.id)} disabled={busy}>
              <RefreshCw className={cn(busy && "animate-spin")} /> {busy ? "Refreshing…" : "Refresh list"}
            </Button>
          </>
        }
      >
        Models{mine.length > 0 && ` · ${mine.length}`}
      </SectionTitle>

      {refreshError && <div className="mb-2"><ErrorText>{refreshError}</ErrorText></div>}
      {adding && <AddModel provider={provider} onDone={() => setAdding(false)} />}

      {mine.length > 8 && (
        <input
          className={cn(inputClass, "mb-2 h-7 text-xs")}
          value={filter}
          onChange={(e) => setFilter(e.target.value)}
          placeholder={`Filter ${mine.length} models`}
          aria-label="Filter models"
        />
      )}

      {mine.length === 0 ? (
        <p className="border-y py-3 text-xs text-subtle-foreground">
          {busy
            ? "Fetching the provider's models…"
            : "No models yet. Refresh the list to fetch them from the provider, or add one by hand."}
        </p>
      ) : (
        <ul className="border-y">
          {shown.map((m) => {
            const key = `${m.providerId}/${m.modelId}`;
            return <ModelRow key={key} model={m} open={openId === key} onToggle={() => setOpenId(openId === key ? null : key)} />;
          })}
          {shown.length === 0 && <li className="py-3 text-xs text-subtle-foreground">No models match.</li>}
        </ul>
      )}
    </section>
  );
}
