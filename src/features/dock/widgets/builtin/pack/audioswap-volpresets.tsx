import { useQuery, useQueryClient } from "@tanstack/react-query";
import { ArrowLeftRight, Headphones, Headset, MonitorSpeaker, Speaker, Volume, Volume1, Volume2, VolumeX, type LucideIcon } from "lucide-react";
import { useState, type CSSProperties } from "react";
import { callNative, isDesktop } from "@/lib/native";
import { useDockSystem } from "../../context";
import { Btn, CardHead, Stepper, TileBox } from "../../kit";
import { defineWidget, type DockWidgetProps } from "../../types";
import { deviceKind, splitDeviceName, TileButton, useLatestSender, type DeviceKind, type OutputDevice } from "../extra";
import "./audioswap-volpresets.css";

// Two small helpers for the sound: Ausgang-Wechsler flips between two chosen outputs with one click
// (media_outputs / media_output_set), Lautstärke-Stufen sets the volume to a fixed step (media_volume_set).
// A picture (`preview`) shows sample data and calls nothing.

const P = "pk-audioswap-volpresets";

// ===========================================================================
// Ausgang-Wechsler
// ===========================================================================

interface SwapConfig {
  a: string;
  b: string;
  aName: string;
  bName: string;
}

interface Slot {
  id: string;
  name: string;
}

const KIND_ICONS: Record<DeviceKind, LucideIcon> = { headset: Headset, headphones: Headphones, monitor: MonitorSpeaker, speaker: Speaker, other: Volume2 };

const SAMPLE_OUTPUTS: OutputDevice[] = [
  { id: "s-speakers", name: "Lautsprecher (Realtek(R) Audio)", default: false },
  { id: "s-headset", name: "Kopfhörer (HyperX Cloud II)", default: true },
  { id: "s-monitor", name: "HP 32 (NVIDIA High Definition Audio)", default: false },
];
const OUTPUTS_KEY = ["dock", "outputs"];

function errorText(error: unknown, fallback: string): string {
  if (typeof error === "string" && error) return error;
  if (error instanceof Error && error.message) return error.message;
  return fallback;
}

const iconOf = (name: string | null | undefined): LucideIcon => KIND_ICONS[name ? deviceKind(name) : "other"];
const titleOf = (name: string) => splitDeviceName(name).title;

/** The outputs Windows knows, and a switch made here shown at once. */
function useOutputs(preview: boolean, open: boolean) {
  const query = useQuery({ queryKey: OUTPUTS_KEY, queryFn: () => callNative<OutputDevice[]>("media_outputs"), enabled: !preview && isDesktop(), refetchInterval: open ? 8000 : 30_000, retry: false });
  const client = useQueryClient();
  const [chosen, setChosen] = useState<{ id: string; at: number } | null>(null);
  const [failed, setFailed] = useState<string | null>(null);
  const base = preview ? SAMPLE_OUTPUTS : (query.data ?? []);
  const pending = chosen && Date.now() - chosen.at < 4000 && base.some((d) => d.id === chosen.id) ? chosen.id : null;
  const devices = pending ? base.map((d) => ({ ...d, default: d.id === pending })) : base;
  const current = devices.find((d) => d.default) ?? null;
  const choose = (id: string) => {
    if (preview || !isDesktop()) return;
    setFailed(null);
    setChosen({ id, at: Date.now() });
    callNative("media_output_set", { id }).then(
      () => void client.invalidateQueries({ queryKey: OUTPUTS_KEY }),
      (error: unknown) => {
        setChosen(null);
        setFailed(errorText(error, "Windows hat nicht umgeschaltet."));
      },
    );
  };
  return { devices, current, choose, failed, loading: !preview && query.isLoading };
}

const slotOf = (id: string, name: string): Slot | null => (id ? { id, name: name || "Ausgabegerät" } : null);

