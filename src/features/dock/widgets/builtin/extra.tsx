import { useQuery, useQueryClient } from "@tanstack/react-query";
import { ArrowLeftRight, Camera, Check, ExternalLink, Headphones, Headset, Lock, MapPin, Mic, MicOff, Monitor, MonitorOff, MonitorSpeaker, Moon, Power, RotateCw, Shield, ShieldCheck, Speaker, Sun, SunDim, SunMoon, Trash2, Volume2, VolumeX, Zap, type LucideIcon } from "lucide-react";
import { useCallback, useEffect, useRef, useState, type CSSProperties, type MouseEvent, type ReactNode, type WheelEvent } from "react";
import { callNative, isDesktop } from "@/lib/native";
import { VolumeLevel } from "@/components/icons";
import { useDockSystem } from "../context";
import { CardHead, Chips, Ring, Stepper, TileBox } from "../kit";
import { useNow, useWidgetData, useWidgetDataRead } from "../runtime";
import { defineWidget, type DockWidgetProps } from "../types";
import "./extra.css";

// The fifth wave, part one: the PC's own switches. Privatsphäre (who listens, the microphone's
// mute), Audioausgang (which output, how loud), Helligkeit (the screens over DDC/CI) and
// Schnellaktionen (lock, sleep, screen off, the bin, restart and shut down after a second click).
// Rust does the work (dock/extras.rs; the output and the volume: media.rs); a picture (`preview`)
// shows sample data and calls nothing.

export const MINUTE = 60_000;
export const HOUR = 60 * MINUTE;
export const DAY = 24 * HOUR;

const dayStart = (at: number) => {
  const day = new Date(at);
  return new Date(day.getFullYear(), day.getMonth(), day.getDate()).getTime();
};

/** "gerade eben", "vor 4 Min.", "vor 2 Std.", "gestern", "vor 3 Tagen", "12.11.". */
export function agoWords(at: number, now: number): string {
  const span = Math.max(0, now - at);
  if (span < MINUTE) return "gerade eben";
  if (span < HOUR) return `vor ${Math.floor(span / MINUTE)} Min.`;
  if (span < 12 * HOUR) return `vor ${Math.floor(span / HOUR)} Std.`;
  const days = Math.round((dayStart(now) - dayStart(at)) / DAY);
  if (days < 1) return `vor ${Math.floor(span / HOUR)} Std.`;
  if (days === 1) return "gestern";
  if (days < 7) return `vor ${days} Tagen`;
  return new Date(at).toLocaleDateString("de-DE", { day: "numeric", month: "numeric" });
}

/** "seit gerade eben", "seit 23 Min.", "seit 2 Std.", "seit 3 Tagen". */
export function sinceWords(at: number, now: number): string {
  const span = Math.max(0, now - at);
  if (span < MINUTE) return "seit gerade eben";
  if (span < HOUR) return `seit ${Math.floor(span / MINUTE)} Min.`;
  if (span < DAY) return `seit ${Math.floor(span / HOUR)} Std.`;
  const days = Math.floor(span / DAY);
  return `seit ${days} ${days === 1 ? "Tag" : "Tagen"}`;
}

/** A button inside a tile: it doesn't open the card. In a picture (inside the drawer's own button) only its look. */
export function TileButton({ preview, label, onClick, className, style, children }: { preview: boolean; label: string; onClick: () => void; className?: string; style?: CSSProperties; children: ReactNode }) {
  if (preview) {
    return (
      <span className={className} style={style}>
        {children}
      </span>
    );
  }
  return (
    <button
      type="button"
      className={className}
      style={style}
      aria-label={label}
      title={label}
      onClick={(event: MouseEvent) => {
        event.stopPropagation();
        onClick();
      }}
    >
      {children}
    </button>
  );
}

/** Sends values one after another, only the newest of a fast series (a slider being dragged). */
export function useLatestSender<T>(send: (key: string, value: T) => Promise<unknown>) {
  const queues = useRef(new Map<string, { busy: boolean; next: { value: T } | null }>());
  const sendRef = useRef(send);
  sendRef.current = send;
  return useCallback((key: string, value: T) => {
    const queue = queues.current.get(key) ?? { busy: false, next: null };
    queue.next = { value };
    queues.current.set(key, queue);
    if (queue.busy) return;
    queue.busy = true;
    void (async () => {
      while (queue.next) {
        const { value: next } = queue.next;
        queue.next = null;
        await sendRef.current(key, next).catch(() => {});
      }
      queue.busy = false;
    })();
  }, []);
}

/** One of Windows' own settings pages (from the dock only). */
function openPage(page: string, preview: boolean) {
  if (!preview && isDesktop()) void callNative("dock_extras_page", { page }).catch(() => {});
}

const errorText = (error: unknown, fallback: string) => (error instanceof Error && error.message ? error.message : typeof error === "string" && error ? error : fallback);

// ===========================================================================
// Privatsphäre: who uses the microphone, the camera or the location right now
// ===========================================================================

export type Sensor = "mic" | "cam" | "loc";
export interface SensorUse {
  sensor: Sensor;
  name: string;
  packaged: boolean;
  inUse: boolean;
  last: number;
}
export interface PrivacyState {
  uses: SensorUse[];
  micMuted: boolean | null;
  micName: string | null;
}

const SENSORS: Record<Sensor, { label: string; icon: LucideIcon; color: string; doing: string; page: string }> = {
  mic: { label: "Mikrofon", icon: Mic, color: "#fb7185", doing: "hört zu", page: "privacy-mic" },
  cam: { label: "Kamera", icon: Camera, color: "#fb923c", doing: "filmt", page: "privacy-cam" },
  loc: { label: "Standort", icon: MapPin, color: "#60a5fa", doing: "fragt den Standort ab", page: "privacy-loc" },
};
const SENSOR_ORDER: readonly Sensor[] = ["cam", "mic", "loc"];

