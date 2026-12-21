import { act, cleanup, fireEvent, screen, waitFor, within } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { listen } from "@tauri-apps/api/event";
import { DESIGN_PRESETS } from "@/design/design";
import { forgetDesignMemory } from "@/features/design/studio/useDesign";
import { WINDOWS_DEFAULTS } from "@/features/design/windows/taskbar";
import { forgetDesktop } from "@/features/desktop/store";
import { DEFAULT_DOCK_PREFS } from "@/features/dock/types";
import { DEFAULT_ISLAND_PREFS } from "@/features/island/types";
import { ASSISTANT_EVENTS } from "@/features/nova-assistant/types";
import { Toaster } from "@/features/notifications/NotificationUI";
import { useNotifications } from "@/features/notifications/store";
import { useConsentPrompt } from "@/features/telemetry/api";
import { dismissWhatsNew, showWhatsNew, WhatsNewDialog } from "@/features/updates/WhatsNew";
import { callNative } from "@/lib/native";
import { defaultSettings, useSettings } from "@/stores/settings";
import { useUi } from "@/stores/ui";
import { renderWithQuery } from "@/test/render";
import { SetupCard } from "./SetupCard";
import { SETUP_STEPS, type SetupStepId, useTour, useTourHoldsUpdate, useTourPending } from "./store";
import { Tour } from "./Tour";

vi.mock("@/lib/native", async (original) => ({ ...(await original<typeof import("@/lib/native")>()), isDesktop: () => true, callNative: vi.fn() }));
vi.mock("@tauri-apps/api/event", () => ({ listen: vi.fn(async () => () => {}), emitTo: vi.fn(async () => {}) }));

const native = vi.mocked(callNative);

const WAKE = { prefs: { phrase: false, phraseSensitivity: "normal", clap: false, clapSensitivity: "normal", afterWake: "listen", chime: true, inGames: true, muted: false }, phrase: { state: "off" }, clap: { state: "off" }, dictation: true, testing: false };
const SPEECH = { hears: true, hearing: "offline", hearingBytes: 680 * 1024 ** 2, voice: "nova:thorsten", voiceReady: false, voiceBytes: 85 * 1024 ** 2, work: { state: "idle" }, covered: false };
const TASKBAR = { values: WINDOWS_DEFAULTS, changed: [], locked: {}, pending: [], dock: false, displays: 1, accent: null, refused: [] };
const DESKTOP = { prefs: { enabled: false, displays: {} }, displays: [], mode: "off", editing: null, canUndo: false, canRedo: false, data: {}, runs: {}, material: "glass" };

/** What the PC answers; a test changes what it is about. An Error is what the command rejects with. */
let pc: Record<string, unknown>;

function backend() {
  const dock = { ...DEFAULT_DOCK_PREFS };
  pc = {
    telemetry_status: { needsDecision: false, accepted: false, decidedAt: null, installId: null, displayName: null, lastSent: null, lastError: null, waiting: 0, privacyUrl: "", host: "" },
    system_info: { userName: "Luca Beispiel" },
    island_status: { prefs: { ...DEFAULT_ISLAND_PREFS, enabled: false } },
    island_configure: (args: { prefs: unknown }) => ({ prefs: args.prefs }),
    dock_status: dock,
    dock_configure: (args: { prefs: unknown }) => args.prefs,
    dock_widgets_set: (args: { widgets: unknown }) => ({ ...dock, enabled: true, widgets: args.widgets }),
    dock_apps: [],
    windows_taskbar_state: TASKBAR,
    desktop_layer_status: DESKTOP,
    desktop_layer_arrange: DESKTOP,
    desktop_layer_switch: { ...DESKTOP, prefs: { enabled: true, displays: {} } },
    speech_setup: SPEECH,
    speech_prepare: { ...SPEECH, work: { state: "loading", percent: 0 } },
    wake_status: WAKE,
    wake_test: { ...WAKE, testing: true },
    wake_configure: (args: { prefs: unknown }) => ({ ...WAKE, prefs: args.prefs }),
    ai_key_status: { openai: false, anthropic: false, gemini: false },
    ai_key_set: null,
  };
  native.mockImplementation(async (command: string, args?: Record<string, unknown>) => {
    const answer = pc[command] ?? null;
    if (answer instanceof Error) throw answer;
    return typeof answer === "function" ? answer(args) : answer;
  });
}

