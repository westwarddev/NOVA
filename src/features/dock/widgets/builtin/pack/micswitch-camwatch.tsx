import { useQuery, useQueryClient } from "@tanstack/react-query";
import { Camera, CameraOff, Mic, MicOff, ShieldCheck } from "lucide-react";
import { useState, type CSSProperties } from "react";
import { callNative, isDesktop } from "@/lib/native";
import { CardHead, TileBox } from "../../kit";
import { useNow } from "../../runtime";
import { defineWidget, type DockWidgetProps } from "../../types";
import { agoWords, HOUR, inUse, isNova, MINUTE, samplePrivacy, sensorAppName, sinceWords, TileButton, type PrivacyState, type SensorUse } from "../extra";
import "./micswitch-camwatch.css";

// Mikrofon-Schalter and Kamera-Wächter: both read Windows' own record of who uses the microphone
// and the camera (dock_extras_privacy, shared with the Privatsphäre widget's cache) and the first
// one flips the default microphone's mute (dock_extras_mic). A picture (`preview`) shows sample
// data and calls nothing; nothing here moves on its own in a tile.

const PRIVACY_KEY = ["dock", "privacy"];
const MIC_COLOR = "#fb7185";
const CAM_COLOR = "#fb923c";

const errorText = (error: unknown, fallback: string) => (error instanceof Error && error.message ? error.message : typeof error === "string" && error ? error : fallback);

/** Windows' record, every few seconds (a little more often while the card is open). */
function usePrivacy(preview: boolean, open: boolean): PrivacyState | undefined {
  const query = useQuery({ queryKey: PRIVACY_KEY, queryFn: () => callNative<PrivacyState>("dock_extras_privacy"), enabled: !preview && isDesktop(), refetchInterval: open ? 2500 : 5000, retry: false });
  return preview ? samplePrivacy(Date.now()) : query.data;
}

/** The default microphone's mute: one call, its answer is the new state. */
function useMicMute(preview: boolean) {
  const client = useQueryClient();
  const [failed, setFailed] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const set = (muted: boolean) => {
    if (preview || !isDesktop() || busy) return;
    setFailed(null);
    setBusy(true);
    callNative<PrivacyState>("dock_extras_mic", { muted }).then(
      (next) => {
        client.setQueryData(PRIVACY_KEY, next);
        setBusy(false);
      },
      (error: unknown) => {
        setFailed(errorText(error, "Das Mikrofon ließ sich nicht umschalten."));
        setBusy(false);
      },
    );
  };
  return { set, failed, busy };
}

/** Apps (not NOVA's wake word) that use the sensor right now. */
const liveApps = (state: PrivacyState | undefined, sensor: SensorUse["sensor"]) => inUse(state?.uses ?? []).filter((use) => use.sensor === sensor && !isNova(use));

const appLine = (apps: readonly SensorUse[]) => {
  const first = apps[0];
  if (!first) return "";
  const name = sensorAppName(first.name, first.packaged);
  return apps.length > 1 ? `${name} + ${apps.length - 1}` : name;
};

// ===========================================================================
// Mikrofon-Schalter
// ===========================================================================

function MicTile({ preview, size }: DockWidgetProps) {
  const state = usePrivacy(preview, false);
  const { set } = useMicMute(preview);
  const known = state?.micMuted !== null && state?.micMuted !== undefined;
  const muted = state?.micMuted === true;
  const hearing = liveApps(state, "mic");
  const mood = !known ? "none" : muted ? "muted" : hearing.length ? "live" : "on";
  const title = !state ? "Mikrofon" : !known ? "Kein Mikro" : muted ? "Stumm" : "Mikro an";
  const line = !known ? "nichts gefunden" : muted ? "niemand hört dich" : hearing.length ? `${appLine(hearing)} hört zu` : "niemand hört zu";
  const Icon = muted ? MicOff : Mic;
  return (
    <TileBox className="pk-micswitch-camwatch-tile" tone={mood === "on" || mood === "none" ? "idle" : undefined}>
      <TileButton preview={preview} label={!known ? "Kein Mikrofon" : muted ? "Mikrofon wieder an" : "Mikrofon stumm"} className="pk-micswitch-camwatch-knob" style={{ "--c": MIC_COLOR } as CSSProperties} onClick={() => known && set(!muted)}>
        <span className="pk-micswitch-camwatch-glyph" data-mood={mood}>
          <Icon size="1.3em" strokeWidth={2.2} />
          {mood === "live" && <i className="pk-micswitch-camwatch-badge" aria-hidden />}
        </span>
      </TileButton>
      {size !== "s" && (
        <span className="nova-w-stack">
          <b className="nova-w-mid">{title}</b>
          <span className="nova-w-small pk-micswitch-camwatch-left">{line}</span>
        </span>
      )}
    </TileBox>
  );
}

