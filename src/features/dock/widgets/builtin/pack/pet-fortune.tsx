import { Check, Cookie, Copy, Drumstick, Heart, PawPrint, Settings2, Sparkles } from "lucide-react";
import { type CSSProperties, useCallback, useEffect, useState } from "react";
import { Btn, CardHead, Chips, TileBox } from "../../kit";
import { alertWidget, clearWidgetAlert, copyText, todayKey, useNow, useWidgetData, useWidgetDataRead } from "../../runtime";
import { defineWidget, type DockWidgetProps } from "../../types";
import "./pet-fortune.css";

const clamp = (value: number, low = 0, high = 100) => Math.min(high, Math.max(low, value));
const num = (value: unknown, fallback: number) => (typeof value === "number" && Number.isFinite(value) ? value : fallback);
const DAY = 86_400_000;

// ===========================================================================
// Haustier: a little creature that gets hungry over time and loves to be petted
// ===========================================================================

type Species = "blob" | "cat" | "bunny";
type Face = "happy" | "ok" | "hungry" | "sad" | "sleep" | "love";
type Mood = "hungry" | "sad" | "sleep" | "peckish" | "happy" | "ok";

const SPECIES: readonly { value: Species; label: string }[] = [
  { value: "blob", label: "Blob" },
  { value: "cat", label: "Katze" },
  { value: "bunny", label: "Hase" },
];
const FOOD: Record<Species, string> = { blob: "🍓", cat: "🐟", bunny: "🥕" };
const COLORS = [
  { id: "peach", label: "Pfirsich", c: "#ffb38a" },
  { id: "mint", label: "Mint", c: "#7fe0b8" },
  { id: "lilac", label: "Lila", c: "#b9a2ff" },
  { id: "sun", label: "Sonne", c: "#ffd76a" },
  { id: "sky", label: "Himmel", c: "#7cc4ff" },
] as const;

interface PetConfig {
  species: Species;
  color: string;
  name: string;
}

/** What the pet lives on. The hunger is not stored per minute: `full` and `joy` are what they were at `ts`. */
interface PetData {
  full: number;
  joy: number;
  /** When `full` and `joy` were last set (0: not hatched yet). */
  ts: number;
  born: number;
  feeds: number;
  pets: number;
}
const PET_START: PetData = { full: 70, joy: 70, ts: 0, born: 0, feeds: 0, pets: 0 };

/** Points lost per hour: full from 100 to "hungry" in about 21 hours, joy slower. */
const FULL_RATE = 4;
const JOY_RATE = 2.5;
const HUNGRY_BELOW = 15;
const PECKISH_BELOW = 40;
const FEED_UNTIL = 85;

function tidyPet(data: Partial<PetData> | null | undefined): PetData {
  const d = data ?? {};
  return {
    full: clamp(num(d.full, PET_START.full)),
    joy: clamp(num(d.joy, PET_START.joy)),
    ts: Math.max(0, num(d.ts, 0)),
    born: Math.max(0, num(d.born, 0)),
    feeds: Math.max(0, Math.floor(num(d.feeds, 0))),
    pets: Math.max(0, Math.floor(num(d.pets, 0))),
  };
}

interface PetNow {
  full: number;
  joy: number;
  mood: Mood;
  /** Its day since hatching. */
  age: number;
  /** Hours until it is hungry (null: it is already). */
  hoursToHungry: number | null;
}

function petNow(data: PetData, at: number): PetNow {
  const hours = data.ts > 0 ? Math.max(0, (at - data.ts) / 3_600_000) : 0;
  const full = clamp(data.full - hours * FULL_RATE);
  const joy = clamp(data.joy - hours * JOY_RATE);
  const hour = new Date(at).getHours();
  const night = hour >= 23 || hour < 7;
  let mood: Mood;
  if (full < HUNGRY_BELOW) mood = "hungry";
  else if (joy < 25) mood = "sad";
  else if (night) mood = "sleep";
  else if (full < PECKISH_BELOW) mood = "peckish";
  else if (joy >= 70 && full >= 50) mood = "happy";
  else mood = "ok";
  return {
    full,
    joy,
    mood,
    age: data.born > 0 ? Math.max(1, Math.floor((at - data.born) / DAY) + 1) : 1,
    hoursToHungry: full >= HUNGRY_BELOW ? (full - HUNGRY_BELOW) / FULL_RATE : null,
  };
}

