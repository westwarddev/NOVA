import { emit, emitTo, listen } from "@tauri-apps/api/event";
import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import type { LyricLine } from "@/features/media/api";
import { attachFile, clearAttachments, openDotMenu } from "@/features/nova-assistant/api";
import { useAssistantAppearance } from "@/features/nova-assistant/appearance";
import { ASSISTANT_EVENTS } from "@/features/nova-assistant/types";
import { stopLive, useLive, useLiveLevel, useLiveState } from "@/features/nova-live/live";
import { callNative } from "@/lib/native";
import { islandCallAction, islandListen, islandReady, islandResize, islandSend, islandShown } from "./api";
import { ENGINE_LABEL, IDLE_ASSISTANT, ISLAND_ASSISTANT_EVENTS, type IslandAssistant, type IslandCommand } from "./assistant";
import { type IslandActions, type IslandData, type IslandLive, layoutOf } from "./data";
import { useDemoLevel, useLevel, useMedia, useNow, useSystemLoad } from "./hooks";
import { IslandView } from "./IslandView";
import { isWorking, showsSomething, useNovaPresence } from "./nova";
import { currentNotice } from "./priority";
import { SCENE_MODULE, sceneById } from "./scenes";
import { useTuck } from "./tuck";
import { type AiActivity, ISLAND_EVENTS, type IslandPrefs, type PhoneCall, type PhoneEvent, type PhoneNotice, type SceneId } from "./types";

/** At most this many phone notifications wait their turn; older ones drop. */
const MOST_QUEUED = 6;
/** A scene from Island Studio ends by itself, also if the Studio never says so. */
const PREVIEW_MS = 10_000;
/** Called by a click: NOVA's engine answers within this time, also when it had to be started first (ms). */
const ANSWERS_WITHIN_MS = 10_000;
/** Two clicks this close together are one (ms). */
const TWICE_MS = 700;
/** The download of NOVA's hearing is watched for this long, then the island makes itself small (ms). */
const LOADING_OPEN_MS = 6000;
/** How much of the island peeks out of the edge while tucked in (logical px): what the pointer finds. */
const TUCKED_LIP = 6;

/** Switched off, the island takes this long to go once NOVA is done (island.css, `data-away`) (ms). */
const LEAVES_MS = 320;
/** And says this often that it is still needed; silent for longer, Rust takes it away (ms). */
const STILL_HERE_MS = 10_000;

const NO_ANSWER = "Ich bin gerade nicht wach geworden. Versuch es noch mal.";
const NO_MODULES = { music: false, notifications: false, calls: false, system: false, ai: false };

/** The whole screenshot, from NOVA's engine: too big to be sent along with everything else. */
function wholePicture(): Promise<Blob> {
  return new Promise((resolve, reject) => {
    const timer = setTimeout(() => done(() => reject(new Error("The engine has no picture"))), 5000);
    const heard = listen<string>(ISLAND_ASSISTANT_EVENTS.picture, ({ payload }) =>
      done(() => {
        const [head = "", data = ""] = payload.split(",", 2);
        resolve(new Blob([Uint8Array.from(atob(data), (char) => char.charCodeAt(0))], { type: /^data:([^;]+)/.exec(head)?.[1] ?? "image/png" }));
      }),
    );
    const done = (end: () => void) => {
      clearTimeout(timer);
      void heard.then((stop) => stop());
      end();
    };
    void heard.then(() => emitTo(ENGINE_LABEL, ISLAND_ASSISTANT_EVENTS.command, { kind: "picture" } satisfies IslandCommand));
  });
}

interface Queued {
  notice: PhoneNotice;
  shownAt: number | null;
}

/**
 * Nova Island's window: the wiring around IslandView. Rust sizes and places the
 * window; this page gathers what happens (Rust's events, the panel's notes, the
 * media session), decides when the island opens and closes, and tells Rust how big
 * the pill is, so it knows where the pointer counts as "on the island".
 */
