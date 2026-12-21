import { useQuery } from "@tanstack/react-query";
import { Clock3, RotateCw, Timer } from "lucide-react";
import { useEffect, type CSSProperties } from "react";
import { callNative, isDesktop } from "@/lib/native";
import { CardHead, Ring, Stepper, TileBox } from "../../kit";
import { todayKey, useNow, useWidgetData, useWidgetDataRead } from "../../runtime";
import { defineWidget, type DockWidgetProps } from "../../types";
import "./uptime-sessions.css";

// Laufzeit (since when the PC runs) and PC-Zeit heute (how long it has been on today, against a
// daily goal). Both read the boot time from dock_extras_pc; the second keeps today's sessions
// (and the last days' totals) with the widget, so a restart doesn't lose the morning.

const MINUTE = 60_000;
const HOUR = 60 * MINUTE;
const DAY = 24 * HOUR;
const WARM = "#fbbf24";

interface PcInfo {
  bootedAt: number;
  reboot: string[];
}

const samplePc = (now: number): PcInfo => ({ bootedAt: now - 3 * DAY - 4 * HOUR - 12 * MINUTE, reboot: [] });

function usePc(preview: boolean): PcInfo | undefined {
  const query = useQuery({
    queryKey: ["dock", "pack", "uptime"],
    queryFn: () => callNative<PcInfo>("dock_extras_pc", { trash: false }),
    enabled: !preview && isDesktop(),
    refetchInterval: 60_000,
    retry: false,
  });
  return preview ? samplePc(Date.now()) : query.data;
}

/** "3 Tage 4 Std.", "5 Std. 12 Min.", "42 Min." */
function words(ms: number): string {
  const minutes = Math.max(0, Math.floor(ms / MINUTE));
  const days = Math.floor(minutes / 1440);
  const hours = Math.floor((minutes % 1440) / 60);
  if (days > 0) return `${days} ${days === 1 ? "Tag" : "Tage"}${hours ? ` ${hours} Std.` : ""}`;
  if (hours > 0) return `${hours} Std.${minutes % 60 ? ` ${minutes % 60} Min.` : ""}`;
  return `${minutes} Min.`;
}

/** "3 T. 4 Std." for the narrow tile. */
function shortWords(ms: number): string {
  const minutes = Math.max(0, Math.floor(ms / MINUTE));
  const days = Math.floor(minutes / 1440);
  const hours = Math.floor((minutes % 1440) / 60);
  if (days > 0) return `${days} T.${hours ? ` ${hours} Std.` : ""}`;
  if (hours > 0) return `${hours} Std.${minutes % 60 ? ` ${minutes % 60} M.` : ""}`;
  return `${minutes} Min.`;
}

/** "3T", "5h", "42m": the smallest tile. */
function tiny(ms: number): string {
  const minutes = Math.max(0, Math.floor(ms / MINUTE));
  if (minutes >= 1440) return `${Math.floor(minutes / 1440)}T`;
  if (minutes >= 60) return `${Math.floor(minutes / 60)}h`;
  return `${minutes}m`;
}

/** "5:12" */
function clock(ms: number): string {
  const minutes = Math.max(0, Math.floor(ms / MINUTE));
  return `${Math.floor(minutes / 60)}:${String(minutes % 60).padStart(2, "0")}`;
}

const timeOf = (at: number) => new Date(at).toLocaleTimeString("de-DE", { hour: "2-digit", minute: "2-digit" });

const dayStartOf = (at: number) => {
  const day = new Date(at);
  return new Date(day.getFullYear(), day.getMonth(), day.getDate()).getTime();
};

/** "heute, 08:12", "gestern, 22:05", "Mo., 12.12., 08:12" */
function bootedWords(at: number, now: number): string {
  const days = Math.round((dayStartOf(now) - dayStartOf(at)) / DAY);
  if (days <= 0) return `heute, ${timeOf(at)}`;
  if (days === 1) return `gestern, ${timeOf(at)}`;
  const date = new Date(at).toLocaleDateString("de-DE", { weekday: "short", day: "numeric", month: "numeric" });
  return `${date}, ${timeOf(at)}`;
}

