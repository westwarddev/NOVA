import { Clock3 } from "lucide-react";
import { Fragment, type ReactNode, useEffect, useRef, useState } from "react";
import { timeWords } from "@/features/dock/widgets/builtin/clocks";
import { sunTimes } from "@/features/dock/widgets/builtin/media";
import type { Area } from "../types";
import { DayRuler, dotColumns, Dots, useWallWeather, type WallWeather, WeatherLine } from "./parts";
import { dateText, dayShare, dayText, litLetters, shortDateText, two, useClock, weekdayText, WORD_BOARD } from "./time";
import { defineWall, type WallProps } from "./types";

// The desktop's large clock: eight faces, each with the date, the weather and the day's ruler
// as the user wants them. Nothing ticks but the full minute (or second, when asked for).

export type Face = "fein" | "punkte" | "worte" | "klappen" | "zeiger" | "hochkant" | "ring" | "zeile";

export interface ClockConfig {
  face: Face;
  date: boolean;
  weather: boolean;
  seconds: boolean;
  ruler: boolean;
}

export const FACES: readonly { value: Face; label: string }[] = [
  { value: "fein", label: "Fein" },
  { value: "punkte", label: "Punkte" },
  { value: "zeile", label: "Zeile" },
  { value: "hochkant", label: "Hochkant" },
  { value: "worte", label: "Wortuhr" },
  { value: "klappen", label: "Klappzahlen" },
  { value: "zeiger", label: "Zeiger" },
  { value: "ring", label: "Tagesring" },
];

const PAD = 28;
const DOT_PITCH = 11;
/** Which extras a face has room for. */
const HAS: Record<Face, { seconds: boolean; ruler: boolean }> = {
  fein: { seconds: true, ruler: true },
  punkte: { seconds: true, ruler: true },
  worte: { seconds: false, ruler: false },
  klappen: { seconds: true, ruler: false },
  zeiger: { seconds: true, ruler: false },
  hochkant: { seconds: false, ruler: false },
  ring: { seconds: false, ruler: false },
  zeile: { seconds: false, ruler: false },
};

export function clockBox(config: ClockConfig): Area {
  const line = config.date || config.weather ? 38 : 0;
  // A face this NOVA doesn't know (its settings come from a newer one) is the plain one.
  const face = config.face in HAS ? config.face : "fein";
  const ruler = config.ruler && HAS[face].ruler ? 40 : 0;
  switch (face) {
    case "fein":
      return { w: config.seconds ? 416 : 352, h: PAD * 2 + 92 + ruler + line };
    case "punkte":
      return { w: dotColumns(config.seconds ? "00:00:00" : "00:00") * DOT_PITCH + PAD * 2, h: PAD * 2 + 7 * DOT_PITCH + ruler + line };
    case "worte":
      return { w: 350, h: 336 + line };
    case "klappen":
      return { w: config.seconds ? 500 : 400, h: PAD * 2 + 112 + line };
    case "zeiger":
      return { w: 300, h: 300 + line };
    case "hochkant":
      return { w: 224, h: 306 + (config.date ? 58 : 0) + (config.weather ? 34 : 0) };
    case "ring":
      return { w: 320, h: 320 };
    case "zeile":
      return { w: 152 + (config.date ? 280 : 0) + (config.weather ? 220 : 0), h: 76 };
  }
}

interface FaceProps {
  at: Date;
  config: ClockConfig;
  weather: WallWeather | null;
}

/** "20:34", its colon quiet. */
function Thin({ at, seconds, className }: { at: Date; seconds?: boolean; className: string }) {
  return (
    <span className={className}>
      {two(at.getHours())}
      <i>:</i>
      {two(at.getMinutes())}
      {seconds && <small>{two(at.getSeconds())}</small>}
    </span>
  );
}

/** The line under the numbers: the date, the weather at its end. */
function Line({ at, config, weather }: FaceProps) {
  if (!config.date && !config.weather) return null;
  return (
    <span className="nd-line">
      {config.date && <span className="nd-caps">{config.weather && weather ? shortDateText(at) : dateText(at)}</span>}
      {config.weather && <WeatherLine weather={weather} words={!config.date} />}
    </span>
  );
}

function FineFace(props: FaceProps) {
  return (
    <>
      <Thin at={props.at} seconds={props.config.seconds} className="nd-thin" />
      {props.config.ruler && <DayRuler at={props.at} />}
      <Line {...props} />
    </>
  );
}

