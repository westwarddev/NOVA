import { MapPin, Moon, Sun, Sunrise, Sunset } from "lucide-react";
import { useId, useMemo, type CSSProperties } from "react";
import { CardHead, Chips, Stepper, TileBox } from "../../kit";
import { useNow } from "../../runtime";
import { defineWidget, type DockWidgetProps } from "../../types";
import "./moon-sunclock.css";

// Mondphase and Sonnenstand: both are calculated on the PC (the mean lunar cycle; the sun's
// position from the day, the latitude and the longitude), so they need no internet and no
// native call. Nothing here runs a frame loop; the tiles tick once a minute at most.

const MIN = 60_000;
const HOUR = 60 * MIN;
const DAY = 24 * HOUR;
const RAD = Math.PI / 180;
const clamp = (value: number, min: number, max: number) => Math.min(max, Math.max(min, value));
const num = (value: unknown, fallback: number) => (typeof value === "number" && Number.isFinite(value) ? value : fallback);
const clock = (ms: number | null) => (ms === null ? "–" : new Date(ms).toLocaleTimeString("de-DE", { hour: "2-digit", minute: "2-digit" }));
const dayStart = (at: number) => {
  const day = new Date(at);
  return new Date(day.getFullYear(), day.getMonth(), day.getDate()).getTime();
};
const shiftDay = (start: number, days: number) => {
  const day = new Date(start);
  return new Date(day.getFullYear(), day.getMonth(), day.getDate() + days).getTime();
};
const atHour = (at: number, hour: number) => {
  const day = new Date(at);
  return new Date(day.getFullYear(), day.getMonth(), day.getDate(), hour).getTime();
};
const spanText = (ms: number) => {
  const minutes = Math.round(ms / MIN);
  return `${Math.floor(minutes / 60)} Std. ${minutes % 60} Min.`;
};
const comma = (value: number, digits = 1) => value.toFixed(digits).replace(".", ",");

// ===========================================================================
// Mondphase
// ===========================================================================

const SYNODIC = 29.530588853;
const NEW_MOON_JD = 2451550.1;

interface MoonInfo {
  /** 0 = new moon, 0.5 = full moon, back to 1. */
  phase: number;
  /** Days since the new moon. */
  age: number;
  /** How much of the disc is lit (0–1). */
  lit: number;
  name: string;
  short: string;
  toFull: number;
  toNew: number;
}

export function moonInfo(at: number): MoonInfo {
  const julian = at / DAY + 2440587.5;
  const age = (((julian - NEW_MOON_JD) % SYNODIC) + SYNODIC) % SYNODIC;
  const phase = age / SYNODIC;
  const lit = (1 - Math.cos(2 * Math.PI * phase)) / 2;
  let name = "Abnehmende Sichel";
  let short = "Abnehmend";
  if (phase < 0.03 || phase > 0.97) [name, short] = ["Neumond", "Neumond"];
  else if (phase < 0.22) [name, short] = ["Zunehmende Sichel", "Zunehmend"];
  else if (phase < 0.28) [name, short] = ["Erstes Viertel", "Erstes Viertel"];
  else if (phase < 0.47) [name, short] = ["Zunehmender Mond", "Zunehmend"];
  else if (phase < 0.53) [name, short] = ["Vollmond", "Vollmond"];
  else if (phase < 0.72) [name, short] = ["Abnehmender Mond", "Abnehmend"];
  else if (phase < 0.78) [name, short] = ["Letztes Viertel", "Letztes Viertel"];
  return { phase, age, lit, name, short, toFull: ((0.5 - phase + 1) % 1) * SYNODIC, toNew: SYNODIC - age };
}

/** The lit part of the disc (radius 10 around 12,12): the outer half circle and the terminator. */
function litPath(phase: number): string {
  const waxing = phase < 0.5;
  const k = Math.cos(2 * Math.PI * phase);
  const rx = (Math.abs(k) * 10).toFixed(2);
  const outer = waxing ? 1 : 0;
  const back = k > 0 ? (waxing ? 0 : 1) : waxing ? 1 : 0;
  return `M12 2A10 10 0 0 ${outer} 12 22A${rx} 10 0 0 ${back} 12 2Z`;
}