/** The two chosen outputs, with the live name when Windows lists them. */
function pairOf(config: SwapConfig, devices: readonly OutputDevice[], preview: boolean): { a: Slot | null; b: Slot | null } {
  let a = slotOf(config.a, config.aName);
  let b = slotOf(config.b, config.bName);
  if (preview && (!a || !b)) {
    const first = devices[0];
    const second = devices[1];
    a = first ? { id: first.id, name: first.name } : null;
    b = second ? { id: second.id, name: second.name } : null;
  }
  const live = (slot: Slot | null) => {
    const found = slot ? devices.find((d) => d.id === slot.id) : undefined;
    return slot && found ? { id: slot.id, name: found.name } : slot;
  };
  return { a: live(a), b: live(b) };
}

/** Where one click goes: the other of the two (from anywhere else: the first). */
function swapTarget(currentId: string | null, a: Slot | null, b: Slot | null): Slot | null {
  if (!a || !b || a.id === b.id) return null;
  return currentId === a.id ? b : a;
}

function SwapTile({ config, preview, size }: DockWidgetProps<SwapConfig>) {
  const { devices, current, choose } = useOutputs(preview, false);
  const { a, b } = pairOf(config, devices, preview);
  const target = swapTarget(current?.id ?? null, a, b);
  const online = (slot: Slot) => devices.some((d) => d.id === slot.id);
  if (!target || !a || !b) {
    return (
      <TileBox className={`${P}-tile`} tone="idle">
        <span className="nova-w-fill">
          <ArrowLeftRight size="1.5em" />
          {size !== "s" && (
            <span className="nova-w-stack">
              <b className="nova-w-mid">Wechsler</b>
              <span className="nova-w-small">2 Geräte wählen</span>
            </span>
          )}
        </span>
      </TileBox>
    );
  }
  const go = (slot: Slot) => online(slot) && choose(slot.id);
  const Icon = iconOf(current?.name);
  if (size === "s") {
    return (
      <TileBox className={`${P}-tile`}>
        <TileButton preview={preview} label={`Zu ${titleOf(target.name)} wechseln`} className={`${P}-hit`} onClick={() => go(target)}>
          <Icon size="1.6em" />
          <span className={`${P}-badge`}>
            <ArrowLeftRight size="0.85em" strokeWidth={2.6} />
          </span>
        </TileButton>
      </TileBox>
    );
  }
  if (size === "m") {
    return (
      <TileBox className={`${P}-tile`}>
        <span className="nova-w-fill">
          <span className="nova-w-stack">
            <b className="nova-w-mid">{current ? titleOf(current.name) : "Kein Ausgang"}</b>
            <span className="nova-w-small">→ {titleOf(target.name)}</span>
          </span>
          <TileButton preview={preview} label={`Zu ${titleOf(target.name)} wechseln`} className={`${P}-round`} onClick={() => go(target)}>
            <ArrowLeftRight size="1.1em" />
          </TileButton>
        </span>
      </TileBox>
    );
  }
  const side = (slot: Slot) => {
    const SideIcon = iconOf(slot.name);
    return (
      <TileButton preview={preview} label={`Zu ${titleOf(slot.name)} wechseln`} className={`${P}-side${current?.id === slot.id ? ` ${P}-on` : ""}`} onClick={() => go(slot)}>
        <SideIcon size="1.4em" />
        <small>{titleOf(slot.name)}</small>
      </TileButton>
    );
  };
  return (
    <TileBox className={`${P}-tile`}>
      <span className={`${P}-pair`}>
        {side(a)}
        <TileButton preview={preview} label={`Zu ${titleOf(target.name)} wechseln`} className={`${P}-round`} style={{ marginLeft: 0 }} onClick={() => go(target)}>
          <ArrowLeftRight size="1.1em" />
        </TileButton>
        {side(b)}
      </span>
    </TileBox>
  );
}

