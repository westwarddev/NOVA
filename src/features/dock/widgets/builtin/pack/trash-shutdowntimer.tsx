import { useQuery, useQueryClient } from "@tanstack/react-query";
import { FolderOpen, Power, PowerOff, RotateCw, Timer, Trash2 } from "lucide-react";
import { useEffect, useRef, useState } from "react";
import { callNative, isDesktop } from "@/lib/native";
import { CardHead, Btn, Chips, Ring, Stepper, TileBox } from "../../kit";
import { useNow, formatSpan } from "../../runtime";
import { defineWidget, type DockWidgetProps } from "../../types";
import { bytesWords, CONFIRM_PAUSE, MINUTE, TileButton } from "../extra";
import "./trash-shutdowntimer.css";

// Papierkorb: how much is in the bin, emptying it (second click, Windows asks again).
// Abschalt-Timer: shut down or restart in X minutes. Windows' own countdown (dock_extras_power)
// is fixed at 30 seconds, so the minutes run here (kept in the settings, so they survive a
// restart of the dock); when they are up the widget asks Windows for the 30 seconds, which
// "Abbrechen" can still call off. A picture (`preview`) shows sample data and calls nothing.

interface PcState {
  trashItems: number | null;
  trashBytes: number | null;
  reboot: string[];
  bootedAt: number;
  planned: { at: number; kind: "restart" | "shutdown" } | null;
}

const errorText = (error: unknown, fallback: string) => (error instanceof Error && error.message ? error.message : typeof error === "string" && error ? error : fallback);

const SAMPLE_PC: PcState = { trashItems: 23, trashBytes: 1.24 * 1024 ** 3, reboot: [], bootedAt: 0, planned: null };

/** A two-step button: the first click arms it, the second (after a short pause, within a few seconds) runs it. */
function useConfirm() {
  const [armed, setArmed] = useState(false);
  const armedAt = useRef(0);
  useEffect(() => {
    if (!armed) return;
    const timer = setTimeout(() => setArmed(false), 4000);
    return () => clearTimeout(timer);
  }, [armed]);
  const click = (run: () => void) => {
    if (!armed) {
      armedAt.current = Date.now();
      setArmed(true);
      return;
    }
    if (Date.now() - armedAt.current < CONFIRM_PAUSE) return;
    setArmed(false);
    run();
  };
  return { armed, click, reset: () => setArmed(false) };
}

// ===========================================================================
// Papierkorb
// ===========================================================================

const TRASH_KEY = ["dock", "pk-trash"];

function useTrash(preview: boolean, open: boolean) {
  const query = useQuery({
    queryKey: TRASH_KEY,
    queryFn: () => callNative<PcState>("dock_extras_pc", { trash: true }),
    enabled: !preview && isDesktop(),
    refetchInterval: open ? 8000 : 30_000,
    retry: false,
  });
  return preview ? SAMPLE_PC : query.data;
}

function TrashTile({ preview, size, vertical }: DockWidgetProps) {
  const pc = useTrash(preview, false);
  const items = pc?.trashItems ?? null;
  const full = items !== null && items > 0;
  const line = items === null ? "Windows zählt" : full ? `${items} · ${bytesWords(pc?.trashBytes ?? 0)}` : "leer";
  const open = () => void callNative("dock_extras_power", { action: "openTrash", sure: false }).catch(() => {});
  return (
    <TileBox className="pk-trash-shutdowntimer-tile">
      <span className="pk-trash-shutdowntimer-glyph" data-full={full || undefined}>
        <Trash2 size="1.25em" strokeWidth={2.2} />
        {full && size === "s" && <i className="pk-trash-shutdowntimer-count">{items > 99 ? "99+" : items}</i>}
      </span>
      {size !== "s" && !vertical && (
        <span className="nova-w-stack">
          <b className="nova-w-mid">Papierkorb</b>
          <span className="nova-w-small">{line}</span>
        </span>
      )}
      {size === "l" && !vertical && (
        <TileButton preview={preview} label="Papierkorb öffnen" className="pk-trash-shutdowntimer-open" onClick={open}>
          <FolderOpen size="1em" />
        </TileButton>
      )}
    </TileBox>
  );
}