/** Windows' names for apps (a Store app's own, a program's file) as people know them. */
const APP_NAMES: Record<string, string> = {
  whatsappdesktop: "WhatsApp",
  whatsapp: "WhatsApp",
  discord: "Discord",
  msedge: "Edge",
  chrome: "Chrome",
  firefox: "Firefox",
  opera: "Opera",
  brave: "Brave",
  vivaldi: "Vivaldi",
  code: "VS Code",
  javaw: "Java",
  java: "Java",
  cs2: "Counter-Strike 2",
  obs64: "OBS",
  obs32: "OBS",
  zoom: "Zoom",
  teams: "Teams",
  msteams: "Teams",
  "ms-teams": "Teams",
  microsoftteams: "Teams",
  windowscamera: "Kamera",
  windowssoundrecorder: "Sprachrekorder",
  screensketch: "Snipping Tool",
  snippingtool: "Snipping Tool",
  photos: "Fotos",
  "chatgpt-desktop": "ChatGPT",
  chatgpt: "ChatGPT",
  codex: "Codex",
  claude: "Claude",
  bingweather: "Wetter",
  bingnews: "Nachrichten",
  windowsmaps: "Karten",
  immersivecontrolpanel: "Einstellungen",
  systemsettings: "Einstellungen",
  startexperiencesapp: "Windows-Start",
  xboxgamingoverlay: "Xbox Game Bar",
  gamingapp: "Xbox",
  gamingservices: "Xbox",
  bioenrollment: "Windows Hello",
  cbspreview: "Windows",
  windowscommunicationsapps: "Mail & Kalender",
  microsoftofficehub: "Microsoft 365",
  dllhost: "Windows",
  svchost: "Windows",
  explorer: "Explorer",
  steam: "Steam",
  steamwebhelper: "Steam",
  spotify: "Spotify",
  slack: "Slack",
  skype: "Skype",
  telegram: "Telegram",
  signal: "Signal",
  nova: "NOVA",
};

/** "WhatsAppDesktop" → "WhatsApp", "msedge" → "Edge", "MyGreatApp" → "My Great App", "tool" → "Tool". */
export function sensorAppName(name: string, packaged: boolean): string {
  const known = APP_NAMES[name.toLowerCase()];
  if (known) return known;
  if (packaged) return name.replace(/([a-z])([A-Z])/g, "$1 $2").replace(/[-_]+/g, " ").trim() || name;
  return name.charAt(0).toUpperCase() + name.slice(1);
}

/** NOVA itself (listening for its wake word): shown, but no reason for alarm. */
export const isNova = (use: SensorUse) => !use.packaged && use.name.toLowerCase() === "nova";

/** What is in use, the most delicate first (camera, microphone, location), NOVA last. */
export function inUse(uses: readonly SensorUse[]): SensorUse[] {
  return uses.filter((u) => u.inUse).sort((a, b) => Number(isNova(a)) - Number(isNova(b)) || SENSOR_ORDER.indexOf(a.sensor) - SENSOR_ORDER.indexOf(b.sensor) || b.last - a.last);
}

export function samplePrivacy(now: number): PrivacyState {
  return {
    micMuted: false,
    micName: "Mikrofon (HyperX Cloud II)",
    uses: [
      { sensor: "mic", name: "Discord", packaged: false, inUse: true, last: now - 23 * MINUTE },
      { sensor: "mic", name: "nova", packaged: false, inUse: true, last: now - 3 * HOUR },
      { sensor: "cam", name: "MSTeams", packaged: true, inUse: false, last: now - 2 * HOUR },
      { sensor: "loc", name: "BingWeather", packaged: true, inUse: false, last: now - 5 * HOUR },
      { sensor: "mic", name: "WhatsAppDesktop", packaged: true, inUse: false, last: now - 26 * HOUR },
      { sensor: "loc", name: "msedge", packaged: false, inUse: false, last: now - 3 * DAY },
    ],
  };
}

const PRIVACY_KEY = ["dock", "privacy"];

/** Windows' record, every few seconds (more often while the card is open). */
function usePrivacy(preview: boolean, open: boolean): PrivacyState | undefined {
  const query = useQuery({ queryKey: PRIVACY_KEY, queryFn: () => callNative<PrivacyState>("dock_extras_privacy"), enabled: !preview && isDesktop(), refetchInterval: open ? 2500 : 5000, retry: false });
  return preview ? samplePrivacy(Date.now()) : query.data;
}

function useMicSwitch(preview: boolean) {
  const client = useQueryClient();
  const [failed, setFailed] = useState<string | null>(null);
  const toggle = (muted: boolean) => {
    if (preview || !isDesktop()) return;
    setFailed(null);
    callNative<PrivacyState>("dock_extras_mic", { muted }).then(
      (next) => client.setQueryData(PRIVACY_KEY, next),
      (error: unknown) => setFailed(errorText(error, "Das Mikrofon ließ sich nicht umschalten.")),
    );
  };
  return { toggle, failed };
}

function PrivacyTile({ preview, size }: DockWidgetProps) {
  const state = usePrivacy(preview, false);
  const { toggle } = useMicSwitch(preview);
  const active = inUse(state?.uses ?? []);
  const others = active.filter((u) => !isNova(u));
  const lead = others[0] ?? null;
  const muted = state?.micMuted === true;
  const mood = lead ? "alert" : muted ? "muted" : active.length ? "self" : "calm";
  const Icon = lead ? SENSORS[lead.sensor].icon : muted ? MicOff : ShieldCheck;
  const title = lead ? sensorAppName(lead.name, lead.packaged) : muted ? "Mikro stumm" : "Alles ruhig";
  const line = lead ? (others.length > 1 ? `+ ${others.length - 1} weitere` : SENSORS[lead.sensor].doing) : muted ? "niemand hört dich" : active.length ? "nur NOVA lauscht" : "nichts hört zu";
  return (
    <TileBox className="nova-w-privacy" tone={mood === "calm" ? "idle" : undefined}>
      <span className="nova-w-privacy-glyph" data-mood={mood} style={{ "--c": lead ? SENSORS[lead.sensor].color : undefined } as CSSProperties}>
        <Icon size="1.3em" strokeWidth={2.2} />
        {mood === "alert" && <i className="nova-w-privacy-pulse" aria-hidden />}
      </span>
      {size !== "s" && (
        <span className="nova-w-stack">
          <b className="nova-w-mid">{title}</b>
          <span className="nova-w-small">{line}</span>
        </span>
      )}
      {size === "l" && state?.micMuted !== null && state?.micMuted !== undefined && (
        <TileButton preview={preview} label={muted ? "Mikrofon wieder an" : "Mikrofon stumm"} className="nova-w-privacy-tilemute" onClick={() => toggle(!muted)}>
          {muted ? <MicOff size="1.05em" /> : <Mic size="1.05em" />}
        </TileButton>
      )}
      {size === "s" && (
        <span className="nova-w-privacy-dots" aria-hidden>
          {(["mic", "cam", "loc"] as const).map((sensor) => (
            <i key={sensor} data-on={others.some((u) => u.sensor === sensor) || undefined} style={{ "--c": SENSORS[sensor].color } as CSSProperties} />
          ))}
        </span>
      )}
    </TileBox>
  );
}

