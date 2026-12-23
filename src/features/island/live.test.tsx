// NOVA Live in the island: where it stands among everything else, what its bubble says and
// does, and that it stays the bubble while NOVA works, answers and asks.

import { act, fireEvent, render, screen } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { stopLive } from "@/features/nova-live/live";
import * as native from "@/lib/native";
import { IDLE_ASSISTANT, type IslandAssistant } from "./assistant";
import { EMPTY_DATA, type IslandActions, type IslandData, type IslandLive, layoutOf } from "./data";
import { IslandView } from "./IslandView";
import { BUBBLE, drop, flower, pane } from "./bubble";
import { DID_SHOWN_MS, HANDED_MS, PROBLEM_SHOWN_MS, SENTENCE_SHOWN_MS, WORDS_SHOWN_MS } from "./LiveBubble";
import { arrange, LIVE_LABEL_WIDTH, liveSize, MAX_ISLAND, MAX_PILL, pillSize } from "./priority";
import { sceneById } from "./scenes";
import { DEFAULT_ISLAND_PREFS, DEFAULT_ORDER, type IslandPrefs } from "./types";

vi.mock("@/lib/native", () => ({ callNative: vi.fn(async () => ({ on: false })), isDesktop: () => true }));

const LIVE: IslandLive = { on: true, phase: "listening", heard: "", final: true, did: null, problem: null, dictating: false, since: 0, didAt: null };
const live = (patch: Partial<IslandLive> = {}): IslandLive => ({ ...LIVE, ...patch });
const music = sceneById("music").data(0).media;
const ringing = { callId: "c", state: "ringing" as const, name: "Mama", number: null, photo: null, canAnswer: true, canDecline: true };
const running = { ...ringing, state: "active" as const };

function actions(): IslandActions {
  return { mediaControl: vi.fn(), lyrics: vi.fn(async () => []), callAction: vi.fn(), talk: vi.fn(), send: vi.fn(), command: vi.fn(), menu: vi.fn(), liveStop: vi.fn() };
}

function Island({ data, on = actions(), prefs = DEFAULT_ISLAND_PREFS, onExpanded = vi.fn(), expanded = false, hovered = false }: { data: Partial<IslandData>; on?: IslandActions; prefs?: IslandPrefs; onExpanded?: (open: boolean) => void; expanded?: boolean; hovered?: boolean }) {
  return <IslandView prefs={prefs} data={{ ...EMPTY_DATA, ...data }} actions={on} expanded={expanded} lyrics={false} hovered={hovered} onExpanded={onExpanded} onLyrics={vi.fn()} />;
}

const pill = () => document.querySelector<HTMLElement>(".island")!;
const words = () => document.querySelector<HTMLElement>(".live-words")!;
const label = () => document.querySelector<HTMLElement>(".live-label")!;
const quiet = { width: `${BUBBLE}px`, height: `${liveSize(null, DEFAULT_ISLAND_PREFS.edge).height}px` };

