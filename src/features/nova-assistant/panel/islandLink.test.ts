import { beforeEach, describe, expect, it, vi } from "vitest";
import type { Item, ToolItem } from "../conversation";
import { isQuiet, islandAssistantOf, type LinkInput, quietEndMs, runIslandCommand } from "./islandLink";

const api = vi.hoisted(() => ({
  cancelTimer: vi.fn(async () => {}),
  cancelPower: vi.fn(async () => true),
  editAskedPicture: vi.fn(async () => {}),
  collapseAssistant: vi.fn(async () => {}),
  openPath: vi.fn(async () => {}),
  openWebPage: vi.fn(async () => {}),
  openNova: vi.fn(async () => {}),
}));
vi.mock("../api", async (original) => ({ ...(await original<typeof import("../api")>()), ...api }));

const voiceCalls = vi.hoisted(() => ({ stopSpeaking: vi.fn(), stopListening: vi.fn() }));
vi.mock("../voice", async (original) => ({ ...(await original<typeof import("../voice")>()), ...voiceCalls }));

const conversation = vi.hoisted(() => ({ busy: false, cancel: vi.fn(async () => {}), confirm: vi.fn(async () => {}), reset: vi.fn(async () => {}) }));
vi.mock("../conversation", async (original) => {
  const real = await original<typeof import("../conversation")>();
  return { ...real, useConversation: { ...real.useConversation, getState: () => conversation } };
});

const tool = (overrides: Partial<ToolItem> = {}): ToolItem => ({ id: "t1", name: "empty_bin", title: "Papierkorb leeren", risk: "confirm", state: "running", detail: null, summary: null, card: null, ...overrides });

const input = (overrides: Partial<LinkInput> = {}): LinkInput => ({
  items: [],
  state: "idle",
  detail: null,
  busy: false,
  voice: { mode: "idle", transcript: "", error: null, line: null },
  speech: null,
  open: false,
  ...overrides,
});

const exchange = (reply: Item): Item[] => [{ kind: "user", id: "u1", text: "Leer bitte den Papierkorb", attachments: [] }, reply];

