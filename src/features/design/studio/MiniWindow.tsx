import { type CSSProperties, useMemo } from "react";
import { NovaMark } from "@/components/brand/NovaMark";
import { resolveAccentColor } from "@/design/accent";
import { gradientCss, tintedGlass, UI_FONTS } from "@/design/backdrop";
import type { LookSettings } from "@/design/looks";
import { CrossFade } from "./CrossFade";

/** Where the window's background comes from when the look has no gradient of its own. */
const NOVA_BACKGROUND = "radial-gradient(at 20% 15%, #5b3fd6 0%, transparent 60%), radial-gradient(at 85% 85%, #2a6df4 0%, transparent 60%), linear-gradient(#0b0d16, #0b0d16)";

/**
 * NOVA's main window in miniature, worn in a look: its background, glass, corners, font
 * and accent. Drawn, not real: it shows how the look feels, without a second NOVA inside.
 */
export function MiniWindow({ look, greeting }: { look: LookSettings; greeting: string }) {
  const accent = resolveAccentColor(look.accent);
  const style = useMemo(() => {
    const r = (base: number) => `${Math.round((base * look.cornerScale) / 100)}px`;
    return {
      "--mw-accent": accent,
      "--mw-glass": tintedGlass(look.glassTint, look.glassOpacity),
      "--mw-r-window": r(16),
      "--mw-r-card": r(18),
      "--mw-r-small": r(11),
      fontFamily: UI_FONTS[look.uiFont]?.stack ?? UI_FONTS.inter.stack,
    } as CSSProperties;
  }, [accent, look.cornerScale, look.glassOpacity, look.glassTint, look.uiFont]);
  const card = "rounded-[var(--mw-r-card)] border border-white/[0.1] bg-[var(--mw-glass)] backdrop-blur-xl shadow-[inset_0_1px_0_rgb(255_255_255/0.07)] transition-[background-color,border-radius] duration-500";

  return (
    <div
      className="relative h-full w-full overflow-hidden rounded-[var(--mw-r-window)] border border-white/[0.12] text-white shadow-[0_40px_90px_-30px_rgb(0_0_0/0.85),0_0_0_1px_rgb(0_0_0/0.4)] transition-[border-radius] duration-500"
      style={style}
    >
      <CrossFade background={look.backdropGradient ? gradientCss(look.backdropGradient) : NOVA_BACKGROUND} />
      <div className="absolute inset-0" style={{ background: `rgb(9 11 18 / ${look.backdropDim / 100})` }} />

      <div className="relative flex h-full gap-3 p-3">
        {/* The rail */}
        <div className={`${card} flex w-[46px] flex-col items-center gap-2.5 py-3`}>
          <span className="grid size-7 place-items-center rounded-[var(--mw-r-small)] bg-[var(--mw-accent)]/25 ring-1 ring-[var(--mw-accent)]/50">
            <span className="size-3 rounded-[4px] bg-[var(--mw-accent)]" />
          </span>
          {[0, 1, 2].map((i) => (
            <span key={i} className="size-3.5 rounded-[5px] bg-white/25" />
          ))}
          <span className="mt-auto size-3.5 rounded-full bg-white/20" />
        </div>

        <div className="flex min-w-0 flex-1 flex-col gap-3">
          {/* The top bar */}
          <div className={`${card} flex h-10 items-center gap-3 px-3`}>
            <NovaMark size={18} />
            <span className="text-[11px] font-semibold tracking-[0.2em] text-white/90">NOVA</span>
            <span className="mx-auto flex h-6 w-[46%] items-center gap-2 rounded-full border border-white/10 bg-white/[0.06] px-3 text-[10px] text-white/45">Befehl suchen oder ausführen …</span>
            <span className="grid size-6 place-items-center rounded-full text-[10px] font-semibold text-black" style={{ background: "var(--mw-accent)" }}>
              N
            </span>
          </div>

          {/* The greeting and quick actions */}
          <div className={`${card} flex flex-col gap-3 p-4`}>
            <span className="text-[10px] font-medium tracking-[0.16em] text-white/45 uppercase">{greeting}</span>
            <span className="text-[19px] font-semibold tracking-tight text-white/95">Was möchtest du heute tun?</span>
            <span className="flex gap-2">
              {["Aufräumen", "Gestalten", "Fokus"].map((label, i) => (
                <span
                  key={label}
                  className="rounded-full border px-3 py-1 text-[10.5px] font-medium"
                  style={i === 0 ? { background: "var(--mw-accent)", color: "#0b0d14", borderColor: "transparent" } : { borderColor: "rgb(255 255 255 / 0.14)", color: "rgb(255 255 255 / 0.8)" }}
                >
                  {label}
                </span>
              ))}
            </span>
          </div>

          {/* Three small cards */}
          <div className="grid flex-1 grid-cols-3 gap-3">
            <div className={`${card} flex items-center justify-center`}>
              <svg viewBox="0 0 40 40" className="size-[58%] -rotate-90" aria-hidden>
                <circle cx="20" cy="20" r="15" fill="none" stroke="rgb(255 255 255 / 0.12)" strokeWidth="4" />
                <circle cx="20" cy="20" r="15" fill="none" stroke="var(--mw-accent)" strokeWidth="4" strokeLinecap="round" strokeDasharray="94.2" strokeDashoffset="38" />
              </svg>
            </div>
            <div className={`${card} flex flex-col justify-center gap-2 px-3`}>
              {[70, 52, 84].map((w) => (
                <span key={w} className="flex items-center gap-2">
                  <span className="size-2 rounded-full bg-[var(--mw-accent)]/80" />
                  <span className="h-1.5 rounded-full bg-white/25" style={{ width: `${w}%` }} />
                </span>
              ))}
            </div>
            <div className={`${card} flex flex-col justify-end gap-2 p-3`}>
              <span className="h-1.5 w-1/2 rounded-full bg-white/40" />
              <span className="h-1 w-full overflow-hidden rounded-full bg-white/12">
                <span className="block h-full w-2/5 rounded-full bg-[var(--mw-accent)]" />
              </span>
            </div>
          </div>
        </div>
      </div>
    </div>
  );
}
