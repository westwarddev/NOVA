import { Armchair, Bell, Check, Eye, Lightbulb, Pause, Play, SkipForward, Square } from "lucide-react";
import { useEffect, useRef, type CSSProperties, type ReactNode } from "react";
import { Btn, CardHead, Chips, Ring, Stepper, TileBox } from "../../kit";
import { alertWidget, chime, clearWidgetAlert, formatSpan, todayKey, useNow, useWidgetData, useWidgetDataRead } from "../../runtime";
import { defineWidget, type DockWidgetProps } from "../../types";
import { TileButton } from "../extra";
import "./eyerest-posture.css";

// Two gentle reminders for the body: Augenpause (the 20-20-20 rule: every 20 minutes look 20
// seconds at something far away) and Haltungs-Erinnerung (a soft hint at a set distance).
// Both keep their state in NOVA's database (useWidgetData), start only when asked, tick slowly
// (5 s in a tile, once a second only in an open card) and call nothing native.

const MIN = 60_000;

const clampInt = (value: unknown, fallback: number, min: number, max: number): number => (typeof value === "number" && Number.isFinite(value) ? Math.min(max, Math.max(min, Math.round(value))) : fallback);

/** A row of small dots, the first `count` lit. */
function Dots({ count, slots = 8, color }: { count: number; slots?: number; color: string }) {
  return (
    <span className="nova-w-dots" style={{ "--w-color": color } as CSSProperties}>
      {Array.from({ length: slots }, (_, i) => (
        <i key={i} data-on={i < count || undefined} />
      ))}
    </span>
  );
}

/** The card's big ring with its words inside and a soft aura while something is asked of you. */
function Stage({ value, color, glow, children }: { value: number; color: string; glow: boolean; children: ReactNode }) {
  return (
    <div className="pk-eyerest-posture-stage" style={{ "--w-color": color } as CSSProperties}>
      <span className="pk-eyerest-posture-aura" data-on={glow || undefined} aria-hidden />
      <Ring value={value} color={color} size={8.4} width={3}>
        <span className="nova-w-stack nova-w-center-text">{children}</span>
      </Ring>
    </div>
  );
}

// ===========================================================================
// Augenpause: 20-20-20
// ===========================================================================

interface EyeConfig {
  interval: number;
  look: number;
  sound: boolean;
}
interface EyeData {
  mode: "off" | "work" | "rest";
  /** When the running phase ends. */
  at: number;
  /** Time left while paused (work only), else null. */
  left: number | null;
  day: string;
  count: number;
}

const EYE_START: EyeData = { mode: "off", at: 0, left: null, day: "", count: 0 };
const EYE_COLOR = "#22d3ee";
const REST_COLOR = "#4ade80";

function eyeSettings(config: EyeConfig) {
  return { interval: clampInt(config.interval, 20, 5, 90), look: clampInt(config.look, 20, 10, 60), sound: config.sound !== false };
}

/** The break was taken: today's count goes up (a new day starts again at one). */
function eyeBump(data: EyeData, at: number): Pick<EyeData, "day" | "count"> {
  const day = todayKey(new Date(at));
  return { day, count: data.day === day ? data.count + 1 : 1 };
}

