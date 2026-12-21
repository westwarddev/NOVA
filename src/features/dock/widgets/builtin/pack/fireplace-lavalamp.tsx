import { Droplets, Flame, Power } from "lucide-react";
import { useId, type CSSProperties } from "react";
import { Btn, CardHead, Chips, TileBox } from "../../kit";
import { useNow } from "../../runtime";
import { defineWidget, type DockWidgetProps } from "../../types";
import "./fireplace-lavalamp.css";

// Two calm ones: a fireplace and a lava lamp. In the bar both are a still picture (nothing moves,
// nothing ticks but a minute hand for the fire's timer); the flicker and the rising wax run in
// CSS only while the card is open. Both keep their little settings in the widget's config.

const P = "pk-fireplace-lavalamp";
const MINUTE = 60_000;

/** An id safe inside url(#…): useId's colons stay out of it. */
function useSvgId(): string {
  return `${P}-${useId().replace(/[^a-zA-Z0-9]/g, "")}`;
}

// ===========================================================================
// Kaminfeuer
// ===========================================================================

interface FireConfig {
  /** 1 sanft, 2 gemütlich, 3 lodernd. */
  level: number;
  /** Minutes until it burns down; 0 = it burns on. */
  timer: number;
  /** When it burns down (ms since 1970); 0 = never. */
  until: number;
}

const FIRE_LEVELS: readonly { value: number; label: string }[] = [
  { value: 1, label: "Sanft" },
  { value: 2, label: "Gemütlich" },
  { value: 3, label: "Lodernd" },
];
const FIRE_TIMERS: readonly { value: number; label: string }[] = [
  { value: 0, label: "Dauerhaft" },
  { value: 15, label: "15 Min." },
  { value: 30, label: "30 Min." },
  { value: 60, label: "1 Std." },
];
const FIRE_SCALE: Record<number, number> = { 1: 0.72, 2: 0.92, 3: 1.12 };
const FIRE_WORDS: Record<number, string> = { 1: "brennt sanft", 2: "knistert", 3: "lodert" };

interface Tongue {
  x: number;
  s: number;
  /** Seconds of one flicker. */
  t: number;
  /** Start offset (s, negative so they never begin in step). */
  d: number;
  /** The first level it shows at. */
  from: number;
}
const TONGUES: readonly Tongue[] = [
  { x: 60, s: 1, t: 2.7, d: 0, from: 1 },
  { x: 43, s: 0.7, t: 2.2, d: -0.9, from: 1 },
  { x: 77, s: 0.76, t: 2.4, d: -1.6, from: 1 },
  { x: 28, s: 0.46, t: 1.9, d: -0.4, from: 2 },
  { x: 92, s: 0.5, t: 2.05, d: -1.2, from: 2 },
];
const SPARKS: readonly { x: number; t: number; d: number }[] = [
  { x: 48, t: 3.6, d: -0.5 },
  { x: 66, t: 4.4, d: -2.1 },
  { x: 57, t: 3.9, d: -3 },
  { x: 74, t: 4.9, d: -1.2 },
];

function fireState(config: Partial<FireConfig>, now: number, preview: boolean) {
  const level = Math.min(3, Math.max(1, Math.round(Number(config.level) || 2)));
  const timer = Number(config.timer) || 0;
  const until = preview ? 0 : Number(config.until) || 0;
  const out = until > 0 && now >= until;
  const left = until > 0 && !out ? Math.max(1, Math.ceil((until - now) / MINUTE)) : 0;
  return { level, timer, until, out, left };
}

