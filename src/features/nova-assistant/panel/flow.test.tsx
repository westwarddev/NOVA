// Talking to NOVA from end to end: the real island and the real engine page on one event bus,
// with a fake PC behind them (flow.harness.ts). Each test walks the line
// idle → called → listening → thinking → speaking → listening again → idle,
// or breaks it somewhere; afterwards the island has to be at rest again.

import { act, cleanup, fireEvent, render, screen } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { DEFAULT_ISLAND_PREFS } from "@/features/island/types";
import { FakeAudio, FakeUtterance, pc, speech } from "./flow.harness";

vi.mock("@tauri-apps/api/event", async () => {
  const { pc } = await import("./flow.harness");
  return { listen: pc.listen, emit: pc.emit, emitTo: (_: string, name: string, payload: unknown) => pc.emit(name, payload) };
});
vi.mock("@tauri-apps/api/core", async (original) => {
  const { pc, FakeChannel } = await import("./flow.harness");
  return { ...(await original<typeof import("@tauri-apps/api/core")>()), isTauri: () => true, invoke: pc.invoke, Channel: FakeChannel };
});

Object.assign(globalThis, { speechSynthesis: speech, SpeechSynthesisUtterance: FakeUtterance });

const { IslandApp } = await import("@/features/island/IslandApp");
const { useConversation } = await import("../conversation");
const { useHearing } = await import("../hearing");
const { endTalk, isTalking } = await import("../talk");
const { useVoice, voiceLine } = await import("../voice");
const { PanelApp } = await import("./PanelApp");

const MB = 1024 ** 2;
const GREETINGS = [0, 1, 2, 3, 4].map((n) => voiceLine("greet", "de", () => n / 5));

/** Time goes by. In small steps: within one `act` React renders nothing, and one thing here leads to the next. */
const pass = async (ms: number) => {
  for (let left = ms; left > 0; ) {
    const step = Math.min(left, left > 4_000 ? 250 : 50);
    left -= step;
    await act(async () => void (await vi.advanceTimersByTimeAsync(step)));
  }
};
/** A step of the test, and the moment it takes to arrive everywhere. */
const now = (step: () => void) =>
  act(async () => {
    step();
    await vi.advanceTimersByTimeAsync(10);
  });
const voice = () => useVoice.getState();

/** The island's own view that is on screen (not the one fading out). */
const layer = () => document.querySelector<HTMLElement>(".island .island-layer:not([data-leaving])");
/** What it shows of NOVA, or null while it is closed or has its own things to show. */
const view = () => layer()?.querySelector<HTMLElement>("[data-view]")?.dataset.view ?? null;
const text = () => layer()?.textContent ?? "";
const press = async (name: string | string[]) => {
  const names = [name].flat();
  const button = [...document.querySelectorAll<HTMLElement>(".island .island-layer:not([data-leaving]) button")].find((b) => names.includes(b.getAttribute("aria-label") ?? b.textContent ?? ""));
  if (!button) throw new Error(`no button "${name}" in "${text()}"`);
  await now(() => void fireEvent.click(button));
  await pass(50);
};

/** A click on the island at rest. */
const clickIsland = () => act(async () => void (await pc.invoke("island_listen")));
/** Called by a click, and listening. */
const listening = async () => {
  await clickIsland();
  await pass(900);
  expect(view()).toBe("listening");
  expect(voice().ready).toBe(true);
};
/** The microphone that stayed open after a reply hears nothing more. */
const nothingMore = async () => {
  expect(pc.mic).toMatchObject({ quiet: true });
  await now(() => pc.hearNothing());
};
/** Everything is over: nothing runs, nothing is on screen, nothing listens. */
const atRest = async (within = 45_000) => {
  await pass(within);
  expect(view()).toBeNull();
  expect(pc.mic).toBeNull();
  expect(pc.run).toBeNull();
  expect(isTalking()).toBe(false);
  expect(voice()).toMatchObject({ mode: "idle", waking: false, line: null, error: null });
  expect(pc.shown).toMatchObject({ active: false, state: "idle", speech: null, confirm: null, loading: null });
  expect(pc.open).toBe(false);
};

beforeEach(async () => {
  vi.useFakeTimers();
  vi.spyOn(console, "warn").mockImplementation(() => {});
  pc.reset();
  speech.queue = [];
  speech.said = [];
  speech.stuck = false;
  useConversation.setState({ items: [], state: "idle", detail: null, busy: false, aside: null });
  useHearing.setState({ percent: null, wanted: false, failed: null, bytes: 0 });
  render(
    <>
      <PanelApp />
      <IslandApp />
    </>,
  );
  await pass(100);
  expect(view()).toBeNull();
});

afterEach(async () => {
  const { faults } = pc;
  await act(async () => void (await endTalk()));
  speech.cancel();
  vi.useRealTimers();
  expect(faults).toEqual([]);
});

