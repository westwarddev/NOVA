import { lazy, Suspense, useEffect, useRef } from "react";
import { useConsentPrompt, useTelemetryStatus } from "@/features/telemetry/api";
import { isDesktop } from "@/lib/native";
import { useSettings } from "@/stores/settings";
import { dueVariant, useTour } from "./store";

const SetupCard = lazy(() => import("./SetupCard").then((module) => ({ default: module.SetupCard })));

/** Opens what is due (the whole setup, or the short one after 1.x) once the consent popup has had its turn. */
function useSetupAutostart(): void {
  const { data: telemetry, isError } = useTelemetryStatus();
  const consentOpen = useConsentPrompt((s) => s.open);
  const due = useSettings((s) => dueVariant(s) !== null);
  // Closing the popup without answering decides nothing, but its turn is over.
  const consentShown = useRef(false);
  if (consentOpen) consentShown.current = true;
  const consentSettled = !consentOpen && (isError || (telemetry !== undefined && (!telemetry.needsDecision || consentShown.current)));

  useEffect(() => {
    if (isDesktop() && due && consentSettled && !useTour.getState().open) useTour.getState().resume();
  }, [due, consentSettled]);
}

/** NOVA's setup: by itself once, and whenever someone asks from Settings or the command palette. */
export function Tour() {
  useSetupAutostart();
  const open = useTour((s) => s.open);
  if (!open) return null;
  return (
    <Suspense fallback={null}>
      <SetupCard />
    </Suspense>
  );
}