function DotsFace(props: FaceProps) {
  const { at, config } = props;
  const text = `${two(at.getHours())}:${two(at.getMinutes())}${config.seconds ? `:${two(at.getSeconds())}` : ""}`;
  return (
    <>
      <Dots text={text} pitch={DOT_PITCH} />
      {config.ruler && <DayRuler at={at} />}
      <Line {...props} />
    </>
  );
}

function WordsFace(props: FaceProps) {
  const { at } = props;
  const lit = litLetters(timeWords(at.getHours(), at.getMinutes()));
  return (
    <>
      <span className="nd-words">
        {WORD_BOARD.map((row, r) =>
          [...row].map((letter, c) => (
            <i key={`${r}:${c}`} data-on={lit.has(`${r}:${c}`) || undefined}>
              {letter}
            </i>
          )),
        )}
      </span>
      <span className="nd-words-dots">
        {[1, 2, 3, 4].map((n) => (
          <b key={n} data-on={at.getMinutes() % 5 >= n || undefined} />
        ))}
      </span>
      <Line {...props} />
    </>
  );
}

const FOLD_MS = 620;

/** One flap: the new number folds down over the old one. */
function Flap({ value, small = false }: { value: string; small?: boolean }) {
  const [shown, setShown] = useState(value);
  const [old, setOld] = useState<string | null>(null);
  const now = useRef(value);
  useEffect(() => {
    if (value === now.current) return;
    setOld(now.current);
    setShown(value);
    now.current = value;
    const timer = setTimeout(() => setOld(null), FOLD_MS);
    return () => clearTimeout(timer);
  }, [value]);
  return (
    <span className="nd-flap" data-small={small || undefined}>
      <span className="nd-flap-top">{shown}</span>
      <span className="nd-flap-bottom">{old ?? shown}</span>
      {old !== null && (
        <Fragment key={shown}>
          <span className="nd-flap-top nd-flap-falls">{old}</span>
          <span className="nd-flap-bottom nd-flap-lands">{shown}</span>
        </Fragment>
      )}
    </span>
  );
}

function FlapsFace(props: FaceProps) {
  const { at, config } = props;
  return (
    <>
      <span className="nd-flaps">
        <Flap value={two(at.getHours())} />
        <Flap value={two(at.getMinutes())} />
        {config.seconds && <Flap value={two(at.getSeconds())} small />}
      </span>
      <Line {...props} />
    </>
  );
}

function HandsFace(props: FaceProps) {
  const { at, config } = props;
  const minute = at.getMinutes() + (config.seconds ? at.getSeconds() / 60 : 0);
  return (
    <>
      <svg className="nd-dial" viewBox="0 0 244 244" aria-hidden>
        {Array.from({ length: 60 }, (_, i) => (
          <line key={i} x1="122" x2="122" y1="4" y2={i % 5 === 0 ? 20 : 11} transform={`rotate(${i * 6} 122 122)`} className={i % 5 === 0 ? "nd-dial-hour" : "nd-dial-minute"} />
        ))}
        {[12, 3, 6, 9].map((n, i) => (
          <text key={n} x={122 + 88 * Math.sin((i * Math.PI) / 2)} y={122 - 88 * Math.cos((i * Math.PI) / 2)} className="nd-dial-number">
            {n}
          </text>
        ))}
        <line x1="122" y1="134" x2="122" y2="64" className="nd-hand-hour" transform={`rotate(${((at.getHours() % 12) + minute / 60) * 30} 122 122)`} />
        <line x1="122" y1="138" x2="122" y2="26" className="nd-hand-minute" transform={`rotate(${minute * 6} 122 122)`} />
        {config.seconds && <line x1="122" y1="146" x2="122" y2="18" className="nd-hand-second" transform={`rotate(${at.getSeconds() * 6} 122 122)`} />}
        <circle cx="122" cy="122" r="4.5" className="nd-dial-pin" />
      </svg>
      <Line {...props} />
    </>
  );
}

function TallFace({ at, config, weather }: FaceProps) {
  return (
    <>
      <span className="nd-tall">
        <span>{two(at.getHours())}</span>
        <span>{two(at.getMinutes())}</span>
      </span>
      {config.date && (
        <span className="nd-tall-date">
          <span className="nd-caps nd-soft">{weekdayText(at)}</span>
          <span className="nd-caps">{dayText(at)}</span>
        </span>
      )}
      {config.weather && <WeatherLine weather={weather} />}
    </>
  );
}

/** A point on the day's circle: midnight at the bottom, noon at the top. */
const onRing = (share: number, radius: number): [number, number] => {
  const turn = share * 2 * Math.PI;
  return [132 - radius * Math.sin(turn), 132 + radius * Math.cos(turn)];
};

