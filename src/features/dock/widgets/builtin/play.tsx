import { Dices, Type, Zap } from "lucide-react";
import { type CSSProperties, useEffect, useRef, useState } from "react";
import { Btn, CardHead, Chips, TileBox } from "../kit";
import { useWidgetData } from "../runtime";
import { defineWidget, type DockWidgetProps } from "../types";

// ---------------------------------------------------------------------------
// Würfel & Münze
// ---------------------------------------------------------------------------

type Throw = { kind: "dice"; values: number[] } | { kind: "coin"; heads: boolean };
interface DiceData {
  last: Throw | null;
  history: Throw[];
}

const PIPS: Record<number, [number, number][]> = {
  1: [[50, 50]],
  2: [
    [28, 28],
    [72, 72],
  ],
  3: [
    [26, 26],
    [50, 50],
    [74, 74],
  ],
  4: [
    [28, 28],
    [72, 28],
    [28, 72],
    [72, 72],
  ],
  5: [
    [27, 27],
    [73, 27],
    [50, 50],
    [27, 73],
    [73, 73],
  ],
  6: [
    [28, 24],
    [72, 24],
    [28, 50],
    [72, 50],
    [28, 76],
    [72, 76],
  ],
};

function Die({ value, rolling, size }: { value: number; rolling?: boolean; size: string }) {
  return (
    <svg className="nova-w-die" data-rolling={rolling || undefined} viewBox="0 0 100 100" style={{ width: size, height: size }} aria-label={`${value}`}>
      <rect x="4" y="4" width="92" height="92" rx="22" />
      {(PIPS[value] ?? PIPS[1]!).map(([x, y], i) => (
        <circle key={i} cx={x} cy={y} r="9" />
      ))}
    </svg>
  );
}

const describe = (t: Throw) => (t.kind === "coin" ? (t.heads ? "Kopf" : "Zahl") : t.values.length > 1 ? `${t.values.join(" + ")} = ${t.values.reduce((a, b) => a + b, 0)}` : String(t.values[0]));

function DiceTile({ widget, preview }: DockWidgetProps) {
  const [data] = useWidgetData<DiceData>(widget.id, { last: null, history: [] }, !preview);
  const last = data.last;
  return (
    <TileBox className="nova-w-dice">
      {last?.kind === "coin" ? <span className="nova-w-coin">{last.heads ? "K" : "Z"}</span> : <Die value={last?.kind === "dice" ? last.values[0]! : 6} size="2.3em" />}
    </TileBox>
  );
}

function DiceCard({ widget, preview }: DockWidgetProps) {
  const [data, setData] = useWidgetData<DiceData>(widget.id, { last: null, history: [] }, !preview);
  const [mode, setMode] = useState<"1" | "2" | "3" | "coin">("1");
  const [rolling, setRolling] = useState(false);
  const roll = () => {
    if (rolling) return;
    setRolling(true);
    setTimeout(() => {
      const next: Throw = mode === "coin" ? { kind: "coin", heads: Math.random() < 0.5 } : { kind: "dice", values: Array.from({ length: Number(mode) }, () => 1 + Math.floor(Math.random() * 6)) };
      setData((now) => ({ last: next, history: [next, ...now.history].slice(0, 6) }));
      setRolling(false);
    }, 550);
  };
  const last = data.last;
  return (
    <div className="nova-w-card">
      <CardHead icon={Dices} title="Würfel & Münze" />
      <Chips label="Was" value={mode} options={[{ value: "1", label: "1 Würfel" }, { value: "2", label: "2 Würfel" }, { value: "3", label: "3 Würfel" }, { value: "coin", label: "Münze" }]} onChange={setMode} />
      <button type="button" className="nova-w-dice-stage" onClick={roll} aria-label="Werfen">
        {mode === "coin" ? (
          <span className="nova-w-coin nova-w-coin-big" data-rolling={rolling || undefined}>
            {last?.kind === "coin" && !rolling ? (last.heads ? "Kopf" : "Zahl") : "?"}
          </span>
        ) : (
          Array.from({ length: Number(mode) }, (_, i) => <Die key={i} value={last?.kind === "dice" ? (last.values[i] ?? 1) : i + 1} rolling={rolling} size="54px" />)
        )}
      </button>
      <p className="nova-w-dice-result">{rolling ? "…" : last ? describe(last) : "Klick zum Werfen"}</p>
      <Btn tone="primary" wide onClick={roll}>
        <Dices size={15} /> Werfen
      </Btn>
      {data.history.length > 1 && <p className="nova-w-foot">Davor: {data.history.slice(1).map(describe).join(" · ")}</p>}
    </div>
  );
}

