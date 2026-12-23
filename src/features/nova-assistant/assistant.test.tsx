import { act, fireEvent, render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { Markdown } from "@/components/ui/Markdown";
import * as native from "@/lib/native";
import { useUi } from "@/stores/ui";
import { renderWithQuery } from "@/test/render";
import { sanitizeAppearance } from "./appearance";
import { AssistantSettings } from "./AssistantSettings";
import { WakeSettings } from "./WakeSettings";
import { BREATH_MS, NovaDot, REST_MS } from "./components/NovaDot";
import { HeadlessVoice } from "./panel/HeadlessVoice";
import { Turns } from "./panel/Turns";
import { reduceReply, replyText, useConversation } from "./conversation";
import { displayedState } from "./panel/PanelApp";
import { shortcutLabels, shortcutText, toAccelerator } from "./shortcut";
import { type AgentStatus, type AssistantStatus, DEFAULT_DOT_LOOK } from "./types";
import { isOnlineVoice, isStopCommand, listen, NOVA_VOICE, speakableText, speaksGerman, speechChunks, usesNovaVoice, useVoice, type VoiceEvent, voiceLine } from "./voice";
import { voiceDescription } from "./AgentSettings";
import { describeHeard, listenerLabel, type WakeStatus } from "./wake";

// The assistant windows talk over Tauri events, which need the native bridge.
vi.mock("@tauri-apps/api/event", () => ({ listen: vi.fn(async () => () => {}), emit: vi.fn(async () => {}), emitTo: vi.fn(async () => {}) }));
// Conversations stream over a Tauri channel; the tests drive the events directly.
vi.mock("./api", async (importOriginal) => ({ ...(await importOriginal<typeof import("./api")>()), sendMessage: vi.fn(), answerConfirmation: vi.fn() }));

describe("assistant shortcuts", () => {
  it("hands recorded shortcuts to Rust in the format it registers", () => {
    // What the settings kit's recorder says, and what `parse_shortcut` understands.
    expect(toAccelerator("Ctrl+Alt+Space")).toBe("Ctrl+Alt+Space");
    expect(toAccelerator("Shift+Win+N")).toBe("Shift+Super+N");
    expect(toAccelerator("Alt+4")).toBe("Alt+4");
    expect(toAccelerator("Ctrl+Up")).toBe("Ctrl+ArrowUp");
    expect(toAccelerator("Ctrl+Alt+Esc")).toBe("Ctrl+Alt+Escape");
    // Removing the shortcut is the empty string Rust takes as "none".
    expect(toAccelerator(null)).toBe("");
  });

  it("shows stored shortcuts with the names on a German keyboard", () => {
    expect(shortcutText("Ctrl+Alt+Space")).toBe("Strg+Alt+Leertaste");
    expect(shortcutText("Super+Shift+KeyN")).toBe("Win+Shift+N");
    expect(shortcutText("")).toBeNull();
  });

  it("labels shortcuts for display", () => {
    expect(shortcutLabels("Super+Shift+N")).toEqual(["Win", "Shift", "N"]);
    expect(shortcutLabels("Ctrl+Alt+Space")).toEqual(["Ctrl", "Alt", "Space"]);
    expect(shortcutLabels("Ctrl+KeyK")).toEqual(["Ctrl", "K"]);
    expect(shortcutLabels("")).toEqual([]);
  });

  it("validates appearance from settings", () => {
    expect(sanitizeAppearance({ accent: { kind: "preset", id: "cyan" }, transparency: false, motion: "reduced", displayName: "Luca" })).toEqual({
      accent: { kind: "preset", id: "cyan" },
      transparency: false,
      motion: "reduced",
      displayName: "Luca",
      backdropGradient: null,
      glassOpacity: 50,
      glassTint: null,
      cornerScale: 100,
      uiFont: "inter",
    });
    expect(sanitizeAppearance({ accent: "red", motion: "fast" })).toMatchObject({ accent: { kind: "preset", id: "purple" }, motion: "system" });
    expect(sanitizeAppearance(null).transparency).toBe(true);
  });
});

describe("NovaDot", () => {
  const handlers = () => ({ onToggle: vi.fn(), onMenu: vi.fn(), onDragStart: vi.fn() });

  it("toggles on click and announces its state", () => {
    const h = handlers();
    const { rerender } = render(<NovaDot look={DEFAULT_DOT_LOOK} open={false} {...h} />);
    const dot = screen.getByRole("button", { name: "Mit NOVA sprechen" });
    expect(dot).toHaveAttribute("aria-expanded", "false");
    expect(dot).toHaveAttribute("title", "Mit NOVA sprechen");

    fireEvent.pointerDown(dot, { button: 0, buttons: 1, screenX: 100, screenY: 100 });
    fireEvent.pointerMove(dot, { buttons: 1, screenX: 102, screenY: 101 });
    fireEvent.pointerUp(dot, { button: 0, screenX: 102, screenY: 101 });
    expect(h.onToggle).toHaveBeenCalledTimes(1);
    expect(h.onDragStart).not.toHaveBeenCalled();

    rerender(<NovaDot look={DEFAULT_DOT_LOOK} open {...h} />);
    expect(screen.getByRole("button", { name: "NOVA AI schließen" })).toHaveAttribute("aria-expanded", "true");
  });

  it("hands longer pointer travel to a window drag instead of toggling", () => {
    const h = handlers();
    render(<NovaDot look={DEFAULT_DOT_LOOK} open={false} {...h} />);
    const dot = screen.getByRole("button", { name: "Mit NOVA sprechen" });
    fireEvent.pointerDown(dot, { button: 0, buttons: 1, screenX: 100, screenY: 100 });
    fireEvent.pointerMove(dot, { buttons: 1, screenX: 110, screenY: 100 });
    fireEvent.pointerUp(dot, { button: 0, screenX: 110, screenY: 100 });
    expect(h.onDragStart).toHaveBeenCalledTimes(1);
    expect(h.onToggle).not.toHaveBeenCalled();
  });

  it("breathes in short bursts and rests in between", () => {
    vi.useFakeTimers();
    const breathing = { ...DEFAULT_DOT_LOOK, glow: true, breathe: true };
    const { rerender } = render(<NovaDot look={breathing} open={false} {...handlers()} />);
    const dot = screen.getByRole("button", { name: "Mit NOVA sprechen" });
    expect(dot).toHaveAttribute("data-breathing", "true");
    act(() => vi.advanceTimersByTime(2 * BREATH_MS));
    expect(dot).toHaveAttribute("data-breathing", "false");
    act(() => vi.advanceTimersByTime(REST_MS));
    expect(dot).toHaveAttribute("data-breathing", "true");
    act(() => vi.advanceTimersByTime(BREATH_MS));
    expect(dot).toHaveAttribute("data-breathing", "false");
    // While the panel is open the ring shows instead.
    rerender(<NovaDot look={breathing} open {...handlers()} />);
    act(() => vi.advanceTimersByTime(REST_MS));
    expect(screen.getByRole("button", { name: "NOVA AI schließen" })).toHaveAttribute("data-breathing", "false");
    vi.useRealTimers();
  });

  it("stays still unless it glows and may breathe", () => {
    render(<NovaDot look={DEFAULT_DOT_LOOK} open={false} {...handlers()} />);
    expect(screen.getByRole("button", { name: "Mit NOVA sprechen" })).toHaveAttribute("data-breathing", "false");
  });

  it("draws the chosen look", () => {
    const look = { ...DEFAULT_DOT_LOOK, style: "ring" as const, diameter: 30, idleOpacity: 40, color: "white", icon: false, activity: false };
    const { container } = render(<NovaDot look={look} open={false} state="thinking" {...handlers()} />);
    const dot = screen.getByRole("button", { name: "Mit NOVA sprechen" });
    expect(dot).toHaveAttribute("data-style", "ring");
    expect(dot).toHaveAttribute("data-light", "true");
    expect(dot).toHaveAttribute("data-activity", "false");
    expect(dot).toHaveAttribute("data-busy", "true");
    expect(dot.style.getPropertyValue("--dot")).toBe("30px");
    expect(dot.style.getPropertyValue("--idle")).toBe("0.4");
    expect(container.querySelector(".nova-dot__glow")).toBeNull();
    expect(container.querySelector("svg")).toBeNull();
  });

  it("opens its menu on right-click and works from the keyboard", () => {
    const h = handlers();
    render(<NovaDot look={DEFAULT_DOT_LOOK} open={false} {...h} />);
    const dot = screen.getByRole("button", { name: "Mit NOVA sprechen" });
    fireEvent.contextMenu(dot);
    expect(h.onMenu).toHaveBeenCalledTimes(1);
    fireEvent.keyDown(dot, { key: "Enter" });
    expect(h.onToggle).toHaveBeenCalledTimes(1);
  });

  it("can be drawn as pointed at for the preview", () => {
    const { rerender } = render(<NovaDot look={DEFAULT_DOT_LOOK} open={false} {...handlers()} />);
    expect(screen.getByRole("button", { name: "Mit NOVA sprechen" })).not.toHaveAttribute("data-hover");
    rerender(<NovaDot look={DEFAULT_DOT_LOOK} open={false} hovered {...handlers()} />);
    expect(screen.getByRole("button", { name: "Mit NOVA sprechen" })).toHaveAttribute("data-hover", "true");
  });
});

const AGENT: AgentStatus = {
  prefs: { provider: null, models: {}, effort: "medium", monthlyLimitUsd: null, speakReplies: false, voice: "", speechRate: 1, speechVolume: 1, language: "auto", keepListening: true, autoMode: false, memory: true },
  activeProvider: "Anthropic",
  activeModel: "claude-opus-5-5",
  keys: { anthropic: true, openai: false, gemini: false },
  usageThisMonth: { requests: 0, inputTokens: 0, outputTokens: 0, costMicros: 0, unpricedRequests: 0 },
  running: false,
};

describe("a conversation in NOVA's engine", () => {
  beforeEach(() => {
    useConversation.setState({ items: [], state: "idle", detail: null, busy: false });
  });

  describe("listening again", () => {
    // A voice turn opens a Tauri channel.
    beforeEach(() => {
      Object.assign(window, { __TAURI_INTERNALS__: { transformCallback: () => 1 } });
    });
    afterEach(() => {
      Reflect.deleteProperty(window, "__TAURI_INTERNALS__");
      vi.useRealTimers();
      useVoice.setState({ mode: "idle", error: null, line: null });
    });

    // What the microphone hears: nothing at all.
    const silentTurns = () =>
      vi.spyOn(native, "callNative").mockImplementation(async (command, args) => {
        if (command === "voice_listen") (args as { onEvent: { onmessage: (event: VoiceEvent) => void } }).onEvent.onmessage({ type: "noSpeech", heard: false, switching: false, microphone: null });
        return {} as never;
      });

    it("opens the microphone after a spoken reply, not any more once the conversation is closed", async () => {
      const listening = silentTurns();
      vi.useFakeTimers();
      const { unmount } = render(<Turns agent={AGENT} wake={null} />);
      act(() => useVoice.setState((s) => ({ followUps: s.followUps + 1 })));
      expect(listening).not.toHaveBeenCalledWith("voice_listen", expect.anything());
      await act(() => vi.advanceTimersByTimeAsync(400));
      expect(listening).toHaveBeenCalledWith("voice_listen", expect.anything());
      listening.mockClear();
      act(() => useVoice.setState((s) => ({ followUps: s.followUps + 1 })));
      unmount();
      await act(() => vi.advanceTimersByTimeAsync(400));
      expect(listening).not.toHaveBeenCalledWith("voice_listen", expect.anything());
      listening.mockRestore();
    });

    it("complains about silence only when asked to listen", async () => {
      const listening = silentTurns();
      await listen(false, undefined, true);
      expect(useVoice.getState().error).toBeNull();
      await listen(false);
      expect(useVoice.getState().error).toMatch(/didn't hear anything/);
      useVoice.setState({ error: null });
      listening.mockRestore();
    });

    it("lets go of what it said around a turn once the reply is there", async () => {
      vi.useFakeTimers();
      render(<Turns agent={AGENT} wake={null} />);
      act(() => useConversation.setState({ busy: true }));
      act(() => useVoice.setState({ line: "Einen Moment." }));
      await act(() => vi.advanceTimersByTimeAsync(10_000));
      expect(useVoice.getState().line).toBe("Einen Moment.");
      act(() => useConversation.setState({ busy: false }));
      await act(() => vi.advanceTimersByTimeAsync(3_000));
      expect(useVoice.getState().line).toBeNull();
    });
  });

  describe("talking in a game", () => {
    afterEach(() => vi.useRealTimers());

    it("shows nothing, and ends once nothing has gone on for a few seconds", async () => {
      vi.useFakeTimers();
      const onDone = vi.fn();
      useConversation.setState({ busy: true });
      const { container } = render(<HeadlessVoice agent={AGENT} wake={{ id: 1, call: { source: "clap", listen: false, chime: false, headless: true } }} onDone={onDone} />);
      expect(container).toBeEmptyDOMElement();
      // A reply is still running.
      await act(() => vi.advanceTimersByTimeAsync(20_000));
      expect(onDone).not.toHaveBeenCalled();
      useConversation.setState({ busy: false });
      await act(() => vi.advanceTimersByTimeAsync(4_000));
      expect(onDone).not.toHaveBeenCalled();
      await act(() => vi.advanceTimersByTimeAsync(2_000));
      expect(onDone).toHaveBeenCalled();
    });
  });
});

describe("conversation helpers", () => {
  const empty = { kind: "assistant" as const, id: "a", segments: [], streaming: true, usage: [], error: null };

  it("interleaves text and tools in order", () => {
    let reply = reduceReply(empty, { type: "text", text: "A" });
    reply = reduceReply(reply, { type: "toolStarted", id: "t", name: "open_app", title: "Open Spotify", risk: "safe" });
    reply = reduceReply(reply, { type: "text", text: "B" });
    reply = reduceReply(reply, { type: "toolFinished", id: "t", ok: true, summary: "Opened Spotify", card: { kind: "app", name: "Spotify" } });
    expect(reply.segments.map((s) => s.type)).toEqual(["text", "tool", "text"]);
    expect(replyText(reply)).toBe("A\n\nB");
    const declined = reduceReply(
      reduceReply(reduceReply(empty, { type: "toolStarted", id: "d", name: "delete_item", title: "Delete x", risk: "high" }), { type: "confirmRequired", id: "d", title: "Delete x", detail: null, risk: "high" }),
      { type: "toolFinished", id: "d", ok: false, summary: "Nicht erlaubt", card: null },
    );
    expect(declined.segments[0]).toMatchObject({ type: "tool", tool: { state: "declined" } });
  });

  it("prepares replies for reading aloud", () => {
    expect(speakableText("## Ergebnis\n\n- **LEGO_v2.xlsx** in `C:\\Users\\me`\n- [Link](https://x.y)")).toBe("Ergebnis LEGO_v2.xlsx in Link");
    expect(speakableText("```js\nlet x\n```Fertig")).toBe("Fertig");
  });

  it("keeps underscores in file names out of Markdown emphasis", () => {
    const { container } = render(<Markdown source="Gefunden: LEGO_Berechnung_v2.xlsx und _wichtig_ und __fett__" />);
    expect(container).toHaveTextContent("Gefunden: LEGO_Berechnung_v2.xlsx und wichtig und fett");
    expect(container.querySelectorAll("em")).toHaveLength(1);
    expect(container.querySelectorAll("strong")).toHaveLength(1);
  });

  it("greets and acknowledges in the language NOVA listens in", () => {
    expect(speaksGerman("de-DE")).toBe(true);
    expect(speaksGerman("auto")).toBe(true);
    expect(speaksGerman("de-AT")).toBe(true);
    expect(speaksGerman("en-US")).toBe(false);
    expect(voiceLine("greet", "de-DE", () => 0)).toBe("Hey! Was kann ich für dich tun?");
    expect(voiceLine("ack", "de-DE", () => 0)).toBe("Einen Moment.");
    expect(voiceLine("ack", "en-US", () => 0.99)).toBe("Got it.");
  });

  it("knows when the user wants to stop and start over", () => {
    for (const said of ["Stopp.", "Nova, Stopp!", "Hey Nova stopp", "Tschüss Nova", "Das war's.", "Neuer Chat", "stop"]) expect(isStopCommand(said)).toBe(true);
    for (const said of ["Stopp die Musik", "Halt den Timer an", "Wann ist das Spiel zu Ende?", "Nova", ""]) expect(isStopCommand(said)).toBe(false);
  });

  it("speaks German with NOVA's own voice unless a Windows voice is chosen", () => {
    expect(usesNovaVoice("Ich habe drei Dateien gefunden.", "")).toBe(true);
    expect(usesNovaVoice("I found three files.", "")).toBe(false);
    expect(usesNovaVoice("I found three files.", NOVA_VOICE)).toBe(true);
    expect(usesNovaVoice("Ich habe drei Dateien gefunden.", "Microsoft Katja")).toBe(false);
    // Speaking German: short lines without a telltale word still get NOVA's voice, English doesn't.
    expect(usesNovaVoice("Super.", "")).toBe(false);
    expect(usesNovaVoice("Super.", "", true)).toBe(true);
    expect(usesNovaVoice("Geht klar.", "")).toBe(true);
    expect(usesNovaVoice("Sure, I can do that.", "", true)).toBe(false);
    expect(usesNovaVoice("Hi! Womit kann ich dir helfen?", "")).toBe(true);
    expect(usesNovaVoice("Hallo", "nova:eva")).toBe(true);
    expect(voiceDescription("", { state: "downloading", percent: 42 })).toMatch(/42 %/);
    expect(voiceDescription("Microsoft Katja", { state: "ready" })).toMatch(/Windows-Stimme/);
    expect(voiceDescription("online:gemini:Kore", { state: "missing" })).toMatch(/Online-Stimme/);
    expect(isOnlineVoice("online:elevenlabs:abc") && !isOnlineVoice(NOVA_VOICE) && !isOnlineVoice("")).toBe(true);
  });

  it("cuts replies into sentences NOVA's voice says one after another", () => {
    expect(speechChunks("Hey! Was kann ich für dich tun? Alles klar. Gut. Ich hab drei Rechnungen gefunden.")).toEqual([
      "Hey!",
      "Was kann ich für dich tun? Alles klar. Gut.",
      "Ich hab drei Rechnungen gefunden.",
    ]);
    const long = "Das ist ein sehr langer Satz, der immer weiter geht, ".repeat(8).trim();
    const chunks = speechChunks(long, 120);
    expect(chunks.every((c) => c.length <= 120)).toBe(true);
    expect(chunks.join(" ")).toBe(long);
    expect(speechChunks("   ")).toEqual([]);
  });

  it("prefers voice states in the header", () => {
    expect(displayedState("thinking", "idle")).toBe("thinking");
    expect(displayedState("idle", "listening")).toBe("listening");
  });
});

describe("AssistantSettings", () => {
  const STATUS: AssistantStatus = {
    shortcut: "Ctrl+Alt+Space",
    background: true,
    shortcutError: null,
    defaultShortcut: "Ctrl+Alt+Space",
    panelOpen: false,
    panelPinned: false,
  };
  let status: AssistantStatus;
  let autostart: boolean;
  let call: ReturnType<typeof vi.spyOn>;

  beforeEach(() => {
    status = { ...STATUS };
    autostart = false;
    vi.spyOn(native, "isDesktop").mockReturnValue(true);
    call = vi.spyOn(native, "callNative").mockImplementation(async (command: string, args?: Record<string, unknown>) => {
      if (command === "assistant_status") return status;
      if (command === "assistant_configure") {
        const update = args?.update as Partial<AssistantStatus>;
        if (update.shortcut === "Ctrl+Alt+J") throw new Error("This shortcut is already used by another app. Choose a different one.");
        status = { ...status, ...update };
        return status;
      }
      if (command === "autostart_get") return autostart;
      if (command === "autostart_set") {
        autostart = args?.enabled as boolean;
        return autostart;
      }
      throw new Error(`unexpected ${command}`);
    });
  });

  it("says that NOVA lives in the island and leads there", async () => {
    const user = userEvent.setup();
    useUi.setState({ route: "settings" });
    renderWithQuery(<AssistantSettings />);
    expect(await screen.findByText("NOVA wohnt in der Island")).toBeInTheDocument();
    // Nothing about the old dot is left.
    expect(screen.queryByRole("switch", { name: "NOVA-Punkt anzeigen" })).toBeNull();
    expect(screen.queryByText(/Punkt/)).toBeNull();
    await user.click(screen.getByRole("button", { name: "Island gestalten" }));
    expect(useUi.getState().route).toBe("island");
  });

  it("turns Start with Windows on and off", async () => {
    const user = userEvent.setup();
    renderWithQuery(<AssistantSettings />);
    const toggle = await screen.findByRole("switch", { name: "Mit Windows starten" });
    await waitFor(() => expect(toggle).toBeEnabled());
    expect(toggle).not.toBeChecked();
    expect(screen.getByText(/startet im Hintergrund, nur mit der Island/)).toBeInTheDocument();
    await user.click(toggle);
    expect(call).toHaveBeenCalledWith("autostart_set", { enabled: true });
    await waitFor(() => expect(toggle).toBeChecked());
    await user.click(toggle);
    await waitFor(() => expect(toggle).not.toBeChecked());
    expect(autostart).toBe(false);
  });

  it("keeps NOVA around in the background by this switch, and sends nothing of the old dot", async () => {
    const user = userEvent.setup();
    renderWithQuery(<AssistantSettings />);
    // On by default (Rust carries a dot that was on before over to it).
    const stays = await screen.findByRole("switch", { name: "Im Hintergrund verfügbar bleiben" });
    await waitFor(() => expect(stays).toBeEnabled());
    expect(stays).toBeChecked();
    await user.click(stays);
    expect(call).toHaveBeenCalledWith("assistant_configure", { update: { shortcut: "Ctrl+Alt+Space", background: false } });
    await waitFor(() => expect(stays).not.toBeChecked());
    await user.click(stays);
    await waitFor(() => expect(call).toHaveBeenLastCalledWith("assistant_configure", { update: { shortcut: "Ctrl+Alt+Space", background: true } }));
  });

  it("records a new shortcut and shows why one was rejected", async () => {
    const user = userEvent.setup();
    renderWithQuery(<AssistantSettings />);
    // The stored shortcut reads with the names on a German keyboard.
    const recorder = await screen.findByRole("button", { name: "Tastenkürzel: Strg+Alt+Leertaste. Ändern" });
    await user.click(recorder);
    fireEvent.keyDown(recorder, { code: "KeyA", key: "a" });
    expect(screen.getByRole("alert")).toHaveTextContent(/Strg, Alt oder der Windows-Taste/);
    fireEvent.keyDown(recorder, { code: "KeyN", key: "n", ctrlKey: true, shiftKey: true });
    await waitFor(() => expect(call).toHaveBeenCalledWith("assistant_configure", { update: expect.objectContaining({ shortcut: "Ctrl+Shift+N" }) }));

    // Rust's own reason stays in view when it turns a shortcut down.
    await user.click(await screen.findByRole("button", { name: "Tastenkürzel: Strg+Shift+N. Ändern" }));
    fireEvent.keyDown(screen.getByRole("button", { name: "Tastenkürzel: Tasten drücken" }), { code: "KeyJ", key: "j", ctrlKey: true, altKey: true });
    expect(await screen.findByRole("alert")).toHaveTextContent(/already used by another app/);
    expect(status.shortcut).toBe("Ctrl+Shift+N");
  });

  it("records the Windows key as Rust calls it, and offers the default once the shortcut is gone", async () => {
    const user = userEvent.setup();
    renderWithQuery(<AssistantSettings />);
    const recorder = await screen.findByRole("button", { name: /^Tastenkürzel: .*Ändern$/ });
    await user.click(recorder);
    fireEvent.keyDown(recorder, { code: "KeyN", key: "n", metaKey: true, shiftKey: true });
    await waitFor(() => expect(call).toHaveBeenCalledWith("assistant_configure", { update: expect.objectContaining({ shortcut: "Shift+Super+N" }) }));
    await user.click(await screen.findByRole("button", { name: "Tastenkürzel entfernen" }));
    await waitFor(() => expect(status.shortcut).toBe(""));
    await user.click(await screen.findByRole("button", { name: "Strg+Alt+Leertaste nehmen" }));
    await waitFor(() => expect(status.shortcut).toBe("Ctrl+Alt+Space"));
  });

});

describe("WakeSettings", () => {
  const OFF: WakeStatus = {
    prefs: { phrase: false, phraseSensitivity: "strict", clap: false, clapSensitivity: "strict", afterWake: "listen", chime: true, inGames: true, muted: false },
    phrase: { state: "off" },
    clap: { state: "off" },
    dictation: false,
    testing: false,
  };
  let status: WakeStatus;
  let call: ReturnType<typeof vi.spyOn>;

  beforeEach(() => {
    status = structuredClone(OFF);
    vi.spyOn(native, "isDesktop").mockReturnValue(true);
    call = vi.spyOn(native, "callNative").mockImplementation(async (command: string, args?: Record<string, unknown>) => {
      if (command === "wake_status") return status;
      if (command === "wake_configure") {
        const prefs = args?.prefs as WakeStatus["prefs"];
        status = { ...status, prefs, clap: prefs.clap ? { state: "listening" } : { state: "off" } };
        return status;
      }
      if (command === "wake_test") {
        status = { ...status, testing: Boolean(args?.on) };
        return status;
      }
      if (command === "voice_open_settings") return undefined;
      if (command === "speech_setup" || command === "speech_prepare")
        return { hears: false, hearing: "offline", hearingBytes: 680 * 1024 ** 2, voice: "", voiceReady: true, voiceBytes: 0, work: command === "speech_prepare" ? { state: "loading", percent: 7 } : { state: "idle" }, covered: false };
      throw new Error(`unexpected ${command}`);
    });
  });

  it("turns on the double clap and shows that NOVA listens", async () => {
    const user = userEvent.setup();
    renderWithQuery(<WakeSettings />);
    await user.click(await screen.findByRole("switch", { name: "Mit Doppelklatschen wecken" }));
    expect(call).toHaveBeenCalledWith("wake_configure", { prefs: { ...OFF.prefs, clap: true } });
    expect(await screen.findByRole("status")).toHaveTextContent("Hört zu");
    expect(screen.getByRole("radio", { name: "Sehr genau" })).toHaveAttribute("aria-checked", "true");
  });

  it("offers to resume listening paused from the island's menu", async () => {
    status = { ...status, prefs: { ...status.prefs, clap: true, muted: true }, clap: { state: "paused", reason: "muted" } };
    const user = userEvent.setup();
    renderWithQuery(<WakeSettings />);
    expect(await screen.findByText(/Pausiert über das Menü der Island/)).toBeInTheDocument();
    await user.click(screen.getByRole("button", { name: "Fortsetzen" }));
    expect(call).toHaveBeenCalledWith("wake_configure", { prefs: expect.objectContaining({ clap: true, muted: false }) });
  });

  it("says that nothing can listen yet, and gets NOVA's own hearing or leads to Windows' switch", async () => {
    const user = userEvent.setup();
    renderWithQuery(<WakeSettings />);
    await user.click(await screen.findByRole("button", { name: "Windows-Einstellung öffnen" }));
    expect(call).toHaveBeenCalledWith("voice_open_settings", { page: "privacy-speech" });
    await user.click(await screen.findByRole("button", { name: "Offline-Gehör laden (680 MB)" }));
    expect(call).toHaveBeenCalledWith("speech_prepare", { what: "hearing" });
    expect(await screen.findByText(/lädt, 7 %/)).toBeInTheDocument();
  });

  it("runs a test that opens nothing", async () => {
    const user = userEvent.setup();
    renderWithQuery(<WakeSettings />);
    const stage = await screen.findByRole("group", { name: "Probelauf: was NOVA hört" });
    expect(stage.querySelector(".nova-dot")).toHaveAttribute("data-state", "idle");
    await user.click(screen.getByRole("button", { name: "Probelauf starten" }));
    expect(call).toHaveBeenCalledWith("wake_test", { on: true });
    expect(await screen.findByRole("meter", { name: "Mikrofonpegel" })).toBeInTheDocument();
    // The dot on the stage listens along.
    expect(stage.querySelector(".nova-dot")).toHaveAttribute("data-state", "listening");
    await user.click(screen.getByRole("button", { name: "Stopp" }));
    expect(call).toHaveBeenLastCalledWith("wake_test", { on: false });
  });

  it("says that a test hears nothing while NOVA Live has the microphone", async () => {
    status = { ...status, phrase: { state: "paused", reason: "dictation" }, testing: true };
    renderWithQuery(<WakeSettings />);
    expect(screen.getByRole("group", { name: "Probelauf: was NOVA hört" })).toContainElement(await screen.findByText("Pausiert, solange NOVA dir schon zuhört"));
    expect(screen.queryByText(/^Sag „Hey NOVA“ oder klatsch zweimal\./)).toBeNull();
  });

  it("logs what the test heard with times and clears the log", async () => {
    const { listen } = await import("@tauri-apps/api/event");
    const { ASSISTANT_EVENTS } = await import("./types");
    status.prefs.clap = true;
    const user = userEvent.setup();
    renderWithQuery(<WakeSettings />);
    expect(await screen.findByText(/So klatschst du/)).toBeInTheDocument();
    await user.click(screen.getByRole("button", { name: "Probelauf starten" }));
    expect(await screen.findByText(/^noch /)).toHaveTextContent("noch 2:00");
    const heard = await waitFor(() => {
      const found = [...vi.mocked(listen).mock.calls].reverse().find(([event]) => event === ASSISTANT_EVENTS.wakeHeard);
      expect(found).toBeDefined();
      return found![1] as (event: { payload: unknown }) => void;
    });
    act(() => heard({ payload: { kind: "double", veto: null } }));
    const log = screen.getByRole("list", { name: "Was NOVA gehört hat" });
    expect(log).toHaveTextContent("0:00");
    expect(log).toHaveTextContent("Doppelklatschen: NOVA würde sich öffnen");
    // The dot on the stage shows that it would have woken.
    expect(screen.getByRole("group", { name: "Probelauf: was NOVA hört" }).querySelector(".nova-dot")).toHaveAttribute("data-state", "completed");
    await user.click(screen.getByRole("button", { name: "Leeren" }));
    expect(log).not.toHaveTextContent("Doppelklatschen");
    expect(log).toHaveTextContent("NOVA hört zu …");
  });

  it("describes what it heard", () => {
    expect(describeHeard({ kind: "double", veto: null })).toEqual({ text: "Doppelklatschen: NOVA würde sich öffnen", tone: "good" });
    expect(describeHeard({ kind: "double", veto: "typing" })?.tone).toBe("warn");
    expect(describeHeard({ kind: "notAClap", levelDb: -20, reason: "tonal" })?.text).toMatch(/Ton oder ein Glas/);
    expect(describeHeard({ kind: "phrase", text: "hey noah", confidence: "high", accepted: false })?.text).toBe("„hey noah“ gehört (sicher): ignoriert");
    expect(describeHeard({ kind: "level", value: 0.4 })).toBeNull();
    expect(listenerLabel({ state: "paused", reason: "dictation" })).toBe("Pausiert, solange NOVA dir schon zuhört");
    expect(listenerLabel({ state: "unavailable", message: "No microphone was found.", settings: null })).toBe("No microphone was found.");
  });
});