/** The logs and the flames. `live` lets the flames flicker (card only); `out` is the glow after the fire. */
function Fire({ level, live, out }: { level: number; live: boolean; out: boolean }) {
  const id = useSvgId();
  const k = FIRE_SCALE[level] ?? 0.92;
  return (
    <svg className={`${P}-fire`} viewBox="0 0 120 100" data-live={live || undefined} data-out={out || undefined} aria-hidden>
      <defs>
        <radialGradient id={`${id}-glow`} cx="50%" cy="72%" r="55%">
          <stop offset="0" stopColor="#fb923c" stopOpacity={out ? 0.28 : 0.6} />
          <stop offset="0.6" stopColor="#ea580c" stopOpacity={out ? 0.08 : 0.2} />
          <stop offset="1" stopColor="#ea580c" stopOpacity="0" />
        </radialGradient>
        <linearGradient id={`${id}-outer`} x1="0" y1="1" x2="0" y2="0">
          <stop offset="0" stopColor="#ea580c" />
          <stop offset="0.55" stopColor="#f97316" />
          <stop offset="1" stopColor="#fbbf24" />
        </linearGradient>
        <linearGradient id={`${id}-inner`} x1="0" y1="1" x2="0" y2="0">
          <stop offset="0" stopColor="#fbbf24" />
          <stop offset="1" stopColor="#fef3c7" />
        </linearGradient>
        <linearGradient id={`${id}-log`} x1="0" y1="0" x2="0" y2="1">
          <stop offset="0" stopColor="#7c4a2a" />
          <stop offset="1" stopColor="#3b2012" />
        </linearGradient>
      </defs>
      <ellipse className={`${P}-glow`} cx="60" cy="68" rx="58" ry="44" fill={`url(#${id}-glow)`} />
      {!out &&
        TONGUES.filter((tongue) => tongue.from <= (level >= 2 ? 2 : 1)).map((tongue) => (
          <g key={tongue.x} transform={`translate(${tongue.x} 86) scale(${(tongue.s * k).toFixed(3)})`}>
            <g className={`${P}-tongue`} style={{ "--t": tongue.t, "--d": tongue.d } as CSSProperties}>
              <path d="M0 0 C-15 0 -18 -14 -12 -27 C-8 -35 -2 -41 0 -64 C4 -45 10 -39 13 -27 C18 -14 15 0 0 0 Z" fill={`url(#${id}-outer)`} />
              <path d="M0 0 C-8 0 -9.5 -9 -5.5 -17 C-3 -22 0 -26 0 -37 C3 -27 6.5 -22 7.5 -16 C10.5 -8 8.5 0 0 0 Z" fill={`url(#${id}-inner)`} />
            </g>
          </g>
        ))}
      {live &&
        !out &&
        SPARKS.map((spark) => (
          <circle key={spark.x} className={`${P}-spark`} cx={spark.x} cy="62" r="1.1" fill="#fde68a" style={{ "--t": spark.t, "--d": spark.d } as CSSProperties} />
        ))}
      <g>
        <rect x="18" y="80" width="84" height="12" rx="6" fill={`url(#${id}-log)`} transform="rotate(7 60 86)" />
        <rect x="18" y="80" width="84" height="12" rx="6" fill={`url(#${id}-log)`} transform="rotate(-7 60 86)" />
        <rect x="14" y="88" width="92" height="10" rx="5" fill="#2a160c" />
        <ellipse cx="60" cy="87" rx="30" ry="3.2" fill="#f97316" opacity={out ? 0.55 : 0.85} className={`${P}-ember`} />
        {out && (
          <>
            <ellipse cx="42" cy="84" rx="7" ry="2.2" fill="#fb923c" opacity="0.6" />
            <ellipse cx="76" cy="83" rx="8" ry="2.4" fill="#fdba74" opacity="0.5" />
          </>
        )}
      </g>
    </svg>
  );
}

const FIRE_TILE_BG = "linear-gradient(180deg, #2b1a12, #170d09)";

function FireTile({ config, size, preview }: DockWidgetProps<FireConfig>) {
  const timed = !preview && Number(config.until) > 0;
  const now = useNow(30_000, timed);
  const { level, out, left } = fireState(config, now, preview);
  const title = size === "l" ? "Kaminfeuer" : "Kamin";
  const line = out ? "nur noch Glut" : left > 0 ? `noch ${left} Min.` : (FIRE_WORDS[level] ?? "knistert");
  return (
    <TileBox className={`${P}-tile`} style={{ "--tile-bg": FIRE_TILE_BG } as CSSProperties}>
      <Fire level={level} live={false} out={out} />
      {size !== "s" && (
        <span className="nova-w-stack">
          <b className="nova-w-mid">{title}</b>
          <span className="nova-w-small">{line}</span>
        </span>
      )}
    </TileBox>
  );
}