function TrashCard({ preview, closeCard }: DockWidgetProps) {
  const pc = useTrash(preview, true);
  const client = useQueryClient();
  const confirm = useConfirm();
  const [busy, setBusy] = useState(false);
  const [failed, setFailed] = useState<string | null>(null);
  const items = pc?.trashItems ?? null;
  const full = items !== null && items > 0;
  const run = (action: "emptyTrash" | "openTrash") => {
    if (preview || !isDesktop()) return;
    setFailed(null);
    setBusy(true);
    callNative<PcState>("dock_extras_power", { action, sure: false })
      .then(
        (next) => {
          client.setQueryData(TRASH_KEY, next);
          if (action === "openTrash") closeCard();
        },
        (error: unknown) => setFailed(errorText(error, "Das hat nicht geklappt.")),
      )
      .finally(() => setBusy(false));
  };
  return (
    <div className="nova-w-card pk-trash-shutdowntimer-card" data-tone="trash">
      <CardHead icon={Trash2} title="Papierkorb" />
      <div className="pk-trash-shutdowntimer-hero">
        <span className="pk-trash-shutdowntimer-bin" data-full={full || undefined}>
          <Trash2 size={26} strokeWidth={2} />
        </span>
        <span className="nova-w-stack">
          <b>{items === null ? "…" : full ? `${items} ${items === 1 ? "Datei" : "Dateien"}` : "Alles leer"}</b>
          <small>{full ? `${bytesWords(pc?.trashBytes ?? 0)} belegt` : items === null ? "Windows zählt noch." : "Nichts zum Wegräumen."}</small>
        </span>
      </div>
      <div className="pk-trash-shutdowntimer-row">
        <Btn onClick={() => run("openTrash")} disabled={busy}>
          <FolderOpen size={14} /> Öffnen
        </Btn>
        <Btn
          tone={confirm.armed ? "danger" : "plain"}
          disabled={busy || !full}
          onClick={() => confirm.click(() => run("emptyTrash"))}
        >
          <Trash2 size={14} /> {confirm.armed ? "Sicher? Nochmal" : "Leeren"}
        </Btn>
      </div>
      {failed && <p className="nova-w-foot pk-trash-shutdowntimer-error">{failed}</p>}
      <p className="nova-w-foot">Leeren braucht zwei Klicks, danach fragt Windows noch einmal.</p>
    </div>
  );
}

export const trashWidget = defineWidget<Record<string, unknown>>({
  kind: "trash",
  name: "Papierkorb",
  description: "Wie viel im Papierkorb liegt – und leeren mit zweitem Klick.",
  category: "system",
  icon: Trash2,
  sizes: ["s", "m", "l"],
  defaultSize: "s",
  defaults: {},
  keywords: "papierkorb müll trash recycle bin leeren löschen aufräumen speicher platz dateien",
  cardWidth: 290,
  Tile: TrashTile,
  Card: TrashCard,
});

// ===========================================================================
// Abschalt-Timer
// ===========================================================================

type PowerKind = "shutdown" | "restart";

interface TimerConfig {
  action: PowerKind;
  minutes: number;
  /** When it goes off (Unix ms); null while nothing runs. */
  endsAt: number | null;
  startedAt: number | null;
}

const TIMER_DEFAULTS: TimerConfig = { action: "shutdown", minutes: 30, endsAt: null, startedAt: null };
const TIMER_KEY = ["dock", "pk-shutdowntimer"];
const PRESETS = [15, 30, 60, 90, 120] as const;
const ACTIONS: readonly { value: PowerKind; label: string }[] = [
  { value: "shutdown", label: "Herunterfahren" },
  { value: "restart", label: "Neustart" },
];

const actionName = (action: PowerKind) => (action === "restart" ? "Neustart" : "Herunterfahren");

function minutesWords(minutes: number): string {
  if (minutes < 60) return `${minutes} Min.`;
  const hours = Math.floor(minutes / 60);
  return minutes % 60 ? `${hours} Std. ${minutes % 60} Min.` : `${hours} Std.`;
}

const clockWords = (at: number) => new Date(at).toLocaleTimeString("de-DE", { hour: "2-digit", minute: "2-digit" });

/** Normalised settings (a saved file may hold anything). */
function readTimer(config: Partial<TimerConfig>): TimerConfig {
  const action: PowerKind = config.action === "restart" ? "restart" : "shutdown";
  const minutes = typeof config.minutes === "number" && Number.isFinite(config.minutes) ? Math.min(720, Math.max(1, Math.round(config.minutes))) : 30;
  const endsAt = typeof config.endsAt === "number" && Number.isFinite(config.endsAt) ? config.endsAt : null;
  const startedAt = typeof config.startedAt === "number" && Number.isFinite(config.startedAt) ? config.startedAt : null;
  return { action, minutes, endsAt, startedAt };
}

