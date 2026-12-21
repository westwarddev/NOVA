import { listen } from "@tauri-apps/api/event";
import { useQueryClient } from "@tanstack/react-query";
import { Check, ChevronDown, PenLine, RefreshCw, Search, Settings2, TriangleAlert, X } from "lucide-react";
import { useCallback, useEffect, useMemo, useState } from "react";
import { Page, PageHeader } from "@/components/layout/PageHeader";
import { Button, IconButton } from "@/components/ui/Button";
import { Menu } from "@/components/ui/Menu";
import { SegmentedControl } from "@/components/ui/SegmentedControl";
import { Skeleton } from "@/components/ui/Skeleton";
import { StatusMessage } from "@/components/ui/StatusMessage";
import { notifyError } from "@/features/notifications/store";
import { cn } from "@/lib/cn";
import { isDesktop } from "@/lib/native";
import {
  type Account,
  DRAFTS_KEY,
  type Filter,
  loadDrafts,
  type Mail,
  type MailStatus,
  mark,
  move,
  type Place,
  refreshLists,
  reply,
  type Row,
  SUPERSEDED,
  takeShown,
  type Trouble,
  undoMove,
  useDrafts,
  useLocalChange,
  useMailList,
  useMailStatus,
  useMailSync,
} from "./api";
import { Boxes } from "./Boxes";
import { Composer, type Start } from "./Composer";
import { DraftList, ListLoading, MailList, Nothing } from "./MailList";
import { type Done, Outgoing, useOutgoing } from "./Outgoing";
import { OverviewPane } from "./OverviewPane";
import { Reader } from "./Reader";
import { Setup } from "./Setup";
import { PLACES } from "./words";

/**
 * Mail (NOVA 2.0): the list, the mail beside it, nothing else. Looking marks a mail as read
 * only when it is open here; deleting moves to the trash; sending always shows the whole mail
 * first. What the AI gets to see it gets on a click.
 */
export default function MailPage() {
  const status = useMailStatus();
  useMailSync();
  const [adding, setAdding] = useState<{ again?: Pick<Account, "kind" | "address" | "name"> } | null>(null);

  if (!status.data) {
    return (
      <Page>
        <PageHeader title="Mail" />
        {status.isError ? (
          <div className="glass rounded-widget p-6">
            <StatusMessage error={status.error} subject="deine Mails" onRetry={() => void status.refetch()} />
          </div>
        ) : (
          <Skeleton className="h-[420px] rounded-widget" />
        )}
      </Page>
    );
  }
  if (adding || status.data.accounts.length === 0) {
    return (
      <Page>
        <PageHeader title="Mail" />
        <Setup key={adding?.again?.address ?? "new"} again={adding?.again} onClose={adding ? () => setAdding(null) : undefined} onDone={() => setAdding(null)} />
      </Page>
    );
  }
  return <Mailbox status={status.data} onAdd={(again) => setAdding({ again })} />;
}

type Pane = { kind: "none" } | { kind: "mail"; id: string } | { kind: "write"; key: string; start: Start; /** The mail it was started from: shown again afterwards. */ from?: string };

const FILTERS: { value: Filter; label: string }[] = [
  { value: "all", label: "Alle" },
  { value: "unread", label: "Ungelesen" },
  { value: "starred", label: "Markiert" },
];
const NONE: readonly never[] = [];