function FireCard({ config, setConfig, preview }: DockWidgetProps<FireConfig>) {
  const timed = !preview && Number(config.until) > 0;
  const now = useNow(15_000, timed);
  const { level, timer, out, left } = fireState(config, now, preview);
  const burnFor = (minutes: number) => (minutes > 0 ? Date.now() + minutes * MINUTE : 0);
  return (
    <div className={`nova-w-card ${P}-card`}>
      <CardHead icon={Flame} title="Kaminfeuer">
        <span className={`${P}-status`}>{out ? "nur noch Glut" : left > 0 ? `noch ${left} Min.` : "brennt"}</span>
      </CardHead>
      <div className={`${P}-fire-scene`} data-out={out || undefined}>
        <Fire level={level} live out={out} />
      </div>
      <div className={`${P}-group`}>
        <span className={`${P}-label`}>Feuer</span>
        <Chips label="Stärke des Feuers" value={level} options={FIRE_LEVELS} onChange={(value) => setConfig({ level: value })} />
      </div>
      <div className={`${P}-group`}>
        <span className={`${P}-label`}>Brenndauer</span>
        <Chips label="Brenndauer" value={timer} options={FIRE_TIMERS} onChange={(value) => setConfig({ timer: value, until: burnFor(value) })} />
      </div>
      {out && (
        <Btn tone="primary" wide onClick={() => setConfig({ until: burnFor(timer) })}>
          <Flame size={14} /> Neu anfachen
        </Btn>
      )}
      <p className="nova-w-foot">Mit der Brenndauer erlischt das Feuer von selbst – praktisch zum Einschlafen oder Lesen.</p>
    </div>
  );
}

export const fireplaceWidget = defineWidget<FireConfig>({
  kind: "fireplace",
  name: "Kaminfeuer",
  description: "Ein ruhiges Kaminfeuer im Dock. Im geöffneten Fenster flackert es – mit Stärke und Brenndauer.",
  category: "well",
  icon: Flame,
  sizes: ["s", "m", "l"],
  defaultSize: "s",
  defaults: { level: 2, timer: 0, until: 0 },
  keywords: "kamin feuer flamme ofen gemütlich entspannen ruhe wärme holz glut herbst winter ambiente einschlafen",
  cardWidth: 320,
  Tile: FireTile,
  Card: FireCard,
});

// ===========================================================================
// Lavalampe
// ===========================================================================

type LampColor = "amber" | "pink" | "blue" | "green";
type LampSpeed = "calm" | "normal" | "lively";

interface LampConfig {
  color: LampColor;
  speed: LampSpeed;
  on: boolean;
}

interface Palette {
  label: string;
  /** The wax, light and darker. */
  wax: readonly [string, string];
  /** The liquid, top and bottom. */
  liquid: readonly [string, string];
  /** The light around it. */
  glow: string;
}

const PALETTES: Record<LampColor, Palette> = {
  amber: { label: "Bernstein", wax: ["#fde047", "#f97316"], liquid: ["#9a3412", "#431407"], glow: "#fb923c" },
  pink: { label: "Rosa", wax: ["#f5d0fe", "#fb7185"], liquid: ["#6b21a8", "#2e1065"], glow: "#e879f9" },
  blue: { label: "Blau", wax: ["#a5f3fc", "#38bdf8"], liquid: ["#075985", "#082f49"], glow: "#38bdf8" },
  green: { label: "Grün", wax: ["#d9f99d", "#4ade80"], liquid: ["#166534", "#052e16"], glow: "#4ade80" },
};
const LAMP_COLORS: readonly { value: LampColor; label: string }[] = (Object.keys(PALETTES) as LampColor[]).map((value) => ({ value, label: PALETTES[value].label }));
const LAMP_SPEEDS: readonly { value: LampSpeed; label: string }[] = [
  { value: "calm", label: "Träge" },
  { value: "normal", label: "Normal" },
  { value: "lively", label: "Lebhaft" },
];
const SPEED_K: Record<LampSpeed, number> = { calm: 1.6, normal: 1, lively: 0.62 };
const SPEED_WORDS: Record<LampSpeed, string> = { calm: "träge", normal: "gemächlich", lively: "lebhaft" };

