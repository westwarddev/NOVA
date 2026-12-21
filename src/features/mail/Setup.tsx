import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { ArrowLeft, ArrowUpRight, Check, ChevronDown, ChevronRight, LockKeyhole } from "lucide-react";
import { motion } from "motion/react";
import { type ReactNode, useState } from "react";
import { MailIcon, NovaGlyph } from "@/components/icons";
import { Button } from "@/components/ui/Button";
import { notify, notifyError } from "@/features/notifications/store";
import { cn } from "@/lib/cn";
import { addAccount, checkBridge, type Kind, type MailStatus, openHelp, type Server, type SetupInput, STATUS_KEY } from "./api";
import { FIELD, Labelled } from "./parts";
import { groupAppPassword, guessServers, isAppPassword, looksLikeAddress } from "./words";

const CHOICES: { kind: Kind; title: string; text: string }[] = [
  { kind: "gmail", title: "Gmail", text: "In drei Schritten, etwa zwei Minuten" },
  { kind: "proton", title: "Proton Mail", text: "Über Protons Programm „Bridge“, mit bezahltem Tarif" },
  { kind: "other", title: "Anderes Postfach", text: "GMX, WEB.DE, Posteo, iCloud, deine eigene Domain …" },
];

interface SetupProps {
  /** A mailbox whose password has to be entered again. */
  again?: { kind: Kind; address: string; name: string };
  /** Shown as the way back, when there are mailboxes already. */
  onClose?: () => void;
  onDone: () => void;
}

/** Adding a mailbox: which one, then only what that one needs. */
export function Setup({ again, onClose, onDone }: SetupProps) {
  const [kind, setKind] = useState<Kind | null>(again?.kind ?? null);
  const back = kind && !again ? () => setKind(null) : onClose;

  return (
    <div className="mx-auto max-w-[620px] pt-2">
      {back && (
        <Button size="sm" variant="ghost" icon={<ArrowLeft size={14} aria-hidden />} onClick={back} className="-ml-3 mb-3">
          Zurück
        </Button>
      )}
      <motion.div key={kind ?? "choose"} initial={{ opacity: 0, y: 8 }} animate={{ opacity: 1, y: 0 }} transition={{ duration: 0.24, ease: [0.22, 1, 0.36, 1] }}>
        {kind === null ? <Choose onChoose={setKind} /> : <Connect kind={kind} again={again} onDone={onDone} />}
      </motion.div>
    </div>
  );
}

function Choose({ onChoose }: { onChoose: (kind: Kind) => void }) {
  return (
    <div className="glass rounded-widget p-8">
      <span className="accent-soft grid size-12 place-items-center rounded-[16px] text-accent-text">
        <MailIcon size={24} aria-hidden />
      </span>
      <h2 className="mt-5 text-[22px] font-semibold tracking-[-0.015em] text-fg">Deine Mails, ganz in Ruhe</h2>
      <p className="mt-1.5 max-w-[460px] text-[13.5px] leading-relaxed text-fg-muted">Lesen, kurz zusammenfassen lassen, antworten. Ohne Werbung und ohne Zählpixel. Wo liegt dein Postfach?</p>
      <ul className="mt-6 space-y-2.5">
        {CHOICES.map((choice) => (
          <li key={choice.kind}>
            <button
              type="button"
              onClick={() => onChoose(choice.kind)}
              className="group flex w-full items-center gap-4 rounded-[18px] border border-line bg-white/[0.03] px-5 py-4 text-left transition-[border-color,background-color] duration-200 ease-nova hover:border-line-strong hover:bg-white/[0.06]"
            >
              <span className="min-w-0 flex-1">
                <span className="block text-[14.5px] font-medium text-fg">{choice.title}</span>
                <span className="mt-0.5 block text-[12.5px] text-fg-muted">{choice.text}</span>
              </span>
              <ChevronRight size={16} aria-hidden className="shrink-0 text-fg-subtle transition-transform duration-200 ease-nova group-hover:translate-x-0.5" />
            </button>
          </li>
        ))}
      </ul>
      <Promises className="mt-6" />
    </div>
  );
}

/** What happens with mails and passwords, before anybody types one. */
function Promises({ className }: { className?: string }) {
  return (
    <ul className={cn("space-y-2 border-t border-line pt-5 text-[12.5px] leading-relaxed text-fg-muted", className)}>
      <li className="flex gap-2.5">
        <LockKeyhole size={14} aria-hidden className="mt-[3px] shrink-0 text-fg-subtle" />
        Dein Passwort liegt im Windows-Tresor auf diesem PC. NOVA spricht nur mit deinem Anbieter, immer verschlüsselt.
      </li>
      <li className="flex gap-2.5">
        <NovaGlyph size={14} aria-hidden className="mt-[3px] shrink-0 text-fg-subtle" />
        Die KI sieht nur Mails, nach denen du fragst. Von allein liest sie nichts.
      </li>
    </ul>
  );
}

