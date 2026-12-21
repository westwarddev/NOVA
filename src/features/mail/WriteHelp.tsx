import { Undo2 } from "lucide-react";
import { NovaGlyph } from "@/components/icons";
import { useEffect, useId, useRef, useState } from "react";
import { Button } from "@/components/ui/Button";
import { SegmentedControl } from "@/components/ui/SegmentedControl";
import { cn } from "@/lib/cn";
import { cancelAi, type Tone, write } from "./api";
import { TONES } from "./words";

interface WriteHelpProps {
  /** The user's usual tone; changed here it counts for this mail. */
  tone: Tone;
  provider: string | null;
  /** The mail answers another one, which NOVA reads for it. */
  answers: boolean;
  current: string;
  keep: () => Promise<string | null>;
  onWritten: (written: { subject: string | null; text: string }) => void;
  onBack: (before: string) => void;
}

/** "Was soll drinstehen?": a few words, and NOVA writes the mail for the user to go over. */
export function WriteHelp({ tone: usual, provider, answers, current, keep, onWritten, onBack }: WriteHelpProps) {
  const id = useId();
  const [wish, setWish] = useState("");
  const [tone, setTone] = useState<Tone>(usual);
  const [busy, setBusy] = useState(false);
  const [problem, setProblem] = useState<string | null>(null);
  const [before, setBefore] = useState<string | null>(null);
  const turn = useRef(0);

  useEffect(
    () => () => {
      // Closed while NOVA was writing: nobody waits for it any more.
      if (turn.current > 0) void cancelAi().catch(() => {});
      turn.current = -1;
    },
    [],
  );

  const run = async () => {
    if (!wish.trim() || busy) return;
    const mine = ++turn.current;
    const old = current;
    setBusy(true);
    setProblem(null);
    try {
      // NOVA reads whom it goes to and what it answers from the draft.
      const draft = await keep();
      if (!draft) throw new Error("Sag zuerst, an wen die Mail geht.");
      const written = await write(draft, wish, tone);
      if (turn.current !== mine) return;
      onWritten(written);
      setBefore(old);
      setWish("");
    } catch (error) {
      const text = error instanceof Error ? error.message : String(error);
      if (turn.current === mine && text !== "Abgebrochen.") setProblem(text);
    } finally {
      if (turn.current === mine) setBusy(false);
    }
  };

  const goes = answers ? "dein Wunsch und die Mail, auf die du antwortest," : "dein Wunsch, der Empfänger und was schon dasteht,";
  return (
    <div className="px-5 pt-5">
      <div className={cn("rounded-[20px] border bg-accent/[0.06] px-4 pt-3.5 pb-3 transition-colors duration-200", busy ? "border-accent/50" : "border-accent/20 focus-within:border-accent/50")}>
        <label htmlFor={id} className="flex items-center gap-2 text-[12.5px] font-medium text-accent-text">
          <NovaGlyph size={13} aria-hidden /> Was soll drinstehen?
        </label>
        <textarea
          id={id}
          value={wish}
          disabled={busy}
          rows={1}
          onChange={(event) => setWish(event.target.value)}
          onKeyDown={(event) => {
            if (event.key === "Enter" && !event.shiftKey && !event.ctrlKey) {
              event.preventDefault();
              void run();
            }
          }}
          placeholder={current.trim() ? "Kürzer, freundlicher, oder was noch fehlt …" : "Freitag passt, ich bringe die Pläne mit"}
          className="mt-1.5 block field-sizing-content max-h-40 w-full resize-none bg-transparent text-[14.5px] leading-relaxed text-fg outline-none select-text placeholder:text-fg-subtle disabled:opacity-60"
        />
        <div className="mt-3 flex flex-wrap items-center justify-between gap-x-3 gap-y-2">
          <SegmentedControl label="Ton" value={tone} options={TONES} onChange={setTone} />
          <div className="ml-auto flex items-center gap-1.5">
            {before !== null && !busy && (
              <Button
                size="sm"
                variant="ghost"
                icon={<Undo2 size={14} aria-hidden />}
                onClick={() => {
                  onBack(before);
                  setBefore(null);
                }}
              >
                Vorheriger Text
              </Button>
            )}
            {busy ? (
              <Button size="sm" onClick={() => void cancelAi()}>
                Abbrechen
              </Button>
            ) : (
              <Button size="sm" disabled={!wish.trim()} onClick={() => void run()}>
                Schreiben lassen
              </Button>
            )}
          </div>
        </div>
        <p role="status" className={cn("mt-3 border-t border-accent/15 pt-2.5 text-[11.5px] leading-relaxed", problem ? "text-danger" : "text-fg-subtle")}>
          {problem ??
            (busy ? "NOVA schreibt …" : `Dafür gehen ${goes} an ${provider ?? "deinen KI-Anbieter"}${tone === "mine" ? ", für deinen Stil auch der Anfang deiner letzten drei gesendeten Mails" : ""}. Gesendet wird dabei nichts.`)}
        </p>
      </div>
    </div>
  );
}