/** The values as they are at `at`, so a change starts from what the pet really feels now. */
function settle(data: PetData, at: number): PetData {
  const now = petNow(data, at);
  return { ...data, full: now.full, joy: now.joy, ts: at, born: data.born > 0 ? data.born : at };
}
const feedPet = (data: PetData, at: number): PetData => {
  const s = settle(data, at);
  return { ...s, full: clamp(s.full + 35), joy: clamp(s.joy + 4), feeds: s.feeds + 1 };
};
const patPet = (data: PetData, at: number): PetData => {
  const s = settle(data, at);
  return { ...s, joy: clamp(s.joy + 14), pets: s.pets + 1 };
};

const FACE: Record<Mood, Face> = { hungry: "hungry", sad: "sad", sleep: "sleep", peckish: "ok", happy: "happy", ok: "ok" };
const MOODS: Record<Mood, { short: string; line: (name: string) => string }> = {
  hungry: { short: "Hunger!", line: (n) => `${n} hat großen Hunger.` },
  sad: { short: "einsam", line: (n) => `${n} wünscht sich Streicheleinheiten.` },
  sleep: { short: "schläft", line: (n) => `${n} schläft. Psst …` },
  peckish: { short: "knurrt", line: (n) => `Bei ${n} knurrt der Magen.` },
  happy: { short: "glücklich", line: (n) => `${n} ist rundum glücklich.` },
  ok: { short: "zufrieden", line: (n) => `${n} geht's gut.` },
};

const hungerColor = (full: number) => (full < HUNGRY_BELOW ? "#f87171" : full < PECKISH_BELOW ? "#fbbf24" : "var(--dock-accent)");
const JOY_COLOR = "#ff8fb1";

const speciesOf = (config: PetConfig): Species => (config.species === "cat" || config.species === "bunny" ? config.species : "blob");
const colorOf = (config: PetConfig): string => (COLORS.find((c) => c.id === config.color) ?? COLORS[0]).c;
const nameOf = (config: PetConfig): string => (typeof config.name === "string" && config.name.trim() ? config.name.trim().slice(0, 14) : "Mochi");

function untilText(hours: number): string {
  if (hours < 1) return "in unter einer Stunde";
  if (hours < 24) return `in ca. ${Math.round(hours)} Std.`;
  return "erst in über einem Tag";
}

