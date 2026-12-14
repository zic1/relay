import { createContext, useCallback, useContext, useEffect, useMemo, useState } from "react";
import { AREAS, type AreaId } from "./areas";

interface NavigationState {
  active: AreaId;
  navigate: (area: AreaId) => void;
}

const NavigationContext = createContext<NavigationState | null>(null);

const STORAGE_KEY = "relay.nav.lastArea";

function initialArea(): AreaId {
  const stored = localStorage.getItem(STORAGE_KEY);
  return AREAS.some((a) => a.id === stored) ? (stored as AreaId) : "workspace";
}

export function NavigationProvider({ children }: { children: React.ReactNode }) {
  const [active, setActive] = useState<AreaId>(initialArea);

  const navigate = useCallback((area: AreaId) => {
    setActive(area);
    localStorage.setItem(STORAGE_KEY, area);
  }, []);

  // Ctrl+1…5 and Ctrl+, switch areas (⌘ on macOS).
  useEffect(() => {
    const onKeyDown = (event: KeyboardEvent) => {
      if (!(event.ctrlKey || event.metaKey) || event.altKey || event.shiftKey) return;
      const area = AREAS.find((a) => a.shortcutKey === event.key);
      if (!area) return;
      event.preventDefault();
      navigate(area.id);
    };
    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, [navigate]);

  const value = useMemo(() => ({ active, navigate }), [active, navigate]);
  return <NavigationContext.Provider value={value}>{children}</NavigationContext.Provider>;
}

export function useNavigation(): NavigationState {
  const ctx = useContext(NavigationContext);
  if (!ctx) throw new Error("useNavigation must be used inside NavigationProvider");
  return ctx;
}

export const modKeyLabel = navigator.platform.toLowerCase().includes("mac") ? "⌘" : "Ctrl";
