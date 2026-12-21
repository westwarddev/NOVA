import { listen } from "@tauri-apps/api/event";
import { type InfiniteData, useInfiniteQuery, useQuery, useQueryClient } from "@tanstack/react-query";
import { useEffect } from "react";
import { callNative, isDesktop } from "@/lib/native";

// Mirrors src-tauri/src/mail.rs, mail/commands.rs and agent/mail.rs. Passwords only ever go
// one way: typed into the setup, handed to Rust, gone.

export type Kind = "gmail" | "proton" | "other";
export type Tone = "casual" | "neutral" | "formal" | "mine";
export type Place = "inbox" | "archive" | "sent" | "trash";
export type Filter = "all" | "unread" | "starred";

export interface Account {
  id: string;
  kind: Kind;
  address: string;
  name: string;
  signature: string;
}

export interface MailStatus {
  accounts: Account[];
  notify: boolean;
  tone: Tone;
  /** Whether an AI is set up, and whose it is. */
  ai: boolean;
  provider: string | null;
}

export interface Server {
  host: string;
  port: number;
  security: "tls" | "starttls";
}

export interface SetupInput {
  kind: Kind;
  address: string;
  name: string;
  password: string;
  user?: string;
  imap?: Server;
  smtp?: Server;
}

export interface Person {
  name: string;
  address: string;
}

export interface Row {
  id: string;
  account: string;
  from: Person;
  to: string[];
  subject: string;
  snippet: string;
  date: number;
  unread: boolean;
  starred: boolean;
  answered: boolean;
  attachments: boolean;
  bulk: boolean;
}

export interface Trouble {
  account: string;
  address: string;
  text: string;
  /** The password was refused: it has to be entered again. */
  login: boolean;
}

export interface Listing {
  rows: Row[];
  /** Per account, where its next page starts. */
  next: Record<string, number>;
  unread: number;
  troubles: Trouble[];
}

export interface Span {
  x: string;
  b?: boolean;
  i?: boolean;
  /** Which of the mail's links it belongs to. */
  a?: number;
}

export type Block = { t: "p" | "h"; s: Span[] } | { t: "li"; s: Span[]; depth: number; mark: string } | { t: "quote"; b: Block[] } | { t: "hr" };

export interface Link {
  url: string;
  host: string;
  odd?: "elsewhere" | "number" | "letters" | "open";
}

export interface Attachment {
  name: string;
  size: number;
  inline: boolean;
  risky: boolean;
}

export interface Mail {
  id: string;
  account: string;
  place: Place;
  from: Person;
  replyTo: Person[];
  to: Person[];
  cc: Person[];
  subject: string;
  date: number;
  blocks: Block[];
  quotedFrom: number | null;
  links: Link[];
  pictures: number;
  trackers: number;
  cut: boolean;
  attachments: Attachment[];
  warnings: ("name" | "unproven")[];
  unread: boolean;
  starred: boolean;
}

export interface Draft {
  id: string;
  account: string;
  to: string;
  cc: string;
  bcc: string;
  subject: string;
  text: string;
  quote: boolean;
  answers: { who: string; date: number; text: string } | null;
  changed: number;
  state: "draft" | "waiting" | "sending";
  problem: string | null;
}

/** What the composer may change. Without an id it is a new draft. */
export type DraftEdit = Pick<Draft, "account" | "to" | "cc" | "bcc" | "subject" | "text" | "quote"> & { id?: string };

/** Exactly what would be sent. The ticket is the only way to send it. */
export interface Preview {
  ticket: string;
  from: string;
  to: string[];
  cc: string[];
  bcc: string[];
  subject: string;
  text: string;
  notes: string[];
}

export interface Going {
  draft: string;
  to: string;
  subject: string;
  stage: "waiting" | "sending" | "sent" | "failed" | "undone";
  until: number;
  problem: string | null;
}

export interface Overview {
  intro: string;
  mails: { id: string; from: string; subject: string; gist: string; answer: boolean }[];
  more: number;
}

// ---------------------------------------------------------------------------
// Asking
// ---------------------------------------------------------------------------

export const STATUS_KEY = ["mail", "status"] as const;
const LISTS_KEY = ["mail", "list"] as const;
export const DRAFTS_KEY = ["mail", "drafts"] as const;
/** What Rust answers when a newer question took this one's place. */
export const SUPERSEDED = "Überholt.";

export interface Wanted {
  account: string | null;
  place: Place;
  filter: Filter;
  words: string;
}

export function useMailStatus() {
  return useQuery({ queryKey: STATUS_KEY, queryFn: () => callNative<MailStatus>("mail_status"), staleTime: Number.POSITIVE_INFINITY });
}

export function useMailList(wanted: Wanted, enabled: boolean) {
  const { account, place, filter, words } = wanted;
  return useInfiniteQuery({
    queryKey: [...LISTS_KEY, wanted],
    enabled,
    initialPageParam: null as Record<string, number> | null,
    queryFn: ({ pageParam }) => (words ? callNative<Listing>("mail_search", { account, words }) : callNative<Listing>("mail_list", { account, place, filter, from: pageParam })),
    getNextPageParam: (last) => (!words && Object.keys(last.next).length > 0 ? last.next : null),
    staleTime: 60_000,
    // The page sleeps while the window is hidden, and this with it.
    refetchInterval: words ? false : 180_000,
    retry: false,
  });
}