const calls = (name: string) => native.mock.calls.filter(([command]) => command === name);

function show(step?: SetupStepId) {
  act(() => {
    useTour.getState().start();
    if (step) useTour.getState().goTo(step);
  });
  renderWithQuery(<SetupCard />);
}

beforeEach(() => {
  native.mockReset();
  vi.mocked(listen).mockImplementation(async () => () => {});
  backend();
  localStorage.clear();
  forgetDesignMemory();
  forgetDesktop();
  dismissWhatsNew();
  useSettings.setState({ ...defaultSettings() });
  useUi.setState({ route: "home", paletteOpen: false, designTab: null });
  useNotifications.setState({ items: [], toasts: [] } as never);
  useConsentPrompt.setState({ open: false });
  useTour.setState({ open: false, variant: "full", at: "hello", origin: null, icons: false });
});
afterEach(cleanup);

describe("when the setup comes up", () => {
  it("starts by itself the first time, at the beginning", async () => {
    renderWithQuery(<Tour />);
    await waitFor(() => expect(useTour.getState()).toMatchObject({ open: true, variant: "full", at: "hello" }));
  });

  it("goes on where it was left when NOVA was closed in between", async () => {
    useSettings.setState({ setupStep: "speak" });
    renderWithQuery(<Tour />);
    await waitFor(() => expect(useTour.getState()).toMatchObject({ open: true, at: "speak" }));
  });

  it("shows whoever comes from 1.x the short one, once", async () => {
    useSettings.setState({ tourSeen: true, updateTour: true, setupStep: "uses" });
    renderWithQuery(<Tour />);
    // "uses" isn't one of its steps: it begins at the beginning.
    await waitFor(() => expect(useTour.getState()).toMatchObject({ open: true, variant: "update", at: "new" }));
    expect(SETUP_STEPS.update).toHaveLength(4);
    act(() => useTour.getState().close());
    expect(useSettings.getState()).toMatchObject({ tourSeen: true, updateTour: false, setupStep: "" });
    await act(async () => {});
    expect(useTour.getState().open).toBe(false);
  });

  it("doesn't come again once seen", async () => {
    useSettings.setState({ tourSeen: true });
    renderWithQuery(<Tour />);
    await waitFor(() => expect(calls("telemetry_status").length).toBeGreaterThan(0));
    await act(async () => {});
    expect(useTour.getState().open).toBe(false);
  });

  it("waits for the consent popup, also when that is closed without an answer", async () => {
    pc.telemetry_status = { ...(pc.telemetry_status as object), needsDecision: true };
    renderWithQuery(<Tour />);
    await waitFor(() => expect(calls("telemetry_status").length).toBeGreaterThan(0));
    await act(async () => {});
    expect(useTour.getState().open).toBe(false);
    act(() => useConsentPrompt.setState({ open: true }));
    expect(useTour.getState().open).toBe(false);
    act(() => useConsentPrompt.setState({ open: false }));
    await waitFor(() => expect(useTour.getState().open).toBe(true));
  });

  it("keeps What's New and an update waiting until it is over", () => {
    const Probe = () => <p>{useTourPending() ? "waiting" : "free"}</p>;
    renderWithQuery(<Probe />);
    expect(screen.getByText("waiting")).toBeTruthy();
    act(() => void useSettings.setState({ tourSeen: true }));
    expect(screen.getByText("free")).toBeTruthy();
    act(() => void useSettings.setState({ updateTour: true }));
    expect(screen.getByText("waiting")).toBeTruthy();
    act(() => void useSettings.setState({ updateTour: false }));
    act(() => useTour.getState().start());
    expect(screen.getByText("waiting")).toBeTruthy();
    act(() => useTour.getState().close());
    expect(screen.getByText("free")).toBeTruthy();
  });

  it("holds an update up only while someone sees it, or started it themselves", () => {
    const hide = (hidden: boolean) =>
      act(() => {
        Object.defineProperty(document, "hidden", { configurable: true, get: () => hidden });
        document.dispatchEvent(new Event("visibilitychange"));
      });
    useSettings.setState({ tourSeen: true, updateTour: true });
    const Probe = () => <p>{useTourHoldsUpdate() ? "waiting" : "free"}</p>;
    renderWithQuery(<Probe />);
    act(() => useTour.getState().resume());
    expect(screen.getByText("waiting")).toBeTruthy();
    // In the tray, where it opened by itself at the start of Windows.
    hide(true);
    expect(screen.getByText("free")).toBeTruthy();
    act(() => useTour.getState().close());
    act(() => useTour.getState().start());
    expect(screen.getByText("waiting")).toBeTruthy();
    hide(false);
  });

  it("is the only window about an update: What's New doesn't follow it", async () => {
    useSettings.setState({ tourSeen: true, updateTour: true });
    renderWithQuery(
      <>
        <WhatsNewDialog />
        <Tour />
      </>,
    );
    act(() => showWhatsNew());
    fireEvent.click(await screen.findByRole("button", { name: "Alles überspringen" }));
    await act(async () => {});
    expect(screen.queryByRole("dialog")).toBeNull();
    // Asked for later, it is there.
    act(() => showWhatsNew());
    expect(await screen.findByRole("dialog")).toBeTruthy();
  });
});

