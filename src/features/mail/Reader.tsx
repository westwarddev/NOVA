import { useQuery } from "@tanstack/react-query";
import { Archive, Download, EllipsisVertical, Inbox, MailOpen, Paperclip, Reply, ReplyAll, ShieldAlert, Star, Trash2, TriangleAlert } from "lucide-react";
import { NovaGlyph } from "@/components/icons";
import { type ReactNode, useEffect, useRef, useState } from "react";
import { Button, IconButton } from "@/components/ui/Button";
import { ConfirmDialog } from "@/components/ui/ConfirmDialog";
import { Menu } from "@/components/ui/Menu";
import { Skeleton } from "@/components/ui/Skeleton";
import { StatusMessage } from "@/components/ui/StatusMessage";
import { notifyError } from "@/features/notifications/store";
import { cn } from "@/lib/cn";
import { formatBytesDe } from "@/lib/format";
import { type Attachment, cancelAi, type Link, type Mail, openLink, type Person, type Place, saveAttachment, showAttachment, summarize, useMail } from "./api";
import { MailText } from "./MailText";
import { Face } from "./parts";
import { called, isMailto, linkWarning, longDate } from "./words";

interface ReaderProps {
  id: string;
  /** Who reads it when the user asks for a summary. */
  provider: string | null;
  onSeen: (mail: Mail) => void;
  onReply: (mail: Mail, everyone: boolean) => void;
  onMove: (mail: Mail, to: Place) => void;
  onStar: (mail: Mail, on: boolean) => void;
  onUnread: (mail: Mail) => void;
  onWriteTo: (address: string) => void;
  replying: boolean;
}

export function Reader({ id, provider, onSeen, ...actions }: ReaderProps) {
  const query = useMail(id);
  const mail = query.data;
  const seen = useRef<string | null>(null);
  // Only a mail the user really has in front of them counts as read.
  useEffect(() => {
    if (mail && seen.current !== mail.id) {
      seen.current = mail.id;
      if (mail.unread) onSeen(mail);
    }
  }, [mail, onSeen]);

  if (query.isError) return <StatusMessage error={query.error} subject="diese Mail" onRetry={() => void query.refetch()} />;
  if (!mail) return <Loading />;
  return <Opened key={mail.id} mail={mail} provider={provider} {...actions} />;
}

function Loading() {
  return (
    <div aria-busy="true" aria-label="Die Mail wird geladen" className="space-y-6 p-7">
      <Skeleton className="h-6 w-3/5" />
      <div className="flex gap-3">
        <Skeleton className="size-10 shrink-0 rounded-full" />
        <div className="flex-1 space-y-2 pt-1">
          <Skeleton className="h-3 w-40" />
          <Skeleton className="h-3 w-56" />
        </div>
      </div>
      <div className="max-w-[620px] space-y-3 pt-2">
        {["w-full", "w-11/12", "w-4/5", "w-full", "w-2/3"].map((width, index) => (
          // biome-ignore lint/suspicious/noArrayIndexKey: never changes
          <Skeleton key={index} className={cn("h-3.5", width)} />
        ))}
      </div>
    </div>
  );
}