describe("what the island is told", () => {
  it("is NOVA at rest when nothing happened", () => {
    expect(islandAssistantOf(input())).toMatchObject({ state: "idle", active: false, heard: "", reply: "", confirm: null, result: null });
  });

  it("shows what is being said while NOVA listens, and the old reply steps aside", () => {
    const items = exchange({ kind: "assistant", id: "a1", segments: [{ type: "text", text: "Erledigt." }], streaming: false, usage: [], error: null });
    const now = islandAssistantOf(input({ items, open: true, voice: { mode: "listening", transcript: "Wie wird das Wetter", error: null, line: "Ja?" } }));
    expect(now).toMatchObject({ state: "listening", active: true, heard: "Wie wird das Wetter", reply: "", line: "Ja?" });
  });

  it("shows the request and the reply as plain text while it streams", () => {
    const items = exchange({ kind: "assistant", id: "a1", segments: [{ type: "text", text: "Der **Papierkorb** ist [leer](https://x.de/a)." }], streaming: true, usage: [], error: null });
    const now = islandAssistantOf(input({ items, busy: true, state: "thinking" }));
    expect(now).toMatchObject({ heard: "Leer bitte den Papierkorb", reply: "Der Papierkorb ist leer.", streaming: true, active: true, source: null });
    // Where the address is in what is shown; what is copied is the reply as it was written.
    expect(now.links).toEqual([{ start: 19, end: 23, url: "https://x.de/a" }]);
    const whole = exchange({ ...(items[1] as Extract<Item, { kind: "assistant" }>), streaming: false });
    expect(islandAssistantOf(input({ items: whole })).source).toBe("Der **Papierkorb** ist [leer](https://x.de/a).");
    // Nothing is said twice.
    const plain = exchange({ kind: "assistant", id: "a1", segments: [{ type: "text", text: "Erledigt." }], streaming: false, usage: [], error: null });
    expect(islandAssistantOf(input({ items: plain })).source).toBeNull();
  });

  it("keeps what NOVA said before and after a step apart", () => {
    const items = exchange({ kind: "assistant", id: "a1", segments: [{ type: "text", text: "Ich schaue nach." }, { type: "tool", tool: tool({ state: "done" }) }, { type: "text", text: "Da ist sie." }], streaming: false, usage: [], error: null });
    expect(islandAssistantOf(input({ items })).reply).toBe("Ich schaue nach.\nDa ist sie.");
  });

  it("passes on a step that waits for a yes, and what is being worked on", () => {
    const items = exchange({ kind: "assistant", id: "a1", segments: [{ type: "tool", tool: tool({ state: "confirm", detail: "106 Elemente", risk: "high" }) }], streaming: true, usage: [], error: null });
    const now = islandAssistantOf(input({ items, busy: true, state: "executing" }));
    expect(now.confirm).toEqual({ id: "t1", title: "Papierkorb leeren", detail: "106 Elemente", risk: "high" });
    const shot = exchange({ kind: "assistant", id: "a1", segments: [{ type: "tool", tool: tool({ state: "confirm", picture: "data:image/jpeg;base64,AAAA" }) }], streaming: true, usage: [], error: null });
    expect(islandAssistantOf(input({ items: shot, busy: true })).confirm?.picture).toBe("data:image/jpeg;base64,AAAA");
    expect(now.task).toBe("Papierkorb leeren");
    expect(now.active).toBe(true);
  });

  it("shows nothing for talk in the room, also when the AI looked at the screen first", () => {
    const answer = (name: string) => exchange({ kind: "assistant", id: "a1", segments: [{ type: "tool", tool: tool({ name, state: "done", card: { kind: "screenshot", label: "Bildschirm 1", dataUrl: "data:image/png;base64,AAAA" } as never }) }, { type: "text", text: "…" }], streaming: false, usage: [], error: null });
    expect(islandAssistantOf(input({ items: answer("look_at_screen"), state: "completed" }))).toMatchObject({ state: "idle", reply: "", result: null });
    // Something was done: that is worth its tick.
    expect(islandAssistantOf(input({ items: answer("open_app"), state: "completed" })).state).toBe("completed");
  });

  it("doesn't call a step done that failed or was turned down, when the AI has no word about it", () => {
    const ended = (state: ToolItem["state"], text?: string) =>
      islandAssistantOf(input({ items: exchange({ kind: "assistant", id: "a1", segments: [{ type: "tool", tool: tool({ state }) }, ...(text ? [{ type: "text" as const, text }] : [])], streaming: false, usage: [], error: null }), state: "completed" }));
    expect(ended("done")).toMatchObject({ state: "completed", problem: null });
    expect(ended("failed")).toMatchObject({ state: "error", problem: "Das hat gerade nicht geklappt. Versuch es noch mal." });
    expect(ended("declined")).toMatchObject({ state: "idle", problem: null });
    // It said how it stands itself.
    expect(ended("failed", "Der Papierkorb ist schon leer.")).toMatchObject({ state: "completed", problem: null, reply: "Der Papierkorb ist schon leer." });
  });

  it("says why it takes longer while the AI is overloaded", () => {
    const items = exchange({ kind: "assistant", id: "a1", segments: [], streaming: true, usage: [], error: null });
    const detail = "Wartet kurz, die KI ist überlastet";
    expect(islandAssistantOf(input({ items, busy: true, state: "thinking", detail })).task).toBe(detail);
    expect(islandAssistantOf(input({ items, busy: true, state: "thinking" })).task).toBeNull();
  });

  it("passes on the latest result it can act on", () => {
    const items = exchange({
      kind: "assistant",
      id: "a1",
      segments: [
        { type: "tool", tool: tool({ state: "done", card: { kind: "timer", id: 7, label: "Pizza", endsAt: 99_000, seconds: 600 } }) },
        { type: "text", text: "Timer läuft." },
      ],
      streaming: false,
      usage: [],
      error: null,
    });
    expect(islandAssistantOf(input({ items })).result).toEqual({ kind: "timer", id: 7, label: "Pizza", endsAt: 99_000 });
  });

  it("says what went wrong", () => {
    // What the AI's side says never reaches the island as it is.
    const items = exchange({ kind: "assistant", id: "a1", segments: [], streaming: false, usage: [], error: "Gemini answered HTTP 503: overloaded" });
    expect(islandAssistantOf(input({ items, state: "error" })).problem).toBe("Die KI ist gerade überlastet. Versuch es in einer Minute noch mal.");
    const voice = { mode: "idle", transcript: "", error: "Ich finde kein Mikrofon.", errorSettings: "sound", line: null } as const;
    expect(islandAssistantOf(input({ voice }))).toMatchObject({ problem: "Ich finde kein Mikrofon.", fixes: [{ label: "Windows-Einstellung öffnen", command: { kind: "settings", page: "sound" } }] });
  });

  it("offers the offline hearing first, and shows only the download while it loads", () => {
    const voice = { mode: "idle", transcript: "", error: "Ein Schritt fehlt noch.", errorSettings: "privacy-speech", offlineBytes: 680 * 1024 ** 2, line: null } as const;
    const offered = islandAssistantOf(input({ voice }));
    expect(offered.fixes?.map((fix) => fix.label)).toEqual(["Offline-Gehör laden, 680 MB", "Windows-Einstellung öffnen"]);
    const loading = islandAssistantOf(input({ voice, hearing: { percent: 12, wanted: true, failed: null, bytes: 0 } }));
    expect(loading).toMatchObject({ active: true, loading: { percent: 12 }, problem: null, fixes: [] });
    // In the background it is nobody's business.
    expect(islandAssistantOf(input({ hearing: { percent: 12, wanted: false, failed: null, bytes: 0 } }))).toMatchObject({ active: false, loading: null });
  });

  it("keeps the reply while the microphone stays open after it, until somebody speaks", () => {
    const items = exchange({ kind: "assistant", id: "a1", segments: [{ type: "text", text: "Erledigt." }], streaming: false, usage: [], error: null });
    const voice = { mode: "listening", ready: true, followUp: true, spoke: false, transcript: "", error: null, line: null } as const;
    expect(islandAssistantOf(input({ items, voice }))).toMatchObject({ state: "listening", reply: "Erledigt." });
    expect(islandAssistantOf(input({ items, voice: { ...voice, mode: "processing" } }))).toMatchObject({ state: "listening", reply: "Erledigt." });
    expect(islandAssistantOf(input({ items, voice: { ...voice, spoke: true } }))).toMatchObject({ state: "listening", reply: "" });
  });

  it("doesn't claim to listen before the microphone is open", () => {
    const voice = { mode: "listening", ready: false, transcript: "", error: null, line: null } as const;
    expect(islandAssistantOf(input({ voice })).state).toBe("activating");
    expect(islandAssistantOf(input({ voice: { ...voice, mode: "idle", waking: true } }))).toMatchObject({ state: "activating", active: true });
  });

  it("ends a quiet talk sooner the less there is to do with it", () => {
    const idle = islandAssistantOf(input({ open: true }));
    const read = quietEndMs({ ...idle, reply: "Ja." });
    const press = quietEndMs({ ...idle, reply: "Ja.", result: { kind: "timer", id: 1, label: "", endsAt: 0 } });
    expect(quietEndMs(idle)).toBeLessThan(quietEndMs({ ...idle, reply: "Ja." }, true));
    expect(quietEndMs({ ...idle, reply: "Ja." }, true)).toBeLessThan(read);
    expect(read).toBeLessThan(press);
    // A long one takes longer to read, but nobody reads for minutes.
    expect(quietEndMs({ ...idle, reply: "Wort ".repeat(120) })).toBeGreaterThan(read);
    expect(quietEndMs({ ...idle, reply: "Wort ".repeat(2000) })).toBe(60_000);
  });

  it("counts as quiet only with nothing going on", () => {
    expect(isQuiet(islandAssistantOf(input({ state: "completed", open: true })))).toBe(true);
    expect(isQuiet(islandAssistantOf(input({ state: "completed", speech: { startedAt: 1, endsAt: 2 } })))).toBe(false);
    expect(isQuiet(islandAssistantOf(input({ state: "thinking" })))).toBe(false);
  });
});