function useEye({ widget, config, preview }: DockWidgetProps<EyeConfig>, fast: boolean) {
  const cfg = eyeSettings(config);
  const [stored, setData] = useWidgetData<EyeData>(widget.id, EYE_START, !preview);
  const tick = useNow(60_000, false);
  const mode = preview ? "work" : stored.mode;
  const running = !preview && mode !== "off" && stored.left === null;
  const now = useNow(fast || mode === "rest" ? 1000 : 5000, running);
  const data: EyeData = preview ? { mode: "work", at: tick + 13 * MIN, left: null, day: todayKey(), count: 3 } : stored;
  const left = data.mode === "off" ? 0 : (data.left ?? Math.max(0, data.at - now));
  const count = data.day === todayKey(new Date(now)) ? data.count : 0;
  const act = {
    start: () => {
      if (preview) return;
      clearWidgetAlert(widget.id);
      setData((cur) => ({ ...cur, mode: "work", at: Date.now() + cfg.interval * MIN, left: null }));
    },
    pause: () => {
      if (preview) return;
      setData((cur) => (cur.mode === "work" && cur.left === null ? { ...cur, left: Math.max(0, cur.at - Date.now()) } : cur));
    },
    resume: () => {
      if (preview) return;
      setData((cur) => (cur.left !== null ? { ...cur, at: Date.now() + cur.left, left: null } : cur));
    },
    stop: () => {
      if (preview) return;
      clearWidgetAlert(widget.id);
      setData((cur) => ({ ...cur, mode: "off", left: null }));
    },
    breakNow: () => {
      if (preview) return;
      clearWidgetAlert(widget.id);
      setData((cur) => ({ ...cur, mode: "rest", at: Date.now() + cfg.look * 1000, left: null }));
    },
    skip: () => {
      if (preview) return;
      clearWidgetAlert(widget.id);
      setData((cur) => ({ ...cur, mode: "work", at: Date.now() + cfg.interval * MIN, left: null }));
    },
  };
  return { cfg, data, setData, running, now, left, count, act };
}

function EyeTile(props: DockWidgetProps<EyeConfig>) {
  const { size, preview, widget } = props;
  const { cfg, data, setData, now, left, count, act } = useEye(props, false);
  const read = useWidgetDataRead(widget.id);
  const announced = useRef<number | null>(null);
  const { interval, look, sound } = cfg;
  // A phase ran out: work turns into a break (the tile says so, once), a break into work again.
  useEffect(() => {
    if (preview || !read || data.mode === "off" || data.left !== null || now < data.at || announced.current === data.at) return;
    const endedAt = data.at;
    const ended = data.mode;
    announced.current = endedAt;
    setData((cur) => {
      if (cur.at !== endedAt || cur.mode !== ended || cur.left !== null) return cur;
      const t = Date.now();
      return ended === "work" ? { ...cur, mode: "rest", at: t + look * 1000 } : { ...cur, ...eyeBump(cur, t), mode: "work", at: t + interval * MIN };
    });
    if (sound) chime(ended === "work" ? 2 : 1);
    if (ended === "work") alertWidget(widget.id, { badge: true, title: "Augenpause", message: `Schau ${look} Sekunden auf etwas in der Ferne – mindestens 6 Meter weit weg.` });
    else clearWidgetAlert(widget.id);
  }, [preview, read, data, now, setData, interval, look, sound, widget.id]);
  const off = data.mode === "off";
  const rest = data.mode === "rest";
  const paused = data.left !== null;
  const color = rest ? REST_COLOR : EYE_COLOR;
  const value = off ? 0 : 1 - left / (rest ? look * 1000 : interval * MIN);
  const minutes = Math.ceil(left / MIN);
  return (
    <TileBox className="pk-eyerest-posture-tile" tone={off ? "idle" : undefined} style={{ "--w-color": color } as CSSProperties}>
      <span className="pk-eyerest-posture-halo" data-on={rest || undefined} aria-hidden />
      <span className="nova-w-fill">
        <Ring value={value} color={color} size={size === "s" ? 3.05 : 2.9}>
          {off ? <Eye size="1.15em" /> : paused ? <Pause size="1em" fill="currentColor" /> : <b className="nova-w-num">{rest ? Math.ceil(left / 1000) : minutes}</b>}
        </Ring>
        {size !== "s" && (
          <span className="nova-w-stack pk-eyerest-posture-lines">
            {off ? (
              <>
                <b className="nova-w-mid">Augenpause</b>
                <span className="nova-w-small">
                  alle {interval} Min. · {look} s
                </span>
              </>
            ) : rest ? (
              <>
                <b className="nova-w-mid">In die Ferne!</b>
                <span className="nova-w-small">noch {Math.ceil(left / 1000)} s</span>
              </>
            ) : (
              <>
                <b className="nova-w-mid">{minutes} Min.</b>
                <span className="nova-w-small">{paused ? "pausiert" : size === "l" ? `bis zur Pause · ${count} heute` : "bis zur Pause"}</span>
              </>
            )}
            {size === "l" && <Dots count={count} color={color} />}
          </span>
        )}
        {size !== "s" && !rest && (
          <TileButton preview={preview} label={off ? "Starten" : paused ? "Weiter" : "Pausieren"} className="pk-eyerest-posture-go" onClick={off ? act.start : paused ? act.resume : act.pause}>
            {off || paused ? <Play size="1em" fill="currentColor" /> : <Pause size="1em" fill="currentColor" />}
          </TileButton>
        )}
      </span>
    </TileBox>
  );
}

