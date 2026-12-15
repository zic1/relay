import { useState } from "react";
import { errorMessage } from "@/core/ipc/errors";
import type { ModelDescriptor, ModelRef } from "@/core/models/types";
import { canRunAgent } from "@/core/models/types";
import type { DefaultModels as Defaults, ProviderConfig } from "@/core/providers/types";
import { cn } from "@/lib/utils";
import { useProviders } from "./ProvidersProvider";
import { ErrorText, inputClass } from "./ui";

const SLOTS: { key: keyof Defaults; title: string; description: string }[] = [
  { key: "chat", title: "Chat", description: "New conversations start with this model." },
  { key: "agent", title: "Agent", description: "Runs agent tasks. Needs a model that can call tools." },
  { key: "utility", title: "Utility", description: "Small jobs like titles, summaries and commit messages. A cheap, fast model works well." },
];

function encode(ref: ModelRef | null): string {
  return ref ? JSON.stringify([ref.providerId, ref.modelId]) : "";
}

function decode(value: string): ModelRef | null {
  if (!value) return null;
  const [providerId, modelId] = JSON.parse(value) as [ModelRef["providerId"], ModelRef["modelId"]];
  return { providerId, modelId };
}

function problem(ref: ModelRef | null, providers: ProviderConfig[], models: ModelDescriptor[], agent: boolean): string | null {
  if (!ref) return null;
  const provider = providers.find((p) => p.id === ref.providerId);
  const model = models.find((m) => m.providerId === ref.providerId && m.modelId === ref.modelId);
  if (!provider || !model) return `${ref.modelId} is no longer in the model list.`;
  if (!provider.enabled) return `${provider.name} is turned off.`;
  if (agent && !canRunAgent(model)) return `${model.displayName} isn't marked as able to call tools.`;
  return null;
}

/** Default model per role. Stored and validated in Rust. */
export function DefaultModels() {
  const { available, loaded, providers, models, defaults, setDefaults } = useProviders();
  const [error, setError] = useState<string | null>(null);

  if (!available) return <p className="border-y py-3 text-xs text-subtle-foreground">Available in the desktop app.</p>;
  if (!loaded) return <p className="border-y py-3 text-xs text-subtle-foreground">Loading…</p>;
  if (models.length === 0) {
    return (
      <p className="border-y py-3 text-xs text-subtle-foreground">
        Add a provider in Providers first; its models can then be picked here.
      </p>
    );
  }

  const enabled = providers.filter((p) => p.enabled);

  const change = async (key: keyof Defaults, value: string) => {
    setError(null);
    try {
      await setDefaults({ ...defaults, [key]: decode(value) });
    } catch (err) {
      setError(errorMessage(err));
    }
  };

  return (
    <div className="divide-y border-y">
      {SLOTS.map((slot) => {
        const current = defaults[slot.key];
        const agent = slot.key === "agent";
        const issue = problem(current, providers, models, agent);
        const listed = enabled.some((p) => p.id === current?.providerId) &&
          models.some((m) => m.providerId === current?.providerId && m.modelId === current?.modelId);
        return (
          <div key={slot.key} className="flex items-start justify-between gap-6 py-3">
            <div className="min-w-0">
              <div>{slot.title}</div>
              <div className="text-xs text-subtle-foreground">{slot.description}</div>
              {issue && <div className="mt-1 text-xs text-warning">{issue}</div>}
            </div>
            <select
              aria-label={`${slot.title} model`}
              className={cn(inputClass, "h-7 w-64 shrink-0 text-xs")}
              value={encode(current)}
              onChange={(e) => void change(slot.key, e.target.value)}
            >
              <option value="">None</option>
              {current && !listed && <option value={encode(current)}>{current.modelId} (unavailable)</option>}
              {enabled.map((p) => {
                const list = models.filter((m) => m.providerId === p.id);
                if (list.length === 0) return null;
                return (
                  <optgroup key={p.id} label={p.name}>
                    {list.map((m) => {
                      const blocked = agent && !canRunAgent(m);
                      return (
                        <option key={m.modelId} value={encode(m)} disabled={blocked}>
                          {m.displayName}
                          {blocked ? " (no tool calling)" : ""}
                        </option>
                      );
                    })}
                  </optgroup>
                );
              })}
            </select>
          </div>
        );
      })}
      {error && <div className="py-2"><ErrorText>{error}</ErrorText></div>}
    </div>
  );
}
