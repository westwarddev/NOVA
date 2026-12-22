// The engine page alone, as in the app (the island is another window): it has to know by itself
// whether NOVA Live is on, or it takes the microphone away from it.

import { act, render } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { FakeUtterance, pc, speech } from "./flow.harness";

vi.mock("@tauri-apps/api/event", async () => {
  const { pc } = await import("./flow.harness");
  return { listen: pc.listen, emit: pc.emit, emitTo: (_: string, name: string, payload: unknown) => pc.emit(name, payload) };
});
vi.mock("@tauri-apps/api/core", async (original) => {
  const { pc, FakeChannel } = await import("./flow.harness");
  return { ...(await original<typeof import("@tauri-apps/api/core")>()), isTauri: () => true, invoke: pc.invoke, Channel: FakeChannel };
});

Object.assign(globalThis, { speechSynthesis: speech, SpeechSynthesisUtterance: FakeUtterance });

const { endTalk } = await import("../talk");
const { PanelApp } = await import("./PanelApp");

const pass = async (ms: number) => {
  for (let left = ms; left > 0; left -= 50) await act(async () => void (await vi.advanceTimersByTimeAsync(50)));
};
/** What Rust sends to every window when Live starts or ends. */
const live = async (on: boolean) => {
  await act(async () => void (await pc.emit("nova-live://state", { on, phase: on ? "listening" : "off" })));
  await pass(50);
};
/** Something Live hands to NOVA AI. */
const asked = async () => {
  await act(async () => void (await pc.wake({ source: "phrase", listen: true, chime: false, request: "Wie wird das Wetter?" }, true)));
  await pass(200);
  expect(pc.run).toMatchObject({ voice: true });
};
const speaking = () => pc.called("wake_set_speaking").map((call) => call.args.speaking);

beforeEach(async () => {
  vi.useFakeTimers();
  vi.spyOn(console, "warn").mockImplementation(() => {});
  pc.reset();
  speech.queue = [];
  speech.said = [];
  render(<PanelApp />);
  await pass(100);
});

afterEach(async () => {
  await act(async () => void (await endTalk()));
  speech.cancel();
  vi.useRealTimers();
});

describe("while NOVA Live is on", () => {
  it("leaves the microphone to it after a spoken reply, and listens again by itself once Live is over", async () => {
    await live(true);
    await asked();
    await act(async () => pc.reply("Sonnig."));
    await pass(3_000);
    expect(speech.said).toEqual(["Sonnig."]);
    expect(pc.called("voice_listen")).toEqual([]);

    await live(false);
    await asked();
    await act(async () => pc.reply("Regen."));
    await pass(3_000);
    expect(pc.called("voice_listen")).toHaveLength(1);
  });

  it("counts as speaking only while it speaks, not while it works on after a first word", async () => {
    await live(true);
    await asked();
    // "Mach ich." – and then the reply takes its time.
    await pass(4_000);
    expect(speech.said).toHaveLength(1);
    expect(speaking()).toEqual([true, false]);
  });
});
