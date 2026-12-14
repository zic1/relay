import { useEffect, useRef } from "react";
import { characterSprite, SPRITE_H, SPRITE_W } from "./art/character";
import type { Appearance } from "./engine/agents";

/** A crisp, scaled-up portrait of a character (front-facing, standing). */
export function Avatar({ appearance, scale = 2, crop = false }: { appearance: Appearance; scale?: number; crop?: boolean }) {
  const ref = useRef<HTMLCanvasElement>(null);
  // A head-and-shoulders crop for small list rows.
  const h = crop ? 17 : SPRITE_H;
  useEffect(() => {
    const ctx = ref.current?.getContext("2d");
    if (!ctx) return;
    ctx.imageSmoothingEnabled = false;
    ctx.clearRect(0, 0, SPRITE_W, h);
    ctx.drawImage(characterSprite(appearance, "down", "stand", 0, false), 0, 0);
  }, [appearance, h]);
  return (
    <canvas
      ref={ref}
      width={SPRITE_W}
      height={h}
      aria-hidden
      style={{ width: SPRITE_W * scale, height: h * scale, imageRendering: "pixelated" }}
    />
  );
}
