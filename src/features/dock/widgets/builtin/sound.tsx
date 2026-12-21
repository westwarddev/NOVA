import { AudioWaveform, Check, CloudRain, Copy, Pause, Play, Quote, RefreshCw, Waves, Wind } from "lucide-react";
import { useState, useSyncExternalStore } from "react";
import { Btn, CardHead, Chips, TileBox } from "../kit";
import { copyText, useNow, useWidgetData } from "../runtime";
import { defineWidget, type DockWidgetProps } from "../types";

// ---------------------------------------------------------------------------
// Rauschen: calm noise made right here (no files, no internet)
// ---------------------------------------------------------------------------

export type NoiseKind = "soft" | "rain" | "deep" | "sea";
const NOISES: Record<NoiseKind, { label: string; icon: typeof Wind }> = {
  soft: { label: "Rauschen", icon: Wind },
  rain: { label: "Regen", icon: CloudRain },
  deep: { label: "Tief", icon: AudioWaveform },
  sea: { label: "Meer", icon: Waves },
};

/** The one noise that plays (it goes on while its card is closed). */
const noise = {
  context: null as AudioContext | null,
  nodes: [] as AudioNode[],
  sources: [] as AudioScheduledSourceNode[],
  gain: null as GainNode | null,
  kind: null as NoiseKind | null,
  volume: 0.5,
  endsAt: null as number | null,
  timer: null as ReturnType<typeof setTimeout> | null,
  listeners: new Set<() => void>(),
  version: 0,
};
const changed = () => {
  noise.version++;
  noise.listeners.forEach((listener) => listener());
};

/** Seconds of noise of a colour: white, pink (rain) or brown (deep, sea). */
function noiseBuffer(context: AudioContext, kind: NoiseKind): AudioBuffer {
  // Eight seconds and a little more, the end faded into the start: a loop without a seam.
  const length = context.sampleRate * 8;
  const overlap = Math.floor(context.sampleRate * 0.5);
  const data = new Float32Array(length + overlap);
  let b0 = 0,
    b1 = 0,
    b2 = 0,
    b3 = 0,
    b4 = 0,
    b5 = 0,
    b6 = 0,
    last = 0;
  for (let i = 0; i < length + overlap; i++) {
    const white = Math.random() * 2 - 1;
    if (kind === "soft") data[i] = white * 0.35;
    else if (kind === "rain") {
      b0 = 0.99886 * b0 + white * 0.0555179;
      b1 = 0.99332 * b1 + white * 0.0750759;
      b2 = 0.969 * b2 + white * 0.153852;
      b3 = 0.8665 * b3 + white * 0.3104856;
      b4 = 0.55 * b4 + white * 0.5329522;
      b5 = -0.7616 * b5 - white * 0.016898;
      data[i] = (b0 + b1 + b2 + b3 + b4 + b5 + b6 + white * 0.5362) * 0.11;
      b6 = white * 0.115926;
    } else {
      last = (last + 0.02 * white) / 1.02;
      data[i] = last * 3.2;
    }
  }
  const buffer = context.createBuffer(1, length, context.sampleRate);
  const out = buffer.getChannelData(0);
  out.set(data.subarray(0, length));
  for (let i = 0; i < overlap; i++) {
    const t = i / overlap;
    out[i] = data[i]! * t + data[length + i]! * (1 - t);
  }
  return buffer;
}

export function playNoise(kind: NoiseKind): void {
  stopNoise(false);
  const Context = window.AudioContext ?? (window as unknown as { webkitAudioContext?: typeof AudioContext }).webkitAudioContext;
  if (!Context) return;
  const context = noise.context ?? new Context();
  noise.context = context;
  void context.resume().catch(() => {});
  const source = context.createBufferSource();
  source.buffer = noiseBuffer(context, kind);
  source.loop = true;
  const gain = context.createGain();
  gain.gain.value = 0;
  gain.gain.linearRampToValueAtTime(noise.volume, context.currentTime + 1.2);
  const filter = context.createBiquadFilter();
  filter.type = "lowpass";
  filter.frequency.value = kind === "soft" ? 7000 : kind === "rain" ? 9000 : 1200;
  source.connect(filter).connect(gain).connect(context.destination);
  noise.sources = [source];
  noise.nodes = [filter, gain];
  // The sea: the noise swells and ebbs slowly.
  if (kind === "sea") {
    const swell = context.createGain();
    swell.gain.value = 0.55;
    const wave = context.createOscillator();
    wave.frequency.value = 0.09;
    const depth = context.createGain();
    depth.gain.value = 0.45;
    wave.connect(depth).connect(swell.gain);
    filter.disconnect();
    filter.connect(swell).connect(gain);
    wave.start();
    noise.sources.push(wave);
    noise.nodes.push(swell, depth);
  }
  source.start();
  noise.gain = gain;
  noise.kind = kind;
  changed();
}