describe("the island's buttons", () => {
  beforeEach(() => {
    vi.clearAllMocks();
    conversation.busy = false;
  });

  it("stop ends the speech, the listening and a running turn", async () => {
    conversation.busy = true;
    await runIslandCommand({ kind: "stop" });
    expect(voiceCalls.stopSpeaking).toHaveBeenCalled();
    expect(voiceCalls.stopListening).toHaveBeenCalledWith(true);
    expect(conversation.cancel).toHaveBeenCalled();
  });

  it("answers a question, cancels timers and shutdowns, opens files", async () => {
    await runIslandCommand({ kind: "confirm", id: "t1", approved: true });
    expect(conversation.confirm).toHaveBeenCalledWith("t1", true);
    await runIslandCommand({ kind: "cancelTimer", id: 7 });
    expect(api.cancelTimer).toHaveBeenCalledWith(7);
    await runIslandCommand({ kind: "cancelPower" });
    expect(api.cancelPower).toHaveBeenCalled();
    await runIslandCommand({ kind: "open", path: "C:/x.txt" });
    expect(api.openPath).toHaveBeenCalledWith("C:/x.txt");
    await runIslandCommand({ kind: "openNova", section: "finder" });
    expect(api.openNova).toHaveBeenCalledWith("finder");
  });

  it("opens web addresses in the browser, and nothing else", async () => {
    await runIslandCommand({ kind: "openLink", url: "https://de.wikipedia.org/wiki/Berlin" });
    expect(api.openWebPage).toHaveBeenCalledWith("https://de.wikipedia.org/wiki/Berlin");
    api.openWebPage.mockClear();
    for (const url of ["file:///C:/Windows/System32/calc.exe", "javascript:alert(1)", "ms-settings:about", "https://bank.de@boese.example/", "C:/x.exe", ""]) await runIslandCommand({ kind: "openLink", url });
    expect(api.openWebPage).not.toHaveBeenCalled();
  });

  it("takes the picture of a question to the Discord tab and answers with no, even if it is gone", async () => {
    await runIslandCommand({ kind: "editPicture", id: "t2" });
    expect(api.editAskedPicture).toHaveBeenCalledTimes(1);
    expect(conversation.confirm).toHaveBeenLastCalledWith("t2", false);
    api.editAskedPicture.mockRejectedValueOnce(new Error("gone"));
    await runIslandCommand({ kind: "editPicture", id: "t3" });
    expect(conversation.confirm).toHaveBeenLastCalledWith("t3", false);
  });

  it("dismiss leaves the island alone, new chat starts over", async () => {
    await runIslandCommand({ kind: "dismiss" });
    expect(api.collapseAssistant).toHaveBeenCalled();
    expect(conversation.cancel).not.toHaveBeenCalled();
    await runIslandCommand({ kind: "newChat" });
    expect(conversation.reset).toHaveBeenCalled();
  });
});