/** The creature: three kinds, one colour, a face for how it feels. */
function PetArt({ species, face, color }: { species: Species; face: Face; color: string }) {
  const happy = face === "happy" || face === "love";
  return (
    <svg className="pk-pet-fortune-art" viewBox="0 0 100 100" data-face={face} style={{ "--pk-pet-fortune-c": color } as CSSProperties} aria-hidden>
      {species === "cat" && (
        <>
          <path className="pk-pet-fortune-tail" d="M80 84 Q99 82 94 60" />
          <path className="pk-pet-fortune-fur" d="M21 46 L24 15 L46 34 Z" />
          <path className="pk-pet-fortune-fur" d="M79 46 L76 15 L54 34 Z" />
          <path className="pk-pet-fortune-inner" d="M27 38 L28 24 L39 33 Z" />
          <path className="pk-pet-fortune-inner" d="M73 38 L72 24 L61 33 Z" />
        </>
      )}
      {species === "bunny" && (
        <>
          <circle className="pk-pet-fortune-belly" cx="85" cy="82" r="7" />
          <ellipse className="pk-pet-fortune-fur" cx="35" cy="22" rx="8.5" ry="21" transform="rotate(-8 35 22)" />
          <ellipse className="pk-pet-fortune-fur" cx="65" cy="22" rx="8.5" ry="21" transform="rotate(8 65 22)" />
          <ellipse className="pk-pet-fortune-inner" cx="35" cy="24" rx="4" ry="14" transform="rotate(-8 35 24)" />
          <ellipse className="pk-pet-fortune-inner" cx="65" cy="24" rx="4" ry="14" transform="rotate(8 65 24)" />
        </>
      )}
      {species === "blob" && (
        <>
          <path className="pk-pet-fortune-ink" d="M50 36 Q47 22 58 16" />
          <circle className="pk-pet-fortune-sprout" cx="58" cy="15" r="4.6" />
        </>
      )}
      <ellipse className="pk-pet-fortune-fur" cx="35" cy="90" rx="9" ry="5.5" />
      <ellipse className="pk-pet-fortune-fur" cx="65" cy="90" rx="9" ry="5.5" />
      <ellipse className="pk-pet-fortune-fur" cx="50" cy="62" rx="33" ry="29" />
      <ellipse className="pk-pet-fortune-belly" cx="50" cy="73" rx="19" ry="14" />
      <ellipse className="pk-pet-fortune-cheek" cx="28" cy="66" rx="5.5" ry="3.6" />
      <ellipse className="pk-pet-fortune-cheek" cx="72" cy="66" rx="5.5" ry="3.6" />
      {species === "cat" && (
        <>
          <path className="pk-pet-fortune-ink pk-pet-fortune-thin" d="M23 63 L11 60 M23 68 L11 70" />
          <path className="pk-pet-fortune-ink pk-pet-fortune-thin" d="M77 63 L89 60 M77 68 L89 70" />
        </>
      )}
      {/* Eyes */}
      {happy && <path className="pk-pet-fortune-ink" d="M32 58 Q38 51 44 58 M56 58 Q62 51 68 58" />}
      {face === "sleep" && <path className="pk-pet-fortune-ink" d="M32 56 Q38 61 44 56 M56 56 Q62 61 68 56" />}
      {(face === "ok" || face === "hungry" || face === "sad") && (
        <>
          <circle className="pk-pet-fortune-dot" cx="38" cy="57" r={face === "hungry" ? 3.9 : 3.4} />
          <circle className="pk-pet-fortune-dot" cx="62" cy="57" r={face === "hungry" ? 3.9 : 3.4} />
          <circle className="pk-pet-fortune-shine" cx="39.2" cy="55.8" r="1.1" />
          <circle className="pk-pet-fortune-shine" cx="63.2" cy="55.8" r="1.1" />
        </>
      )}
      {face === "sad" && (
        <>
          <path className="pk-pet-fortune-ink" d="M31 49 L44 53 M69 49 L56 53" />
          <path className="pk-pet-fortune-tear" d="M64 62 q-3.4 5 0 7.4 q3.4 -2.4 0 -7.4 z" />
        </>
      )}
      {/* Mouth */}
      {happy && <path className="pk-pet-fortune-ink" d="M42 66 Q50 75 58 66" />}
      {face === "ok" && <path className="pk-pet-fortune-ink" d="M45 67 Q50 71 55 67" />}
      {face === "sad" && <path className="pk-pet-fortune-ink" d="M43 72 Q50 66 57 72" />}
      {face === "sleep" && <path className="pk-pet-fortune-ink" d="M46 67 Q50 69 54 67" />}
      {face === "hungry" && (
        <>
          <ellipse className="pk-pet-fortune-mouth" cx="50" cy="69" rx="4.6" ry="5.6" />
          <ellipse className="pk-pet-fortune-tongue" cx="50" cy="72" rx="2.8" ry="2" />
        </>
      )}
      {face === "sleep" && (
        <>
          <text className="pk-pet-fortune-zzz" x="74" y="34">
            z
          </text>
          <text className="pk-pet-fortune-zzz" x="83" y="23" fontSize="8">
            z
          </text>
        </>
      )}
    </svg>
  );
}

/** The pet's life: kept for a real widget, only local for a picture. */
function usePet({ widget, preview }: DockWidgetProps<PetConfig>) {
  const [kept, setKept] = useWidgetData<PetData>(widget.id, PET_START, !preview);
  const [local, setLocal] = useState<PetData>(() => ({ full: 62, joy: 82, ts: Date.now(), born: Date.now() - 3 * DAY, feeds: 9, pets: 21 }));
  const set = useCallback(
    (update: (was: PetData) => PetData) => {
      if (preview) setLocal((was) => update(tidyPet(was)));
      else setKept((was) => update(tidyPet(was)));
    },
    [preview, setKept],
  );
  return { data: tidyPet(preview ? local : kept), set };
}