function SwapCard({ config, setConfig, preview }: DockWidgetProps<SwapConfig>) {
  const { devices, current, choose, failed, loading } = useOutputs(preview, true);
  const { a, b } = pairOf(config, devices, preview);
  const target = swapTarget(current?.id ?? null, a, b);
  const [flipped, setFlipped] = useState(false);
  const known = new Set(devices.map((d) => d.id));
  // A chosen output that is not plugged in stays in the list, dimmed.
  const missing = [a, b].filter((slot, i, all): slot is Slot => !!slot && !known.has(slot.id) && all.findIndex((s) => s?.id === slot.id) === i);
  const rows = [...devices.map((d) => ({ id: d.id, name: d.name, off: false })), ...missing.map((s) => ({ id: s.id, name: s.name, off: true }))];

  const assign = (which: "a" | "b", row: { id: string; name: string }) => {
    if (preview) return;
    const other = which === "a" ? b : a;
    const mine = which === "a" ? a : b;
    if (other && other.id === row.id) {
      // Already the other one: the two trade places.
      const swapped = mine ?? { id: "", name: "" };
      setConfig(which === "a" ? { a: row.id, aName: row.name, b: swapped.id, bName: swapped.name } : { b: row.id, bName: row.name, a: swapped.id, aName: swapped.name });
      return;
    }
    setConfig(which === "a" ? { a: row.id, aName: row.name } : { b: row.id, bName: row.name });
  };
  const flip = () => {
    if (!target) return;
    setFlipped((on) => !on);
    if (known.has(target.id)) choose(target.id);
  };
  const targetOnline = !!target && known.has(target.id);
  return (
    <div className={`nova-w-card ${P}-card`}>
      <CardHead icon={ArrowLeftRight} title="Ausgang-Wechsler" />
      {loading ? (
        <p className="nova-w-empty">Einen Moment …</p>
      ) : rows.length === 0 ? (
        <p className="nova-w-empty">Windows meldet gerade kein Ausgabegerät.</p>
      ) : (
        <>
          <Btn tone="primary" wide disabled={!targetOnline} onClick={flip} label={target ? `Zu ${titleOf(target.name)} wechseln` : undefined}>
            <ArrowLeftRight size={15} className={`${P}-flip`} data-flipped={flipped || undefined} />
            {target ? `Zu ${titleOf(target.name)}` : "Erst zwei Geräte wählen"}
          </Btn>
          <ul className={`${P}-list`} aria-label="Ausgabegeräte">
            {rows.map((row) => {
              const { title, detail } = splitDeviceName(row.name);
              const RowIcon = iconOf(row.name);
              return (
                <li key={row.id} className={`${P}-row`} data-now={current?.id === row.id || undefined} data-off={row.off || undefined}>
                  <span className={`${P}-icon`}>
                    <RowIcon size={17} />
                  </span>
                  <span className="nova-w-stack">
                    <b>{title}</b>
                    <small>{row.off ? "nicht verbunden" : (detail ?? (current?.id === row.id ? "in Benutzung" : ""))}</small>
                  </span>
                  <span className={`${P}-slots`} role="group" aria-label={`${title} als Gerät A oder B`}>
                    {(["a", "b"] as const).map((which) => (
                      <button key={which} type="button" className={`${P}-slot`} aria-pressed={(which === "a" ? a : b)?.id === row.id} aria-label={`${title} als Gerät ${which.toUpperCase()}`} onClick={() => assign(which, row)}>
                        {which.toUpperCase()}
                      </button>
                    ))}
                  </span>
                </li>
              );
            })}
          </ul>
        </>
      )}
      {failed && <p className={`nova-w-foot ${P}-error`}>{failed}</p>}
      <p className={`${P}-hint`}>Wähle A und B. Ein Klick auf die Kachel springt zwischen den beiden.</p>
    </div>
  );
}

export const audioSwapWidget = defineWidget<SwapConfig>({
  kind: "audioswap",
  name: "Ausgang-Wechsler",
  description: "Ein Klick springt zwischen zwei gewählten Audiogeräten, etwa Kopfhörer und Lautsprecher.",
  category: "media",
  icon: ArrowLeftRight,
  sizes: ["s", "m", "l"],
  defaultSize: "m",
  defaults: { a: "", b: "", aName: "", bName: "" },
  keywords: "audio ausgang ausgabe gerät wechseln umschalten kopfhörer headset lautsprecher boxen sound ton toggle hdmi monitor",
  cardWidth: 320,
  Tile: SwapTile,
  Card: SwapCard,
});

