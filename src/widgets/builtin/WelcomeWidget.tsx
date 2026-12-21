import { Ellipsis, type LucideIcon } from "lucide-react";
import { RoutineIcon, SystemIcon, TidyIcon } from "@/components/icons";
import type { RouteId } from "@/app/navigation";
import { Skeleton } from "@/components/ui/Skeleton";
import { useProfile } from "@/features/profile/useProfile";
import { useSystemSnapshot } from "@/features/system/api";
import { cn } from "@/lib/cn";
import { formatPercent, formatUptime, ratioPercent } from "@/lib/format";
import { NativeUnavailableError } from "@/lib/native";
import { greetingFor, isoWeek, uiLocale, useNow } from "@/lib/time";
import { useSettings } from "@/stores/settings";
import { useUi } from "@/stores/ui";
import { useWidgetConfig } from "../config";
import { useElementSize } from "../useElementSize";
import { AnalogFace, DotsFace, FlipFace, GlassFace, MinimalFace, StackedFace, WordsFace } from "./clocks/faces";
import { type ClockFont, type ClockParts, type ClockStyle, clockFontStyle, clockParts, wallClock } from "./clocks/time";

/** The ways the greeting offers: only what NOVA really does. */
const ACTIONS: readonly { route: RouteId; label: string; icon: LucideIcon }[] = [
  { route: "routines", label: "Routinen", icon: RoutineIcon },
  { route: "cleanup", label: "Aufräumen", icon: TidyIcon },
  { route: "system", label: "System ansehen", icon: SystemIcon },
];
/** The actions show on tiles at least this tall (three rows); on lower ones they would push the rest out. */
const ACTIONS_FROM_HEIGHT = 280;

export function WelcomeWidget() {
  const { style, font, showSeconds, showPulse, showActions } = useWidgetConfig<{ style: ClockStyle; font: ClockFont; showSeconds: boolean; showPulse: boolean; showActions: boolean }>();
  const [sectionRef, size] = useElementSize<HTMLElement>();
  // Unmeasured (tests, the first moment) counts as room enough.
  const withActions = showActions && (size === null || size.height >= ACTIONS_FROM_HEIGHT);
  // The word clock only changes per minute, so it never needs second ticks.
  const now = useNow(showSeconds && style !== "words" ? 1000 : 60_000);
  const profile = useProfile();
  const use24Hour = useSettings((s) => s.use24HourClock);
  const locale = uiLocale();
  const clock = clockParts(now, use24Hour, locale);
  const dateLabel = new Intl.DateTimeFormat(locale, { weekday: "long", day: "numeric", month: "long", year: "numeric" }).format(now);
  const timeZone = new Intl.DateTimeFormat(locale, { timeZoneName: "short" }).formatToParts(now).find((p) => p.type === "timeZoneName")?.value;

  return (
    <section ref={sectionRef} aria-label="Begrüßung" className="@container glass relative flex h-full gap-6 overflow-hidden rounded-widget p-7">
      <div
        aria-hidden
        className="pointer-events-none absolute -top-28 -right-10 size-80 rounded-full"
        style={{ background: "radial-gradient(closest-side, var(--nova-accent-glow), transparent)" }}
      />

      <div className="relative flex min-w-0 flex-1 flex-col">
        <p className="text-[13px] font-medium text-accent-text">{dateLabel}</p>
        <h1 className="mt-2 shrink-0 truncate text-[30px] leading-tight font-semibold tracking-tight text-fg">
          {greetingFor(now)}
          {profile.firstName ? `, ${profile.firstName}` : ""}
        </h1>
        {/* On the narrowest cards the clock comes first: what doesn't fit steps aside instead of being cut off. */}
        <p className="mt-1 text-sm text-fg-muted @max-[620px]:hidden">NOVA ist bereit. Was möchtest du heute tun?</p>
        {/* Without the pulse the actions sit at the foot of the card, level with the time zone. */}
        {withActions && <Actions atFoot={!showPulse} />}
        {showPulse && (
          <div className={cn("mt-auto pt-4", style === "flip" && "@max-[620px]:hidden")}>
            <SystemPulse />
          </div>
        )}
      </div>

      <div className={cn("relative flex shrink-0 flex-col items-end text-right", style === "minimal" || style === "glass" || style === "stacked" || style === "dots" ? "justify-center" : "justify-between")}>
        <WelcomeClock style={style} font={font} now={now} clock={clock} showSeconds={showSeconds} />
        {style !== "minimal" && style !== "glass" && style !== "stacked" && style !== "dots" && (
          <p className="text-[12px] text-fg-subtle tabular-nums">
            {/* Words round to five minutes, so the exact time stays readable beside them. */}
            {style === "words" ? `${clock.time}${clock.period ? ` ${clock.period}` : ""} · ` : ""}
            {timeZone ? `${timeZone} · ` : ""}KW {isoWeek(now)}
          </p>
        )}
      </div>
    </section>
  );
}

