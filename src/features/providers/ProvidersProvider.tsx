import { createContext, useCallback, useContext, useEffect, useMemo, useState } from "react";
import { ipc } from "@/core/ipc/client";
import { errorMessage } from "@/core/ipc/errors";
import type { ModelCapabilities, ModelDescriptor, ModelId } from "@/core/models/types";
import type { DefaultModels, ProviderConfig, ProviderId, ProviderInput, ProviderStatus } from "@/core/providers/types";

/**
 * Frontend view of the Rust provider registry. Connection statuses live only in this session;
 * everything else is stored in Rust. API keys pass through here on their way in and are never
 * held in state.
 */
interface ProvidersContextValue {
  available: boolean;
  loaded: boolean;
  loadError: string | null;
  providers: ProviderConfig[];
  models: ModelDescriptor[];
  defaults: DefaultModels;
  statuses: Record<string, ProviderStatus | undefined>;
  /** Provider ids whose model list is being refreshed. */
  refreshing: Record<string, boolean | undefined>;
  refreshErrors: Record<string, string | undefined>;
  create: (input: ProviderInput, apiKey: string | null) => Promise<ProviderConfig>;
  update: (id: ProviderId, input: ProviderInput) => Promise<void>;
  setEnabled: (id: ProviderId, enabled: boolean) => Promise<void>;
  setKey: (id: ProviderId, apiKey: string) => Promise<void>;
  removeKey: (id: ProviderId) => Promise<void>;
  remove: (id: ProviderId) => Promise<void>;
  test: (id: ProviderId) => Promise<void>;
  refresh: (id: ProviderId) => Promise<void>;
  addModel: (id: ProviderId, modelId: string, displayName: string, caps: ModelCapabilities) => Promise<void>;
  setCapabilities: (id: ProviderId, modelId: ModelId, caps: ModelCapabilities | null) => Promise<void>;
  deleteModel: (id: ProviderId, modelId: ModelId) => Promise<void>;
  setDefaults: (defaults: DefaultModels) => Promise<void>;
}

const EMPTY_DEFAULTS: DefaultModels = { chat: null, agent: null, utility: null };

const ProvidersContext = createContext<ProvidersContextValue | null>(null);

function sameKey(m: ModelDescriptor, providerId: string, modelId: string) {
  return m.providerId === providerId && m.modelId === modelId;
}

