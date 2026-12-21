import { act, fireEvent, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { beforeEach, describe, expect, it, vi } from "vitest";
import * as native from "@/lib/native";
import { renderWithQuery } from "@/test/render";
import { type Draft, type Listing, type Mail, type MailStatus, type Row, withRow } from "./api";
import MailPage from "./MailPage";
import { groupAppPassword, guessServers, initials, isAppPassword, linkWarning, shortDate } from "./words";

const STATUS: MailStatus = {
  accounts: [{ id: "a1", kind: "gmail", address: "luca@beispiel.example", name: "Luca", signature: "" }],
  notify: false,
  tone: "mine",
  ai: true,
  provider: "Anthropic",
};

const row = (id: string, patch: Partial<Row> = {}): Row => ({
  id,
  account: "a1",
  from: { name: `Person ${id}`, address: `${id}@example.com` },
  to: ["Luca"],
  subject: `Betreff ${id}`,
  snippet: `Anfang ${id}`,
  date: new Date(2026, 0, 15, 9, 41).getTime(),
  unread: false,
  starred: false,
  answered: false,
  attachments: false,
  bulk: false,
  ...patch,
});

const mail = (id: string, patch: Partial<Mail> = {}): Mail => ({
  id,
  account: "a1",
  place: "inbox",
  from: { name: `Person ${id}`, address: `${id}@example.com` },
  replyTo: [],
  to: [{ name: "Luca", address: "luca@beispiel.example" }],
  cc: [],
  subject: `Betreff ${id}`,
  date: new Date(2026, 0, 15, 9, 41).getTime(),
  blocks: [{ t: "p", s: [{ x: `Text ${id}` }] }],
  quotedFrom: null,
  links: [],
  pictures: 0,
  trackers: 0,
  cut: false,
  attachments: [],
  warnings: [],
  unread: false,
  starred: false,
  ...patch,
});

const DRAFT: Draft = {
  id: "d1",
  account: "a1",
  to: "Person m1 <m1@example.com>",
  cc: "",
  bcc: "",
  subject: "Re: Betreff m1",
  text: "",
  quote: true,
  answers: { who: "Person m1", date: 1, text: "Text m1" },
  changed: 1,
  state: "draft",
  problem: null,
};

type Answer = (args: Record<string, unknown>) => unknown;
let answers: Record<string, Answer>;
let calls: [string, Record<string, unknown>][];
const called = (command: string) => calls.filter(([name]) => name === command).map(([, args]) => args);

beforeEach(() => {
  calls = [];
  const listing: Listing = { rows: [row("m1", { unread: true }), row("m2")], next: {}, unread: 1, troubles: [] };
  answers = {
    mail_status: () => STATUS,
    mail_show_take: () => null,
    mail_outbox: () => [],
    mail_drafts: () => [],
    mail_list: () => listing,
    mail_open: ({ id }) => mail(String(id), { unread: id === "m1" }),
    mail_mark: () => null,
    mail_reply: () => DRAFT,
    mail_draft_save: ({ draft }) => ({ ...DRAFT, ...(draft as object), id: (draft as Draft).id ?? "d2" }),
    mail_draft_close: () => null,
    mail_ai_cancel: () => null,
  };
  // The page's own events come from Tauri, which isn't there: it only asks.
  vi.spyOn(native, "isDesktop").mockReturnValue(false);
  vi.spyOn(native, "callNative").mockImplementation(async (command: string, args?: Record<string, unknown>) => {
    calls.push([command, args ?? {}]);
    const answer = answers[command];
    if (!answer) throw new Error(`not expected: ${command}`);
    return answer(args ?? {}) as never;
  });
});

describe("the mail page's words", () => {
  it("says when a mail came as short as possible", () => {
    const now = new Date(2026, 0, 15, 10, 30);
    expect(shortDate(new Date(2026, 0, 15, 9, 41).getTime(), now)).toBe("09:41");
    expect(shortDate(new Date(2026, 0, 14, 23, 59).getTime(), now)).toBe("Gestern");
    expect(shortDate(new Date(2026, 0, 12, 8, 0).getTime(), now)).toBe("Mo.");
    expect(shortDate(new Date(2024, 0, 12, 8, 0).getTime(), now)).toBe("12.01.24");
    expect(shortDate(0, now)).toBe("");
  });

  it("takes Google's app password as it is shown and as it is copied", () => {
    expect(groupAppPassword("ABCDefghijklmnop")).toBe("abcd efgh ijkl mnop");
    expect(isAppPassword("abcd efgh ijkl mnop")).toBe(true);
    expect(isAppPassword("abcd efgh ijkl mno")).toBe(false);
  });

  it("knows the servers of the usual providers and guesses the others", () => {
    expect(guessServers("a@gmx.de").smtp).toEqual({ host: "mail.gmx.net", port: 465, security: "tls" });
    expect(guessServers("a@icloud.com").smtp).toEqual({ host: "smtp.mail.me.com", port: 587, security: "starttls" });
    expect(guessServers("a@eigene-domain.de").imap.host).toBe("imap.eigene-domain.de");
    expect(guessServers("a").imap.host).toBe("");
  });

  it("finds letters for a face in any name, and something to say about an odd link", () => {
    expect(initials({ name: "Jana Hoffmann", address: "j@x.de" })).toBe("JH");
    expect(initials({ name: "", address: "info@x.de" })).toBe("I");
    expect(initials({ name: "", address: "" })).toBe("U");
    expect(linkWarning({ url: "https://a.b", host: "a.b" })).toBeNull();
    expect(linkWarning({ url: "http://a.b", host: "a.b", odd: "elsewhere" })).toContain("woandershin");
  });

  it("counts the unread ones along when a mail changes or leaves the list", () => {
    const pages = { pageParams: [null], pages: [{ rows: [row("m1", { unread: true }), row("m2")], next: {}, unread: 4, troubles: [] }] };
    const read = withRow(pages, "m1", (one) => ({ ...one, unread: false }));
    expect(read?.pages[0]?.unread).toBe(3);
    expect(withRow(read, "m1", () => null)?.pages[0]).toMatchObject({ unread: 3, rows: [{ id: "m2" }] });
    expect(withRow(pages, "gone", () => null)).toBe(pages);
  });
});

describe("setting up a mailbox", () => {
  beforeEach(() => {
    answers.mail_status = () => ({ ...STATUS, accounts: [] });
  });

  it("walks through Gmail in three steps and forgets nothing but the password", async () => {
    const user = userEvent.setup();
    answers.mail_open_help = () => null;
    answers.mail_account_add = () => STATUS;
    renderWithQuery(<MailPage />);
    await user.click(await screen.findByRole("button", { name: /^Gmail/ }));
    await user.click(screen.getByRole("button", { name: "App-Passwörter öffnen" }));
    expect(called("mail_open_help")).toEqual([{ page: "app-password" }]);

    const connect = screen.getByRole("button", { name: "Verbinden" });
    expect(connect).toBeDisabled();
    await user.type(screen.getByLabelText("Deine Gmail-Adresse"), "luca@beispiel.example");
    const password = screen.getByLabelText(/^App-Passwort/);
    expect(password).toHaveAttribute("type", "password");
    await user.type(password, "abcdefghijklmno");
    expect(screen.getByText("Noch 1 von 16 Buchstaben fehlen.")).toBeInTheDocument();
    expect(connect).toBeDisabled();
    await user.type(password, "p");
    await user.click(connect);
    expect(called("mail_account_add")).toEqual([{ setup: { kind: "gmail", address: "luca@beispiel.example", name: "", password: "abcd efgh ijkl mnop" } }]);
    expect(await screen.findByText("Posteingang")).toBeInTheDocument();
  });

  it("says honestly what Proton needs, and waits for the Bridge", async () => {
    const user = userEvent.setup();
    answers.mail_check_bridge = () => ({ imap: false, smtp: false });
    renderWithQuery(<MailPage />);
    await user.click(await screen.findByRole("button", { name: /^Proton Mail/ }));
    expect(screen.getByText(/nur mit einem bezahlten Proton-Tarif/)).toBeInTheDocument();
    expect(await screen.findByText(/Bridge nicht gefunden/)).toBeInTheDocument();
    await user.type(screen.getByLabelText("Deine Proton-Adresse"), "luca@proton.example");
    await user.type(screen.getByLabelText("Passwort aus der Bridge"), "geheim");
    expect(screen.getByRole("button", { name: "Verbinden" })).toBeDisabled();
  });

  it("shows why it didn't work and keeps what was typed", async () => {
    const user = userEvent.setup();
    answers.mail_account_add = () => {
      throw new Error("Google lehnt das Passwort ab.");
    };
    renderWithQuery(<MailPage />);
    await user.click(await screen.findByRole("button", { name: /^Gmail/ }));
    await user.type(screen.getByLabelText("Deine Gmail-Adresse"), "luca@beispiel.example");
    await user.type(screen.getByLabelText(/^App-Passwort/), "abcdefghijklmnop");
    await user.click(screen.getByRole("button", { name: "Verbinden" }));
    expect(await screen.findByRole("alert")).toHaveTextContent("Google lehnt das Passwort ab.");
    expect(screen.getByLabelText("Deine Gmail-Adresse")).toHaveValue("luca@beispiel.example");
  });
});

describe("reading", () => {
  it("marks a mail as read once it is open, and asks no AI on its own", async () => {
    const user = userEvent.setup();
    renderWithQuery(<MailPage />);
    expect(await screen.findByText("Eine ungelesene Mail")).toBeInTheDocument();
    expect(called("mail_mark")).toEqual([]);
    await user.click(screen.getByRole("button", { name: /Person m1/ }));
    expect(await screen.findByText("Text m1")).toBeInTheDocument();
    await waitFor(() => expect(called("mail_mark")).toEqual([{ id: "m1", what: "read", on: true }]));
    expect(calls.some(([name]) => name.startsWith("mail_summarize") || name === "mail_write")).toBe(false);
  });

  it("shows a stranger's markup as plain words", async () => {
    const user = userEvent.setup();
    answers.mail_open = () => mail("m2", { subject: "<b>Hallo</b>", blocks: [{ t: "p", s: [{ x: '<img src=x onerror="alert(1)"><script>alert(1)</script>' }] }] });
    const { container } = renderWithQuery(<MailPage />);
    await user.click(await screen.findByRole("button", { name: /Person m2/ }));
    expect(await screen.findByText(/<script>alert\(1\)<\/script>/)).toBeInTheDocument();
    expect(screen.getByText("<b>Hallo</b>")).toBeInTheDocument();
    expect(container.querySelector("img, script, iframe, style, a[href]")).toBeNull();
  });

  it("says where a link really leads, and asks before an odd one opens", async () => {
    const user = userEvent.setup();
    answers.mail_open_link = () => null;
    answers.mail_open = () =>
      mail("m2", {
        blocks: [{ t: "p", s: [{ x: "www.bank.example", a: 0 }, { x: " oder " }, { x: "hier", a: 1 }] }],
        links: [
          { url: "https://boese.example/x", host: "boese.example", odd: "elsewhere" },
          { url: "https://gut.example/", host: "gut.example" },
        ],
      });
    renderWithQuery(<MailPage />);
    await user.click(await screen.findByRole("button", { name: /Person m2/ }));
    expect(await screen.findByText("(boese.example)")).toBeInTheDocument();
    expect(screen.getByText("(gut.example)")).toBeInTheDocument();

    await user.click(screen.getByRole("button", { name: "hier" }));
    expect(called("mail_open_link")).toEqual([{ id: "m2", index: 1 }]);
    await user.click(screen.getByRole("button", { name: "www.bank.example" }));
    expect(called("mail_open_link")).toHaveLength(1);
    const question = await screen.findByRole("dialog");
    expect(question).toHaveTextContent("Wirklich geht es zu boese.example.");
    await user.click(within(question).getByRole("button", { name: "Trotzdem öffnen" }));
    expect(called("mail_open_link")).toContainEqual({ id: "m2", index: 0 });
  });

  it("never claims that everything is read when nothing could be loaded", async () => {
    answers.mail_list = () => {
      throw new Error("NOVA erreicht deinen Anbieter gerade nicht.");
    };
    renderWithQuery(<MailPage />);
    expect(await screen.findByText("NOVA erreicht deinen Anbieter gerade nicht.")).toBeInTheDocument();
    expect(screen.queryByText("Alles gelesen")).toBeNull();
  });

  it("keeps showing the other mailboxes when one refuses its password", async () => {
    const user = userEvent.setup();
    answers.mail_list = () => ({ rows: [row("m2")], next: {}, unread: 0, troubles: [{ account: "a1", address: "luca@beispiel.example", text: "Das Passwort gilt nicht mehr.", login: true }] });
    renderWithQuery(<MailPage />);
    expect(await screen.findByText("Das Passwort gilt nicht mehr.")).toBeInTheDocument();
    expect(screen.getByText("Person m2")).toBeInTheDocument();
    await user.click(screen.getByRole("button", { name: "Neu verbinden" }));
    expect(await screen.findByLabelText("Deine Gmail-Adresse")).toHaveValue("luca@beispiel.example");
  });

  it("deletes to the trash and can take it back", async () => {
    const user = userEvent.setup();
    answers.mail_move = () => "u1";
    answers.mail_move_undo = () => null;
    renderWithQuery(<MailPage />);
    await user.click(await screen.findByRole("button", { name: /Person m1/ }));
    await user.click(await screen.findByRole("button", { name: /Papierkorb/ }));
    expect(called("mail_move")).toEqual([{ id: "m1", to: "trash" }]);
    // The next mail opens, and the one that went can come back.
    expect(await screen.findByText("Text m2")).toBeInTheDocument();
    await user.click(await screen.findByRole("button", { name: "Rückgängig" }));
    expect(called("mail_move_undo")).toEqual([{ undo: "u1" }]);
  });

  it("sums up only on a click", async () => {
    const user = userEvent.setup();
    answers.mail_summarize_unread = () => ({ intro: "Eine Sache braucht dich.", more: 0, mails: [{ id: "m1", from: "Person m1", subject: "Betreff m1", gist: "Will eine Zusage.", answer: true }] });
    renderWithQuery(<MailPage />);
    const button = await screen.findByRole("button", { name: "Kurz gesagt" });
    expect(screen.getByText(/ungelesenen Mails an Anthropic/)).toBeInTheDocument();
    expect(called("mail_summarize_unread")).toHaveLength(0);
    await user.click(button);
    expect(await screen.findByText("Eine Sache braucht dich.")).toBeInTheDocument();
    await user.click(screen.getByRole("button", { name: /Will eine Zusage/ }));
    expect(await screen.findByText("Text m1")).toBeInTheDocument();
  });
});

describe("writing", () => {
  const PREVIEW = { ticket: "t1", from: "Luca <luca@beispiel.example>", to: ["Person m1 <m1@example.com>"], cc: ["neu@woanders.example"], bcc: [], subject: "Re: Betreff m1", text: "Freitag passt.\n\n> Text m1", notes: ["Neu in dieser Unterhaltung: neu@woanders.example"] };

  const startReply = async (user: ReturnType<typeof userEvent.setup>) => {
    renderWithQuery(<MailPage />);
    await user.click(await screen.findByRole("button", { name: /Person m1/ }));
    await user.click(await screen.findByRole("button", { name: "Antworten" }));
    return screen.findByLabelText("Antwort schreiben");
  };

  it("lets NOVA write, but only into the text field, and gives the old text back", async () => {
    const user = userEvent.setup();
    answers.mail_write = () => ({ subject: "Anderer Betreff", text: "Freitag passt." });
    await startReply(user);
    await user.type(screen.getByLabelText("Text der Mail"), "Mein Anfang");
    await user.type(screen.getByLabelText("Was soll drinstehen?"), "Freitag passt{Enter}");
    await waitFor(() => expect(screen.getByLabelText("Text der Mail")).toHaveValue("Freitag passt."));
    expect(called("mail_write")).toEqual([{ id: "d1", wish: "Freitag passt", tone: "mine" }]);
    // An answer keeps its subject, so the conversation stays together.
    expect(screen.getByLabelText("Betreff")).toHaveValue("Re: Betreff m1");
    expect(calls.some(([name]) => name.startsWith("mail_send"))).toBe(false);
    await user.click(screen.getByRole("button", { name: "Vorheriger Text" }));
    expect(screen.getByLabelText("Text der Mail")).toHaveValue("Mein Anfang");
  });

  it("sends nothing before the whole mail was shown and confirmed", async () => {
    const user = userEvent.setup();
    answers.mail_send_preview = () => PREVIEW;
    answers.mail_send = () => ({ draft: "d1", to: "Person m1", subject: "Re: Betreff m1", stage: "waiting", until: Date.now() + 10_000, problem: null });
    answers.mail_send_undo = () => true;
    answers.mail_drafts = () => [{ ...DRAFT, text: "Freitag passt." }];
    await startReply(user);
    await user.type(screen.getByLabelText("Text der Mail"), "Freitag passt.");
    await user.click(screen.getByRole("button", { name: "Senden …" }));
    const question = await screen.findByRole("dialog");
    // The newest words are saved before the question is asked.
    expect(called("mail_draft_save").at(-1)).toMatchObject({ draft: { id: "d1", text: "Freitag passt." } });
    expect(question).toHaveTextContent("Luca <luca@beispiel.example>");
    expect(question).toHaveTextContent("Person m1 <m1@example.com>");
    expect(question).toHaveTextContent("neu@woanders.example");
    expect(question).toHaveTextContent("Re: Betreff m1");
    expect(question).toHaveTextContent("Freitag passt. > Text m1");
    expect(called("mail_send")).toEqual([]);
    expect(within(question).getByRole("button", { name: "Noch nicht" })).toBeInTheDocument();

    await user.click(within(question).getByRole("button", { name: "Jetzt senden" }));
    expect(called("mail_send")).toEqual([{ ticket: "t1" }]);
    expect(await screen.findByText(/Geht in 10 s raus an Person m1/)).toBeInTheDocument();
    await user.click(screen.getByRole("button", { name: "Rückgängig" }));
    expect(called("mail_send_undo")).toEqual([{ draft: "d1" }]);
    // It is back in the composer, as it was.
    expect(await screen.findByLabelText("Text der Mail")).toHaveValue("Freitag passt.");
  });

  it("asks with the keyboard, too, and says what is missing", async () => {
    answers.mail_send_preview = () => {
      throw new Error("An wen soll die Mail gehen?");
    };
    const user = userEvent.setup();
    renderWithQuery(<MailPage />);
    await user.click(await screen.findByRole("button", { name: "Neue Mail" }));
    await user.type(screen.getByLabelText("Text der Mail"), "Hallo");
    fireEvent.keyDown(screen.getByLabelText("Text der Mail"), { key: "Enter", ctrlKey: true });
    expect(await screen.findByRole("alert")).toHaveTextContent("An wen soll die Mail gehen?");
    expect(screen.queryByRole("dialog")).toBeNull();
  });

  it("keeps a draft by itself, and nothing at all when nothing was written", async () => {
    vi.useFakeTimers({ shouldAdvanceTime: true });
    try {
      const user = userEvent.setup({ advanceTimers: vi.advanceTimersByTime });
      renderWithQuery(<MailPage />);
      await user.click(await screen.findByRole("button", { name: "Neue Mail" }));
      await act(() => vi.advanceTimersByTimeAsync(2_000));
      await user.click(screen.getByRole("button", { name: "Schließen" }));
      expect(called("mail_draft_save")).toEqual([]);
      await user.click(screen.getByRole("button", { name: "Neue Mail" }));
      await user.type(screen.getByLabelText("Betreff"), "Idee");
      await act(() => vi.advanceTimersByTimeAsync(800));
      expect(called("mail_draft_save")).toHaveLength(1);
      await user.click(screen.getByRole("button", { name: "Schließen" }));
      await act(() => vi.advanceTimersByTimeAsync(10));
      expect(called("mail_draft_close")).toEqual([{ id: "d2" }]);
    } finally {
      vi.useRealTimers();
    }
  });
});

describe("the mailboxes' settings", () => {
  it("has the notice off and explains what the AI gets to see", async () => {
    const user = userEvent.setup();
    answers.mail_settings_set = (next) => ({ ...STATUS, ...next });
    renderWithQuery(<MailPage />);
    await user.click(await screen.findByRole("button", { name: "Postfächer und Einstellungen" }));
    const notice = await screen.findByRole("switch", { name: "Bei neuen Mails Bescheid sagen" });
    expect(notice).not.toBeChecked();
    await user.click(notice);
    expect(called("mail_settings_set")).toEqual([{ notify: true, tone: "mine" }]);
    await user.click(screen.getByRole("button", { name: "Mehr einstellen" }));
    expect(screen.getByText(/An Anthropic geht eine Mail nur, wenn du/)).toBeInTheDocument();
  });

  it("asks before a mailbox is removed", async () => {
    const user = userEvent.setup();
    answers.mail_account_remove = () => ({ ...STATUS, accounts: [] });
    renderWithQuery(<MailPage />);
    await user.click(await screen.findByRole("button", { name: "Postfächer und Einstellungen" }));
    await user.click(await screen.findByRole("button", { name: /luca@beispiel\.example/ }));
    await user.click(screen.getByRole("button", { name: "Postfach entfernen" }));
    expect(called("mail_account_remove")).toEqual([]);
    expect(await screen.findByText(/Deine Mails bleiben bei deinem Anbieter/)).toBeInTheDocument();
    await user.click(screen.getByRole("button", { name: "Entfernen" }));
    expect(called("mail_account_remove")).toEqual([{ id: "a1" }]);
    expect(await screen.findByText("Deine Mails, ganz in Ruhe")).toBeInTheDocument();
  });
});