describe("a whole talk", () => {
  it("goes from the click to the reply, listens once more and lets the island go", async () => {
    await clickIsland();
    await pass(50);
    // On screen at once, and honest: nothing listens yet.
    expect(view()).toBe("listening");
    expect(text()).not.toContain("Ich höre zu");
    await pass(900);
    expect(text()).toContain("Ich höre zu");
    await now(() => pc.mic!.send({ type: "hypothesis", text: "Wie wird das" }));
    await pass(100);
    expect(text()).toContain("Wie wird das");
    await now(() => pc.say("Wie wird das Wetter?"));
    await pass(100);
    expect(view()).toBe("thinking");
    expect(text()).toContain("Wie wird das Wetter?");
    expect(pc.run).toMatchObject({ text: "Wie wird das Wetter?", voice: true });
    await now(() => pc.reply("Morgen scheint die Sonne."));
    await pass(200);
    expect(view()).toBe("reply");
    expect(voice().mode).toBe("speaking");
    // Said: the microphone opens once more, and the reply stays to be read.
    await pass(2_500);
    expect(view()).toBe("reply");
    expect(text()).toContain("Morgen scheint die Sonne.");
    expect(text()).toContain("Ich höre noch zu");
    await nothingMore();
    expect(view()).toBe("reply");
    expect(speech.said).toEqual(["Morgen scheint die Sonne."]);
    await atRest(6_000);
  });

  it("takes what is said after a reply as the next request", async () => {
    await listening();
    await now(() => pc.say("Wie wird das Wetter?"));
    await now(() => pc.reply("Sonnig."));
    await pass(1_500);
    expect(view()).toBe("reply");
    // As soon as the user speaks the reply makes room.
    await now(() => pc.mic!.send({ type: "speech" }));
    await pass(100);
    expect(view()).toBe("listening");
    await now(() => pc.say("Und übermorgen?"));
    await pass(100);
    expect(view()).toBe("thinking");
    expect(text()).not.toContain("Sonnig");
    await now(() => pc.reply("Regen."));
    await pass(200);
    expect(text()).toContain("Regen.");
    await pass(1_500);
    await nothingMore();
    await atRest(6_000);
  });

  it("a cough after a reply doesn't bring the old reply back", async () => {
    await listening();
    await now(() => pc.say("Wie wird das Wetter?"));
    await now(() => pc.reply("Sonnig."));
    await pass(1_500);
    await now(() => pc.hearNothing({ heard: true }));
    await pass(100);
    expect(view()).not.toBe("reply");
    await atRest(5_000);
  });

  it("greets whoever calls it from across the room, and listens only then", async () => {
    await now(() => pc.wake({ source: "phrase" }));
    await pass(700);
    expect(text()).toContain(speech.said[0]!);
    expect(pc.mic).toBeNull();
    await pass(4_500);
    expect(GREETINGS).toContain(speech.said.join(" "));
    expect(pc.mic).not.toBeNull();
    expect(view()).toBe("listening");
    await now(() => pc.say("Stopp"));
    expect(pc.called("assistant_send")).toHaveLength(0);
    await atRest();
  });

  it("answers a request said right after its name without greeting", async () => {
    await now(() => pc.wake({ source: "phrase", request: "Wie spät ist es?" }));
    await pass(700);
    expect(pc.run?.text).toBe("Wie spät ist es?");
    expect(view()).toBe("thinking");
    await now(() => pc.reply("Neun Uhr."));
    await pass(1_500);
    await nothingMore();
    await atRest();
  });

  it("takes what is typed into the island and stays quiet about it", async () => {
    await act(async () => void (await pc.invoke("island_send", { text: "Wie spät ist es?" })));
    await pass(100);
    expect(view()).toBe("thinking");
    await now(() => pc.reply("Neun Uhr."));
    await pass(200);
    expect(view()).toBe("reply");
    expect(speech.said).toEqual([]);
    expect(pc.mic).toBeNull();
    await atRest();
  });

  it("says “one moment” when the answer takes long, and shows the work meanwhile", async () => {
    await listening();
    await now(() => pc.say("Such meine Rechnung"));
    await pass(1_300);
    expect(speech.said).toHaveLength(1);
    expect(view()).toBe("thinking");
    await now(() => pc.reply("Hier ist sie."));
    await pass(4_000);
    expect(speech.said.at(-1)).toBe("Hier ist sie.");
    await nothingMore();
    await atRest();
  });
});