function WelcomeClock({ style, font, now, clock, showSeconds }: { style: ClockStyle; font?: ClockFont; now: Date; clock: ClockParts; showSeconds: boolean }) {
  const typeface = clockFontStyle(font);
  switch (style) {
    case "minimal":
      return <MinimalFace clock={clock} showSeconds={showSeconds} className="text-[76px]" font={typeface} />;
    case "glass":
      return <GlassFace clock={clock} showSeconds={showSeconds} className="text-[84px]" font={typeface} />;
    case "stacked":
      return <StackedFace clock={clock} className="text-[64px]" font={typeface} />;
    case "dots":
      return <DotsFace clock={clock} pitch={11} />;
    case "analog":
      return <AnalogFace wall={wallClock(now)} label={clock.time} showSeconds={showSeconds} className="size-[124px]" />;
    case "flip":
      return <FlipFace clock={clock} showSeconds={showSeconds} size="lg" />;
    case "words":
      return <WordsFace wall={wallClock(now)} className="max-w-[260px] text-[28px] @max-[620px]:max-w-[170px] @max-[620px]:text-[22px]" />;
    default:
      return (
        <p className="flex items-baseline tabular-nums" aria-label={`Es ist ${clock.time} Uhr`}>
          <span className="text-[60px] leading-none font-extralight tracking-tight text-fg" style={typeface}>
            {clock.time}
          </span>
          {showSeconds && <span className="ml-1.5 text-xl font-light text-fg-subtle">{clock.seconds}</span>}
          {clock.period && <span className="ml-1.5 text-sm font-medium text-fg-muted">{clock.period}</span>}
        </p>
      );
  }
}

function Actions({ atFoot }: { atFoot: boolean }) {
  const navigate = useUi((s) => s.navigate);
  const openPalette = useUi((s) => s.setPaletteOpen);
  // No padding in the shared part: the round "more" button needs none, and two paddings would fight.
  const pill = "flex h-9 items-center rounded-full border border-line bg-white/[0.045] text-[13px] font-medium text-fg-muted transition-colors duration-200 hover:border-line-strong hover:bg-white/[0.08] hover:text-fg";
  return (
    <nav aria-label="Schnellzugriff" className={cn("flex flex-wrap gap-2", atFoot ? "mt-auto pt-5" : "mt-5")}>
      {ACTIONS.map(({ route, label, icon: Icon }) => (
        <button key={route} type="button" onClick={() => navigate(route)} className={cn(pill, "gap-2 px-4")}>
          <Icon size={15} strokeWidth={1.8} aria-hidden className="text-accent-text" />
          {label}
        </button>
      ))}
      <button type="button" aria-label="Mehr Befehle" title="Befehl suchen" onClick={() => openPalette(true)} className={cn(pill, "w-9 justify-center")}>
        <Ellipsis size={16} aria-hidden />
      </button>
    </nav>
  );
}

function SystemPulse() {
  const { data, error, isPending } = useSystemSnapshot();

  if (error) {
    return (
      <p className="text-[12px] text-fg-subtle">
        {error instanceof NativeUnavailableError ? "Den PC-Status siehst du in der Desktop-App." : "Der PC-Status lässt sich gerade nicht lesen."}
      </p>
    );
  }
  if (isPending) {
    return (
      <div className="flex gap-2">
        <Skeleton className="h-7 w-24 rounded-full" />
        <Skeleton className="h-7 w-28 rounded-full" />
        <Skeleton className="h-7 w-24 rounded-full" />
      </div>
    );
  }

  return (
    <ul className="flex flex-wrap gap-2" aria-label="PC-Status">
      <PulseChip label="CPU" value={formatPercent(data.cpuUsage)} />
      <PulseChip label="RAM" value={formatPercent(ratioPercent(data.memoryUsed, data.memoryTotal))} />
      {data.uptimeSeconds !== null && <PulseChip label="Läuft seit" value={formatUptime(data.uptimeSeconds)} className="@max-[620px]:hidden" />}
    </ul>
  );
}

function PulseChip({ label, value, className }: { label: string; value: string; className?: string }) {
  return (
    <li className={cn("flex h-7 items-center gap-2 rounded-full border border-line bg-white/[0.04] px-3 text-[12px]", className)}>
      <span className="text-fg-subtle">{label}</span>
      <span className="font-semibold text-fg tabular-nums">{value}</span>
    </li>
  );
}
