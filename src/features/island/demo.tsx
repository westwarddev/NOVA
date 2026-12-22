// Development only (vite dev, island.html?demo=<state>): NOVA's island without the desktop
// app, with made-up moments, to look at every state and its motion. Never in a build.

import { type CSSProperties, useEffect, useMemo, useRef, useState } from "react";
import { readable } from "@/features/nova-assistant/panel/readable";
import type { IslandAssistant, IslandResult } from "./assistant";
import { IDLE_ASSISTANT } from "./assistant";
import { EMPTY_DATA, type IslandActions, type IslandData, type IslandLive } from "./data";
import { useDemoLevel } from "./hooks";
import { IslandView } from "./IslandView";
import { useNovaPresence } from "./nova";
import { sceneById } from "./scenes";
import { DEFAULT_ISLAND_PREFS, type IslandPrefs, type IslandTheme } from "./types";

const HEARD = "Wie wird das Wetter morgen in Berlin, und brauche ich einen Schirm?";
const REPLY = "Morgen wird es in Berlin wechselhaft: am Vormittag Regen, ab dem Nachmittag trocken bei 14 Grad. Nimm den Schirm lieber mit.";

/** How long the "wake" moment waits before NOVA wakes (?delay=ms), so pictures can catch it. */
const WAKE_AT = Number(new URLSearchParams(typeof window === "undefined" ? "" : window.location.search).get("delay")) || 700;

/** Stands in for a screenshot. */
const PICTURE = `data:image/svg+xml,${encodeURIComponent('<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 640 360" width="640" height="360"><rect width="640" height="360" fill="#35507f"/><rect x="60" y="46" width="430" height="250" rx="10" fill="#171a21"/><rect x="90" y="80" width="200" height="14" rx="7" fill="#cbd5e1"/><rect x="90" y="112" width="340" height="10" rx="5" fill="#4b5568"/><rect x="90" y="134" width="300" height="10" rx="5" fill="#4b5568"/><circle cx="520" cy="250" r="58" fill="#a855f7"/><rect y="342" width="640" height="18" fill="#0c0e13"/></svg>')}`;

/** Longer than the island can grow, with everything a reply can have in it. */
const LONG_REPLY = `Für ein Wochenende in Wien würde ich es so machen:

- **Samstag:** Vormittags ins [Kunsthistorische Museum](https://www.khm.at/besuchen/), danach durch den Burggarten zum Naschmarkt. Dort gibt es mittags alles von Falafel bis Käsekrainer.
- **Abends:** Ein Platz im Café Sperl, und wenn es klar ist, die Aussicht vom Haus des Meeres.
- **Sonntag:** Schönbrunn früh um neun, bevor die Busse kommen. Der Park kostet nichts.

Die Öffis kaufst du am besten als 48-Stunden-Karte, das lohnt sich ab fünf Fahrten. Mehr steht bei https://www.wien.info/de/reiseinfos und auf der Seite der Wiener Linien.

Soll ich dir daraus eine Liste machen?`;

/** "result-…": what can come of a reply. */
const RESULTS: Record<string, { reply: string; result: IslandResult }> = {
  link: { reply: "Das ist die Seite vom Deutschen Wetterdienst für Berlin.", result: { kind: "link", url: "https://www.dwd.de/DE/wetter/berlin_brandenburg", title: "Wetter und Klima: Berlin und Brandenburg" } },
  document: { reply: "Deine Einkaufsliste ist fertig, mit zwölf Sachen.", result: { kind: "document", name: "Einkaufsliste Samstag.docx", folder: "Dokumente", path: "C:/Users/Alex/Documents/Einkaufsliste Samstag.docx" } },
  videos: {
    reply: "Läuft. Zwei weitere passen auch.",
    result: {
      kind: "videos",
      playing: true,
      items: [
        { title: "lofi hip hop radio – beats to relax/study to", channel: "Lofi Girl", url: "https://www.youtube.com/watch?v=a" },
        { title: "Jazz für einen ruhigen Abend, zwei Stunden ohne Unterbrechung", channel: "Café Musik", url: "https://www.youtube.com/watch?v=b" },
        { title: "Regen am Fenster", channel: "Naturklänge", url: "https://www.youtube.com/watch?v=c" },
      ],
    },
  },
  screenshot: { reply: "Da ist ein Editor offen, und unten läuft ein Build ohne Fehler.", result: { kind: "screenshot", label: "Bildschirm 1", picture: PICTURE } },
  folders: { reply: "Ich habe dazu leider nichts gefunden.", result: { kind: "finderHint" } },
};