function PetTile(props: DockWidgetProps<PetConfig>) {
  const { config, size, preview, widget } = props;
  const { data, set } = usePet(props);
  const read = useWidgetDataRead(widget.id);
  const now = useNow(60_000, !preview);
  const st = petNow(data, now);
  const name = nameOf(config);
  // A new pet hatches when it is first seen: from then on its hunger runs.
  useEffect(() => {
    if (preview || !read || data.ts > 0) return;
    const at = Date.now();
    set((was) => (was.ts > 0 ? was : { ...was, ts: at, born: at }));
  }, [preview, read, data.ts, set]);
  const hungry = st.mood === "hungry";
  useEffect(() => {
    if (preview) return;
    if (hungry) alertWidget(widget.id, { badge: "🍖" });
    else clearWidgetAlert(widget.id);
  }, [hungry, preview, widget.id]);
  const art = (
    <span className="pk-pet-fortune-pet" data-big={size === "s" ? undefined : true}>
      <PetArt species={speciesOf(config)} face={FACE[st.mood]} color={colorOf(config)} />
    </span>
  );
  if (size === "s") {
    return (
      <TileBox className="pk-pet-fortune-tile">
        {art}
        <span className="pk-pet-fortune-mini">
          <i style={{ width: `${st.full}%`, background: hungerColor(st.full) }} />
        </span>
      </TileBox>
    );
  }
  return (
    <TileBox className="pk-pet-fortune-tile">
      {art}
      <span className="nova-w-stack">
        <b className="nova-w-mid">{name}</b>
        <span className="nova-w-small">{MOODS[st.mood].short}</span>
        {size === "l" ? (
          <span className="pk-pet-fortune-bars">
            <span className="pk-pet-fortune-thinbar" title="Sättigung">
              <i style={{ width: `${st.full}%`, background: hungerColor(st.full) }} />
            </span>
            <span className="pk-pet-fortune-thinbar" title="Laune">
              <i style={{ width: `${st.joy}%`, background: JOY_COLOR }} />
            </span>
          </span>
        ) : (
          <span className="pk-pet-fortune-thinbar" title="Sättigung">
            <i style={{ width: `${st.full}%`, background: hungerColor(st.full) }} />
          </span>
        )}
      </span>
    </TileBox>
  );
}

function PetCard(props: DockWidgetProps<PetConfig>) {
  const { config, setConfig, preview, keyboard } = props;
  const { data, set } = usePet(props);
  const now = useNow(15_000);
  const st = petNow(data, now);
  const species = speciesOf(config);
  const color = colorOf(config);
  const name = nameOf(config);
  const [tune, setTune] = useState(false);
  const [react, setReact] = useState<{ kind: "feed" | "pet"; n: number } | null>(null);
  useEffect(() => {
    if (!react) return;
    const timer = setTimeout(() => setReact(null), 1500);
    return () => clearTimeout(timer);
  }, [react]);
  useEffect(() => () => keyboard(false), [keyboard]);
  const feed = () => {
    if (st.full >= FEED_UNTIL) return;
    set((was) => feedPet(was, Date.now()));
    setReact((was) => ({ kind: "feed", n: (was?.n ?? 0) + 1 }));
  };
  const pat = () => {
    set((was) => patPet(was, Date.now()));
    setReact((was) => ({ kind: "pet", n: (was?.n ?? 0) + 1 }));
  };
  const full = st.full >= FEED_UNTIL;
  return (
    <div className="nova-w-card" style={{ "--pk-pet-fortune-c": color } as CSSProperties}>
      <CardHead icon={PawPrint} title="Haustier">
        <button type="button" className="nova-w-icon-btn" aria-label="Anpassen" aria-pressed={tune} onClick={() => setTune((v) => !v)}>
          <Settings2 size={13} />
        </button>
      </CardHead>
      <div className="pk-pet-fortune-stage" data-mood={st.mood}>
        <span className="pk-pet-fortune-glow" aria-hidden />
        <button type="button" className="pk-pet-fortune-pat" aria-label={`${name} streicheln`} onClick={pat}>
          <span key={react ? `${react.kind}${react.n}` : "idle"} className="pk-pet-fortune-bob" data-react={react?.kind}>
            <PetArt species={species} face={react ? "love" : FACE[st.mood]} color={color} />
          </span>
        </button>
        {react?.kind === "pet" && (
          <span key={`h${react.n}`} aria-hidden>
            {[0, 1, 2, 3, 4].map((i) => (
              <span key={i} className="pk-pet-fortune-heart" style={{ "--x": `${(i - 2) * 16}px`, "--d": `${i * 70}ms` } as CSSProperties}>
                <Heart size={14} fill="currentColor" strokeWidth={0} />
              </span>
            ))}
          </span>
        )}
        {react?.kind === "feed" && (
          <span key={`f${react.n}`} className="pk-pet-fortune-food" aria-hidden>
            {FOOD[species]}
          </span>
        )}
      </div>
      <div className="pk-pet-fortune-name">
        <b>{name}</b>
        <span>{MOODS[st.mood].line(name)}</span>
      </div>
      <div className="pk-pet-fortune-meters">
        <div className="pk-pet-fortune-meter">
          <span>Sättigung</span>
          <span className="nova-w-bar">
            <i style={{ width: `${st.full}%`, background: hungerColor(st.full) }} />
          </span>
          <span>{Math.round(st.full)}%</span>
        </div>
        <div className="pk-pet-fortune-meter">
          <span>Laune</span>
          <span className="nova-w-bar">
            <i style={{ width: `${st.joy}%`, background: JOY_COLOR }} />
          </span>
          <span>{Math.round(st.joy)}%</span>
        </div>
      </div>
      <div className="pk-pet-fortune-actions">
        <Btn tone="primary" disabled={full} onClick={feed}>
          <Drumstick size={15} /> {full ? "Satt" : "Füttern"}
        </Btn>
        <Btn onClick={pat}>
          <Heart size={15} /> Streicheln
        </Btn>
      </div>
      <p className="nova-w-foot">{st.hoursToHungry === null ? "Gib ihm bald etwas zu essen." : `Hunger ${untilText(st.hoursToHungry)}. Er wird nie krank, nur traurig.`}</p>
      <div className="pk-pet-fortune-facts">
        <span>
          <b>{st.age}</b>Tag
        </span>
        <span>
          <b>{data.feeds}</b>gefüttert
        </span>
        <span>
          <b>{data.pets}</b>gestreichelt
        </span>
      </div>
      {tune && (
        <div className="pk-pet-fortune-tune">
          <label className="nova-w-field">
            <span>Name</span>
            <input
              value={typeof config.name === "string" ? config.name : ""}
              maxLength={14}
              placeholder="Mochi"
              aria-label="Name"
              onChange={(event) => setConfig({ name: event.target.value.slice(0, 14) })}
              onFocus={() => {
                if (!preview) keyboard(true);
              }}
              onBlur={() => keyboard(false)}
              onKeyDown={(event) => {
                if (event.key === "Enter") event.currentTarget.blur();
              }}
            />
          </label>
          <Chips label="Art" value={species} options={SPECIES} onChange={(value) => setConfig({ species: value })} />
          <div className="pk-pet-fortune-swatches" role="radiogroup" aria-label="Farbe">
            {COLORS.map((c) => (
              <button key={c.id} type="button" role="radio" aria-checked={c.c === color} aria-label={c.label} title={c.label} className="pk-pet-fortune-swatch" style={{ "--sw": c.c } as CSSProperties} onClick={() => setConfig({ color: c.id })} />
            ))}
          </div>
        </div>
      )}
    </div>
  );
}