function Mailbox({ status, onAdd }: { status: MailStatus; onAdd: (again?: Pick<Account, "kind" | "address" | "name">) => void }) {
  const client = useQueryClient();
  const change = useLocalChange();
  const { accounts } = status;
  const [chosen, setChosen] = useState<string | null>(null);
  // A mailbox that was removed meanwhile means all of them.
  const account = accounts.some((one) => one.id === chosen) ? chosen : null;
  const [place, setPlace] = useState<Place | "drafts">("inbox");
  const [filter, setFilter] = useState<Filter>("all");
  const [typed, setTyped] = useState("");
  const words = typed.trim().length > 1 ? typed.trim() : "";
  const [pane, setPane] = useState<Pane>({ kind: "none" });
  const [boxes, setBoxes] = useState(false);
  const [done, setDone] = useState<Done | null>(null);
  const [replying, setReplying] = useState(false);

  const inDrafts = place === "drafts" && !words;
  const list = useMailList({ account, place: place === "drafts" ? "inbox" : place, filter: place === "inbox" ? filter : "all", words }, !inDrafts);
  const drafts = useDrafts();
  const pages = list.data?.pages;
  const rows = useMemo(() => {
    const seen = new Set<string>();
    // A mail that came in meanwhile shifts the pages: none is shown twice.
    return (pages ?? NONE).flatMap((page) => page.rows).filter((row) => !seen.has(row.id) && seen.add(row.id));
  }, [pages]);
  const troubles = pages?.[0]?.troubles ?? [];
  const unread = words || place !== "inbox" || list.isError || troubles.length === accounts.length ? null : (pages?.[0]?.unread ?? null);
  const keptDrafts = (drafts.data ?? []).filter((draft) => !account || draft.account === account);

  const openDraft = useCallback(
    async (id: string) => {
      const all = await client.fetchQuery({ queryKey: DRAFTS_KEY, queryFn: loadDrafts, staleTime: 0 }).catch(() => []);
      const draft = all.find((one) => one.id === id);
      if (draft) setPane({ kind: "write", key: `${draft.id}-${Date.now()}`, start: draft });
    },
    [client],
  );
  const outgoing = useOutgoing(useCallback((draft: string) => void openDraft(draft), [openDraft]));

  // The dock or a notification asks for a mail, or the assistant for the page.
  useEffect(() => {
    const take = () =>
      takeShown()
        .then((id) => id && setPane({ kind: "mail", id }))
        .catch(() => {});
    void take();
    if (!isDesktop()) return;
    const stop = listen("mail://show", () => void take());
    return () => void stop.then((unlisten) => unlisten());
  }, []);

  const write = (part: Partial<Start> = {}, from?: string) => {
    const start: Start = { account: account ?? accounts[0]!.id, to: "", cc: "", bcc: "", subject: "", text: "", quote: false, ...part };
    setPane({ kind: "write", key: `new-${Date.now()}`, start, from });
  };

  const setMark = useCallback(
    async (id: string, what: "unread" | "starred", on: boolean) => {
      change(id, { [what]: on });
      try {
        await mark(id, what === "unread" ? "read" : "starred", what === "unread" ? !on : on);
      } catch (error) {
        change(id, { [what]: !on });
        notifyError("Das ließ sich nicht merken", error);
      }
    },
    // biome-ignore lint/correctness/useExhaustiveDependencies: `change` only wraps the client, which never changes
    [],
  );
  const onSeen = useCallback((mail: Mail) => void setMark(mail.id, "unread", false), [setMark]);

  const onMove = async (mail: Mail, to: Place) => {
    const at = rows.findIndex((row) => row.id === mail.id);
    const next = rows[at + 1] ?? rows[at - 1];
    change(mail.id, null);
    setPane(next ? { kind: "mail", id: next.id } : { kind: "none" });
    try {
      const undo = await move(mail.id, to);
      setDone({
        key: `${mail.id}-${Date.now()}`,
        text: to === "trash" ? "Im Papierkorb" : to === "archive" ? "Archiviert" : "Im Posteingang",
        undo: undo
          ? () =>
              void undoMove(undo)
                .catch((error) => notifyError("Das ließ sich nicht zurückholen", error))
                .finally(() => void refreshLists(client))
          : null,
      });
    } catch (error) {
      notifyError("Die Mail ließ sich nicht verschieben", error);
      void refreshLists(client);
    }
  };

  const onReply = async (mail: Mail, everyone: boolean) => {
    setReplying(true);
    try {
      const draft = await reply(mail.id, everyone);
      setPane({ kind: "write", key: draft.id, start: draft, from: mail.id });
    } catch (error) {
      notifyError("Die Antwort ließ sich nicht anfangen", error);
    } finally {
      setReplying(false);
    }
  };

  const go = (next: Place | "drafts") => {
    setPlace(next);
    setTyped("");
    setPane({ kind: "none" });
  };
  const openRow = (row: Row) => setPane({ kind: "mail", id: row.id });
  const selected = pane.kind === "mail" ? pane.id : pane.kind === "write" ? (pane.start.id ?? null) : null;
  const boxName = accounts.length > 1 && !account ? (id: string) => accounts.find((one) => one.id === id)?.address ?? "" : null;

  return (
    <Page>
      <PageHeader
        title="Mail"
        actions={
          <>
            {accounts.length > 1 && (
              <Menu
                label="Postfach"
                align="end"
                trigger={(props) => (
                  <Button size="sm" variant="ghost" {...props}>
                    <span className="max-w-52 truncate">{accounts.find((one) => one.id === account)?.address ?? "Alle Postfächer"}</span>
                    <ChevronDown size={14} aria-hidden />
                  </Button>
                )}
                entries={[{ id: "all", address: "Alle Postfächer" }, ...accounts].map((one) => {
                  const value = one.id === "all" ? null : one.id;
                  return { kind: "item" as const, id: one.id, label: one.address, checked: account === value, icon: account === value ? <Check size={14} aria-hidden /> : undefined, onSelect: () => setChosen(value) };
                })}
              />
            )}
            <IconButton label="Postfächer und Einstellungen" onClick={() => setBoxes(true)}>
              <Settings2 size={17} aria-hidden />
            </IconButton>
            <Button size="sm" variant="primary" icon={<PenLine size={14} aria-hidden />} onClick={() => write()}>
              Neue Mail
            </Button>
          </>
        }
      />

      <div className="grid h-[calc(100vh-10.4rem)] min-h-[460px] grid-cols-[312px_minmax(0,1fr)] gap-4 min-[1180px]:grid-cols-[368px_minmax(0,1fr)]">
        <section aria-label={words ? "Suche" : PLACES[place]} className="glass flex min-h-0 flex-col overflow-hidden rounded-widget">
          <header className="space-y-3 border-b border-line px-4 pt-3.5 pb-3">
            <div className="flex h-8 items-center gap-1">
              <Menu
                label="Ordner"
                trigger={(props) => (
                  <button type="button" {...props} className="-ml-2 flex h-8 items-center gap-1.5 rounded-full px-2.5 text-[15px] font-semibold text-fg transition-colors hover:bg-white/[0.06]">
                    {words ? "Suche" : PLACES[place]}
                    <ChevronDown size={14} aria-hidden className="text-fg-subtle" />
                  </button>
                )}
                entries={(Object.keys(PLACES) as (Place | "drafts")[]).map((id) => ({
                  kind: "item" as const,
                  id,
                  label: id === "drafts" && keptDrafts.length > 0 ? `${PLACES[id]} (${keptDrafts.length})` : PLACES[id],
                  checked: place === id,
                  icon: place === id ? <Check size={14} aria-hidden /> : undefined,
                  onSelect: () => go(id),
                }))}
              />
              {unread !== null && unread > 0 && (
                <span className="accent-soft rounded-full px-2 py-px text-[11.5px] font-semibold text-accent-text tabular-nums" title={`${unread} ungelesen`}>
                  {unread}
                  <span className="sr-only"> ungelesen</span>
                </span>
              )}
              <span className="flex-1" />
              <IconButton label="Neu laden" size="sm" disabled={list.isFetching} onClick={() => void refreshLists(client)}>
                <RefreshCw size={14} aria-hidden className={cn(list.isFetching && "animate-spin motion-reduce:animate-none")} />
              </IconButton>
            </div>
            <div className="flex h-9 items-center gap-2.5 rounded-full border border-line bg-white/[0.04] px-3.5 transition-colors focus-within:border-accent/60">
              <Search size={14} aria-hidden className="shrink-0 text-fg-subtle" />
              <input
                type="search"
                aria-label="Mails durchsuchen"
                value={typed}
                onChange={(event) => setTyped(event.target.value)}
                onKeyDown={(event) => event.key === "Escape" && setTyped("")}
                placeholder="Suchen"
                className="h-full min-w-0 flex-1 bg-transparent text-[13px] text-fg outline-none select-text placeholder:text-fg-subtle [&::-webkit-search-cancel-button]:hidden"
              />
              {typed && (
                <button type="button" aria-label="Suche leeren" onClick={() => setTyped("")} className="text-fg-subtle transition-colors hover:text-fg">
                  <X size={14} aria-hidden />
                </button>
              )}
            </div>
            {place === "inbox" && !words && <SegmentedControl label="Welche Mails" value={filter} options={FILTERS} onChange={setFilter} />}
          </header>
          <div className="min-h-0 flex-1 overflow-y-auto">
            {inDrafts ? (
              drafts.data && <DraftList drafts={keptDrafts} selected={selected} onOpen={(draft) => setPane({ kind: "write", key: `${draft.id}-${Date.now()}`, start: draft })} onNew={() => write()} />
            ) : (
              <>
                {troubles.map((trouble) => (
                  <TroubleNote key={trouble.account} trouble={trouble} onAgain={() => onAdd(accounts.find((one) => one.id === trouble.account))} onRetry={() => void list.refetch()} />
                ))}
                {rows.length > 0 ? (
                  <MailList
                    key={`${account}-${place}-${filter}-${words}`}
                    rows={rows}
                    place={words ? "inbox" : (place as Place)}
                    selected={selected}
                    boxName={boxName}
                    onOpen={openRow}
                    onStar={(row) => void setMark(row.id, "starred", !row.starred)}
                    footer={
                      list.hasNextPage && (
                        <li className="flex justify-center py-3">
                          <Button size="sm" variant="ghost" disabled={list.isFetchingNextPage} onClick={() => void list.fetchNextPage()}>
                            {list.isFetchingNextPage ? "Lädt …" : "Ältere Mails"}
                          </Button>
                        </li>
                      )
                    }
                  />
                ) : list.isPending || (list.isFetching && list.isError) || list.error?.message === SUPERSEDED ? (
                  <ListLoading />
                ) : list.isError ? (
                  <StatusMessage error={list.error} subject="deine Mails" onRetry={() => void list.refetch()} />
                ) : (
                  troubles.length === 0 && <Empty place={place} filter={filter} words={words} />
                )}
              </>
            )}
          </div>
        </section>

        <section aria-label="Mail" className="glass min-h-0 min-w-0 overflow-hidden rounded-widget">
          {pane.kind === "write" ? (
            <Composer
              key={pane.key}
              start={pane.start}
              accounts={accounts}
              tone={status.tone}
              provider={status.provider}
              onSaved={(draft) => setPane((now) => (now.kind === "write" && now.key === pane.key && !now.start.id ? { ...now, start: { ...now.start, id: draft.id } } : now))}
              onGoing={outgoing.put}
              onClose={() => setPane(pane.from ? { kind: "mail", id: pane.from } : { kind: "none" })}
            />
          ) : pane.kind === "mail" ? (
            <Reader
              id={pane.id}
              provider={status.provider}
              replying={replying}
              onSeen={onSeen}
              onReply={(mail, everyone) => void onReply(mail, everyone)}
              onMove={(mail, to) => void onMove(mail, to)}
              onStar={(mail, on) => void setMark(mail.id, "starred", on)}
              onUnread={(mail) => {
                void setMark(mail.id, "unread", true);
                setPane({ kind: "none" });
              }}
              onWriteTo={(to) => write({ to }, pane.id)}
            />
          ) : list.isPending && !inDrafts ? null : (
            <OverviewPane unread={unread} account={account} provider={status.provider} onOpen={(id) => setPane({ kind: "mail", id })} />
          )}
        </section>
      </div>

      <Outgoing
        outgoing={outgoing}
        done={done}
        onDoneGone={() => setDone(null)}
        onOpenDraft={(draft) => {
          outgoing.forget(draft);
          void openDraft(draft);
        }}
      />
      <Boxes
        open={boxes}
        status={status}
        onClose={() => setBoxes(false)}
        onAdd={() => {
          setBoxes(false);
          onAdd();
        }}
      />
    </Page>
  );
}

