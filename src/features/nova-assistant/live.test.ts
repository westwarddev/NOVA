// "Hey NOVA, live": which words start NOVA Live, and that the talk then ends without a word,
// unless Live can't start.

import { act } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import phrases from "./live-phrases.json";

vi.mock("@tauri-apps/api/event", () => ({ listen: vi.fn(async () => () => {}), emit: vi.fn(async () => {}), emitTo: vi.fn(async () => {}) }));
vi.mock("@/features/nova-live/live", () => ({ startLive: vi.fn(async () => ({ on: true })) }));
vi.mock("./speech/api", async (original) => ({ ...(await original<typeof import("./speech/api")>()), speechSetup: vi.fn(async () => ({ hearingBytes: 680 * 1024 ** 2 })) }));
vi.mock("./api", () => ({ prewarmAssistant: vi.fn(async () => {}) }));
vi.mock("./voice", async (importOriginal) => {
  const actual = await importOriginal<typeof import("./voice")>();
  return {
    ...actual,
    speak: vi.fn(async () => {}),
    stopSpeaking: vi.fn(),
    stopListening: vi.fn(),
    listen: vi.fn(async () => null),
  };
});

const { startLive } = await import("@/features/nova-live/live");
const { useConversation } = await import("./conversation");
const { wakeUp } = await import("./talk");
const voice = await import("./voice");

describe("the words that start NOVA Live", () => {
  it("are the whole utterance: live, its mode, or starting it", () => {
    for (const said of phrases.starts) {
      expect(voice.isLiveCommand(said), said).toBe(true);
    }
  });

  it("are nothing else, however close", () => {
    for (const said of phrases.others) {
      expect(voice.isLiveCommand(said), said).toBe(false);
    }
    // And "Stopp" stays the way out of a conversation.
    expect(voice.isStopCommand("live")).toBe(false);
  });
});

describe("starting NOVA Live by voice", () => {
  const send = vi.fn(async () => {});
  const settle = () =>
    act(async () => {
      for (let i = 0; i < 20; i++) await Promise.resolve();
    });

  beforeEach(() => {
    useConversation.setState({ send, busy: false });
    voice.useVoice.setState({ mode: "idle", error: null, line: null, waking: false });
  });
  afterEach(() => vi.clearAllMocks());

  it("goes live without a greeting, a reply or a word to the AI", async () => {
    await wakeUp({ source: "phrase", listen: true, hears: true, chime: false, request: "live" }, { agent: null });
    await settle();
    expect(startLive).toHaveBeenCalledOnce();
    expect(send).not.toHaveBeenCalled();
    expect(voice.speak).not.toHaveBeenCalled();
    expect(voice.useVoice.getState()).toMatchObject({ error: null, line: null, waking: false });
  });

  it("goes live from what was said after the call, too", async () => {
    vi.mocked(voice.listen).mockResolvedValueOnce("Nova, geh live.");
    await wakeUp({ source: "click", listen: true, hears: true, chime: false }, { agent: null, greeted: true });
    await settle();
    expect(startLive).toHaveBeenCalledOnce();
    expect(send).not.toHaveBeenCalled();
    expect(voice.speak).not.toHaveBeenCalled();
  });

  it("says briefly why Live can't start", async () => {
    vi.mocked(startLive).mockRejectedValueOnce(new Error("Für NOVA Live fehlt das Offline-Gehör."));
    await wakeUp({ source: "phrase", listen: true, hears: true, chime: false, request: "Hey Nova, live" }, { agent: null });
    await settle();
    // With the button that loads it.
    expect(voice.useVoice.getState().offlineBytes).toBe(680 * 1024 ** 2);
    expect(voice.useVoice.getState().error).toBe("Für NOVA Live fehlt das Offline-Gehör.");
    expect(voice.speak).toHaveBeenCalledWith("Für NOVA Live fehlt das Offline-Gehör.", expect.anything(), "problem", true);
    expect(send).not.toHaveBeenCalled();
  });

  it("leaves a typed “live” to NOVA AI", async () => {
    await wakeUp({ source: "typed", listen: false, chime: false, request: "live" }, { agent: null });
    await settle();
    expect(startLive).not.toHaveBeenCalled();
    expect(send).toHaveBeenCalledWith("live", {});
  });
});
