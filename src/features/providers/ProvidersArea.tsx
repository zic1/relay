import { KeyRound, Plus, SlidersHorizontal } from "lucide-react";
import { useState } from "react";
import { AreaFrame } from "@/app/AreaFrame";
import { getArea } from "@/app/areas";
import { Button } from "@/components/ui/button";
import { errorMessage } from "@/core/ipc/errors";
import type { ProviderConfig, ProviderId, ProviderPreset, ProviderStatus } from "@/core/providers/types";
import { cn } from "@/lib/utils";
import { DefaultModels } from "./DefaultModels";
import { ModelList } from "./ModelList";
import { PRESETS, PROTOCOL_LABELS, presetInfo } from "./presets";
import { ProviderForm } from "./ProviderForm";
import { useProviders } from "./ProvidersProvider";
import { ErrorText, SectionTitle, inputClass } from "./ui";

type Selection = { kind: "provider"; id: ProviderId } | { kind: "new"; preset: ProviderPreset | null } | { kind: "defaults" };

function StatusDot({ status, enabled }: { status: ProviderStatus | undefined; enabled: boolean }) {
  const color = !enabled
    ? "bg-subtle-foreground/40"
    : status?.state === "ok"
      ? "bg-success"
      : status?.state === "error"
        ? "bg-destructive"
        : status?.state === "checking"
          ? "bg-warning animate-pulse"
          : "bg-subtle-foreground/60";
  return <span aria-hidden className={cn("size-1.5 shrink-0 rounded-full", color)} />;
}

function relativeTime(iso: string): string {
  const s = Math.max(0, Math.round((Date.now() - Date.parse(iso)) / 1000));
  if (s < 60) return "just now";
  if (s < 3600) return `${Math.round(s / 60)} min ago`;
  return new Date(iso).toLocaleTimeString();
}

function ConnectionStatus({ provider }: { provider: ProviderConfig }) {
  const { statuses, test } = useProviders();
  const status = statuses[provider.id];
  return (
    <section>
      <SectionTitle
        actions={
          <Button size="sm" onClick={() => void test(provider.id)} disabled={status?.state === "checking"}>
            {status?.state === "checking" ? "Testing…" : "Test connection"}
          </Button>
        }
      >
        Connection
      </SectionTitle>
      <div className="border-y py-3 text-xs">
        {!status && <span className="text-subtle-foreground">Not tested in this session.</span>}
        {status?.state === "checking" && <span className="text-subtle-foreground">Contacting {provider.baseUrl}…</span>}
        {status?.state === "ok" && (
          <span className="text-success">
            Connected · {status.modelCount} model{status.modelCount === 1 ? "" : "s"} listed · {status.latencyMs} ms ·{" "}
            <span className="text-subtle-foreground">{relativeTime(status.checkedAt)}</span>
          </span>
        )}
        {status?.state === "error" && (
          <span className="text-destructive">
            {status.error.message}
            {status.error.retryAfterMs != null && ` Try again in ${Math.ceil(status.error.retryAfterMs / 1000)} s.`}
          </span>
        )}
      </div>
    </section>
  );
}

function ApiKeySection({ provider }: { provider: ProviderConfig }) {
  const { setKey, removeKey } = useProviders();
  const [editing, setEditing] = useState(false);
  const [value, setValue] = useState("");
  const [confirmRemove, setConfirmRemove] = useState(false);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const info = presetInfo(provider.preset);
  const hasKey = provider.auth.kind === "api-key";

  const run = async (fn: () => Promise<void>) => {
    setBusy(true);
    setError(null);
    try {
      await fn();
      setEditing(false);
      setConfirmRemove(false);
      setValue("");
    } catch (err) {
      setError(errorMessage(err));
    } finally {
      setBusy(false);
    }
  };

  return (
    <section>
      <SectionTitle>API key</SectionTitle>
      <div className="space-y-2 border-y py-3 text-xs">
        {hasKey ? (
          <p className="flex items-center gap-2">
            <KeyRound className="size-3.5 text-success" />
            <span>
              Saved in your operating system's credential store as{" "}
              <span className="selectable font-mono text-muted-foreground">
                {provider.auth.kind === "api-key" && provider.auth.secretRef}
              </span>
              . It can be replaced or removed, not viewed.
            </span>
          </p>
        ) : (
          <p className="text-subtle-foreground">
            {info.key === "required" ? "No key saved. This provider needs one." : "No key saved. Not needed for most local servers."}
          </p>
        )}

        {editing ? (
          <form
            className="flex gap-2"
            onSubmit={(e) => {
              e.preventDefault();
              void run(() => setKey(provider.id, value));
            }}
          >
            <input
              className={cn(inputClass, "h-7 font-mono text-xs")}
              type="password"
              value={value}
              onChange={(e) => setValue(e.target.value)}
              autoComplete="off"
              spellCheck={false}
              autoFocus
              aria-label="API key"
            />
            <Button size="sm" type="submit" variant="primary" disabled={busy || !value.trim()}>
              Save key
            </Button>
            <Button size="sm" variant="ghost" onClick={() => (setEditing(false), setValue(""))}>
              Cancel
            </Button>
          </form>
        ) : confirmRemove ? (
          <div className="flex items-center gap-2">
            <span>Remove the key from the credential store?</span>
            <Button size="sm" variant="danger" disabled={busy} onClick={() => void run(() => removeKey(provider.id))}>
              Remove key
            </Button>
            <Button size="sm" variant="ghost" onClick={() => setConfirmRemove(false)}>
              Cancel
            </Button>
          </div>
        ) : (
          <div className="flex gap-2">
            <Button size="sm" onClick={() => setEditing(true)}>
              {hasKey ? "Replace key" : "Add key"}
            </Button>
            {hasKey && (
              <Button size="sm" variant="ghost" onClick={() => setConfirmRemove(true)}>
                Remove key
              </Button>
            )}
          </div>
        )}
        {error && <ErrorText>{error}</ErrorText>}
      </div>
    </section>
  );
}