export const petWidget = defineWidget<PetConfig>({
  kind: "pet",
  name: "Haustier",
  description: "Ein kleines Wesen, das du füttern und streicheln kannst. Es wird mit der Zeit hungrig.",
  category: "fun",
  icon: PawPrint,
  sizes: ["s", "m", "l"],
  defaultSize: "s",
  defaults: { species: "blob", color: "peach", name: "Mochi" },
  keywords: "tier katze hase blob tamagotchi füttern streicheln hunger kuscheln maskottchen begleiter",
  cardWidth: 300,
  Tile: PetTile,
  Card: PetCard,
});

// ===========================================================================
// Glückskeks: one saying a day
// ===========================================================================

const SAYINGS: readonly string[] = [
  "Heute ist ein guter Tag, um etwas Kleines zu Ende zu bringen.",
  "Der Keks irrt sich selten, dein Bauchgefühl noch seltener.",
  "Eine Pause ist kein Umweg, sondern Teil des Weges.",
  "Wer heute anfängt, ist morgen schon weiter als gestern.",
  "Ein Lächeln kostet nichts und wird trotzdem gern genommen.",
  "Bald kommt eine Nachricht, über die du dich freust.",
  "Dein nächster Einfall ist besser, als du denkst.",
  "Mach die Dinge einfach. Kompliziert werden sie von selbst.",
  "Trink ein Glas Wasser. Das ist kein Spruch, das ist ein Rat.",
  "Nicht alles muss heute fertig werden, aber etwas muss heute anfangen.",
  "Was dich heute ärgert, ist übermorgen eine Anekdote.",
  "Ein aufgeräumter Schreibtisch ist ein aufgeräumter Kopf, zumindest für fünf Minuten.",
  "Wer fragt, bekommt Antworten. Wer nicht fragt, bekommt Vermutungen.",
  "Dein Glück wartet nicht an der nächsten Ecke, es kommt dir entgegen.",
  "Heute riecht es nach einer guten Idee.",
  "Das Beste an einem Plan ist, dass man ihn ändern darf.",
  "Mut ist, trotzdem auf Speichern zu klicken.",
  "Speichere oft. Lächle öfter.",
  "Ein kleiner Schritt am Tag ist ein langer Weg im Jahr.",
  "Neue Fehler sind ein Zeichen von Fortschritt.",
  "Du bist näher am Ziel, als es sich anfühlt.",
  "Wer gut zuhört, hört auch das, was nicht gesagt wird.",
  "Ein freundliches Wort öffnet mehr Türen als ein Schlüssel.",
  "Dein Mut von gestern ist die Gewohnheit von morgen.",
  "Heute darfst du etwas zum ersten Mal tun.",
  "Das Glück mag Leute, die vorbereitet sind. Und Kekse.",
  "Atme tief durch. Der Rest geht dann fast von allein.",
  "Gute Dinge brauchen Zeit, schlechte Gewohnheiten nur einen Abend.",
  "Eine Antwort, auf die du wartest, kommt, wenn du aufhörst zu warten.",
  "Auch ein langsamer Download kommt irgendwann bei 100 % an.",
  "Heute: lieber ein gutes Gespräch als hundert Benachrichtigungen.",
  "Wer sein Ziel kennt, findet den Weg und notfalls die Abkürzung.",
  "Was du heute lernst, wiegt morgen nichts und hilft dir trotzdem.",
  "Ein ruhiger Abend wartet auf dich. Du hast ihn dir verdient.",
  "Die beste Lösung ist oft die, die du schon halb gebaut hast.",
  "Du musst nicht perfekt sein, nur weitermachen.",
  "Jemand denkt heute gern an dich.",
  "Neugier ist der bessere Kompass als Angst.",
  "Einmal mehr nachfragen spart dreimal Ärger.",
  "Vergiss nicht, dass du gerade etwas ziemlich Gutes tust.",
  "Ein neuer Tag, ein leeres Blatt, und diesmal mit Radiergummi.",
  "Heute ist ein guter Tag für einen Spaziergang ohne Ziel.",
  "Was leicht aussieht, hat jemand lange geübt.",
  "Dein Humor ist deine beste Fehlerbehandlung.",
  "Gemeinsam lachen verbindet schneller als jedes WLAN.",
  "Ein bisschen Chaos ist der Anfang von etwas Neuem.",
  "Wenn es klemmt: Pause, Wasser, nochmal von vorn.",
  "Dein Einsatz wird bemerkt, auch wenn niemand es sagt.",
  "Der richtige Moment kommt nicht, er wird gemacht.",
  "Bald triffst du eine Entscheidung, die dir viel Ruhe schenkt.",
  "Vertrau dem Prozess, aber prüfe die Ergebnisse.",
  "Heute reicht es, gut genug zu sein.",
  "Ein Freund ist jemand, der deine Playlist erträgt.",
  "Du wirst heute etwas finden, das du schon lange gesucht hast.",
  "Kleine Gewohnheiten schlagen große Vorsätze.",
  "Bevor du aufgibst: ein Schluck Tee, ein Blick aus dem Fenster.",
  "Etwas Unerwartetes wird sich als nützlich erweisen.",
  "Du hast schon Schwierigeres geschafft als diesen Tag.",
  "Wer Wissen teilt, behält es trotzdem.",
  "Nach dem Regen kommt nicht immer Sonne, aber meistens ein Spaziergang.",
  "Heute zählt, was du anfängst, nicht, was du schaffst.",
  "Glück ist, wenn der Akku noch reicht und das Lied gerade gut ist.",
  "Ein Fehler, den du bemerkst, ist schon halb behoben.",
  "Schlaf ist die günstigste Verbesserung, die es gibt.",
];