function Opened({ mail, provider, onReply, onMove, onStar, onUnread, onWriteTo, replying }: Omit<ReaderProps, "id" | "onSeen"> & { mail: Mail }) {
  const heading = useRef<HTMLHeadingElement>(null);
  const [asked, setAsked] = useState<Link | null>(null);
  const [asking, setAsking] = useState(false);
  const others = [...mail.to, ...mail.cc].length > 1;
  // Asked for on a click, and kept as long as the mail is.
  const summary = useQuery({ queryKey: ["mail", "summary", mail.id], queryFn: () => summarize(mail.id), enabled: false, retry: false, staleTime: Number.POSITIVE_INFINITY });

  const follow = (index: number) => {
    const link = mail.links[index];
    if (!link) return;
    if (isMailto(link)) return onWriteTo(link.host);
    // What looks odd about a link is said before it opens.
    if (linkWarning(link)) {
      setAsked(link);
      setAsking(true);
    } else open(link);
  };
  const open = (link: Link) => void openLink(mail.id, mail.links.indexOf(link)).catch((error) => notifyError("Der Link ließ sich nicht öffnen", error));

  const files = mail.attachments.map((file, index) => ({ file, index })).filter(({ file }) => !file.inline);

  return (
    <article aria-labelledby="mail-subject" className="flex h-full min-h-0 flex-col">
      <div role="toolbar" aria-label="Was mit der Mail passieren soll" className="flex items-center gap-1 border-b border-line px-4 py-2.5">
        <Button size="sm" variant="primary" disabled={replying} icon={<Reply size={14} aria-hidden />} onClick={() => onReply(mail, false)}>
          Antworten
        </Button>
        {others && (
          <Button size="sm" variant="ghost" disabled={replying} icon={<ReplyAll size={15} aria-hidden />} onClick={() => onReply(mail, true)}>
            Allen
          </Button>
        )}
        <Button size="sm" variant="ghost" disabled={summary.isFetching} icon={<NovaGlyph size={14} aria-hidden className="text-accent-text" />} onClick={() => void summary.refetch()} title={provider ? `Schickt diese Mail an ${provider}` : undefined}>
          Kurz gesagt
        </Button>
        <span className="flex-1" />
        <IconButton label={mail.starred ? "Stern wegnehmen" : "Mit Stern markieren"} size="sm" aria-pressed={mail.starred} onClick={() => onStar(mail, !mail.starred)} className={cn(mail.starred && "text-warning hover:text-warning")}>
          <Star size={15} aria-hidden fill={mail.starred ? "currentColor" : "none"} />
        </IconButton>
        {mail.place === "inbox" && (
          <IconButton label="Archivieren" size="sm" onClick={() => onMove(mail, "archive")}>
            <Archive size={15} aria-hidden />
          </IconButton>
        )}
        {mail.place !== "trash" && (
          <IconButton label="In den Papierkorb" size="sm" onClick={() => onMove(mail, "trash")}>
            <Trash2 size={15} aria-hidden />
          </IconButton>
        )}
        <Menu
          label="Mehr"
          align="end"
          trigger={(props) => (
            <IconButton label="Mehr" size="sm" {...props}>
              <EllipsisVertical size={15} aria-hidden />
            </IconButton>
          )}
          entries={[
            { kind: "item", id: "unread", label: "Als ungelesen markieren", icon: <MailOpen size={14} aria-hidden />, onSelect: () => onUnread(mail) },
            ...(mail.place === "inbox" ? [] : [{ kind: "item" as const, id: "inbox", label: "In den Posteingang", icon: <Inbox size={14} aria-hidden />, onSelect: () => onMove(mail, "inbox") }]),
          ]}
        />
      </div>

      <div className="min-h-0 flex-1 overflow-y-auto px-7 pt-6 pb-8">
        <h2 ref={heading} id="mail-subject" className="max-w-[680px] text-[20px] leading-snug font-semibold tracking-[-0.012em] wrap-anywhere text-fg select-text">
          {mail.subject || "(kein Betreff)"}
        </h2>
        <Who mail={mail} />
        {mail.warnings.map((warning) => (
          <Warning key={warning} icon={<ShieldAlert size={16} aria-hidden />}>
            {warning === "name" ? (
              <>
                Der Name dieses Absenders gibt sich als eine andere Adresse aus. Geschickt hat die Mail in Wirklichkeit <strong className="font-semibold wrap-anywhere">{mail.from.address}</strong>.
              </>
            ) : (
              <>Dein Anbieter konnte nicht bestätigen, dass diese Mail wirklich von {mail.from.address} kommt. Sei vorsichtig mit Links und Anhängen.</>
            )}
          </Warning>
        ))}
        <Summary query={summary} provider={provider} />
        <div className="mt-6">
          {mail.blocks.length > 0 ? <MailText blocks={mail.blocks} links={mail.links} quotedFrom={mail.quotedFrom} onLink={follow} /> : <p className="text-[13.5px] text-fg-subtle">Diese Mail hat keinen Text{files.length > 0 ? ", nur Anhänge" : ""}.</p>}
        </div>
        {files.length > 0 && (
          <section aria-label="Anhänge" className="mt-7 max-w-[680px]">
            <ul className="flex flex-wrap gap-2">
              {files.map(({ file, index }) => (
                <File key={index} mail={mail.id} index={index} file={file} />
              ))}
            </ul>
          </section>
        )}
        <LeftOut mail={mail} />
      </div>

      <ConfirmDialog
        open={asking}
        title="Diesen Link öffnen?"
        description={asked ? `Dieser Link ${linkWarning(asked) ?? ""}. Wirklich geht es zu ${asked.host}. Öffne ihn nur, wenn du dem Absender traust.` : ""}
        confirmLabel="Trotzdem öffnen"
        cancelLabel="Lieber nicht"
        danger
        onConfirm={() => asked && open(asked)}
        onClose={() => setAsking(false)}
      />
    </article>
  );
}

