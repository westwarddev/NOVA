import type { AgentPrefs } from "./types";

export type ApprovalMode = "manual" | "balanced" | "auto";

/** How NOVA asks before it acts, from the saved switches (auto mode wins). */
export function approvalMode(prefs: Pick<AgentPrefs, "autoMode" | "balanced"> | null): ApprovalMode {
  if (prefs?.autoMode) return "auto";
  return prefs?.balanced ? "balanced" : "manual";
}

/** What to save for a mode. Auto leaves `balanced` alone, so turning auto off returns to it. */
export function approvalPatch(mode: ApprovalMode): Partial<AgentPrefs> {
  if (mode === "auto") return { autoMode: true };
  return { autoMode: false, balanced: mode === "balanced" };
}