type DemoState = `result-${"link" | "document" | "videos" | "screenshot" | "folders"}` | "reply-long" | "reply-long-said" | "reply-long-timer" | "confirm-mail" | "opening" | "greeting" | "waiting" | "followup" | "said" | "offer" | "loading" | "loading-closed" | "problem-settings" | "idle" | "tuck" | "listening" | "thinking" | "speaking" | "confirm" | "confirm-high" | "confirm-picture" | "result-timer" | "result-files" | "problem" | "typing" | "wake" | "done" | "flow" | "live";

const PARAMS = new URLSearchParams(typeof window === "undefined" ? "" : window.location.search);
/** ?edge=0: the floating island instead of the one hanging from the edge. */
const EDGE = PARAMS.get("edge") !== "0";
/** ?page=light: a bright window under the island, like a browser. */
const LIGHT_PAGE = PARAMS.get("page") === "light";
/** "tuck": in and out of the edge, this long each (ms). */
const TUCK_EVERY = Number(PARAMS.get("every")) || 1800;
/** ?music=1: a song plays as well, with a made-up level. */
const MUSIC = PARAMS.get("music") === "1";
/** ?tip=1: the first-time tip under the pill; ?flash=call|notice: the lit lip. */
const TIP = PARAMS.get("tip") === "1";
/** ?live=1: NOVA Live is on, whatever the moment. */
const LIVE = PARAMS.get("live") === "1";
const FLASH = PARAMS.get("flash") === "call" || PARAMS.get("flash") === "notice" ? (PARAMS.get("flash") as "call" | "notice") : null;