function ProviderDetail({ provider, onDeleted }: { provider: ProviderConfig; onDeleted: () => void }) {
  const { update, setEnabled, remove } = useProviders();
  const [editing, setEditing] = useState(false);
  const [confirmDelete, setConfirmDelete] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const info = presetInfo(provider.preset);

  const run = (fn: () => Promise<void>) => fn().catch((err) => setError(errorMessage(err)));

  return (
    <div className="mx-auto w-full max-w-3xl space-y-8 px-8 py-6">
      <header className="flex items-start justify-between gap-4">
        <div className="min-w-0">
          <h2 className="truncate text-base font-medium">{provider.name}</h2>
          <p className="mt-0.5 text-xs text-subtle-foreground">
            {info.label} · {PROTOCOL_LABELS[provider.protocol]} ·{" "}
            <span className="selectable font-mono">{provider.baseUrl}</span>
          </p>
          {Object.keys(provider.headers).length > 0 && (
            <p className="mt-0.5 font-mono text-2xs text-subtle-foreground">
              + {Object.keys(provider.headers).join(", ")}
            </p>
          )}
        </div>
        <div className="flex shrink-0 items-center gap-2">
          <label className="flex items-center gap-1.5 text-xs text-muted-foreground">
            <input
              type="checkbox"
              checked={provider.enabled}
              onChange={(e) => void run(() => setEnabled(provider.id, e.target.checked))}
              className="accent-[var(--primary)]"
            />
            Enabled
          </label>
          <Button size="sm" onClick={() => setEditing((v) => !v)}>
            Edit
          </Button>
          <Button size="sm" variant="ghost" onClick={() => setConfirmDelete(true)}>
            Delete
          </Button>
        </div>
      </header>

      {confirmDelete && (
        <div className="flex flex-wrap items-center gap-2 rounded-md border border-destructive/40 bg-destructive/[0.06] p-3 text-xs">
          <span className="mr-auto">
            Delete {provider.name}?{" "}
            {provider.auth.kind === "api-key"
              ? "Its key is removed from the credential store and its models from Relay."
              : "Its models are removed from Relay."}
          </span>
          <Button
            size="sm"
            variant="danger"
            onClick={() =>
              void run(async () => {
                await remove(provider.id);
                onDeleted();
              })
            }
          >
            Delete provider
          </Button>
          <Button size="sm" variant="ghost" onClick={() => setConfirmDelete(false)}>
            Cancel
          </Button>
        </div>
      )}
      {error && <ErrorText>{error}</ErrorText>}

      {!provider.enabled && (
        <p className="text-xs text-subtle-foreground">Turned off: its models aren't offered anywhere in Relay.</p>
      )}

      {editing ? (
        <section>
          <SectionTitle>Edit provider</SectionTitle>
          <ProviderForm
            preset={provider.preset}
            existing={provider}
            onSubmit={async (input) => {
              await update(provider.id, input);
              setEditing(false);
            }}
            onCancel={() => setEditing(false)}
          />
        </section>
      ) : (
        <>
          <ConnectionStatus provider={provider} />
          <ApiKeySection provider={provider} />
          <ModelList provider={provider} />
        </>
      )}
    </div>
  );
}