/** "08:12", "gestern", "Mo." for the middle tile. */
function bootedShort(at: number, now: number): string {
  const days = Math.round((dayStartOf(now) - dayStartOf(at)) / DAY);
  if (days <= 0) return `seit ${timeOf(at)}`;
  if (days === 1) return "seit gestern";
  return `seit ${new Date(at).toLocaleDateString("de-DE", { weekday: "short" })}`;
}

// ---------------------------------------------------------------------------
// Laufzeit
// ---------------------------------------------------------------------------

interface UptimeConfig {
  /** Days after which a restart is suggested; 0 = never. */
  limitDays: number;
}

const limitOf = (config: UptimeConfig) => (Number.isFinite(config.limitDays) ? Math.max(0, config.limitDays) : 0);

/** How full the ring is: toward the restart tip, or (without one) around the current day. */
function uptimeRing(up: number, limit: number): number {
  return limit > 0 ? Math.min(1, up / (limit * DAY)) : (up % DAY) / DAY;
}

function UptimeTile({ config, size, preview }: DockWidgetProps<UptimeConfig>) {
  const pc = usePc(preview);
  const now = useNow(MINUTE, !preview);
  const limit = limitOf(config);
  const up = pc ? Math.max(0, now - pc.bootedAt) : 0;
  const over = limit > 0 && up >= limit * DAY;
  const color = over ? WARM : "var(--dock-accent)";
  const ring = uptimeRing(up, limit);
  return (
    <TileBox className="pk-uptime-sessions-tile" tone={pc ? undefined : "off"}>
      {size === "s" ? (
        <Ring value={ring} size={3.05} width={3.2} color={color}>
          <b className="nova-w-num nova-w-num-small">{pc ? tiny(up) : "–"}</b>
        </Ring>
      ) : (
        <>
          <Ring value={ring} size={2.7} width={3.2} color={color}>
            <Timer size="1.1em" strokeWidth={2.3} />
          </Ring>
          <span className="nova-w-stack">
            <b className="nova-w-mid">{pc ? shortWords(up) : "Laufzeit"}</b>
            <span className="nova-w-small">{pc ? bootedShort(pc.bootedAt, now) : "kein Wert"}</span>
          </span>
          {size === "l" && limit > 0 && pc && <span className="pk-uptime-sessions-chip" data-warm={over || undefined}>{Math.min(999, Math.round((up / (limit * DAY)) * 100))} %</span>}
        </>
      )}
    </TileBox>
  );
}

