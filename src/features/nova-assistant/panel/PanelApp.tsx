import { emit, emitTo, listen } from "@tauri-apps/api/event";
import { useCallback, useEffect, useRef, useState } from "react";
import { useLive, watchLive } from "@/features/nova-live/live";
import { callNative } from "@/lib/native";
import { agentStatus, panelHidden, panelReady, retirePanel } from "../api";
import { onReply, restoreConversation, snapshotConversation, useConversation } from "../conversation";
import { ReplyDirector } from "../speech/director";
import { watchScan } from "../scan";
import { ASSISTANT_EVENTS, type AgentStatus, type AssistantState, type WakeCall } from "../types";
import { leaveHearing, useHearing, watchHearing } from "../hearing";
import { announce, endTalk, isTalking, wakeUp } from "../talk";
import { clearVoiceError, installNovaVoice, isOnlineVoice, listen as listenOnce, prepareNovaLines, speaksGerman, useVoice, voiceLine, watchNovaVoice } from "../voice";
import { playChime } from "../wake";
import { HeadlessVoice } from "./HeadlessVoice";
import { runIslandCommand, useIslandLink } from "./islandLink";
import { Turns } from "./Turns";
import { speechClock } from "../speech/clock";

// Dev builds: a handle for end-to-end checks over the DevTools protocol (scripts/cdp.mjs).
if (import.meta.env.DEV && typeof window !== "undefined") {
  Object.assign(window, {
    __novaDev: {
      conversation: useConversation,
      voice: useVoice,
      wake: (listen = false) => emit(ASSISTANT_EVENTS.wake, { source: "clap", listen, chime: true }),
      listen: (german = true) => listenOnce(german),
      clock: speechClock,
      island: runIslandCommand,
    },
  });
}

/**
 * The page asks Rust once what it is for (open? woken? a conversation to restore?). Rust hands a
 * waiting wake-up over only once, so a second question (React runs effects twice in development)
 * must get the same answer, or a typed request or "Hey NOVA" would be lost on the way in.
 */
let readyOnce: ReturnType<typeof panelReady> | null = null;
const panelReadyOnce = () => (readyOnce ??= panelReady());

/** One word for what NOVA is doing: voice states win over the conversation's. */
export function displayedState(conversation: AssistantState, voice: ReturnType<typeof useVoice.getState>["mode"], waking = false): AssistantState {
  if (voice === "idle") return waking ? "activating" : conversation;
  return voice;
}

/**
 * NOVA's engine (2.0): the assistant's own page, in a window that is never shown. It runs the
 * conversation (turns, voice, approvals, spoken timers and notices), and the island shows all
 * of it (see islandLink.ts). "Open" means a conversation is under way.
 */
