import { useQueryClient } from "@tanstack/react-query";
import { ChevronDown, Send, Trash2, TriangleAlert } from "lucide-react";
import { type KeyboardEvent, type ReactNode, useCallback, useEffect, useRef, useState } from "react";
import { Button, IconButton } from "@/components/ui/Button";
import { ConfirmDialog } from "@/components/ui/ConfirmDialog";
import { notifyError } from "@/features/notifications/store";
import { cn } from "@/lib/cn";
import { type Account, closeDraft, deleteDraft, type Draft, type DraftEdit, DRAFTS_KEY, type Going, type Preview, previewSend, saveDraft, send, type Tone } from "./api";
import { SendQuestion } from "./SendQuestion";
import { WriteHelp } from "./WriteHelp";
import { shortDate } from "./words";

const LINE = "h-full min-w-0 flex-1 bg-transparent text-[13.5px] text-fg outline-none select-text placeholder:text-fg-subtle";
const SAVE_AFTER_MS = 700;

/** An answer or a kept draft; one without an id is kept with the first letter typed. */
export type Start = DraftEdit & Partial<Pick<Draft, "answers" | "problem">>;

interface ComposerProps {
  start: Start;
  accounts: Account[];
  tone: Tone;
  provider: string | null;
  onSaved: (draft: Draft) => void;
  onGoing: (going: Going) => void;
  onClose: () => void;
}

const words = (error: unknown) => (error instanceof Error ? error.message : String(error));
const isEmpty = (draft: DraftEdit) => !`${draft.to}${draft.cc}${draft.bcc}${draft.subject}${draft.text}`.trim();

/**
 * Writing a mail. Everything typed is kept as a draft by itself. NOVA only ever writes into
 * the text field; sending goes through the question that shows the whole mail.
 */
