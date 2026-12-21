import { CalendarDays, ChevronLeft, ChevronRight } from "lucide-react";
import { AnimatePresence, motion } from "motion/react";
import { useEffect, useMemo, useState } from "react";
import { Button, IconButton } from "@/components/ui/Button";
import { clockTime, groupTasks, type Task } from "@/features/productivity/model";
import { useProductivity } from "@/features/productivity/store";
import { buildMonthGrid, firstDayOfWeek, weekdayLabels } from "@/lib/calendar";
import { cn } from "@/lib/cn";
import { dayOfYear, isoWeek, uiLocale, useNow } from "@/lib/time";
import { useSettings } from "@/stores/settings";
import { useUi } from "@/stores/ui";
import { useWidgetConfig } from "../config";
import { useElementSize } from "../useElementSize";
import { WidgetFrame } from "../WidgetFrame";

/** The today list shows when the tile is this tall (month above it) or this wide (beside it). */
const TODAY_BELOW = 380;
const TODAY_BESIDE = 540;
/** How many of today's entries fit before "and N more". */
const TODAY_SHOWN = 4;

export interface TodayEntry {
  task: Task;
  /** Was due before now and isn't done. */
  late: boolean;
}

/** What is on for today: what is overdue first, then today's by time, untimed ones last. */
export function todayEntries(tasks: readonly Task[], now: Date): TodayEntry[] {
  const groups = groupTasks(tasks, now);
  return [...groups.overdue.map((task) => ({ task, late: true })), ...groups.today.map((task) => ({ task, late: false }))];
}

export function CalendarWidget() {
  const { weekStart: weekStartPreference, showWeekInfo, showToday } = useWidgetConfig<{ weekStart: string; showWeekInfo: boolean; showToday: boolean }>();
  // Minute resolution is enough for "today" to roll over at midnight.
  const today = useNow(60_000);
  // null: follows today, also across a month's end.
  const [chosen, setChosen] = useState<{ year: number; month: number } | null>(null);
  const cursor = chosen ?? { year: today.getFullYear(), month: today.getMonth() };
  const [direction, setDirection] = useState(0);
  const [boxRef, box] = useElementSize<HTMLDivElement>();
  const locale = uiLocale();
  const weekStart = weekStartPreference === "monday" ? 1 : weekStartPreference === "sunday" ? 0 : firstDayOfWeek(locale);
  // Unmeasured (tests, the first moment) counts as room enough.
  const beside = box !== null && box.width >= TODAY_BESIDE;
  const withToday = showToday && (box === null || beside || box.height >= TODAY_BELOW);

  const days = useMemo(() => buildMonthGrid(cursor.year, cursor.month, weekStart, today), [cursor.year, cursor.month, weekStart, today]);
  const labels = useMemo(() => weekdayLabels(locale, weekStart), [locale, weekStart]);
  const monthLabel = new Intl.DateTimeFormat(locale, { month: "long", year: "numeric" }).format(new Date(cursor.year, cursor.month, 1));
  const isCurrentMonth = cursor.year === today.getFullYear() && cursor.month === today.getMonth();
  const daysInYear = new Date(today.getFullYear(), 1, 29).getMonth() === 1 ? 366 : 365;

  const shift = (delta: number) => {
    setDirection(delta);
    const d = new Date(cursor.year, cursor.month + delta, 1);
    setChosen({ year: d.getFullYear(), month: d.getMonth() });
  };

  const goToToday = () => {
    setDirection(0);
    setChosen(null);
  };

  return (
    <WidgetFrame
      title="Kalender"
      icon={CalendarDays}
      actions={
        <>
          {!isCurrentMonth && (
            <Button size="sm" variant="ghost" onClick={goToToday} className="h-7 px-2">
              Heute
            </Button>
          )}
          <IconButton size="sm" label="Vorheriger Monat" onClick={() => shift(-1)}>
            <ChevronLeft size={16} />
          </IconButton>
          <IconButton size="sm" label="Nächster Monat" onClick={() => shift(1)}>
            <ChevronRight size={16} />
          </IconButton>
        </>
      }
    >
      <div ref={boxRef} className={cn("flex h-full gap-4", beside ? "flex-row" : "flex-col")}>
        <div className={cn("flex min-h-0 flex-col", beside ? "w-[52%] shrink-0" : "flex-1")}>
          <p className="mb-3 text-lg font-semibold tracking-tight text-fg" aria-live="polite">
            {monthLabel}
          </p>
          <div className="grid grid-cols-7 text-center text-[11px] font-medium text-fg-subtle">
            {labels.map((label, i) => (
              <span key={i} className="pb-2">
                {label}
              </span>
            ))}
          </div>
          <div className="relative min-h-0 flex-1 overflow-hidden">
            <AnimatePresence mode="popLayout" initial={false} custom={direction}>
              <motion.div
                key={`${cursor.year}-${cursor.month}`}
                custom={direction}
                initial={{ opacity: 0, x: direction * 24 }}
                animate={{ opacity: 1, x: 0 }}
                exit={{ opacity: 0, x: direction * -24 }}
                transition={{ duration: 0.22, ease: [0.22, 1, 0.36, 1] }}
                className="grid h-full grid-cols-7 grid-rows-6 gap-0.5"
              >
                {days.map((day) => (
                  <div
                    key={day.date.toISOString()}
                    aria-current={day.isToday ? "date" : undefined}
                    className={cn(
                      "flex items-center justify-center rounded-[9px] text-[13px] tabular-nums",
                      day.isToday
                        ? "bg-accent font-semibold text-on-accent shadow-[0_6px_18px_-6px_var(--nova-accent-glow)]"
                        : day.inMonth
                          ? day.isWeekend
                            ? "text-fg-muted"
                            : "text-fg"
                          : "text-fg-subtle/50",
                    )}
                  >
                    {day.date.getDate()}
                  </div>
                ))}
              </motion.div>
            </AnimatePresence>
          </div>
          {showWeekInfo && (
            <p className="mt-3 text-[12px] text-fg-subtle tabular-nums">
              KW {isoWeek(today)} · Tag {dayOfYear(today)} von {daysInYear}
            </p>
          )}
        </div>
        {withToday && <TodayList now={today} beside={beside} />}
      </div>
    </WidgetFrame>
  );
}