function EyeCard(props: DockWidgetProps<EyeConfig>) {
  const { config, setConfig } = props;
  const { cfg, data, left, count, act } = useEye(props, true);
  const off = data.mode === "off";
  const rest = data.mode === "rest";
  const paused = data.left !== null;
  const color = rest ? REST_COLOR : EYE_COLOR;
  const value = off ? 0 : 1 - left / (rest ? cfg.look * 1000 : cfg.interval * MIN);
  return (
    <div className="nova-w-card" style={{ "--w-color": color } as CSSProperties}>
      <CardHead icon={Eye} title="Augenpause">
        {count > 0 ? `${count} heute` : null}
      </CardHead>
      <Stage value={value} color={color} glow={rest}>
        <b className="pk-eyerest-posture-time">{off ? `${cfg.interval}:00` : formatSpan(left)}</b>
        <span className="pk-eyerest-posture-word">{off ? "20-20-20" : rest ? "Schau in die Ferne" : paused ? "pausiert" : "bis zur Pause"}</span>
      </Stage>
      <p className="pk-eyerest-posture-line">
        {rest
          ? "Blick weg vom Bildschirm, weit hinaus – und ruhig blinzeln."
          : off
            ? `Alle ${cfg.interval} Minuten ${cfg.look} Sekunden auf etwas schauen, das mindestens 6 Meter weit weg ist.`
            : `Danach ${cfg.look} Sekunden Blick in die Ferne.`}
      </p>
      <div className="nova-w-row">
        {off ? (
          <Btn tone="primary" wide onClick={act.start}>
            <Play size={14} fill="currentColor" /> Starten
          </Btn>
        ) : rest ? (
          <Btn wide onClick={act.skip}>
            <SkipForward size={14} /> Überspringen
          </Btn>
        ) : (
          <>
            <Btn tone="primary" wide onClick={act.breakNow}>
              <Eye size={14} /> Jetzt Pause
            </Btn>
            <Btn label={paused ? "Weiter" : "Pausieren"} round onClick={paused ? act.resume : act.pause}>
              {paused ? <Play size={14} fill="currentColor" /> : <Pause size={14} fill="currentColor" />}
            </Btn>
          </>
        )}
        {!off && (
          <Btn label="Anhalten" round onClick={act.stop}>
            <Square size={13} fill="currentColor" />
          </Btn>
        )}
      </div>
      <div className="pk-eyerest-posture-today">
        <span>Pausen heute</span>
        <Dots count={count} color={EYE_COLOR} />
      </div>
      <div className="pk-eyerest-posture-settings">
        <Stepper label="Abstand" value={cfg.interval} min={5} max={90} step={5} format={(v) => `${v} Min.`} onChange={(interval) => setConfig({ interval })} />
        <Stepper label="Dauer" value={cfg.look} min={10} max={60} step={5} format={(v) => `${v} Sek.`} onChange={(look) => setConfig({ look })} />
        <Chips
          label="Ton"
          value={config.sound === false ? "off" : "on"}
          options={[
            { value: "on", label: "Mit Ton" },
            { value: "off", label: "Leise" },
          ]}
          onChange={(value) => setConfig({ sound: value === "on" })}
        />
      </div>
    </div>
  );
}

export const eyerestWidget = defineWidget<EyeConfig>({
  kind: "eyerest",
  name: "Augenpause",
  description: "20-20-20: Alle 20 Minuten 20 Sekunden in die Ferne schauen – für müde Augen.",
  category: "well",
  icon: Eye,
  sizes: ["s", "m", "l"],
  defaultSize: "s",
  defaults: { interval: 20, look: 20, sound: true },
  keywords: "augen pause 20-20-20 bildschirm müde augen trocken blinzeln ferne gesundheit erinnerung sehen",
  cardWidth: 290,
  Tile: EyeTile,
  Card: EyeCard,
});