export function stopNoise(notify = true): void {
  if (noise.gain && noise.context) {
    const { gain, context, sources } = noise;
    gain.gain.cancelScheduledValues(context.currentTime);
    gain.gain.setValueAtTime(gain.gain.value, context.currentTime);
    gain.gain.linearRampToValueAtTime(0, context.currentTime + 0.4);
    setTimeout(() => {
      sources.forEach((s) => {
        try {
          s.stop();
          s.disconnect();
        } catch {
          // Stopped already.
        }
      });
      // Quiet: the sound card may rest (and Windows may sleep) until the next play.
      if (!noise.kind) void context.suspend().catch(() => {});
    }, 450);
  }
  noise.sources = [];
  noise.nodes = [];
  noise.gain = null;
  noise.kind = null;
  if (notify) {
    if (noise.timer) clearTimeout(noise.timer);
    noise.timer = null;
    noise.endsAt = null;
    changed();
  }
}

function setVolume(volume: number) {
  noise.volume = volume;
  if (noise.gain && noise.context) noise.gain.gain.setTargetAtTime(volume, noise.context.currentTime, 0.1);
  changed();
}

function sleepIn(minutes: number | null) {
  if (noise.timer) clearTimeout(noise.timer);
  noise.timer = null;
  noise.endsAt = minutes ? Date.now() + minutes * 60_000 : null;
  if (minutes) noise.timer = setTimeout(() => stopNoise(), minutes * 60_000);
  changed();
}

function useNoise() {
  useSyncExternalStore(
    (listener) => {
      noise.listeners.add(listener);
      return () => noise.listeners.delete(listener);
    },
    () => noise.version,
  );
  return noise;
}

interface NoiseConfig {
  kind: NoiseKind;
}

function NoiseTile({ size, config }: DockWidgetProps<NoiseConfig>) {
  const state = useNoise();
  const playing = state.kind !== null;
  const Icon = NOISES[state.kind ?? config.kind].icon;
  return (
    <TileBox className="nova-w-noise">
      <span className="nova-w-bars" data-on={playing || undefined} aria-hidden>
        <i />
        <i />
        <i />
        <i />
      </span>
      {size !== "s" && (
        <span className="nova-w-stack">
          <b className="nova-w-mid">
            <Icon size="0.95em" /> {NOISES[state.kind ?? config.kind].label}
          </b>
          <span className="nova-w-small">{playing ? "spielt" : "aus"}</span>
        </span>
      )}
    </TileBox>
  );
}

function NoiseCard({ config, setConfig, preview }: DockWidgetProps<NoiseConfig>) {
  const state = useNoise();
  const now = useNow(1000, state.endsAt !== null);
  const playing = state.kind !== null;
  const minutesLeft = state.endsAt ? Math.max(0, Math.ceil((state.endsAt - now) / 60_000)) : null;
  return (
    <div className="nova-w-card">
      <CardHead icon={AudioWaveform} title="Rauschen">
        {minutesLeft !== null ? `noch ${minutesLeft} min` : null}
      </CardHead>
      <div className="nova-w-noise-kinds" role="radiogroup" aria-label="Klang">
        {(Object.keys(NOISES) as NoiseKind[]).map((kind) => {
          const Icon = NOISES[kind].icon;
          const on = (state.kind ?? config.kind) === kind;
          return (
            <button
              key={kind}
              type="button"
              role="radio"
              aria-checked={on}
              onClick={() => {
                setConfig({ kind });
                if (playing && !preview) playNoise(kind);
              }}
            >
              <Icon size={18} />
              <span>{NOISES[kind].label}</span>
            </button>
          );
        })}
      </div>
      <label className="nova-w-volume">
        <span>Lautstärke</span>
        <input type="range" min={0} max={100} value={Math.round(state.volume * 100)} onChange={(event) => setVolume(Number(event.target.value) / 100)} aria-label="Lautstärke" />
      </label>
      <Chips label="Ausschalten nach" value={state.endsAt ? null : 0} options={[{ value: 0, label: "Nie" }, { value: 15, label: "15 min" }, { value: 30, label: "30 min" }, { value: 60, label: "1 Std." }]} onChange={(minutes) => sleepIn(minutes || null)} />
      <Btn tone="primary" wide onClick={() => (preview ? undefined : playing ? stopNoise() : playNoise(config.kind))}>
        {playing ? <Pause size={15} fill="currentColor" /> : <Play size={15} fill="currentColor" />}
        {playing ? "Aus" : "Abspielen"}
      </Btn>
    </div>
  );
}

export const noiseWidget = defineWidget<NoiseConfig>({
  kind: "noise",
  name: "Rauschen",
  description: "Regen, Meer, sanftes oder tiefes Rauschen zum Konzentrieren – hier erzeugt, ohne Internet.",
  category: "media",
  icon: AudioWaveform,
  sizes: ["s", "m"],
  defaultSize: "s",
  defaults: { kind: "rain" },
  keywords: "white noise regen meer konzentration schlafen fokus klang",
  onRemove: () => stopNoise(),
  cardWidth: 290,
  Tile: NoiseTile,
  Card: NoiseCard,
});

// ---------------------------------------------------------------------------
// Zitat des Tages (Sprichwörter und gemeinfreie Gedanken)
// ---------------------------------------------------------------------------