describe("cutting in and stopping", () => {
  const speaking = async () => {
    await listening();
    await now(() => pc.say("Erzähl mir was"));
    await now(() => pc.reply("Es war einmal ein sehr langer Satz, der gar nicht mehr aufhören wollte und immer weiter ging."));
    await pass(400);
    expect(voice().mode).toBe("speaking");
  };

  it("falls silent and listens when the user talks over it", async () => {
    await speaking();
    await now(() => void pc.emit("assistant://barge", null));
    await pass(300);
    expect(speech.speaking).toBe(false);
    expect(pc.mic).toMatchObject({ quiet: false });
    expect(view()).toBe("listening");
    expect(text()).not.toContain("Es war einmal");
    await now(() => pc.say("Kürzer bitte"));
    await pass(50);
    expect(pc.run?.text).toBe("Kürzer bitte");
    await now(() => pc.reply("Gern."));
    await pass(1_000);
    await nothingMore();
    await atRest();
  });

  it("falls silent and stays so when NOVA Live hears “Stopp”", async () => {
    await speaking();
    await now(() => void pc.emit("assistant://quiet"));
    await pass(300);
    expect(speech.speaking).toBe(false);
    expect(pc.mic).toBeNull();
    await atRest();
  });

  it("called while it speaks, it stops and listens, without greeting again", async () => {
    await speaking();
    await now(() => pc.wake({ source: "phrase" }));
    await pass(900);
    expect(speech.speaking).toBe(false);
    expect(pc.mic).not.toBeNull();
    expect(speech.said).toHaveLength(1);
    await now(() => pc.hearNothing());
    await atRest();
  });

  it("called while it works, it drops that and waits for the AI to let go", async () => {
    pc.letsGoAfter = 1_500;
    await listening();
    await now(() => pc.say("Räum meine Downloads auf"));
    await pass(100);
    await clickIsland();
    await pass(700);
    expect(view()).toBe("listening");
    await now(() => pc.say("Doch nicht, wie spät ist es?"));
    await pass(1_500);
    expect(pc.run?.text).toBe("Doch nicht, wie spät ist es?");
    expect(view()).toBe("thinking");
    await now(() => pc.reply("Neun."));
    await pass(1_500);
    await nothingMore();
    await atRest();
  });

  it("stopped while it speaks or thinks, nothing is said or listened to afterwards", async () => {
    await speaking();
    await now(() => void pc.emit("island://command", { kind: "stop" }));
    await pass(50);
    expect(speech.speaking).toBe(false);
    await pass(2_000);
    expect(pc.mic).toBeNull();
    await atRest();
    await listening();
    await now(() => pc.say("Such meine Rechnung"));
    await pass(100);
    await now(() => void pc.emit("island://command", { kind: "stop" }));
    await pass(1_500);
    expect(view()).toBeNull();
    expect(speech.said).toHaveLength(1);
    await atRest();
  });

  it("the shortcut calls NOVA, and ends whatever it is doing", async () => {
    await now(() => pc.shortcut());
    await pass(900);
    expect(pc.mic).not.toBeNull();
    await now(() => pc.shortcut());
    await pass(100);
    expect(pc.mic).toBeNull();
    await atRest(5_000);
    // Twice in a row, before the microphone was even open.
    await now(() => pc.shortcut());
    await pass(100);
    await now(() => pc.shortcut());
    await pass(3_000);
    expect(pc.mic).toBeNull();
    await atRest(5_000);
  });

  const stages: [string, () => Promise<void>][] = [
    ["opens", async () => pass(50)],
    ["listens", async () => pass(900)],
    [
      "thinks",
      async () => {
        await pass(900);
        await now(() => pc.say("Hallo"));
        await pass(100);
      },
    ],
    [
      "speaks",
      async () => {
        await pass(900);
        await now(() => pc.say("Hallo"));
        await now(() => pc.reply("Hallo, schön dass du da bist, was machen wir heute?"));
        await pass(300);
      },
    ],
    [
      "listens for more",
      async () => {
        await pass(900);
        await now(() => pc.say("Hallo"));
        await now(() => pc.reply("Hallo."));
        await pass(1_500);
      },
    ],
  ];
  it.each(stages)("closed while it %s, it lets go at once", async (_, go) => {
    await clickIsland();
    await go();
    expect(view()).not.toBeNull();
    await press(["Schließen", "Abbrechen", "Stopp"]);
    await pass(200);
    // A reply that was only hushed stays to be read; then it can be closed too.
    if (view() === "reply") await press("Schließen");
    await pass(300);
    expect(view()).toBeNull();
    expect(pc.mic).toBeNull();
    expect(speech.speaking).toBe(false);
    await atRest(3_000);
    // And it can be called again right away.
    await listening();
  });
});

describe("two at once", () => {
  it("a click answers at once, and a second one right after it starts nothing", async () => {
    // The engine was put to rest: its page takes a moment to come up.
    pc.answers.set("island_listen", () => void setTimeout(() => pc.wake({ source: "click" }, true), 2_000));
    const island = document.querySelector<HTMLElement>(".island")!;
    await now(() => void fireEvent.click(island));
    expect(view()).toBe("listening");
    expect(text()).not.toContain("Ich höre zu");
    await now(() => void fireEvent.click(island));
    expect(view()).toBe("listening");
    await pass(3_500);
    expect(pc.called("island_listen")).toHaveLength(1);
    expect(pc.called("voice_listen")).toHaveLength(1);
    await now(() => pc.hearNothing());
    await atRest();
  });

  it("an engine that doesn't answer a click isn't waited for forever", async () => {
    pc.answers.set("island_listen", () => null);
    await now(() => void fireEvent.click(document.querySelector(".island")!));
    expect(view()).toBe("listening");
    await pass(10_500);
    expect(view()).toBe("problem");
    expect(text()).toContain("Versuch es noch mal");
    await pass(20_000);
    expect(view()).toBeNull();
  });

  it("two wakes open one microphone", async () => {
    await now(() => {
      pc.wake({ source: "phrase" });
      pc.wake({ source: "clap" });
    });
    await clickIsland();
    await pass(6_000);
    expect(pc.called("voice_listen")).toHaveLength(1);
    await clickIsland();
    await now(() => pc.wake({ source: "clap" }));
    await pass(1_000);
    expect(pc.called("voice_listen")).toHaveLength(1);
    expect(GREETINGS).toContain(speech.said.join(" "));
    await now(() => pc.hearNothing());
    await atRest();
  });

  it("a clap doesn't stop what NOVA is working on", async () => {
    await listening();
    await now(() => pc.say("Such meine Rechnung"));
    await pass(100);
    await now(() => pc.wake({ source: "clap" }));
    await pass(300);
    expect(pc.run).not.toBeNull();
    await now(() => pc.reply("Da."));
    await pass(1_000);
    await nothingMore();
    await atRest();
  });

  it("a timer that runs out doesn't talk into a talk; otherwise NOVA speaks up by itself", async () => {
    await listening();
    await now(() => void pc.emit("assistant://timer", { label: "Pizza" }));
    await pass(800);
    expect(speech.said).toEqual([]);
    expect(view()).toBe("listening");
    await now(() => pc.hearNothing());
    await atRest();
    await now(() => void pc.emit("assistant://timer", { label: "Pizza" }));
    await pass(700);
    expect(view()).toBe("reply");
    expect(text()).toContain("Dein Timer ist um: Pizza");
    await atRest();
    expect(speech.said.join(" ")).toBe("Dein Timer ist um: Pizza");
  });

  it("a question waiting for an OK isn't talked away", async () => {
    await listening();
    await now(() => pc.say("Leer den Papierkorb"));
    await now(() => {
      pc.run!.send({ type: "toolStarted", id: "t1", name: "empty_bin", title: "Papierkorb leeren", risk: "confirm" });
      pc.run!.send({ type: "confirmRequired", id: "t1", title: "Papierkorb leeren", detail: "106 Elemente", risk: "confirm" });
    });
    await pass(3_000);
    expect(view()).toBe("confirm");
    expect(speech.said).toEqual(["Dafür brauche ich kurz dein OK."]);
    await now(() => pc.wake({ source: "phrase" }));
    await pass(1_000);
    expect(view()).toBe("confirm");
    expect(pc.mic).toBeNull();
    await now(() => {
      pc.run!.send({ type: "toolFinished", id: "t1", ok: true, summary: "Geleert", card: null });
      pc.reply("Erledigt.");
    });
    await pass(1_500);
    await nothingMore();
    await atRest();
  });
});