describe("where NOVA Live stands", () => {
  const nothing = { modules: { ...DEFAULT_ISLAND_PREFS.modules, ai: false }, order: DEFAULT_ORDER, callsFirst: true, call: null, ai: "idle" as const, aiReply: false, notification: null, music: null };

  it("leads over music and a running call, also with NOVA's module off; a ringing call still comes first", () => {
    expect(arrange({ ...nothing, live: true })).toEqual({ primary: "ai", secondary: null });
    // Music and a call don't hide it: they stand beside it.
    expect(arrange({ ...nothing, live: true, music: "playing" })).toEqual({ primary: "ai", secondary: "music" });
    expect(arrange({ ...nothing, live: true, music: "playing", call: running })).toEqual({ primary: "ai", secondary: "call" });
    expect(arrange({ ...nothing, live: true, order: ["music", "notifications", "calls", "system", "ai"], callsFirst: false, music: "playing" }).primary).toBe("ai");
    expect(arrange({ ...nothing, live: true, call: ringing })).toEqual({ primary: "call", secondary: null });
    expect(arrange({ ...nothing, live: false, music: "playing" }).primary).toBe("music");
  });

  it("keeps the bubble whatever NOVA does; only a ringing call comes first", () => {
    expect(layoutOf(DEFAULT_ISLAND_PREFS, { ...EMPTY_DATA, live: live() }).live).toBe(true);
    expect(layoutOf(DEFAULT_ISLAND_PREFS, { ...EMPTY_DATA, live: live({ on: false }) }).live).toBe(false);
    const asking = { ...IDLE_ASSISTANT, confirm: { id: "c", title: "Mail an Lena senden", detail: null, risk: "confirm" as const } };
    expect(layoutOf(DEFAULT_ISLAND_PREFS, { ...EMPTY_DATA, live: live(), nova: asking, novaFocus: true })).toMatchObject({ live: true, arrangement: { primary: "ai" } });
    // A ringing call takes the island as always.
    expect(layoutOf(DEFAULT_ISLAND_PREFS, { ...EMPTY_DATA, live: live(), call: ringing })).toMatchObject({ live: false, ringing: true });
  });

  it("takes only the bubble's place in the quiet, and room under it for the label", () => {
    expect(liveSize(null, false)).toEqual({ width: BUBBLE, height: BUBBLE });
    // On the edge it hangs free of the bezel.
    expect(liveSize(null, true).height).toBeGreaterThan(BUBBLE);
    for (const kind of ["ready", "words", "work", "did", "say", "warn"] as const) {
      const size = liveSize(kind, true);
      expect(size.width).toBe(LIVE_LABEL_WIDTH[kind]);
      expect(size.width <= MAX_PILL.width && size.height <= MAX_PILL.height).toBe(true);
      expect(pillSize({ primary: "ai", secondary: "music" }, false, { dot: true, lyrics: false, ringing: false, live: size })).toEqual(size);
    }
  });
});

describe("the bubble's shapes", () => {
  const curves = (path: string) => path.match(/C/g)?.length;

  it("have the same number of points, or CSS couldn't turn one into the next", () => {
    const count = curves(flower());
    expect(count).toBeGreaterThan(20);
    for (const path of [drop(0), drop(-9), pane(-22, 0, 120, 30, 22, 22), pane(-150, -9, 376, 38, 0, 22), pane(-182, -9, 440, 200, 0, 30)]) {
      expect(curves(path), path).toBe(count);
      expect(path).toMatch(/^M[-\d. C]+Z$/);
    }
  });

  it("stay inside their box, and the pane is the pill's own outline", () => {
    const numbers = (path: string) => [...path.matchAll(/(-?[\d.]+) (-?[\d.]+)(?=C|Z)/g)].map((m) => [Number(m[1]), Number(m[2])] as const);
    for (const [x, y] of numbers(flower())) expect(Math.min(x, y) >= 0 && Math.max(x, y) <= BUBBLE).toBe(true);
    const points = numbers(pane(-22, 0, 120, 30, 15, 15));
    const xs = points.map(([x]) => x);
    const ys = points.map(([, y]) => y);
    expect([Math.min(...ys), Math.max(...ys)]).toEqual([0, 30]);
    expect(Math.min(...xs)).toBeLessThan(-21);
    expect(Math.max(...xs)).toBeGreaterThan(97);
  });
});

