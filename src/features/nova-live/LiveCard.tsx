import { Radio } from "lucide-react";
import { useState } from "react";
import { SettingCard } from "@/components/settings-kit";
import { Button } from "@/components/ui/Button";
import { startLive, stopLive, useLiveState } from "./live";

/** What can be said in Live, the way it is said. */
const EXAMPLES = [
  "„Öffne Pinterest“ / „Wechsel zu Discord“",
  "„Such nach einem Porsche“",
  "„Runter“ / „Ganz nach oben“ / „Noch mehr“",
  "„Neuer Tab“ / „Fenster nach links“",
  "„Lautstärke auf 30“ / „Pause“",
  "„Klick auf Speichern“",
  "„Zeig Nummern“, dann „Zwölf“",
  "„Tippe Hallo Max“ / „Diktat“",
  "„Öffne Paint und mal ein Haus“",
  "„Nein, lieber eine Katze“",
  "„Stopp“ hält an, was gerade läuft",
  "„Live beenden“ macht NOVA Live aus",
] as const;

/** Settings → Mit NOVA sprechen → NOVA Live: what it is, a way in and out, and what to say. */
export function LiveCard() {
  const live = useLiveState();
  const [busy, setBusy] = useState(false);
  const [failed, setFailed] = useState<string | null>(null);
  const toggle = async () => {
    setBusy(true);
    setFailed(null);
    try {
      await (live.on ? stopLive() : startLive());
    } catch (error) {
      setFailed(error instanceof Error ? error.message : String(error));
    } finally {
      setBusy(false);
    }
  };
  const problem = failed ?? live.problem;
  return (
    <SettingCard
      title="NOVA Live"
      description="NOVA hört dauerhaft zu und macht sofort, was du sagst, ohne zu antworten."
      icon={Radio}
      actions={
        <Button size="sm" variant={live.on ? "secondary" : "primary"} disabled={busy || live.phase === "starting"} onClick={() => void toggle()}>
          {live.on ? "Beenden" : "Starten"}
        </Button>
      }
    >
      <div data-setting="NOVA Live" className="space-y-3 text-[12.5px] leading-relaxed text-fg-muted">
        <p>
          {live.on ? (
            <span role="status" className="font-medium text-fg">
              Live läuft. Sag einfach, was NOVA tun soll.
            </span>
          ) : (
            "Sag „Hey NOVA, live“ oder „Öffne NOVA Live“, oder starte es hier. Zum Beispiel:"
          )}
        </p>
        <ul className="grid gap-1.5 sm:grid-cols-2" aria-label="Was du in Live sagen kannst">
          {EXAMPLES.map((example) => (
            <li key={example} className="rounded-lg border border-line bg-white/[0.03] px-2.5 py-1.5 text-fg">
              {example}
            </li>
          ))}
        </ul>
        <p>Im Live-Modus fragt NOVA nicht nach. Maus und Tastatur benutzt sie frei, auch auf Webseiten, und der Mauszeiger wird so lange zu ihrem eigenen. Bewegst du deine Maus oder drückst eine Taste, hört sie sofort auf. Gelöschtes landet im Papierkorb. Mails, Bilder für Discord und PowerShell-Befehle zeigt sie dir trotzdem vorher.</p>
        {problem && (
          <p role="alert" className="text-danger">
            {problem}
          </p>
        )}
      </div>
    </SettingCard>
  );
}