interface Blob {
  x: number;
  y: number;
  r: number;
  /** How far it rises (negative, in the picture's units), how far it sways. */
  rise: number;
  sway: number;
  /** Seconds for one trip, and where in it it starts. */
  dur: number;
  delay: number;
}
const BLOBS: readonly Blob[] = [
  { x: 30, y: 72, r: 9, rise: -54, sway: 3, dur: 23, delay: -4 },
  { x: 25, y: 60, r: 6, rise: -42, sway: -4, dur: 17, delay: -11 },
  { x: 35, y: 44, r: 7, rise: -28, sway: 3, dur: 20, delay: -7 },
  { x: 29, y: 30, r: 4.6, rise: -14, sway: -2, dur: 15, delay: -2 },
  { x: 36, y: 68, r: 5, rise: -46, sway: -3, dur: 26, delay: -15 },
  { x: 23, y: 38, r: 4, rise: -18, sway: 3, dur: 19, delay: -9 },
];

function lampState(config: Partial<LampConfig>) {
  const color: LampColor = config.color && config.color in PALETTES ? config.color : "amber";
  const speed: LampSpeed = config.speed === "calm" || config.speed === "lively" ? config.speed : "normal";
  return { color, speed, on: config.on !== false, palette: PALETTES[color] };
}

/** The lamp: cap, glass with liquid and wax, base. `live` lets the wax rise (card only). */
function Lamp({ palette, live, on, speed }: { palette: Palette; live: boolean; on: boolean; speed: LampSpeed }) {
  const id = useSvgId();
  const [w1, w2] = palette.wax;
  const [l1, l2] = palette.liquid;
  return (
    <svg className={`${P}-lamp`} viewBox="0 0 60 104" data-live={live || undefined} data-on={on} style={{ "--k": SPEED_K[speed] } as CSSProperties} aria-hidden>
      <defs>
        <radialGradient id={`${id}-glow`} cx="50%" cy="50%" r="50%">
          <stop offset="0" stopColor={palette.glow} stopOpacity="0.55" />
          <stop offset="1" stopColor={palette.glow} stopOpacity="0" />
        </radialGradient>
        <linearGradient id={`${id}-liquid`} x1="0" y1="0" x2="0" y2="1">
          <stop offset="0" stopColor={l1} />
          <stop offset="1" stopColor={l2} />
        </linearGradient>
        <radialGradient id={`${id}-wax`} cx="40%" cy="35%" r="75%">
          <stop offset="0" stopColor={w1} />
          <stop offset="1" stopColor={w2} />
        </radialGradient>
        <linearGradient id={`${id}-metal`} x1="0" y1="0" x2="1" y2="0">
          <stop offset="0" stopColor="#52525b" />
          <stop offset="0.45" stopColor="#d4d4d8" />
          <stop offset="1" stopColor="#3f3f46" />
        </linearGradient>
        <clipPath id={`${id}-glass`}>
          <path d="M19 12 L41 12 L49 84 L11 84 Z" />
        </clipPath>
        <filter id={`${id}-goo`} x="-20%" y="-20%" width="140%" height="140%">
          <feGaussianBlur in="SourceGraphic" stdDeviation="2.3" result="blur" />
          <feColorMatrix in="blur" values="1 0 0 0 0  0 1 0 0 0  0 0 1 0 0  0 0 0 18 -8" />
        </filter>
      </defs>
      <ellipse className={`${P}-lamp-glow`} cx="30" cy="54" rx="30" ry="48" fill={`url(#${id}-glow)`} />
      <path d="M19 12 L41 12 L49 84 L11 84 Z" fill={`url(#${id}-liquid)`} />
      <g clipPath={`url(#${id}-glass)`}>
        <g filter={`url(#${id}-goo)`} fill={`url(#${id}-wax)`}>
          <ellipse cx="30" cy="87" rx="24" ry="11" />
          <ellipse cx="30" cy="13" rx="8" ry="3.6" opacity="0.9" />
          {BLOBS.map((blob, i) => (
            <circle key={i} className={`${P}-blob`} cx={blob.x} cy={blob.y} r={blob.r} style={{ "--rise": blob.rise, "--sway": blob.sway, "--dur": blob.dur, "--delay": blob.delay } as CSSProperties} />
          ))}
        </g>
        <path d="M20.5 15 L24 15 L17.5 80 L14 80 Z" fill="#fff" opacity="0.16" />
      </g>
      <path d="M21 5 Q30 0 39 5 L41 12 L19 12 Z" fill={`url(#${id}-metal)`} />
      <path d="M9 84 L51 84 L57 99 Q58 103 54 103 L6 103 Q2 103 3 99 Z" fill={`url(#${id}-metal)`} />
    </svg>
  );
}