function Connect({ kind, again, onDone }: { kind: Kind; again: SetupProps["again"]; onDone: () => void }) {
  const client = useQueryClient();
  const connect = useMutation({
    mutationFn: addAccount,
    onSuccess: (status: MailStatus) => {
      client.setQueryData(STATUS_KEY, status);
      notify("Dein Postfach ist verbunden", { kind: "success" });
      onDone();
    },
    // The password mustn't outlive the question, not even in a cache.
    gcTime: 0,
  });
  const form = { again, busy: connect.isPending, problem: connect.error?.message ?? null, onConnect: (setup: SetupInput) => connect.mutate(setup) };
  if (kind === "gmail") return <Gmail {...form} />;
  if (kind === "proton") return <Proton {...form} />;
  return <Other {...form} />;
}

interface FormProps {
  again: SetupProps["again"];
  busy: boolean;
  problem: string | null;
  onConnect: (setup: SetupInput) => void;
}

function Step({ number, title, done, children }: { number: number; title: string; done?: boolean; children: ReactNode }) {
  return (
    <li className="flex gap-4">
      <span aria-hidden className={cn("mt-px grid size-7 shrink-0 place-items-center rounded-full text-[12.5px] font-semibold", done ? "bg-success/15 text-success" : "accent-soft text-accent-text")}>
        {done ? <Check size={14} strokeWidth={2.6} /> : number}
      </span>
      <div className="min-w-0 flex-1">
        <h3 className="text-[14px] leading-7 font-medium text-fg">{title}</h3>
        {children}
      </div>
    </li>
  );
}

const STEP_TEXT = "text-[13px] leading-relaxed text-fg-muted";

function HelpButton({ page, children }: { page: Parameters<typeof openHelp>[0]; children: ReactNode }) {
  return (
    <Button size="sm" className="mt-2.5" onClick={() => void openHelp(page).catch((error) => notifyError("Die Seite ließ sich nicht öffnen", error))}>
      {children}
      <ArrowUpRight size={14} aria-hidden className="text-fg-subtle" />
    </Button>
  );
}

/** What went wrong, and the one button. */
function Finish({ problem, busy, ready }: { problem: string | null; busy: boolean; ready: boolean }) {
  return (
    <>
      {problem && (
        <p role="alert" className="mt-4 rounded-[14px] border border-danger/25 bg-danger/10 px-4 py-3 text-[13px] leading-relaxed text-fg">
          {problem}
        </p>
      )}
      <div className="mt-5 flex items-center justify-end gap-4">
        {busy && <p className="text-[12.5px] text-fg-muted">NOVA probiert Lesen und Senden aus. Das schickt noch nichts ab.</p>}
        <Button type="submit" variant="primary" disabled={!ready || busy}>
          {busy ? "Verbindet …" : "Verbinden"}
        </Button>
      </div>
    </>
  );
}

function Gmail({ again, busy, problem, onConnect }: FormProps) {
  const [address, setAddress] = useState(again?.address ?? "");
  const [name, setName] = useState(again?.name ?? "");
  const [password, setPassword] = useState("");
  const letters = password.replace(/ /g, "").length;
  const ready = looksLikeAddress(address) && isAppPassword(password);

  return (
    <form
      className="glass rounded-widget p-8"
      onSubmit={(event) => {
        event.preventDefault();
        if (ready) onConnect({ kind: "gmail", address, name, password });
      }}
    >
      <h2 className="text-[22px] font-semibold tracking-[-0.015em] text-fg">Gmail verbinden</h2>
      <p className="mt-1.5 text-[13.5px] leading-relaxed text-fg-muted">Google gibt NOVA dafür einen eigenen Schlüssel, ein App-Passwort. Dein richtiges Passwort bleibt bei dir, und den Schlüssel kannst du bei Google jederzeit wieder löschen.</p>
      <ol className="mt-7 space-y-6">
        <Step number={1} title="Bestätigung in zwei Schritten einschalten">
          <p className={STEP_TEXT}>Ohne sie gibt Google keine App-Passwörter her. Ist sie schon an, geht es gleich weiter.</p>
          <HelpButton page="two-step">Bei Google nachsehen</HelpButton>
        </Step>
        <Step number={2} title="App-Passwort erstellen">
          <p className={STEP_TEXT}>Gib ihm den Namen „NOVA“ und tipp auf „Erstellen“. Google zeigt dir dann 16 Buchstaben.</p>
          <HelpButton page="app-password">App-Passwörter öffnen</HelpButton>
        </Step>
        <Step number={3} title="Hier einfügen" done={ready}>
          <div className="mt-2 space-y-3.5">
            <Labelled label="Deine Gmail-Adresse">
              <input value={address} onChange={(event) => setAddress(event.target.value)} type="email" autoComplete="off" spellCheck={false} placeholder="name@gmail.com" className={FIELD} />
            </Labelled>
            <Labelled label="App-Passwort" hint={letters > 0 && letters < 16 ? `Noch ${16 - letters} von 16 Buchstaben fehlen.` : "16 Buchstaben. Die Lücken dazwischen sind egal."}>
              <input value={password} onChange={(event) => setPassword(groupAppPassword(event.target.value))} type="password" autoComplete="off" className={FIELD} />
            </Labelled>
            <NameField name={name} onChange={setName} />
          </div>
        </Step>
      </ol>
      <Finish problem={problem} busy={busy} ready={ready} />
    </form>
  );
}