describe("what can go wrong", () => {
  const OFF = { type: "error", kind: "recognitionOff", message: "Damit ich dich verstehe, fehlt noch ein kleiner Schritt.", settings: "privacy-speech", offlineBytes: 680 * MB } as const;
  const NO_MICROPHONE = { type: "error", kind: "microphoneMissing", message: "Ich finde kein Mikrofon. Steck eins an, dann höre ich dich.", settings: "sound" } as const;

  /** It is shown, in German and without a code, and NOVA doesn't try again by itself. */
  const problem = async (message: RegExp) => {
    expect(view()).toBe("problem");
    expect(text()).toMatch(message);
    expect(text()).not.toMatch(/0x|HTTP|error|recognition/i);
    const tries = pc.called("voice_listen").length;
    await pass(5_000);
    expect(view()).toBe("problem");
    expect(pc.called("voice_listen")).toHaveLength(tries);
  };

  it("no recognizer: no chime, no greeting, one sentence; after the download NOVA listens by itself", async () => {
    pc.hears = false;
    pc.micFails = OFF;
    await now(() => pc.wake({ source: "phrase" }));
    await pass(200);
    expect(speech.said).toEqual([]);
    await problem(/fehlt noch ein kleiner Schritt/);
    expect(text()).toContain("Windows-Einstellung öffnen");
    await press("Offline-Gehör laden, 680 MB");
    expect(pc.called("speech_prepare")).toEqual([{ command: "speech_prepare", args: { what: "hearing" } }]);
    expect(view()).toBe("loading");
    await now(() => pc.loading({ state: "loading", percent: 34 }, { hearingBytes: 680 * MB }));
    await pass(100);
    expect(screen.getByRole("progressbar")).toHaveAttribute("aria-valuenow", "34");
    // After a look at it the closed island counts on, for as long as it takes.
    await pass(60_000);
    expect(view()).toBeNull();
    expect(text()).toContain("34 %");
    pc.micFails = null;
    pc.hears = true;
    await now(() => pc.loading({ state: "done" }, { hearingBytes: 0 }));
    await pass(1_000);
    expect(view()).toBe("listening");
    expect(text()).toContain("Geschafft, jetzt höre ich dich.");
    await now(() => pc.say("Wie spät ist es?"));
    expect(pc.run?.text).toBe("Wie spät ist es?");
    await now(() => pc.reply("Neun."));
    await pass(1_500);
    await nothingMore();
    await atRest();
  });

  it("a download that is sent away goes on, and NOVA doesn't listen out of the blue later", async () => {
    pc.hears = false;
    pc.micFails = OFF;
    await clickIsland();
    await pass(1_000);
    await press("Offline-Gehör laden, 680 MB");
    await now(() => pc.loading({ state: "loading", percent: 10 }));
    await pass(100);
    await press("Im Hintergrund weiterladen");
    await atRest(3_000);
    // Asked to listen meanwhile: the download is shown, not offered a second time.
    await clickIsland();
    await pass(1_000);
    expect(view()).toBe("loading");
    expect(text()).toContain("10 %");
    await press("Im Hintergrund weiterladen");
    await now(() => pc.loading({ state: "done" }, { hearingBytes: 0 }));
    await pass(2_000);
    expect(pc.mic).toBeNull();
    await atRest(3_000);
  });

  it("a download that fails says so and can be tried again or cancelled", async () => {
    pc.hears = false;
    pc.micFails = OFF;
    await clickIsland();
    await pass(1_000);
    await press("Offline-Gehör laden, 680 MB");
    await now(() => pc.loading({ state: "failed", message: "Der Download ist abgebrochen. Bist du online?" }, { hearingBytes: 680 * MB }));
    await pass(100);
    await problem(/Bist du online/);
    await press("Offline-Gehör laden, 680 MB");
    expect(pc.called("speech_prepare")).toHaveLength(2);
    expect(view()).toBe("loading");
    await press("Download abbrechen");
    expect(pc.called("speech_prepare_cancel")).toHaveLength(1);
    await atRest(5_000);
  });

  it("no microphone, one taken away in the middle, and one that hears nothing", async () => {
    pc.micFails = NO_MICROPHONE;
    await clickIsland();
    await pass(1_000);
    await problem(/Ich finde kein Mikrofon/);
    await press("Schließen");
    await atRest(3_000);
    pc.micFails = null;
    await listening();
    await now(() => pc.failMic({ type: "error", kind: "microphoneLost", message: "Dein Mikrofon ist weg. Steck es wieder an und versuch es noch mal.", settings: "sound" }));
    await pass(100);
    await problem(/Dein Mikrofon ist weg/);
    await press("Noch mal sprechen");
    await pass(900);
    expect(view()).toBe("listening");
    await now(() => pc.hearNothing());
    await pass(100);
    await problem(/Ich habe nichts gehört\. Ist „fifine Microphone“ das richtige Mikrofon/);
    await atRest();
  });

  it("a microphone that never opens isn't waited for forever", async () => {
    pc.micOpensAfter = null;
    await clickIsland();
    await pass(20_000);
    expect(view()).toBe("listening");
    expect(text()).not.toContain("Ich höre zu");
    await pass(6_000);
    expect(pc.mic).toBeNull();
    await problem(/Mein Gehör kommt gerade nicht in Gang/);
    await atRest();
  });

  it("nothing understood: the other recognizer gets one more try, not more", async () => {
    await listening();
    await now(() => pc.hearNothing({ heard: true, switching: true }));
    await pass(300);
    expect(view()).toBe("listening");
    expect(pc.called("voice_listen")).toHaveLength(2);
    await now(() => pc.hearNothing({ heard: true, switching: true }));
    await pass(300);
    await problem(/nicht verstanden/);
    expect(pc.called("voice_listen")).toHaveLength(2);
    await atRest();
  });

  it.each([
    ["no AI", "Dafür brauche ich ein KI-Modell. Verbinde eins in den Einstellungen.", /Verbinde sie einmal/],
    ["no net", "Couldn't connect to Google: error sending request for url", /Bist du online/],
    ["a limit", "You've reached your monthly NOVA AI limit of $5.", /Monatslimit/],
    ["an overloaded AI", "HTTP 503: the model is overloaded", /überlastet/],
    ["anything else", "invalid type: map, expected a string at line 1", /nicht geklappt/],
  ])("%s: one German sentence, shown and said, then the island rests", async (_, error, says) => {
    await listening();
    await now(() => pc.say("Wie wird das Wetter?"));
    await pass(50);
    await now(() => pc.fail(error));
    await pass(300);
    expect(view()).toBe("problem");
    expect(text()).toMatch(says);
    expect(text()).not.toMatch(/HTTP|invalid|\$/);
    expect(speech.said.length).toBeGreaterThan(0);
    await pass(9_000);
    // Said; the microphone stays closed after a failure.
    expect(pc.mic).toBeNull();
    expect(view()).toBe("problem");
    await atRest();
  });

  it("an error after half a reply ends the talk too", async () => {
    await listening();
    await now(() => pc.say("Erzähl mir was"));
    await now(() => pc.run!.send({ type: "text", text: "Es war einmal ein König. Der" }));
    await pass(500);
    expect(view()).toBe("reply");
    await now(() => pc.fail("The AI ended the reply early"));
    await pass(200);
    expect(view()).toBe("problem");
    expect(text()).toContain("mittendrin aufgehört");
    await atRest(60_000);
  });

  it("ElevenLabs refuses: another voice says it, and it isn't asked again for every sentence", async () => {
    vi.stubGlobal("AudioContext", FakeAudio);
    const refuse = () => Promise.reject("ElevenLabs: quota_exceeded");
    pc.answers.set("tts_stream", refuse).set("tts_speak", refuse);
    await now(() => pc.change({ voice: "online:elevenlabs:abc" }));
    await listening();
    await now(() => pc.say("Wie wird das Wetter?"));
    await now(() => pc.reply("Morgen scheint die Sonne. Übermorgen regnet es."));
    await pass(800);
    expect(speech.said[0]).toContain("Morgen scheint die Sonne.");
    expect(view()).toBe("reply");
    expect(text()).not.toMatch(/quota|ElevenLabs/);
    await pass(5_000);
    const asked = pc.called("tts_stream").length;
    await now(() => pc.say("Und dann?"));
    await now(() => pc.reply("Dann wird es wieder schön."));
    await pass(500);
    expect(pc.called("tts_stream")).toHaveLength(asked);
    expect(speech.said.at(-1)).toBe("Dann wird es wieder schön.");
    await pass(3_000);
    await nothingMore();
    await atRest();
    vi.unstubAllGlobals();
  });

  it("a voice that never reports its end doesn't keep the microphone closed", async () => {
    speech.stuck = true;
    await now(() => pc.wake({ source: "phrase" }));
    await pass(500);
    if (speech.said.length === 0) await pass(500);
    await pass(9_500);
    expect(pc.mic).not.toBeNull();
    speech.stuck = false;
    await now(() => pc.hearNothing());
    await atRest();
  });

  it("a reply whose end is never reported counts as said after a while", async () => {
    await listening();
    speech.stuck = true;
    await now(() => pc.say("Wie wird das Wetter?"));
    await now(() => pc.reply("Sonnig."));
    await pass(8_000);
    // The headphones went away in the middle; NOVA listens again instead of "speaking" forever.
    expect(voice().mode).toBe("listening");
    speech.queue = [];
    speech.stuck = false;
    await nothingMore();
    pc.faults = [];
    await atRest();
  });
});