const inDays = (days: number) => (days < 0.5 ? "heute" : days < 1.5 ? "morgen" : `in ${Math.round(days)} Tagen`);
const dayLabel = (at: number) => new Date(at).toLocaleDateString("de-DE", { weekday: "short", day: "numeric", month: "short" });

function MoonDisc({ phase, size, south, glow }: { phase: number; size: string; south?: boolean; glow?: boolean }) {
  const uid = useId().replace(/[^a-zA-Z0-9]/g, "");
  const lit = litPath(phase);
  return (
    <svg className="pk-moon-sunclock-disc" viewBox="0 0 24 24" style={{ width: size, height: size, transform: south ? "rotate(180deg)" : undefined }} data-glow={glow || undefined} aria-hidden>
      <defs>
        <radialGradient id={`${uid}g`} cx="38%" cy="32%" r="78%">
          <stop offset="0" stopColor="#fffbe9" />
          <stop offset="1" stopColor="#c3c8d6" />
        </radialGradient>
        <clipPath id={`${uid}c`}>
          <path d={lit} />
        </clipPath>
      </defs>
      <circle cx="12" cy="12" r="10" fill="#171d2c" stroke="rgb(255 255 255 / 0.16)" strokeWidth="0.5" />
      <path d={lit} fill={`url(#${uid}g)`} />
      <g clipPath={`url(#${uid}c)`} fill="#7d8497" opacity="0.3">
        <circle cx="9" cy="8.5" r="2.1" />
        <circle cx="15.2" cy="13.5" r="2.7" />
        <circle cx="9.6" cy="16.6" r="1.4" />
        <circle cx="14.6" cy="6.6" r="1" />
      </g>
    </svg>
  );
}

interface MoonConfig {
  hemisphere: "north" | "south";
}

const southOf = (config: Partial<MoonConfig>) => config.hemisphere === "south";

function MoonTile({ config, size, preview }: DockWidgetProps<MoonConfig>) {
  const now = useNow(10 * MIN, !preview);
  const moon = moonInfo(now);
  const south = southOf(config);
  const percent = Math.round(moon.lit * 100);
  return (
    <TileBox>
      <span className="pk-moon-sunclock-row" title={`${moon.name} · ${percent} % beleuchtet`}>
        <MoonDisc phase={moon.phase} size={size === "s" ? "3em" : "2.9em"} south={south} />
        {size === "m" && (
          <span className="pk-moon-sunclock-stack">
            <b>{percent} %</b>
            <span>{moon.short}</span>
          </span>
        )}
        {size === "l" && (
          <span className="pk-moon-sunclock-stack">
            <b className="pk-moon-sunclock-name">{moon.name}</b>
            <span>
              {percent} % · Vollmond {inDays(moon.toFull)}
            </span>
          </span>
        )}
      </span>
    </TileBox>
  );
}

