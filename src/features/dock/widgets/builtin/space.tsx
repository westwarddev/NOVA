import { Orbit, RotateCcw } from "lucide-react";
import { type CSSProperties, useState } from "react";
import { Btn, CardHead, TileBox } from "../kit";
import { useNow } from "../runtime";
import { defineWidget, type DockWidgetProps } from "../types";
import "./space.css";

// ---------------------------------------------------------------------------
// Sonnensystem: the planets where they are today (mean longitudes, circular orbits)
// ---------------------------------------------------------------------------

export const PLANETS = [
  { name: "Merkur", au: 0.387, l0: 252.25, n: 4.09233, color: "#b9b9c0", size: 2.2 },
  { name: "Venus", au: 0.723, l0: 181.98, n: 1.60213, color: "#e9c37b", size: 3.2 },
  { name: "Erde", au: 1, l0: 100.46, n: 0.9856, color: "#4fa3ff", size: 3.4 },
  { name: "Mars", au: 1.524, l0: 355.43, n: 0.52403, color: "#e0603a", size: 2.8 },
  { name: "Jupiter", au: 5.203, l0: 34.35, n: 0.08309, color: "#d9a066", size: 5.4 },
  { name: "Saturn", au: 9.537, l0: 50.08, n: 0.03346, color: "#e6d08a", size: 4.8 },
  { name: "Uranus", au: 19.19, l0: 314.06, n: 0.01173, color: "#8fe3e8", size: 3.8 },
  { name: "Neptun", au: 30.07, l0: 304.35, n: 0.00598, color: "#5b78ff", size: 3.7 },
] as const;

const J2000 = Date.UTC(2000, 0, 1, 12);
const DAY = 86_400_000;

/** A planet's heliocentric longitude (degrees, 0–360) at a time: its mean motion since J2000. */
export function longitudeAt(planet: (typeof PLANETS)[number], at: number): number {
  const days = (at - J2000) / DAY;
  return (((planet.l0 + planet.n * days) % 360) + 360) % 360;
}

/** How far a planet is from the Earth (AU), on circular orbits. */
export function distanceFromEarth(planet: (typeof PLANETS)[number], at: number): number {
  const earth = PLANETS[2];
  const angle = ((longitudeAt(planet, at) - longitudeAt(earth, at)) * Math.PI) / 180;
  return Math.sqrt(planet.au ** 2 + earth.au ** 2 - 2 * planet.au * earth.au * Math.cos(angle));
}

/** Where an orbit is drawn: the inner planets roomy, Neptune still on the page. */
const orbitRadius = (au: number, outer: number) => 9 + (Math.sqrt(au) / Math.sqrt(30.07)) * outer;

function Orrery({ at, outer, labels, focus }: { at: number; outer: number; labels?: boolean; focus?: string | null }) {
  const c = outer + 14;
  return (
    <svg className="nova-w-orrery" viewBox={`0 0 ${c * 2} ${c * 2}`} aria-hidden>
      <defs>
        <radialGradient id="nova-w-sun">
          <stop offset="0" stopColor="#fff7d6" />
          <stop offset="0.45" stopColor="#ffd25e" />
          <stop offset="1" stopColor="#ff9a3c" stopOpacity="0" />
        </radialGradient>
      </defs>
      {PLANETS.map((planet) => (
        <circle key={planet.name} cx={c} cy={c} r={orbitRadius(planet.au, outer)} className="nova-w-orbit" data-on={focus === planet.name || undefined} />
      ))}
      <circle cx={c} cy={c} r={outer * 0.13} fill="url(#nova-w-sun)" className="nova-w-sun-glow" />
      <circle cx={c} cy={c} r={outer * 0.045} fill="#fff3c4" />
      {PLANETS.map((planet) => {
        const r = orbitRadius(planet.au, outer);
        const angle = (longitudeAt(planet, at) * Math.PI) / 180;
        const x = c + Math.cos(angle) * r;
        const y = c - Math.sin(angle) * r;
        const size = planet.size * (outer / 120);
        return (
          <g key={planet.name} className="nova-w-planet" data-on={focus === planet.name || undefined}>
            {planet.name === "Saturn" && <ellipse cx={x} cy={y} rx={size * 1.9} ry={size * 0.6} className="nova-w-saturn-ring" />}
            <circle cx={x} cy={y} r={size} fill={planet.color} />
            {labels && (planet.name === focus || planet.name === "Erde") && (
              <text x={x} y={y - size - 3} textAnchor="middle" className="nova-w-planet-label">
                {planet.name}
              </text>
            )}
          </g>
        );
      })}
    </svg>
  );
}

