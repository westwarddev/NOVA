import { useQuery, useQueryClient } from "@tanstack/react-query";
import { Check, Clapperboard, Lock, Monitor, Moon, Sun, SunDim, type LucideIcon } from "lucide-react";
import { useEffect, useRef, useState, type CSSProperties } from "react";
import { callNative, isDesktop } from "@/lib/native";
import { CardHead, Ring, Stepper, TileBox } from "../../kit";
import { defineWidget, type DockWidgetProps } from "../../types";
import { screenName, TileButton, useLatestSender, type ScreenInfo } from "../extra";
import "./screens-lockbtn.css";

// Two widgets of the pack: Bildschirme (every monitor, with brightness scenes Tag, Film, Nacht)
// and Sperren (one big button that locks Windows). Rust does the work (dock/extras.rs); a
// picture (`preview`) shows sample data and calls nothing.

const errorText = (error: unknown, fallback: string) => (error instanceof Error && error.message ? error.message : typeof error === "string" && error ? error : fallback);

// ===========================================================================
// Bildschirme
// ===========================================================================

type SceneId = "day" | "film" | "night";
interface ScreensConfig {
  day: number;
  film: number;
  night: number;
}

const SCENES: readonly { id: SceneId; label: string; icon: LucideIcon; color: string }[] = [
  { id: "day", label: "Tag", icon: Sun, color: "#fcd34d" },
  { id: "film", label: "Film", icon: Clapperboard, color: "#c4b5fd" },
  { id: "night", label: "Nacht", icon: Moon, color: "#93c5fd" },
];

const SCREENS_DEFAULTS: ScreensConfig = { day: 80, film: 35, night: 10 };
const SCREENS_KEY = ["dock", "screens"];
const SAMPLE_SCREENS: ScreenInfo[] = [
  { id: "\\\\.\\DISPLAY1#0", name: "HP 32 Display", primary: true, width: 2560, height: 1440, level: 80 },
  { id: "\\\\.\\DISPLAY2#0", name: "Generic PnP Monitor", primary: false, width: 1920, height: 1080, level: 80 },
];

function levelOf(config: Partial<ScreensConfig>, id: SceneId): number {
  const value = config[id];
  return typeof value === "number" && Number.isFinite(value) ? Math.min(100, Math.max(0, Math.round(value))) : SCREENS_DEFAULTS[id];
}

/** The scene all steerable screens sit at (within a few percent), if any. */
export function sceneNow(levels: readonly number[], config: Partial<ScreensConfig>): SceneId | null {
  if (levels.length === 0) return null;
  return SCENES.find((scene) => levels.every((level) => Math.abs(level - levelOf(config, scene.id)) <= 3))?.id ?? null;
}

function useScreens(preview: boolean, open: boolean) {
  const live = !preview && isDesktop();
  const query = useQuery({ queryKey: SCREENS_KEY, queryFn: () => callNative<ScreenInfo[]>("dock_extras_screens"), enabled: live, staleTime: 20_000, refetchInterval: open ? 30_000 : 5 * 60_000, retry: false });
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
  // What was just set shows at once, for a moment, until the screen has answered.
  const screens = base.map((screen) => {
    const own = mine[screen.id] ?? mine.all;
    return own && screen.level !== null && Date.now() - own.at < 3000 ? { ...screen, level: own.level } : screen;
  });
  const set = (id: string, level: number) => {
    const clean = Math.round(Math.min(100, Math.max(0, level)));
    setMine((now) => (id === "all" ? { all: { level: clean, at: Date.now() } } : { ...now, [id]: { level: clean, at: Date.now() } }));
    if (live) send(id, clean);
  };
  return { screens, loading: live && query.isLoading, set, failed };
}

