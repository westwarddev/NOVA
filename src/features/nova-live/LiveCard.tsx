import { Radio } from "lucide-react";
import { useEffect, useState } from "react";
import { SettingCard, SettingLine } from "@/components/settings-kit";
import { Button } from "@/components/ui/Button";
import { Switch } from "@/components/ui/Switch";
import { callNative } from "@/lib/native";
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
            "Starte es hier, oder sag „Hey NOVA, live“, wenn „Hey NOVA“ eingeschaltet ist. Zum Beispiel:"
          )}
        </p>
        <ul className="grid gap-1.5 sm:grid-cols-2" aria-label="Was du in Live sagen kannst">
          {EXAMPLES.map((example) => (
            <li key={example} className="rounded-lg border border-line bg-white/[0.03] px-2.5 py-1.5 text-fg">
              {example}
            </li>
          ))}
        </ul>
        <p>Im Live-Modus fragt NOVA nicht nach. Maus und Tastatur benutzt sie frei, auch auf Webseiten, und der Mauszeiger wird so lange zu ihrem eigenen. Klickst du dabei selbst, tippst oder drückst Esc, hört sie sofort auf. Gelöschtes landet im Papierkorb. Mails, Bilder für Discord und PowerShell-Befehle zeigt sie dir trotzdem vorher.</p>
        {/* Why it ended by itself ("Zehn Minuten war es still …"). */}
        {!live.on && !problem && live.did && <p role="status">{live.did}</p>}
        {problem && (
          <p role="alert" className="text-danger">
            {problem}
          </p>
        )}
      </div>
      <FaultLog />
    </SettingCard>
  );
}

/** The log for finding faults (`faultlog.rs`): off until switched on, and it stays on this PC. */
function FaultLog() {
  const [on, setOn] = useState<boolean | null>(null);
  const [problem, setProblem] = useState<string | null>(null);
  useEffect(() => {
    let here = true;
    callNative<boolean>("fault_log_status").then(
      (now) => here && setOn(now === true),
      () => {},
    );
    return () => {
      here = false;
    };
  }, []);
  const run = async (work: () => Promise<void>) => {
    setProblem(null);
    try {
      await work();
    } catch (error) {
      setProblem(error instanceof Error ? error.message : String(error));
    }
  };
  return (
    <>
      <SettingLine
        label="Protokoll für die Fehlersuche"
        description="NOVA schreibt mit, was sie in Live hört, was sie tut und was dabei schiefgeht. Deine Sätze stehen also darin, Diktiertes und Getipptes nicht. Die Datei bleibt auf diesem PC. Ausschalten löscht sie."
      >
        <div className="flex items-center gap-2">
          {on && (
            <Button size="sm" variant="secondary" onClick={() => void run(() => callNative<void>("fault_log_show"))}>
              Datei zeigen
            </Button>
          )}
          <Switch label="Protokoll für die Fehlersuche" checked={on ?? false} disabled={on === null} onChange={(next) => void run(async () => setOn((await callNative<boolean>("fault_log_set", { on: next })) === true))} />
        </div>
      </SettingLine>
      {problem && (
        <p role="alert" className="text-[12.5px] text-danger">
          {problem}
        </p>
      )}
    </>
  );
}