function MicCard({ preview }: DockWidgetProps) {
  const state = usePrivacy(preview, true);
  const { set, failed, busy } = useMicMute(preview);
  const now = useNow(30_000);
  if (!state) {
    return (
      <div className="nova-w-card pk-micswitch-camwatch-card">
        <CardHead icon={Mic} title="Mikrofon-Schalter" />
        <p className="nova-w-empty">Ich schaue nach deinem Mikrofon …</p>
      </div>
    );
  }
  const known = state.micMuted !== null;
  const muted = state.micMuted === true;
  const hearing = inUse(state.uses).filter((use) => use.sensor === "mic");
  const Icon = muted ? MicOff : Mic;
  return (
    <div className="nova-w-card pk-micswitch-camwatch-card">
      <CardHead icon={Mic} title="Mikrofon-Schalter" />
      <div className="pk-micswitch-camwatch-hero" style={{ "--c": MIC_COLOR } as CSSProperties}>
        <button type="button" className="pk-micswitch-camwatch-big" data-muted={muted || undefined} disabled={!known || busy} aria-pressed={muted} aria-label={muted ? "Mikrofon wieder an" : "Mikrofon stumm"} onClick={() => set(!muted)}>
          <Icon size={34} strokeWidth={2} />
        </button>
        <b className="pk-micswitch-camwatch-title">{!known ? "Kein Mikrofon gefunden" : muted ? "Stumm für alle Apps" : "Mikrofon ist an"}</b>
        <small className="pk-micswitch-camwatch-sub">{!known ? "Schließ eins an, dann kannst du es hier schalten." : muted ? "Klick, und dich hört wieder jeder." : (state.micName ?? "dein Standard-Mikrofon")}</small>
      </div>
      {failed && <p className="nova-w-foot pk-micswitch-camwatch-error">{failed}</p>}
      <section className="pk-micswitch-camwatch-section">
        <h4>Gerade am Mikrofon</h4>
        {hearing.length ? (
          <ul className="pk-micswitch-camwatch-list">
            {hearing.slice(0, 4).map((use) => (
              <UseRow key={`${use.sensor}-${use.name}`} use={use} now={now} color={MIC_COLOR} />
            ))}
          </ul>
        ) : (
          <p className="nova-w-empty">Gerade hört keine App zu.</p>
        )}
      </section>
      <p className="nova-w-foot">Das Stummschalten gilt für das ganze Windows, nicht nur für eine App.</p>
    </div>
  );
}

function UseRow({ use, now, color }: { use: SensorUse; now: number; color: string }) {
  const self = isNova(use);
  return (
    <li className="pk-micswitch-camwatch-row" data-live={use.inUse || undefined} data-self={self || undefined} style={{ "--c": color } as CSSProperties}>
      <i aria-hidden />
      <span className="pk-micswitch-camwatch-name">{sensorAppName(use.name, use.packaged)}</span>
      <small>{use.inUse ? (self ? "Weckwort" : sinceWords(use.last, now)) : agoWords(use.last, now)}</small>
    </li>
  );
}

export const micswitchWidget = defineWidget<Record<string, unknown>>({
  kind: "micswitch",
  name: "Mikrofon-Schalter",
  description: "Ein großer Knopf, der dein Mikrofon für alle Apps stumm schaltet – und zeigt, wer gerade zuhört.",
  category: "system",
  icon: Mic,
  sizes: ["s", "m", "l"],
  defaultSize: "s",
  defaults: {},
  keywords: "mikrofon mikro stumm stummschalten mute unmute push to talk meeting call discord teams zoom mithören",
  cardWidth: 280,
  Tile: MicTile,
  Card: MicCard,
});

// ===========================================================================
// Kamera-Wächter
// ===========================================================================

/** The preview's camera: one app is filming, so the picture shows the alert, too. */
function sampleCam(now: number): PrivacyState {
  const base = samplePrivacy(now);
  return {
    ...base,
    uses: [
      { sensor: "cam", name: "Zoom", packaged: false, inUse: true, last: now - 12 * MINUTE },
      { sensor: "cam", name: "MSTeams", packaged: true, inUse: false, last: now - 2 * HOUR },
      { sensor: "cam", name: "WindowsCamera", packaged: true, inUse: false, last: now - 30 * HOUR },
      ...base.uses.filter((use) => use.sensor !== "cam"),
    ],
  };
}