const full = (person: Person) => (person.name ? `${person.name} <${person.address}>` : person.address);

/** Who wrote it, to whom and when; the addresses in full on a click. */
function Who({ mail }: { mail: Mail }) {
  const [open, setOpen] = useState(false);
  const all = [...mail.to, ...mail.cc];
  const answersElsewhere = mail.replyTo.some((person) => person.address.toLowerCase() !== mail.from.address.toLowerCase());
  return (
    <div className="mt-4 flex gap-3">
      <Face person={mail.from} size={40} />
      <div className="min-w-0 flex-1">
        <p className="flex flex-wrap items-baseline gap-x-2 text-[13.5px]">
          <span className="font-medium text-fg select-text">{called(mail.from)}</span>
          {mail.from.name && <span className="text-[12.5px] wrap-anywhere text-fg-subtle select-text">{mail.from.address}</span>}
        </p>
        <button type="button" aria-expanded={open} onClick={() => setOpen(!open)} className="mt-0.5 block max-w-full truncate text-left text-[12.5px] text-fg-muted transition-colors hover:text-fg">
          {all.length > 1 ? `An ${called(all[0]!)} und ${all.length - 1} weitere` : all[0] ? `An ${called(all[0])}` : "Ohne sichtbaren Empfänger"} · {longDate(mail.date)}
        </button>
        {open && (
          <dl className="mt-2 grid grid-cols-[auto_minmax(0,1fr)] gap-x-3 gap-y-1 text-[12.5px] wrap-anywhere text-fg-muted select-text">
            <dt className="text-fg-subtle">Von</dt>
            <dd>{full(mail.from)}</dd>
            {mail.to.length > 0 && (
              <>
                <dt className="text-fg-subtle">An</dt>
                <dd>{mail.to.map(full).join(", ")}</dd>
              </>
            )}
            {mail.cc.length > 0 && (
              <>
                <dt className="text-fg-subtle">Kopie</dt>
                <dd>{mail.cc.map(full).join(", ")}</dd>
              </>
            )}
            {answersElsewhere && (
              <>
                <dt className="text-warning">Antwort an</dt>
                <dd>{mail.replyTo.map(full).join(", ")}</dd>
              </>
            )}
          </dl>
        )}
      </div>
    </div>
  );
}

function Warning({ icon, children }: { icon: ReactNode; children: ReactNode }) {
  return (
    <p role="note" className="mt-4 flex max-w-[680px] gap-3 rounded-[14px] border border-warning/25 bg-warning/[0.08] px-4 py-3 text-[13px] leading-relaxed text-fg">
      <span className="mt-0.5 shrink-0 text-warning">{icon}</span>
      <span>{children}</span>
    </p>
  );
}