function RingFace({ at, config, weather }: FaceProps) {
  const now = dayShare(at);
  const [x, y] = onRing(now, 122);
  const arc = (from: number, to: number) => {
    const [x0, y0] = onRing(from, 122);
    const [x1, y1] = onRing(to, 122);
    return `M${x0.toFixed(2)} ${y0.toFixed(2)}A122 122 0 ${to - from > 0.5 ? 1 : 0} 1 ${x1.toFixed(2)} ${y1.toFixed(2)}`;
  };
  const sun = weather ? sunTimes(at, weather.place.latitude, weather.place.longitude) : null;
  const light = sun?.rise && sun.set ? [dayShare(new Date(sun.rise)), dayShare(new Date(sun.set))] : null;
  return (
    <>
      <svg className="nd-ring" viewBox="0 0 264 264" aria-hidden>
        <circle cx="132" cy="132" r="122" className="nd-ring-track" />
        {light && light[1]! > light[0]! && <path d={arc(light[0]!, light[1]!)} className="nd-ring-light" />}
        {now > 0.002 && <path d={arc(0, now)} className="nd-ring-gone" />}
        {Array.from({ length: 24 }, (_, hour) => {
          const [a, b] = [onRing(hour / 24, 110), onRing(hour / 24, hour % 6 === 0 ? 100 : 106)];
          return <line key={hour} x1={a[0]} y1={a[1]} x2={b[0]} y2={b[1]} className={hour % 6 === 0 ? "nd-dial-hour" : "nd-dial-minute"} />;
        })}
        <circle cx={x} cy={y} r="7" className="nd-ring-now" />
      </svg>
      <span className="nd-ring-inside">
        <Thin at={at} className="nd-thin nd-thin-small" />
        {config.date && <span className="nd-caps">{`${at.toLocaleDateString("de-DE", { weekday: "short" }).replace(".", "")} ${at.getDate()}. ${at.toLocaleDateString("de-DE", { month: "short" }).replace(".", "")}`}</span>}
        {config.weather && <WeatherLine weather={weather} words={false} />}
      </span>
    </>
  );
}

function LineFace({ at, config, weather }: FaceProps) {
  return (
    <span className="nd-strip">
      <Thin at={at} className="nd-strip-time" />
      {config.date && <span className="nd-strip-part">{dateText(at)}</span>}
      {config.weather && weather && (
        <span className="nd-strip-part">
          <WeatherLine weather={weather} />
        </span>
      )}
    </span>
  );
}

const VIEWS: Record<Face, (props: FaceProps) => ReactNode> = { fein: FineFace, punkte: DotsFace, worte: WordsFace, klappen: FlapsFace, zeiger: HandsFace, hochkant: TallFace, ring: RingFace, zeile: LineFace };

function Clock({ config, preview }: WallProps<ClockConfig>) {
  const face: Face = config.face in VIEWS ? config.face : "fein";
  const at = useClock(config.seconds && HAS[face].seconds);
  const weather = useWallWeather(config.weather, preview);
  const FaceView = VIEWS[face];
  return (
    <div className="nd-clock" data-face={face} role="img" aria-label={`${two(at.getHours())}:${two(at.getMinutes())} Uhr${config.date ? `, ${dateText(at)}` : ""}`}>
      <FaceView at={at} config={config} weather={weather} />
    </div>
  );
}

const has = (what: "seconds" | "ruler") => (config: Record<string, unknown>) => HAS[(config.face as Face) ?? "fein"]?.[what] ?? false;

export const clockWall = defineWall<ClockConfig>({
  kind: "wall-clock",
  name: "Große Uhr",
  description: "Acht Zifferblätter, vom feinen Schriftzug bis zur Wortuhr, mit Datum und Wetter.",
  icon: Clock3,
  keywords: "uhr zeit datum wetter wortuhr klappzahlen analog punktmatrix ring",
  box: clockBox,
  defaults: { face: "fein", date: true, weather: false, seconds: false, ruler: true },
  defaultStyle: "glass",
  defaultSize: "m",
  options: [
    { kind: "choice", key: "face", label: "Zifferblatt", options: FACES },
    { kind: "switch", key: "date", label: "Datum" },
    { kind: "switch", key: "weather", label: "Wetter", hint: "Für den Ort aus den Live-Infos" },
    { kind: "switch", key: "seconds", label: "Sekunden", when: has("seconds") },
    { kind: "switch", key: "ruler", label: "Tageslineal", hint: "24 Striche und wo der Tag gerade steht", when: has("ruler") },
  ],
  View: Clock,
});