const EMPTY: Record<Place, [string, string]> = {
  inbox: ["Alles erledigt", "Dein Posteingang ist leer. Schöner wird es heute nicht mehr."],
  sent: ["Noch nichts gesendet", "Was du verschickst, findest du hier wieder."],
  archive: ["Das Archiv ist leer", "Hier landet, was du behalten, aber nicht mehr sehen willst."],
  trash: ["Der Papierkorb ist leer", "Dein Anbieter leert ihn nach einer Weile von allein."],
};

function Empty({ place, filter, words }: { place: Place | "drafts"; filter: Filter; words: string }) {
  if (words) return <Nothing title="Nichts gefunden" text={`Zu „${words}“ gibt es keine Mail. Versuch es mit einem Namen oder einem Wort aus dem Betreff.`} />;
  if (place === "inbox" && filter === "unread") return <Nothing title="Alles gelesen" text="Hier wartet gerade nichts auf dich." />;
  if (place === "inbox" && filter === "starred") return <Nothing title="Nichts markiert" text="Mit dem Stern an einer Mail legst du sie dir hier hin." />;
  const [title, text] = EMPTY[place === "drafts" ? "inbox" : place];
  return <Nothing title={title} text={text} />;
}

/** A mailbox that couldn't be read. The others are shown all the same. */
function TroubleNote({ trouble, onAgain, onRetry }: { trouble: Trouble; onAgain: () => void; onRetry: () => void }) {
  return (
    <div role="alert" className="mx-3 mt-3 rounded-[16px] border border-warning/25 bg-warning/[0.08] px-4 py-3">
      <p className="flex items-center gap-2 text-[12.5px] font-medium text-fg">
        <TriangleAlert size={14} aria-hidden className="shrink-0 text-warning" />
        <span className="truncate">{trouble.address}</span>
      </p>
      <p className="mt-1 text-[12.5px] leading-relaxed text-fg-muted">{trouble.text}</p>
      <Button size="sm" className="mt-2.5" onClick={trouble.login ? onAgain : onRetry}>
        {trouble.login ? "Neu verbinden" : "Nochmal versuchen"}
      </Button>
    </div>
  );
}
