import type * as React from "react";
import { cn } from "@/lib/utils";

type Variant = "primary" | "secondary" | "ghost" | "danger";
type Size = "sm" | "md" | "icon";

const variants: Record<Variant, string> = {
  primary: "bg-primary text-primary-foreground hover:bg-primary/90",
  secondary: "border border-border-strong bg-raised text-foreground hover:bg-accent",
  ghost: "text-muted-foreground hover:bg-white/[0.05] hover:text-foreground",
  danger: "bg-destructive/90 text-white hover:bg-destructive",
};

const sizes: Record<Size, string> = {
  sm: "h-6 gap-1.5 rounded-sm px-2 text-xs",
  md: "h-8 gap-2 rounded-md px-3 text-[13px]",
  icon: "size-6 rounded-sm",
};

export function Button({
  variant = "secondary",
  size = "md",
  className,
  type = "button",
  ...props
}: React.ComponentProps<"button"> & { variant?: Variant; size?: Size }) {
  return (
    <button
      type={type}
      className={cn(
        "inline-flex shrink-0 items-center justify-center font-medium whitespace-nowrap",
        "transition-[color,background-color,border-color,opacity,scale] duration-150 ease-out active:scale-[0.96]",
        "disabled:pointer-events-none disabled:opacity-40 [&_svg]:size-3.5 [&_svg]:shrink-0",
        variants[variant],
        sizes[size],
        className,
      )}
      {...props}
    />
  );
}
