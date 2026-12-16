import { createContext, useCallback, useContext, useEffect, useMemo, useState } from "react";
import { ipc } from "@/core/ipc/client";
import { type Appearance, DEFAULT_APPEARANCE } from "@/core/settings/types";

interface AppearanceContextValue {
  appearance: Appearance;
  /** Saves in Rust (which validates and applies the zoom), then applies the rest here. */
  setAppearance: (a: Appearance) => Promise<void>;
  available: boolean;
}

const AppearanceContext = createContext<AppearanceContextValue | null>(null);

/** The code font size is a CSS variable so every monospace surface follows it. */
function apply(a: Appearance) {
  const root = document.documentElement;
  root.style.setProperty("--code-font-size", `${a.codeFontSize}px`);
  root.classList.toggle("reduce-motion", a.motion === "reduce");
}

export function AppearanceProvider({ children }: { children: React.ReactNode }) {
  const available = ipc.isAvailable();
  const [appearance, setState] = useState<Appearance>(DEFAULT_APPEARANCE);

  useEffect(() => {
    apply(DEFAULT_APPEARANCE);
    if (!available) return;
    ipc.settings
      .appearance()
      .then((a) => {
        setState(a);
        apply(a);
      })
      // Defaults stay: appearance is not worth an error screen.
      .catch(() => undefined);
  }, [available]);

  const setAppearance = useCallback(async (a: Appearance) => {
    const saved = await ipc.settings.setAppearance(a);
    setState(saved);
    apply(saved);
  }, []);

  const value = useMemo(() => ({ appearance, setAppearance, available }), [appearance, setAppearance, available]);
  return <AppearanceContext.Provider value={value}>{children}</AppearanceContext.Provider>;
}

export function useAppearance(): AppearanceContextValue {
  const ctx = useContext(AppearanceContext);
  if (!ctx) throw new Error("useAppearance must be used inside AppearanceProvider");
  return ctx;
}