export function ProvidersProvider({ children }: { children: React.ReactNode }) {
  const available = ipc.isAvailable();
  const [loaded, setLoaded] = useState(false);
  const [loadError, setLoadError] = useState<string | null>(null);
  const [providers, setProviders] = useState<ProviderConfig[]>([]);
  const [models, setModels] = useState<ModelDescriptor[]>([]);
  const [defaults, setDefaultsState] = useState<DefaultModels>(EMPTY_DEFAULTS);
  const [statuses, setStatuses] = useState<Record<string, ProviderStatus | undefined>>({});
  const [refreshing, setRefreshing] = useState<Record<string, boolean | undefined>>({});
  const [refreshErrors, setRefreshErrors] = useState<Record<string, string | undefined>>({});

  useEffect(() => {
    if (!available) return;
    let cancelled = false;
    Promise.all([ipc.providers.list(), ipc.providers.listModels(), ipc.providers.getDefaults()])
      .then(([p, m, d]) => {
        if (cancelled) return;
        setProviders(p);
        setModels(m);
        setDefaultsState(d);
        setLoaded(true);
      })
      .catch((err) => !cancelled && setLoadError(errorMessage(err)));
    return () => {
      cancelled = true;
    };
  }, [available]);

  const putProvider = useCallback((p: ProviderConfig) => {
    setProviders((prev) => (prev.some((x) => x.id === p.id) ? prev.map((x) => (x.id === p.id ? p : x)) : [...prev, p]));
  }, []);

  const putModel = useCallback((m: ModelDescriptor) => {
    setModels((prev) =>
      prev.some((x) => sameKey(x, m.providerId, m.modelId))
        ? prev.map((x) => (sameKey(x, m.providerId, m.modelId) ? m : x))
        : [...prev, m],
    );
  }, []);

  const test = useCallback(async (id: ProviderId) => {
    setStatuses((s) => ({ ...s, [id]: { state: "checking" } }));
    try {
      const status = await ipc.providers.test(id);
      setStatuses((s) => ({ ...s, [id]: status }));
    } catch (err) {
      const checkedAt = new Date().toISOString();
      setStatuses((s) => ({
        ...s,
        [id]: { state: "error", checkedAt, error: { kind: "unknown", message: errorMessage(err) } },
      }));
    }
  }, []);

  const refresh = useCallback(async (id: ProviderId) => {
    setRefreshing((r) => ({ ...r, [id]: true }));
    setRefreshErrors((e) => ({ ...e, [id]: undefined }));
    try {
      const fresh = await ipc.providers.refreshModels(id);
      setModels((prev) => [...prev.filter((m) => m.providerId !== id), ...fresh]);
    } catch (err) {
      setRefreshErrors((e) => ({ ...e, [id]: errorMessage(err) }));
    } finally {
      setRefreshing((r) => ({ ...r, [id]: false }));
    }
  }, []);

  const create = useCallback(
    async (input: ProviderInput, apiKey: string | null) => {
      const p = await ipc.providers.create(input, apiKey);
      putProvider(p);
      // Check the new connection and fetch its models right away.
      void (async () => {
        setStatuses((s) => ({ ...s, [p.id]: { state: "checking" } }));
        const status = await ipc.providers.test(p.id).catch(
          (err): ProviderStatus => ({
            state: "error",
            checkedAt: new Date().toISOString(),
            error: { kind: "unknown", message: errorMessage(err) },
          }),
        );
        setStatuses((s) => ({ ...s, [p.id]: status }));
        if (status.state === "ok") await refresh(p.id);
      })();
      return p;
    },
    [putProvider, refresh],
  );

  const update = useCallback(
    async (id: ProviderId, input: ProviderInput) => {
      putProvider(await ipc.providers.update(id, input));
      // Discovered models may have been dropped when the endpoint changed.
      setModels(await ipc.providers.listModels());
      setStatuses((s) => ({ ...s, [id]: undefined }));
    },
    [putProvider],
  );

  const value = useMemo<ProvidersContextValue>(
    () => ({
      available,
      loaded,
      loadError,
      providers,
      models,
      defaults,
      statuses,
      refreshing,
      refreshErrors,
      create,
      update,
      setEnabled: async (id, enabled) => putProvider(await ipc.providers.setEnabled(id, enabled)),
      setKey: async (id, apiKey) => {
        putProvider(await ipc.providers.setKey(id, apiKey));
        setStatuses((s) => ({ ...s, [id]: undefined }));
      },
      removeKey: async (id) => {
        putProvider(await ipc.providers.removeKey(id));
        setStatuses((s) => ({ ...s, [id]: undefined }));
      },
      remove: async (id) => {
        await ipc.providers.delete(id);
        setProviders((prev) => prev.filter((p) => p.id !== id));
        setModels((prev) => prev.filter((m) => m.providerId !== id));
        setDefaultsState(await ipc.providers.getDefaults());
      },
      test,
      refresh,
      addModel: async (id, modelId, displayName, caps) =>
        putModel(await ipc.providers.addModel(id, modelId, displayName, caps)),
      setCapabilities: async (id, modelId, caps) => putModel(await ipc.providers.setCapabilities(id, modelId, caps)),
      deleteModel: async (id, modelId) => {
        await ipc.providers.deleteModel(id, modelId);
        setModels((prev) => prev.filter((m) => !sameKey(m, id, modelId)));
      },
      setDefaults: async (d) => setDefaultsState(await ipc.providers.setDefaults(d)),
    }),
    [available, loaded, loadError, providers, models, defaults, statuses, refreshing, refreshErrors, create, update, test, refresh, putProvider, putModel],
  );

  return <ProvidersContext.Provider value={value}>{children}</ProvidersContext.Provider>;
}

export function useProviders(): ProvidersContextValue {
  const ctx = useContext(ProvidersContext);
  if (!ctx) throw new Error("useProviders must be used inside ProvidersProvider");
  return ctx;
}