function ScreensTile({ preview, size, config }: DockWidgetProps<Partial<ScreensConfig>>) {
  const { screens, set } = useScreens(preview, false);
  const steerable = screens.filter((s) => s.level !== null);
  const levels = steerable.map((s) => s.level ?? 0);
  const active = sceneNow(levels, config);
  const scene = SCENES.find((s) => s.id === active) ?? null;
  const average = levels.length ? Math.round(levels.reduce((sum, v) => sum + v, 0) / levels.length) : null;
  const Icon = scene?.icon ?? Monitor;
  const color = scene?.color ?? "#fcd34d";
  const count = screens.length;
  const title = scene ? scene.label : size === "m" ? "Monitore" : "Bildschirme";
  const line = steerable.length === 0 ? (count === 0 ? "keine gefunden" : "nicht steuerbar") : `${count} ${count === 1 ? "Monitor" : "Monitore"}${average !== null ? ` · ${average} %` : ""}`;
  return (
    <TileBox className="pk-screens-lockbtn-tile" tone={steerable.length === 0 && !preview ? "idle" : undefined} style={{ "--pk-scene": color } as CSSProperties}>
      <span className="nova-w-fill">
        <Ring value={(average ?? 0) / 100} color={color} size={size === "s" ? 3.05 : 2.9} width={3.2}>
          <Icon size="1.15em" className="pk-screens-lockbtn-glyph" />
        </Ring>
        {size !== "s" && (
          <span className="nova-w-stack">
            <b className="nova-w-mid">{title}</b>
            <span className="nova-w-small">{line}</span>
          </span>
        )}
        {size === "l" && steerable.length > 0 && (
          <span className="pk-screens-lockbtn-minis">
            {SCENES.map((s) => (
              <TileButton key={s.id} preview={preview} label={`${s.label} (${levelOf(config, s.id)} %)`} className="pk-screens-lockbtn-mini" style={{ "--pk-scene": s.color } as CSSProperties} onClick={() => set("all", levelOf(config, s.id))}>
                <s.icon size="1em" />
              </TileButton>
            ))}
          </span>
        )}
      </span>
    </TileBox>
  );
}

function ScreensCard({ preview, config, setConfig }: DockWidgetProps<Partial<ScreensConfig>>) {
  const { screens, loading, set, failed } = useScreens(preview, true);
  const steerable = screens.filter((s) => s.level !== null);
  const active = sceneNow(
    steerable.map((s) => s.level ?? 0),
    config,
  );
  return (
    <div className="nova-w-card pk-screens-lockbtn-card">
      <CardHead icon={Monitor} title="Bildschirme">
        {screens.length > 0 && <span>{screens.length}</span>}
      </CardHead>
      {loading ? (
        <p className="nova-w-empty">Ich frage deine Bildschirme …</p>
      ) : screens.length === 0 ? (
        <p className="nova-w-empty">Keine Bildschirme gefunden.</p>
      ) : (
        <>
          <div className="pk-screens-lockbtn-scenes" role="group" aria-label="Szene für alle Bildschirme">
            {SCENES.map((scene) => (
              <button type="button" key={scene.id} className="pk-screens-lockbtn-scene" data-on={active === scene.id || undefined} disabled={steerable.length === 0} style={{ "--pk-scene": scene.color } as CSSProperties} onClick={() => set("all", levelOf(config, scene.id))}>
                <span className="pk-screens-lockbtn-scene-icon">
                  <scene.icon size={18} />
                </span>
                <b>{scene.label}</b>
                <small>{levelOf(config, scene.id)} %</small>
              </button>
            ))}
          </div>
          <ul className="pk-screens-lockbtn-list">
            {screens.map((screen, i) => (
              <li key={screen.id}>
                <div className="pk-screens-lockbtn-head">
                  <Monitor size={14} />
                  <b>{screenName(screen, i)}</b>
                  <small>
                    {screen.width}×{screen.height}
                  </small>
                </div>
                {screen.level === null ? (
                  <p className="nova-w-empty">Spricht kein DDC/CI – ein Laptop-Bildschirm, oder DDC/CI ist im Monitormenü aus.</p>
                ) : (
                  <div className="pk-screens-lockbtn-row">
                    <input type="range" className="nova-w-extra-range pk-screens-lockbtn-range" min={0} max={100} value={screen.level} aria-label={`Helligkeit ${screenName(screen, i)}`} style={{ "--fill": `${screen.level}%` } as CSSProperties} onChange={(event) => set(screen.id, Number(event.target.value))} />
                    <b>{screen.level} %</b>
                  </div>
                )}
              </li>
            ))}
          </ul>
          <div className="pk-screens-lockbtn-tune">
            <h4>
              <SunDim size={11} style={{ verticalAlign: "-1px" }} /> Szenen anpassen
            </h4>
            {SCENES.map((scene) => (
              <Stepper key={scene.id} label={scene.label} value={levelOf(config, scene.id)} min={0} max={100} step={5} format={(v) => `${v} %`} onChange={(value) => setConfig(scene.id === "day" ? { day: value } : scene.id === "film" ? { film: value } : { night: value })} />
            ))}
          </div>
        </>
      )}
      {failed && <p className="nova-w-foot pk-screens-lockbtn-error">{failed}</p>}
      <p className="nova-w-foot">Direkt am Monitor über DDC/CI. Eine Szene stellt alle Bildschirme zugleich ein.</p>
    </div>
  );
}