export function IslandApp() {
  useAssistantAppearance();
  const [prefs, setPrefs] = useState<IslandPrefs | null>(null);
  const [calls, setCalls] = useState<PhoneCall[]>([]);
  const [callSince, setCallSince] = useState<Record<string, number>>({});
  const [callError, setCallError] = useState<string | null>(null);
  const [queue, setQueue] = useState<Queued[]>([]);
  const [engine, setEngine] = useState<IslandAssistant>(IDLE_ASSISTANT);
  // Called by hand: the island answers at once, and the engine's own word takes over from there.
  const [called, setCalled] = useState<IslandAssistant | null>(null);
  const answering = engine.active && showsSomething(engine);
  const nova = called && !answering ? called : engine;
  // The user writes to NOVA, or closed NOVA's opened island for this turn.
  const [typing, setTyping] = useState(false);
  const [novaClosed, setNovaClosed] = useState(false);
  // The user sent NOVA away: nothing lingers until it is called again.
  const [dismissed, setDismissed] = useState(false);
  const [expanded, setExpanded] = useState(false);
  const [lyrics, setLyrics] = useState(false);
  const [hovered, setHovered] = useState(false);
  // The keyboard is on NOVA's reply.
  const [reading, setReading] = useState(false);
  // On the edge: a window lies under the island (Rust looks a few times a second).
  const [covered, setCovered] = useState(false);
  const [preview, setPreview] = useState<{ scene: SceneId; startedAt: number } | null>(null);
  const pill = useRef<HTMLDivElement>(null);
  const lastCall = useRef(0);

  // Preferences, calls already ringing, and everything Rust and the panel send.
  useEffect(() => {
    let alive = true;
    const subscriptions = [
      listen<IslandPrefs>(ISLAND_EVENTS.prefs, ({ payload }) => setPrefs(payload)),
      listen<PhoneEvent>(ISLAND_EVENTS.phone, ({ payload }) => {
        if (payload.kind === "notification") {
          const notice: PhoneNotice = payload;
          // An update of the same notification replaces it where it waits.
          setQueue((now) => [...now.filter((q) => q.notice.notifId !== notice.notifId), { notice, shownAt: null }].slice(-MOST_QUEUED));
        } else {
          const call: PhoneCall = payload;
          setCalls((now) => (call.state === "ended" ? now.filter((c) => c.callId !== call.callId) : [...now.filter((c) => c.callId !== call.callId), call]));
          if (call.state === "active") setCallSince((since) => ({ ...since, [call.callId]: since[call.callId] ?? Date.now() }));
          setCallError(null);
        }
      }),
      // NOVA's engine says what there is to show; its voice level goes straight into a CSS
      // variable on the pill, so the orb breathes without a render per level.
      listen<IslandAssistant>(ISLAND_ASSISTANT_EVENTS.state, ({ payload }) => setEngine({ ...IDLE_ASSISTANT, ...payload })),
      listen<AiActivity>(ASSISTANT_EVENTS.activity, ({ payload }) => {
        const level = payload.state === "listening" || payload.state === "speaking" ? Math.min(1, Math.max(0, Number(payload.level) || 0)) : 0;
        pill.current?.style.setProperty("--voice", level.toFixed(3));
      }),
      // Rust watches the pointer: the window gets no mouse events while it is elsewhere.
      listen<boolean>(ISLAND_EVENTS.hover, ({ payload }) => setHovered(payload)),
      listen<boolean>(ISLAND_EVENTS.covered, ({ payload }) => setCovered(payload)),
      listen<SceneId | null>(ISLAND_EVENTS.preview, ({ payload }) => setPreview(payload ? { scene: payload, startedAt: Date.now() } : null)),
    ];
    // Loaded later than NOVA's engine (or again): it tells the whole state once more.
    void Promise.all(subscriptions).then(() => (alive ? emit("island://hello") : undefined)).catch(() => {});
    islandReady().then(
      (boot) => {
        if (!alive) return;
        setPrefs(boot.prefs);
        setCalls(boot.calls);
        setCovered(boot.covered ?? false);
      },
      (error: unknown) => console.error("Nova Island:", error),
    );
    return () => {
      alive = false;
      for (const subscription of subscriptions) void subscription.then((stop) => stop());
    };
  }, []);

  // Switched off: NOVA lives here all the same, so the island comes for NOVA and for nothing else.
  const guest = prefs !== null && !prefs.enabled;
  const modules = prefs && !guest ? prefs.modules : NO_MODULES;
  const media = useMedia(modules.music);
  const load = useSystemLoad(modules.system);
  const now = useNow(queue.length > 0);

  // When NOVA takes the island, and when it gives it back.
  const held = hovered || reading;
  const presence = useNovaPresence(nova, typing, dismissed, held);
  useEffect(() => {
    if (!called) return;
    if (answering) {
      setCalled(null);
      return;
    }
    // Said once, then the island is free again.
    const said = called.problem !== null || called.line !== null;
    const timer = setTimeout(() => setCalled(said ? null : { ...IDLE_ASSISTANT, active: true, problem: NO_ANSWER }), said ? 8000 : ANSWERS_WITHIN_MS);
    return () => clearTimeout(timer);
  }, [called, answering]);
  // A new wake opens NOVA again, even if the last turn was closed by hand; what was opened
  // by hand before closes, so the island is free once NOVA is done.
  useEffect(() => {
    if (presence.wake === 0) return;
    setNovaClosed(false);
    setDismissed(false);
    setExpanded(false);
  }, [presence.wake]);
  useEffect(() => {
    if (!presence.focus) {
      setNovaClosed(false);
      setTyping(false);
    }
  }, [presence.focus]);
  // A step waiting for an OK can't be closed away.
  const novaOpen = presence.focus && (!novaClosed || nova.confirm !== null || typing);
  // A download takes minutes: after a look at it, the closed island goes on counting.
  const watching = nova.loading != null && novaOpen && !hovered;
  useEffect(() => {
    if (!watching) return;
    const timer = setTimeout(() => setNovaClosed(true), LOADING_OPEN_MS);
    return () => clearTimeout(timer);
  }, [watching]);

  const notice = prefs ? currentNotice(queue, now, prefs.notificationSeconds) : null;
  // The first moment a notification is on screen starts its time.
  useEffect(() => {
    if (notice && notice.shownAt === null) setQueue((q) => q.map((item) => (item === notice ? { ...item, shownAt: Date.now() } : item)));
  }, [notice]);
  // Shown ones go.
  useEffect(() => {
    if (!prefs || queue.length === 0) return;
    const done = (q: Queued) => q.shownAt !== null && now - q.shownAt >= prefs.notificationSeconds * 1000;
    if (queue.some(done) && !(expanded && notice && done(notice))) setQueue((q) => q.filter((item) => !done(item)));
  }, [now, queue, prefs, expanded, notice]);

  // NOVA Live: its words and actions render; its level goes straight onto the pill like NOVA's voice.
  const liveView = useLiveState();
  const didAt = useLive((s) => s.didAt);
  const handedAt = useLive((s) => s.handedAt);
  const live: IslandLive | null = useMemo(() => (liveView.on ? { ...liveView, didAt, handedAt } : null), [liveView, didAt, handedAt]);
  const wasLive = useRef(false);
  const engineRef = useRef(engine);
  engineRef.current = engine;
  useEffect(() => {
    const ended = wasLive.current && !liveView.on;
    wasLive.current = liveView.on;
    if (!ended) return;
    // An answer from before doesn't open once more because the bubble goes.
    if (!isWorking(engineRef.current) && !engineRef.current.streaming) setDismissed(true);
    // It ended by itself (the microphone is gone, ten minutes of quiet): the user is told, or
    // would go on talking to nobody. Ended by the user, Rust sends neither.
    const { problem, did } = liveView;
    if (!problem && !did) return;
    setDismissed(false);
    setCalled({ ...IDLE_ASSISTANT, active: true, ...(problem ? { problem: `NOVA Live ist aus. ${problem}` } : { line: did }) });
  }, [liveView]);
  // Something new is on its way to NOVA AI: what was sent away before doesn't hide it.
  useEffect(() => {
    if (handedAt !== null) setDismissed(false);
  }, [handedAt]);

  const call = calls.find((c) => c.state === "ringing") ?? calls.find((c) => c.state === "active") ?? null;
  const real: IslandData = useMemo(
    () => ({
      media,
      load,
      call,
      callSince: call ? (callSince[call.callId] ?? null) : null,
      callError,
      notice: notice?.notice ?? null,
      noticeShownAt: notice?.shownAt ?? null,
      nova,
      novaFocus: presence.focus,
      live,
    }),
    [media, load, call, callSince, callError, notice, nova, presence.focus, live],
  );

  // A scene from Island Studio replaces what really happens for a moment. A ringing
  // call ends it at once: the Studio must never cover a call.
  const ringingForReal = call?.state === "ringing" && modules.calls;
  const scene = preview && !ringingForReal ? sceneById(preview.scene) : null;
  useEffect(() => {
    if (!preview) return;
    const timer = setTimeout(() => setPreview(null), PREVIEW_MS);
    return () => clearTimeout(timer);
  }, [preview]);
  const data = useMemo(() => (scene && preview ? scene.data(preview.startedAt) : real), [scene, preview, real]);
  // The scene's module shows even while it is switched off, so every scene can be seen.
  const shownPrefs = useMemo(() => {
    if (prefs && guest) return { ...prefs, modules: NO_MODULES };
    const needed = scene ? SCENE_MODULE[scene.id] : null;
    return prefs && needed && !prefs.modules[needed] ? { ...prefs, modules: { ...prefs.modules, [needed]: true } } : prefs;
  }, [prefs, guest, scene]);

  const layout = shownPrefs ? layoutOf(shownPrefs, data) : null;
  const primary = layout?.arrangement.primary ?? null;
  const ringing = layout?.ringing ?? false;
  const liveShown = layout?.live ?? false;
  useLiveLevel(pill, liveShown);

  // Nothing left to open: close.
  useEffect(() => {
    if (!primary) setExpanded(false);
  }, [primary]);
  useEffect(() => {
    if (!expanded || primary !== "music") setLyrics(false);
  }, [expanded, primary]);
  // NOVA Live takes the pill small: what was opened before stays closed once Live is over.
  useEffect(() => {
    if (liveShown) setExpanded(false);
  }, [liveShown]);

  // Auto-minimize: an opened island closes after a while without the pointer on it. NOVA's
  // island waits: it closes when the conversation is over (useNovaPresence).
  useEffect(() => {
    if (!prefs?.autoMinimize || !expanded || hovered || ringing || scene || presence.focus) return;
    const timer = setTimeout(() => setExpanded(false), prefs.minimizeAfter * 1000);
    return () => clearTimeout(timer);
  }, [prefs?.autoMinimize, prefs?.minimizeAfter, expanded, hovered, ringing, scene, presence.focus]);

  // NOVA leads and wants to be seen: opened, unless closed by hand for this turn.
  const novaShown = !scene && primary === "ai" && novaOpen;
  // Switched off, Rust brings the window up while there is something of NOVA's on it, and takes
  // it away again. A conversation closed by hand, or a download going on, shows nothing then.
  // NOVA Live stays in view: while the microphone is open, the user must be able to see it.
  const away = guest && !novaShown && !liveShown;
  useEffect(() => {
    if (!guest) return;
    if (away) {
      const timer = setTimeout(() => void islandShown(false).catch(() => {}), LEAVES_MS);
      return () => clearTimeout(timer);
    }
    const here = () => void islandShown(true).catch(() => {});
    here();
    const timer = setInterval(here, STILL_HERE_MS);
    return () => clearInterval(timer);
  }, [guest, away]);
  // The pointer or the keyboard is on what NOVA said: the engine doesn't end the conversation meanwhile.
  const holds = novaShown && held;
  const toldHold = useRef(false);
  useEffect(() => {
    if (toldHold.current === holds) return;
    toldHold.current = holds;
    void emitTo(ENGINE_LABEL, ISLAND_ASSISTANT_EVENTS.command, { kind: "hold", on: holds } satisfies IslandCommand).catch(() => {});
  }, [holds]);
  const onExpanded = useCallback(
    (next: boolean) => {
      // Switched off there is no small island to close it into: a stray click does nothing (Escape and the ✕ do).
      if (guest) return;
      if (presence.focus && primary === "ai") {
        // The second click of a double click: NOVA was just called, not sent away.
        if (!next && Date.now() - lastCall.current < TWICE_MS) return;
        setNovaClosed(!next);
        if (!next) setTyping(false);
        return;
      }
      setExpanded(next);
    },
    [guest, presence.focus, primary],
  );

  // On the edge, a window under the island sends it into the edge, peeking out: unless the
  // pointer is on it, it is open, NOVA has it, a call rings, a notification shows, a scene plays,
  // something is being typed or NOVA Live listens (an open microphone is never hidden).
  // It goes in a moment after the last of these, never at once.
  const tuckWanted = Boolean(prefs?.edge && prefs.tuck) && !guest && covered && !hovered && !expanded && !novaShown && !liveShown && !ringing && !notice && !scene && !typing;
  // What brings it out by itself lights the lip up first; the pointer brings it out at once.
  const { tucked, tip, flash } = useTuck(tuckWanted, hovered || scene ? null : ringing ? "call" : notice ? "notice" : null);

  // The real level drives the bars while music is on screen and really playing.
  useLevel(Boolean(layout?.musicOnScreen) && !scene && media.state?.status === "playing", pill);
  useDemoLevel(Boolean(layout?.musicOnScreen) && scene !== null, pill);

  // Rust only needs the size to know where the pointer counts as "on the island": tucked
  // into the edge, that is only the lip that peeks out.
  const size = useRef<{ width: number; height: number } | null>(null);
  const tuckedRef = useRef(tucked);
  tuckedRef.current = tucked;
  const report = useCallback(() => {
    if (!size.current) return;
    void islandResize(size.current.width, tuckedRef.current ? TUCKED_LIP : size.current.height).catch(() => {});
  }, []);
  const onSize = useCallback(
    (next: { width: number; height: number }) => {
      size.current = next;
      report();
    },
    [report],
  );
  useEffect(report, [tucked, report]);

  const actions: IslandActions = useMemo(
    () => ({
      mediaControl: (action) => void callNative<void>("media_control", { action }).catch(() => {}),
      lyrics: (state) => callNative<LyricLine[]>("media_lyrics", { title: state.title, artist: state.artist, durationMs: state.durationMs }),
      callAction: (callId, action) => {
        islandCallAction(callId, action).then(
          () => setCallError(null),
          (error: unknown) => setCallError(error instanceof Error ? error.message : String(error)),
        );
      },
      talk: () => {
        // Twice in a row is one call: the second click must not start anything again.
        const now = Date.now();
        if (now - lastCall.current < TWICE_MS) return;
        lastCall.current = now;
        setDismissed(false);
        setCalled({ ...IDLE_ASSISTANT, active: true, state: "activating" });
        islandListen().catch(() => setCalled(null));
      },
      send: (text) => {
        setDismissed(false);
        setCalled({ ...IDLE_ASSISTANT, active: true, state: "thinking", heard: text });
        islandSend(text).catch(() => setCalled(null));
      },
      command: (command: IslandCommand) => {
        // Dismissing is also the island's own business: it lets go at once.
        if (command.kind === "dismiss") {
          setDismissed(true);
          setCalled(null);
        }
        void emitTo(ENGINE_LABEL, ISLAND_ASSISTANT_EVENTS.command, command).catch(() => {});
      },
      menu: () => void openDotMenu().catch(() => {}),
      hold: setReading,
      copyPicture: () => navigator.clipboard.write([new ClipboardItem({ "image/png": wholePicture() })]),
      attach: attachFile,
      detach: () => void clearAttachments().catch(() => {}),
      liveStop: () => void stopLive().catch((error: unknown) => console.error("NOVA Live:", error)),
    }),
    [],
  );
  // A scene is only a picture: its buttons must not pause the real music, answer nobody or reach NOVA.
  const sceneActions: IslandActions = useMemo(
    () => ({ ...actions, mediaControl: () => {}, callAction: () => {}, lyrics: async () => [], talk: () => {}, send: () => {}, command: () => {}, liveStop: () => {}, hold: undefined, copyPicture: undefined, attach: undefined, detach: undefined }),
    [actions],
  );

  // On its way out it keeps what it showed, instead of turning into a small island first.
  const view = { data, expanded: scene ? scene.expanded : expanded || novaShown, typing: !scene && typing };
  const last = useRef(view);
  useEffect(() => {
    if (!away) last.current = view;
  });
  const shown = away ? last.current : view;

  if (!shownPrefs) return null;
  return (
    <IslandView
      prefs={shownPrefs}
      data={shown.data}
      actions={scene ? sceneActions : actions}
      expanded={shown.expanded}
      lyrics={scene ? scene.lyrics : lyrics}
      hovered={hovered}
      onExpanded={scene ? () => {} : onExpanded}
      onLyrics={scene ? () => {} : setLyrics}
      onHovered={setHovered}
      pillRef={pill}
      onSize={onSize}
      tucked={tucked}
      tuckTip={tip}
      tuckFlash={flash}
      typing={shown.typing}
      onTyping={setTyping}
      wake={scene ? 0 : presence.wake}
      away={away}
      onEscape={guest || liveShown ? () => nova.confirm === null && (typing ? setTyping(false) : actions.command({ kind: "dismiss" })) : undefined}
    />
  );
}