const auText = (au: number) => `${au.toLocaleString("de-DE", { maximumFractionDigits: au < 10 ? 2 : 1 })} AE`;
const kmText = (au: number) => `${Math.round((au * 149.6) / 1).toLocaleString("de-DE")} Mio. km`;

function OrreryTile({ size }: DockWidgetProps) {
  const now = useNow(60 * 60_000);
  const mars = distanceFromEarth(PLANETS[3], now);
  return (
    <TileBox className="nova-w-space">
      <span className="nova-w-space-mini">
        <Orrery at={now} outer={60} />
      </span>
      {size !== "s" && (
        <span className="nova-w-stack">
          <b className="nova-w-mid">Mars</b>
          <span className="nova-w-small">{auText(mars)} von uns</span>
        </span>
      )}
    </TileBox>
  );
}

function OrreryCard(_: DockWidgetProps) {
  const now = useNow(60 * 60_000);
  const [offset, setOffset] = useState(0);
  const [focus, setFocus] = useState<string | null>("Mars");
  const at = now + offset * DAY;
  const date = new Date(at).toLocaleDateString("de-DE", { day: "numeric", month: "long", year: "numeric" });
  const picked = PLANETS.find((p) => p.name === focus) ?? null;
  return (
    <div className="nova-w-card nova-w-space-card">
      <CardHead icon={Orbit} title="Sonnensystem">
        {offset !== 0 && (
          <button type="button" className="nova-w-icon-btn" aria-label="Heute" title="Zurück zu heute" onClick={() => setOffset(0)}>
            <RotateCcw size={13} />
          </button>
        )}
      </CardHead>
      <div className="nova-w-space-stage">
        <Orrery at={at} outer={104} labels focus={focus} />
      </div>
      <label className="nova-w-space-time">
        <span>{offset === 0 ? "Heute" : date}</span>
        <input type="range" min={-730} max={730} value={offset} onChange={(event) => setOffset(Number(event.target.value))} aria-label="Zeitreise in Tagen" />
      </label>
      <div className="nova-w-space-planets" role="radiogroup" aria-label="Planet">
        {PLANETS.filter((p) => p.name !== "Erde").map((planet) => (
          <button key={planet.name} type="button" role="radio" aria-checked={focus === planet.name} onClick={() => setFocus(planet.name)} style={{ "--planet": planet.color } as CSSProperties}>
            <i />
            {planet.name}
          </button>
        ))}
      </div>
      {picked && picked.name !== "Erde" && (
        <p className="nova-w-foot">
          {picked.name} ist {offset === 0 ? "gerade" : `am ${date}`} etwa <b>{auText(distanceFromEarth(picked, at))}</b> ({kmText(distanceFromEarth(picked, at))}) von der Erde entfernt.
        </p>
      )}
      <Btn label="Ein Jahr weiter" onClick={() => setOffset((o) => Math.min(730, o + 365))}>
        Ein Jahr in die Zukunft
      </Btn>
    </div>
  );
}

export const orreryWidget = defineWidget<Record<string, unknown>>({
  kind: "orrery",
  name: "Sonnensystem",
  description: "Alle acht Planeten dort, wo sie heute stehen – mit Zeitreise und Abstand zur Erde. Berechnet, ohne Internet.",
  category: "learn",
  icon: Orbit,
  sizes: ["s", "m"],
  defaultSize: "s",
  defaults: {},
  keywords: "planeten weltraum astronomie mars jupiter sterne space",
  cardWidth: 310,
  Tile: OrreryTile,
  Card: OrreryCard,
});