describe("in other situations", () => {
  it("in a game NOVA listens and answers without opening, and says what is wrong", async () => {
    pc.inGame = true;
    await now(() => pc.wake({ source: "phrase" }));
    await pass(5_500);
    expect(pc.open).toBe(false);
    expect(pc.mic).not.toBeNull();
    await now(() => pc.say("Mach leiser"));
    await now(() => pc.reply("Mach ich."));
    await pass(1_500);
    await nothingMore();
    await pass(8_000);
    expect(pc.called("assistant_headless_done").length).toBeGreaterThan(0);
    speech.said = [];
    pc.micFails = { type: "error", kind: "microphoneMissing", message: "Ich finde kein Mikrofon. Steck eins an, dann höre ich dich.", settings: "sound" };
    await now(() => pc.wake({ source: "clap" }));
    await pass(12_000);
    expect(speech.said.join(" ")).toContain("Ich finde kein Mikrofon");
    await atRest();
  });

  it("a question that comes up during a game is brought on screen and can be answered", async () => {
    pc.inGame = true;
    await now(() => pc.wake({ source: "phrase" }));
    await pass(5_500);
    await now(() => pc.say("Schick Jana die Mail"));
    await now(() => {
      pc.run!.send({ type: "toolStarted", id: "t1", name: "mail_send", title: "Mail senden", risk: "high" });
      pc.run!.send({ type: "confirmRequired", id: "t1", title: "Mail senden", detail: "An: jana@example.com", risk: "high" });
      // agent/mod.rs: a question the small game display can't hold opens NOVA.
      pc.open = true;
      pc.generation++;
      void pc.emit("assistant://expand", { origin: "topLeft", wake: null });
    });
    await pass(500);
    expect(view()).toBe("confirm");
    expect(text()).toContain("jana@example.com");
    // Rust shows the island over the game for exactly this.
    expect(pc.called("island_nova").at(-1)?.args).toEqual({ shows: true, asks: true });
    await press("Ablehnen");
    expect(pc.called("assistant_confirm").at(-1)?.args).toMatchObject({ id: "t1", approved: false });
    await now(() => {
      pc.run!.send({ type: "toolFinished", id: "t1", ok: false, summary: "Abgelehnt", card: null });
      pc.reply("Gut, ich schicke sie nicht.");
    });
    await pass(500);
    expect(pc.called("island_nova").at(-1)?.args).toMatchObject({ asks: false });
    // Both sentences are said, then the microphone opens once more.
    await pass(5_000);
    await nothingMore();
    await atRest(60_000);
    expect(pc.called("island_nova").at(-1)?.args).toEqual({ shows: false, asks: false });
  });

  it("a reply under the pointer stays until the pointer is gone", async () => {
    await now(() => void pc.invoke("island_send", { text: "Erzähl mir was" }));
    await pass(300);
    await now(() => pc.reply("Es war einmal ein Computer."));
    await pass(1_000);
    expect(view()).toBe("reply");
    await now(() => void pc.emit("island://hover", true));
    await pass(90_000);
    expect(view()).toBe("reply");
    expect(pc.open).toBe(true);
    await now(() => void pc.emit("island://hover", false));
    await atRest(20_000);
  });

  it("switched off, the island comes for NOVA, says so to Rust, and goes again", async () => {
    const shown = () => pc.called("island_shown").at(-1)?.args.shown;
    await now(() => void pc.emit("island://prefs", { ...DEFAULT_ISLAND_PREFS, enabled: false }));
    await pass(500);
    expect(document.querySelector("[data-away]")).not.toBeNull();
    expect(shown()).toBe(false);
    // Nothing but NOVA brings it: no notification.
    await now(() => void pc.emit("island://phone", { kind: "notification", notifId: "n1", app: "WhatsApp", title: "Jana", text: "Hi", icon: null }));
    await pass(500);
    expect(document.querySelector("[data-away]")).not.toBeNull();
    await now(() => pc.wake({ source: "phrase" }));
    await pass(4_500);
    expect(document.querySelector("[data-away]")).toBeNull();
    expect(view()).toBe("listening");
    expect(shown()).toBe(true);
    await now(() => pc.say("Wie wird das Wetter?"));
    await now(() => pc.reply("Sonnig."));
    await pass(1_500);
    expect(view()).toBe("reply");
    // A stray click on it doesn't send it away, and there is no small island to close it into.
    fireEvent.click(document.querySelector(".island")!);
    await pass(200);
    expect(view()).toBe("reply");
    await nothingMore();
    await pass(30_000);
    expect(document.querySelector("[data-away]")).not.toBeNull();
    expect(shown()).toBe(false);
    // Escape sends it away at once.
    await now(() => pc.wake({ source: "click" }));
    await pass(900);
    expect(document.querySelector("[data-away]")).toBeNull();
    fireEvent.keyDown(document.querySelector(".island")!, { key: "Escape" });
    await pass(1_000);
    expect(document.querySelector("[data-away]")).not.toBeNull();
    expect(shown()).toBe(false);
    await pass(5_000);
    expect(pc.mic).toBeNull();
  });

  it("tucked into the edge it comes out when called and goes back in afterwards", async () => {
    const tucked = () => document.querySelector("[data-tucked]") !== null;
    await now(() => void pc.emit("island://covered", true));
    await pass(15_000);
    expect(tucked()).toBe(true);
    await now(() => pc.shortcut());
    await pass(900);
    expect(tucked()).toBe(false);
    expect(view()).toBe("listening");
    await now(() => pc.shortcut());
    await atRest(20_000);
    expect(tucked()).toBe(true);
  });

  it("settings changed in the middle don't break the talk and count from the next reply on", async () => {
    await listening();
    await now(() => pc.say("Wie wird das Wetter?"));
    await now(() => pc.change({ keepListening: false }));
    await now(() => pc.reply("Sonnig."));
    await pass(1_500);
    await nothingMore();
    await atRest();
    await listening();
    await now(() => pc.say("Und morgen?"));
    await now(() => pc.reply("Regen."));
    await pass(3_000);
    expect(pc.mic).toBeNull();
    await atRest();
  });
});