export const screensWidget = defineWidget<Partial<ScreensConfig>>({
  kind: "screens",
  name: "Bildschirme",
  description: "Alle Monitore auf einen Blick – mit Helligkeits-Szenen für Tag, Film und Nacht.",
  category: "system",
  icon: Monitor,
  sizes: ["s", "m", "l"],
  defaultSize: "m",
  defaults: SCREENS_DEFAULTS,
  keywords: "bildschirme monitore monitor display helligkeit szene tag film kino nacht dunkel hell augen ddc",
  cardWidth: 310,
  Tile: ScreensTile,
  Card: ScreensCard,
});

// ===========================================================================
// Sperren
// ===========================================================================

function LockTile({ preview, size }: DockWidgetProps) {
  const [state, setState] = useState<"idle" | "done" | "failed">("idle");
  const [problem, setProblem] = useState<string | null>(null);
  const timer = useRef<ReturnType<typeof setTimeout> | null>(null);
  useEffect(
    () => () => {
      if (timer.current) clearTimeout(timer.current);
    },
    [],
  );
  const lock = () => {
    if (preview || !isDesktop()) return;
    callNative("dock_extras_power", { action: "lock", sure: false }).then(
      () => {
        setProblem(null);
        setState("done");
      },
      (error: unknown) => {
        setProblem(errorText(error, "Das hat nicht geklappt."));
        setState("failed");
      },
    );
    if (timer.current) clearTimeout(timer.current);
    timer.current = setTimeout(() => setState("idle"), 2500);
  };
  const Glyph = state === "done" ? Check : Lock;
  const disc = (
    <span className="pk-screens-lockbtn-disc" data-done={state === "done" || undefined} data-failed={state === "failed" || undefined}>
      <Glyph size="1.3em" strokeWidth={2.3} />
    </span>
  );
  const title = state === "done" ? "Gesperrt" : state === "failed" ? "Fehler" : "Sperren";
  const line = state === "failed" ? (problem ?? "nicht gesperrt") : size === "l" ? "Windows sperren" : "Windows";
  const label = state === "failed" && problem ? `Sperren: ${problem}` : "Windows sperren";
  const body = (
    <>
      {disc}
      {size !== "s" && (
        <span className="pk-screens-lockbtn-text">
          <b className="nova-w-mid">{title}</b>
          <span className="nova-w-small">{line}</span>
        </span>
      )}
    </>
  );
  return (
    <TileBox className="pk-screens-lockbtn-lock">
      {preview ? (
        <span className="pk-screens-lockbtn-big">{body}</span>
      ) : (
        <button type="button" className="pk-screens-lockbtn-big" aria-label={label} title={label} onClick={lock}>
          {body}
        </button>
      )}
    </TileBox>
  );
}

export const lockbtnWidget = defineWidget<Record<string, unknown>>({
  kind: "lockbtn",
  name: "Sperren",
  description: "Ein großer Knopf: ein Klick sperrt Windows, wenn du vom Platz weggehst.",
  category: "system",
  icon: Lock,
  sizes: ["s", "m", "l"],
  defaultSize: "s",
  defaults: {},
  keywords: "sperren lock sperrbildschirm windows l abmelden weggehen sicherheit schloss pause",
  Tile: LockTile,
});