const gcd = (a: number, b: number): number => (b === 0 ? a : gcd(b, a % b));
/** Steps through the sayings so that neighbouring days never get neighbouring (or the same) ones. */
const STRIDE = (() => {
  let stride = 7;
  while (gcd(stride, SAYINGS.length) !== 1) stride++;
  return stride;
})();

function dayNumber(key: string): number {
  const [y, m, d] = key.split("-").map(Number);
  return Math.floor(Date.UTC(y ?? 1970, (m ?? 1) - 1, d ?? 1) / DAY);
}
const sayingIndex = (key: string): number => ((dayNumber(key) * STRIDE) % SAYINGS.length + SAYINGS.length) % SAYINGS.length;

/** Five lucky numbers for a day: the same all day, a different set the next. */
function luckyNumbers(key: string): number[] {
  let seed = (dayNumber(key) * 2654435761) >>> 0;
  const next = () => {
    seed = (seed + 0x6d2b79f5) >>> 0;
    let t = seed;
    t = Math.imul(t ^ (t >>> 15), t | 1);
    t ^= t + Math.imul(t ^ (t >>> 7), t | 61);
    return ((t ^ (t >>> 14)) >>> 0) / 4294967296;
  };
  const picked = new Set<number>();
  while (picked.size < 5) picked.add(1 + Math.floor(next() * 49));
  return [...picked].sort((a, b) => a - b);
}