function moment(state: DemoState, startedAt: number, now: number): { nova: IslandAssistant; typing: boolean } {
  const t = now - startedAt;
  const words = (text: string, perWord: number, after = 0) => text.split(" ").slice(0, Math.max(0, Math.floor((t - after) / perWord))).join(" ");
  switch (state) {
    case "idle":
    case "tuck":
    case "live":
      return { nova: IDLE_ASSISTANT, typing: false };
    case "listening":
      return { nova: { ...IDLE_ASSISTANT, state: "listening", active: true, heard: words(HEARD, 320, 500) }, typing: false };
    case "opening":
      return { nova: { ...IDLE_ASSISTANT, state: "activating", active: true }, typing: false };
    case "greeting":
      return { nova: { ...IDLE_ASSISTANT, state: "activating", active: true, line: "Hey! Was kann ich für dich tun?" }, typing: false };
    case "waiting":
      return { nova: { ...IDLE_ASSISTANT, state: "listening", active: true }, typing: false };
    case "followup":
      return { nova: { ...IDLE_ASSISTANT, state: "listening", active: true, reply: REPLY }, typing: false };
    case "said":
      return { nova: { ...IDLE_ASSISTANT, state: "speaking", active: true, line: "Dein Timer ist um: Pizza" }, typing: false };
    case "offer":
      return {
        nova: {
          ...IDLE_ASSISTANT,
          active: true,
          problem: "Ich kann dich noch nicht hören: Die Spracherkennung von Windows ist aus.",
          fixes: [
            { label: "Offline-Gehör laden, 680 MB", command: { kind: "loadHearing" } },
            { label: "Windows-Einstellung öffnen", command: { kind: "settings", page: "privacy-speech" } },
          ],
        },
        typing: false,
      };
    case "loading":
    case "loading-closed":
      return { nova: { ...IDLE_ASSISTANT, active: true, loading: { percent: Math.min(99, 12 + Math.floor(t / 250)) } }, typing: false };
    case "problem-settings":
      return {
        nova: { ...IDLE_ASSISTANT, active: true, problem: "Das Mikrofon war plötzlich weg. Schließ es wieder an und sprich mich noch mal an.", fixes: [{ label: "Windows-Einstellung öffnen", command: { kind: "settings", page: "sound" } }] },
        typing: false,
      };
    case "wake":
      return t < WAKE_AT ? { nova: IDLE_ASSISTANT, typing: false } : { nova: { ...IDLE_ASSISTANT, state: "listening", active: true, line: "Ja?", heard: words(HEARD, 320, WAKE_AT + 800) }, typing: false };
    case "thinking":
      return { nova: { ...IDLE_ASSISTANT, state: "searching", active: true, heard: "Wo ist meine Steuererklärung vom letzten Jahr?", task: "Sucht in Downloads" }, typing: false };
    case "speaking": {
      const streamed = words(REPLY, 90);
      const done = streamed.length >= REPLY.length;
      return {
        nova: { ...IDLE_ASSISTANT, state: "speaking", active: true, heard: HEARD, reply: streamed, streaming: !done, speech: { startedAt: startedAt + 300, endsAt: done || t > 1200 ? startedAt + 9300 : null } },
        typing: false,
      };
    }
    case "confirm":
      return {
        nova: { ...IDLE_ASSISTANT, state: "executing", active: true, heard: "Leer bitte den Papierkorb.", confirm: { id: "c1", title: "Papierkorb leeren", detail: "106 Elemente mit zusammen 10,3 GB, auf allen Laufwerken.", risk: "confirm" } },
        typing: false,
      };
    case "confirm-picture":
      return {
        nova: { ...IDLE_ASSISTANT, state: "executing", active: true, heard: "Schick einen Screenshot an die Jungs.", confirm: { id: "c3", title: "Screenshot an die Jungs schicken", detail: "Dazu: „Schaut mal!“ · Bildschirm 1 · #allgemein · Zocken", risk: "confirm", picture: PICTURE } },
        typing: false,
      };
    case "confirm-high":
      return {
        nova: { ...IDLE_ASSISTANT, state: "executing", active: true, heard: "Fahr den PC runter.", confirm: { id: "c2", title: "PC jetzt herunterfahren", detail: "Was in offenen Programmen nicht gespeichert ist, geht verloren.", risk: "high" } },
        typing: false,
      };
    case "result-timer":
      return {
        nova: { ...IDLE_ASSISTANT, state: "completed", active: true, heard: "Stell einen Timer auf zwölf Minuten für die Pizza.", reply: "Alles klar, dein Timer für die Pizza läuft: zwölf Minuten.", result: { kind: "timer", id: 1, label: "Pizza", endsAt: startedAt + 12 * 60_000 } },
        typing: false,
      };
    case "result-files":
      return {
        nova: {
          ...IDLE_ASSISTANT,
          state: "completed",
          active: true,
          reply: "Ich habe drei Dateien gefunden, die passen. Die erste ist die neueste.",
          result: {
            kind: "files",
            items: [
              { name: "Steuererklärung_2025.pdf", path: "C:/Users/Alex/Documents/Steuern/Steuererklärung_2025.pdf" },
              { name: "Lohnsteuerbescheinigung_2025.pdf", path: "C:/Users/Alex/Downloads/Lohnsteuerbescheinigung_2025.pdf" },
              { name: "Belege_2025.zip", path: "C:/Users/Alex/Downloads/Belege_2025.zip" },
            ],
          },
        },
        typing: false,
      };
    case "problem":
      return { nova: { ...IDLE_ASSISTANT, state: "error", active: true, problem: "Ich erreiche die KI gerade nicht. Bist du online?" }, typing: false };
    case "typing":
      return { nova: IDLE_ASSISTANT, typing: true };
    case "result-link":
    case "result-document":
    case "result-videos":
    case "result-screenshot":
    case "result-folders":
      return { nova: { ...IDLE_ASSISTANT, state: "completed", active: true, ...RESULTS[state.slice("result-".length)]! }, typing: false };
    case "reply-long":
    case "reply-long-said":
    case "reply-long-timer": {
      const { text, links } = readable(LONG_REPLY, false);
      const nova: IslandAssistant = { ...IDLE_ASSISTANT, state: "completed", active: true, reply: text, links, source: LONG_REPLY };
      if (state === "reply-long-said") Object.assign(nova, { state: "speaking", speech: { startedAt: startedAt - 12_000, endsAt: startedAt + 24_000 } });
      if (state === "reply-long-timer") nova.result = { kind: "timer", id: 1, label: "Pizza", endsAt: startedAt + 12 * 60_000 };
      return { nova, typing: false };
    }
    case "confirm-mail":
      return {
        nova: { ...IDLE_ASSISTANT, state: "executing", active: true, confirm: { id: "c4", title: "Mail senden", detail: `An: jana@example.com
Betreff: Freitag

Hallo Jana,

${LONG_REPLY}

Liebe Grüße
Alex`, risk: "high" } },
        typing: false,
      };
    case "done":
      return { nova: { ...IDLE_ASSISTANT, state: "completed", active: true, task: "Lautstärke auf 30 %" }, typing: false };
    case "flow": {
      // The whole turn, over and over: wake, listen, think, speak, done.
      const cycle = t % 16_000;
      const at = startedAt + (t - cycle);
      if (cycle < 900) return { nova: IDLE_ASSISTANT, typing: false };
      if (cycle < 4300) return moment("listening", at + 400, now);
      if (cycle < 6300) return moment("thinking", at, now);
      if (cycle < 15_000) return moment("speaking", at + 6300, now);
      return { nova: { ...IDLE_ASSISTANT, state: "completed", active: false, reply: REPLY }, typing: false };
    }
  }
}