export function useMail(id: string | null) {
  return useQuery({
    queryKey: ["mail", "open", id],
    queryFn: () => callNative<Mail>("mail_open", { id }),
    enabled: id !== null,
    staleTime: Number.POSITIVE_INFINITY,
    gcTime: 10 * 60_000,
    // A click further on takes this one's place; coming back asks again.
    retry: (count, error) => error.message === SUPERSEDED && count < 2,
    retryDelay: 120,
  });
}

export const loadDrafts = () => callNative<Draft[]>("mail_drafts");
export const useDrafts = () => useQuery({ queryKey: DRAFTS_KEY, queryFn: loadDrafts });

/** Asks again when something changed outside of this page: new mail, a draft of NOVA's, a mail on its way. */
export function useMailSync() {
  const client = useQueryClient();
  useEffect(() => {
    if (!isDesktop()) return;
    const stops = [
      listen<string>("mail://changed", ({ payload }) => {
        // What this page marked itself it has shown already.
        if (payload !== "mark") void client.invalidateQueries({ queryKey: LISTS_KEY });
        void client.invalidateQueries({ queryKey: DRAFTS_KEY });
      }),
      listen("mail://outbox", () => void client.invalidateQueries({ queryKey: DRAFTS_KEY })),
    ];
    return () => stops.forEach((stop) => void stop.then((unlisten) => unlisten()));
  }, [client]);
}

// ---------------------------------------------------------------------------
// Changing what is shown before the server has answered
// ---------------------------------------------------------------------------

type Pages = InfiniteData<Listing, Record<string, number> | null>;

/** Applies a change to a mail in a list; null takes it out. The first page's number of unread ones is the one shown. */
export function withRow(pages: Pages | undefined, id: string, change: (row: Row) => Row | null): Pages | undefined {
  const row = pages?.pages.flatMap((page) => page.rows).find((one) => one.id === id);
  if (!pages || !row) return pages;
  const next = change(row);
  const unread = Number(next?.unread ?? false) - Number(row.unread);
  return {
    ...pages,
    pages: pages.pages.map((page, index) => ({
      ...page,
      unread: index === 0 ? Math.max(0, page.unread + unread) : page.unread,
      rows: page.rows.flatMap((one) => (one.id !== id ? [one] : next ? [next] : [])),
    })),
  };
}

/** Changes a mail in the lists and in the open view at once. */
export function useLocalChange() {
  const client = useQueryClient();
  return (id: string, change: Partial<Pick<Row, "unread" | "starred">> | null) => {
    client.setQueriesData<Pages>({ queryKey: LISTS_KEY }, (pages) => withRow(pages, id, (row) => (change ? { ...row, ...change } : null)));
    if (change) client.setQueryData<Mail>(["mail", "open", id], (mail) => (mail ? { ...mail, ...change } : mail));
  };
}

export const refreshLists = (client: ReturnType<typeof useQueryClient>) => client.invalidateQueries({ queryKey: LISTS_KEY });

// ---------------------------------------------------------------------------
// Doing
// ---------------------------------------------------------------------------

export const mark = (id: string, what: "read" | "starred", on: boolean) => callNative<void>("mail_mark", { id, what, on });
export const move = (id: string, to: Place) => callNative<string | null>("mail_move", { id, to });
export const undoMove = (undo: string) => callNative<void>("mail_move_undo", { undo });
export const openLink = (id: string, index: number) => callNative<void>("mail_open_link", { id, index });
export const saveAttachment = (id: string, index: number) => callNative<{ id: string; name: string }>("mail_attachment_save", { id, index });
export const showAttachment = (id: string) => callNative<void>("mail_attachment_show", { id });
export const openHelp = (page: "two-step" | "app-password" | "bridge") => callNative<void>("mail_open_help", { page });
export const addAccount = (setup: SetupInput) => callNative<MailStatus>("mail_account_add", { setup });
export const checkBridge = () => callNative<{ imap: boolean; smtp: boolean }>("mail_check_bridge");
export const saveDraft = (draft: DraftEdit) => callNative<Draft>("mail_draft_save", { draft });
export const closeDraft = (id: string) => callNative<void>("mail_draft_close", { id });
export const deleteDraft = (id: string) => callNative<void>("mail_draft_delete", { id });
export const reply = (id: string, everyone: boolean) => callNative<Draft>("mail_reply", { id, everyone });
export const previewSend = (id: string) => callNative<Preview>("mail_send_preview", { id });
export const send = (ticket: string) => callNative<Going>("mail_send", { ticket });
export const undoSend = (draft: string) => callNative<boolean>("mail_send_undo", { draft });
export const outbox = (seen?: string) => callNative<Going[]>("mail_outbox", { seen: seen ?? null });
export const summarize = (id: string) => callNative<string>("mail_summarize", { id });
export const summarizeUnread = (account: string | null) => callNative<Overview>("mail_summarize_unread", { account });
export const write = (id: string, wish: string, tone: Tone) => callNative<{ subject: string | null; text: string }>("mail_write", { id, wish, tone });
export const cancelAi = () => callNative<void>("mail_ai_cancel");
export const takeShown = () => callNative<string | null>("mail_show_take");