export function Composer({ start, accounts, tone, provider, onSaved, onGoing, onClose }: ComposerProps) {
  const client = useQueryClient();
  const [edit, setEdit] = useState<DraftEdit>(() => ({ id: start.id, account: start.account, to: start.to, cc: start.cc, bcc: start.bcc, subject: start.subject, text: start.text, quote: start.quote }));
  const [copies, setCopies] = useState(start.cc !== "" || start.bcc !== "");
  const [kept, setKept] = useState<"no" | "saving" | "yes" | "failed">(start.id ? "yes" : "no");
  const [preview, setPreview] = useState<Preview | null>(null);
  const [showing, setShowing] = useState(false);
  const [checking, setChecking] = useState(false);
  const [problem, setProblem] = useState<string | null>(start.problem ?? null);
  const [dropping, setDropping] = useState(false);
  const text = useRef<HTMLTextAreaElement>(null);
  /** Sent or thrown away: nothing is kept any more. */
  const gone = useRef(false);

  // One save after the other, always of the newest words.
  const latest = useRef(edit);
  latest.current = edit;
  const stored = useRef(start.id ? JSON.stringify(edit) : "");
  const line = useRef<Promise<string | null>>(Promise.resolve(start.id ?? null));
  const tell = useRef(onSaved);
  tell.current = onSaved;

  const keep = useCallback((): Promise<string | null> => {
    const before = line.current;
    const next = (async () => {
      const id = await before.catch(() => latest.current.id ?? null);
      const now: DraftEdit = { ...latest.current, id: id ?? undefined };
      if (gone.current || JSON.stringify(now) === stored.current || (!id && isEmpty(now))) return id;
      setKept("saving");
      try {
        const saved = await saveDraft(now);
        // A new draft comes back with the mailbox's signature below it.
        stored.current = JSON.stringify({ ...now, id: saved.id, text: id ? now.text : saved.text });
        if (!id) setEdit((current) => ({ ...current, id: saved.id, text: current.text === now.text ? saved.text : current.text }));
        setKept("yes");
        tell.current(saved);
        void client.invalidateQueries({ queryKey: DRAFTS_KEY });
        return saved.id;
      } catch (error) {
        setKept("failed");
        throw error;
      }
    })();
    line.current = next;
    return next;
  }, [client]);

  const change = (part: Partial<DraftEdit>) => {
    setEdit((before) => ({ ...before, ...part }));
    setProblem(null);
  };

  useEffect(() => {
    // An untouched new mail is nothing worth keeping.
    if (JSON.stringify(edit) === stored.current || (!edit.id && isEmpty(edit))) return;
    const timer = setTimeout(() => void keep().catch(() => {}), SAVE_AFTER_MS);
    return () => clearTimeout(timer);
  }, [edit, keep]);

  // Leaving keeps what is there, and files a copy in the mailbox's own drafts folder.
  useEffect(
    () => () => {
      if (gone.current) return;
      void keep()
        .then((id) => (id ? closeDraft(id) : undefined))
        .catch(() => {});
    },
    [keep],
  );

  const addressed = start.to !== "";
  useEffect(() => {
    if (!addressed) return;
    text.current?.focus();
    text.current?.setSelectionRange(0, 0);
  }, [addressed]);

  const check = async () => {
    setChecking(true);
    setProblem(null);
    try {
      const id = await keep();
      if (!id) throw new Error("Da steht noch nichts.");
      setPreview(await previewSend(id));
      setShowing(true);
    } catch (error) {
      setProblem(words(error));
    } finally {
      setChecking(false);
    }
  };

  const go = async (ticket: string) => {
    try {
      const going = await send(ticket);
      gone.current = true;
      onGoing(going);
      onClose();
    } catch (error) {
      setProblem(words(error));
    } finally {
      setShowing(false);
    }
  };

  const drop = async () => {
    gone.current = true;
    const id = await line.current.catch(() => latest.current.id ?? null);
    if (id) await deleteDraft(id).catch((error) => notifyError("Der Entwurf ließ sich nicht löschen", error));
    void client.invalidateQueries({ queryKey: DRAFTS_KEY });
    onClose();
  };

  const onKeyDown = (event: KeyboardEvent) => {
    if (event.key === "Enter" && (event.ctrlKey || event.metaKey)) {
      event.preventDefault();
      void check();
    }
  };

  return (
    <section aria-label={start.answers ? "Antwort schreiben" : "Neue Mail schreiben"} className="flex h-full min-h-0 flex-col" onKeyDown={onKeyDown}>
      <div className="min-h-0 flex-1 overflow-y-auto">
        <div className="divide-y divide-line border-b border-line px-6">
          {accounts.length > 1 && (
            <Line label="Von">
              <select value={edit.account} disabled={Boolean(start.answers)} onChange={(event) => change({ account: event.target.value })} className={cn(LINE, "-ml-1 disabled:opacity-100 [&>option]:bg-canvas-raised")}>
                {accounts.map((account) => (
                  <option key={account.id} value={account.id}>
                    {account.address}
                  </option>
                ))}
              </select>
            </Line>
          )}
          <Line
            label="An"
            after={
              !copies && (
                <button type="button" onClick={() => setCopies(true)} className="shrink-0 text-[12.5px] text-fg-subtle transition-colors hover:text-fg">
                  Kopie
                </button>
              )
            }
          >
            <input aria-label="An" value={edit.to} onChange={(event) => change({ to: event.target.value })} autoFocus={!addressed} autoComplete="off" spellCheck={false} placeholder="name@beispiel.de" className={LINE} />
          </Line>
          {copies && (
            <>
              <Line label="Kopie">
                <input aria-label="Kopie" value={edit.cc} onChange={(event) => change({ cc: event.target.value })} autoComplete="off" spellCheck={false} className={LINE} />
              </Line>
              <Line label="Blindkopie">
                <input aria-label="Blindkopie" value={edit.bcc} onChange={(event) => change({ bcc: event.target.value })} autoComplete="off" spellCheck={false} placeholder="Sieht sonst niemand" className={LINE} />
              </Line>
            </>
          )}
          <Line label="Betreff">
            <input aria-label="Betreff" value={edit.subject} onChange={(event) => change({ subject: event.target.value })} autoComplete="off" className={LINE} />
          </Line>
        </div>

        <WriteHelp
          tone={tone}
          provider={provider}
          answers={Boolean(start.answers)}
          current={edit.text}
          keep={keep}
          onWritten={(written) => change({ text: written.text, ...(written.subject && !start.answers ? { subject: written.subject } : {}) })}
          onBack={(before) => change({ text: before })}
        />

        <textarea
          ref={text}
          value={edit.text}
          onChange={(event) => change({ text: event.target.value })}
          aria-label="Text der Mail"
          placeholder="Deine Mail …"
          className="block field-sizing-content min-h-[180px] w-full resize-none bg-transparent px-6 pt-5 pb-6 text-[14px] leading-[1.65] text-fg outline-none select-text placeholder:text-fg-subtle"
        />
        {start.answers && <Quoted answers={start.answers} on={edit.quote} onChange={(quote) => change({ quote })} />}
      </div>

      {problem && (
        <p role="alert" className="flex gap-2.5 border-t border-line bg-danger/[0.08] px-6 py-3 text-[13px] leading-relaxed text-fg">
          <TriangleAlert size={15} aria-hidden className="mt-0.5 shrink-0 text-danger" />
          {problem}
        </p>
      )}
      <footer className="flex items-center gap-3 border-t border-line px-4 py-3">
        <Button variant="primary" size="sm" disabled={checking} icon={<Send size={14} aria-hidden />} onClick={() => void check()}>
          Senden …
        </Button>
        <p role="status" className="min-w-0 flex-1 truncate text-[12px] text-fg-subtle">
          {kept === "saving" ? "Speichert …" : kept === "yes" ? "Als Entwurf gespeichert" : kept === "failed" ? "Noch nicht gespeichert" : ""}
        </p>
        <IconButton label="Entwurf löschen" size="sm" onClick={() => (isEmpty(edit) ? void drop() : setDropping(true))}>
          <Trash2 size={15} aria-hidden />
        </IconButton>
        <Button size="sm" variant="ghost" onClick={onClose}>
          Schließen
        </Button>
      </footer>

      <SendQuestion preview={preview} open={showing} onClose={() => setShowing(false)} onSend={go} />
      <ConfirmDialog open={dropping} danger title="Entwurf löschen?" description="Was du geschrieben hast, ist dann weg." confirmLabel="Löschen" cancelLabel="Behalten" onConfirm={() => void drop()} onClose={() => setDropping(false)} />
    </section>
  );
}

