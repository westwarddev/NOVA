import { notify } from "@/features/notifications/store";
import { dismissWhatsNew } from "@/features/updates/WhatsNew";
import { dueVariant, undoTriedLook, useTour } from "./store";

/** The setup is over; `then` takes the user on from there. */
export function finishSetup(then?: () => void): void {
  const { variant, close } = useTour.getState();
  close();
  // Whoever just saw what is new doesn't get a second window about it; it stays in Settings.
  if (variant === "update") dismissWhatsNew();
  then?.();
}

/** Not now: nothing more is asked, a look that was only tried comes off, and it says where to
 * find the setup again. */
export function skipSetup(): void {
  const due = dueVariant() !== null;
  undoTriedLook();
  finishSetup();
  if (due) notify("Einrichtung übersprungen", { body: "Du findest sie jederzeit in den Einstellungen unter „Über NOVA“." });
}