function UptimeCard({ config, setConfig, preview }: DockWidgetProps<UptimeConfig>) {
  const pc = usePc(preview);
  const now = useNow(30_000, !preview);
  const limit = limitOf(config);
  const up = pc ? Math.max(0, now - pc.bootedAt) : 0;
  const over = limit > 0 && up >= limit * DAY;
  const pending = (pc?.reboot.length ?? 0) > 0;
  const days = Math.floor(up / DAY);
  return (
    <div className="nova-w-card">
      <CardHead icon={Timer} title="Laufzeit">
        {limit > 0 && <span className="pk-uptime-sessions-end" data-warm={over || undefined}>Tipp nach {limit} {limit === 1 ? "Tag" : "Tagen"}</span>}
      </CardHead>
      <div className="pk-uptime-sessions-hero">
        <Ring value={uptimeRing(up, limit)} size={5.6} width={3} color={over ? WARM : "var(--dock-accent)"}>
          <span className="pk-uptime-sessions-ringtext">
            <b>{pc ? (days > 0 ? days : clock(up)) : "–"}</b>
            <small>{days > 0 ? (days === 1 ? "Tag" : "Tage") : "Std."}</small>
          </span>
        </Ring>
        <span className="nova-w-stack">
          <b className="pk-uptime-sessions-big">{pc ? words(up) : "Keine Angabe"}</b>
          <span className="nova-w-small">{pc ? `läuft seit ${bootedWords(pc.bootedAt, now)}` : "Die Laufzeit gibt es nur in der NOVA-App."}</span>
        </span>
      </div>
      {pc && (over || pending) && (
        <div className="pk-uptime-sessions-banner" data-tone={pending ? "due" : "tip"}>
          <RotateCw size={16} aria-hidden />
          <span className="nova-w-stack">
            <b>{pending ? "Windows wartet auf einen Neustart" : "Ein Neustart täte mal gut"}</b>
            <small>{pending ? "Ein Update oder eine Änderung wird erst danach fertig." : `Der PC läuft schon ${words(up)} am Stück.`}</small>
          </span>
        </div>
      )}
      <dl className="nova-w-facts">
        <div>
          <dt>Gestartet</dt>
          <dd>{pc ? bootedWords(pc.bootedAt, now) : "–"}</dd>
        </div>
        <div>
          <dt>Läuft seit</dt>
          <dd>{pc ? words(up) : "–"}</dd>
        </div>
        <div>
          <dt>Neustart offen</dt>
          <dd>{pc ? (pending ? "ja, Windows wartet" : "nein") : "–"}</dd>
        </div>
      </dl>
      <Stepper label="Neustart-Tipp" value={limit} min={0} max={30} step={1} format={(value) => (value === 0 ? "Aus" : `${value} ${value === 1 ? "Tag" : "Tage"}`)} onChange={(next) => setConfig({ limitDays: next })} />
      <p className="nova-w-foot">Gezählt ab dem letzten echten Start. Herunterfahren mit Schnellstart setzt die Zeit nicht zurück.</p>
    </div>
  );
}

export const uptimeWidget = defineWidget<UptimeConfig>({
  kind: "uptime",
  name: "Laufzeit",
  description: "Seit wann dein PC läuft – mit Startzeit und einem Tipp, wenn mal wieder ein Neustart dran wäre.",
  category: "system",
  icon: Timer,
  sizes: ["s", "m", "l"],
  defaultSize: "s",
  defaults: { limitDays: 7 },
  keywords: "uptime laufzeit läuft seit start boot neustart restart pc an betriebszeit",
  cardWidth: 300,
  Tile: UptimeTile,
  Card: UptimeCard,
});

// ---------------------------------------------------------------------------
// PC-Zeit heute
// ---------------------------------------------------------------------------

interface SessionsConfig {
  /** Minutes; 0 = no goal. */
  goal: number;
}

interface Span {
  from: number;
  to: number;
}

interface SessionsData {
  day: string;
  spans: Span[];
  /** Day (YYYY-MM-DD) → ms the PC was on. */
  history: Record<string, number>;
}

const EMPTY: SessionsData = { day: "", spans: [], history: {} };

const goalOf = (config: SessionsConfig) => (Number.isFinite(config.goal) ? Math.max(0, config.goal) : 0);
const goalText = (minutes: number) => (minutes === 0 ? "Aus" : minutes % 60 === 0 ? `${minutes / 60} Std.` : `${Math.floor(minutes / 60)} Std. ${minutes % 60} Min.`);

/** Today's sessions: the stored ones plus the running one, which is read from the boot time. */
function todaySpans(data: SessionsData, pc: PcInfo, now: number): Span[] {
  const key = todayKey(new Date(now));
  let from = Math.max(pc.bootedAt, dayStartOf(now));
  const kept: Span[] = [];
  for (const span of data.day === key ? data.spans : []) {
    if (!(span.to > span.from)) continue;
    // The same run as before (the boot time drifts a little over sleep): one session.
    if (span.to >= from - MINUTE) from = Math.min(from, span.from);
    else kept.push(span);
  }
  return [...kept, { from, to: Math.max(from, now) }].sort((a, b) => a.from - b.from);
}

const totalOf = (spans: readonly Span[]) => spans.reduce((sum, span) => sum + Math.max(0, span.to - span.from), 0);

