import { useQuery, useQueryClient } from "@tanstack/react-query";
import { Monitor, MonitorUp, Moon, MoonStar, Sun } from "lucide-react";
import { useCallback, useEffect, useRef, useState, type CSSProperties } from "react";
import { callNative, isDesktop } from "@/lib/native";
import { CardHead, Chips, TileBox } from "../../kit";
import { defineWidget, type DockWidgetProps } from "../../types";
import { TileButton, useLatestSender, type ScreenInfo, screenName } from "../extra";
import "./showdesk-nightmode.css";

// Desktop zeigen: one button, Windows' own "show desktop" (the next click brings the windows back).
// Abendmodus: one click dims every screen that answers over DDC/CI to an evening value and the
// next click puts each back to where it was. Rust does the work (dock.rs, dock/extras.rs); a
// picture (`preview`) shows sample data and calls nothing.

// ===========================================================================
// Desktop zeigen
// ===========================================================================

function ShowDeskTile({ preview, size }: DockWidgetProps) {
  const [flash, setFlash] = useState(false);
  const timer = useRef<ReturnType<typeof setTimeout> | null>(null);
  useEffect(
    () => () => {
      if (timer.current) clearTimeout(timer.current);
    },
    [],
  );
  const press = () => {
    if (preview || !isDesktop()) return;
    void callNative<void>("dock_show_desktop").catch(() => {});
    setFlash(true);
    if (timer.current) clearTimeout(timer.current);
    timer.current = setTimeout(() => setFlash(false), 420);
  };
  return (
    <TileBox className="pk-showdesk-nightmode-desk">
      <TileButton preview={preview} label="Desktop zeigen oder Fenster zurückholen" className="pk-showdesk-nightmode-hit" onClick={press}>
        <span className="pk-showdesk-nightmode-glyph" data-flash={flash || undefined}>
          {flash ? <MonitorUp size="1.3em" strokeWidth={2.2} /> : <Monitor size="1.3em" strokeWidth={2.2} />}
        </span>
        {size !== "s" && (
          <span className="nova-w-stack">
            <b className="nova-w-mid">Desktop</b>
            <span className="nova-w-small">zeigen</span>
          </span>
        )}
      </TileButton>
    </TileBox>
  );
}

export const showDeskWidget = defineWidget<Record<string, unknown>>({
  kind: "showdesk",
  name: "Desktop zeigen",
  description: "Alle Fenster auf einen Klick zur Seite – der nächste Klick holt sie zurück.",
  category: "system",
  icon: Monitor,
  sizes: ["s", "m"],
  defaultSize: "s",
  defaults: {},
  keywords: "desktop zeigen anzeigen fenster minimieren verstecken aufräumen windows d schreibtisch",
  Tile: ShowDeskTile,
});

// ===========================================================================
// Abendmodus
// ===========================================================================

interface NightConfig {
  /** The evening brightness (%). */
  level: number;
  on: boolean;
  /** What each screen showed before the evening (by its id), to put it back. */
  saved: Record<string, number>;
}

const NIGHT_MIN = 5;
const NIGHT_MAX = 80;
const FALLBACK_DAY = 70;
const SCREENS_KEY = ["dock", "screens"];
const NIGHT_PRESETS = [
  { value: 15, label: "15 %" },
  { value: 25, label: "25 %" },
  { value: 35, label: "35 %" },
  { value: 50, label: "50 %" },
] as const;

const SAMPLE_SCREENS: ScreenInfo[] = [
  { id: "sample-1", name: "HP 32 Display", primary: true, width: 2560, height: 1440, level: 25 },
  { id: "sample-2", name: "Generic PnP Monitor", primary: false, width: 1920, height: 1080, level: 25 },
];
const SAMPLE_SAVED: Record<string, number> = { "sample-1": 70, "sample-2": 55 };

const clampLevel = (value: number) => Math.round(Math.min(NIGHT_MAX, Math.max(NIGHT_MIN, Number.isFinite(value) ? value : 30)));
const errorText = (error: unknown, fallback: string) => (error instanceof Error && error.message ? error.message : typeof error === "string" && error ? error : fallback);

