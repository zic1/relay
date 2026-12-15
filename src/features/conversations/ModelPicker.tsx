import type { ModelDescriptor, ModelRef } from "@/core/models/types";
import { sameModel } from "@/core/models/types";
import { useProviders } from "@/features/providers/ProvidersProvider";
import { cn } from "@/lib/utils";

const SEP = "\u0000";

function keyOf(m: ModelRef) {
  return `${m.providerId}${SEP}${m.modelId}`;
}

/** What the picker says about a model's limits, so nobody expects what it can't do. */
function note(m: ModelDescriptor) {
  return m.capabilities.streaming ? "" : " · answers all at once";
}

/**
 * Chooses a conversation's model from the enabled providers. A model that is gone (or whose
 * provider is off) stays visible as the current value, marked unavailable.
 */
export function ModelPicker({
  value,
  onChange,
  className,
  filter,
}: {
  value: ModelRef | null;
  onChange: (model: ModelRef) => void;
  className?: string;
  /** Only offer models that pass (agent mode offers tool-calling models only). */
  filter?: (model: ModelDescriptor) => boolean;
}) {
  const { providers, models } = useProviders();
  const enabled = providers.filter((p) => p.enabled);
  const usable = value
    ? models.find((m) => sameModel(m, value) && enabled.some((p) => p.id === m.providerId) && (!filter || filter(m)))
    : undefined;

  return (
    <select
      aria-label="Model"
      value={value ? keyOf(value) : ""}
      onChange={(e) => {
        const [providerId, modelId] = e.target.value.split(SEP);
        const m = models.find((x) => x.providerId === providerId && x.modelId === modelId);
        if (m) onChange({ providerId: m.providerId, modelId: m.modelId });
      }}
      className={cn(
        "h-7 max-w-64 min-w-0 rounded-md border border-border-strong bg-raised px-2 text-xs outline-none focus:border-ring",
        value && !usable && "text-warning",
        className,
      )}
    >
      {!value && (
        <option value="" disabled>
          Choose a model
        </option>
      )}
      {value && !usable && <option value={keyOf(value)}>{value.modelId} (unavailable)</option>}
      {enabled.map((p) => {
        const list = models.filter((m) => m.providerId === p.id && (!filter || filter(m)));
        if (list.length === 0) return null;
        return (
          <optgroup key={p.id} label={p.name}>
            {list.map((m) => (
              <option key={keyOf(m)} value={keyOf(m)}>
                {m.displayName}
                {note(m)}
              </option>
            ))}
          </optgroup>
        );
      })}
    </select>
  );
}