function sampleSessions(now: number): SessionsData {
  const history: Record<string, number> = {};
  [6.2, 7.5, 3.1, 8.4, 5.6, 2.2].forEach((hours, i) => {
    history[todayKey(new Date(now - (6 - i) * DAY))] = hours * HOUR;
  });
  return { day: todayKey(new Date(now)), spans: [{ from: now - 5.5 * HOUR, to: now - 3 * HOUR }, { from: now - 2.2 * HOUR, to: now }], history };
}

interface SessionsView {
  spans: Span[];
  total: number;
  week: { day: string; label: string; ms: number; today: boolean }[];
}

function useSessions(widgetId: string, preview: boolean, persist: boolean): { view: SessionsView | null; now: number } {
  const pc = usePc(preview);
  const now = useNow(MINUTE, !preview);
  const [data, setData] = useWidgetData<SessionsData>(widgetId, EMPTY, !preview);
  const ready = useWidgetDataRead(widgetId);
  const booted = pc?.bootedAt ?? null;
  const minute = Math.floor(now / MINUTE);
  // Once a minute the running session is written down (not in a picture).
  useEffect(() => {
    if (preview || !persist || !ready || booted === null) return;
    setData((was) => {
      const spans = todaySpans(was, { bootedAt: booted, reboot: [] }, now);
      const oldest = todayKey(new Date(now - 7 * DAY));
      const history = Object.fromEntries(Object.entries(was.history ?? {}).filter(([day]) => day > oldest));
      history[todayKey(new Date(now))] = totalOf(spans);
      return { day: todayKey(new Date(now)), spans, history };
    });
    // `now` is the time of each drawing: the effect runs once a minute.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [preview, persist, ready, booted, minute, setData]);
  const shown = preview ? sampleSessions(now) : data;
  const spans = preview ? shown.spans : pc ? todaySpans(shown, pc, now) : [];
  if (!pc && !preview) return { view: null, now };
  const total = totalOf(spans);
  const week = [6, 5, 4, 3, 2, 1, 0].map((back) => {
    const at = new Date(now - back * DAY);
    const day = todayKey(at);
    return { day, label: at.toLocaleDateString("de-DE", { weekday: "narrow" }), ms: back === 0 ? total : (shown.history?.[day] ?? 0), today: back === 0 };
  });
  return { view: { spans, total, week }, now };
}

function SessionsTile({ widget, config, size, preview }: DockWidgetProps<SessionsConfig>) {
  const { view } = useSessions(widget.id, preview, true);
  const goal = goalOf(config);
  const total = view?.total ?? 0;
  const ratio = goal > 0 ? total / (goal * MINUTE) : total / DAY;
  const done = goal > 0 && ratio >= 1;
  const color = done ? WARM : "var(--dock-accent)";
  const peak = Math.max(1, ...(view?.week ?? []).map((d) => d.ms));
  return (
    <TileBox className="pk-uptime-sessions-tile" tone={view ? undefined : "off"}>
      <Ring value={ratio} size={size === "s" ? 3.05 : 2.7} width={3.2} color={color}>
        {size === "s" ? <b className="nova-w-num nova-w-num-small">{view ? clock(total) : "–"}</b> : <Clock3 size="1.1em" strokeWidth={2.3} />}
      </Ring>
      {size !== "s" && (
        <span className="nova-w-stack">
          <b className="nova-w-mid">{view ? `${clock(total)} Std.` : "PC-Zeit"}</b>
          <span className="nova-w-small">{goal > 0 ? (done ? "Ziel erreicht" : `Ziel ${goalText(goal)}`) : "heute am PC"}</span>
        </span>
      )}
      {size === "l" && view && (
        <span className="pk-uptime-sessions-mini" aria-hidden>
          {view.week.map((d) => (
            <i key={d.day} data-today={d.today || undefined} style={{ height: `${Math.max(8, (d.ms / peak) * 100)}%` }} />
          ))}
        </span>
      )}
    </TileBox>
  );
}

function SessionsCard({ widget, config, setConfig, preview }: DockWidgetProps<SessionsConfig>) {
  const { view, now } = useSessions(widget.id, preview, false);
  const goal = goalOf(config);
  const total = view?.total ?? 0;
  const goalMs = goal * MINUTE;
  const ratio = goal > 0 ? total / goalMs : total / DAY;
  const done = goal > 0 && total >= goalMs;
  const color = done ? WARM : "var(--dock-accent)";
  const peak = Math.max(1, goalMs, ...(view?.week ?? []).map((d) => d.ms));
  const spans = view?.spans ?? [];
  const compare = goal === 0 ? "Kein Tagesziel gesetzt" : done ? (total - goalMs >= MINUTE ? `${words(total - goalMs)} über dem Ziel` : "Ziel erreicht") : `Noch ${words(goalMs - total)} bis zum Ziel`;
  return (
    <div className="nova-w-card">
      <CardHead icon={Clock3} title="PC-Zeit heute">
        {goal > 0 && <span className="pk-uptime-sessions-end" data-warm={done || undefined}>Ziel {goalText(goal)}</span>}
      </CardHead>
      <div className="pk-uptime-sessions-hero">
        <Ring value={ratio} size={5.6} width={3} color={color}>
          <span className="pk-uptime-sessions-ringtext">
            <b>{view ? clock(total) : "–"}</b>
            <small>Std.</small>
          </span>
        </Ring>
        <span className="nova-w-stack">
          <b className="pk-uptime-sessions-big">{view ? words(total) : "Keine Angabe"}</b>
          <span className="nova-w-small">{view ? compare : "Die PC-Zeit gibt es nur in der NOVA-App."}</span>
          {view && <span className="nova-w-small">{spans.length === 1 ? "Ein Start heute" : `${spans.length} Starts heute`}</span>}
        </span>
      </div>
      {view && (
        <div className="pk-uptime-sessions-week" aria-label="Die letzten sieben Tage">
          {goal > 0 && goalMs <= peak && <i className="pk-uptime-sessions-goalline" style={{ bottom: `${14 + (goalMs / peak) * 40}px` }} aria-hidden />}
          {view.week.map((d) => (
            <span key={d.day} className="pk-uptime-sessions-day" data-today={d.today || undefined} title={`${new Date(`${d.day}T12:00:00`).toLocaleDateString("de-DE", { weekday: "long" })}: ${words(d.ms)}`}>
              <span className="pk-uptime-sessions-bar" style={{ height: `${Math.max(3, (d.ms / peak) * 40)}px` }} />
              <small>{d.label}</small>
            </span>
          ))}
        </div>
      )}
      {spans.length > 0 && (
        <ul className="pk-uptime-sessions-list">
          {spans
            .slice(-4)
            .reverse()
            .map((span, i) => {
              const running = i === 0 && span.to >= now - 2 * MINUTE;
              return (
                <li key={span.from} data-running={running || undefined} style={{ "--pk-i": i } as CSSProperties}>
                  <i aria-hidden />
                  <span>
                    {timeOf(span.from)} – {running ? "jetzt" : timeOf(span.to)}
                  </span>
                  <em>{words(span.to - span.from)}</em>
                </li>
              );
            })}
        </ul>
      )}
      <Stepper label="Tagesziel" value={goal} min={0} max={960} step={30} format={goalText} onChange={(next) => setConfig({ goal: next })} />
      <p className="nova-w-foot">Gezählt ab dem Start des PCs, auch über Neustarts hinweg. Bleibt auf deinem PC.</p>
    </div>
  );
}

export const sessionsWidget = defineWidget<SessionsConfig>({
  kind: "sessions",
  name: "PC-Zeit heute",
  description: "Wie lange dein PC heute schon an ist – mit Tagesziel, den Starts des Tages und dem Wochenblick.",
  category: "system",
  icon: Clock3,
  sizes: ["s", "m", "l"],
  defaultSize: "s",
  defaults: { goal: 480 },
  keywords: "pc zeit heute tagesziel sitzung sessions bildschirmzeit nutzung stunden an eingeschaltet laufzeit tag",
  cardWidth: 310,
  Tile: SessionsTile,
  Card: SessionsCard,
});