const LAMP_TILE_BG = "linear-gradient(180deg, #1f1a2e, #120f1c)";

function LampTile({ config, size }: DockWidgetProps<LampConfig>) {
  const { speed, on, palette } = lampState(config);
  return (
    <TileBox className={`${P}-tile`} style={{ "--tile-bg": LAMP_TILE_BG } as CSSProperties}>
      <Lamp palette={palette} live={false} on={on} speed={speed} />
      {size !== "s" && (
        <span className="nova-w-stack">
          <b className="nova-w-mid">Lavalampe</b>
          <span className="nova-w-small">{on ? (size === "l" ? `${palette.label}, ${SPEED_WORDS[speed]}` : palette.label) : "aus"}</span>
        </span>
      )}
    </TileBox>
  );
}

function LampCard({ config, setConfig }: DockWidgetProps<LampConfig>) {
  const { color, speed, on, palette } = lampState(config);
  return (
    <div className={`nova-w-card ${P}-card`}>
      <CardHead icon={Droplets} title="Lavalampe">
        <span className={`${P}-status`}>{on ? "an" : "aus"}</span>
      </CardHead>
      <div className={`${P}-lamp-row`}>
        <div className={`${P}-lamp-scene`} data-on={on}>
          <Lamp palette={palette} live on={on} speed={speed} />
        </div>
        <div className={`${P}-lamp-side`}>
          <Btn tone={on ? "plain" : "primary"} wide onClick={() => setConfig({ on: !on })}>
            <Power size={14} /> {on ? "Ausschalten" : "Einschalten"}
          </Btn>
          <div className={`${P}-group`}>
            <span className={`${P}-label`}>Farbe</span>
            <Chips label="Farbe der Lampe" value={color} options={LAMP_COLORS} onChange={(value) => setConfig({ color: value })} />
          </div>
          <div className={`${P}-group`}>
            <span className={`${P}-label`}>Tempo</span>
            <Chips label="Tempo des Wachses" value={speed} options={LAMP_SPEEDS} onChange={(value) => setConfig({ speed: value })} />
          </div>
        </div>
      </div>
      <p className="nova-w-foot">Das Wachs steigt nur, solange dieses Fenster offen ist – in der Leiste bleibt die Lampe still.</p>
    </div>
  );
}

export const lavalampWidget = defineWidget<LampConfig>({
  kind: "lavalamp",
  name: "Lavalampe",
  description: "Eine Lavalampe fürs Dock: Wachs steigt und sinkt im geöffneten Fenster, in vier Farben und drei Tempi.",
  category: "well",
  icon: Droplets,
  sizes: ["s", "m", "l"],
  defaultSize: "s",
  defaults: { color: "amber", speed: "normal", on: true },
  keywords: "lava lampe wachs retro entspannen ruhe ambiente licht stimmung hypnotisch blubbern glow",
  cardWidth: 340,
  Tile: LampTile,
  Card: LampCard,
});
