import { useEffect, useState, useSyncExternalStore } from "react";

/**
 * Locale used for dates in NOVA's UI. NOVA 2.0 speaks German, so dates, months and
 * weekdays read the German way (Monday weeks), whatever language Windows is set to.
 */
export function uiLocale(): string {
  return "de-DE";
}

/** Whether the OS locale prefers a 24-hour clock. */
export function systemPrefers24Hour(): boolean {
  const locale = typeof navigator === "undefined" ? undefined : navigator.language;
  const cycle = new Intl.DateTimeFormat(locale, { hour: "numeric" }).resolvedOptions().hourCycle;
  return cycle === "h23" || cycle === "h24";
}

export function greetingFor(date: Date): string {
  const hour = date.getHours();
  // "Gute Nacht" is a goodbye in German, so the small hours just say hello.
  if (hour < 5) return "Hallo";
  if (hour < 12) return "Guten Morgen";
  if (hour < 18) return "Guten Tag";
  return "Guten Abend";
}

/** ISO-8601 week number (weeks start Monday; week 1 contains Jan 4th). */
export function isoWeek(date: Date): number {
  const d = new Date(Date.UTC(date.getFullYear(), date.getMonth(), date.getDate()));
  const day = d.getUTCDay() || 7;
  d.setUTCDate(d.getUTCDate() + 4 - day);
  const yearStart = new Date(Date.UTC(d.getUTCFullYear(), 0, 1));
  return Math.ceil(((d.getTime() - yearStart.getTime()) / 86_400_000 + 1) / 7);
}

export function dayOfYear(date: Date): number {
  const start = new Date(date.getFullYear(), 0, 0);
  const diff = date.getTime() - start.getTime() + (start.getTimezoneOffset() - date.getTimezoneOffset()) * 60_000;
  return Math.floor(diff / 86_400_000);
}

/**
 * Runs `start` while someone can see the page, and stops it (through what it
 * returns) while the window is hidden or minimized: a clock nobody looks at
 * needn't wake the page every second. Returns the function that ends it for good.
 */
export function whileVisible(start: () => () => void): () => void {
  let stop: (() => void) | null = null;
  const sync = () => {
    if (document.hidden) {
      stop?.();
      stop = null;
    } else {
      stop ??= start();
    }
  };
  sync();
  document.addEventListener("visibilitychange", sync);
  return () => {
    document.removeEventListener("visibilitychange", sync);
    stop?.();
  };
}

const onVisibility = (changed: () => void) => {
  document.addEventListener("visibilitychange", changed);
  return () => document.removeEventListener("visibilitychange", changed);
};

/** Whether someone can see this window: not while it is in the tray or minimized. */
export function usePageVisible(): boolean {
  return useSyncExternalStore(onVisibility, () => !document.hidden);
}

/**
 * Current time, re-rendering on whole-unit boundaries (seconds by default)
 * so clocks tick in sync with the system clock instead of drifting. Rests
 * while the window is hidden, and is right again the moment it comes back.
 */
export function useNow(unitMs = 1000): Date {
  const [now, setNow] = useState(() => new Date());
  useEffect(() => {
    let rested = false;
    return whileVisible(() => {
      let timer: number;
      const schedule = () => {
        timer = window.setTimeout(() => {
          setNow(new Date());
          schedule();
        }, unitMs - (Date.now() % unitMs) + 5);
      };
      if (rested) setNow(new Date());
      schedule();
      return () => {
        rested = true;
        window.clearTimeout(timer);
      };
    });
  }, [unitMs]);
  return now;
}
