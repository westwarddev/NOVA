import { useEffect } from "react";
import { useConversation } from "../conversation";
import type { AgentStatus, WakeCall } from "../types";
import { useVoiceTurns } from "../useVoiceTurns";
import { useVoice } from "../voice";

/** What NOVA said around a turn ("Einen Moment") goes this long after the reply is there (ms). */
const LINE_MS = 2500;

/**
 * An open conversation: what wakes NOVA, listening again after a spoken reply and being talked
 * over. Nothing of it is seen here, the island shows it (islandLink.ts).
 */
export function Turns({ agent, wake }: { agent: AgentStatus | null; wake: { id: number; call: WakeCall } | null }) {
  useVoiceTurns({ agent, wake });
  const busy = useConversation((s) => s.busy);
  const line = useVoice((s) => s.line);
  const mode = useVoice((s) => s.mode);
  useEffect(() => {
    if (busy || !line || mode !== "idle") return;
    const timer = setTimeout(() => useVoice.setState({ line: null }), LINE_MS);
    return () => clearTimeout(timer);
  }, [busy, line, mode]);
  return null;
}
