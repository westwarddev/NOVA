import { useEffect } from "react";
import type { AgentStatus, WakeCall } from "../types";
import { isTalking } from "../talk";
import { useVoiceTurns } from "../useVoiceTurns";

/** Seconds of nothing going on before the voice turn in a game counts as over. */
const QUIET_SECONDS = 5;

/**
 * Talking to NOVA in a game: everything the panel does for a spoken turn,
 * without the panel, because a window would get in the way of playing.
 */
export function HeadlessVoice({ agent, wake, onDone }: { agent: AgentStatus | null; wake: { id: number; call: WakeCall }; onDone: (id: number) => void }) {
  useVoiceTurns({ agent, wake, unseen: true });
  useEffect(() => {
    let quiet = 0;
    const timer = setInterval(() => {
      quiet = isTalking() ? 0 : quiet + 1;
      if (quiet >= QUIET_SECONDS) onDone(wake.id);
    }, 1000);
    return () => clearInterval(timer);
  }, [wake.id, onDone]);
  return null;
}