export function PanelApp() {
  const [open, setOpen] = useState(false);
  // Each opening is a fresh mount: NOVA says hello again.
  const [session, setSession] = useState(0);
  const [agent, setAgent] = useState<AgentStatus | null>(null);
  const [wake, setWake] = useState<{ id: number; call: WakeCall } | null>(null);
  // Woken in a game: a voice turn without the panel.
  const [headless, setHeadless] = useState<{ id: number; call: WakeCall } | null>(null);
  const wakes = useRef(0);
  const headlessDone = useCallback((id: number) => {
    // Called again in this very moment (NOVA Live handed on the next request): that goes on.
    if (id !== wakes.current) return;
    setHeadless(null);
    // Said out loud already; it isn't news any more when the game is over.
    clearVoiceError();
    useVoice.setState({ line: null });
    void callNative("assistant_headless_done").catch(() => {});
  }, []);
  const agentRef = useRef(agent);
  agentRef.current = agent;
  const openRef = useRef(open);
  openRef.current = open;
  const headlessRef = useRef(headless);
  headlessRef.current = headless;

  const conversationState = useConversation((s) => s.state);
  const voiceMode = useVoice((s) => s.mode);
  const waking = useVoice((s) => s.waking);
  const level = useVoice((s) => s.level);
  const state = displayedState(conversationState, voiceMode, waking);
  const novaVoice = useVoice((s) => s.novaVoice);

  useEffect(() => watchNovaVoice(), []);
  // Whether NOVA Live has the microphone, however it was started or ended: talk.ts asks before it opens one.
  useEffect(() => watchLive(), []);
  // The offline hearing the user waited for is there: NOVA listens by itself, unless a game came up meanwhile.
  useEffect(
    () =>
      watchHearing((setup) => {
        if (setup.covered) return;
        const line = speaksGerman(agentRef.current?.prefs.language ?? "auto") ? "Geschafft, jetzt höre ich dich." : "Done, I can hear you now.";
        void wakeUp({ source: "click", listen: true, hears: true, chime: true }, { agent: agentRef.current, greeted: true }, line);
      }),
    [],
  );
  // NOVA's own voice is downloaded once, in the background, when it will be used.
  const usesNovaVoice = agent ? agent.prefs.voice === "" || agent.prefs.voice.startsWith("nova:") : false;
  useEffect(() => {
    if (usesNovaVoice && novaVoice?.state === "missing") void installNovaVoice();
  }, [usesNovaVoice, novaVoice?.state]);
  // Greetings play right after a wake-up instead of being made then.
  const language = agent?.prefs.language;
  const rate = agent?.prefs.speechRate;
  const voicePref = agent?.prefs.voice;
  useEffect(() => {
    const canPrepare = (usesNovaVoice && novaVoice?.state === "ready") || isOnlineVoice(voicePref ?? "");
    if (canPrepare && language !== undefined && rate !== undefined) void prepareNovaLines(language, rate, voicePref, () => useConversation.getState().busy);
  }, [usesNovaVoice, novaVoice?.state, language, rate, voicePref]);

  useEffect(() => {
    let alive = true;
    const refresh = () => {
      agentStatus().then((s) => alive && setAgent(s), () => {});
    };
    const woken = (call: WakeCall | null) => {
      const start = () => {
        if (!alive) return;
        if (call?.headless) setHeadless({ id: ++wakes.current, call });
        else setWake(call && { id: ++wakes.current, call });
      };
      if (call?.headless) refresh();
      // The first wake after starting: without the settings the reply wouldn't be read aloud.
      if (!call || agentRef.current) {
        start();
        return;
      }
      agentStatus().then(
        (status) => {
          if (alive) setAgent(status);
          start();
        },
        start,
      );
    };
    const show = (call: WakeCall | null) => {
      // What an earlier conversation ended with isn't shown again. One that is still going on is:
      // a question that came up during a voice turn in a game opens this, and must be seen.
      if (!useConversation.getState().busy) useConversation.getState().stepAside();
      // Opened during a voice turn in a game: the panel takes over, and it must not start again on closing.
      setHeadless(null);
      woken(call && { ...call, headless: false });
      setSession((n) => n + 1);
      setOpen(true);
      refresh();
    };
    const subscriptions = [
      listen<{ wake: WakeCall | null }>(ASSISTANT_EVENTS.expand, (event) => show(event.payload.wake)),
      listen<WakeCall>(ASSISTANT_EVENTS.wake, (event) => woken(event.payload)),
      listen<{ generation: number }>(ASSISTANT_EVENTS.collapse, (event) => {
        // Closing isn't "send what I said so far": everything stops, or NOVA would go on talking with nothing on screen.
        leaveHearing();
        clearVoiceError();
        void endTalk();
        setOpen(false);
        void panelHidden(event.payload.generation);
      }),
      listen(ASSISTANT_EVENTS.quiet, () => void endTalk()),
      listen<AgentStatus>(ASSISTANT_EVENTS.agent, (event) => setAgent(event.payload)),
      // Closed for a while: this page ends to give its memory back, unless something is under way
      // that would be lost with it. Rust keeps the conversation for the panel that comes next.
      listen(ASSISTANT_EVENTS.retire, () => {
        if (openRef.current || headlessRef.current || isTalking() || useHearing.getState().wanted) return;
        const snapshot = snapshotConversation();
        if (snapshot !== null) void retirePanel(snapshot).catch(() => {});
      }),
    ];
    panelReadyOnce().then(
      (view) => {
        // Before anything shows: the conversation of the panel this one replaces.
        if (alive && view.snapshot) restoreConversation(view.snapshot);
        if (alive && view.open) show(view.wake);
        else if (alive && view.wake?.headless) woken(view.wake);
      },
      (error: unknown) => console.error("NOVA panel:", error),
    );
    return () => {
      alive = false;
      for (const subscription of subscriptions) void subscription.then((stop) => stop());
    };
  }, []);

  // The island draws the voice level (it changes many times a second, so on its own event).
  useEffect(() => {
    const activity = { state, level: state === "listening" || state === "speaking" ? level : 0 };
    void emitTo("island", ASSISTANT_EVENTS.activity, activity).catch(() => {});
    // The dock's Start button lights up with it too.
    void emitTo("dock", ASSISTANT_EVENTS.activity, activity).catch(() => {});
  }, [state, level]);

  // Everything else the island shows, and what its buttons do.
  useIslandLink(open);

  // "Done" settles back to "Ready", and so does "something went wrong": what it was stays readable
  // (islandLink.ts), but NOVA isn't busy with it.
  useEffect(() => {
    if (conversationState !== "completed" && conversationState !== "error") return;
    const timer = setTimeout(() => useConversation.getState().setState("idle"), 2200);
    return () => clearTimeout(timer);
  }, [conversationState]);

  // Replies are read aloud while they stream in: spoken requests always, typed ones when spoken replies are on.
  useEffect(() => {
    const director = new ReplyDirector();
    const stop = onReply((event) => {
      const prefs = agentRef.current?.prefs;
      // In NOVA Live a request counts as typed and its answer stands in the island: while NOVA
      // talks, Live hears nothing, not even "Stopp".
      director.handle(event, prefs && useLive.getState().view.on ? { ...prefs, speakReplies: false } : prefs);
    });
    return () => {
      stop();
      director.cancel();
    };
  }, []);

  // A timer has run out: a sound always, and what it was for unless NOVA is talking right now.
  useEffect(() => {
    const stop = listen<{ label: string }>(ASSISTANT_EVENTS.timer, ({ payload }) => {
      void (async () => {
        await playChime();
        const agent = agentRef.current;
        if (agent) {
          const german = speaksGerman(agent.prefs.language);
          const said = german ? `Dein Timer ist um${payload.label ? `: ${payload.label}` : "."}` : `Your timer is up${payload.label ? `: ${payload.label}` : "."}`;
          await announce(said, { agent }, "timer");
        }
        // Rust kept the page awake for this; with the panel closed it can rest again, unless NOVA
        // is at work in it unseen: asleep, it would tell the island only once a second.
        if (!openRef.current && !headlessRef.current) void callNative("assistant_headless_done").catch(() => {});
      })();
    });
    return () => void stop.then((unlisten) => unlisten());
  }, []);

  // Something NOVA kept an eye on happened: the same, in its own words.
  useEffect(() => {
    const stop = listen<{ text: string }>(ASSISTANT_EVENTS.notice, ({ payload }) => {
      void (async () => {
        await playChime();
        const fresh = agentRef.current ?? (await agentStatus().catch(() => null));
        if (fresh) await announce(payload.text, { agent: fresh }, "notice");
        if (!openRef.current && !headlessRef.current) void callNative("assistant_headless_done").catch(() => {});
      })();
    });
    return () => void stop.then((unlisten) => unlisten());
  }, []);

  // A virus scan asked for out loud also ends out loud, when nothing else is being said.
  const spokenScan = useRef(false);
  useEffect(() => onReply((event) => {
    if (event.type === "toolStarted" && event.name === "virus_scan" && event.voice) spokenScan.current = true;
  }), []);
  useEffect(
    () =>
      watchScan((status) => {
        const agent = agentRef.current;
        if (!spokenScan.current || !agent) return;
        spokenScan.current = false;
        if (status.state === "cancelled") return;
        const kind = status.state === "clean" ? "scanClean" : status.state === "threats" ? "scanThreats" : "scanFailed";
        void announce(voiceLine(kind, agent.prefs.language), { agent }, "scan");
      }),
    [],
  );

  return (
    <>
      {headless && !open && <HeadlessVoice agent={agent} wake={headless} onDone={headlessDone} />}
      {open && <Turns key={session} agent={agent} wake={wake} />}
    </>
  );
}