function MoonCard({ config, setConfig, preview }: DockWidgetProps<MoonConfig>) {
  const now = useNow(60 * MIN, !preview);
  const moon = moonInfo(now);
  const south = southOf(config);
  const percent = Math.round(moon.lit * 100);
  const today = dayStart(now);
  const week = Array.from({ length: 7 }, (_, i) => {
    const noon = atHour(shiftDay(today, i), 12);
    return { at: noon, moon: moonInfo(noon) };
  });
  const full = now + moon.toFull * DAY;
  const fresh = now + moon.toNew * DAY;
  return (
    <div className="nova-w-card">
      <CardHead icon={Moon} title="Mondphase" />
      <div className="pk-moon-sunclock-hero">
        <MoonDisc phase={moon.phase} size="88px" south={south} glow />
        <div className="pk-moon-sunclock-hero-text">
          <b>{moon.name}</b>
          <span>{percent} % beleuchtet</span>
          <span>Mondalter {comma(moon.age)} Tage</span>
          <span>{moon.phase < 0.5 ? "nimmt zu" : "nimmt ab"}</span>
        </div>
      </div>
      <div className="pk-moon-sunclock-cycle" aria-hidden>
        <div className="pk-moon-sunclock-cycle-bar" style={{ "--at": `${(moon.phase * 100).toFixed(1)}%` } as CSSProperties}>
          <i />
        </div>
        <div className="pk-moon-sunclock-cycle-labels">
          <span>Neu</span>
          <span>Viertel</span>
          <span>Voll</span>
          <span>Viertel</span>
          <span>Neu</span>
        </div>
      </div>
      <div className="pk-moon-sunclock-next">
        <div className="pk-moon-sunclock-next-item">
          <MoonDisc phase={0.5} size="30px" south={south} />
          <div>
            <b>Vollmond</b>
            <small>
              {dayLabel(full)} · {inDays(moon.toFull)}
            </small>
          </div>
        </div>
        <div className="pk-moon-sunclock-next-item">
          <MoonDisc phase={0} size="30px" south={south} />
          <div>
            <b>Neumond</b>
            <small>
              {dayLabel(fresh)} · {inDays(moon.toNew)}
            </small>
          </div>
        </div>
      </div>
      <p className="pk-moon-sunclock-label">Die nächsten sieben Tage</p>
      <div className="pk-moon-sunclock-week">
        {week.map((day, i) => (
          <div key={day.at} data-today={i === 0 || undefined} title={`${dayLabel(day.at)}: ${day.moon.name}`}>
            <span>{i === 0 ? "Heute" : new Date(day.at).toLocaleDateString("de-DE", { weekday: "short" })}</span>
            <MoonDisc phase={day.moon.phase} size="24px" south={south} />
            <span>{Math.round(day.moon.lit * 100)}%</span>
          </div>
        ))}
      </div>
      <Chips
        label="Halbkugel"
        value={south ? "south" : "north"}
        options={[
          { value: "north", label: "Nordhalbkugel" },
          { value: "south", label: "Südhalbkugel" },
        ]}
        onChange={(value) => setConfig({ hemisphere: value === "south" ? "south" : "north" })}
      />
      <p className="nova-w-foot">Berechnet aus dem mittleren Mondzyklus, ohne Internet. Die Daten stimmen auf etwa einen halben Tag.</p>
    </div>
  );
}

export const moonWidget = defineWidget<MoonConfig>({
  kind: "moon",
  name: "Mondphase",
  description: "Die heutige Mondphase mit Beleuchtung, nächstem Vollmond und Neumond – berechnet, ohne Internet.",
  category: "info",
  icon: Moon,
  sizes: ["s", "m", "l"],
  defaultSize: "s",
  defaults: { hemisphere: "north" },
  keywords: "mond mondphase vollmond neumond halbmond sichel zunehmend abnehmend nacht himmel astronomie lunar moon",
  cardWidth: 320,
  Tile: MoonTile,
  Card: MoonCard,
});

// ===========================================================================
// Sonnenstand
// ===========================================================================

/** The sun's height over the horizon (degrees) at a moment, for a place (east longitude positive). */
export function sunAltitude(at: number, latitude: number, longitude: number): number {
  const d = at / DAY + 2440587.5 - 2451545.0;
  const anomaly = (357.528 + 0.9856003 * d) * RAD;
  const lambda = (280.46 + 0.9856474 * d + 1.915 * Math.sin(anomaly) + 0.02 * Math.sin(2 * anomaly)) * RAD;
  const epsilon = (23.439 - 0.0000004 * d) * RAD;
  const declination = Math.asin(Math.sin(epsilon) * Math.sin(lambda));
  const ascension = Math.atan2(Math.cos(epsilon) * Math.sin(lambda), Math.cos(lambda));
  const sidereal = (280.46061837 + 360.98564736629 * d) * RAD;
  const hour = sidereal + longitude * RAD - ascension;
  const sine = Math.sin(latitude * RAD) * Math.sin(declination) + Math.cos(latitude * RAD) * Math.cos(declination) * Math.cos(hour);
  return Math.asin(clamp(sine, -1, 1)) / RAD;
}