/** Heute: what NOVA's own tasks have for today, from Aufgaben & Notizen. Nothing invented. */
function TodayList({ now, beside }: { now: Date; beside: boolean }) {
  const status = useProductivity((s) => s.status);
  const load = useProductivity((s) => s.load);
  const tasks = useProductivity((s) => s.tasks);
  const use24Hour = useSettings((s) => s.use24HourClock);
  const navigate = useUi((s) => s.navigate);
  const entries = useMemo(() => todayEntries(tasks, now), [tasks, now]);
  const shown = entries.slice(0, TODAY_SHOWN);
  const day = new Intl.DateTimeFormat("de-DE", { day: "numeric", month: "short" }).format(now);

  useEffect(() => {
    if (status === "idle") void load();
  }, [status, load]);

  return (
    <section aria-label="Heute" className={cn("flex min-h-0 flex-col", beside ? "flex-1 border-l border-line pl-4" : "shrink-0 border-t border-line pt-3")}>
      <p className="mb-2 text-[12.5px] font-semibold text-fg">
        Heute <span className="font-normal text-fg-subtle">· {day}</span>
      </p>
      {shown.length === 0 ? (
        <p className="py-1 text-[12.5px] text-fg-muted">{status === "ready" || status === "error" ? "Heute ist nichts geplant." : "Lädt …"}</p>
      ) : (
        <ul className={cn("space-y-1", beside && "min-h-0 flex-1 overflow-y-auto")}>
          {shown.map(({ task, late }) => (
            <li key={task.id} className="flex items-baseline gap-3 text-[12.5px]">
              <span className={cn("w-11 shrink-0 tabular-nums", late ? "text-warning" : "text-fg-subtle")}>{task.dueTime ? clockTime(task.dueTime, use24Hour, "de-DE") : late ? "offen" : "heute"}</span>
              <span className="min-w-0 flex-1 truncate text-fg" title={task.title}>
                {task.title}
              </span>
              {late && <span className="shrink-0 text-[11px] text-warning">überfällig</span>}
            </li>
          ))}
          {entries.length > shown.length && <li className="pl-14 text-[11.5px] text-fg-subtle">und {entries.length - shown.length} weitere</li>}
        </ul>
      )}
      <Button size="sm" variant="ghost" className="mt-2 h-7 self-start px-2" onClick={() => navigate("productivity")}>
        Alle Aufgaben
      </Button>
    </section>
  );
}