// ===========================================================================
// Haltungs-Erinnerung
// ===========================================================================

interface PostureConfig {
  interval: number;
  from: number;
  to: number;
  sound: boolean;
}
interface PostureData {
  mode: "off" | "on";
  at: number;
  left: number | null;
  /** A hint is waiting to be seen. */
  due: boolean;
  tip: number;
  day: string;
  done: number;
}

const POSTURE_START: PostureData = { mode: "off", at: 0, left: null, due: false, tip: 0, day: "", done: 0 };
const POSTURE_COLOR = "#a78bfa";
const POSTURE_DUE = "#fb923c";
const SNOOZE = 5 * MIN;

interface Tip {
  title: string;
  text: string;
}
const FALLBACK_TIP: Tip = { title: "Aufrichten", text: "Rücken an die Lehne, Schultern locker nach unten." };
const TIPS: readonly Tip[] = [
  FALLBACK_TIP,
  { title: "Füße auf den Boden", text: "Beide Füße flach aufstellen, Knie ungefähr im rechten Winkel." },
  { title: "Bildschirm auf Augenhöhe", text: "Die Oberkante liegt auf Augenhöhe, eine Armlänge entfernt." },
  { title: "Kurz aufstehen", text: "Steh einen Moment auf, streck dich und lauf ein paar Schritte." },
  { title: "Schultern kreisen", text: "Zieh die Schultern hoch, kreise sie nach hinten und lass sie fallen." },
  { title: "Nacken lang machen", text: "Kinn leicht einziehen, als würde ein Faden dich am Scheitel nach oben ziehen." },
  { title: "Hände lockern", text: "Handgelenke ausschütteln, Finger spreizen und die Unterarme entspannen." },
  { title: "Tief durchatmen", text: "Einmal tief in den Bauch atmen und den Kiefer loslassen." },
];
const tipAt = (index: number): Tip => TIPS[Math.abs(Math.trunc(Number.isFinite(index) ? index : 0)) % TIPS.length] ?? FALLBACK_TIP;

function postureSettings(config: PostureConfig) {
  return { interval: clampInt(config.interval, 30, 5, 120), from: clampInt(config.from, 8, 0, 23), to: clampInt(config.to, 20, 1, 24), sound: config.sound === true };
}

/** Whether `hour` lies in the hours the reminder speaks (from = to: all day; from after to: over midnight). */
function inWindow(hour: number, from: number, to: number): boolean {
  if (from === to) return true;
  return from < to ? hour >= from && hour < to : hour >= from || hour < to;
}

function useBody({ widget, config, preview }: DockWidgetProps<PostureConfig>, fast: boolean) {
  const cfg = postureSettings(config);
  const [stored, setData] = useWidgetData<PostureData>(widget.id, POSTURE_START, !preview);
  const tick = useNow(60_000, false);
  const running = !preview && stored.mode === "on" && stored.left === null;
  const now = useNow(fast ? 1000 : 10_000, running);
  const data: PostureData = preview ? { mode: "on", at: tick + 22 * MIN, left: null, due: false, tip: 2, day: todayKey(), done: 4 } : stored;
  const left = data.mode === "off" ? 0 : (data.left ?? Math.max(0, data.at - now));
  const done = data.day === todayKey(new Date(now)) ? data.done : 0;
  const act = {
    start: () => {
      if (preview) return;
      clearWidgetAlert(widget.id);
      setData((cur) => ({ ...cur, mode: "on", at: Date.now() + cfg.interval * MIN, left: null, due: false }));
    },
    pause: () => {
      if (preview) return;
      setData((cur) => (cur.mode === "on" && cur.left === null ? { ...cur, left: Math.max(0, cur.at - Date.now()) } : cur));
    },
    resume: () => {
      if (preview) return;
      setData((cur) => (cur.left !== null ? { ...cur, at: Date.now() + cur.left, left: null } : cur));
    },
    stop: () => {
      if (preview) return;
      clearWidgetAlert(widget.id);
      setData((cur) => ({ ...cur, mode: "off", left: null, due: false }));
    },
    ack: () => {
      if (preview) return;
      clearWidgetAlert(widget.id);
      setData((cur) => {
        const day = todayKey();
        return { ...cur, due: false, day, done: cur.day === day ? cur.done + 1 : 1 };
      });
    },
    snooze: () => {
      if (preview) return;
      clearWidgetAlert(widget.id);
      setData((cur) => ({ ...cur, due: false, mode: "on", left: null, at: Date.now() + SNOOZE }));
    },
    remind: () => {
      if (preview) return;
      setData((cur) => ({ ...cur, due: true, tip: (cur.tip + 1) % TIPS.length, ...(cur.mode === "on" && cur.left === null ? { at: Date.now() + cfg.interval * MIN } : {}) }));
    },
  };
  return { cfg, data, setData, now, left, done, act };
}