function UseRow({ use, now }: { use: SensorUse; now: number }) {
  const sensor = SENSORS[use.sensor];
  const self = isNova(use);
  return (
    <li className="nova-w-privacy-row" data-live={use.inUse || undefined} data-self={self || undefined} style={{ "--c": sensor.color } as CSSProperties}>
      <span className="nova-w-privacy-chip" title={sensor.label}>
        <sensor.icon size={13} />
      </span>
      <span className="nova-w-privacy-name">{sensorAppName(use.name, use.packaged)}</span>
      <small>{use.inUse ? (self ? "Weckwort" : sinceWords(use.last, now)) : agoWords(use.last, now)}</small>
    </li>
  );
}

function PrivacyCard({ preview }: DockWidgetProps) {
  const state = usePrivacy(preview, true);
  const { toggle, failed } = useMicSwitch(preview);
  const now = useNow(30_000);
  const head = (
    <CardHead icon={Shield} title="Privatsphäre">
      <button type="button" className="nova-w-link" onClick={() => openPage("privacy-mic", preview)}>
        Einstellungen <ExternalLink size={11} />
      </button>
    </CardHead>
  );
  if (!state) {
    return (
      <div className="nova-w-card nova-w-extra-card nova-w-privacy-card">
        {head}
        <p className="nova-w-empty">Ich schaue nach, wer zuhört …</p>
      </div>
    );
  }
  const active = inUse(state.uses);
  const recent = state.uses.filter((u) => !u.inUse).slice(0, Math.max(2, 6 - active.length));
  const muted = state.micMuted === true;
  return (
    <div className="nova-w-card nova-w-extra-card nova-w-privacy-card">
      {head}
      <div className="nova-w-privacy-sensors">
        {(["mic", "cam", "loc"] as const).map((sensor) => {
          const using = active.filter((u) => u.sensor === sensor);
          const others = using.filter((u) => !isNova(u));
          const info = SENSORS[sensor];
          return (
            <button type="button" key={sensor} className="nova-w-privacy-sensor" data-on={others.length > 0 || undefined} data-self={(using.length > 0 && others.length === 0) || undefined} style={{ "--c": info.color } as CSSProperties} onClick={() => openPage(info.page, preview)} title={`${info.label}: Windows-Einstellungen`}>
              <span className="nova-w-privacy-sensor-icon">
                <info.icon size={16} />
              </span>
              <b>{info.label}</b>
              <small>{others.length ? (others.length === 1 ? sensorAppName(others[0]!.name, others[0]!.packaged) : `${others.length} Apps`) : using.length ? "nur NOVA" : "frei"}</small>
            </button>
          );
        })}
      </div>
      {state.micMuted !== null && (
        <button type="button" className="nova-w-privacy-mute" data-muted={muted || undefined} aria-pressed={muted} onClick={() => toggle(!muted)}>
          <span className="nova-w-privacy-mute-icon">{muted ? <MicOff size={17} /> : <Mic size={17} />}</span>
          <span className="nova-w-stack">
            <b>{muted ? "Mikrofon ist stumm" : "Mikrofon stummschalten"}</b>
            <small>{muted ? "für alle Apps – Klick schaltet es wieder an" : (state.micName ?? "dein Standard-Mikrofon")}</small>
          </span>
          <span className="nova-w-privacy-switch" aria-hidden />
        </button>
      )}
      {failed && <p className="nova-w-foot nova-w-extra-error">{failed}</p>}
      {active.length > 0 && (
        <section className="nova-w-privacy-section">
          <h4>Gerade aktiv</h4>
          <ul className="nova-w-privacy-list">
            {active.slice(0, 4).map((use) => (
              <UseRow key={`${use.sensor}-${use.name}`} use={use} now={now} />
            ))}
          </ul>
        </section>
      )}
      <section className="nova-w-privacy-section">
        <h4>Zuletzt</h4>
        {recent.length ? (
          <ul className="nova-w-privacy-list">
            {recent.map((use) => (
              <UseRow key={`${use.sensor}-${use.name}`} use={use} now={now} />
            ))}
          </ul>
        ) : (
          <p className="nova-w-empty">Noch hat keine App gefragt.</p>
        )}
      </section>
      <p className="nova-w-foot">Aus Windows' eigenem Protokoll – bleibt auf deinem PC.</p>
    </div>
  );
}

export const privacyWidget = defineWidget<Record<string, unknown>>({
  kind: "privacy",
  name: "Privatsphäre",
  description: "Wer gerade Mikrofon, Kamera oder Standort nutzt – mit Leuchtpunkt und Mikrofon-Stummschalter.",
  category: "system",
  icon: Shield,
  sizes: ["s", "m", "l"],
  defaultSize: "s",
  defaults: {},
  keywords: "datenschutz mikrofon kamera webcam standort mithören stumm mute privat lauscht",
  cardWidth: 300,
  Tile: PrivacyTile,
  Card: PrivacyCard,
});

// ===========================================================================
// Audioausgang: headphones or speakers with one click, and the volume
// ===========================================================================

export interface OutputDevice {
  id: string;
  name: string;
  default: boolean;
}
export type DeviceKind = "headset" | "headphones" | "monitor" | "speaker" | "other";

const KIND_ICONS: Record<DeviceKind, LucideIcon> = { headset: Headset, headphones: Headphones, monitor: MonitorSpeaker, speaker: Speaker, other: Volume2 };

/** What a sound output is, by its name ("Kopfhörer (HyperX Cloud II)" → headset). */
export function deviceKind(name: string): DeviceKind {
  const text = name.toLowerCase();
  if (/headset|hyperx|arctis|kraken|corsair|astro a|g pro|blackshark|steelseries|razer|\bvoid\b|freisprech|hands-free/.test(text)) return "headset";
  if (/kopfhörer|headphone|airpods|buds|earbuds|wh-1000|bose|sennheiser|beyerdynamic|jabra|in-ear|beats/.test(text)) return "headphones";
  if (/hdmi|displayport|monitor|display audio|high definition audio|nvidia|intel\(r\) display|\btv\b|lg |samsung|dell|benq|aoc|asus|acer|philips|hp \d/.test(text)) return "monitor";
  if (/lautsprecher|speaker|realtek|soundbar|boxen|logitech z|creative|sonos|audio/.test(text)) return "speaker";
  return "other";
}