// ===========================================================================
// Lautstärke-Stufen
// ===========================================================================

interface PresetConfig {
  /** Leise, Normal, Laut in percent. */
  levels: number[];
}

const PRESET_NAMES = ["Leise", "Normal", "Laut"] as const;
const PRESET_DEFAULTS = [15, 40, 70] as const;
const PRESET_ICONS: readonly LucideIcon[] = [Volume, Volume1, Volume2];
/** How close (percent) the volume must be to a step to count as on it. */
const NEAR = 2;

function levelsOf(config: PresetConfig): number[] {
  const saved: unknown = config.levels;
  return PRESET_DEFAULTS.map((fallback, i) => {
    const value = Array.isArray(saved) ? Number(saved[i]) : NaN;
    return Number.isFinite(value) ? Math.min(100, Math.max(0, Math.round(value))) : fallback;
  });
}

/** The volume: the dock's own reading, a change made here shown at once. */
function useVolume(preview: boolean) {
  const system = useDockSystem();
  const [mine, setMine] = useState<{ level?: number; muted?: boolean; at: number } | null>(null);
  const send = useLatestSender<{ level: number | null; muted: boolean | null }>((_, change) => callNative("media_volume_set", change));
  const fresh = mine && Date.now() - mine.at < 1500 ? mine : null;
  const base = system?.volume ?? (preview ? { level: 0.4, muted: false } : null);
  const volume = base ? { level: fresh?.level ?? base.level, muted: fresh?.muted ?? base.muted } : null;
  const change = (patch: { level?: number; muted?: boolean }) => {
    const level = patch.level === undefined ? undefined : Math.min(1, Math.max(0, patch.level));
    setMine((now) => ({ ...now, ...(level !== undefined ? { level } : {}), ...(patch.muted !== undefined ? { muted: patch.muted } : {}), at: Date.now() }));
    if (!preview && isDesktop()) send("volume", { level: level ?? null, muted: patch.muted ?? null });
  };
  return { volume, change };
}

/** The step the volume is on, if it is on one. */
function activeStep(levels: readonly number[], volume: { level: number; muted: boolean } | null): number | null {
  if (!volume || volume.muted) return null;
  const percent = volume.level * 100;
  const at = levels.findIndex((l) => Math.abs(l - percent) <= NEAR);
  return at < 0 ? null : at;
}

function stepIcon(volume: { level: number; muted: boolean } | null): LucideIcon {
  if (!volume) return Volume2;
  if (volume.muted || volume.level <= 0) return VolumeX;
  if (volume.level < 0.34) return Volume;
  if (volume.level < 0.67) return Volume1;
  return Volume2;
}

function PresetTile({ config, preview, size }: DockWidgetProps<PresetConfig>) {
  const levels = levelsOf(config);
  const { volume, change } = useVolume(preview);
  const on = activeStep(levels, volume);
  const apply = (percent: number) => change({ level: percent / 100, ...(volume?.muted ? { muted: false } : {}) });
  if (size === "s") {
    // One click: on to the next louder step, after the loudest back to the quietest.
    const percent = volume ? volume.level * 100 : 0;
    const next = on !== null ? (on + 1) % levels.length : levels.findIndex((l) => l > percent + NEAR);
    const nextAt = next < 0 ? 0 : next;
    const Icon = stepIcon(volume);
    const label = PRESET_NAMES[nextAt] ?? "Leise";
    return (
      <TileBox className={`${P}-tile`} tone={volume?.muted ? "idle" : undefined}>
        <TileButton preview={preview} label={`Lautstärke: ${label}`} className={`${P}-hit`} onClick={() => apply(levels[nextAt] ?? 40)}>
          <Icon size="1.6em" />
          <span className={`${P}-badge`} style={{ fontSize: "0.72em", fontWeight: 800 }}>
            {on !== null ? on + 1 : "–"}
          </span>
        </TileButton>
      </TileBox>
    );
  }
  return (
    <TileBox className={`${P}-tile`} tone={volume?.muted ? "idle" : undefined}>
      <span className={`${P}-steps`}>
        {levels.map((percent, i) => (
          <TileButton key={PRESET_NAMES[i]} preview={preview} label={`${PRESET_NAMES[i]}: ${percent} %`} className={`${P}-step${on === i ? ` ${P}-on` : ""}`} onClick={() => apply(percent)}>
            <StepFace size={size} index={i} percent={percent} />
          </TileButton>
        ))}
      </span>
    </TileBox>
  );
}