const STEPS = 144;
/** The sun's upper edge on the horizon, with the air bending its light. */
const HORIZON_ALT = -0.833;
const CIVIL_ALT = -6;

interface SunDay {
  start: number;
  end: number;
  alts: number[];
  rise: number | null;
  set: number | null;
  dawn: number | null;
  dusk: number | null;
  noon: number;
  peak: number;
  /** No sunrise or sunset all day: the sun stays up or down. */
  always: "day" | "night" | null;
}

function crossings(alts: readonly number[], level: number, start: number, step: number): { up: number | null; down: number | null } {
  let up: number | null = null;
  let down: number | null = null;
  for (let i = 1; i < alts.length; i += 1) {
    const a = alts[i - 1] ?? 0;
    const b = alts[i] ?? 0;
    if (a < level && b >= level && up === null) up = start + (i - 1 + (level - a) / (b - a)) * step;
    if (a >= level && b < level) down = start + (i - 1 + (a - level) / (a - b)) * step;
  }
  return { up, down };
}

export function sunDay(start: number, latitude: number, longitude: number): SunDay {
  const end = shiftDay(start, 1);
  const step = (end - start) / STEPS;
  const alts = Array.from({ length: STEPS + 1 }, (_, i) => sunAltitude(start + i * step, latitude, longitude));
  let top = 0;
  alts.forEach((alt, i) => {
    if (alt > (alts[top] ?? -90)) top = i;
  });
  const before = alts[top - 1] ?? alts[top] ?? 0;
  const mid = alts[top] ?? 0;
  const after = alts[top + 1] ?? mid;
  const curve = before - 2 * mid + after;
  const offset = curve !== 0 ? clamp((0.5 * (before - after)) / curve, -1, 1) : 0;
  const noon = start + (top + offset) * step;
  const edge = crossings(alts, HORIZON_ALT, start, step);
  const civil = crossings(alts, CIVIL_ALT, start, step);
  return {
    start,
    end,
    alts,
    rise: edge.up,
    set: edge.down,
    dawn: civil.up,
    dusk: civil.down,
    noon,
    peak: Math.max(mid, sunAltitude(noon, latitude, longitude)),
    always: edge.up === null && edge.down === null ? (mid > HORIZON_ALT ? "day" : "night") : null,
  };
}

/** What the sky is like at a height: day, golden hour, the three twilights, night. */
function skyState(alt: number): string {
  if (alt >= 6) return "Tag";
  if (alt >= HORIZON_ALT) return "Goldene Stunde";
  if (alt >= -6) return "Bürgerliche Dämmerung";
  if (alt >= -12) return "Nautische Dämmerung";
  if (alt >= -18) return "Astronomische Dämmerung";
  return "Nacht";
}
const degrees = (alt: number) => `${Math.round(alt) < 0 ? "−" : ""}${Math.abs(Math.round(alt))}°`;

interface SunConfig {
  lat: number;
  lon: number;
}

const BERLIN = { lat: 52.52, lon: 13.41 };
const CITIES: readonly { name: string; lat: number; lon: number }[] = [
  { name: "Berlin", lat: 52.52, lon: 13.41 },
  { name: "Hamburg", lat: 53.55, lon: 9.99 },
  { name: "München", lat: 48.14, lon: 11.58 },
  { name: "Köln", lat: 50.94, lon: 6.96 },
  { name: "Wien", lat: 48.21, lon: 16.37 },
  { name: "Zürich", lat: 47.38, lon: 8.54 },
  { name: "Tromsø", lat: 69.65, lon: 18.96 },
  { name: "Kapstadt", lat: -33.92, lon: 18.42 },
];