describe("with NOVA Live on", () => {
  /** What stands under the bubble. */
  const label = () => document.querySelector<HTMLElement>(".live-label[data-shown] .live-words")?.textContent ?? null;

  it("does what Live hands on without opening, and shows the answer under the bubble", async () => {
    await now(() => pc.live());
    await pass(100);
    await now(() => pc.handOn("Wie hoch ist der Eiffelturm?"));
    await pass(200);
    expect(pc.run).toMatchObject({ text: "Wie hoch ist der Eiffelturm?", voice: false });
    expect(label()).toBe("Denkt nach");
    await now(() => pc.reply("330 Meter."));
    await pass(200);
    expect(label()).toBe("330 Meter.");
    expect(pc.open).toBe(false);
    await pass(20_000);
    expect(label()).toBeNull();
    await now(() => pc.live({ on: false }));
    await atRest();
  });

  it("shows what comes back at once, an answer as well as a refusal", async () => {
    await now(() => pc.live());
    await now(() => pc.handOn("Wie spät ist es?"));
    // Before the island is told anything the next time.
    await now(() => pc.reply("Es ist 14:05 Uhr."));
    await pass(200);
    expect(label()).toBe("Es ist 14:05 Uhr.");
    await pass(20_000);
    await now(() => pc.handOn("Mal ein Haus"));
    await now(() => pc.fail("Das Monatslimit für NOVA AI ist erreicht."));
    await pass(200);
    expect(document.querySelector<HTMLElement>(".live-card")?.dataset.view).toBe("problem");
    expect(document.querySelector(".live-card")?.textContent).toContain("Monatslimit");
    await now(() => pc.live({ on: false, phase: "off" }));
    await atRest(60_000);
  });

  it("leaves a long answer there long enough to read it", async () => {
    await now(() => pc.live());
    await now(() => pc.handOn("Erklär mir, wie ein Regenbogen entsteht"));
    await now(() => pc.reply("Ein Regenbogen entsteht, wenn die Sonne hinter dir steht und es vor dir regnet. Jeder Tropfen bricht das Licht und wirft es zurück. ".repeat(5)));
    await pass(25_000);
    expect(document.querySelector<HTMLElement>(".live-card")?.dataset.view).toBe("reply");
    await pass(20_000);
    expect(document.querySelector(".live-card")).toBeNull();
    await now(() => pc.live({ on: false, phase: "off" }));
    await atRest();
  });

  it("loses no request that comes in just as the one before is put away", async () => {
    // The engine's page alone, as in its window: there it draws when it gets to it.
    cleanup();
    render(<PanelApp />);
    await pass(100);
    await now(() => pc.live());
    await now(() => pc.handOn("Wie hoch ist der Eiffelturm?"));
    await now(() => pc.reply("330 Meter."));
    // Five seconds of quiet are nearly over; the next request arrives in the same moment as their end.
    await pass(4_970);
    expect(pc.called("assistant_headless_done")).toEqual([]);
    await act(async () => {
      pc.handOn("Und der Kölner Dom?");
      vi.advanceTimersByTime(40);
    });
    await pass(200);
    expect(pc.run?.text).toBe("Und der Kölner Dom?");
    await now(() => pc.reply("157 Meter."));
    await now(() => pc.live({ on: false, phase: "off" }));
    await atRest(60_000);
  });

  it("isn't put to sleep by a timer that runs out while NOVA works", async () => {
    await now(() => pc.live());
    await now(() => pc.handOn("Such mir einen Flug nach Rom"));
    await now(() => void pc.emit("assistant://timer", { label: "Pizza" }));
    await pass(3_000);
    expect(pc.called("assistant_headless_done")).toEqual([]);
    await now(() => pc.reply("Um 9 Uhr geht einer."));
    await pass(6_500);
    expect(pc.called("assistant_headless_done")).toHaveLength(1);
    await now(() => pc.live({ on: false, phase: "off" }));
    await atRest(60_000);
  });

  it("never opens a microphone of its own beside Live's, however Live was started", async () => {
    // The engine's page alone, as in its window: what the island's page knows doesn't help it.
    cleanup();
    render(<PanelApp />);
    await pass(100);
    await clickIsland();
    await pass(900);
    await now(() => pc.say("Wie wird das Wetter?"));
    // Started from the settings, or by the wake word: the engine only hears of it.
    await now(() => pc.live());
    await now(() => pc.reply("Sonnig."));
    await pass(6_000);
    expect(pc.mic).toBeNull();
    // Live is over: after the next spoken reply NOVA listens again as always.
    await now(() => pc.live({ on: false }));
    await atRest();
    await clickIsland();
    await pass(900);
    await now(() => pc.say("Und morgen?"));
    await now(() => pc.reply("Regen."));
    await pass(2_500);
    await nothingMore();
    await atRest();
  });

  it("reads nothing aloud that Live asked for: meanwhile it would hear nothing", async () => {
    pc.change({ speakReplies: true });
    await now(() => pc.live());
    await now(() => pc.handOn("Wie hoch ist der Eiffelturm?"));
    await pass(200);
    await now(() => pc.reply("330 Meter."));
    await pass(3_000);
    expect(speech.said).toEqual([]);
    await now(() => pc.live({ on: false }));
    await atRest();
    // Typed without Live, spoken replies are what they were.
    await act(async () => void (await pc.invoke("island_send", { text: "Wie spät ist es?" })));
    await pass(100);
    await now(() => pc.reply("Neun Uhr."));
    await pass(1_000);
    expect(speech.said).toEqual(["Neun Uhr."]);
    await atRest();
  });

  it("says nothing about what wasn't meant for NOVA", async () => {
    await now(() => pc.live());
    await now(() => pc.handOn("Ja und dann hat er gesagt, dass er nicht kommt"));
    await pass(3_000);
    await now(() => pc.reply("…"));
    await pass(100);
    expect(label()).toBeNull();
    expect(document.querySelector(".live-card")).toBeNull();
    await now(() => pc.live({ on: false }));
    await pass(300);
    expect(view()).toBeNull();
    await atRest();
  });

  it("says why Live ended when nobody ended it", async () => {
    await now(() => pc.live());
    await pass(100);
    await now(() => pc.live({ on: false, phase: "off", problem: "Das Mikrofon ist nicht mehr da." }));
    await pass(300);
    expect(view()).toBe("problem");
    expect(text()).toContain("NOVA Live ist aus. Das Mikrofon ist nicht mehr da.");
    await atRest(12_000);
    // After ten minutes of quiet it is no failure.
    await now(() => pc.live());
    await pass(100);
    await now(() => pc.live({ on: false, phase: "off", did: "Zehn Minuten war es still, darum habe ich NOVA Live beendet." }));
    await pass(300);
    expect(view()).toBe("reply");
    expect(text()).toContain("Zehn Minuten war es still");
    await atRest(12_000);
    // Ended by the user: nothing to explain.
    await now(() => pc.live());
    await pass(100);
    await now(() => pc.live({ on: false, phase: "off" }));
    await pass(300);
    expect(view()).toBeNull();
  });

  it("doesn't open an old answer again when Live ends, and shows the next one", async () => {
    await now(() => pc.live());
    await now(() => pc.handOn("Schick Jana die Mail"));
    await pass(200);
    await now(() => {
      pc.run!.send({ type: "toolStarted", id: "t1", name: "mail_send", title: "Mail senden", risk: "high" });
      pc.run!.send({ type: "confirmRequired", id: "t1", title: "Mail senden", detail: "An: jana@example.com", risk: "high" });
      // agent/mod.rs: a question brings the panel up, and the conversation stays open a while afterwards.
      pc.open = true;
      pc.generation++;
      void pc.emit("assistant://expand", { origin: "topLeft", wake: null });
    });
    await pass(500);
    expect(document.querySelector<HTMLElement>(".live-card")?.dataset.view).toBe("confirm");
    await now(() => {
      pc.run!.send({ type: "toolFinished", id: "t1", ok: true, summary: "Gesendet", card: null });
      pc.reply("Die Mail ist raus.");
    });
    await pass(1_000);
    expect(label()).toBe("Die Mail ist raus.");
    await now(() => pc.live({ on: false, phase: "off" }));
    await pass(500);
    expect(view()).toBeNull();
    expect(pc.open).toBe(true);
    // On again at once, with the conversation still open: what NOVA says then is seen.
    await now(() => pc.live());
    await now(() => pc.handOn("Wie hoch ist der Eiffelturm?"));
    await pass(200);
    await now(() => pc.reply("330 Meter."));
    await pass(200);
    expect(label()).toBe("330 Meter.");
    await now(() => pc.live({ on: false, phase: "off" }));
    await atRest(60_000);
  });

  it("switched off, the island still shows the open microphone, and why it closed", async () => {
    await now(() => void pc.emit("island://prefs", { ...DEFAULT_ISLAND_PREFS, enabled: false }));
    await pass(500);
    await now(() => pc.live());
    await pass(500);
    expect(document.querySelector("[data-away]")).toBeNull();
    expect(pc.called("island_shown").at(-1)?.args).toEqual({ shown: true });
    await now(() => pc.live({ on: false, phase: "off", problem: "Das Mikrofon ist nicht mehr da." }));
    await pass(1_000);
    expect(document.querySelector("[data-away]")).toBeNull();
    expect(text()).toContain("Das Mikrofon ist nicht mehr da.");
    await pass(12_000);
    expect(document.querySelector("[data-away]")).not.toBeNull();
    expect(pc.called("island_shown").at(-1)?.args).toEqual({ shown: false });
  });
});
