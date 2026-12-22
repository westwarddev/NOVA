import { act, renderHook } from "@testing-library/react";
import { afterEach, describe, expect, it, vi } from "vitest";

const handlers = new Map<string, (event: unknown) => void>();
vi.mock("@tauri-apps/api/event", () => ({
  listen: vi.fn(async (name: string, handler: (event: unknown) => void) => {
    handlers.set(name, handler);
    return () => handlers.delete(name);
  }),
  emit: vi.fn(async () => {}),
  emitTo: vi.fn(async () => {}),
}));
vi.mock("./api", () => ({ prewarmAssistant: vi.fn(async () => {}) }));
vi.mock("./voice", async (importOriginal) => {
  const actual = await importOriginal<typeof import("./voice")>();
  return {
    ...actual,
    stopSpeaking: vi.fn(() => actual.useVoice.setState({ mode: "idle" })),
    listen: vi.fn(async () => null),
  };
});

const { useLive } = await import("@/features/nova-live/live");
const { bargeHint } = await import("./BargeInSetting");
const { useConversation } = await import("./conversation");
const { ASSISTANT_EVENTS } = await import("./types");
const { useVoiceTurns } = await import("./useVoiceTurns");
const voice = await import("./voice");

async function settle() {
  await act(async () => {
    for (let i = 0; i < 5; i++) await Promise.resolve();
  });
}

describe("talking over NOVA", () => {
  afterEach(() => {
    vi.clearAllMocks();
    voice.useVoice.setState({ mode: "idle" });
  });

  it("makes NOVA fall silent, stops the reply being written and listens", async () => {
    const cancel = vi.fn(async () => useConversation.setState({ busy: false }));
    useConversation.setState({ busy: true, cancel });
    renderHook(() => useVoiceTurns({ agent: null, wake: null }));
    await settle();
    voice.useVoice.setState({ mode: "speaking" });
    act(() => handlers.get(ASSISTANT_EVENTS.barge)?.({ payload: null }));
    await settle();
    expect(voice.stopSpeaking).toHaveBeenCalled();
    expect(cancel).toHaveBeenCalledOnce();
    expect(voice.listen).toHaveBeenCalledOnce();
  });

  it("only falls silent in NOVA Live, which has the microphone already", async () => {
    useLive.setState({ view: { ...useLive.getState().view, on: true } });
    renderHook(() => useVoiceTurns({ agent: null, wake: null }));
    await settle();
    voice.useVoice.setState({ mode: "speaking" });
    act(() => handlers.get(ASSISTANT_EVENTS.barge)?.({ payload: null }));
    await settle();
    expect(voice.stopSpeaking).toHaveBeenCalled();
    expect(voice.listen).not.toHaveBeenCalled();
    useLive.setState({ view: { ...useLive.getState().view, on: false } });
  });

  it("does nothing when NOVA isn't speaking (it may already be listening)", async () => {
    renderHook(() => useVoiceTurns({ agent: null, wake: null }));
    await settle();
    voice.useVoice.setState({ mode: "listening" });
    act(() => handlers.get(ASSISTANT_EVENTS.barge)?.({ payload: null }));
    await settle();
    expect(voice.stopSpeaking).not.toHaveBeenCalled();
    expect(voice.listen).not.toHaveBeenCalled();
  });

  it("says in Settings whether NOVA can hear the user over itself here", () => {
    const speakers = { name: "Lautsprecher (fifine Microphone)", headphones: false };
    expect(bargeHint("headphones", speakers, [])).toContain("hört es beim Sprechen nicht zu");
    expect(bargeHint("headphones", speakers, [speakers.name])).toContain("Kopfhörer");
    expect(bargeHint("headphones", { name: "Kopfhörer (WH-1000XM5)", headphones: true }, [])).toContain("einfach ins Wort fallen");
    expect(bargeHint("always", speakers, [])).toContain("deutlich lauter");
    expect(bargeHint("off", speakers, [])).toContain("redet aus");
  });
});