function placeOf(config: Partial<SunConfig>): SunConfig {
  return { lat: clamp(num(config.lat, BERLIN.lat), -80, 80), lon: clamp(num(config.lon, BERLIN.lon), -180, 180) };
}

function useSun(preview: boolean, config: Partial<SunConfig>, every: number) {
  const tick = useNow(every, !preview);
  // A picture shows the sun in the afternoon, whatever the hour.
  const now = preview ? atHour(tick, 14) : tick;
  const { lat, lon } = placeOf(config);
  const start = dayStart(now);
  const today = useMemo(() => sunDay(start, lat, lon), [start, lat, lon]);
  const yesterday = useMemo(() => sunDay(shiftDay(start, -1), lat, lon), [start, lat, lon]);
  const needTomorrow = !(today.rise !== null && now < today.rise) && !(today.set !== null && now < today.set);
  const tomorrow = useMemo(() => (needTomorrow ? sunDay(shiftDay(start, 1), lat, lon) : null), [needTomorrow, start, lat, lon]);
  const alt = sunAltitude(now, lat, lon);
  let next: { label: string; at: number } | null = null;
  if (today.rise !== null && now < today.rise) next = { label: "Aufgang", at: today.rise };
  else if (today.set !== null && now < today.set) next = { label: "Untergang", at: today.set };
  else if (tomorrow?.rise != null) next = { label: "Aufgang", at: tomorrow.rise };
  return { lat, lon, now, today, yesterday, next, alt, up: alt > HORIZON_ALT };
}

const ARC_W = 240;
const ARC_H = 112;
const ARC_HORIZON = 72;

function SunArc({ day, now, lat, lon, compact, style }: { day: SunDay; now: number; lat: number; lon: number; compact?: boolean; style?: CSSProperties }) {
  const uid = useId().replace(/[^a-zA-Z0-9]/g, "");
  const scale = 56 / Math.max(20, day.peak);
  const yOf = (alt: number) => clamp(ARC_HORIZON - alt * scale, 6, 106);
  const last = day.alts.length - 1;
  const line = day.alts.map((alt, i) => `${i ? "L" : "M"}${((i / last) * ARC_W).toFixed(1)} ${yOf(alt).toFixed(1)}`).join(" ");
  const span = day.end - day.start;
  const at = (ms: number) => clamp((ms - day.start) / span, 0, 1) * ARC_W;
  const alt = sunAltitude(now, lat, lon);
  const sunUp = alt > HORIZON_ALT;
  const mx = at(now);
  const my = yOf(alt);
  return (
    <svg className="pk-moon-sunclock-arc" viewBox={`0 0 ${ARC_W} ${ARC_H}`} style={style} aria-hidden>
      <defs>
        <linearGradient id={`${uid}f`} x1="0" y1="0" x2="0" y2="1">
          <stop offset="0" stopColor="#fbbf24" stopOpacity="0.38" />
          <stop offset="1" stopColor="#fbbf24" stopOpacity="0.02" />
        </linearGradient>
        <clipPath id={`${uid}u`}>
          <rect x="0" y="0" width={ARC_W} height={ARC_HORIZON} />
        </clipPath>
        <clipPath id={`${uid}d`}>
          <rect x="0" y={ARC_HORIZON} width={ARC_W} height={ARC_H - ARC_HORIZON} />
        </clipPath>
      </defs>
      <rect x="0" y={ARC_HORIZON} width={ARC_W} height={ARC_H - ARC_HORIZON} fill="rgb(0 0 0 / 0.16)" />
      <path d={`${line} L${ARC_W} ${ARC_H} L0 ${ARC_H} Z`} fill={`url(#${uid}f)`} clipPath={`url(#${uid}u)`} />
      <path d={line} fill="none" stroke="rgb(255 255 255 / 0.3)" strokeWidth="1.6" strokeLinejoin="round" vectorEffect="non-scaling-stroke" clipPath={`url(#${uid}d)`} />
      <path d={line} fill="none" stroke="#fbbf24" strokeWidth="2" strokeLinejoin="round" vectorEffect="non-scaling-stroke" clipPath={`url(#${uid}u)`} />
      <line x1="0" y1={ARC_HORIZON} x2={ARC_W} y2={ARC_HORIZON} stroke="rgb(255 255 255 / 0.3)" strokeWidth="1" vectorEffect="non-scaling-stroke" />
      {!compact && day.rise !== null && <circle cx={at(day.rise)} cy={ARC_HORIZON} r="2.6" fill="#fbbf24" />}
      {!compact && day.set !== null && <circle cx={at(day.set)} cy={ARC_HORIZON} r="2.6" fill="#fb923c" />}
      <g data-sun style={{ transform: `translate(${mx.toFixed(1)}px, ${my.toFixed(1)}px)` }}>
        {sunUp ? (
          <>
            <circle r="11" fill="#fbbf24" opacity="0.22" />
            <circle r="6.5" fill="#fcd34d" />
          </>
        ) : (
          <circle r="5" fill="#94a3b8" stroke="rgb(255 255 255 / 0.4)" strokeWidth="1" />
        )}
      </g>
    </svg>
  );
}