describe("the setup's card", () => {
  it("can be skipped as a whole at any time, and says where to find it again", async () => {
    useUi.setState({ route: "system" });
    show("pc");
    fireEvent.click(await screen.findByRole("button", { name: "Alles überspringen" }));
    expect(useTour.getState().open).toBe(false);
    expect(useSettings.getState()).toMatchObject({ tourSeen: true, setupStep: "" });
    expect(useUi.getState().route).toBe("home");
    expect(JSON.stringify(useNotifications.getState())).toContain("Über NOVA");
    expect(calls("dock_configure")).toEqual([]);
  });

  it("stays where it was started from when it is repeated, and counts as seen as before", async () => {
    useSettings.setState({ tourSeen: true });
    useUi.setState({ route: "settings" });
    show("look");
    expect(useSettings.getState().setupStep).toBe("");
    fireEvent.keyDown(await screen.findByRole("dialog"), { key: "Escape" });
    expect(useTour.getState().open).toBe(false);
    expect(useUi.getState().route).toBe("settings");
  });

  it("remembers the step on the way and isn't seen before it ended", async () => {
    show();
    fireEvent.click(await screen.findByRole("button", { name: "Los geht's" }));
    expect(useSettings.getState()).toMatchObject({ tourSeen: false, setupStep: "uses" });
    // The second click of a double click doesn't jump over a step.
    fireEvent.click(screen.getByRole("button", { name: /Los geht's|Weiter/ }), { detail: 2 });
    expect(useTour.getState().at).toBe("uses");
    expect(await screen.findByRole("heading", { name: /Wofür ist dein PC da/ })).toBeTruthy();
    fireEvent.click(screen.getByRole("button", { name: "Zurück" }));
    expect(useTour.getState().at).toBe("hello");
  });

  it("keeps the keyboard inside", async () => {
    show("uses");
    const dialog = await screen.findByRole("dialog");
    const onward = screen.getByRole("button", { name: "Weiter" });
    expect(document.activeElement).toBe(onward);
    fireEvent.keyDown(onward, { key: "Tab" });
    expect(dialog.contains(document.activeElement)).toBe(true);
    expect(document.activeElement?.getAttribute("aria-label")).toBe("Schritt 1 von 7: Hallo");
    fireEvent.keyDown(document.activeElement!, { key: "Tab", shiftKey: true });
    expect(document.activeElement).toBe(onward);
  });
});

describe("the steps", () => {
  it("greet with Windows' name and take another one", async () => {
    show();
    const field = (await screen.findByLabelText(/Wie soll ich dich nennen/)) as HTMLInputElement;
    await waitFor(() => expect(field.value).toBe("Luca Beispiel"));
    expect(useSettings.getState().displayName).toBe("");
    fireEvent.change(field, { target: { value: "Lu" } });
    expect(useSettings.getState().displayName).toBe("Lu");
    fireEvent.change(field, { target: { value: "" } });
    expect(field.value).toBe("");
  });

  it("let designs follow what the PC is for, worn by the window at once and by the rest on Übernehmen", async () => {
    show("uses");
    fireEvent.click(await screen.findByRole("checkbox", { name: "Zocken" }));
    expect(useSettings.getState().pcUses).toEqual(["games"]);
    act(() => useTour.getState().goTo("look"));
    const looks = within(await screen.findByRole("radiogroup", { name: "Looks" }));
    await waitFor(() => expect(looks.getAllByRole("radio").length).toBe(5));
    expect(looks.getAllByRole("radio").map((look) => look.getAttribute("aria-label")!.split(":")[0])).toEqual(["Wie jetzt", "Kiln", "Aurora", "Graphit", "NOVA 2.0"]);
    expect(looks.getByRole("radio", { name: /Wie jetzt/ }).getAttribute("aria-checked")).toBe("true");
    const before = useSettings.getState().accent;

    fireEvent.click(looks.getByRole("radio", { name: /Kiln/ }));
    const kiln = DESIGN_PRESETS.find((preset) => preset.id === "kiln")!.design;
    expect(useSettings.getState().accent).toEqual(kiln.window.accent);
    expect(calls("dock_configure")).toEqual([]);
    expect(calls("island_configure")).toEqual([]);
    expect(screen.getByRole("button", { name: "Nur dieses Fenster" })).toBeTruthy();

    // The way back is one click, too.
    fireEvent.click(looks.getByRole("radio", { name: /Wie jetzt/ }));
    expect(useSettings.getState().accent).toEqual(before);
    expect(screen.queryByRole("button", { name: "Übernehmen" })).toBeNull();

    fireEvent.click(looks.getByRole("radio", { name: /Kiln/ }));
    fireEvent.click(screen.getByRole("button", { name: "Übernehmen" }));
    await waitFor(() => expect(useTour.getState().at).toBe("pc"));
    expect(calls("island_configure")[0]?.[1]).toMatchObject({ prefs: { enabled: false } });
    expect(calls("dock_configure")[0]?.[1]).toMatchObject({ prefs: { enabled: false, look: { material: "black" } } });
  });

  it("takes a look that was only tried off again when the setup is skipped", async () => {
    show("look");
    const before = useSettings.getState().accent;
    fireEvent.click(await screen.findByRole("radio", { name: /^Graphit/ }));
    expect(useSettings.getState().accent).not.toEqual(before);
    fireEvent.click(screen.getByRole("button", { name: "Alles überspringen" }));
    expect(useSettings.getState()).toMatchObject({ accent: before, setupLook: null });
  });

  it("keep the way back when NOVA is closed while a look is only tried", async () => {
    const before = useSettings.getState().accent;
    show("look");
    fireEvent.click(await screen.findByRole("radio", { name: /^Graphit/ }));
    // NOVA starts again: what isn't in the settings is gone.
    cleanup();
    useTour.setState({ open: false, at: "hello", origin: null });
    act(() => useTour.getState().resume());
    renderWithQuery(<SetupCard />);
    fireEvent.click(await screen.findByRole("radio", { name: /^Wie jetzt/ }));
    expect(useSettings.getState().accent).toEqual(before);
  });

  it("keep a look chosen for this window alone, whatever comes after", async () => {
    show("look");
    fireEvent.click(await screen.findByRole("radio", { name: /^Graphit/ }));
    const graphit = useSettings.getState().accent;
    fireEvent.click(screen.getByRole("button", { name: "Nur dieses Fenster" }));
    fireEvent.click(await screen.findByRole("button", { name: "Alles überspringen" }));
    expect(useSettings.getState()).toMatchObject({ accent: graphit, setupLook: null });
  });

  it("say so when Island and dock don't take the look, and go on without them", async () => {
    pc.dock_configure = new Error("disk full");
    show("look");
    fireEvent.click(await screen.findByRole("radio", { name: /^Graphit/ }));
    fireEvent.click(screen.getByRole("button", { name: "Übernehmen" }));
    expect((await screen.findByRole("alert")).textContent).toContain("geh einfach weiter");
    expect(useTour.getState().at).toBe("look");
    fireEvent.click(screen.getByRole("button", { name: "Nur dieses Fenster" }));
    expect(useTour.getState().at).toBe("pc");
  });

  it("change nothing on the PC until a switch is turned on", async () => {
    show("pc");
    const dock = await screen.findByRole("switch", { name: "NOVA-Dock" });
    await waitFor(() => expect(dock.hasAttribute("disabled")).toBe(false));
    for (const name of ["NOVA-Dock", "Taskleiste aufräumen", "Island", "Uhr auf dem Desktop"]) expect(screen.getByRole("switch", { name }).getAttribute("aria-checked")).toBe("false");
    expect(screen.getByRole("switch", { name: "Widgets im Dock" }).hasAttribute("disabled")).toBe(true);
    for (const command of ["dock_configure", "island_configure", "windows_taskbar_set", "desktop_layer_switch", "dock_widgets_set"]) expect(calls(command)).toEqual([]);

    fireEvent.click(dock);
    await waitFor(() => expect(dock.getAttribute("aria-checked")).toBe("true"));
    expect(calls("dock_configure")).toHaveLength(1);
    expect(calls("dock_configure")[0]![1]).toMatchObject({ prefs: { enabled: true } });

    const widgets = screen.getByRole("switch", { name: "Widgets im Dock" });
    await waitFor(() => expect(widgets.hasAttribute("disabled")).toBe(false));
    fireEvent.click(widgets);
    await waitFor(() => expect((calls("dock_widgets_set")[0]?.[1] as { widgets: unknown[] }).widgets.length).toBeGreaterThan(0));

    fireEvent.click(screen.getByRole("switch", { name: "Island" }));
    await waitFor(() => expect(calls("island_configure")[0]?.[1]).toMatchObject({ prefs: { enabled: true } }));
    fireEvent.click(screen.getByRole("switch", { name: "Taskleiste aufräumen" }));
    await waitFor(() => expect(calls("windows_taskbar_set")[0]?.[1]).toEqual({ changes: [{ id: "search", value: "icon" }, { id: "taskView", value: false }] }));
    fireEvent.click(screen.getByRole("switch", { name: "Uhr auf dem Desktop" }));
    await waitFor(() => expect(calls("desktop_layer_switch")[0]?.[1]).toEqual({ enabled: true }));
    expect(calls("desktop_layer_arrange")[0]?.[1]).toMatchObject({ display: "main" });
  });

  it("say plainly when a switch doesn't work, and go on", async () => {
    pc.dock_configure = new Error("SHAppBarMessage 0x80004005");
    show("pc");
    const dock = await screen.findByRole("switch", { name: "NOVA-Dock" });
    await waitFor(() => expect(dock.hasAttribute("disabled")).toBe(false));
    fireEvent.click(dock);
    const alert = await screen.findByRole("alert");
    expect(alert.textContent).toContain("Das hat gerade nicht geklappt");
    expect(alert.textContent).not.toContain("0x");
    expect(dock.getAttribute("aria-checked")).toBe("false");
    fireEvent.click(screen.getByRole("button", { name: "Weiter" }));
    expect(useTour.getState().at).toBe("speak");
  });

  it("say it for the desktop and the taskbar too, beside their switch and nowhere else", async () => {
    pc.desktop_layer_switch = new Error("no WorkerW");
    pc.windows_taskbar_set = new Error("access denied");
    renderWithQuery(<Toaster />);
    show("pc");
    const clock = await screen.findByRole("switch", { name: "Uhr auf dem Desktop" });
    const tidy = screen.getByRole("switch", { name: "Taskleiste aufräumen" });
    await waitFor(() => expect([clock, tidy].some((element) => element.hasAttribute("disabled"))).toBe(false));
    fireEvent.click(clock);
    fireEvent.click(tidy);
    await waitFor(() => expect(screen.getAllByRole("alert")).toHaveLength(2));
    expect(clock.getAttribute("aria-checked")).toBe("false");
    expect(tidy.getAttribute("aria-checked")).toBe("false");
    // The shared code reports it as well: that waits under the bell.
    expect(useNotifications.getState().toasts.length).toBeGreaterThan(0);
    expect(document.body.textContent).not.toContain("WorkerW");
  });

  it("leave widgets alone that the user put in the dock", async () => {
    pc.dock_status = { ...DEFAULT_DOCK_PREFS, enabled: true, widgets: [{ id: "a", kind: "piano", size: "s", zone: "tail", index: 0, config: {} }] };
    show("pc");
    expect(await screen.findByText("Deine eigenen bleiben, wie sie sind.")).toBeTruthy();
    expect(screen.queryByRole("switch", { name: "Widgets im Dock" })).toBeNull();
  });

  it("load voice and hearing only on a click, and say how much it is", async () => {
    show("speak");
    const load = await screen.findByRole("button", { name: "Laden, 770 MB" });
    expect(calls("speech_prepare")).toEqual([]);
    fireEvent.click(load);
    await waitFor(() => expect(calls("speech_prepare")[0]?.[1]).toEqual({ what: "all" }));
    expect((await screen.findByRole("progressbar")).getAttribute("aria-valuenow")).toBe("0");
    expect(screen.getByRole("button", { name: "Weiter" }).hasAttribute("disabled")).toBe(false);
  });

  it("offer the download again when it failed", async () => {
    pc.speech_setup = { ...SPEECH, work: { state: "failed", message: "Keine Verbindung zum Internet." } };
    show("speak");
    expect((await screen.findByRole("alert")).textContent).toBe("Keine Verbindung zum Internet.");
    expect(screen.getByRole("button", { name: "Nochmal" })).toBeTruthy();
  });

  it("open the microphone only on a click, answer when called and close it on leaving", async () => {
    let hear: ((event: { payload: unknown }) => void) | undefined;
    vi.mocked(listen).mockImplementation(async (name, handler) => {
      if (name === ASSISTANT_EVENTS.wakeHeard) hear = handler as unknown as typeof hear;
      return () => {};
    });
    show("speak");
    const start = await screen.findByRole("button", { name: "Mikrofon ausprobieren" });
    await waitFor(() => expect(calls("wake_status").length).toBeGreaterThan(0));
    expect(calls("wake_test")).toEqual([]);
    expect(calls("wake_configure")).toEqual([]);

    fireEvent.click(start);
    expect(calls("wake_test")[0]?.[1]).toEqual({ on: true });
    expect(await screen.findByText("Sag: „Hey NOVA, wie spät ist es?“")).toBeTruthy();
    await waitFor(() => expect(hear).toBeDefined());
    act(() => hear!({ payload: { kind: "level", value: 0.25 } }));
    expect(screen.getByRole("meter", { name: "Mikrofon-Pegel" }).getAttribute("aria-valuenow")).toBe("0.5");
    expect(screen.getByText("Dein Mikrofon geht. Ich höre zu.")).toBeTruthy();
    act(() => hear!({ payload: { kind: "phrase", text: "hallo", confidence: "low", accepted: false } }));
    expect(screen.getByText(/Verstanden: „hallo“/)).toBeTruthy();
    act(() => hear!({ payload: { kind: "phrase", text: "Hey NOVA", confidence: "high", accepted: true } }));
    expect(await screen.findByText(/^Es ist \d\d:\d\d Uhr\.$/, {}, { timeout: 3000 })).toBeTruthy();
    expect(calls("wake_test").at(-1)?.[1]).toEqual({ on: false });

    fireEvent.click(screen.getByRole("button", { name: "Noch mal" }));
    await waitFor(() => expect(calls("wake_test").at(-1)?.[1]).toEqual({ on: true }));
    act(() => useTour.getState().goTo("ai"));
    await waitFor(() => expect(calls("wake_test").at(-1)?.[1]).toEqual({ on: false }));
  });

  it("are fine without a microphone", async () => {
    pc.wake_test = new Error("no device");
    show("speak");
    fireEvent.click(await screen.findByRole("button", { name: "Mikrofon ausprobieren" }));
    expect(await screen.findByText(/Ich komme gerade nicht an dein Mikrofon/)).toBeTruthy();
    fireEvent.click(screen.getByRole("button", { name: "Weiter" }));
    expect(useTour.getState().at).toBe("ai");
  });

  it("tell that the Island comes for answers while it is off, and leave it off", async () => {
    show("speak");
    const hey = await screen.findByRole("switch", { name: "Auf „Hey NOVA“ hören" });
    await waitFor(() => expect(hey.hasAttribute("disabled")).toBe(false));
    fireEvent.click(hey);
    await waitFor(() => expect(calls("wake_configure")[0]?.[1]).toMatchObject({ prefs: { phrase: true, clap: false } }));
    expect(await screen.findByText(/Deine Island ist aus: Sie kommt dann nur, solange ich zuhöre, antworte oder dich etwas frage/)).toBeTruthy();
    expect(calls("island_configure")).toEqual([]);
  });

  it("save a pasted AI key and forget it in the form", async () => {
    show("ai");
    expect(await screen.findByRole("button", { name: "Später" })).toBeTruthy();
    fireEvent.click(screen.getByRole("radio", { name: /OpenAI/ }));
    const input = (await screen.findByLabelText("Schlüssel für OpenAI")) as HTMLInputElement;
    expect(input.type).toBe("password");
    fireEvent.change(input, { target: { value: "  test-key  " } });
    fireEvent.click(screen.getByRole("button", { name: "Verbinden" }));
    await waitFor(() => expect(calls("ai_key_set")[0]?.[1]).toEqual({ provider: "openai", key: "test-key" }));
    await waitFor(() => expect(input.value).toBe(""));
  });

  it("end with three things, each leading there", async () => {
    useSettings.setState({ pcUses: ["study"] });
    act(() => {
      useTour.getState().start();
      useTour.setState({ at: "done", icons: true });
    });
    renderWithQuery(<SetupCard />);
    const list = within(await screen.findByRole("dialog")).getAllByRole("listitem").filter((item) => !item.closest("nav"));
    expect(list.map((item) => item.querySelector("span span span")?.textContent ?? "")).toHaveLength(3);
    expect(screen.getByRole("button", { name: /Erste Aufgabe anlegen/ })).toBeTruthy();
    fireEvent.click(screen.getByRole("button", { name: /Symbole als Glas/ }));
    expect(useTour.getState().open).toBe(false);
    expect(useUi.getState()).toMatchObject({ route: "design", designTab: "desktop" });
    expect(useSettings.getState().tourSeen).toBe(true);
  });
});