function NameField({ name, onChange }: { name: string; onChange: (name: string) => void }) {
  return (
    <Labelled label="Dein Name" hint="So steht er bei den anderen. Darf auch leer bleiben.">
      <input value={name} onChange={(event) => onChange(event.target.value)} type="text" autoComplete="off" className={FIELD} />
    </Labelled>
  );
}

function Proton({ again, busy, problem, onConnect }: FormProps) {
  const [address, setAddress] = useState(again?.address ?? "");
  const [name, setName] = useState(again?.name ?? "");
  const [password, setPassword] = useState("");
  // Looks again while the user starts the Bridge.
  const bridge = useQuery({ queryKey: ["mail", "bridge"], queryFn: checkBridge, refetchInterval: (query) => (query.state.data?.imap && query.state.data.smtp ? 15_000 : 3_000), gcTime: 0 });
  const found = Boolean(bridge.data?.imap && bridge.data.smtp);
  const ready = found && looksLikeAddress(address) && password.trim() !== "";

  return (
    <form
      className="glass rounded-widget p-8"
      onSubmit={(event) => {
        event.preventDefault();
        if (ready) onConnect({ kind: "proton", address, name, password });
      }}
    >
      <h2 className="text-[22px] font-semibold tracking-[-0.015em] text-fg">Proton Mail verbinden</h2>
      <p className="mt-1.5 text-[13.5px] leading-relaxed text-fg-muted">Proton verschlüsselt deine Mails so, dass andere Programme nur über Protons eigenes „Bridge“ herankommen. Das gibt es nur mit einem bezahlten Proton-Tarif. Mit dem kostenlosen geht es leider nicht.</p>
      <p role="status" className={cn("mt-5 flex items-center gap-3 rounded-[14px] border px-4 py-3 text-[13px]", found ? "border-success/25 bg-success/[0.08] text-fg" : "border-line bg-white/[0.03] text-fg-muted")}>
        <span aria-hidden className={cn("size-2 shrink-0 rounded-full", found ? "bg-success" : "animate-pulse bg-warning motion-reduce:animate-none")} />
        {found ? "Bridge gefunden. Sie läuft auf diesem PC." : "Bridge nicht gefunden. NOVA schaut weiter nach, bis sie läuft."}
      </p>
      <ol className="mt-6 space-y-6">
        <Step number={1} title="Bridge installieren und anmelden" done={found}>
          {!found && (
            <>
              <p className={STEP_TEXT}>Lad sie bei Proton herunter und melde dich dort einmal mit deinem Proton-Konto an.</p>
              <HelpButton page="bridge">Bridge bei Proton</HelpButton>
            </>
          )}
        </Step>
        <Step number={2} title="Zugangsdaten aus der Bridge kopieren">
          <p className={cn(STEP_TEXT, "mb-3")}>Klick in der Bridge auf dein Konto. Bei „Mailbox details“ steht ein eigenes Passwort. Das brauchst du hier, nicht dein Proton-Passwort.</p>
          <div className="space-y-3.5">
            <Labelled label="Deine Proton-Adresse">
              <input value={address} onChange={(event) => setAddress(event.target.value)} type="email" autoComplete="off" spellCheck={false} placeholder="name@proton.me" className={FIELD} />
            </Labelled>
            <Labelled label="Passwort aus der Bridge">
              <input value={password} onChange={(event) => setPassword(event.target.value)} type="password" autoComplete="off" className={FIELD} />
            </Labelled>
            <NameField name={name} onChange={setName} />
          </div>
        </Step>
      </ol>
      <Finish problem={problem} busy={busy} ready={ready} />
    </form>
  );
}