function useCam(preview: boolean, open: boolean) {
  const state = usePrivacy(preview, open);
  const data = preview ? sampleCam(Date.now()) : state;
  const cams = (data?.uses ?? []).filter((use) => use.sensor === "cam");
  const live = cams.filter((use) => use.inUse).sort((a, b) => b.last - a.last);
  const past = cams.filter((use) => !use.inUse).sort((a, b) => b.last - a.last);
  return { ready: Boolean(data), live, past };
}

function CamTile({ preview, size }: DockWidgetProps) {
  const { ready, live, past } = useCam(preview, false);
  const lead = live[0];
  const last = past[0];
  const mood = lead ? "alert" : "calm";
  const Icon = lead ? Camera : CameraOff;
  const title = lead ? sensorAppName(lead.name, lead.packaged) : ready ? "Kamera frei" : "Kamera";
  const line = lead ? (live.length > 1 ? `+ ${live.length - 1} weitere filmen` : "filmt gerade") : last ? `zuletzt ${agoWords(last.last, Date.now())}` : "noch nie genutzt";
  return (
    <TileBox className="pk-micswitch-camwatch-tile" tone={lead ? undefined : "idle"}>
      <span className="pk-micswitch-camwatch-glyph" data-mood={mood} data-cam="" style={{ "--c": CAM_COLOR } as CSSProperties}>
        <Icon size="1.3em" strokeWidth={2.2} />
      </span>
      {size !== "s" && (
        <span className="nova-w-stack">
          <b className="nova-w-mid">{title}</b>
          <span className="nova-w-small pk-micswitch-camwatch-left">{line}</span>
        </span>
      )}
    </TileBox>
  );
}

function CamCard({ preview }: DockWidgetProps) {
  const { ready, live, past } = useCam(preview, true);
  const now = useNow(30_000);
  if (!ready) {
    return (
      <div className="nova-w-card pk-micswitch-camwatch-card">
        <CardHead icon={Camera} title="Kamera-Wächter" />
        <p className="nova-w-empty">Ich schaue nach, wer filmt …</p>
      </div>
    );
  }
  const lead = live[0];
  const Icon = lead ? Camera : ShieldCheck;
  return (
    <div className="nova-w-card pk-micswitch-camwatch-card">
      <CardHead icon={Camera} title="Kamera-Wächter" />
      <div className="pk-micswitch-camwatch-hero" style={{ "--c": CAM_COLOR } as CSSProperties}>
        <span className="pk-micswitch-camwatch-big" data-cam="" data-alert={lead ? "" : undefined}>
          <Icon size={34} strokeWidth={2} />
        </span>
        <b className="pk-micswitch-camwatch-title">{lead ? (live.length > 1 ? `${live.length} Apps nutzen die Kamera` : `${sensorAppName(lead.name, lead.packaged)} filmt`) : "Die Kamera ist frei"}</b>
        <small className="pk-micswitch-camwatch-sub">{lead ? sinceWords(lead.last, now) : "Gerade greift keine App darauf zu."}</small>
      </div>
      {live.length > 1 && (
        <section className="pk-micswitch-camwatch-section">
          <h4>Gerade aktiv</h4>
          <ul className="pk-micswitch-camwatch-list">
            {live.slice(0, 4).map((use) => (
              <UseRow key={use.name} use={use} now={now} color={CAM_COLOR} />
            ))}
          </ul>
        </section>
      )}
      <section className="pk-micswitch-camwatch-section">
        <h4>Zuletzt genutzt</h4>
        {past.length ? (
          <ul className="pk-micswitch-camwatch-list">
            {past.slice(0, 4).map((use) => (
              <UseRow key={use.name} use={use} now={now} color={CAM_COLOR} />
            ))}
          </ul>
        ) : (
          <p className="nova-w-empty">Noch keine App hat die Kamera genutzt.</p>
        )}
      </section>
      <p className="nova-w-foot">Aus Windows' eigenem Protokoll – bleibt auf deinem PC.</p>
    </div>
  );
}

export const camwatchWidget = defineWidget<Record<string, unknown>>({
  kind: "camwatch",
  name: "Kamera-Wächter",
  description: "Zeigt sofort, ob und welche App gerade deine Kamera benutzt – und wer sie zuletzt hatte.",
  category: "system",
  icon: Camera,
  sizes: ["s", "m", "l"],
  defaultSize: "s",
  defaults: {},
  keywords: "kamera webcam wächter filmt aufnahme privatsphäre datenschutz spion zugriff licht",
  cardWidth: 280,
  Tile: CamTile,
  Card: CamCard,
});