function SunTile({ config, size, preview }: DockWidgetProps<SunConfig>) {
  const { lat, lon, now, today, next, up } = useSun(preview, config, MIN);
  const time = today.always && !next ? "–" : clock(next?.at ?? null);
  const label = today.always === "day" ? "Polartag" : today.always === "night" ? "Polarnacht" : (next?.label ?? "–");
  const length = today.rise !== null && today.set !== null ? spanText(today.set - today.rise) : null;
  const title = `${label} ${time}`;
  if (size === "s") {
    return (
      <TileBox>
        <span className="pk-moon-sunclock-col" title={title}>
          <SunArc day={today} now={now} lat={lat} lon={lon} compact style={{ width: "3.1em" }} />
          <b>{time}</b>
        </span>
      </TileBox>
    );
  }
  return (
    <TileBox>
      <span className="pk-moon-sunclock-row" title={title}>
        <SunArc day={today} now={now} lat={lat} lon={lon} compact style={{ width: "3.3em", flex: "none" }} />
        <span className="pk-moon-sunclock-stack">
          <b>{time}</b>
          <span>{label}</span>
        </span>
        {size === "l" && (
          <span className="pk-moon-sunclock-stack">
            <b>{up ? <Sun size="1em" style={{ verticalAlign: "-0.12em", color: "#fbbf24" }} /> : <Moon size="1em" style={{ verticalAlign: "-0.12em" }} />}</b>
            <span>{length ?? (today.always === "day" ? "Sonne bleibt" : "Sonne bleibt weg")}</span>
          </span>
        )}
      </span>
    </TileBox>
  );
}