function NewProvider({ preset, onPick, onCreated, onCancel }: {
  preset: ProviderPreset | null;
  onPick: (preset: ProviderPreset) => void;
  onCreated: (id: ProviderId) => void;
  onCancel: () => void;
}) {
  const { create } = useProviders();
  return (
    <div className="mx-auto w-full max-w-2xl px-8 py-6">
      <h2 className="mb-1 text-base font-medium">Add a provider</h2>
      <p className="mb-5 text-xs text-subtle-foreground">
        Keys are stored in your operating system's credential store, never in Relay's database. Relay only contacts a
        provider when you test it, refresh its models or use one of them.
      </p>
      {preset === null ? (
        <div className="grid grid-cols-2 gap-2">
          {PRESETS.map((p) => (
            <button
              key={p.preset}
              type="button"
              onClick={() => onPick(p.preset)}
              className="rounded-md border p-3 text-left hover:border-border-strong hover:bg-white/[0.02]"
            >
              <span className="block text-[13px]">{p.label}</span>
              <span className="text-xs text-subtle-foreground">{p.blurb}</span>
            </button>
          ))}
        </div>
      ) : (
        <>
          <button type="button" className="mb-4 text-xs text-muted-foreground hover:text-foreground" onClick={onCancel}>
            ← All providers
          </button>
          <ProviderForm
            key={preset}
            preset={preset}
            onSubmit={async (input, apiKey) => {
              const p = await create(input, apiKey);
              onCreated(p.id);
            }}
            onCancel={onCancel}
          />
        </>
      )}
    </div>
  );
}

export function ProvidersArea() {
  const area = getArea("providers");
  const { available, loaded, loadError, providers, statuses } = useProviders();
  const [selection, setSelection] = useState<Selection | null>(null);

  const first = providers[0];
  const selected: Selection = selection ?? (first ? { kind: "provider", id: first.id } : { kind: "new", preset: null });
  const current = selected.kind === "provider" ? providers.find((p) => p.id === selected.id) : undefined;

  let body: React.ReactNode;
  if (!available) {
    body = <p className="p-8 text-xs text-subtle-foreground">Providers are configured in the desktop app.</p>;
  } else if (loadError) {
    body = <div className="p-8"><ErrorText>{loadError}</ErrorText></div>;
  } else if (!loaded) {
    body = <p className="p-8 text-xs text-subtle-foreground">Loading…</p>;
  } else {
    body = (
      <div className="flex h-full min-h-0">
        <nav aria-label="Providers" className="flex w-56 shrink-0 flex-col border-r">
          <ul className="min-h-0 flex-1 overflow-auto p-1.5">
            {providers.map((p) => (
              <li key={p.id}>
                <button
                  type="button"
                  onClick={() => setSelection({ kind: "provider", id: p.id })}
                  aria-current={current?.id === p.id ? "page" : undefined}
                  className={cn(
                    "flex w-full items-center gap-2 rounded-sm px-2 py-1.5 text-left hover:bg-white/[0.04]",
                    current?.id === p.id && "bg-white/[0.06]",
                    !p.enabled && "text-subtle-foreground",
                  )}
                >
                  <StatusDot status={statuses[p.id]} enabled={p.enabled} />
                  <span className="min-w-0 flex-1 truncate">{p.name}</span>
                  {p.auth.kind === "api-key" && <KeyRound className="size-3 shrink-0 text-subtle-foreground" aria-label="Key saved" />}
                </button>
              </li>
            ))}
            {providers.length > 0 && <li className="my-1.5 border-t" aria-hidden />}
            <li>
              <button
                type="button"
                onClick={() => setSelection({ kind: "defaults" })}
                aria-current={selected.kind === "defaults" ? "page" : undefined}
                className={cn(
                  "flex w-full items-center gap-2 rounded-sm px-2 py-1.5 text-left text-muted-foreground hover:bg-white/[0.04]",
                  selected.kind === "defaults" && "bg-white/[0.06] text-foreground",
                )}
              >
                <SlidersHorizontal className="size-3.5" /> Default models
              </button>
            </li>
          </ul>
          <div className="border-t p-2">
            <Button size="sm" className="w-full" onClick={() => setSelection({ kind: "new", preset: null })}>
              <Plus /> Add provider
            </Button>
          </div>
        </nav>
        <div className="min-w-0 flex-1 overflow-auto">
          {selected.kind === "new" && (
            <NewProvider
              preset={selected.preset}
              onPick={(preset) => setSelection({ kind: "new", preset })}
              onCreated={(id) => setSelection({ kind: "provider", id })}
              onCancel={() => setSelection(selected.preset ? { kind: "new", preset: null } : null)}
            />
          )}
          {selected.kind === "defaults" && (
            <div className="mx-auto w-full max-w-2xl px-8 py-6">
              <h2 className="mb-1 text-base font-medium">Default models</h2>
              <p className="mb-5 text-xs text-subtle-foreground">Which model Relay uses for each kind of work.</p>
              <DefaultModels />
            </div>
          )}
          {selected.kind === "provider" && current && (
            <ProviderDetail key={current.id} provider={current} onDeleted={() => setSelection(null)} />
          )}
        </div>
      </div>
    );
  }

  return (
    <AreaFrame area={area} meta={loaded && providers.length > 0 ? `${providers.length} provider${providers.length === 1 ? "" : "s"}` : undefined}>
      {body}
    </AreaFrame>
  );
}
