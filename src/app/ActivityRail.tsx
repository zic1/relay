import { Kbd } from "@/components/ui/kbd";
import { Tooltip, TooltipContent, TooltipTrigger } from "@/components/ui/tooltip";
import { cn } from "@/lib/utils";
import { AREAS, type AreaDefinition } from "./areas";
import { modKeyLabel, useNavigation } from "./navigation";

function RailButton({ area }: { area: AreaDefinition }) {
  const { active, navigate } = useNavigation();
  const selected = active === area.id;
  const Icon = area.icon;
  return (
    <Tooltip>
      <TooltipTrigger asChild>
        <button
          type="button"
          aria-label={area.label}
          aria-current={selected ? "page" : undefined}
          onClick={() => navigate(area.id)}
          className={cn(
            "relative flex size-9 items-center justify-center rounded-md text-subtle-foreground transition-[color,background-color,scale] duration-150 active:scale-90",
            "hover:bg-white/[0.04] hover:text-foreground",
            selected && "bg-white/[0.06] text-foreground",
          )}
        >
          {/* Accent tick on the rail edge marks the active area. */}
          <span
            aria-hidden
            className={cn(
              "absolute -left-[6px] h-4 w-[2px] rounded-full bg-primary transition-all duration-200",
              selected ? "opacity-100" : "h-0 opacity-0",
            )}
          />
          <Icon className="size-[18px]" strokeWidth={1.6} />
        </button>
      </TooltipTrigger>
      <TooltipContent side="right">
        {area.label}
        <Kbd>
          {modKeyLabel}
          +{area.shortcutKey}
        </Kbd>
      </TooltipContent>
    </Tooltip>
  );
}

export function ActivityRail() {
  const primary = AREAS.filter((a) => a.group === "primary");
  const system = AREAS.filter((a) => a.group === "system");
  return (
    <nav aria-label="Areas" className="flex w-12 shrink-0 flex-col items-center gap-1 bg-canvas py-2">
      <div className="mb-2 flex size-9 items-center justify-center" aria-hidden>
        <RelayMark />
      </div>
      {primary.map((area) => (
        <RailButton key={area.id} area={area} />
      ))}
      <div className="flex-1" />
      {system.map((area) => (
        <RailButton key={area.id} area={area} />
      ))}
    </nav>
  );
}

function RelayMark() {
  return (
    <svg viewBox="0 0 512 512" className="size-5">
      <path
        d="M160 352V160h112a64 64 0 0 1 0 128h-48l96 64"
        fill="none"
        stroke="var(--primary)"
        strokeWidth="44"
        strokeLinecap="round"
        strokeLinejoin="round"
      />
      <circle cx="368" cy="352" r="28" fill="var(--primary)" />
    </svg>
  );
}