function useNight({ preview, open, config, setConfig }: { preview: boolean; open: boolean; config: NightConfig; setConfig: (patch: Partial<NightConfig>) => void }) {
  const client = useQueryClient();
  const live = !preview && isDesktop();
  const query = useQuery({ queryKey: SCREENS_KEY, queryFn: () => callNative<ScreenInfo[]>("dock_extras_screens"), enabled: live, staleTime: 20_000, refetchInterval: open ? 30_000 : 5 * 60_000, retry: false });
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const level = clampLevel(config.level);
  const saved = preview ? SAMPLE_SAVED : (config.saved ?? {});
  const screens = preview ? SAMPLE_SCREENS : (query.data ?? []);
  const steerable = screens.filter((s) => s.level !== null);
  // Switched on by us and the screens still sit near the evening value (someone turning them up by hand ends it).
  const active = preview ? true : config.on && (steerable.length === 0 || steerable.every((s) => (s.level ?? 0) <= level + 5));

  const merge = useCallback(
    (touched: ScreenInfo[]) => client.setQueryData<ScreenInfo[]>(SCREENS_KEY, (now) => now?.map((screen) => touched.find((t) => t.id === screen.id) ?? screen)),
    [client],
  );
  const send = useLatestSender<number>((id, value) =>
    callNative<ScreenInfo[]>("dock_extras_brightness", { id, level: value }).then(merge, (e: unknown) => setError(errorText(e, "Der Bildschirm hat nicht geantwortet."))),
  );

  const toggle = async () => {
    if (busy || !live) return;
    setBusy(true);
    setError(null);
    try {
      const fresh = (await callNative<ScreenInfo[]>("dock_extras_screens")).filter((s) => s.level !== null);
      if (fresh.length === 0) {
        setError("Kein Monitor lässt sich über DDC/CI dimmen.");
        return;
      }
      const wasActive = active;
      const nextSaved: Record<string, number> = {};
      let done = 0;
      for (const screen of fresh) {
        const current = screen.level ?? FALLBACK_DAY;
        let target: number;
        if (wasActive) {
          const before = saved[screen.id];
          if (before === undefined) continue;
          target = before;
        } else {
          nextSaved[screen.id] = current;
          target = Math.min(current, level);
        }
        try {
          merge(await callNative<ScreenInfo[]>("dock_extras_brightness", { id: screen.id, level: target }));
          done += 1;
        } catch (e) {
          setError(errorText(e, "Ein Bildschirm hat nicht geantwortet."));
        }
      }
      if (wasActive) setConfig({ on: false, saved: {} });
      else if (done > 0) setConfig({ on: true, saved: nextSaved });
    } catch (e) {
      setError(errorText(e, "Ich erreiche deine Bildschirme nicht."));
    } finally {
      setBusy(false);
    }
  };

  /** A new evening value; while the evening is on, the screens follow it. */
  const setLevel = (value: number) => {
    const next = clampLevel(value);
    setConfig({ level: next });
    if (!active || !live) return;
    for (const screen of steerable) send(screen.id, Math.min(saved[screen.id] ?? screen.level ?? next, next));
  };

  return { screens, steerable, active, busy, error, level, saved, loading: live && query.isLoading, toggle, setLevel };
}

function NightTile({ preview, size, config, setConfig }: DockWidgetProps<NightConfig>) {
  const { steerable, active, busy, level, toggle } = useNight({ preview, open: false, config, setConfig });
  const lead = steerable.find((s) => s.primary) ?? steerable[0] ?? null;
  const shown = active ? (lead?.level ?? level) : (lead?.level ?? null);
  const title = active ? "Abend an" : "Abendmodus";
  const line = active ? `${shown ?? level} %${size === "l" && steerable.length > 1 ? ` · ${steerable.length} Monitore` : ""}` : size === "l" ? `Dimmt auf ${level} %` : `auf ${level} %`;
  return (
    <TileBox className="pk-showdesk-nightmode-night" style={{ "--on": active ? 1 : 0 } as CSSProperties} tone={active ? undefined : "idle"}>
      <TileButton preview={preview} label={active ? "Abendmodus aus: Helligkeit zurück" : `Abendmodus an: dimmt auf ${level} %`} className="pk-showdesk-nightmode-moon" onClick={() => void toggle()}>
        <span data-on={active || undefined} data-busy={busy || undefined} style={{ display: "contents" }}>
          {active ? <MoonStar size="1.25em" strokeWidth={2.2} /> : <Moon size="1.25em" strokeWidth={2.2} />}
        </span>
      </TileButton>
      {size !== "s" && (
        <span className="nova-w-stack">
          <b className="nova-w-mid">{title}</b>
          <span className="nova-w-small">{line}</span>
        </span>
      )}
    </TileBox>
  );
}

