import { useState } from "react";
import { Button } from "@/components/ui/button";
import { errorMessage } from "@/core/ipc/errors";
import type { ProviderConfig, ProviderInput, ProviderPreset, ProviderProtocol } from "@/core/providers/types";
import { cn } from "@/lib/utils";
import { PROTOCOL_LABELS, presetInfo } from "./presets";
import { ErrorText, Field, inputClass } from "./ui";

function headersToText(headers: Record<string, string>): string {
  return Object.entries(headers)
    .map(([k, v]) => `${k}: ${v}`)
    .join("\n");
}

function parseHeaders(text: string): Record<string, string> | string {
  const out: Record<string, string> = {};
  for (const raw of text.split("\n")) {
    const line = raw.trim();
    if (!line) continue;
    const i = line.indexOf(":");
    if (i <= 0) return `"${line.slice(0, 40)}" should look like Name: value`;
    out[line.slice(0, i).trim()] = line.slice(i + 1).trim();
  }
  return out;
}

/**
 * Create or edit a provider. When creating, the API key is sent once with the request and then
 * forgotten; editing never shows or touches the key (that has its own section).
 */
export function ProviderForm({
  preset,
  existing,
  onSubmit,
  onCancel,
}: {
  preset: ProviderPreset;
  existing?: ProviderConfig;
  onSubmit: (input: ProviderInput, apiKey: string | null) => Promise<void>;
  onCancel: () => void;
}) {
  const info = presetInfo(preset);
  const [name, setName] = useState(existing?.name ?? info.label);
  const [baseUrl, setBaseUrl] = useState(existing?.baseUrl ?? info.baseUrl);
  const [protocol, setProtocol] = useState<ProviderProtocol>(existing?.protocol ?? info.protocol);
  const [apiKey, setApiKey] = useState("");
  const [headersText, setHeadersText] = useState(headersToText(existing?.headers ?? {}));
  const [showAdvanced, setShowAdvanced] = useState(Object.keys(existing?.headers ?? {}).length > 0);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);

  const submit = async (e: React.FormEvent) => {
    e.preventDefault();
    const headers = parseHeaders(headersText);
    if (typeof headers === "string") {
      setError(headers);
      return;
    }
    setBusy(true);
    setError(null);
    try {
      await onSubmit({ name, preset, protocol, baseUrl, headers }, existing ? null : apiKey.trim() || null);
      setApiKey("");
    } catch (err) {
      setError(errorMessage(err));
    } finally {
      setBusy(false);
    }
  };

  const plainHttp = baseUrl.trim().startsWith("http://");

  return (
    <form onSubmit={(e) => void submit(e)} className="space-y-4">
      <Field label="Name">
        <input className={inputClass} value={name} onChange={(e) => setName(e.target.value)} maxLength={80} required />
      </Field>

      {preset === "custom" && (
        <Field label="Protocol" hint="The API shape the endpoint speaks.">
          <select
            className={inputClass}
            value={protocol}
            onChange={(e) => setProtocol(e.target.value as ProviderProtocol)}
          >
            {(Object.keys(PROTOCOL_LABELS) as ProviderProtocol[]).map((p) => (
              <option key={p} value={p}>
                {PROTOCOL_LABELS[p]}
              </option>
            ))}
          </select>
        </Field>
      )}

      <Field
        label="Base URL"
        hint={
          plainHttp
            ? "Over plain http://, Relay only sends an API key to this computer (localhost)."
            : protocol === "openai-compatible"
              ? "Include the version path, e.g. https://host/v1. Relay calls {base}/models."
              : undefined
        }
      >
        <input
          className={cn(inputClass, "font-mono text-xs")}
          value={baseUrl}
          onChange={(e) => setBaseUrl(e.target.value)}
          placeholder="https://…"
          spellCheck={false}
          required
        />
      </Field>

      {!existing && (
        <Field
          label={info.key === "required" ? "API key" : "API key (optional)"}
          hint="Saved in your operating system's credential store. Relay never shows it again."
        >
          <input
            className={cn(inputClass, "font-mono text-xs")}
            type="password"
            value={apiKey}
            onChange={(e) => setApiKey(e.target.value)}
            autoComplete="off"
            spellCheck={false}
          />
        </Field>
      )}

      <div>
        <button
          type="button"
          className="text-xs text-muted-foreground hover:text-foreground"
          onClick={() => setShowAdvanced((v) => !v)}
          aria-expanded={showAdvanced}
        >
          {showAdvanced ? "Hide" : "Show"} extra headers
        </button>
        {showAdvanced && (
          <Field
            label="Extra headers"
            className="mt-2"
            hint="One per line, Name: value. For non-secret headers such as OpenRouter's X-Title. Keys can't go here."
          >
            <textarea
              className={cn(inputClass, "h-20 py-1.5 font-mono text-xs")}
              value={headersText}
              onChange={(e) => setHeadersText(e.target.value)}
              spellCheck={false}
              placeholder="X-Title: Relay"
            />
          </Field>
        )}
      </div>

      {error && <ErrorText>{error}</ErrorText>}

      <div className="flex gap-2">
        <Button type="submit" variant="primary" disabled={busy}>
          {busy ? "Saving…" : existing ? "Save changes" : "Add provider"}
        </Button>
        <Button type="button" variant="ghost" onClick={onCancel} disabled={busy}>
          Cancel
        </Button>
      </div>
    </form>
  );
}
