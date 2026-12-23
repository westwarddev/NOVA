// NOVA in the island (2.0): which view shows what, how big it is, how long it stays, and
// which command each control sends to NOVA's engine.

import { act, cleanup, fireEvent, render, renderHook, screen } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { IDLE_ASSISTANT, type IslandAssistant, islandResultOf, safeLink, shownAddress } from "./assistant";
import { EMPTY_DATA, type IslandActions, type IslandData } from "./data";
import { IslandView } from "./IslandView";
import { bytesDe, compactText, heardTail, lingerMs, type NovaView, novaSize, novaView, replyBox, speechProgress, useNovaPresence, wordsOf } from "./nova";
import { arrange, MAX_PILL } from "./priority";
import { sceneById } from "./scenes";
import { DEFAULT_ISLAND_PREFS, DEFAULT_ORDER } from "./types";

const nova = (patch: Partial<IslandAssistant>): IslandAssistant => ({ ...IDLE_ASSISTANT, active: true, ...patch });
const LONG = "Morgen wird es in Berlin wechselhaft: am Vormittag Regen, ab dem Nachmittag trocken bei 14 Grad. Nimm den Schirm lieber mit, und denk an die Jacke für den Abend, es wird kühl.";

describe("NOVA's views", () => {
  it("chooses the view for what NOVA is doing", () => {
    expect(novaView(nova({ state: "listening" }), false)).toBe("listening");
    expect(novaView(nova({ state: "activating" }), false)).toBe("listening");
    expect(novaView(nova({ state: "thinking", heard: "Hallo" }), false)).toBe("thinking");
    expect(novaView(nova({ state: "searching", task: "Sucht" }), false)).toBe("thinking");
    // Text that has started coming in is shown as it comes.
    expect(novaView(nova({ state: "thinking", reply: "Morgen" }), false)).toBe("reply");
    expect(novaView(nova({ state: "speaking", reply: "Ja." }), false)).toBe("reply");
    expect(novaView(nova({ state: "completed", result: { kind: "freed", bytes: 1 } }), false)).toBe("reply");
    expect(novaView(nova({ state: "completed" }), false)).toBe("done");
    expect(novaView(nova({ state: "error", problem: "Kein Netz" }), false)).toBe("problem");
    expect(novaView(nova({ state: "idle" }), true)).toBe("typing");
    // A step waiting for an OK comes before everything, typing included.
    expect(novaView(nova({ state: "executing", confirm: { id: "c", title: "Papierkorb leeren", detail: null, risk: "confirm" } }), true)).toBe("confirm");
    // Listening again after a reply: it stays to be read until something is said.
    expect(novaView(nova({ state: "listening", reply: "Erledigt." }), false)).toBe("reply");
    expect(novaView(nova({ state: "listening", reply: "Erledigt.", heard: "Und" }), false)).toBe("listening");
    // A line NOVA says by itself is something to read; a download comes before what went wrong.
    expect(novaView(nova({ state: "idle", line: "Dein Timer ist um." }), false)).toBe("reply");
    expect(novaView(nova({ state: "idle", problem: "Kein Mikrofon", loading: { percent: 3 } }), false)).toBe("loading");
  });

  it("never asks for more room than the island's window has, and grows with the reply", () => {
    const views: NovaView[] = ["listening", "thinking", "reply", "confirm", "problem", "loading", "typing", "done"];
    const heavy = nova({
      problem: LONG.repeat(4),
      fixes: [{ label: "Windows-Einstellung öffnen", command: { kind: "settings", page: "sound" } }],
      reply: LONG.repeat(4),
      confirm: { id: "c", title: "x".repeat(200), detail: LONG, risk: "high" },
      result: { kind: "files", items: [1, 2, 3].map((n) => ({ name: `Datei ${n}.pdf`, path: `C:/${n}.pdf` })) },
    });
    for (const view of views) {
      const size = novaSize(view, heavy);
      expect(size.width <= MAX_PILL.width && size.height <= MAX_PILL.height, view).toBe(true);
    }
    const short = novaSize("reply", nova({ reply: "Ja." }));
    const long = novaSize("reply", nova({ reply: LONG }));
    expect(long.height).toBeGreaterThan(short.height);
    expect(novaSize("reply", nova({ reply: "Ja.", result: { kind: "timer", id: 1, label: "Pizza", endsAt: 0 } })).height).toBeGreaterThan(short.height);
    // A risky step says so, in a line of its own.
    const plain = novaSize("confirm", nova({ confirm: { id: "c", title: "Papierkorb leeren", detail: null, risk: "confirm" } }));
    const risky = novaSize("confirm", nova({ confirm: { id: "c", title: "Herunterfahren", detail: null, risk: "high" } }));
    expect(risky.height).toBeGreaterThan(plain.height);
    // A picture gets its room, and the island still fits its window.
    const picture = novaSize("confirm", nova({ confirm: { id: "c", title: "Screenshot schicken", detail: LONG, risk: "confirm", picture: "data:," } }));
    expect(picture.height).toBeGreaterThan(plain.height + 140);
    expect(picture.height).toBeLessThanOrEqual(MAX_PILL.height);
    // So does a mail that is about to be sent: all of it can be read.
    const letter = (text: string) => novaSize("confirm", nova({ confirm: { id: "c", title: "Mail senden", detail: `An: jana@example.com\nBetreff: Freitag\n\n${text}`, risk: "high" } }));
    const mail = letter(LONG.repeat(6));
    expect(mail.height).toBeGreaterThan(risky.height + 140);
    expect(letter("Passt.").height).toBeLessThan(mail.height);
    expect(mail.height).toBeLessThanOrEqual(MAX_PILL.height);
  });

  it("keeps a finished reply readable for a while, longer the more there is to read", () => {
    expect(lingerMs(nova({ reply: "" }))).toBeLessThan(lingerMs(nova({ reply: "Ja." })));
    expect(lingerMs(nova({ reply: LONG }))).toBeGreaterThan(lingerMs(nova({ reply: "Ja." })));
    // Nobody reads 700 characters in twelve seconds; but it doesn't stay forever either.
    expect(lingerMs(nova({ reply: LONG.repeat(4) }))).toBeGreaterThan(30_000);
    expect(lingerMs(nova({ reply: LONG.repeat(20) }))).toBeLessThanOrEqual(60_000);
    expect(lingerMs(nova({ result: { kind: "timer", id: 1, label: "", endsAt: 0 } }))).toBe(12_000);
  });

  it("says in one line what NOVA does while the island is closed", () => {
    expect(compactText(nova({ state: "listening", heard: "Wie spät" }))).toEqual({ label: "Hört zu …", detail: "Wie spät" });
    expect(compactText(nova({ state: "searching", task: "Sucht in Downloads" }))).toEqual({ label: "Sucht in Downloads …", detail: null });
    expect(compactText(nova({ state: "speaking", reply: "Es ist neun." }))).toEqual({ label: "Spricht", detail: "Es ist neun." });
    expect(compactText(nova({ confirm: { id: "c", title: "Papierkorb leeren", detail: null, risk: "confirm" } }))).toEqual({ label: "Wartet auf dein OK", detail: "Papierkorb leeren" });
    expect(compactText(nova({ state: "completed" })).label).toBe("Erledigt");
  });

  it("knows when each word is said, how much is said by now, and what is left", () => {
    const words = wordsOf("Ja klar   gern");
    expect(words.map((w) => w.text)).toEqual(["Ja", "klar", "gern"]);
    expect(words[0]!.at).toBe(0);
    expect(words[2]!.at).toBeCloseTo(10 / 14);
    expect(words.map((w) => w.gap)).toEqual([null, "space", "space"]);
    expect(wordsOf("Eins\nZwei")[1]!.gap).toBe("line");
    expect(speechProgress(null, 0)).toBeNull();
    expect(speechProgress({ startedAt: 1000, endsAt: null }, 2000)).toEqual({ share: null, secondsLeft: null });
    expect(speechProgress({ startedAt: 1000, endsAt: 11_000 }, 6000)).toEqual({ share: 0.5, secondsLeft: 5 });
    expect(speechProgress({ startedAt: 1000, endsAt: 11_000 }, 20_000)).toEqual({ share: 1, secondsLeft: 0 });
  });

  it("links exactly the words of an address, not the brackets around them", () => {
    const text = "Mehr dazu (auf Wikipedia).";
    const link = { start: 11, end: 24, url: "https://de.wikipedia.org/" };
    const words = wordsOf(text, [link]);
    expect(words.map((w) => w.text)).toEqual(["Mehr", "dazu", "(", "auf", "Wikipedia", ")."]);
    expect(words.map((w) => w.link !== null)).toEqual([false, false, false, true, true, false]);
    // Nothing is torn apart on screen: the pieces of one word follow each other without a gap.
    expect(words.map((w) => (w.gap === null ? "" : " ") + w.text).join("")).toBe(text);
  });

  it("gives a long reply all the room there is, and lets the rest scroll", () => {
    expect(replyBox(nova({ reply: "Ja." }))).toEqual({ height: 20, scrolls: false });
    const long = nova({ reply: LONG.repeat(12) });
    expect(replyBox(long).scrolls).toBe(true);
    expect(novaSize("reply", long).height).toBe(MAX_PILL.height);
    // What came of it stays in view below.
    const withResult = nova({ reply: LONG.repeat(12), result: { kind: "timer", id: 1, label: "", endsAt: 0 } });
    expect(replyBox(withResult).height).toBeLessThan(replyBox(long).height);
    expect(novaSize("reply", withResult).height).toBe(MAX_PILL.height);
    // Its own lines count.
    expect(replyBox(nova({ reply: "a\nb\nc" })).height).toBe(60);
  });

  it("shows the newest of what was heard and writes sizes the German way", () => {
    const tail = heardTail("eins zwei drei vier fünf sechs sieben acht neun zehn", 20);
    expect(tail.startsWith("… ")).toBe(true);
    expect(tail.endsWith("neun zehn")).toBe(true);
    expect(heardTail("kurz")).toBe("kurz");
    expect(bytesDe(13_207_024_435)).toBe("12,3 GB");
    expect(bytesDe(1024 ** 2)).toBe("1 MB");
  });

  it("turns the engine's tool cards into what the island can show", () => {
    expect(islandResultOf({ kind: "timer", id: 3, label: "Tee", endsAt: 99, seconds: 180 })).toEqual({ kind: "timer", id: 3, label: "Tee", endsAt: 99 });
    expect(islandResultOf({ kind: "music", title: "x" })).toBeNull();
    expect(islandResultOf(null)).toBeNull();
    expect(islandResultOf({ kind: "link", url: "https://www.tagesschau.de/a", title: " Nachrichten " })).toEqual({ kind: "link", url: "https://www.tagesschau.de/a", title: "Nachrichten" });
    expect(islandResultOf({ kind: "link", url: "javascript:alert(1)", title: "Nachrichten" })).toBeNull();
    expect(islandResultOf({ kind: "finderHint" })).toEqual({ kind: "finderHint" });
    const videos = [1, 2, 3, 4].map((n) => ({ id: `id${n}&x=1`, title: `Video ${n}`, channel: "Kanal", duration: "3:10", thumbnail: "" }));
    const found = islandResultOf({ kind: "videos", videos, playing: true } as unknown as Parameters<typeof islandResultOf>[0]);
    expect(found).toMatchObject({ kind: "videos", playing: true, items: [{ title: "Video 1", url: "https://www.youtube.com/watch?v=id1%26x%3D1" }, { title: "Video 2" }, { title: "Video 3" }] });
  });

  it("shows where an address really leads", () => {
    expect(safeLink(" https://Example.com ")).toBe("https://example.com/");
    // A name in letters that only look like the real ones comes out as what it is.
    expect(safeLink("https://pаypal.com/login")).toMatch(/^https:\/\/xn--/);
    for (const bad of ["https://bank.de@boese.example", "file:///c:/x", "javascript:alert(1)", "www.ohne.de", ""]) expect(safeLink(bad), bad).toBeNull();
    expect(shownAddress("https://www.example.com/wiki/Berlin/")).toBe("example.com/wiki/Berlin");
  });
});