/** "live": NOVA Live starts, hears a phrase, does it, works on a second one, is quiet and ends, over and over. */
function liveMoment(startedAt: number, now: number): IslandLive | null {
  const CYCLE = 20_000;
  const round = startedAt + Math.floor((now - startedAt) / CYCLE) * CYCLE;
  const t = now - round;
  const said = (text: string, from: number) => text.split(" ").slice(0, Math.floor((t - from) / 260) + 1).join(" ");
  const base: IslandLive = { on: true, phase: "listening", heard: "", final: true, did: null, problem: null, dictating: false, since: round + 1500, didAt: null };
  if (t < 1500 || t > 18_500) return null;
  if (t < 3500) return base;
  if (t < 4600) return { ...base, phase: "hearing", heard: said("Öffne Paint", 3500), final: false };
  if (t < 4800) return { ...base, phase: "doing", heard: "Öffne Paint" };
  const opened = { ...base, heard: "Öffne Paint", did: "Paint geöffnet", didAt: round + 4800 };
  if (t < 7000) return opened;
  if (t < 9400) return { ...opened, phase: "hearing", heard: said("Mal mir ein Haus mit rotem Dach und einem Baum daneben", 7000), final: false };
  return { ...opened, heard: "Mal mir ein Haus mit rotem Dach und einem Baum daneben" };
}

/** "live": what NOVA does with the second phrase. */
function liveWork(startedAt: number, now: number): IslandAssistant {
  const t = (now - startedAt) % 20_000;
  const nova: IslandAssistant = { ...IDLE_ASSISTANT, active: true, heard: "Mal mir ein Haus mit rotem Dach und einem Baum daneben" };
  if (t < 9400 || t > 17_500) return IDLE_ASSISTANT;
  if (t < 10_600) return { ...nova, state: "thinking" };
  if (t < 14_000) return { ...nova, state: "executing", task: "In Paint zeichnen" };
  return { ...nova, state: "completed", reply: "Fertig: Haus, rotes Dach und ein Baum.", closing: "Fertig: Haus, rotes Dach und ein Baum." };
}

/** ?live=1: the bubble in the quiet. */
const LIVE_QUIET: IslandLive = { on: true, phase: "listening", heard: "", final: true, did: null, problem: null, dictating: false, since: 0, didAt: null };

