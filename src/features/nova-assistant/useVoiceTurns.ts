import { listen as listenTo } from "@tauri-apps/api/event";
import { useEffect, useRef } from "react";
import { cutIn, keepListening, type TalkOptions, wakeUp } from "./talk";
import { ASSISTANT_EVENTS, type AgentStatus, type WakeCall } from "./types";
import { useVoice } from "./voice";

interface VoiceTurnsOptions {
  agent: AgentStatus | null;
  /** "Hey NOVA", a double clap, a click …; a new object each time. */
  wake?: { id: number; call: WakeCall } | null;
  /** Nobody sees the island (a game is in front): what went wrong is said. */
  unseen?: boolean;
}

/** Wake-ups already answered: React may run an effect twice for the same one. */
const answered = new WeakSet<object>();

/**
 * Talking with NOVA, with or without its window: the steps are in talk.ts, this connects
 * them to what wakes NOVA, to the end of a spoken reply and to being talked over.
 */
export function useVoiceTurns({ agent, wake, unseen }: VoiceTurnsOptions): void {
  const followUps = useVoice((s) => s.followUps);
  const greeted = useRef(false);

  const options: TalkOptions = { agent, unseen };
  const optionsRef = useRef(options);
  optionsRef.current = options;

  useEffect(() => {
    if (!wake || answered.has(wake)) return;
    answered.add(wake);
    const first = !greeted.current;
    greeted.current = true;
    void wakeUp(wake.call, { ...optionsRef.current, greeted: !first });
  }, [wake]);

  // Cut in on (barge.rs): the user talks over a spoken reply.
  useEffect(() => {
    const stop = listenTo(ASSISTANT_EVENTS.barge, () => {
      void cutIn(optionsRef.current);
    });
    return () => void stop.then((unlisten) => unlisten());
  }, []);

  // A spoken reply has been said: the microphone opens again, unless something else is going on.
  const followUpsSeen = useRef(followUps);
  useEffect(() => {
    if (followUps === followUpsSeen.current) return;
    followUpsSeen.current = followUps;
    // A moment later, so the end of the reply doesn't reach the microphone.
    const timer = setTimeout(() => {
      void keepListening(optionsRef.current);
    }, 300);
    return () => clearTimeout(timer);
  }, [followUps]);
}