function SunCard({ config, setConfig, preview }: DockWidgetProps<SunConfig>) {
  const { lat, lon, now, today, yesterday, alt } = useSun(preview, config, 30_000);
  const city = CITIES.find((c) => Math.abs(c.lat - lat) < 0.05 && Math.abs(c.lon - lon) < 0.05) ?? null;
  const length = today.rise !== null && today.set !== null ? today.set - today.rise : null;
  const before = yesterday.rise !== null && yesterday.set !== null ? yesterday.set - yesterday.rise : null;
  const change = length !== null && before !== null ? Math.round((length - before) / MIN) : null;
  const trend = change === null ? "" : change === 0 ? "wie gestern" : `${change > 0 ? "+" : "−"}${Math.abs(change)} Min. zu gestern`;
  const note =
    today.always === "day"
      ? "Polartag: die Sonne geht heute nicht unter."
      : today.always === "night"
        ? "Polarnacht: die Sonne geht heute nicht auf."
        : today.rise !== null && now < today.rise
          ? `Aufgang in ${spanText(today.rise - now)}.`
          : today.set !== null && now < today.set
            ? `Noch ${spanText(today.set - now)} hell.`
            : "Die Sonne ist untergegangen.";
  return (
    <div className="nova-w-card">
      <CardHead icon={Sunrise} title={`Sonnenstand · ${city?.name ?? "eigener Ort"}`} />
      <div className="pk-moon-sunclock-sky" data-night={alt <= HORIZON_ALT || undefined}>
        <SunArc day={today} now={now} lat={lat} lon={lon} />
        <div className="pk-moon-sunclock-times">
          <span>
            <Sunrise size={15} /> {today.always ? "–" : clock(today.rise)}
          </span>
          <small>{length !== null ? `${spanText(length)} Tag` : today.always === "day" ? "Polartag" : "Polarnacht"}</small>
          <span>
            <Sunset size={15} /> {today.always ? "–" : clock(today.set)}
          </span>
        </div>
      </div>
      <p className="nova-w-foot">{note}</p>
      <div className="pk-moon-sunclock-stats">
        <div className="pk-moon-sunclock-stat">
          <small>Sonnenhöhe jetzt</small>
          <b>{degrees(alt)}</b>
          <span>{skyState(alt)}</span>
        </div>
        <div className="pk-moon-sunclock-stat">
          <small>Höchststand</small>
          <b>{degrees(today.peak)}</b>
          <span>um {clock(today.noon)} Uhr</span>
        </div>
        <div className="pk-moon-sunclock-stat">
          <small>Bürgerliche Dämmerung</small>
          <b>{today.dawn !== null || today.dusk !== null ? `${clock(today.dawn)} – ${clock(today.dusk)}` : "–"}</b>
          <span>Sonne bis −6° unter dem Horizont</span>
        </div>
        <div className="pk-moon-sunclock-stat">
          <small>Tageslicht</small>
          <b>{length !== null ? spanText(length) : "–"}</b>
          <span>{trend || "ohne Auf- und Untergang"}</span>
        </div>
      </div>
      <div className="pk-moon-sunclock-place">
        <Chips
          label="Ort"
          value={city?.name ?? null}
          options={CITIES.map((c) => ({ value: c.name, label: c.name }))}
          onChange={(name) => {
            const pick = CITIES.find((c) => c.name === name);
            if (pick) setConfig({ lat: pick.lat, lon: pick.lon });
          }}
        />
        <Stepper label="Breitengrad" value={lat} min={-80} max={80} step={0.5} format={(v) => `${comma(Math.abs(v))}° ${v >= 0 ? "N" : "S"}`} onChange={(v) => setConfig({ lat: Math.round(v * 10) / 10 })} />
        <Stepper label="Längengrad" value={lon} min={-180} max={180} step={0.5} format={(v) => `${comma(Math.abs(v))}° ${v >= 0 ? "O" : "W"}`} onChange={(v) => setConfig({ lon: Math.round(v * 10) / 10 })} />
      </div>
      <p className="nova-w-foot">
        <MapPin size={11} style={{ verticalAlign: "-0.1em" }} /> Berechnet aus Breiten- und Längengrad, ohne Internet. Die Zeiten gelten in der Zeitzone deines PCs.
      </p>
    </div>
  );
}

export const sunclockWidget = defineWidget<SunConfig>({
  kind: "sunclock",
  name: "Sonnenstand",
  description: "Sonnenauf- und -untergang, Tageslänge und Sonnenhöhe für deinen Ort – berechnet, ohne Internet.",
  category: "info",
  icon: Sunrise,
  sizes: ["s", "m", "l"],
  defaultSize: "s",
  defaults: { lat: BERLIN.lat, lon: BERLIN.lon },
  keywords: "sonne sonnenaufgang sonnenuntergang sonnenstand dämmerung tageslicht tageslänge goldene stunde polartag breitengrad sunrise sunset",
  cardWidth: 330,
  Tile: SunTile,
  Card: SunCard,
});