/** What the mail says in short, once it was asked for. */
function Summary({ query, provider }: { query: { data?: string; error: Error | null; isFetching: boolean }; provider: string | null }) {
  if (!query.isFetching && !query.data && !query.error) return null;
  return (
    <section aria-label="Kurz gesagt" aria-live="polite" className="mt-5 max-w-[680px] rounded-[18px] border border-accent/20 bg-accent/[0.08] px-5 py-4">
      <p className="flex items-center gap-2 text-[12px] font-semibold text-accent-text">
        <NovaGlyph size={13} aria-hidden /> Kurz gesagt
      </p>
      {query.isFetching ? (
        <div className="mt-3 flex items-end gap-4">
          <div aria-busy="true" aria-label="NOVA liest die Mail" className="flex-1 space-y-2.5">
            <Skeleton className="h-3.5 w-11/12" />
            <Skeleton className="h-3.5 w-3/5" />
          </div>
          <button type="button" onClick={() => void cancelAi()} className="text-[12.5px] text-fg-muted hover:text-fg">
            Abbrechen
          </button>
        </div>
      ) : query.error ? (
        <p className="mt-2 text-[13.5px] leading-relaxed text-fg-muted">{query.error.message}</p>
      ) : (
        <>
          <p className="mt-2 text-[14.5px] leading-relaxed text-fg select-text">{query.data}</p>
          {provider && <p className="mt-2.5 text-[11.5px] text-fg-subtle">Dafür ging diese Mail an {provider}. Die KI kann sich irren.</p>}
        </>
      )}
    </section>
  );
}

/** An attachment: saved to Downloads on a click, never opened by NOVA. */
function File({ mail, index, file }: { mail: string; index: number; file: Attachment }) {
  const [state, setState] = useState<"there" | "saving" | { id: string; name: string }>("there");
  const save = async () => {
    setState("saving");
    try {
      setState(await saveAttachment(mail, index));
    } catch (error) {
      setState("there");
      notifyError("Der Anhang ließ sich nicht speichern", error);
    }
  };
  const saved = typeof state === "object" ? state : null;
  return (
    <li className={cn("flex max-w-full items-center gap-3 rounded-[16px] border bg-white/[0.03] py-2 pr-2 pl-3.5", file.risky ? "border-warning/25" : "border-line")}>
      {file.risky ? <TriangleAlert size={16} aria-hidden className="shrink-0 text-warning" /> : <Paperclip size={15} aria-hidden className="shrink-0 text-fg-subtle" />}
      <span className="min-w-0">
        <span className="block truncate text-[13px] text-fg" title={file.name}>
          {file.name}
        </span>
        <span role={saved ? "status" : undefined} className={cn("block text-[11.5px]", file.risky ? "text-warning" : "text-fg-subtle")}>
          {saved ? "Liegt in deinen Downloads" : file.risky ? "Kann ein Programm starten. Nur wenn du es erwartest." : formatBytesDe(file.size)}
        </span>
      </span>
      {saved ? (
        <Button size="sm" variant="ghost" onClick={() => void showAttachment(saved.id).catch((error) => notifyError("Die Datei ließ sich nicht zeigen", error))}>
          Zeigen
        </Button>
      ) : (
        <IconButton label={`${file.name} in Downloads speichern`} size="sm" disabled={state === "saving"} onClick={() => void save()}>
          <Download size={15} aria-hidden className={cn(state === "saving" && "animate-pulse motion-reduce:animate-none")} />
        </IconButton>
      )}
    </li>
  );
}

/** What NOVA didn't show, so nobody misses a picture. */
function LeftOut({ mail }: { mail: Mail }) {
  const parts: string[] = [];
  if (mail.cut) parts.push("Die Mail ist sehr lang. Hier steht nur ihr Anfang.");
  if (mail.pictures > 0) parts.push(mail.pictures === 1 ? "Ein Bild hat NOVA nicht geladen." : `${mail.pictures} Bilder hat NOVA nicht geladen.`);
  if (mail.trackers > 0) parts.push(mail.trackers === 1 ? "Ein unsichtbares Zählpixel wurde entfernt." : `${mail.trackers} unsichtbare Zählpixel wurden entfernt.`);
  if (parts.length === 0) return null;
  return <p className="mt-7 max-w-[680px] text-[12px] text-fg-subtle">{parts.join(" ")}</p>;
}
