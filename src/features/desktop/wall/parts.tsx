import { createContext, type CSSProperties, useContext } from "react";
import { describeDockWeather } from "@/features/dock/dockWeather";
import { sampleForecast } from "@/features/dock/widgets/builtin/media";
import { useForecastFor, useWeatherPlace, type WeatherPlace } from "@/features/dock/widgets/runtime";
import type { Forecast } from "@/features/live/api";
import { dayShare } from "./time";

/** What the desktop's own widgets know about the user. */
export interface WallData {
  name: string;
}
export const WallDataContext = createContext<WallData>({ name: "" });
export const useWallData = () => useContext(WallDataContext);

// ---------------------------------------------------------------------------
// Numbers out of dots
// ---------------------------------------------------------------------------

const SIGNS: Record<string, readonly string[]> = {
  "0": [".###.", "#...#", "#...#", "#...#", "#...#", "#...#", ".###."],
  "1": ["..#..", ".##..", "..#..", "..#..", "..#..", "..#..", ".###."],
  "2": [".###.", "#...#", "....#", "...#.", "..#..", ".#...", "#####"],
  "3": [".###.", "#...#", "....#", "..##.", "....#", "#...#", ".###."],
  "4": ["...#.", "..##.", ".#.#.", "#..#.", "#####", "...#.", "...#."],
  "5": ["#####", "#....", "####.", "....#", "....#", "#...#", ".###."],
  "6": ["..##.", ".#...", "#....", "####.", "#...#", "#...#", ".###."],
  "7": ["#####", "....#", "...#.", "..#..", ".#...", ".#...", ".#..."],
  "8": [".###.", "#...#", "#...#", ".###.", "#...#", "#...#", ".###."],
  "9": [".###.", "#...#", "#...#", ".####", "....#", "...#.", ".##.."],
  ":": [".", ".", "#", ".", "#", ".", "."],
  "-": ["...", "...", "...", "###", "...", "...", "..."],
  "°": ["##", "##", "..", "..", "..", "..", ".."],
  " ": ["..", "..", "..", "..", "..", "..", ".."],
};

/** How many dots wide a text is (one free column between signs). */
export function dotColumns(text: string): number {
  return [...text].reduce((sum, sign) => sum + (SIGNS[sign]?.[0]?.length ?? 0) + (SIGNS[sign] ? 1 : 0), 0) - 1;
}

/** A text as a board of dots: the lit ones bright, the others faintly there. Two paths, however long it is. */
export function Dots({ text, pitch, bare = false }: { text: string; pitch: number; bare?: boolean }) {
  const radius = pitch * 0.336;
  let lit = "";
  let unlit = "";
  let column = 0;
  for (const sign of text) {
    const rows = SIGNS[sign];
    if (!rows) continue;
    for (const [y, row] of rows.entries()) {
      for (const [x, cell] of [...row].entries()) {
        const dot = `M${((column + x) * pitch + pitch / 2 - radius).toFixed(2)} ${(y * pitch + pitch / 2).toFixed(2)}a${radius} ${radius} 0 1 0 ${radius * 2} 0a${radius} ${radius} 0 1 0 ${-radius * 2} 0`;
        if (cell === "#") lit += dot;
        else if (sign !== " " && sign !== "°") unlit += dot;
      }
    }
    column += rows[0]!.length + 1;
  }
  const width = Math.max(1, column - 1) * pitch;
  return (
    <svg className="nd-dots" width={width} height={7 * pitch} viewBox={`0 0 ${width} ${7 * pitch}`} aria-hidden>
      {!bare && <path d={unlit} className="nd-dots-off" />}
      <path d={lit} className="nd-dots-on" />
    </svg>
  );
}

// ---------------------------------------------------------------------------
// The day as a ruler: 24 marks, longer ones every six hours, a glowing one for now
// ---------------------------------------------------------------------------

export function DayRuler({ at, marks = [] }: { at: Date; marks?: readonly number[] }) {
  return (
    <span className="nd-ruler" aria-hidden>
      {Array.from({ length: 25 }, (_, hour) => (
        <i key={hour} data-long={hour % 6 === 0 || undefined} style={{ left: `${(hour / 24) * 100}%` }} />
      ))}
      {marks.map((share, i) => (
        <b key={i} className="nd-ruler-task" style={{ left: `${share * 100}%` }} />
      ))}
      <b className="nd-ruler-now" style={{ left: `${dayShare(at) * 100}%` } as CSSProperties} />
    </span>
  );
}

// ---------------------------------------------------------------------------
// The weather of NOVA's place
// ---------------------------------------------------------------------------

export interface WallWeather {
  place: WeatherPlace;
  data: Forecast;
}

/** The weather, or null without a place (or while it loads); in a picture a sample. */
export function useWallWeather(wanted: boolean, preview: boolean): WallWeather | null {
  const settings = useWeatherPlace(wanted);
  const place = settings.data?.place ?? null;
  const forecast = useForecastFor(place, settings.data?.fahrenheit ?? false, wanted);
  if (!wanted) return null;
  if (place && forecast.data) return { place, data: forecast.data };
  return preview ? { place: place ?? { name: "Berlin", latitude: 52.52, longitude: 13.41 }, data: sampleForecast(Date.now()) } : null;
}

const degrees = (n: number) => `${Math.round(n)}°`.replace("-", "−");
export { degrees };

/** "4° Leicht bewölkt", with its sign. */
export function WeatherLine({ weather, words = true }: { weather: WallWeather | null; words?: boolean }) {
  if (!weather) return null;
  const { temperature, weatherCode, isDay } = weather.data.current;
  const { label, icon: Icon } = describeDockWeather(weatherCode, isDay);
  return (
    <span className="nd-weather">
      <Icon size="1.25em" strokeWidth={1.6} aria-hidden={words || undefined} aria-label={words ? undefined : label} />
      <span>{degrees(temperature)}</span>
      {words && <span className="nd-soft">{label}</span>}
    </span>
  );
}