/** What Windows already has planned (its own 30 seconds, from here or from NOVA's assistant). */
function usePlanned(preview: boolean) {
  const query = useQuery({
    queryKey: TIMER_KEY,
    queryFn: () => callNative<PcState>("dock_extras_pc", { trash: false }),
    enabled: !preview && isDesktop(),
    refetchInterval: (q) => (q.state.data?.planned ? 2000 : 60_000),
    retry: false,
  });
  return preview ? null : (query.data?.planned ?? null);
}

function TimerTile({ config, setConfig, size, vertical, preview }: DockWidgetProps<TimerConfig>) {
  const timer = readTimer(config);
  const client = useQueryClient();
  const planned = usePlanned(preview);
  // The picture shows a timer that has run for a while; nothing ticks there.
  const sampleEnd = useRef(Date.now() + 42 * MINUTE);
  const endsAt = preview ? sampleEnd.current : timer.endsAt;
  const startedAt = preview ? sampleEnd.current - 60 * MINUTE : timer.startedAt;
  const running = endsAt !== null;
  const now = useNow(1000, !preview && (running || planned !== null));
  const fired = useRef<number | null>(null);
  // Time is up: ask Windows for its 30 seconds. A timer found long past (the dock was off) is dropped instead.
  const { action } = timer;
  useEffect(() => {
    if (preview || timer.endsAt === null || now < timer.endsAt || fired.current === timer.endsAt) return;
    fired.current = timer.endsAt;
    const late = now > timer.endsAt + 2 * MINUTE;
    setConfig({ endsAt: null, startedAt: null });
    if (late || !isDesktop()) return;
    callNative<PcState>("dock_extras_power", { action, sure: true }).then(
      (next) => client.setQueryData(TIMER_KEY, next),
      () => {},
    );
  }, [now, timer.endsAt, action, preview, setConfig, client]);

  const left = endsAt !== null ? Math.max(0, endsAt - now) : 0;
  const total = endsAt !== null && startedAt !== null ? Math.max(1, endsAt - startedAt) : 1;
  const windowsLeft = planned ? Math.max(0, planned.at - now) : 0;
  const counting = planned !== null && windowsLeft > 0;
  const name = actionName(counting ? planned.kind : timer.action);
  const tone = counting ? planned.kind : timer.action;
  const inner = counting ? String(Math.ceil(windowsLeft / 1000)) : left < MINUTE ? String(Math.ceil(left / 1000)) : String(Math.ceil(left / MINUTE));
  const line = counting ? `in ${formatSpan(windowsLeft)}` : running ? `in ${formatSpan(left)}` : "nicht geplant";
  return (
    <TileBox className="pk-trash-shutdowntimer-tile">
      {running || counting ? (
        <Ring value={counting ? windowsLeft / 30_000 : left / total} color={tone === "restart" ? "#fbbf24" : "#f87171"} size={size === "s" ? 3.05 : 2.9} width={3.2}>
          <b className="nova-w-num nova-w-num-small">{inner}</b>
        </Ring>
      ) : (
        <span className="pk-trash-shutdowntimer-glyph">
          <Timer size="1.25em" strokeWidth={2.2} />
        </span>
      )}
      {size !== "s" && !vertical && (
        <span className="nova-w-stack">
          <b className="nova-w-mid">{running || counting ? name : "Abschalt-Timer"}</b>
          <span className="nova-w-small">{size === "l" && running && !counting && endsAt !== null ? `${line} · ${clockWords(endsAt)}` : line}</span>
        </span>
      )}
    </TileBox>
  );
}