function Other({ again, busy, problem, onConnect }: FormProps) {
  const [address, setAddress] = useState(again?.address ?? "");
  const [name, setName] = useState(again?.name ?? "");
  const [password, setPassword] = useState("");
  const [user, setUser] = useState("");
  const [own, setOwn] = useState<{ imap?: Server; smtp?: Server }>({});
  const [open, setOpen] = useState(false);
  const guess = guessServers(address);
  const imap = own.imap ?? guess.imap;
  const smtp = own.smtp ?? guess.smtp;
  const ready = looksLikeAddress(address) && password !== "" && imap.host !== "" && smtp.host !== "";

  return (
    <form
      className="glass rounded-widget p-8"
      onSubmit={(event) => {
        event.preventDefault();
        if (ready) onConnect({ kind: "other", address, name, password, user: user.trim() || undefined, imap, smtp });
      }}
    >
      <h2 className="text-[22px] font-semibold tracking-[-0.015em] text-fg">Anderes Postfach verbinden</h2>
      <p className="mt-1.5 text-[13.5px] leading-relaxed text-fg-muted">Das klappt mit fast jedem Anbieter. Bei GMX und WEB.DE musst du es vorher dort in den Einstellungen unter „POP3/IMAP“ erlauben. Bei iCloud brauchst du ein App-Passwort von Apple. Outlook.com und Hotmail gehen leider nicht, die lassen nur ihre eigene Anmeldung zu.</p>
      <div className="mt-6 space-y-3.5">
        <Labelled label="Deine Mail-Adresse">
          <input value={address} onChange={(event) => setAddress(event.target.value)} type="email" autoComplete="off" spellCheck={false} placeholder="name@beispiel.de" className={FIELD} />
        </Labelled>
        <Labelled label="Passwort">
          <input value={password} onChange={(event) => setPassword(event.target.value)} type="password" autoComplete="off" className={FIELD} />
        </Labelled>
        <NameField name={name} onChange={setName} />
      </div>
      <button type="button" aria-expanded={open} onClick={() => setOpen(!open)} className="mt-4 flex items-center gap-1.5 text-[13px] text-fg-muted transition-colors hover:text-fg">
        <ChevronDown size={14} aria-hidden className={cn("transition-transform duration-200", !open && "-rotate-90")} />
        Server selbst eintragen
      </button>
      {open && (
        <div className="mt-3 space-y-3.5 rounded-[16px] border border-line bg-white/[0.02] p-4">
          <ServerFields label="Empfang (IMAP)" server={imap} onChange={(next) => setOwn({ ...own, imap: next })} />
          <ServerFields label="Versand (SMTP)" server={smtp} onChange={(next) => setOwn({ ...own, smtp: next })} />
          <Labelled label="Benutzername" hint="Nur nötig, wenn er nicht deine Adresse ist.">
            <input value={user} onChange={(event) => setUser(event.target.value)} type="text" autoComplete="off" spellCheck={false} placeholder={address} className={FIELD} />
          </Labelled>
        </div>
      )}
      <Finish problem={problem} busy={busy} ready={ready} />
    </form>
  );
}

function ServerFields({ label, server, onChange }: { label: string; server: Server; onChange: (server: Server) => void }) {
  return (
    <fieldset>
      <legend className="mb-1.5 text-[12.5px] font-medium text-fg">{label}</legend>
      <div className="grid grid-cols-[minmax(0,1fr)_84px_128px] gap-2">
        <input aria-label={`${label}: Server`} value={server.host} onChange={(event) => onChange({ ...server, host: event.target.value })} spellCheck={false} placeholder="imap.beispiel.de" className={FIELD} />
        <input aria-label={`${label}: Port`} value={server.port || ""} onChange={(event) => onChange({ ...server, port: Math.min(65_535, Number(event.target.value.replace(/\D/g, ""))) })} inputMode="numeric" className={FIELD} />
        <select aria-label={`${label}: Verschlüsselung`} value={server.security} onChange={(event) => onChange({ ...server, security: event.target.value as Server["security"] })} className={cn(FIELD, "[&>option]:bg-canvas-raised")}>
          <option value="tls">SSL/TLS</option>
          <option value="starttls">STARTTLS</option>
        </select>
      </div>
    </fieldset>
  );
}
