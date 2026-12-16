import { Minus, Plus } from "lucide-react";
import { useState } from "react";
import { Button } from "@/components/ui/button";
import { errorMessage } from "@/core/ipc/errors";
import { type Appearance, CODE_FONT_MAX, CODE_FONT_MIN, ZOOM_STEPS } from "@/core/settings/types";
import { useAppearance } from "./AppearanceProvider";
import { Segmented } from "./controls";

const SAMPLE = `fn main() {\n    println!("Hello, Relay");\n}`;

function Row({ title, description, children }: { title: string; description: string; children: React.ReactNode }) {
  return (
    <div className="flex items-center justify-between gap-6 py-3">
      <div>
        <div className="text-[13px]">{title}</div>
        <div className="text-xs text-subtle-foreground">{description}</div>
      </div>
      <div className="shrink-0">{children}</div>
    </div>
  );
}

export function AppearanceSettings() {
  const { appearance, setAppearance, available } = useAppearance();
  const [error, setError] = useState<string | null>(null);

  const update = async (patch: Partial<Appearance>) => {
    setError(null);
    try {
      await setAppearance({ ...appearance, ...patch });
    } catch (err) {
      setError(errorMessage(err));
    }
  };

  if (!available) {
    return <p className="border-y py-3 text-xs text-subtle-foreground">Available in the desktop app.</p>;
  }

  const size = appearance.codeFontSize;
  return (
    <div className="divide-y border-y">
      <Row title="Interface size" description="Zooms everything in the window.">
        <Segmented
          label="Interface size"
          value={appearance.zoomPercent}
          options={ZOOM_STEPS.map((z) => ({ value: z, label: `${z}%` }))}
          onChange={(z) => void update({ zoomPercent: z })}
        />
      </Row>
      <div className="py-3">
        <Row title="Code font size" description="The editor, diffs and terminals.">
          <div className="flex items-center gap-1">
            <Button
              size="icon"
              variant="ghost"
              aria-label="Smaller code font"
              disabled={size <= CODE_FONT_MIN}
              onClick={() => void update({ codeFontSize: size - 1 })}
            >
              <Minus />
            </Button>
            <span className="w-12 text-center text-xs tabular-nums" aria-live="polite">
              {size} px
            </span>
            <Button
              size="icon"
              variant="ghost"
              aria-label="Larger code font"
              disabled={size >= CODE_FONT_MAX}
              onClick={() => void update({ codeFontSize: size + 1 })}
            >
              <Plus />
            </Button>
          </div>
        </Row>
        <pre
          aria-hidden
          className="mt-1 rounded-md border bg-panel px-3 py-2 font-mono text-[length:var(--code-font-size,13px)] leading-[1.6] text-muted-foreground"
        >
          {SAMPLE}
        </pre>
      </div>
      <Row title="Motion" description="Turn off animations and transitions, or follow your system's setting.">
        <Segmented
          label="Motion"
          value={appearance.motion}
          options={[
            { value: "system", label: "Follow system" },
            { value: "reduce", label: "Reduce" },
          ]}
          onChange={(m) => void update({ motion: m })}
        />
      </Row>
      <p className="py-3 text-xs text-subtle-foreground">Relay has one theme, dark graphite. A light theme isn't available.</p>
      {error && (
        <p role="alert" className="py-2 text-xs text-destructive">
          {error}
        </p>
      )}
    </div>
  );
}
