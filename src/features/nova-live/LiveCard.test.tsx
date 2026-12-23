import { render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { beforeEach, describe, expect, it, vi } from "vitest";
import * as native from "@/lib/native";
import { LIVE_OFF, useLive } from "./live";
import { LiveCard } from "./LiveCard";

vi.mock("@tauri-apps/api/event", () => ({ listen: vi.fn(async () => () => {}) }));
vi.mock("@/lib/native", () => ({ callNative: vi.fn(), isDesktop: () => true }));

const callNative = vi.mocked(native.callNative);
const { level: _level, ...OFF } = LIVE_OFF;

beforeEach(() => {
  callNative.mockReset();
  useLive.setState({ view: OFF, level: 0, didAt: null });
});

describe("Settings → NOVA Live", () => {
  it("explains Live, how it starts, what to say, and what NOVA still asks first", async () => {
    callNative.mockResolvedValue(LIVE_OFF);
    render(<LiveCard />);
    expect(screen.getByText("NOVA hört dauerhaft zu und macht sofort, was du sagst, ohne zu antworten.")).toBeInTheDocument();
    expect(screen.getByText(/„Hey NOVA, live“/)).toBeInTheDocument();
    const examples = screen.getByRole("list", { name: "Was du in Live sagen kannst" });
    expect(examples).toHaveTextContent("„Öffne Pinterest“");
    expect(examples).toHaveTextContent("„Öffne Paint und mal ein Haus“");
    expect(examples).toHaveTextContent("„Zeig Nummern“, dann „Zwölf“");
    expect(examples).toHaveTextContent("„Stopp“ hält an, was gerade läuft");
    expect(examples).toHaveTextContent("„Live beenden“ macht NOVA Live aus");
    expect(screen.getByText("Im Live-Modus fragt NOVA nicht nach. Maus und Tastatur benutzt sie frei, auch auf Webseiten, und der Mauszeiger wird so lange zu ihrem eigenen. Klickst du dabei selbst, tippst oder drückst Esc, hört sie sofort auf. Gelöschtes landet im Papierkorb. Mails, Bilder für Discord und PowerShell-Befehle zeigt sie dir trotzdem vorher.")).toBeInTheDocument();
    await waitFor(() => expect(callNative).toHaveBeenCalledWith("nova_live_status"));
  });

  it("starts and ends Live, and its button follows what Rust says", async () => {
    const user = userEvent.setup();
    callNative.mockImplementation(async (command: string) => {
      if (command === "nova_live_start") return { ...LIVE_OFF, on: true, phase: "listening", since: 1 };
      return LIVE_OFF;
    });
    render(<LiveCard />);
    await user.click(screen.getByRole("button", { name: "Starten" }));
    expect(callNative).toHaveBeenCalledWith("nova_live_start");
    const stop = await screen.findByRole("button", { name: "Beenden" });
    expect(screen.getByRole("status")).toHaveTextContent("Live läuft");
    await user.click(stop);
    expect(callNative).toHaveBeenCalledWith("nova_live_stop");
    expect(await screen.findByRole("button", { name: "Starten" })).toBeEnabled();
  });

  it("says why Live couldn't start", async () => {
    const user = userEvent.setup();
    callNative.mockImplementation(async (command: string) => {
      if (command === "nova_live_start") throw new Error("Für NOVA Live fehlt das Offline-Gehör.");
      return LIVE_OFF;
    });
    render(<LiveCard />);
    await user.click(screen.getByRole("button", { name: "Starten" }));
    expect(await screen.findByRole("alert")).toHaveTextContent("Für NOVA Live fehlt das Offline-Gehör.");
    expect(screen.getByRole("button", { name: "Starten" })).toBeEnabled();
  });

  it("says why Live ended by itself", async () => {
    const ended = "Zehn Minuten war es still, darum habe ich NOVA Live beendet.";
    callNative.mockResolvedValue({ ...LIVE_OFF, did: ended });
    render(<LiveCard />);
    expect(await screen.findByText(ended)).toBeInTheDocument();
  });

  it("writes a log for finding faults only once it is switched on, and shows where it is", async () => {
    const user = userEvent.setup();
    callNative.mockImplementation(async (command: string, args?: unknown) => (command === "fault_log_status" ? false : command === "fault_log_set" ? (args as { on: boolean }).on : LIVE_OFF));
    render(<LiveCard />);
    const log = screen.getByRole("switch", { name: "Protokoll für die Fehlersuche" });
    await waitFor(() => expect(log).toBeEnabled());
    expect(log).not.toBeChecked();
    expect(screen.queryByRole("button", { name: "Datei zeigen" })).toBeNull();
    await user.click(log);
    expect(callNative).toHaveBeenCalledWith("fault_log_set", { on: true });
    callNative.mockRejectedValueOnce("Es steht noch nichts im Protokoll.");
    await user.click(await screen.findByRole("button", { name: "Datei zeigen" }));
    expect(callNative).toHaveBeenCalledWith("fault_log_show");
    expect(await screen.findByRole("alert")).toHaveTextContent("Es steht noch nichts im Protokoll.");
  });
});