/** The island on a dark desktop, playing one made-up moment. */
export function IslandDemo({ state, theme }: { state: DemoState; theme: IslandTheme }) {
  const [startedAt] = useState(() => Date.now());
  // For the picture script: when this moment began, on the page's own clock.
  useEffect(() => {
    Object.assign(window, { __islandDemoStart: startedAt });
  }, [startedAt]);
  const [now, setNow] = useState(() => Date.now());
  const [typingOverride, setTypingOverride] = useState<boolean | null>(null);
  const pill = useRef<HTMLDivElement>(null);
  useEffect(() => {
    const timer = setInterval(() => setNow(Date.now()), 60);
    return () => clearInterval(timer);
  }, []);
  // A voice that comes and goes, like the engine's level.
  useEffect(() => {
    let frame = 0;
    const step = () => {
      const t = performance.now();
      const level = Math.max(0, 0.38 + 0.32 * Math.sin(t / 190) + 0.24 * Math.sin(t / 71));
      pill.current?.style.setProperty("--voice", level.toFixed(3));
      pill.current?.style.setProperty("--live", Math.min(1, level).toFixed(3));
      frame = requestAnimationFrame(step);
    };
    frame = requestAnimationFrame(step);
    return () => cancelAnimationFrame(frame);
  }, []);

  const { nova, typing: scripted } = state === "live" ? { nova: liveWork(startedAt, now), typing: false } : moment(state, startedAt, now);
  const typing = typingOverride ?? scripted;
  const presence = useNovaPresence(nova, typing);
  const prefs: IslandPrefs = useMemo(() => ({ ...DEFAULT_ISLAND_PREFS, theme, edge: EDGE, mode: "islandOnly", dotInIsland: true }), [theme]);
  // "tuck": the island goes into the edge and comes back out, over and over (?tucked=1: stays in).
  const tucked = PARAMS.get("tucked") === "1" || (state === "tuck" && Math.floor((now - startedAt) / TUCK_EVERY) % 2 === 1);
  const data: IslandData = { ...(MUSIC ? sceneById("music").data(startedAt) : EMPTY_DATA), nova, novaFocus: presence.focus, live: state === "live" ? liveMoment(startedAt, now) : LIVE ? LIVE_QUIET : null };
  useDemoLevel(MUSIC, pill);
  const actions: IslandActions = {
    mediaControl: () => {},
    lyrics: async () => [],
    callAction: () => {},
    talk: () => console.info("[demo] talk"),
    send: (text) => console.info("[demo] send", text),
    command: (command) => console.info("[demo] command", JSON.stringify(command)),
    menu: () => console.info("[demo] menu"),
    copyPicture: async () => console.info("[demo] copy the picture"),
    // ?attach=fail: the file is too big.
    attach: async () => {
      if (PARAMS.get("attach") === "fail") throw new Error("Die Datei ist zu groß: höchstens 4 MB.");
      return [{ label: "Mietvertrag Entwurf 3.pdf", kind: "text", preview: null }];
    },
    detach: () => console.info("[demo] detach"),
    liveStop: () => console.info("[demo] NOVA Live ends"),
  };
  return (
    <div style={{ position: "fixed", inset: 0, background: LIGHT_PAGE ? "linear-gradient(180deg, #dfe3ea 0 40px, #f7f8fa 40px)" : "radial-gradient(120% 90% at 30% 0%, #23314a 0%, #0c1220 45%, #06070b 100%)" } as CSSProperties}>
      {/* On the edge the window's shadow room above the pill is off the screen, as here. */}
      <div style={{ height: 460, marginTop: EDGE ? -10 : 0 }}>
        <IslandView
          prefs={prefs}
          data={data}
          actions={actions}
          expanded={presence.focus && state !== "loading-closed"}
          lyrics={false}
          hovered={false}
          onExpanded={() => {}}
          onLyrics={() => {}}
          pillRef={pill}
          typing={typing}
          onTyping={setTypingOverride}
          wake={presence.wake}
          away={PARAMS.get("away") === "1" && now - startedAt > WAKE_AT}
          tucked={tucked || FLASH !== null}
          tuckTip={TIP}
          tuckFlash={FLASH}
        />
      </div>
    </div>
  );
}
