import { useQuery } from "@tanstack/react-query";
import { MailIcon, NovaGlyph } from "@/components/icons";
import { Button } from "@/components/ui/Button";
import { Skeleton } from "@/components/ui/Skeleton";
import { cn } from "@/lib/cn";
import { cancelAi, summarizeUnread } from "./api";

interface OverviewPaneProps {
  /** Null while it isn't known: another folder, a search, or nothing could be loaded. */
  unread: number | null;
  account: string | null;
  provider: string | null;
  onOpen: (id: string) => void;
}

/** Beside the list while no mail is open: room to breathe, and the unread ones in short on a click. */
export function OverviewPane({ unread, account, provider, onOpen }: OverviewPaneProps) {
  const overview = useQuery({ queryKey: ["mail", "overview", account], queryFn: () => summarizeUnread(account), enabled: false, retry: false, staleTime: Number.POSITIVE_INFINITY });
  const run = () => void overview.refetch();
  const some = unread ?? 0;

  if (overview.isFetching) {
    return (
      <div className="px-8 pt-9">
        <Title />
        <div role="status" aria-label="NOVA geht deine ungelesenen Mails durch" className="mt-5 max-w-[560px] space-y-6">
          <Skeleton className="h-4 w-4/5" />
          {["w-3/5", "w-4/5", "w-1/2"].map((width) => (
            <div key={width} className="space-y-2.5">
              <Skeleton className="h-3 w-1/3" />
              <Skeleton className={cn("h-3.5", width)} />
            </div>
          ))}
        </div>
        <Button size="sm" variant="ghost" className="mt-7 -ml-3" onClick={() => void cancelAi()}>
          Abbrechen
        </Button>
      </div>
    );
  }

  if (overview.data) {
    const { intro, mails, more } = overview.data;
    return (
      <div className="h-full overflow-y-auto px-8 pt-9 pb-8">
        <Title />
        <p className="mt-3 max-w-[560px] text-[18px] leading-relaxed tracking-[-0.005em] text-fg select-text">{intro}</p>
        <ul className="-mx-4 mt-5 max-w-[600px]">
          {mails.map((mail) => (
            <li key={mail.id}>
              <button type="button" onClick={() => onOpen(mail.id)} className="block w-full rounded-[16px] px-4 py-3 text-left transition-colors hover:bg-white/[0.045]">
                <span className="flex items-center gap-2 text-[12.5px] text-fg-subtle">
                  <span className="min-w-0 truncate">
                    <span className="font-medium text-fg-muted">{mail.from}</span> · {mail.subject || "(kein Betreff)"}
                  </span>
                  {mail.answer && <span className="accent-soft shrink-0 rounded-full px-2 py-px text-[11px] font-medium text-accent-text">Braucht dich</span>}
                </span>
                <span className="mt-1 block text-[14px] leading-relaxed text-fg">{mail.gist}</span>
              </button>
            </li>
          ))}
        </ul>
        <p className="mt-5 max-w-[560px] text-[11.5px] leading-relaxed text-fg-subtle">
          {more > 0 && `${more} weitere ungelesene sind nicht dabei. `}
          {provider && `Dafür ging der Anfang dieser Mails an ${provider}. `}Die KI kann sich irren.
        </p>
        <Button size="sm" variant="ghost" className="mt-3 -ml-3" onClick={run}>
          Neu zusammenfassen
        </Button>
      </div>
    );
  }

  return (
    <div className="flex h-full flex-col items-center justify-center px-8 text-center">
      <span className="accent-soft grid size-16 place-items-center rounded-[22px] text-accent-text">
        <MailIcon size={30} aria-hidden />
      </span>
      <p className="mt-5 text-[17px] font-semibold tracking-[-0.01em] text-fg">{unread === null ? "Was möchtest du lesen?" : unread === 0 ? "Alles gelesen" : unread === 1 ? "Eine ungelesene Mail" : `${unread} ungelesene Mails`}</p>
      <p className="mt-1 max-w-[320px] text-[13px] leading-relaxed text-fg-muted">{unread === null ? "Such dir links etwas aus." : unread === 0 ? "Such dir links eine Mail aus, oder genieß die Ruhe." : "Such dir links eine aus, oder lass dir erst sagen, was wichtig ist."}</p>
      {some > 0 && (
        <Button className="mt-5" icon={<NovaGlyph size={15} aria-hidden className="text-accent-text" />} onClick={run}>
          Kurz gesagt
        </Button>
      )}
      {some > 0 &&
        (overview.error ? (
          <p role="alert" className="mt-4 max-w-[360px] text-[13px] leading-relaxed text-danger">
            {overview.error.message}
          </p>
        ) : (
          <p className="mt-3 max-w-[300px] text-[11.5px] leading-relaxed text-fg-subtle">
            Schickt den Anfang deiner {some > 15 && "15 neuesten "}ungelesenen Mails an {provider ?? "deinen KI-Anbieter"}.
          </p>
        ))}
    </div>
  );
}

function Title() {
  return (
    <h2 className="flex items-center gap-2 text-[12.5px] font-semibold text-accent-text">
      <NovaGlyph size={14} aria-hidden /> Kurz gesagt
    </h2>
  );
}