function dayLabel(key: string): string {
  const [y, m, d] = key.split("-").map(Number);
  return new Date(y ?? 1970, (m ?? 1) - 1, d ?? 1).toLocaleDateString("de-DE", { weekday: "short", day: "2-digit", month: "2-digit" });
}

interface FortuneConfig {
  numbers: "on" | "off";
}
interface FortuneData {
  /** The day the cookie was opened last. */
  day: string;
  /** Every opened day with the saying it got (the last sixty). */
  seen: { day: string; i: number }[];
}
const FORTUNE_START: FortuneData = { day: "", seen: [] };

function tidyFortune(data: Partial<FortuneData> | null | undefined): FortuneData {
  const d: Partial<FortuneData> = data ?? {};
  const seen = Array.isArray(d.seen) ? d.seen.filter((s) => s && typeof s.day === "string" && typeof s.i === "number" && s.i >= 0 && s.i < SAYINGS.length) : [];
  return { day: typeof d.day === "string" ? d.day : "", seen };
}

/** The cookie: whole, or broken in two with its slip showing. */
function CookieArt({ open, className }: { open: boolean; className: string }) {
  return (
    <span className={className}>
      <svg className="pk-pet-fortune-cookie" viewBox="0 0 100 80" data-open={open || undefined} aria-hidden>
        <g className="pk-pet-fortune-half-l">
          <path className="pk-pet-fortune-dough" d="M8 62 C8 36 30 24 50 24 L50 54 C38 70 22 74 8 62 Z" />
          <path className="pk-pet-fortune-crumb" d="M15 54 C18 42 28 34 42 32" />
        </g>
        <g className="pk-pet-fortune-half-r">
          <path className="pk-pet-fortune-dough" d="M92 62 C92 36 70 24 50 24 L50 54 C62 70 78 74 92 62 Z" />
          <path className="pk-pet-fortune-crumb" d="M85 54 C82 42 72 34 58 32" />
        </g>
        <path className="pk-pet-fortune-crease" d="M50 26 L50 54" />
        <g className="pk-pet-fortune-slip">
          <rect x="24" y="39" width="52" height="11" rx="1.5" />
          <path d="M31 43 H69 M31 47 H58" />
        </g>
      </svg>
    </span>
  );
}

function useFortune({ widget, preview }: DockWidgetProps<FortuneConfig>) {
  const now = useNow(60_000, !preview);
  const day = todayKey(new Date(now));
  const [kept, setKept] = useWidgetData<FortuneData>(widget.id, FORTUNE_START, !preview);
  const [local, setLocal] = useState<FortuneData>(() => {
    const back = (n: number) => todayKey(new Date(Date.now() - n * DAY));
    const entries = [back(2), back(1), todayKey()].map((key) => ({ day: key, i: sayingIndex(key) }));
    return { day: todayKey(), seen: entries };
  });
  const data = tidyFortune(preview ? local : kept);
  const open = useCallback(() => {
    const update = (was: FortuneData): FortuneData => {
      const t = tidyFortune(was);
      if (t.day === day) return t;
      return { day, seen: [...t.seen.filter((s) => s.day !== day), { day, i: sayingIndex(day) }].slice(-60) };
    };
    if (preview) setLocal(update);
    else setKept(update);
  }, [preview, setKept, day]);
  const index = sayingIndex(day);
  return { data, day, opened: data.day === day, index, saying: SAYINGS[index] ?? "", open };
}