describe("NOVA leading the island", () => {
  const inputs = { modules: { ...DEFAULT_ISLAND_PREFS.modules, ai: false }, order: DEFAULT_ORDER, callsFirst: true, call: null, ai: "listening" as const, aiReply: true, notification: null, music: "playing" as const };

  it("comes first in a conversation, even with its module off, but never over a ringing call", () => {
    expect(arrange({ ...inputs, aiLeads: true })).toEqual({ primary: "ai", secondary: "music" });
    expect(arrange({ ...inputs, aiLeads: false }).primary).toBe("music");
    const ringing = { callId: "x", state: "ringing" as const, name: "Mama", number: null, photo: null, canAnswer: true, canDecline: true };
    expect(arrange({ ...inputs, aiLeads: true, call: ringing })).toEqual({ primary: "call", secondary: null });
  });
});

describe("when NOVA takes the island and gives it back", () => {
  beforeEach(() => vi.useFakeTimers());
  afterEach(() => vi.useRealTimers());

  it("holds it while a conversation runs, lets the reply be read, then lets go", () => {
    const { result, rerender } = renderHook(({ value, typing }) => useNovaPresence(value, typing), { initialProps: { value: IDLE_ASSISTANT, typing: false } });
    expect(result.current).toEqual({ focus: false, wake: 0 });
    rerender({ value: nova({ state: "listening" }), typing: false });
    expect(result.current).toEqual({ focus: true, wake: 1 });
    rerender({ value: nova({ state: "speaking", reply: "Es ist neun Uhr." }), typing: false });
    expect(result.current.wake).toBe(1);
    rerender({ value: { ...nova({ state: "completed", reply: "Es ist neun Uhr." }), active: false }, typing: false });
    expect(result.current.focus).toBe(true);
    act(() => vi.advanceTimersByTime(lingerMs(nova({ reply: "Es ist neun Uhr." })) + 100));
    expect(result.current.focus).toBe(false);
    // Typing holds it too, and a new wake counts again.
    rerender({ value: { ...IDLE_ASSISTANT }, typing: true });
    expect(result.current.focus).toBe(true);
    rerender({ value: nova({ state: "listening" }), typing: false });
    expect(result.current.wake).toBe(2);
  });

  it("doesn't take a reply away from under the pointer", () => {
    const over = { ...nova({ state: "completed", reply: "Es ist neun Uhr." }), active: false };
    const { result, rerender } = renderHook(({ value, held }) => useNovaPresence(value, false, false, held), { initialProps: { value: nova({ state: "completed", reply: "Es ist neun Uhr." }), held: false } });
    expect(result.current.focus).toBe(true);
    rerender({ value: over, held: true });
    act(() => vi.advanceTimersByTime(120_000));
    expect(result.current.focus).toBe(true);
    rerender({ value: over, held: false });
    act(() => vi.advanceTimersByTime(1_000));
    expect(result.current.focus).toBe(true);
    act(() => vi.advanceTimersByTime(3_000));
    expect(result.current.focus).toBe(false);
    // The pointer on an island without NOVA doesn't bring the old reply back.
    rerender({ value: over, held: true });
    expect(result.current.focus).toBe(false);
  });

  it("keeps a step that waits for an OK on screen", () => {
    const { result } = renderHook(() => useNovaPresence({ ...IDLE_ASSISTANT, confirm: { id: "c", title: "Papierkorb leeren", detail: null, risk: "confirm" } }, false));
    expect(result.current.focus).toBe(true);
  });
});