export const diceWidget = defineWidget<Record<string, unknown>>({
  kind: "dice",
  name: "Würfel & Münze",
  description: "Ein, zwei oder drei Würfel – oder Kopf oder Zahl, wenn ihr euch nicht einigt.",
  category: "fun",
  icon: Dices,
  sizes: ["s"],
  defaultSize: "s",
  defaults: {},
  keywords: "würfeln zufall münzwurf kopf zahl spiel",
  cardWidth: 280,
  Tile: DiceTile,
  Card: DiceCard,
});

// ---------------------------------------------------------------------------
// Reaktion: wait for green, then click
// ---------------------------------------------------------------------------

type Stage = { at: "idle" } | { at: "waiting"; since: number } | { at: "go"; since: number } | { at: "result"; ms: number } | { at: "early" };

function ReactionTile({ widget, preview, size }: DockWidgetProps) {
  const [data] = useWidgetData<{ best: number | null }>(widget.id, { best: null }, !preview);
  return (
    <TileBox className="nova-w-reaction">
      <Zap size="1.3em" fill="currentColor" className="nova-w-zap" />
      {size !== "s" && (
        <span className="nova-w-stack">
          <b className="nova-w-big">{data.best ? `${data.best} ms` : "–"}</b>
          <span className="nova-w-small">Bestzeit</span>
        </span>
      )}
    </TileBox>
  );
}

function ReactionCard({ widget, preview }: DockWidgetProps) {
  const [data, setData] = useWidgetData<{ best: number | null; last: number[] }>(widget.id, { best: null, last: [] }, !preview);
  const [stage, setStage] = useState<Stage>({ at: "idle" });
  const timer = useRef<ReturnType<typeof setTimeout> | null>(null);
  // The green is timed from when it is really on the screen (a frame after React drew it).
  const greenAt = useRef(0);
  useEffect(() => () => void (timer.current && clearTimeout(timer.current)), []);
  useEffect(() => {
    if (stage.at !== "go") return;
    greenAt.current = 0;
    const frame = requestAnimationFrame(() => (greenAt.current = performance.now()));
    return () => cancelAnimationFrame(frame);
  }, [stage.at]);
  const start = () => {
    setStage({ at: "waiting", since: performance.now() });
    timer.current = setTimeout(() => setStage({ at: "go", since: performance.now() }), 1400 + Math.random() * 2600);
  };
  const press = () => {
    if (stage.at === "idle" || stage.at === "result" || stage.at === "early") return start();
    if (stage.at === "waiting") {
      if (timer.current) clearTimeout(timer.current);
      return setStage({ at: "early" });
    }
    const ms = Math.round(performance.now() - (greenAt.current || stage.since));
    setStage({ at: "result", ms });
    setData((now) => ({ best: now.best === null ? ms : Math.min(now.best, ms), last: [ms, ...(now.last ?? [])].slice(0, 5) }));
  };
  const text = stage.at === "idle" ? "Klick zum Starten" : stage.at === "waiting" ? "Warte auf Grün …" : stage.at === "go" ? "Jetzt!" : stage.at === "early" ? "Zu früh! Nochmal" : `${stage.ms} ms`;
  return (
    <div className="nova-w-card">
      <CardHead icon={Zap} title="Reaktion">
        {data.best ? `Beste: ${data.best} ms` : null}
      </CardHead>
      <button type="button" className="nova-w-reaction-pad" data-stage={stage.at} onPointerDown={press} onKeyDown={(event) => (event.key === "Enter" || event.key === " ") && (event.preventDefault(), press())}>
        <b>{text}</b>
        {stage.at === "result" && <span>{stage.ms < 220 ? "Blitzschnell!" : stage.ms < 300 ? "Sehr gut" : "Klick für die nächste Runde"}</span>}
      </button>
      {(data.last ?? []).length > 0 && <p className="nova-w-foot">Zuletzt: {(data.last ?? []).map((ms) => `${ms} ms`).join(" · ")}</p>}
    </div>
  );
}