function PostureTile(props: DockWidgetProps<PostureConfig>) {
  const { size, preview, widget } = props;
  const { cfg, data, setData, now, left, done, act } = useBody(props, false);
  const read = useWidgetDataRead(widget.id);
  const announced = useRef<number | null>(null);
  const { interval, from, to, sound } = cfg;
  // The time is up: inside the hours it speaks, a hint waits (once, with the next tip); outside it stays quiet.
  useEffect(() => {
    if (preview || !read || data.mode !== "on" || data.left !== null || now < data.at || announced.current === data.at) return;
    const endedAt = data.at;
    announced.current = endedAt;
    const inside = inWindow(new Date(now).getHours(), from, to);
    const next = tipAt(data.tip + 1);
    setData((cur) => {
      if (cur.mode !== "on" || cur.at !== endedAt || cur.left !== null) return cur;
      const at = Date.now() + interval * MIN;
      return inside ? { ...cur, at, due: true, tip: (cur.tip + 1) % TIPS.length } : { ...cur, at };
    });
    if (!inside) return;
    if (sound) chime(1);
    alertWidget(widget.id, { badge: true, title: "Haltung", message: `${next.title}: ${next.text}` });
  }, [preview, read, data, now, setData, interval, from, to, sound, widget.id]);
  const off = data.mode === "off";
  const paused = data.left !== null;
  const due = data.due && !off;
  const tip = tipAt(data.tip);
  const color = due ? POSTURE_DUE : POSTURE_COLOR;
  const minutes = Math.ceil(left / MIN);
  return (
    <TileBox className="pk-eyerest-posture-tile" tone={off ? "idle" : undefined} style={{ "--w-color": color } as CSSProperties}>
      <span className="pk-eyerest-posture-halo" data-on={due || undefined} aria-hidden />
      <span className="nova-w-fill">
        <Ring value={off ? 0 : due ? 1 : 1 - left / (cfg.interval * MIN)} color={color} size={size === "s" ? 3.05 : 2.9}>
          {due ? <Bell size="1.1em" /> : off ? <Armchair size="1.15em" /> : paused ? <Pause size="1em" fill="currentColor" /> : <b className="nova-w-num">{minutes}</b>}
        </Ring>
        {size !== "s" && (
          <span className="nova-w-stack pk-eyerest-posture-lines">
            {due ? (
              <>
                <b className="nova-w-mid">{tip.title}</b>
                <span className="nova-w-small">{size === "l" ? tip.text : "sitz mal gerade"}</span>
              </>
            ) : off ? (
              <>
                <b className="nova-w-mid">Haltung</b>
                <span className="nova-w-small">alle {cfg.interval} Min.</span>
              </>
            ) : (
              <>
                <b className="nova-w-mid">{minutes} Min.</b>
                <span className="nova-w-small">{paused ? "pausiert" : "bis zum Hinweis"}</span>
              </>
            )}
            {size === "l" && !due && <Dots count={done} slots={6} color={color} />}
          </span>
        )}
        {size !== "s" && (
          <TileButton preview={preview} label={due ? "Sitze gut" : off ? "Starten" : paused ? "Weiter" : "Pausieren"} className="pk-eyerest-posture-go" onClick={due ? act.ack : off ? act.start : paused ? act.resume : act.pause}>
            {due ? <Check size="1.1em" strokeWidth={3} /> : off || paused ? <Play size="1em" fill="currentColor" /> : <Pause size="1em" fill="currentColor" />}
          </TileButton>
        )}
      </span>
    </TileBox>
  );
}