/** What one step shows: m the number, l the name over the number. */
function StepFace({ size, index, percent }: { size: "m" | "l"; index: number; percent: number }) {
  return (
    <>
      {size === "l" && <small>{PRESET_NAMES[index]}</small>}
      <b>{percent}</b>
    </>
  );
}

function PresetCard({ config, setConfig, preview }: DockWidgetProps<PresetConfig>) {
  const levels = levelsOf(config);
  const { volume, change } = useVolume(preview);
  const on = activeStep(levels, volume);
  const percent = volume ? Math.round(volume.level * 100) : 0;
  const apply = (value: number) => change({ level: value / 100, ...(volume?.muted ? { muted: false } : {}) });
  const tune = (i: number, value: number) => {
    if (preview) return;
    const next = [...levels];
    next[i] = value;
    setConfig({ levels: next });
  };
  return (
    <div className={`nova-w-card ${P}-card`}>
      <CardHead icon={Volume2} title="Lautstärke-Stufen" />
      <div className={`${P}-grid`}>
        {levels.map((value, i) => {
          const Icon = PRESET_ICONS[i] ?? Volume2;
          return (
            <button key={PRESET_NAMES[i]} type="button" className={`${P}-preset`} data-on={on === i || undefined} aria-pressed={on === i} onClick={() => apply(value)}>
              <span className={`${P}-icon`}>
                <Icon size={18} />
              </span>
              <b>{PRESET_NAMES[i]}</b>
              <small>{value} %</small>
            </button>
          );
        })}
      </div>
      {volume && (
        <div className={`${P}-vol`} data-muted={volume.muted || undefined}>
          <button type="button" className={`${P}-mute`} aria-label={volume.muted ? "Ton an" : "Stumm"} title={volume.muted ? "Ton an" : "Stumm"} onClick={() => change({ muted: !volume.muted })}>
            {volume.muted ? <VolumeX size={16} /> : <Volume2 size={16} />}
          </button>
          <input
            type="range"
            className="nova-w-extra-range"
            min={0}
            max={100}
            value={percent}
            aria-label="Lautstärke"
            style={{ "--fill": `${volume.muted ? 0 : percent}%` } as CSSProperties}
            onChange={(event) => change({ level: Number(event.target.value) / 100, ...(volume.muted ? { muted: false } : {}) })}
          />
          <b>{volume.muted ? "aus" : `${percent} %`}</b>
        </div>
      )}
      <div className={`${P}-tune`}>
        <span>Stufen anpassen</span>
        {levels.map((value, i) => (
          <Stepper key={PRESET_NAMES[i]} label={PRESET_NAMES[i] ?? "Stufe"} value={value} min={0} max={100} step={5} format={(v) => `${v} %`} onChange={(v) => tune(i, v)} />
        ))}
      </div>
      <p className={`${P}-hint`}>Klein: ein Klick springt zur nächsten Stufe. Mittel und groß: direkt die Stufe wählen.</p>
    </div>
  );
}

export const volPresetsWidget = defineWidget<PresetConfig>({
  kind: "volpresets",
  name: "Lautstärke-Stufen",
  description: "Feste Lautstärken wie Leise, Normal und Laut – ein Klick und der Ton passt.",
  category: "media",
  icon: Volume1,
  sizes: ["s", "m", "l"],
  defaultSize: "m",
  defaults: { levels: [...PRESET_DEFAULTS] },
  keywords: "lautstärke volume leise normal laut stufen preset voreinstellung ton sound pegel stumm schnell",
  cardWidth: 300,
  Tile: PresetTile,
  Card: PresetCard,
});