// ---------------------------------------------------------------------------
// What the controls do
// ---------------------------------------------------------------------------

function actions(): IslandActions {
  return { mediaControl: vi.fn(), lyrics: vi.fn(async () => []), callAction: vi.fn(), talk: vi.fn(), send: vi.fn(), command: vi.fn(), menu: vi.fn() };
}

function Nova({ value, on, typing = false, onTyping = vi.fn(), onExpanded = vi.fn() }: { value: IslandAssistant; on: IslandActions; typing?: boolean; onTyping?: (typing: boolean) => void; onExpanded?: (open: boolean) => void }) {
  const data: IslandData = { ...EMPTY_DATA, nova: value, novaFocus: true };
  return <IslandView prefs={DEFAULT_ISLAND_PREFS} data={data} actions={on} expanded lyrics={false} hovered={false} onExpanded={onExpanded} onLyrics={vi.fn()} typing={typing} onTyping={onTyping} />;
}

const pill = () => document.querySelector<HTMLElement>(".island")!;

describe("NOVA's island, opened", () => {
  it("listens: stop, or type instead", () => {
    const on = actions();
    const onTyping = vi.fn();
    const onExpanded = vi.fn();
    render(<Nova value={nova({ state: "listening", heard: "Wie wird das Wetter" })} on={on} onTyping={onTyping} onExpanded={onExpanded} />);
    expect(pill().dataset.nova).toBe("true");
    expect(pill().style.width).toBe("440px");
    expect(screen.getByText("Ich höre zu")).toBeTruthy();
    expect(pill().textContent).toContain("Wie wird das Wetter");
    fireEvent.click(screen.getByRole("button", { name: "Lieber tippen" }));
    expect(on.command).toHaveBeenLastCalledWith({ kind: "stop" });
    expect(onTyping).toHaveBeenLastCalledWith(true);
    fireEvent.click(screen.getByRole("button", { name: "Abbrechen" }));
    expect(on.command).toHaveBeenCalledTimes(2);
    // Controls act for themselves: the island stays as it is.
    expect(onExpanded).not.toHaveBeenCalled();
  });

  it("thinks with the question in view, and can be stopped", () => {
    const on = actions();
    render(<Nova value={nova({ state: "searching", heard: "Wo ist die Rechnung?", task: "Sucht in Downloads" })} on={on} />);
    expect(pill().textContent).toContain("„Wo ist die Rechnung?“");
    expect(pill().textContent).toContain("Sucht in Downloads …");
    fireEvent.click(screen.getByRole("button", { name: "Stopp" }));
    expect(on.command).toHaveBeenLastCalledWith({ kind: "stop" });
  });

  it("speaks with a line of how much is said, and can be stopped", () => {
    const on = actions();
    const now = Date.now();
    render(<Nova value={nova({ state: "speaking", reply: "Morgen wird es wechselhaft.", speech: { startedAt: now, endsAt: now + 5000 } })} on={on} />);
    expect(document.querySelector(".nova-progress")).not.toBeNull();
    expect(document.querySelectorAll(".nova-word")).toHaveLength(4);
    fireEvent.click(screen.getByRole("button", { name: "Stopp" }));
    expect(on.command).toHaveBeenLastCalledWith({ kind: "stop" });
  });

  it("offers to go on, type or close once the reply is done", () => {
    const on = actions();
    const onTyping = vi.fn();
    render(<Nova value={nova({ state: "completed", reply: "Erledigt, der Papierkorb ist leer." })} on={on} onTyping={onTyping} />);
    expect(document.querySelector(".nova-progress")).toBeNull();
    fireEvent.click(screen.getByRole("button", { name: "Weiter sprechen" }));
    expect(on.talk).toHaveBeenCalledTimes(1);
    fireEvent.click(screen.getByRole("button", { name: "Tippen" }));
    expect(onTyping).toHaveBeenLastCalledWith(true);
    fireEvent.click(screen.getByRole("button", { name: "Schließen" }));
    expect(on.command).toHaveBeenLastCalledWith({ kind: "dismiss" });
  });

  it("asks before a step and sends the answer, saying so plainly when it can't be undone", () => {
    const on = actions();
    const { rerender } = render(<Nova value={nova({ state: "executing", confirm: { id: "c1", title: "Papierkorb leeren", detail: "106 Elemente", risk: "confirm" } })} on={on} />);
    expect(pill().textContent).toContain("NOVA möchte");
    expect(pill().textContent).toContain("Papierkorb leeren");
    expect(pill().dataset.attention).toBe("true");
    expect(screen.queryByText(/nicht rückgängig/)).toBeNull();
    fireEvent.click(screen.getByRole("button", { name: "Erlauben" }));
    expect(on.command).toHaveBeenLastCalledWith({ kind: "confirm", id: "c1", approved: true });
    fireEvent.click(screen.getByRole("button", { name: "Ablehnen" }));
    expect(on.command).toHaveBeenLastCalledWith({ kind: "confirm", id: "c1", approved: false });
    // A letter is shown from its first line to its last, not its first two.
    rerender(<Nova value={nova({ state: "executing", confirm: { id: "c3", title: "Mail senden", detail: "An: jana@example.com\n\nFreitag passt.\nLuca", risk: "confirm" } })} on={on} />);
    expect(screen.getByRole("region", { name: "Was NOVA tun will" }).textContent).toBe("An: jana@example.com\n\nFreitag passt.\nLuca");
    // SECURITY: neither does a long command hide its end behind "…", nor a long title.
    const command = `echo hallo ${"und ".repeat(60)}format d:`;
    rerender(<Nova value={nova({ state: "executing", confirm: { id: "c4", title: "In „Terminal“ tippen", detail: command, risk: "high" } })} on={on} />);
    expect(screen.getByRole("region", { name: "Was NOVA tun will" }).textContent).toBe(command);
    const title = `„${"Wort ".repeat(60)}“ suchen`;
    // Wide spaces take room on the page, so they count: nothing hides behind them.
    const pushed = `Bin gleich da${"\u00A0".repeat(300)}Geheim`;
    rerender(<Nova value={nova({ state: "executing", confirm: { id: "c6", title: "Auf Discord schreiben", detail: pushed, risk: "confirm" } })} on={on} />);
    expect(screen.getByRole("region", { name: "Was NOVA tun will" }).textContent).toBe(pushed);
    rerender(<Nova value={nova({ state: "executing", confirm: { id: "c5", title, detail: null, risk: "confirm" } })} on={on} />);
    expect(screen.getByRole("region", { name: "Was NOVA tun will" }).textContent).toBe(title);
    rerender(<Nova value={nova({ state: "executing", confirm: { id: "c2", title: "Herunterfahren", detail: null, risk: "high" } })} on={on} />);
    expect(screen.getByText(/Lässt sich nicht rückgängig machen/)).toBeTruthy();
    expect(screen.getByRole("button", { name: "Erlauben" }).dataset.tone).toBe("danger");
  });

  it("shows the picture it would send, and lets the user black things out first", () => {
    const on = actions();
    render(<Nova value={nova({ state: "executing", confirm: { id: "c1", title: "Screenshot an die Jungs schicken", detail: "Bildschirm 1", risk: "confirm", picture: "data:image/jpeg;base64,AAAA" } })} on={on} />);
    expect(screen.getByAltText("Das Bild, das NOVA schicken will").getAttribute("src")).toBe("data:image/jpeg;base64,AAAA");
    expect(screen.getByRole("button", { name: "Erlauben" })).toBeTruthy();
    fireEvent.click(screen.getByRole("button", { name: "Schwärzen …" }));
    expect(on.command).toHaveBeenLastCalledWith({ kind: "editPicture", id: "c1" });
  });

  it("shows what came of a reply and acts on it", () => {
    const on = actions();
    const { rerender } = render(<Nova value={nova({ state: "completed", reply: "Dein Timer läuft.", result: { kind: "timer", id: 7, label: "Pizza", endsAt: Date.now() + 65_000 } })} on={on} />);
    expect(pill().textContent).toContain("Pizza");
    expect(pill().textContent).toMatch(/1:0[45]/);
    fireEvent.click(screen.getByRole("button", { name: "Abbrechen" }));
    expect(on.command).toHaveBeenLastCalledWith({ kind: "cancelTimer", id: 7 });
    rerender(<Nova value={nova({ state: "completed", reply: "Gefunden.", result: { kind: "files", items: [{ name: "Rechnung.pdf", path: "C:/Rechnung.pdf" }] } })} on={on} />);
    fireEvent.click(screen.getByRole("button", { name: "Rechnung.pdf" }));
    expect(on.command).toHaveBeenLastCalledWith({ kind: "open", path: "C:/Rechnung.pdf" });
    rerender(<Nova value={nova({ state: "completed", reply: "Fährt herunter.", result: { kind: "power", action: "shutdown", at: Date.now() + 30_000 } })} on={on} />);
    fireEvent.click(screen.getByRole("button", { name: "Abbrechen" }));
    expect(on.command).toHaveBeenLastCalledWith({ kind: "cancelPower" });
  });

  it("lets a long reply scroll, be copied as it was written, and its addresses be opened", async () => {
    const on = { ...actions(), hold: vi.fn() };
    const onExpanded = vi.fn();
    const writeText = vi.fn(async () => {});
    Object.defineProperty(navigator, "clipboard", { value: { writeText }, configurable: true });
    const reply = `${LONG.repeat(12)} Quelle`;
    const links = [{ start: reply.length - 6, end: reply.length, url: "https://www.dwd.de/berlin" }];
    render(<Nova value={nova({ state: "completed", reply, links, source: "**wie geschrieben**" })} on={on} onExpanded={onExpanded} />);
    const box = screen.getByRole("region", { name: "Antwort von NOVA" });
    expect(box.tabIndex).toBe(0);
    // Marking words is no click on the island.
    fireEvent.click(box);
    expect(onExpanded).not.toHaveBeenCalled();
    const link = screen.getByRole("link", { name: "Quelle" });
    expect(link.title).toBe("https://www.dwd.de/berlin");
    expect(document.querySelector(".nova-address")).toBeNull();
    fireEvent.pointerEnter(link);
    expect(document.querySelector(".nova-address")?.textContent).toBe("dwd.de/berlin");
    fireEvent.click(link);
    expect(on.command).toHaveBeenLastCalledWith({ kind: "openLink", url: "https://www.dwd.de/berlin" });
    fireEvent.pointerLeave(link);
    expect(document.querySelector(".nova-address")).toBeNull();
    fireEvent.keyDown(link, { key: "Enter" });
    expect(on.command).toHaveBeenCalledTimes(2);
    expect(onExpanded).not.toHaveBeenCalled();
    fireEvent.click(screen.getByRole("button", { name: "Antwort kopieren" }));
    expect(writeText).toHaveBeenCalledWith("**wie geschrieben**");
    expect(await screen.findByRole("button", { name: "Kopiert" })).toBeTruthy();
  });

  it("has no scroll box and no links where there is nothing to scroll or open", () => {
    render(<Nova value={nova({ state: "thinking", reply: "Moment", streaming: true })} on={actions()} />);
    expect(screen.queryByRole("region", { name: "Antwort von NOVA" })).toBeNull();
    // Half a reply isn't copied.
    expect(screen.queryByRole("button", { name: "Antwort kopieren" })).toBeNull();
  });

  it("offers one clear thing to do with a page, a document, videos, a screenshot and missing folders", async () => {
    const copyPicture = vi.fn(async () => {});
    const on = { ...actions(), copyPicture };
    const show = (result: IslandAssistant["result"]) => <Nova value={nova({ state: "completed", reply: "Bitte sehr.", result })} on={on} />;
    const { rerender } = render(show({ kind: "link", url: "https://www.dwd.de/berlin", title: "Wetter in Berlin" }));
    expect(pill().textContent).toContain("Wetter in Berlin");
    expect(pill().textContent).toContain("dwd.de/berlin");
    fireEvent.click(screen.getByRole("button", { name: "Öffnen" }));
    expect(on.command).toHaveBeenLastCalledWith({ kind: "openLink", url: "https://www.dwd.de/berlin" });
    rerender(show({ kind: "document", name: "Einkauf.docx", folder: "Dokumente", path: "C:/Dokumente/Einkauf.docx" }));
    fireEvent.click(screen.getByRole("button", { name: "Öffnen" }));
    expect(on.command).toHaveBeenLastCalledWith({ kind: "open", path: "C:/Dokumente/Einkauf.docx" });
    rerender(show({ kind: "videos", playing: true, items: [{ title: "Lofi", channel: "Beats", url: "https://www.youtube.com/watch?v=a" }, { title: "Jazz", channel: "Cafe", url: "https://www.youtube.com/watch?v=b" }] }));
    expect(screen.getByRole("list", { name: "Läuft auf YouTube" }).textContent).toContain("Läuft gerade");
    fireEvent.click(screen.getByRole("button", { name: /Jazz/ }));
    expect(on.command).toHaveBeenLastCalledWith({ kind: "openLink", url: "https://www.youtube.com/watch?v=b" });
    rerender(show({ kind: "finderHint" }));
    fireEvent.click(screen.getByRole("button", { name: "Ordner wählen" }));
    expect(on.command).toHaveBeenLastCalledWith({ kind: "openNova", section: "finder" });
    rerender(show({ kind: "screenshot", label: "Bildschirm 1", picture: "data:image/jpeg;base64,AAAA" }));
    expect(screen.getByAltText("Was NOVA gesehen hat")).toBeTruthy();
    fireEvent.click(screen.getByRole("button", { name: "Bild kopieren" }));
    expect(copyPicture).toHaveBeenCalledOnce();
    expect(await screen.findByRole("button", { name: "Kopiert" })).toBeTruthy();
  });

  it("says what went wrong and offers another try", () => {
    const on = actions();
    render(<Nova value={nova({ state: "error", problem: "Ich erreiche gerade keinen KI-Dienst." })} on={on} />);
    expect(pill().textContent).toContain("Ich erreiche gerade keinen KI-Dienst.");
    fireEvent.click(screen.getByRole("button", { name: "Noch mal sprechen" }));
    expect(on.talk).toHaveBeenCalledTimes(1);
  });

  it("takes a typed request: Enter sends it, Esc closes, and the pill itself stays out of the keys", () => {
    const on = actions();
    const onTyping = vi.fn();
    const onExpanded = vi.fn();
    render(<Nova value={IDLE_ASSISTANT} typing on={on} onTyping={onTyping} onExpanded={onExpanded} />);
    const field = screen.getByRole("textbox", { name: "Nachricht an NOVA" });
    expect(screen.getByRole("button", { name: "An NOVA schicken" })).toHaveProperty("disabled", true);
    fireEvent.click(field);
    fireEvent.change(field, { target: { value: "  Wie spät ist es in Tokio?  " } });
    fireEvent.keyDown(field, { key: " " });
    expect(onExpanded).not.toHaveBeenCalled();
    fireEvent.submit(field.closest("form")!);
    expect(on.send).toHaveBeenCalledWith("Wie spät ist es in Tokio?");
    expect(onTyping).toHaveBeenLastCalledWith(false);
    onTyping.mockClear();
    fireEvent.keyDown(field, { key: "Escape" });
    expect(onTyping).toHaveBeenLastCalledWith(false);
    expect(onExpanded).not.toHaveBeenCalled();
  });

  it("takes a file along, says so when that fails, and leaves none behind", async () => {
    const attach = vi.fn<NonNullable<IslandActions["attach"]>>(async () => [{ label: "Vertrag.pdf", kind: "text", preview: null }]);
    const detach = vi.fn();
    const on = { ...actions(), attach, detach };
    const { unmount } = render(<Nova value={IDLE_ASSISTANT} typing on={on} />);
    attach.mockRejectedValueOnce("Die Datei ist zu groß.");
    fireEvent.click(screen.getByRole("button", { name: "Datei anhängen" }));
    expect((await screen.findByRole("alert")).textContent).toBe("Die Datei ist zu groß.");
    fireEvent.click(screen.getByRole("button", { name: "Datei anhängen" }));
    expect(await screen.findByText("Vertrag.pdf")).toBeTruthy();
    expect(screen.queryByRole("alert")).toBeNull();
    fireEvent.click(screen.getByRole("button", { name: "Anhang entfernen" }));
    expect(detach).toHaveBeenCalledTimes(1);
    expect(screen.queryByText("Vertrag.pdf")).toBeNull();
    // Closed with a file in it: the next question doesn't carry it along.
    fireEvent.click(screen.getByRole("button", { name: "Datei anhängen" }));
    await screen.findByText("Vertrag.pdf");
    unmount();
    expect(detach).toHaveBeenCalledTimes(2);
    // Sent, it goes with the words.
    render(<Nova value={IDLE_ASSISTANT} typing on={on} />);
    fireEvent.click(screen.getByRole("button", { name: "Datei anhängen" }));
    await screen.findByText("Vertrag.pdf");
    const field = screen.getByRole("textbox", { name: "Nachricht an NOVA" });
    fireEvent.change(field, { target: { value: "Fass das zusammen" } });
    fireEvent.submit(field.closest("form")!);
    expect(on.send).toHaveBeenCalledWith("Fass das zusammen");
    cleanup();
    expect(detach).toHaveBeenCalledTimes(2);
  });

  it("is a Studio scene too: thinking and speaking, opened", () => {
    for (const id of ["aiThinking", "aiReply"] as const) {
      const scene = sceneById(id);
      expect(scene.expanded).toBe(true);
      expect(scene.data(0).novaFocus).toBe(true);
    }
  });
});
