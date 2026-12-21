import { Send, TriangleAlert } from "lucide-react";
import { Fragment, useState } from "react";
import { Button } from "@/components/ui/Button";
import { Dialog } from "@/components/ui/Dialog";
import { cn } from "@/lib/cn";
import type { Preview } from "./api";
import { HEADING } from "./parts";

interface SendQuestionProps {
  preview: Preview | null;
  open: boolean;
  onClose: () => void;
  onSend: (ticket: string) => Promise<void>;
}

/** The question before anything leaves: whom it is from, everybody who gets it, and every word of it. */
export function SendQuestion({ preview, open, onClose, onSend }: SendQuestionProps) {
  const [busy, setBusy] = useState(false);
  if (!preview) return null;
  const people: [string, string[]][] = [
    ["Von", [preview.from]],
    ["An", preview.to],
    ["Kopie", preview.cc],
    ["Blindkopie", preview.bcc],
  ];
  return (
    <Dialog
      open={open}
      onClose={onClose}
      size="lg"
      title="So geht die Mail raus"
      description="Danach hast du noch 10 Sekunden, um sie zurückzuholen."
      footer={
        <>
          <Button size="sm" variant="ghost" onClick={onClose} data-autofocus>
            Noch nicht
          </Button>
          <Button
            size="sm"
            variant="primary"
            disabled={busy}
            icon={<Send size={14} aria-hidden />}
            onClick={() => {
              setBusy(true);
              void onSend(preview.ticket).finally(() => setBusy(false));
            }}
          >
            Jetzt senden
          </Button>
        </>
      }
    >
      {preview.notes.length > 0 && (
        <ul className="mb-4 space-y-1.5 rounded-[14px] border border-warning/25 bg-warning/[0.08] px-4 py-3 text-[13px] leading-relaxed text-fg">
          {preview.notes.map((note) => (
            <li key={note} className="flex gap-2.5">
              <TriangleAlert size={14} aria-hidden className="mt-1 shrink-0 text-warning" />
              <span className="min-w-0 wrap-anywhere">{note}</span>
            </li>
          ))}
        </ul>
      )}
      <dl className="grid grid-cols-[auto_minmax(0,1fr)] gap-x-5 gap-y-2 text-[13px]">
        {people
          .filter(([, list]) => list.length > 0)
          .map(([label, list]) => (
            <Fragment key={label}>
              <dt className="text-fg-subtle">{label}</dt>
              <dd className="wrap-anywhere text-fg select-text">{list.join(", ")}</dd>
            </Fragment>
          ))}
        <dt className="text-fg-subtle">Betreff</dt>
        <dd className="font-medium wrap-anywhere text-fg select-text">{preview.subject || "(keiner)"}</dd>
      </dl>
      <p className={cn(HEADING, "mt-5 mb-2")}>Text</p>
      {/* A tab stop: long mails have to scroll with the keyboard, too. */}
      <section tabIndex={0} aria-label="Text der Mail" className="max-h-[38vh] overflow-y-auto rounded-[16px] border border-line bg-black/20 px-4 py-3.5 text-[13.5px] leading-[1.65] whitespace-pre-wrap wrap-anywhere text-fg select-text">
        {preview.text}
      </section>
    </Dialog>
  );
}
