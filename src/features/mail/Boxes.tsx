import { useQueryClient } from "@tanstack/react-query";
import { ChevronDown, Plus } from "lucide-react";
import { useState } from "react";
import { Button } from "@/components/ui/Button";
import { ConfirmDialog } from "@/components/ui/ConfirmDialog";
import { Dialog } from "@/components/ui/Dialog";
import { SegmentedControl } from "@/components/ui/SegmentedControl";
import { Switch } from "@/components/ui/Switch";
import { notifyError } from "@/features/notifications/store";
import { cn } from "@/lib/cn";
import { callNative } from "@/lib/native";
import { type Account, type MailStatus, STATUS_KEY, type Tone } from "./api";
import { FIELD, HEADING, Labelled } from "./parts";
import { KINDS, TONES } from "./words";

/** The mailboxes and the few things to set. What is rarely needed opens on a click. */
export function Boxes({ open, status, onClose, onAdd }: { open: boolean; status: MailStatus; onClose: () => void; onAdd: () => void }) {
  const client = useQueryClient();
  const [edited, setEdited] = useState<string | null>(null);
  const [removing, setRemoving] = useState<Account | null>(null);
  const [asking, setAsking] = useState(false);
  const [more, setMore] = useState(false);

  const run = async (trouble: string, command: string, args: Record<string, unknown>) => {
    try {
      client.setQueryData(STATUS_KEY, await callNative<MailStatus>(command, args));
    } catch (error) {
      notifyError(trouble, error);
      void client.invalidateQueries({ queryKey: STATUS_KEY });
    }
  };
  const set = (next: { notify?: boolean; tone?: Tone }) => {
    const wanted = { notify: next.notify ?? status.notify, tone: next.tone ?? status.tone };
    // The switch answers at once; what Rust kept comes right after.
    client.setQueryData(STATUS_KEY, { ...status, ...wanted });
    void run("Das ließ sich nicht speichern", "mail_settings_set", wanted);
  };

  return (
    <>
      <Dialog open={open} onClose={onClose} size="lg" title="Deine Postfächer">
        <ul className="space-y-2">
          {status.accounts.map((account) => (
            <li key={account.id} className="rounded-[16px] border border-line bg-white/[0.03]">
              <button type="button" aria-expanded={edited === account.id} onClick={() => setEdited(edited === account.id ? null : account.id)} className="flex w-full items-center gap-3 px-4 py-3 text-left">
                <span className="min-w-0 flex-1">
                  <span className="block truncate text-[13.5px] font-medium text-fg">{account.address}</span>
                  <span className="block text-[12px] text-fg-subtle">{KINDS[account.kind]}</span>
                </span>
                <ChevronDown size={15} aria-hidden className={cn("shrink-0 text-fg-subtle transition-transform duration-200", edited !== account.id && "-rotate-90")} />
              </button>
              {edited === account.id && (
                <Edit
                  account={account}
                  onSave={(name, signature) => void run("Das ließ sich nicht speichern", "mail_account_update", { id: account.id, name, signature })}
                  onRemove={() => {
                    setRemoving(account);
                    setAsking(true);
                  }}
                />
              )}
            </li>
          ))}
        </ul>
        <Button size="sm" variant="ghost" className="mt-2 -ml-2" icon={<Plus size={14} aria-hidden />} onClick={onAdd}>
          Postfach hinzufügen
        </Button>

        <div className="mt-4 flex items-center justify-between gap-6 border-t border-line pt-4">
          <div>
            <p className="text-[13.5px] font-medium text-fg">Bei neuen Mails Bescheid sagen</p>
            <p className="mt-0.5 text-[12.5px] leading-relaxed text-fg-muted">NOVA schaut alle paar Minuten nach, aber nie, während du im Vollbild spielst.</p>
          </div>
          <Switch label="Bei neuen Mails Bescheid sagen" checked={status.notify} onChange={(notify) => set({ notify })} />
        </div>

        <button type="button" aria-expanded={more} onClick={() => setMore(!more)} className="mt-5 flex items-center gap-1.5 text-[13px] text-fg-muted transition-colors hover:text-fg">
          <ChevronDown size={14} aria-hidden className={cn("transition-transform duration-200", !more && "-rotate-90")} />
          Mehr einstellen
        </button>
        {more && (
          <div className="mt-4 space-y-5">
            <div>
              <p className="mb-2 text-[13px] font-medium text-fg">So schreibt NOVA für dich</p>
              <SegmentedControl label="So schreibt NOVA für dich" value={status.tone} options={TONES} onChange={(tone) => set({ tone })} />
            </div>
            <Privacy provider={status.provider} />
          </div>
        )}
      </Dialog>
      <ConfirmDialog
        open={asking}
        danger
        title="Postfach entfernen?"
        description={removing ? `NOVA vergisst ${removing.address}, das Passwort dazu und die Entwürfe auf diesem PC. Deine Mails bleiben bei deinem Anbieter.` : ""}
        confirmLabel="Entfernen"
        cancelLabel="Behalten"
        onConfirm={() => removing && void run("Das Postfach ließ sich nicht entfernen", "mail_account_remove", { id: removing.id })}
        onClose={() => setAsking(false)}
      />
    </>
  );
}

function Edit({ account, onSave, onRemove }: { account: Account; onSave: (name: string, signature: string) => void; onRemove: () => void }) {
  const [name, setName] = useState(account.name);
  const [signature, setSignature] = useState(account.signature);
  const save = () => {
    if (name !== account.name || signature !== account.signature) onSave(name, signature);
  };
  return (
    <div className="space-y-3.5 border-t border-line px-4 pt-3.5 pb-4">
      <Labelled label="Dein Name" hint="So steht er bei den anderen.">
        <input value={name} onChange={(event) => setName(event.target.value)} onBlur={save} autoComplete="off" className={FIELD} />
      </Labelled>
      <Labelled label="Signatur" hint="Steht unter jeder neuen Mail aus diesem Postfach.">
        <textarea value={signature} onChange={(event) => setSignature(event.target.value)} onBlur={save} rows={3} className={cn(FIELD, "h-auto resize-none py-2.5 leading-relaxed")} />
      </Labelled>
      <Button size="sm" variant="danger" onClick={onRemove}>
        Postfach entfernen
      </Button>
    </div>
  );
}

/** What goes where, in plain words. */
function Privacy({ provider }: { provider: string | null }) {
  return (
    <section aria-label="Was mit deinen Mails passiert">
      <h3 className={HEADING}>Was mit deinen Mails passiert</h3>
      <ul className="mt-2.5 list-disc space-y-1.5 pl-4 text-[12.5px] leading-relaxed text-fg-muted marker:text-fg-subtle">
        <li>NOVA holt sie direkt von deinem Anbieter und behält sie nur im Arbeitsspeicher. Auf der Festplatte liegen nur deine Entwürfe, mit der Mail, auf die du antwortest.</li>
        <li>An {provider ?? "deinen KI-Anbieter"} geht eine Mail nur, wenn du „Kurz gesagt“ anklickst, dir eine Antwort schreiben lässt oder den Assistenten nach deinen Mails fragst. Anhänge gehen nie mit.</li>
        <li>„Wie ich sonst“ schickt zusätzlich den Anfang deiner letzten drei gesendeten Mails mit, damit NOVA deinen Ton trifft.</li>
        <li>Bilder aus Mails lädt NOVA nicht. So sieht niemand, ob und wann du gelesen hast.</li>
        <li>Gesendet wird nur, was du im Ganzen gesehen und bestätigt hast.</li>
      </ul>
    </section>
  );
}