function TimerCard({ config, setConfig, preview }: DockWidgetProps<TimerConfig>) {
  const timer = readTimer(config);
  const client = useQueryClient();
  const planned = usePlanned(preview);
  const confirm = useConfirm();
  const [failed, setFailed] = useState<string | null>(null);
  const sampleEnd = useRef(Date.now() + 42 * MINUTE);
  const running = timer.endsAt !== null;
  const now = useNow(1000, !preview && (running || planned !== null));
  const left = timer.endsAt !== null ? Math.max(0, timer.endsAt - now) : 0;
  const windowsLeft = planned ? Math.max(0, planned.at - now) : 0;
  const counting = planned !== null && windowsLeft > 0;
  const total = timer.endsAt !== null && timer.startedAt !== null ? Math.max(1, timer.endsAt - timer.startedAt) : 1;
  const canPower = isDesktop() || preview;

  const start = () => {
    if (preview) return;
    const at = Date.now();
    setFailed(null);
    setConfig({ endsAt: at + timer.minutes * MINUTE, startedAt: at });
  };
  const stop = () => {
    if (preview) return;
    setConfig({ endsAt: null, startedAt: null });
  };
  const extend = (minutes: number) => {
    if (preview || timer.endsAt === null) return;
    setConfig({ endsAt: timer.endsAt + minutes * MINUTE });
  };
  const cancelWindows = () => {
    if (preview || !isDesktop()) return;
    setFailed(null);
    callNative<PcState>("dock_extras_power", { action: "cancel", sure: false }).then(
      (next) => client.setQueryData(TIMER_KEY, next),
      (error: unknown) => setFailed(errorText(error, "Das hat nicht geklappt.")),
    );
  };

  const shownEnd = preview ? sampleEnd.current : timer.endsAt;
  const tone = counting ? planned.kind : timer.action;
  return (
    <div className="nova-w-card pk-trash-shutdowntimer-card" data-tone={tone}>
      <CardHead icon={Timer} title="Abschalt-Timer" />
      {counting && (
        <div className="pk-trash-shutdowntimer-banner">
          <span className="nova-w-stack">
            <b>
              {actionName(planned.kind)} in {formatSpan(windowsLeft)}
            </b>
            <small>Speicher schnell noch, was offen ist.</small>
          </span>
          <Btn onClick={cancelWindows}>Abbrechen</Btn>
        </div>
      )}
      {(running || preview) && !counting ? (
        <>
          <div className="pk-trash-shutdowntimer-hero">
            <Ring value={preview ? 0.7 : left / total} size={4.6} width={3.2} color={tone === "restart" ? "#fbbf24" : "#f87171"}>
              {tone === "restart" ? <RotateCw size={20} /> : <Power size={20} />}
            </Ring>
            <span className="nova-w-stack">
              <b>{preview ? "42:00" : formatSpan(left)}</b>
              <small>
                {actionName(timer.action)}
                {shownEnd !== null ? ` um ${clockWords(shownEnd)}` : ""}
              </small>
            </span>
          </div>
          <div className="pk-trash-shutdowntimer-row">
            <Btn onClick={() => extend(5)}>+5 Min.</Btn>
            <Btn onClick={() => extend(15)}>+15 Min.</Btn>
            <Btn tone="danger" onClick={stop}>
              <PowerOff size={14} /> Abbrechen
            </Btn>
          </div>
        </>
      ) : (
        !counting && (
          <>
            <div>
              <p className="pk-trash-shutdowntimer-label">Was soll passieren?</p>
              <Chips label="Aktion" value={timer.action} options={ACTIONS} onChange={(value) => setConfig({ action: value })} />
            </div>
            <div>
              <p className="pk-trash-shutdowntimer-label">In wie vielen Minuten?</p>
              <Chips label="Dauer" value={timer.minutes} options={PRESETS.map((minutes) => ({ value: minutes, label: minutes < 60 ? `${minutes}` : minutesWords(minutes) }))} onChange={(value) => setConfig({ minutes: value })} />
            </div>
            <Stepper label="Dauer" value={timer.minutes} min={1} max={720} step={5} format={minutesWords} onChange={(value) => setConfig({ minutes: value })} />
            <Btn tone={confirm.armed ? "danger" : "primary"} wide onClick={() => confirm.click(start)}>
              {confirm.armed ? "Sicher? Nochmal" : `${actionName(timer.action)} in ${minutesWords(timer.minutes)}`}
            </Btn>
          </>
        )
      )}
      {failed && <p className="nova-w-foot pk-trash-shutdowntimer-error">{failed}</p>}
      <p className="nova-w-foot">
        {canPower
          ? "Wenn die Zeit um ist, wartet Windows noch 30 Sekunden – so lange kannst du abbrechen. Der Timer läuft, solange NOVA läuft."
          : "Hier ist der Timer nur eine Erinnerung – abgeschaltet wird nichts."}
      </p>
    </div>
  );
}

export const shutdownTimerWidget = defineWidget<TimerConfig>({
  kind: "shutdowntimer",
  name: "Abschalt-Timer",
  description: "Plane Herunterfahren oder Neustart in X Minuten – und brich ab, wenn du doch noch bleibst.",
  category: "time",
  icon: Timer,
  sizes: ["s", "m", "l"],
  defaultSize: "s",
  defaults: TIMER_DEFAULTS,
  keywords: "abschalten herunterfahren neustart timer schlafen einschlafen später pc aus ausschalten shutdown restart countdown",
  cardWidth: 300,
  Tile: TimerTile,
  Card: TimerCard,
});