describe("NOVA Live's bubble", () => {
  beforeEach(() => vi.useFakeTimers());
  afterEach(() => vi.useRealTimers());

  it("shows the words as they come, lighter until the phrase is complete", () => {
    const { rerender } = render(<Island data={{ live: live() }} />);
    expect(pill().dataset.live).toBe("true");
    // Nobody speaks: the bubble alone.
    expect(pill().style).toMatchObject(quiet);
    expect(label().dataset.shown).toBeUndefined();
    rerender(<Island data={{ live: live({ phase: "hearing", heard: "Öffne Pin", final: false }) }} />);
    expect(words().textContent).toBe("Öffne Pin");
    expect(words().dataset.final).toBe("false");
    expect(label().dataset.shown).toBe("true");
    expect(pill().style.width).toBe(`${LIVE_LABEL_WIDTH.words}px`);
    rerender(<Island data={{ live: live({ phase: "doing", heard: "Öffne Pinterest", final: true }) }} />);
    expect(words().dataset.final).toBe("true");
    expect(screen.getByRole("button", { name: "NOVA Live hört zu" })).toBeTruthy();
  });

  it("says what NOVA did for a moment, then lets it go", () => {
    render(<Island data={{ live: live({ heard: "Öffne Pinterest", did: "Pinterest geöffnet", didAt: Date.now() }) }} />);
    expect(screen.getByRole("status").textContent).toBe("Pinterest geöffnet");
    expect(label().dataset).toMatchObject({ kind: "did", shown: "true" });
    act(() => vi.advanceTimersByTime(DID_SHOWN_MS + 50));
    expect(label().dataset.shown).toBeUndefined();
    expect(pill().style).toMatchObject(quiet);
  });

  it("says a sentence as one, without a tick, and long enough to read it", () => {
    render(<Island data={{ live: live({ heard: "Öffne", did: "Was soll ich öffnen?", didAt: Date.now() }) }} />);
    expect(words().textContent).toBe("Was soll ich öffnen?");
    expect(label().dataset.kind).toBe("say");
    act(() => vi.advanceTimersByTime(DID_SHOWN_MS + 50));
    expect(label().dataset.shown).toBe("true");
    act(() => vi.advanceTimersByTime(SENTENCE_SHOWN_MS));
    expect(label().dataset.shown).toBeUndefined();
  });

  it("shows for as long as it lasts that everything is being written down", () => {
    const { rerender } = render(<Island data={{ live: live({ dictating: true }) }} />);
    expect(words().textContent).toBe("Ich schreibe mit");
    act(() => vi.advanceTimersByTime(60_000));
    expect(label().dataset.shown).toBe("true");
    rerender(<Island data={{ live: live() }} />);
    expect(label().dataset.shown).toBeUndefined();
  });

  it("lets words go that nothing came of, and says at the start and under the pointer that it listens", () => {
    const { rerender } = render(<Island data={{ live: live({ since: Date.now() }) }} />);
    expect(label().dataset.shown).toBe("true");
    expect(words().textContent).toBe("Ich höre zu");
    act(() => vi.advanceTimersByTime(5000));
    expect(label().dataset.shown).toBeUndefined();
    rerender(<Island data={{ live: live({ heard: "Ja genau" }) }} />);
    expect(words().textContent).toBe("Ja genau");
    act(() => vi.advanceTimersByTime(WORDS_SHOWN_MS + 50));
    expect(label().dataset.shown).toBeUndefined();
    rerender(<Island data={{ live: live({ heard: "Ja genau" }) }} hovered />);
    expect(label().dataset.shown).toBe("true");
    expect(words().textContent).toBe("Ich höre zu");
  });

  it("says that it works while NOVA AI has it, and puts a problem where the words were", () => {
    const { rerender } = render(<Island data={{ live: live({ phase: "thinking", heard: "Wie wird das Wetter" }) }} />);
    expect(words().textContent).toBe("Denkt nach");
    expect(document.querySelector<HTMLElement>(".live")!.dataset.working).toBe("true");
    rerender(<Island data={{ live: live({ heard: "Lauter", problem: "Das Mikrofon ist nicht mehr da.", didAt: Date.now() }) }} />);
    expect(words().textContent).toBe("Das Mikrofon ist nicht mehr da.");
    expect(label().dataset.kind).toBe("warn");
    expect(screen.queryByText("Lauter")).toBeNull();
  });

  it("swells with the voice", () => {
    render(<Island data={{ live: live({ level: 0.5 }) }} />);
    expect(document.querySelector<HTMLElement>(".live-bubble")!.style.getPropertyValue("--live")).toBe("0.500");
  });

  it("ends Live with its own button and never opens", () => {
    const on = actions();
    const onExpanded = vi.fn();
    render(<Island data={{ live: live() }} on={on} onExpanded={onExpanded} />);
    fireEvent.click(screen.getByRole("button", { name: "NOVA Live beenden" }));
    expect(on.liveStop).toHaveBeenCalledOnce();
    fireEvent.click(pill());
    fireEvent.keyDown(pill(), { key: "Enter" });
    expect(onExpanded).not.toHaveBeenCalled();
    expect(on.talk).not.toHaveBeenCalled();
  });

  it("asks Rust to stop through the contract's command", () => {
    vi.useRealTimers();
    const on = { ...actions(), liveStop: () => void stopLive() };
    render(<Island data={{ live: live() }} on={on} />);
    fireEvent.click(screen.getByRole("button", { name: "NOVA Live beenden" }));
    expect(native.callNative).toHaveBeenCalledWith("nova_live_stop");
  });

  it("keeps music and NOVA's own dot out of the bubble", () => {
    render(<Island data={{ live: live(), media: music }} prefs={{ ...DEFAULT_ISLAND_PREFS, dotInIsland: true }} />);
    expect(document.querySelector(".island-secondary")).toBeNull();
    expect(document.querySelector(".island-dot")).toBeNull();
    expect(pill().style).toMatchObject(quiet);
  });

  const bubble = () => document.querySelector<HTMLElement>(".live-bubble");
  const card = () => document.querySelector<HTMLElement>(".live-card");
  const nova = (patch: Partial<IslandAssistant>): IslandAssistant => ({ ...IDLE_ASSISTANT, active: true, ...patch });

  it("stays the bubble through a whole task: each step, then the answer, in the line under it", () => {
    const on = actions();
    const show = (patch: Partial<IslandAssistant>, focus = true) => <Island on={on} data={{ live: live(), nova: nova(patch), novaFocus: focus }} />;
    const { rerender } = render(show({ state: "thinking", heard: "Zeichne ein Haus" }));
    const first = bubble();
    expect(words().textContent).toBe("Denkt nach");
    rerender(show({ state: "executing", task: "In Paint zeichnen", reply: "Ich fange an." }));
    expect(words().textContent).toBe("In Paint zeichnen");
    expect(document.querySelector<HTMLElement>(".live")!.dataset.working).toBe("true");
    // The stop is for the task now; Live goes on.
    fireEvent.click(screen.getByRole("button", { name: "Aufgabe stoppen" }));
    expect(on.command).toHaveBeenCalledWith({ kind: "stop" });
    expect(on.liveStop).not.toHaveBeenCalled();
    rerender(show({ state: "completed", reply: "Ich fange an.\n\nDas Haus steht.", closing: "Das Haus steht.", result: { kind: "screenshot", label: "Bildschirm 1", picture: null } }));
    expect(screen.getByRole("status").textContent).toBe("Das Haus steht.");
    expect(label().dataset.kind).toBe("say");
    expect(card()).toBeNull();
    rerender(show({ state: "completed" }, false));
    expect(pill().style).toMatchObject(quiet);
    // The very same bubble all the way.
    expect(bubble()).toBe(first);
    expect(pill().dataset.open).toBe("false");
  });

  it("puts what needs more room on a card under the bubble, which stays", () => {
    const on = actions();
    const { rerender } = render(<Island on={on} data={{ live: live(), nova: nova({ confirm: { id: "c", title: "Mail an Lena senden", detail: null, risk: "confirm" } }), novaFocus: true }} />);
    expect(bubble()).toBeTruthy();
    expect(card()!.dataset.view).toBe("confirm");
    fireEvent.click(screen.getByRole("button", { name: "Erlauben" }));
    expect(on.command).toHaveBeenCalledWith({ kind: "confirm", id: "c", approved: true });
    fireEvent.click(screen.getByRole("button", { name: "NOVA Live beenden" }));
    expect(on.liveStop).toHaveBeenCalledOnce();
    const long = "Morgen wird es wechselhaft, am Vormittag regnet es immer wieder, ab dem Nachmittag kommt die Sonne durch und es werden bis zu neun Grad.";
    rerender(<Island on={on} data={{ live: live(), nova: nova({ state: "completed", reply: long }), novaFocus: true }} />);
    expect(card()!.dataset.view).toBe("reply");
    expect(card()!.textContent).toContain("ab dem Nachmittag");
    // The microphone is open anyway.
    expect(screen.queryByRole("button", { name: "Weiter sprechen" })).toBeNull();
    const { width, height } = pill().style;
    expect(Number.parseFloat(width) <= MAX_ISLAND.width && Number.parseFloat(height) <= MAX_ISLAND.height).toBe(true);
    // The user speaks again: their words come first.
    rerender(<Island on={on} data={{ live: live({ phase: "hearing", heard: "Und in Hamburg", final: false }), nova: nova({ state: "completed", reply: long }), novaFocus: true }} />);
    expect(card()).toBeNull();
    expect(words().textContent).toBe("Und in Hamburg");
    rerender(<Island on={on} data={{ live: live(), nova: nova({ state: "error", problem: "Kein Internet." }), novaFocus: true }} />);
    expect(card()!.dataset.view).toBe("problem");
    expect(bubble()).toBeTruthy();
  });

  it("shows the next words over what didn't work before, and lets a problem go by itself", () => {
    const problem = "Der Cursor steht in keinem Textfeld.";
    const { rerender } = render(<Island data={{ live: live({ problem, didAt: Date.now() }) }} />);
    expect(words().textContent).toBe(problem);
    expect(document.querySelector<HTMLElement>(".live")!.dataset.problem).toBe("true");
    rerender(<Island data={{ live: live({ phase: "hearing", heard: "Öffne Pain", final: false, problem, didAt: Date.now() }) }} />);
    expect(words().textContent).toBe("Öffne Pain");
    expect(label().dataset.kind).toBe("words");
    rerender(<Island data={{ live: live({ heard: "Öffne Pain", problem, didAt: Date.now() }) }} />);
    act(() => vi.advanceTimersByTime(PROBLEM_SHOWN_MS + 50));
    expect(label().dataset.shown).toBeUndefined();
    expect(document.querySelector<HTMLElement>(".live")!.dataset.problem).toBeUndefined();
  });

  it("shows a long problem whole, in as many lines as it takes", () => {
    const short = liveSize("warn", DEFAULT_ISLAND_PREFS.edge).height;
    const { rerender } = render(<Island data={{ live: live({ problem: "Vorne ist kein Fenster.", didAt: Date.now() }) }} />);
    expect(pill().style.height).toBe(`${short}px`);
    rerender(<Island data={{ live: live({ problem: "In diesem Spiel drücke ich nichts: Sein Schutz gegen Schummeln könnte dein Konto sperren.", didAt: Date.now() }) }} />);
    expect(label().dataset.lines).toBe("true");
    expect(Number.parseFloat(label().style.height)).toBeGreaterThan(34);
    expect(Number.parseFloat(pill().style.height) - short).toBe(Number.parseFloat(label().style.height) - 34);
  });

  it("says what was done meanwhile while NOVA works on, and its button goes on stopping the task", () => {
    const on = actions();
    const at = { nova: nova({ state: "executing", task: "In Paint zeichnen" }), novaFocus: true };
    const { rerender } = render(<Island on={on} data={{ live: live(), ...at }} />);
    act(() => vi.advanceTimersByTime(1000));
    rerender(<Island on={on} data={{ live: live({ heard: "Mach danach Musik an", did: "Danach: Mach danach Musik an", didAt: Date.now() }), ...at }} />);
    expect(words().textContent).toBe("Danach: Mach danach Musik an");
    expect(document.querySelector<HTMLElement>(".live")!.dataset.working).toBe("true");
    fireEvent.click(screen.getByRole("button", { name: "Aufgabe stoppen" }));
    expect(on.command).toHaveBeenCalledWith({ kind: "stop" });
    expect(on.liveStop).not.toHaveBeenCalled();
    act(() => vi.advanceTimersByTime(DID_SHOWN_MS + 50));
    expect(words().textContent).toBe("In Paint zeichnen");
  });

  it("thinks from the moment a request is on its way until NOVA AI has it", () => {
    const handedAt = Date.now() + 1000;
    const show = (patch: Partial<IslandAssistant>, focus: boolean) => <Island data={{ live: live({ heard: "Zeichne ein Haus", handedAt }), nova: nova(patch), novaFocus: focus }} />;
    const { rerender } = render(<Island data={{ live: live() }} />);
    act(() => vi.advanceTimersByTime(1000));
    rerender(show({ state: "idle" }, false));
    act(() => vi.advanceTimersByTime(WORDS_SHOWN_MS + 500));
    expect(words().textContent).toBe("Denkt nach");
    expect(label().dataset.shown).toBe("true");
    rerender(show({ state: "thinking", heard: "Zeichne ein Haus" }, true));
    rerender(show({ state: "completed", heard: "Zeichne ein Haus", reply: "Fertig." }, true));
    expect(words().textContent).toBe("Fertig.");
    // It is done: nothing goes on thinking once the answer has gone.
    rerender(show({ state: "idle", heard: "Zeichne ein Haus", reply: "Fertig." }, false));
    expect(label().dataset.shown).toBeUndefined();
  });

  it("doesn't think for ever about a request nobody took", () => {
    render(<Island data={{ live: live({ handedAt: Date.now() }) }} />);
    expect(words().textContent).toBe("Denkt nach");
    act(() => vi.advanceTimersByTime(HANDED_MS + 50));
    expect(label().dataset.shown).toBeUndefined();
  });

  it("is done thinking once the request was stopped before NOVA AI had it", () => {
    const handedAt = Date.now();
    const { rerender } = render(<Island data={{ live: live({ heard: "Mal ein Haus", handedAt }) }} />);
    expect(words().textContent).toBe("Denkt nach");
    act(() => vi.advanceTimersByTime(800));
    rerender(<Island data={{ live: live({ heard: "Stopp", did: "Angehalten", didAt: Date.now(), handedAt }) }} />);
    expect(words().textContent).toBe("Angehalten");
    act(() => vi.advanceTimersByTime(DID_SHOWN_MS + 50));
    expect(label().dataset.shown).toBeUndefined();
  });

  it("gives a sentence its time and its lines, also with something behind it that was done", () => {
    const open = "Word ist noch offen und fragt vielleicht, ob etwas gespeichert werden soll.";
    const { rerender } = render(<Island data={{ live: live({ did: open, didAt: Date.now() }) }} />);
    expect(label().dataset).toMatchObject({ kind: "say", lines: "true" });
    rerender(<Island data={{ live: live({ did: `${open} · Paint geöffnet`, didAt: Date.now() }) }} />);
    expect(label().dataset).toMatchObject({ kind: "say", lines: "true" });
    rerender(<Island data={{ live: live({ did: "Discord geöffnet · Lautstärke 40 %", didAt: Date.now() }) }} />);
    expect(label().dataset.kind).toBe("did");
  });

  it("lets an old answer go once something else was done, and shows a new one", () => {
    const long = "Morgen wird es wechselhaft, am Vormittag regnet es immer wieder, ab dem Nachmittag kommt die Sonne durch und es werden bis zu neun Grad.";
    const answer = { nova: nova({ state: "completed", reply: long }), novaFocus: true };
    const { rerender } = render(<Island data={{ live: live(), ...answer }} />);
    expect(card()!.dataset.view).toBe("reply");
    act(() => vi.advanceTimersByTime(1000));
    const louder = live({ heard: "Lauter", did: "Lautstärke 40 %", didAt: Date.now() });
    rerender(<Island data={{ live: louder, ...answer }} />);
    expect(card()).toBeNull();
    expect(words().textContent).toBe("Lautstärke 40 %");
    // Neither once that has been read, nor when NOVA comes to rest, nor under the pointer.
    act(() => vi.advanceTimersByTime(DID_SHOWN_MS + 50));
    rerender(<Island data={{ live: louder, nova: nova({ state: "idle", reply: long }), novaFocus: true }} hovered />);
    expect(card()).toBeNull();
    rerender(<Island data={{ live: louder, nova: nova({ state: "completed", heard: "Und übermorgen", reply: `Übermorgen auch. ${long}` }), novaFocus: true }} />);
    expect(card()!.textContent).toContain("Übermorgen auch.");
  });

  it("leaves an answer that is being read with the pointer on it", () => {
    const long = "Morgen wird es wechselhaft, am Vormittag regnet es immer wieder, ab dem Nachmittag kommt die Sonne durch und es werden bis zu neun Grad.";
    const answer = { nova: nova({ state: "completed", reply: long }), novaFocus: true };
    const { rerender } = render(<Island data={{ live: live(), ...answer }} hovered />);
    act(() => vi.advanceTimersByTime(1000));
    const paused = live({ heard: "Pause", did: "Pause", didAt: Date.now() });
    rerender(<Island data={{ live: paused, ...answer }} hovered />);
    expect(card()!.dataset.view).toBe("reply");
    // The pointer moves away: it still goes in its own time.
    rerender(<Island data={{ live: paused, ...answer }} />);
    expect(card()!.dataset.view).toBe("reply");
  });

  it("doesn't come back to the first words of a task that was stopped", () => {
    const { rerender } = render(<Island data={{ live: live(), nova: nova({ state: "executing", task: "In Paint zeichnen", reply: "Ich fange an." }), novaFocus: true }} />);
    act(() => vi.advanceTimersByTime(1000));
    const halted = live({ heard: "Stopp", did: "Angehalten", didAt: Date.now() });
    rerender(<Island data={{ live: halted, nova: nova({ state: "executing", task: "In Paint zeichnen", reply: "Ich fange an." }), novaFocus: true }} />);
    act(() => vi.advanceTimersByTime(100));
    rerender(<Island data={{ live: halted, nova: nova({ state: "idle", reply: "Ich fange an." }), novaFocus: true }} />);
    expect(words().textContent).toBe("Angehalten");
    act(() => vi.advanceTimersByTime(DID_SHOWN_MS + 50));
    expect(label().dataset.shown).toBeUndefined();
  });

  it("doesn't call something done when there was nothing to do, also under the pointer", () => {
    const { rerender } = render(<Island data={{ live: live(), nova: nova({ state: "completed" }), novaFocus: true }} hovered />);
    expect(words().textContent).toBe("Erledigt");
    rerender(<Island data={{ live: live(), nova: nova({ state: "idle" }), novaFocus: true }} hovered />);
    expect(words().textContent).toBe("Ich höre zu");
  });

  it("says on a question that the answer has to be clicked", () => {
    const question = { confirm: { id: "c", title: "Mail an Lena senden", detail: null, risk: "confirm" as const } };
    render(<Island data={{ live: live(), nova: nova(question), novaFocus: true }} />);
    expect(card()!.textContent).toContain("klick auf deine Antwort");
  });
});