function FortuneTile(props: DockWidgetProps<FortuneConfig>) {
  const { size, preview, widget } = props;
  const { opened, saying } = useFortune(props);
  const read = useWidgetDataRead(widget.id);
  // A cookie not yet opened today shows a dot on its tile.
  useEffect(() => {
    if (preview || !read) return;
    if (opened) clearWidgetAlert(widget.id);
    else alertWidget(widget.id, { badge: true });
  }, [preview, read, opened, widget.id]);
  return (
    <TileBox className="pk-pet-fortune-tile">
      <CookieArt open={opened} className="pk-pet-fortune-cookie-tile" />
      {size !== "s" && (
        <span className="nova-w-stack">
          <b className="nova-w-mid">Glückskeks</b>
          {size === "l" ? <span className="pk-pet-fortune-quote">{opened ? saying : "Dein Spruch wartet. Tippe zum Aufbrechen."}</span> : <span className="nova-w-small">{opened ? "geöffnet ✓" : "Spruch wartet ✨"}</span>}
        </span>
      )}
    </TileBox>
  );
}

function FortuneCard(props: DockWidgetProps<FortuneConfig>) {
  const { config, setConfig, preview, keyboard } = props;
  const { data, day, opened, saying, open } = useFortune(props);
  const [fresh, setFresh] = useState(false);
  const [shelf, setShelf] = useState(false);
  const [copied, setCopied] = useState(false);
  const showNumbers = config.numbers !== "off";
  const crack = () => {
    if (opened) return;
    setFresh(true);
    open();
  };
  const copy = () => {
    if (preview) return;
    void copyText(`„${saying}“`, keyboard).then((ok) => {
      if (!ok) return;
      setCopied(true);
      setTimeout(() => setCopied(false), 1200);
    });
  };
  const past = data.seen.filter((s) => s.day !== day).slice(-5).reverse();
  return (
    <div className="nova-w-card">
      <CardHead icon={Cookie} title="Glückskeks">
        {dayLabel(day)}
      </CardHead>
      <div className="pk-pet-fortune-oven">
        {opened ? (
          <CookieArt open className="pk-pet-fortune-cookie-card" />
        ) : (
          <button type="button" className="pk-pet-fortune-crack" aria-label="Glückskeks aufbrechen" onClick={crack}>
            <CookieArt open={false} className="pk-pet-fortune-cookie-card" />
          </button>
        )}
      </div>
      {opened ? (
        <div className="pk-pet-fortune-paper" data-fresh={fresh || undefined}>
          <p>{saying}</p>
          {showNumbers && (
            <div className="pk-pet-fortune-lucky">
              Glückszahlen
              {luckyNumbers(day).map((n) => (
                <b key={n}>{n}</b>
              ))}
            </div>
          )}
        </div>
      ) : (
        <>
          <p className="pk-pet-fortune-wait">Dein Spruch für heute steckt noch im Keks.</p>
          <Btn tone="primary" wide onClick={crack}>
            <Sparkles size={15} /> Aufbrechen
          </Btn>
        </>
      )}
      {opened && (
        <div className="nova-w-row">
          <Btn onClick={copy}>
            {copied ? <Check size={14} /> : <Copy size={14} />} {copied ? "Kopiert" : "Kopieren"}
          </Btn>
          <Btn tone="ghost" onClick={() => setShelf((v) => !v)}>
            Sammlung
          </Btn>
          <span className="pk-pet-fortune-count">{data.seen.length} gesammelt</span>
        </div>
      )}
      {shelf && (
        <div className="pk-pet-fortune-shelf">
          <Chips label="Glückszahlen" value={showNumbers ? "on" : "off"} options={[{ value: "on", label: "Zahlen an" }, { value: "off", label: "Zahlen aus" }]} onChange={(value) => setConfig({ numbers: value })} />
          {past.length === 0 ? (
            <p className="nova-w-foot">Hier landen die Sprüche der letzten Tage.</p>
          ) : (
            past.map((s) => (
              <div key={s.day} className="pk-pet-fortune-old">
                <span>{dayLabel(s.day)}</span>
                <span>{SAYINGS[s.i]}</span>
              </div>
            ))
          )}
        </div>
      )}
      <p className="nova-w-foot">Morgen wartet ein neuer Keks auf dich.</p>
    </div>
  );
}

export const fortuneWidget = defineWidget<FortuneConfig>({
  kind: "fortune",
  name: "Glückskeks",
  description: "Jeden Tag ein neuer Spruch zum Aufbrechen, mit Glückszahlen und Sammlung.",
  category: "fun",
  icon: Cookie,
  sizes: ["s", "m", "l"],
  defaultSize: "s",
  defaults: { numbers: "on" },
  keywords: "spruch tag zitat weisheit orakel glück zahlen lotto cookie keks überraschung",
  cardWidth: 300,
  Tile: FortuneTile,
  Card: FortuneCard,
});