export const QUOTES: readonly { text: string; by: string }[] = [
  { text: "Eine Reise von tausend Meilen beginnt mit dem ersten Schritt.", by: "Laozi" },
  { text: "Es ist nicht wenig Zeit, die wir haben, sondern viel Zeit, die wir nicht nutzen.", by: "Seneca" },
  { text: "Auch aus Steinen, die einem in den Weg gelegt werden, kann man Schönes bauen.", by: "Goethe" },
  { text: "Das Glück deines Lebens hängt von der Beschaffenheit deiner Gedanken ab.", by: "Marc Aurel" },
  { text: "Habe Mut, dich deines eigenen Verstandes zu bedienen.", by: "Immanuel Kant" },
  { text: "Wer ein Warum zum Leben hat, erträgt fast jedes Wie.", by: "Friedrich Nietzsche" },
  { text: "Alles fließt.", by: "Heraklit" },
  { text: "Ich weiß, dass ich nichts weiß.", by: "Sokrates" },
  { text: "Man reist nicht, um anzukommen, sondern um zu reisen.", by: "Goethe" },
  { text: "Das Leben ist wie Fahrradfahren: Um die Balance zu halten, musst du in Bewegung bleiben.", by: "Albert Einstein" },
  { text: "Phantasie ist wichtiger als Wissen.", by: "Albert Einstein" },
  { text: "Nicht weil es schwer ist, wagen wir es nicht, sondern weil wir es nicht wagen, ist es schwer.", by: "Seneca" },
  { text: "In der Ruhe liegt die Kraft.", by: "Sprichwort" },
  { text: "Übung macht den Meister.", by: "Sprichwort" },
  { text: "Wo ein Wille ist, ist auch ein Weg.", by: "Sprichwort" },
  { text: "Die beste Zeit, einen Baum zu pflanzen, war vor zwanzig Jahren. Die zweitbeste ist jetzt.", by: "Sprichwort" },
  { text: "Wer nicht mehr liebt und nicht mehr irrt, der lasse sich begraben.", by: "Goethe" },
  { text: "Der Mensch ist nur da ganz Mensch, wo er spielt.", by: "Friedrich Schiller" },
  { text: "Wer immer tut, was er schon kann, bleibt immer das, was er schon ist.", by: "Sprichwort" },
  { text: "Was du heute kannst besorgen, das verschiebe nicht auf morgen.", by: "Sprichwort" },
  { text: "Glück ist kein Ziel, sondern eine Art zu reisen.", by: "Sprichwort" },
  { text: "Erkenne dich selbst.", by: "Inschrift in Delphi" },
  { text: "Wir leiden öfter in der Vorstellung als in der Wirklichkeit.", by: "Seneca" },
  { text: "Der Weg entsteht beim Gehen.", by: "Sprichwort" },
];

const dayOfYear = (at = new Date()) => Math.floor((Date.UTC(at.getFullYear(), at.getMonth(), at.getDate()) - Date.UTC(at.getFullYear(), 0, 0)) / 86_400_000);

function useQuote({ widget, preview }: DockWidgetProps) {
  const [data, setData] = useWidgetData<{ day: number; offset: number }>(widget.id, { day: dayOfYear(), offset: 0 }, !preview);
  useNow(60 * 60_000);
  const day = dayOfYear();
  const offset = data.day === day ? data.offset : 0;
  return { quote: QUOTES[(day + offset) % QUOTES.length]!, next: () => setData({ day, offset: offset + 1 }) };
}

function QuoteTile(props: DockWidgetProps) {
  const { quote } = useQuote(props);
  return (
    <TileBox className="nova-w-quote">
      <Quote size="1.15em" className="nova-w-quote-mark" />
      {props.size !== "s" && <span className="nova-w-quote-text">{quote.text}</span>}
    </TileBox>
  );
}

function QuoteCard(props: DockWidgetProps) {
  const { quote, next } = useQuote(props);
  const [copied, setCopied] = useState(false);
  return (
    <div className="nova-w-card nova-w-quote-card">
      <CardHead icon={Quote} title="Gedanke des Tages">
        <button type="button" className="nova-w-icon-btn" aria-label="Kopieren" onClick={() => void copyText(`„${quote.text}“ – ${quote.by}`, props.keyboard).then((ok) => ok && (setCopied(true), setTimeout(() => setCopied(false), 1200)))}>
          {copied ? <Check size={13} /> : <Copy size={13} />}
        </button>
      </CardHead>
      <blockquote>
        <p>„{quote.text}“</p>
        <footer>– {quote.by}</footer>
      </blockquote>
      <Btn onClick={next}>
        <RefreshCw size={14} /> Noch einer
      </Btn>
    </div>
  );
}

export const quoteWidget = defineWidget<Record<string, unknown>>({
  kind: "quote",
  name: "Gedanke des Tages",
  description: "Jeden Tag ein kurzer Gedanke – Sprichwörter und Klassiker von Seneca bis Goethe.",
  category: "info",
  icon: Quote,
  sizes: ["s", "m", "l"],
  defaultSize: "l",
  defaults: {},
  keywords: "zitat spruch motivation weisheit tag",
  cardWidth: 290,
  Tile: QuoteTile,
  Card: QuoteCard,
});