function NightCard({ preview, config, setConfig }: DockWidgetProps<NightConfig>) {
  const { screens, steerable, active, busy, error, level, saved, loading, toggle, setLevel } = useNight({ preview, open: true, config, setConfig });
  return (
    <div className="nova-w-card pk-showdesk-nightmode-card">
      <CardHead icon={MoonStar} title="Abendmodus" />
      <button type="button" className="pk-showdesk-nightmode-switch" data-on={active || undefined} aria-pressed={active} disabled={busy || (!preview && steerable.length === 0 && !loading && !active)} onClick={() => void toggle()}>
        <span className="pk-showdesk-nightmode-switch-icon">{active ? <MoonStar size={17} /> : <Moon size={17} />}</span>
        <span>
          <b>{active ? "Abendmodus ist an" : "Abendmodus aus"}</b>
          <small>{busy ? "Ich stelle die Monitore …" : active ? "Ein Klick und die Helligkeit ist zurück" : `Dimmt alle Monitore auf ${level} %`}</small>
        </span>
        <span className="pk-showdesk-nightmode-pill" aria-hidden />
      </button>
      <div className="pk-showdesk-nightmode-level">
        <div className="pk-showdesk-nightmode-level-head">
          <span>Abendhelligkeit</span>
          <b>{level} %</b>
        </div>
        <div className="pk-showdesk-nightmode-row">
          <Moon size={14} />
          <input type="range" className="nova-w-extra-range" min={NIGHT_MIN} max={NIGHT_MAX} value={level} aria-label="Abendhelligkeit" style={{ "--fill": `${((level - NIGHT_MIN) / (NIGHT_MAX - NIGHT_MIN)) * 100}%` } as CSSProperties} onChange={(event) => setLevel(Number(event.target.value))} />
          <Sun size={15} />
        </div>
        <Chips label="Abendhelligkeit wählen" value={NIGHT_PRESETS.find((p) => p.value === level)?.value ?? null} options={NIGHT_PRESETS} onChange={setLevel} />
      </div>
      {loading ? (
        <p className="nova-w-empty">Ich frage deine Bildschirme …</p>
      ) : screens.length === 0 ? (
        <p className="nova-w-empty">Keine Bildschirme gefunden.</p>
      ) : (
        <ul className="pk-showdesk-nightmode-list">
          {screens.map((screen, i) => (
            <li key={screen.id}>
              <Monitor size={13} />
              <span>{screenName(screen, i)}</span>
              {screen.level === null ? (
                <em>kein DDC/CI</em>
              ) : (
                <>
                  {active && saved[screen.id] !== undefined && <em>vorher {saved[screen.id]} %</em>}
                  <b>{screen.level} %</b>
                </>
              )}
            </li>
          ))}
        </ul>
      )}
      {error && <p className="nova-w-foot pk-showdesk-nightmode-error">{error}</p>}
      <p className="nova-w-foot">Direkt am Monitor über DDC/CI. Der Mond auf der Kachel schaltet um.</p>
    </div>
  );
}

export const nightModeWidget = defineWidget<NightConfig>({
  kind: "nightmode",
  name: "Abendmodus",
  description: "Ein Klick dimmt alle Monitore auf deinen Abendwert, der nächste stellt sie zurück.",
  category: "well",
  icon: MoonStar,
  sizes: ["s", "m", "l"],
  defaultSize: "s",
  defaults: { level: 30, on: false, saved: {} },
  keywords: "abend nacht dimmen dunkel helligkeit monitor bildschirm augen schlafen nachtmodus ddc",
  cardWidth: 300,
  Tile: NightTile,
  Card: NightCard,
});