export const reactionWidget = defineWidget<Record<string, unknown>>({
  kind: "reaction",
  name: "Reaktion",
  description: "Warte auf Grün, dann klicken: Wie schnell bist du heute?",
  category: "fun",
  icon: Zap,
  sizes: ["s", "m"],
  defaultSize: "s",
  defaults: {},
  keywords: "reaktionstest spiel schnell gaming test",
  cardWidth: 270,
  Tile: ReactionTile,
  Card: ReactionCard,
});

// ---------------------------------------------------------------------------
// Laufband: your own words scrolling through the bar
// ---------------------------------------------------------------------------

interface TickerConfig {
  text: string;
  speed: "slow" | "normal" | "fast";
}

const SPEEDS = { slow: 26, normal: 16, fast: 9 } as const;

function TickerTile({ config, size }: DockWidgetProps<TickerConfig>) {
  const text = config.text.trim() || "Dein Text hier";
  if (size === "s") {
    return (
      <TileBox className="nova-w-ticker">
        <Type size="1.25em" />
      </TileBox>
    );
  }
  return (
    <TileBox className="nova-w-ticker">
      <span className="nova-w-ticker-track" style={{ "--ticker-s": `${SPEEDS[config.speed] ?? 16}s` } as CSSProperties}>
        <span>{text}</span>
        <span aria-hidden>{text}</span>
      </span>
    </TileBox>
  );
}

function TickerCard({ config, setConfig, keyboard }: DockWidgetProps<TickerConfig>) {
  const [text, setText] = useState(config.text);
  const keep = useRef(setConfig);
  keep.current = setConfig;
  useEffect(() => {
    if (text === config.text) return;
    const timer = setTimeout(() => keep.current({ text: text.slice(0, 120) }), 400);
    return () => clearTimeout(timer);
  }, [text, config.text]);
  const typed = useRef(text);
  typed.current = text;
  const shown = useRef(config.text);
  shown.current = config.text;
  useEffect(
    () => () => {
      keyboard(false);
      // Closed within a moment of typing: the last words are kept all the same.
      if (typed.current !== shown.current) keep.current({ text: typed.current.slice(0, 120) });
    },
    [keyboard],
  );
  return (
    <div className="nova-w-card">
      <CardHead icon={Type} title="Laufband" />
      <label className="nova-w-field nova-w-field-wide">
        <span>Text</span>
        <input value={text} maxLength={120} onPointerDown={() => keyboard(true)} onFocus={() => keyboard(true)} onChange={(event) => setText(event.target.value)} placeholder="Was soll durchs Dock laufen?" />
      </label>
      <Chips label="Tempo" value={config.speed} options={[{ value: "slow", label: "Gemütlich" }, { value: "normal", label: "Normal" }, { value: "fast", label: "Flott" }]} onChange={(speed) => setConfig({ speed })} />
      <p className="nova-w-foot">Am besten in der Größe „Mittel“ oder „Groß“ (Rechtsklick auf das Widget).</p>
    </div>
  );
}

export const tickerWidget = defineWidget<TickerConfig>({
  kind: "ticker",
  name: "Laufband",
  description: "Dein eigener Text läuft durchs Dock – ein Motto, eine Erinnerung, ein Gruß.",
  category: "fun",
  icon: Type,
  sizes: ["m", "l", "s"],
  defaultSize: "l",
  defaults: { text: "Heute wird ein guter Tag ✦ Erst das Wichtigste ✦ Pausen nicht vergessen ✦", speed: "normal" },
  keywords: "text laufschrift motto ticker nachricht",
  cardWidth: 290,
  Tile: TickerTile,
  Card: TickerCard,
});
