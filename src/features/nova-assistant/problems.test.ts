import { describe, expect, it } from "vitest";
import { aiProblem, loadHearingFix, roundSize, voiceProblem } from "./problems";

describe("what NOVA says when something went wrong", () => {
  it.each([
    // What Rust and the providers really say, and what the user needs to know.
    ["Dafür brauche ich ein KI-Modell. Verbinde eins in den Einstellungen.", /Verbinde sie einmal/, "openNova"],
    ["Your API key was rejected by Anthropic", /Schlüssel wird nicht angenommen/, "openNova"],
    ["Dein Monatslimit für NOVA AI ist erreicht: 5,00 $ (geschätzt). Höher stellen kannst du es unter Einstellungen → Modell & Stimme.", /Du kannst es in den Einstellungen erhöhen/, "openNova"],
    ["Der API-Schlüssel wurde abgelehnt: invalid x-api-key", /Schlüssel wird nicht angenommen/, "openNova"],
    ["NOVA arbeitet noch an deiner letzten Bitte.", /noch beim letzten Auftrag/, undefined],
    ["Zu viele Anfragen: Number of request tokens has exceeded your rate limit", /zu viele Anfragen/, undefined],
    ["Keine Verbindung. Bist du online?", /Ich erreiche die KI/, undefined],
    ["Das hat zu lange gedauert", /zu lange gebraucht/, undefined],
    ["Die KI möchte dabei nicht helfen (cyber). Frag es anders.", /Dabei kann ich dir nicht helfen/, undefined],
    ["Die Antwort wurde zu lang und bricht hier ab. Bitte NOVA, weiterzumachen.", /weniger auf einmal/, undefined],
    ["Das waren zu viele Schritte auf einmal. Teil es in kleinere Aufgaben.", /kleinere Aufgaben/, undefined],
    ["Eine Nachricht darf höchstens 20000 Zeichen haben.", /zu viel für eine Nachricht/, undefined],
    ["You exceeded your current quota. Please retry in 21.4s.", /zu viele Anfragen/, undefined],
    ["Zu viele Anfragen: Rate limit reached for gpt-x in organization org-1 on tokens per min (TPM): Limit 30000, Used 29000. Please try again in 5.2s. You can increase your rate limit by adding a payment method at https://platform.openai.com/account/billing.", /zu viele Anfragen/, undefined],
    ["Your credit balance is too low to access the API", /Guthaben/, "openNova"],
    ["HTTP 429 Too Many Requests", /zu viele Anfragen/, undefined],
    ["Couldn't connect to OpenAI: dns error", /Bist du online/, undefined],
    ["The request timed out", /zu lange gebraucht/, undefined],
    ['HTTP 529: {"type":"overloaded_error"}', /überlastet/, undefined],
    ["models/gemini-1.0 is not found for API version v1beta", /wähl|Wähl/, "openNova"],
    ["prompt is too long: 210000 tokens", /Gespräch ist zu lang/, "newChat"],
    ["The input token count (1100000) exceeds the maximum number of tokens allowed (1048576).", /Gespräch ist zu lang/, "newChat"],
    ["The server had an error while processing your request. Sorry about that! (HTTP 500)", /überlastet/, undefined],
  ])("%s", (raw, says, fix) => {
    const { message, fixes } = aiProblem(raw);
    expect(message).toMatch(says);
    expect(fixes[0]?.command.kind).toBe(fix);
  });

  it("never passes on a code or English it doesn't know, and keeps a German sentence", () => {
    for (const raw of ["", "0x80045509", "panicked at src/main.rs:12", "Der Dienst sagt: HTTP 418 {}", "Something odd"]) expect(aiProblem(raw).message).toBe("Das hat gerade nicht geklappt. Versuch es noch mal.");
    expect(aiProblem("Der Papierkorb ist gerade nicht erreichbar.").message).toBe("Der Papierkorb ist gerade nicht erreichbar.");
  });

  it("offers the download first, with a size that can be read at a glance", () => {
    expect(roundSize(677 * 1024 ** 2)).toBe("680 MB");
    expect(roundSize(1.24 * 1024 ** 3)).toBe("1,2 GB");
    expect(roundSize(0.3 * 1024 ** 2)).toBe("1 MB");
    expect(voiceProblem({ error: null, errorSettings: "sound", offlineBytes: 5 })).toBeNull();
    const problem = voiceProblem({ error: "Ich höre nichts.", errorSettings: "privacy-speech", offlineBytes: 677 * 1024 ** 2 })!;
    expect(problem.fixes[0]).toEqual(loadHearingFix(677 * 1024 ** 2));
    expect(problem.fixes[1]?.command).toEqual({ kind: "settings", page: "privacy-speech" });
  });
});
