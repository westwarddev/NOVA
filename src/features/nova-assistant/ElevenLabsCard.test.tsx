import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";

/** What the fake ElevenLabs account is like in each test. */
const fake = { tier: "starter" as string | null, tryFails: null as string | null };
const calls: { command: string; args?: unknown }[] = [];
vi.mock("@/lib/native", () => ({
  isDesktop: () => true,
  callNative: vi.fn(async (command: string, args?: unknown) => {
    calls.push({ command, args });
    switch (command) {
      case "online_voice_keys":
        return { gemini: false, elevenlabs: true };
      case "elevenlabs_voices_list":
        return [
          { id: "JBFqnCBsd6RMkjVDRZzb", name: "George", preview: "https://storage.googleapis.com/eleven-public-prod/george.mp3", category: "premade", gender: "male", accent: "british", description: "warm" },
          { id: "ela1", name: "Ela - Cheerful and Happy", preview: null, category: "professional", gender: "female" },
        ];
      case "elevenlabs_account":
        if (fake.tier === null) throw new Error("Deinem ElevenLabs-Schlüssel fehlt das Recht „User“ (Lesen), für den Guthaben-Balken. Gib es ihm in deinem ElevenLabs-Konto unter API-Keys.");
        return { tier: fake.tier, used: 1240, limit: 10000, resetsAt: 1799409600 };
      case "elevenlabs_library":
        return {
          hasMore: false,
          voices: [
            { ownerId: "o1", voiceId: "v1", name: "Lena", gender: "female", age: "young", accent: "standard", descriptive: "calm", useCase: "conversational", preview: "https://storage.googleapis.com/eleven-public-prod/lena-de.mp3", clonedBy: 5321, free: true, added: false },
            { ownerId: "o2", voiceId: "v2", name: "Nur für Abos", gender: "male", age: "old", accent: "standard", descriptive: "deep", useCase: "narrative_story", preview: null, clonedBy: 12, free: false, added: false },
          ],
        };
      case "elevenlabs_add_voice":
        return "v1-added";
      case "elevenlabs_try_voice":
        if (fake.tryFails) throw new Error(fake.tryFails);
        return new ArrayBuffer(8);
      default:
        return null;
    }
  }),
}));

const { accountLine, ElevenLabsCard, libraryDetail, needsPlan, word } = await import("./ElevenLabsCard");

const PREFS: import("./types").AgentPrefs = { provider: null, models: {}, effort: "medium", monthlyLimitUsd: null, speakReplies: false, voice: "nova:thorsten", speechRate: 1, speechVolume: 1, language: "de-DE", keepListening: true, autoMode: false, memory: true };
const LIBRARY_ON_FREE = "Stimmen aus der ElevenLabs-Bibliothek darf NOVA mit dem kostenlosen Konto nicht benutzen, nur anhören.";

function show(update = vi.fn()) {
  render(
    <QueryClientProvider client={new QueryClient({ defaultOptions: { queries: { retry: false } } })}>
      <ElevenLabsCard prefs={PREFS} update={update} playing={null} onListen={vi.fn()} />
    </QueryClientProvider>,
  );
  return update;
}

const take = (name: string) => screen.getByText(name).closest("li")!.querySelector<HTMLButtonElement>("button[data-records]");

describe("ElevenLabs in Settings", () => {
  beforeEach(() => {
    fake.tier = "starter";
    fake.tryFails = null;
    calls.length = 0;
  });

  it("says what a voice is like in German words", () => {
    expect(word("female")).toBe("Frau");
    expect(word("Calm")).toBe("ruhig");
    expect(word("unheard-of")).toBe("unheard-of");
    expect(libraryDetail({ gender: "female", age: "young", descriptive: "calm", accent: "standard", clonedBy: 5321 })).toBe("Frau · jung · ruhig · 5.321× genutzt");
    expect(accountLine({ tier: "free", used: 1240, limit: 10000, resetsAt: 1799409600 })).toBe("1.240 von 10.000 Credits genutzt, neu am 8. Januar");
    expect(needsPlan(new Error(LIBRARY_ON_FREE))).toBe(true);
    expect(needsPlan(new Error("Netzwerk weg"))).toBe(false);
  });

  it("shows the month's credits and lets the user pick how good the voice sounds", async () => {
    const update = show();
    expect(await screen.findByText(/1\.240 von 10\.000 Credits genutzt/)).toBeTruthy();
    expect(screen.getByRole("radio", { name: "Ausdrucksstark" }).getAttribute("aria-checked")).toBe("true");
    fireEvent.click(screen.getByRole("radio", { name: "Beste" }));
    expect(update).toHaveBeenCalledWith({ voiceQuality: "best" });
  });

  it("says which right the key lacks when it may not read the credits", async () => {
    fake.tier = null;
    show();
    expect(await screen.findByText(/fehlt das Recht „User“ \(Lesen\)/)).toBeTruthy();
  });

  it("takes a library voice on a paid account: into the account, a line said with it, then NOVA's voice", async () => {
    const update = show();
    expect(await screen.findByText("Lena")).toBeTruthy();
    expect(screen.getByText("Frau · jung · ruhig · 5.321× genutzt")).toBeTruthy();
    expect(calls.find((c) => c.command === "elevenlabs_library")?.args).toMatchObject({ gender: null, conversational: true, search: null, page: 0 });
    fireEvent.click(take("Lena")!);
    await waitFor(() => expect(update).toHaveBeenCalledWith({ voice: "online:elevenlabs:v1-added" }));
    expect(calls.find((c) => c.command === "elevenlabs_add_voice")?.args).toEqual({ ownerId: "o1", voiceId: "v1", name: "Lena" });
    expect(calls.find((c) => c.command === "elevenlabs_try_voice")?.args).toEqual({ voiceId: "v1-added" });
  });

  it("on a free account, library voices are only listened to, and paid-only ones are left out", async () => {
    fake.tier = "free";
    show();
    expect(await screen.findByText("Lena")).toBeTruthy();
    expect(screen.queryByText("Nur für Abos")).toBeNull();
    expect(take("Lena")).toBeNull();
    expect(screen.getByText(/erst ab dem Starter-Abo/)).toBeTruthy();
  });

  it("keeps the voice NOVA has when ElevenLabs refuses the one taken", async () => {
    fake.tier = null;
    fake.tryFails = LIBRARY_ON_FREE;
    const update = show();
    expect(await screen.findByText("Ela - Cheerful and Happy")).toBeTruthy();
    fireEvent.click(take("Ela - Cheerful and Happy")!);
    await waitFor(() => expect(calls.some((c) => c.command === "elevenlabs_try_voice")).toBe(true));
    // Now NOVA knows: library voices are for listening here.
    await waitFor(() => expect(take("Lena")).toBeNull());
    expect(update).not.toHaveBeenCalled();
  });

  it("lists the account's own voices with their free samples", async () => {
    show();
    // Until the account answers, NOVA offers two of ElevenLabs' own voices; then the account's, described.
    expect(await screen.findByText("Mann · warm · british")).toBeTruthy();
    expect(screen.getByText("George")).toBeTruthy();
  });
});