/** "Lautsprecher (Realtek(R) Audio)" → { title: "Lautsprecher", detail: "Realtek(R) Audio" }. */
export function splitDeviceName(name: string): { title: string; detail: string | null } {
  const match = /^([^(]+?)\s*\((.+)\)\s*$/.exec(name.trim());
  return match ? { title: match[1]!.trim(), detail: match[2]!.trim() } : { title: name.trim() || "Ausgabegerät", detail: null };
}

const SAMPLE_OUTPUTS: OutputDevice[] = [
  { id: "s-speakers", name: "Lautsprecher (Realtek(R) Audio)", default: false },
  { id: "s-headset", name: "Kopfhörer (HyperX Cloud II)", default: true },
  { id: "s-monitor", name: "HP 32 (NVIDIA High Definition Audio)", default: false },
];
const OUTPUTS_KEY = ["dock", "outputs"];

function useOutputs(preview: boolean, open: boolean) {
  const query = useQuery({ queryKey: OUTPUTS_KEY, queryFn: () => callNative<OutputDevice[]>("media_outputs"), enabled: !preview && isDesktop(), refetchInterval: open ? 8000 : 30_000, retry: false });
  const client = useQueryClient();
  const [chosen, setChosen] = useState<{ id: string; at: number } | null>(null);
  const [failed, setFailed] = useState<string | null>(null);
  const base = preview ? SAMPLE_OUTPUTS : (query.data ?? []);
  // A switch made here shows at once (Windows' list may be a moment behind).
  const pending = chosen && Date.now() - chosen.at < 4000 && base.some((d) => d.id === chosen.id) ? chosen.id : null;
  const devices = pending ? base.map((d) => ({ ...d, default: d.id === pending })) : base;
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
  return { devices, loading: !preview && query.isLoading, choose, failed };
}

/** The volume: the dock's own reading, a change made here shown at once. */
function useVolume(preview: boolean) {
  const system = useDockSystem();
  const [mine, setMine] = useState<{ level?: number; muted?: boolean; at: number } | null>(null);
  const send = useLatestSender<{ level?: number; muted?: boolean }>((_, change) => callNative("media_volume_set", change));
  const fresh = mine && Date.now() - mine.at < 1500 ? mine : null;
  const volume = system?.volume ? { level: fresh?.level ?? system.volume.level, muted: fresh?.muted ?? system.volume.muted } : null;
  const change = (patch: { level?: number; muted?: boolean }) => {
    const next = { ...patch, ...(patch.level !== undefined ? { level: Math.min(1, Math.max(0, patch.level)) } : {}) };
    setMine((now) => ({ ...now, ...next, at: Date.now() }));
    if (!preview && isDesktop()) send("volume", next);
  };
  return { volume, change };
}

/** The next output after the one in use (round). */
export function nextDevice(devices: readonly OutputDevice[]): OutputDevice | null {
  if (devices.length < 2) return null;
  const at = devices.findIndex((d) => d.default);
  return devices[(at + 1) % devices.length] ?? null;
}

function AudioTile({ preview, size }: DockWidgetProps) {
  const { devices, choose } = useOutputs(preview, false);
  const { volume, change } = useVolume(preview);
  const current = devices.find((d) => d.default) ?? null;
  const Icon = volume?.muted ? VolumeX : KIND_ICONS[current ? deviceKind(current.name) : "other"];
  const name = current ? splitDeviceName(current.name) : null;
  const level = volume ? Math.round(volume.level * 100) : null;
  const onWheel = (event: WheelEvent) => {
    if (preview || !volume) return;
    event.stopPropagation();
    change({ level: volume.level + (event.deltaY < 0 ? 0.04 : -0.04), ...(volume.muted ? { muted: false } : {}) });
  };
  const next = nextDevice(devices);
  return (
    <TileBox className="nova-w-audio" tone={volume?.muted ? "idle" : undefined}>
      <span className="nova-w-fill" onWheel={onWheel}>
        <Ring value={volume && !volume.muted ? volume.level : 0} size={size === "s" ? 3.05 : 2.9} width={3.2}>
          <Icon size="1.15em" />
        </Ring>
        {size !== "s" && (
          <span className="nova-w-stack">
            <b className="nova-w-mid">{name?.title ?? "Kein Ausgang"}</b>
            <span className="nova-w-small">{level === null ? "–" : volume?.muted ? "stumm" : size === "l" && name?.detail ? `${level} % · ${name.detail}` : `${level} %`}</span>
          </span>
        )}
        {size === "l" && next && (
          <TileButton preview={preview} label={`Zu ${splitDeviceName(next.name).title} wechseln`} className="nova-w-audio-swap" onClick={() => choose(next.id)}>
            <ArrowLeftRight size="1em" />
          </TileButton>
        )}
      </span>
    </TileBox>
  );
}

function AudioCard({ preview }: DockWidgetProps) {
  const { devices, loading, choose, failed } = useOutputs(preview, true);
  const { volume, change } = useVolume(preview);
  const level = volume ? Math.round(volume.level * 100) : 0;
  return (
    <div className="nova-w-card nova-w-extra-card nova-w-audio-card">
      <CardHead icon={Volume2} title="Audioausgang">
        <button type="button" className="nova-w-link" onClick={() => openPage("sound", preview)}>
          Sound <ExternalLink size={11} />
        </button>
      </CardHead>
      {loading ? (
        <p className="nova-w-empty">Einen Moment …</p>
      ) : devices.length === 0 ? (
        <p className="nova-w-empty">Windows meldet gerade kein Ausgabegerät.</p>
      ) : (
        <ul className="nova-w-audio-list" aria-label="Ausgabegeräte">
          {devices.map((device) => {
            const { title, detail } = splitDeviceName(device.name);
            const Icon = KIND_ICONS[deviceKind(device.name)];
            return (
              <li key={device.id}>
                <button type="button" data-on={device.default || undefined} aria-pressed={device.default} onClick={() => !device.default && choose(device.id)}>
                  <span className="nova-w-audio-icon">
                    <Icon size={17} />
                  </span>
                  <span className="nova-w-stack">
                    <b>{title}</b>
                    {detail && <small>{detail}</small>}
                  </span>
                  {device.default && <Check size={15} className="nova-w-audio-check" />}
                </button>
              </li>
            );
          })}
        </ul>
      )}
      {failed && <p className="nova-w-foot nova-w-extra-error">{failed}</p>}
      {volume && (
        <div className="nova-w-audio-volume" data-muted={volume.muted || undefined}>
          <button type="button" className="nova-w-audio-mute" aria-label={volume.muted ? "Ton an" : "Stumm"} title={volume.muted ? "Ton an" : "Stumm"} onClick={() => change({ muted: !volume.muted })}>
            <VolumeLevel level={level / 100} muted={volume.muted} />
          </button>
          <input
            type="range"
            className="nova-w-extra-range"
            min={0}
            max={100}
            value={level}
            aria-label="Lautstärke"
            style={{ "--fill": `${volume.muted ? 0 : level}%` } as CSSProperties}
            onChange={(event) => change({ level: Number(event.target.value) / 100, ...(volume.muted ? { muted: false } : {}) })}
          />
          <b>{volume.muted ? "aus" : `${level} %`}</b>
        </div>
      )}
      <p className="nova-w-foot">Mausrad auf der Kachel stellt die Lautstärke; groß wechselt ⇄ das Gerät.</p>
    </div>
  );
}

export const audioOutWidget = defineWidget<Record<string, unknown>>({
  kind: "audioout",
  name: "Audioausgang",
  description: "Kopfhörer oder Lautsprecher mit einem Klick – dazu die Lautstärke per Mausrad.",
  category: "media",
  icon: Headphones,
  sizes: ["s", "m", "l"],
  defaultSize: "m",
  defaults: {},
  keywords: "sound ton ausgabe gerät kopfhörer headset lautsprecher boxen monitor hdmi wechseln umschalten lautstärke",
  cardWidth: 290,
  Tile: AudioTile,
  Card: AudioCard,
});

// ===========================================================================
// Helligkeit: external screens over DDC/CI
// ===========================================================================

export interface ScreenInfo {
  id: string;
  name: string;
  primary: boolean;
  width: number;
  height: number;
  level: number | null;
}

const GENERIC_SCREEN = /^(generic( pnp| non-pnp)? monitor|generischer( pnp)?-?monitor|standard ?monitor|default monitor)?$/i;

/** "HP 32 Display" stays; Windows' "Generic PnP Monitor" becomes "Bildschirm 2". */
export function screenName(screen: Pick<ScreenInfo, "name">, index: number): string {
  return GENERIC_SCREEN.test(screen.name.trim()) ? `Bildschirm ${index + 1}` : screen.name.trim();
}

const SAMPLE_SCREENS: ScreenInfo[] = [
  { id: "\\\\.\\DISPLAY1#0", name: "HP 32 Display", primary: true, width: 2560, height: 1440, level: 70 },
  { id: "\\\\.\\DISPLAY2#0", name: "Generic PnP Monitor", primary: false, width: 1920, height: 1080, level: 55 },
];
const SCREENS_KEY = ["dock", "screens"];
const BRIGHTNESS_PRESETS = [
  { value: 10, label: "Nacht" },
  { value: 35, label: "Abend" },
  { value: 70, label: "Tag" },
  { value: 100, label: "Voll" },
] as const;

interface BrightnessConfig {
  /** The screens follow the time of day. */
  auto: boolean;
  /** How bright by day and by night (%). */
  day: number;
  night: number;
  /** By when it is as bright as by day, and as dark as by night (full hours, the PC's clock). */
  morning: number;
  evening: number;
}
const BRIGHTNESS_DEFAULTS: BrightnessConfig = { auto: false, day: 80, night: 25, morning: 8, evening: 21 };
/** It gets brighter over this long before the morning, and darker over this long before the evening (hours). */
const RISE = 1.5;
const FALL = 3;
/** Smaller changes wait: the eye doesn't miss them, and a monitor isn't told something every minute. */
const AUTO_STEP = 3;

/** How bright (%) the screens are at this time of day: soft slopes, not steps. */
export function brightnessAt(at: Date, { day, night, morning, evening }: Omit<BrightnessConfig, "auto">): number {
  const hour = at.getHours() + at.getMinutes() / 60;
  const slope = (t: number) => t * t * (3 - 2 * t);
  const between = (from: number, to: number, t: number) => Math.round(from + (to - from) * slope(Math.min(1, Math.max(0, t))));
  if (hour < morning) return between(night, day, (hour - (morning - RISE)) / RISE);
  return between(day, night, (hour - (evening - FALL)) / FALL);
}

const percent = (value: number) => Math.round(Math.min(100, Math.max(0, value)));

/**
 * The brightness that follows the time of day. A screen turned by hand meanwhile stays that much
 * brighter or darker than the rest of the day asks for (`apart`), until it is switched on anew.
 */
function useAutoBrightness(id: string, config: BrightnessConfig, preview: boolean) {
  const [{ apart }, keep] = useWidgetData<{ apart: Record<string, number> }>(id, { apart: {} }, !preview, 400);
  const now = useNow(MINUTE, config.auto);
  const base = brightnessAt(new Date(now), config);
  /** Turned by hand: from now on this far from what the time of day says. */
  const byHand = (changes: Record<string, number>) => {
    if (config.auto) keep((kept) => ({ apart: { ...kept.apart, ...Object.fromEntries(Object.entries(changes).map(([screen, level]) => [screen, percent(level) - base])) } }));
  };
  return { base, apart, byHand, forget: () => keep({ apart: {} }) };
}

function useScreens(preview: boolean, open: boolean) {
  const query = useQuery({ queryKey: SCREENS_KEY, queryFn: () => callNative<ScreenInfo[]>("dock_extras_screens"), enabled: !preview && isDesktop(), staleTime: 20_000, refetchInterval: open ? 30_000 : 5 * 60_000, retry: false });
  const client = useQueryClient();
  const [mine, setMine] = useState<Record<string, { level: number; at: number }>>({});
  const [failed, setFailed] = useState<string | null>(null);
  const send = useLatestSender<number>((id, level) =>
    callNative<ScreenInfo[]>("dock_extras_brightness", { id, level }).then(
      (touched) => {
        setFailed(null);
        client.setQueryData<ScreenInfo[]>(SCREENS_KEY, (now) => now?.map((screen) => touched.find((t) => t.id === screen.id) ?? screen));
      },
      (error: unknown) => setFailed(errorText(error, "Der Bildschirm hat nicht geantwortet.")),
    ),
  );
  const base = preview ? SAMPLE_SCREENS : (query.data ?? []);
  const screens = base.map((screen) => {
    const own = mine[screen.id] ?? mine.all;
    return own && screen.level !== null && Date.now() - own.at < 3000 ? { ...screen, level: own.level } : screen;
  });
  const set = (id: string, level: number) => {
    const clean = Math.round(Math.min(100, Math.max(0, level)));
    setMine((now) => (id === "all" ? { all: { level: clean, at: Date.now() } } : { ...now, [id]: { level: clean, at: Date.now() } }));
    if (!preview && isDesktop()) send(id, clean);
  };
  return { screens, loading: !preview && query.isLoading, set, failed };
}

function BrightnessTile({ widget, preview, size, config }: DockWidgetProps<BrightnessConfig>) {
  const { screens, set } = useScreens(preview, false);
  const steerable = screens.filter((s) => s.level !== null);
  const { base, apart, byHand } = useAutoBrightness(widget.id, config, preview);
  // The tile does the work: it is always there, the card only while it is open.
  const read = useWidgetDataRead(widget.id);
  const told = useRef<Record<string, number>>({});
  const following = config.auto && read && !preview;
  const setRef = useRef(set);
  setRef.current = set;
  const wanted = following ? steerable.map((screen) => `${screen.id}\n${percent(base + (apart[screen.id] ?? 0))}`).join("\t") : "";
  useEffect(() => {
    if (!wanted) {
      told.current = {};
      return;
    }
    for (const entry of wanted.split("\t")) {
      const [screen = "", value] = entry.split("\n");
      const [level, last] = [Number(value), told.current[screen]];
      // The last bit of a slope counts too: by day and by night it is exactly what was chosen.
      const arrived = base === config.day || base === config.night;
      if (last !== undefined && (level === last || (Math.abs(level - last) < AUTO_STEP && !arrived))) continue;
      told.current[screen] = level;
      setRef.current(screen, level);
    }
  }, [wanted, base, config.day, config.night]);
  const lead = steerable.find((s) => s.primary) ?? steerable[0] ?? null;
  const level = lead?.level ?? null;
  const onWheel = (event: WheelEvent) => {
    if (preview || level === null) return;
    event.stopPropagation();
    // Every screen a step brighter or darker from where it is: screens set apart stay apart.
    const step = event.deltaY < 0 ? 5 : -5;
    byHand(Object.fromEntries(steerable.map((screen) => [screen.id, (screen.level ?? 0) + step])));
    for (const screen of steerable) set(screen.id, (screen.level ?? 0) + step);
  };
  const Icon = config.auto ? SunMoon : Sun;
  return (
    <TileBox className="nova-w-bright" tone={level === null ? "idle" : undefined}>
      <span className="nova-w-fill" onWheel={onWheel} style={{ "--lvl": (level ?? 40) / 100 } as CSSProperties}>
        {size === "l" && steerable.length > 1 ? (
          <span className="nova-w-bright-bars" aria-hidden>
            {steerable.slice(0, 3).map((screen, i) => (
              <span key={screen.id} className="nova-w-bright-bar" title={screenName(screen, i)}>
                <i style={{ height: `${screen.level}%` }} />
              </span>
            ))}
          </span>
        ) : (
          <Ring value={(level ?? 0) / 100} color="#fcd34d" size={size === "s" ? 3.05 : 2.9} width={3.2}>
            <Icon size="1.15em" className="nova-w-bright-sun" />
          </Ring>
        )}
        {size !== "s" && (
          <span className="nova-w-stack">
            <b className="nova-w-big">{level === null ? "–" : `${level} %`}</b>
            <span className="nova-w-small">{config.auto ? "Automatisch" : size === "l" && steerable.length > 1 ? `${steerable.length} Bildschirme` : "Helligkeit"}</span>
          </span>
        )}
      </span>
    </TileBox>
  );
}

function BrightnessCard({ widget, preview, config, setConfig }: DockWidgetProps<BrightnessConfig>) {
  const { screens, loading, set, failed } = useScreens(preview, true);
  const { base, byHand, forget } = useAutoBrightness(widget.id, config, preview);
  const steerable = screens.filter((s) => s.level !== null);
  const shared = steerable.length > 0 && steerable.every((s) => s.level === steerable[0]!.level) ? steerable[0]!.level : null;
  return (
    <div className="nova-w-card nova-w-extra-card nova-w-bright-card">
      <CardHead icon={Sun} title="Helligkeit">
        <button type="button" className="nova-w-link" onClick={() => openPage("display", preview)}>
          Anzeige <ExternalLink size={11} />
        </button>
      </CardHead>
      {loading ? (
        <p className="nova-w-empty">Ich frage deine Bildschirme …</p>
      ) : screens.length === 0 ? (
        <p className="nova-w-empty">Keine Bildschirme gefunden.</p>
      ) : (
        <>
          {steerable.length > 0 && (
            <button
              type="button"
              role="switch"
              aria-checked={config.auto}
              className="nova-w-bright-auto"
              onClick={() => {
                forget();
                setConfig({ auto: !config.auto });
              }}
            >
              <SunMoon size={18} />
              <span>
                <b>Automatisch</b>
                <small>{config.auto ? `Nach der Uhrzeit, jetzt ${base} %` : "Tagsüber hell, abends dunkler"}</small>
              </span>
              <i aria-hidden />
            </button>
          )}
          {steerable.length > 0 && config.auto && (
            <div className="nova-w-bright-plan">
              <Stepper label="Tag" value={config.day} min={30} max={100} step={5} format={(v) => `${v} %`} onChange={(day) => setConfig({ day, night: Math.min(config.night, day) })} />
              <Stepper label="Nacht" value={config.night} min={0} max={80} step={5} format={(v) => `${v} %`} onChange={(night) => setConfig({ night, day: Math.max(config.day, night) })} />
              <Stepper label="Hell ab" value={config.morning} min={4} max={12} format={(v) => `${v} Uhr`} onChange={(morning) => setConfig({ morning })} />
              <Stepper label="Dunkel ab" value={config.evening} min={16} max={23} format={(v) => `${v} Uhr`} onChange={(evening) => setConfig({ evening })} />
            </div>
          )}
          {steerable.length > 0 && !config.auto && (
            <Chips
              label="Für alle Bildschirme"
              value={BRIGHTNESS_PRESETS.find((p) => p.value === shared)?.value ?? null}
              options={BRIGHTNESS_PRESETS.map((p) => ({ value: p.value, label: p.label }))}
              onChange={(value) => set("all", value)}
            />
          )}
          <ul className="nova-w-bright-list">
            {screens.map((screen, i) => (
              <li key={screen.id} data-off={screen.level === null || undefined}>
                <div className="nova-w-bright-head">
                  <Monitor size={14} />
                  <b>{screenName(screen, i)}</b>
                  {screen.primary && <em>Haupt</em>}
                  <small>
                    {screen.width}×{screen.height}
                  </small>
                </div>
                {screen.level === null ? (
                  <p className="nova-w-empty">Spricht kein DDC/CI – ein Laptop-Bildschirm, oder DDC/CI ist im Monitormenü aus.</p>
                ) : (
                  <div className="nova-w-bright-row">
                    <SunDim size={15} />
                    <input type="range" className="nova-w-extra-range nova-w-bright-range" min={0} max={100} value={screen.level} aria-label={`Helligkeit ${screenName(screen, i)}`} style={{ "--fill": `${screen.level}%` } as CSSProperties} onChange={(event) => {
                        const level = Number(event.target.value);
                        byHand({ [screen.id]: level });
                        set(screen.id, level);
                      }} />
                    <Sun size={17} />
                    <b>{screen.level} %</b>
                  </div>
                )}
              </li>
            ))}
          </ul>
        </>
      )}
      {failed && <p className="nova-w-foot nova-w-extra-error">{failed}</p>}
      <p className="nova-w-foot">{config.auto ? "Stellst du von Hand nach, merkt sich NOVA den Unterschied." : "Direkt am Monitor über DDC/CI. Mausrad auf der Kachel: alle zugleich."}</p>
    </div>
  );
}

export const brightnessWidget = defineWidget<BrightnessConfig>({
  kind: "brightness",
  name: "Helligkeit",
  description: "Die Helligkeit deiner Monitore direkt aus dem Dock – einzeln, alle zugleich, per Mausrad oder automatisch nach der Uhrzeit.",
  category: "system",
  icon: Sun,
  sizes: ["s", "m", "l"],
  defaultSize: "s",
  defaults: BRIGHTNESS_DEFAULTS,
  keywords: "bildschirm monitor display helligkeit hell dunkel ddc nacht abend augen automatisch uhrzeit tageszeit",
  cardWidth: 300,
  Tile: BrightnessTile,
  Card: BrightnessCard,
});

// ===========================================================================
// Schnellaktionen: lock, sleep, screen off, the bin, restart and shut down
// ===========================================================================

export interface PcState {
  trashItems: number | null;
  trashBytes: number | null;
  reboot: string[];
  bootedAt: number;
  planned: { at: number; kind: "restart" | "shutdown" } | null;
}
type QuickAction = "lock" | "sleep" | "screenOff" | "emptyTrash" | "restart" | "shutdown";

/** "3 Tage 4 Std.", "5 Std. 12 Min.", "12 Min.". */
export function uptimeWords(ms: number): string {
  const minutes = Math.max(0, Math.floor(ms / MINUTE));
  const days = Math.floor(minutes / 1440);
  const hours = Math.floor((minutes % 1440) / 60);
  if (days > 0) return `${days} ${days === 1 ? "Tag" : "Tage"}${hours ? ` ${hours} Std.` : ""}`;
  if (hours > 0) return `${hours} Std.${minutes % 60 ? ` ${minutes % 60} Min.` : ""}`;
  return `${minutes} Min.`;
}

/** "980 Bytes", "12 KB", "340 MB", "1,2 GB". */
export function bytesWords(bytes: number): string {
  const units = ["Bytes", "KB", "MB", "GB", "TB"];
  let value = Math.max(0, bytes);
  let unit = 0;
  while (value >= 1000 && unit < units.length - 1) {
    value /= 1024;
    unit++;
  }
  return `${unit === 0 ? Math.round(value) : value.toLocaleString("de-DE", { maximumFractionDigits: value < 10 ? 1 : 0 })} ${units[unit]}`;
}

export function samplePc(now: number): PcState {
  return { trashItems: 23, trashBytes: 1.24 * 1024 ** 3, reboot: ["update"], bootedAt: now - 3 * DAY - 4 * HOUR, planned: null };
}

const PC_KEY = ["dock", "pc"];

function usePc(preview: boolean, open: boolean) {
  // The tile never shows the bin: it doesn't have Windows count every drive's bin each minute.
  const query = useQuery({ queryKey: PC_KEY, queryFn: () => callNative<PcState>("dock_extras_pc", { trash: open }), enabled: !preview && isDesktop(), refetchInterval: (q) => (q.state.data?.planned ? 2000 : open ? 8000 : 60_000), retry: false });
  return preview ? samplePc(Date.now()) : query.data;
}

const QUICK: readonly { id: QuickAction; label: string; icon: LucideIcon; tone?: "danger" }[] = [
  { id: "lock", label: "Sperren", icon: Lock },
  { id: "sleep", label: "Energie sparen", icon: Moon },
  { id: "screenOff", label: "Bildschirm aus", icon: MonitorOff },
  { id: "emptyTrash", label: "Papier\u00adkorb leeren", icon: Trash2 },
  { id: "restart", label: "Neustart", icon: RotateCw, tone: "danger" },
  { id: "shutdown", label: "Herunter\u00adfahren", icon: Power, tone: "danger" },
];

/** "0:27" until a planned restart. */
const countdown = (ms: number) => {
  const seconds = Math.max(0, Math.ceil(ms / 1000));
  return `${Math.floor(seconds / 60)}:${String(seconds % 60).padStart(2, "0")}`;
};

/** The second click counts only after this long: a double click (or a key held down) isn't a second thought. */
export const CONFIRM_PAUSE = 600;

function runQuick(action: QuickAction | "cancel" | "openTrash", sure = false): Promise<PcState> {
  return callNative<PcState>("dock_extras_power", { action, sure });
}

function QuickTile({ preview, size }: DockWidgetProps) {
  const pc = usePc(preview, false);
  const planned = pc?.planned ?? null;
  const now = useNow(planned ? 1000 : 60_000);
  const left = planned ? planned.at - now : 0;
  const due = (pc?.reboot.length ?? 0) > 0;
  // Words that fit: a mid-sized tile has room for about nine letters in bold.
  const compact = size === "m";
  const up = pc ? uptimeWords(now - pc.bootedAt) : null;
  const title = planned && left > 0 ? (planned.kind === "restart" ? "Neustart" : "Aus") : due ? (compact ? "Neustart" : "Neustart fällig") : up ? "PC läuft" : "Aktionen";
  const line = planned && left > 0 ? `in ${countdown(left)}` : due ? (compact ? "fällig" : `läuft ${up}`) : (up ?? "Sperren & mehr");
  return (
    <TileBox className="nova-w-quick">
      {planned && left > 0 ? (
        <Ring value={left / 30_000} color="#f87171" size={size === "s" ? 3.05 : 2.9} width={3.2}>
          <b className="nova-w-num nova-w-num-small">{Math.ceil(left / 1000)}</b>
        </Ring>
      ) : (
        <span className="nova-w-quick-glyph" data-due={due || undefined}>
          <Power size="1.25em" strokeWidth={2.3} />
          {due && <i aria-hidden />}
        </span>
      )}
      {size !== "s" && (
        <span className="nova-w-stack">
          <b className="nova-w-mid">{title}</b>
          <span className="nova-w-small">{line}</span>
        </span>
      )}
      {size === "l" && !planned && (
        <TileButton preview={preview} label="Sperren" className="nova-w-quick-lock" onClick={() => void runQuick("lock").catch(() => {})}>
          <Lock size="1em" />
        </TileButton>
      )}
    </TileBox>
  );
}

function QuickCard({ preview, closeCard }: DockWidgetProps) {
  const pc = usePc(preview, true);
  const client = useQueryClient();
  const planned = pc?.planned ?? null;
  const now = useNow(planned ? 1000 : 30_000);
  const [armed, setArmed] = useState<QuickAction | null>(null);
  const armedAt = useRef(0);
  const [busy, setBusy] = useState<string | null>(null);
  const [failed, setFailed] = useState<string | null>(null);
  // The second click has a few seconds; then the button is safe again.
  useEffect(() => {
    if (!armed) return;
    const timer = setTimeout(() => setArmed(null), 4000);
    return () => clearTimeout(timer);
  }, [armed]);
  const run = (action: QuickAction | "cancel" | "openTrash", sure = false) => {
    if (preview || !isDesktop()) return;
    setFailed(null);
    setArmed(null);
    // Leaving the desk: the card goes first.
    if (action === "lock" || action === "sleep" || action === "screenOff") closeCard();
    setBusy(action);
    runQuick(action, sure).then(
      (next) => client.setQueryData(PC_KEY, next),
      (error: unknown) => setFailed(errorText(error, "Das hat nicht geklappt.")),
    ).finally(() => setBusy(null));
  };
  const press = (action: QuickAction) => {
    if (action === "restart" || action === "shutdown") {
      if (armed !== action) {
        armedAt.current = Date.now();
        setArmed(action);
        return;
      }
      if (Date.now() - armedAt.current < CONFIRM_PAUSE) return;
      run(action, true);
      return;
    }
    run(action);
  };
  const empty = pc?.trashItems === 0;
  const left = planned ? planned.at - now : 0;
  return (
    <div className="nova-w-card nova-w-extra-card nova-w-quick-card">
      <CardHead icon={Zap} title="Schnellaktionen">
        {pc && <span className="nova-w-quick-up" title="Seit dem letzten Start (Herunterfahren mit Schnellstart zählt nicht)">läuft {uptimeWords(now - pc.bootedAt)}</span>}
      </CardHead>
      {planned && left > 0 && (
        <div className="nova-w-quick-banner" data-tone="planned">
          <span className="nova-w-stack">
            <b>
              {planned.kind === "restart" ? "Neustart" : "Herunterfahren"} in {countdown(left)}
            </b>
            <small>Speicher schnell noch, was offen ist.</small>
          </span>
          <button type="button" className="nova-w-quick-cancel" onClick={() => run("cancel")}>
            Abbrechen
          </button>
        </div>
      )}
      {!planned && pc && pc.reboot.length > 0 && (
        <div className="nova-w-quick-banner" data-tone="due">
          <span className="nova-w-stack">
            <b>Windows wartet auf einen Neustart</b>
            <small>{pc.reboot.includes("update") ? "Ein Update wird erst danach fertig." : "Eine Änderung an Windows wird erst danach fertig."}</small>
          </span>
          <button type="button" className="nova-w-link" onClick={() => openPage("updates", preview)}>
            Update <ExternalLink size={11} />
          </button>
        </div>
      )}
      <div className="nova-w-quick-grid">
        {QUICK.map((action) => {
          const sure = armed === action.id;
          const disabled = (action.id === "emptyTrash" && empty) || ((action.id === "restart" || action.id === "shutdown") && planned !== null && left > 0) || busy === action.id;
          return (
            <button type="button" key={action.id} className="nova-w-quick-action" data-tone={action.tone} data-armed={sure || undefined} disabled={disabled} onClick={() => press(action.id)}>
              <span className="nova-w-quick-icon">
                <action.icon size={19} />
              </span>
              <b>{sure ? "Sicher? Nochmal" : action.label}</b>
              {action.id === "emptyTrash" && <small>{pc?.trashItems ? `${pc.trashItems} · ${bytesWords(pc.trashBytes ?? 0)}` : pc?.trashItems === 0 ? "schon leer" : "Windows fragt"}</small>}
            </button>
          );
        })}
      </div>
      {failed && <p className="nova-w-foot nova-w-extra-error">{failed}</p>}
      <p className="nova-w-foot">Neustart und Herunterfahren brauchen zwei Klicks und warten noch 30 Sekunden – so lange kannst du abbrechen.</p>
    </div>
  );
}

export const quickWidget = defineWidget<Record<string, unknown>>({
  kind: "quick",
  name: "Schnellaktionen",
  description: "Sperren, Energie sparen, Bildschirm aus, Papierkorb leeren – und Neustart nur mit zweitem Klick.",
  category: "system",
  icon: Power,
  sizes: ["s", "m", "l"],
  defaultSize: "s",
  defaults: {},
  keywords: "sperren lock energie sparen ruhezustand standby bildschirm aus papierkorb neustart herunterfahren ausschalten update laufzeit",
  cardWidth: 300,
  Tile: QuickTile,
  Card: QuickCard,
});