function PostureCard(props: DockWidgetProps<PostureConfig>) {
  const { config, setConfig } = props;
  const { cfg, data, left, done, act } = useBody(props, true);
  const off = data.mode === "off";
  const paused = data.left !== null;
  const due = data.due && !off;
  const tip = tipAt(data.tip);
  const color = due ? POSTURE_DUE : POSTURE_COLOR;
  return (
    <div className="nova-w-card" style={{ "--w-color": color } as CSSProperties}>
      <CardHead icon={Armchair} title="Haltung">
        {done > 0 ? `${done} heute` : null}
      </CardHead>
      <Stage value={off ? 0 : due ? 1 : 1 - left / (cfg.interval * MIN)} color={color} glow={due}>
        <b className="pk-eyerest-posture-time">{off ? `${cfg.interval}:00` : due ? "Jetzt" : formatSpan(left)}</b>
        <span className="pk-eyerest-posture-word">{off ? "alle paar Minuten" : due ? "Kurz aufrichten" : paused ? "pausiert" : "bis zum Hinweis"}</span>
      </Stage>
      <div className="pk-eyerest-posture-tip" data-due={due || undefined}>
        <Lightbulb size={16} aria-hidden />
        <div>
          <b>{tip.title}</b>
          <span>{tip.text}</span>
        </div>
      </div>
      <div className="nova-w-row">
        {due ? (
          <>
            <Btn tone="primary" wide onClick={act.ack}>
              <Check size={14} strokeWidth={3} /> Sitze gut
            </Btn>
            <Btn wide onClick={act.snooze}>
              In 5 Min.
            </Btn>
          </>
        ) : off ? (
          <Btn tone="primary" wide onClick={act.start}>
            <Play size={14} fill="currentColor" /> Starten
          </Btn>
        ) : (
          <>
            <Btn tone="primary" wide onClick={act.remind}>
              <Bell size={14} /> Jetzt erinnern
            </Btn>
            <Btn label={paused ? "Weiter" : "Pausieren"} round onClick={paused ? act.resume : act.pause}>
              {paused ? <Play size={14} fill="currentColor" /> : <Pause size={14} fill="currentColor" />}
            </Btn>
          </>
        )}
        {!off && (
          <Btn label="Anhalten" round onClick={act.stop}>
            <Square size={13} fill="currentColor" />
          </Btn>
        )}
      </div>
      <div className="pk-eyerest-posture-today">
        <span>Aufgerichtet heute</span>
        <Dots count={done} slots={8} color={POSTURE_COLOR} />
      </div>
      <div className="pk-eyerest-posture-settings">
        <Stepper label="Abstand" value={cfg.interval} min={5} max={120} step={5} format={(v) => `${v} Min.`} onChange={(interval) => setConfig({ interval })} />
        <Stepper label="Ab" value={cfg.from} min={0} max={23} format={(v) => `${v} Uhr`} onChange={(from) => setConfig({ from })} />
        <Stepper label="Bis" value={cfg.to} min={1} max={24} format={(v) => `${v} Uhr`} onChange={(to) => setConfig({ to })} />
        <Chips
          label="Ton"
          value={config.sound === true ? "on" : "off"}
          options={[
            { value: "off", label: "Leise" },
            { value: "on", label: "Mit Ton" },
          ]}
          onChange={(value) => setConfig({ sound: value === "on" })}
        />
      </div>
    </div>
  );
}

export const postureWidget = defineWidget<PostureConfig>({
  kind: "posture",
  name: "Haltungs-Erinnerung",
  description: "Ein sanfter Hinweis in einstellbarem Abstand: gerade sitzen, Schultern lockern, kurz aufstehen.",
  category: "well",
  icon: Armchair,
  sizes: ["s", "m", "l"],
  defaultSize: "s",
  defaults: { interval: 30, from: 8, to: 20, sound: false },
  keywords: "haltung rücken sitzen gerade nacken schultern ergonomie aufstehen bewegung erinnerung gesundheit stuhl",
  cardWidth: 290,
  Tile: PostureTile,
  Card: PostureCard,
});