function Line({ label, after, children }: { label: string; after?: ReactNode; children: ReactNode }) {
  return (
    <div className="flex h-11 items-center gap-3">
      <span aria-hidden className="w-[74px] shrink-0 text-[12.5px] text-fg-subtle">
        {label}
      </span>
      {children}
      {after}
    </div>
  );
}

/** The mail that is answered: below the own text like everywhere, or left out. */
function Quoted({ answers, on, onChange }: { answers: NonNullable<Draft["answers"]>; on: boolean; onChange: (on: boolean) => void }) {
  const [open, setOpen] = useState(false);
  return (
    <div className="mx-5 mb-5 rounded-[16px] border border-line bg-white/[0.02]">
      <div className="flex items-center gap-3 py-2 pr-3.5 pl-2.5">
        <button type="button" aria-expanded={open} onClick={() => setOpen(!open)} className="flex min-w-0 flex-1 items-center gap-1.5 text-[12.5px] text-fg-muted transition-colors hover:text-fg">
          <ChevronDown size={14} aria-hidden className={cn("shrink-0 transition-transform duration-200", !open && "-rotate-90")} />
          <span className="truncate">
            Mail von {answers.who}, {shortDate(answers.date)}
          </span>
        </button>
        <label className="flex shrink-0 cursor-pointer items-center gap-2 text-[12.5px] text-fg-muted">
          <input type="checkbox" checked={on} onChange={(event) => onChange(event.target.checked)} className="nova-tick size-[17px]" />
          Mitschicken
        </label>
      </div>
      {open && <p className="max-h-64 overflow-y-auto border-t border-line px-4 py-3 text-[13px] leading-relaxed whitespace-pre-wrap wrap-anywhere text-fg-muted select-text">{answers.text}</p>}
    </div>
  );
}
