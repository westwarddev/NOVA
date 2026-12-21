import { useQueryClient } from "@tanstack/react-query";
import { CalendarClock, ListChecks } from "lucide-react";
import { useState } from "react";
import { SegmentedControl, SettingCard, SettingLine } from "@/components/settings-kit";
import { Skeleton } from "@/components/ui/Skeleton";
import { Switch } from "@/components/ui/Switch";
import { notifyError } from "@/features/notifications/store";
import { useSettings } from "@/stores/settings";
import { momentWords, REGULAR_KEY, type RegularPlan, type RegularView, setRegular, useRegular } from "./api";
import { Detail, Problem } from "./parts";

/** Monday first, the way German calendars count; 0 is Sunday. */
const DAYS = [
  { value: 1, label: "Mo" },
  { value: 2, label: "Di" },
  { value: 3, label: "Mi" },
  { value: 4, label: "Do" },
  { value: 5, label: "Fr" },
  { value: 6, label: "Sa" },
  { value: 0, label: "So" },
];

const PARTS: { key: "temp" | "duplicates" | "desktop" | "leftovers"; label: string; description: string }[] = [
  { key: "temp", label: "Programm-Reste löschen", description: "Temporäre Dateien, die älter als ein Tag sind. Nur das löscht NOVA von selbst." },
  { key: "duplicates", label: "Nach doppelten Dateien schauen", description: "NOVA meldet sich nur. Was weg soll, entscheidest du." },
  { key: "desktop", label: "Nach dem Desktop schauen", description: "NOVA sagt dir, was sich einsortieren ließe." },
  { key: "leftovers", label: "Nach Papierkorb und Downloads schauen", description: "NOVA sagt dir, wie viel dort liegt." },
];

/** Once a week, when nobody needs the PC. Off until the user switches it on. */
export function Regular({ onBack }: { onBack: () => void }) {
  const queryClient = useQueryClient();
  const query = useRegular();
  const use24Hour = useSettings((s) => s.use24HourClock);
  const [time, setTime] = useState<string | null>(null);
  const view = query.data;

  const change = async (part: Partial<RegularPlan>) => {
    if (!view) return;
    const { enabled, weekday, time: at, temp, duplicates, desktop, leftovers } = view;
    const plan = { enabled, weekday, time: at, temp, duplicates, desktop, leftovers, ...part };
    queryClient.setQueryData<RegularView>(REGULAR_KEY, { ...view, ...plan });
    try {
      queryClient.setQueryData(REGULAR_KEY, await setRegular(plan));
    } catch (error) {
      queryClient.setQueryData(REGULAR_KEY, view);
      notifyError("Das ließ sich nicht speichern", error);
    }
  };

  return (
    <Detail title="Regelmäßig" description="NOVA räumt einmal pro Woche auf, wenn du gerade nicht am PC bist. Nie beim Spielen und nie im Akkubetrieb." onBack={onBack}>
      {query.isError ? (
        <Problem error={query.error} onRetry={() => void query.refetch()} />
      ) : !view ? (
        <Skeleton className="h-[320px] rounded-widget" />
      ) : (
        <div className="grid grid-cols-1 items-start gap-4 min-[1200px]:grid-cols-2">
          <SettingCard title="Wann" icon={CalendarClock}>
            <SettingLine label="Einmal pro Woche aufräumen" description={view.running ? "NOVA räumt gerade auf." : view.lastRun ? `Zuletzt ${momentWords(view.lastRun, new Date(), use24Hour)}` : "Noch nie gelaufen."}>
              <Switch checked={view.enabled} label="Einmal pro Woche aufräumen" onChange={(enabled) => void change({ enabled })} />
            </SettingLine>
            <SettingLine label="Tag" stacked disabled={!view.enabled}>
              <SegmentedControl label="Tag" value={view.weekday} options={DAYS.map((day) => ({ ...day, disabled: !view.enabled }))} onChange={(weekday) => void change({ weekday })} />
            </SettingLine>
            <SettingLine label="Ab" htmlFor="tidy-time" description="Ist der PC dann aus oder in Benutzung, nimmt NOVA den nächsten ruhigen Moment." disabled={!view.enabled}>
              <input
                id="tidy-time"
                type="time"
                value={time ?? view.time}
                disabled={!view.enabled}
                onChange={(event) => setTime(event.target.value)}
                // Saved once it is typed to the end: every digit is a time of its own.
                onBlur={() => {
                  if (time && time !== view.time) void change({ time });
                  setTime(null);
                }}
                className="h-9 rounded-[10px] border border-line bg-white/[0.04] px-3 text-[13px] text-fg tabular-nums [color-scheme:dark]"
              />
            </SettingLine>
          </SettingCard>
          <SettingCard title="Was" icon={ListChecks}>
            {PARTS.map((part) => (
              <SettingLine key={part.key} label={part.label} description={part.description} disabled={!view.enabled}>
                <Switch checked={view[part.key]} label={part.label} disabled={!view.enabled} onChange={(on) => void change({ [part.key]: on })} />
              </SettingLine>
            ))}
          </SettingCard>
        </div>
      )}
    </Detail>
  );
}
