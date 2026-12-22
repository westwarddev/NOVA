import type { IslandFix } from "@/features/island/assistant";
import type { VoiceSettingsPage } from "./voice";

/** What the island says when something went wrong: one sentence, and buttons that help. */
export interface Problem {
  message: string;
  fixes: IslandFix[];
}

const AI_SETTINGS: IslandFix = { label: "KI-Einstellungen", command: { kind: "openNova", section: "ai" } };

/**
 * NOVA AI's errors by what they mean for the user, first match wins. The left side is what
 * Rust (German) and the providers (English, sometimes with codes) say, the right side what NOVA says.
 */
const AI_PROBLEMS: readonly [RegExp, string, readonly IslandFix[]][] = [
  [/brauche ich ein KI-Modell|need an AI model|Trag erst deinen API-Schlüssel/i, "Dafür brauche ich eine KI. Verbinde sie einmal, dann antworte ich dir auf alles.", [{ label: "KI verbinden", command: { kind: "openNova", section: "ai" } }]],
  [/Monatslimit für NOVA AI|monthly NOVA AI limit/i, "Dein Monatslimit für die KI ist erreicht. Du kannst es in den Einstellungen erhöhen.", [{ label: "Limit ändern", command: { kind: "openNova", section: "assistant-brain" } }]],
  [/API-Schlüssel wurde abgelehnt|gültigen API-Schlüssel|API key was rejected|invalid.{0,12}api.?key|authentication_error|permission_error/i, "Dein KI-Schlüssel wird nicht angenommen. Schau ihn dir kurz in den Einstellungen an.", [AI_SETTINGS]],
  [/noch an deiner letzten Bitte|still working on your last request/i, "Einen Moment, ich bin noch beim letzten Auftrag. Versuch es gleich noch mal.", []],
  // A free plan's limit per minute also calls itself "quota" or names the billing page, and says when to come back.
  [/retry in|try again in|per.?min|requests per/i, "Das waren gerade zu viele Anfragen. Warte einen Moment und versuch es noch mal.", []],
  [/credit balance|insufficient|billing|quota/i, "Dein Guthaben bei der KI ist aufgebraucht. Lade es auf oder nimm eine andere KI.", [AI_SETTINGS]],
  [/Zu viele Anfragen|Rate limited|too many requests|HTTP 429/i, "Das waren gerade zu viele Anfragen. Warte einen Moment und versuch es noch mal.", []],
  [/zu lange gedauert|timed out|timeout/i, "Die KI hat zu lange gebraucht. Versuch es noch mal.", []],
  [/Keine Verbindung|Netzwerkfehler|Couldn't connect|Network error|dns|connection/i, "Ich erreiche die KI gerade nicht. Bist du online?", []],
  [/overloaded|high demand|unavailable|HTTP 5\d\d|internal (server )?error/i, "Die KI ist gerade überlastet. Versuch es in einer Minute noch mal.", []],
  [/möchte dabei nicht helfen|diese Bitte blockiert|declined this request|blocked this request/i, "Dabei kann ich dir nicht helfen. Frag mich gern etwas anderes.", []],
  [/prompt is too long|context.{0,20}(length|window|limit)|maximum context|input token count|request exceeds the maximum/i, "Unser Gespräch ist zu lang geworden. Fang ein neues an, dann geht es weiter.", [{ label: "Neues Gespräch", command: { kind: "newChat" } }]],
  [/Antwort (brach ab|wurde zu lang)|cut off|length limit/i, "Die Antwort wurde zu lang. Frag mich nach weniger auf einmal.", []],
  [/zu viele Schritte|too many steps/i, "Das waren zu viele Schritte auf einmal. Teil es in kleinere Aufgaben.", []],
  [/darf höchstens \d+ Zeichen|braucht 1 bis|can be up to|must be 1/i, "Das ist zu viel für eine Nachricht. Kürz es ein bisschen.", []],
  [/model.{0,80}(not found|not exist|not supported|not available|deprecated)|not_found_error|valid model|HTTP 404/i, "Diese KI gibt es so nicht mehr. Wähl in den Einstellungen eine andere.", [AI_SETTINGS]],
  [/mittendrin aufgehört|etwas Unerwartetes|hat nichts geantwortet|ended the reply early|Unexpected response|empty response/i, "Die KI hat mittendrin aufgehört. Versuch es noch mal.", []],
];

const SOMETHING: Problem = { message: "Das hat gerade nicht geklappt. Versuch es noch mal.", fixes: [] };

/** Already a German sentence for the user, without a code in it. */
function isPlainGerman(text: string): boolean {
  return /[äöüß]|\b(ich|nicht|ist|das|die|der|dein|noch|bitte)\b/i.test(text) && !/0x|HTTP|[{}[\]]|https?:/.test(text) && text.length <= 170;
}

/** What to say about an error of NOVA AI: never a code, never English, always the next step. */
export function aiProblem(raw: string): Problem {
  const text = raw.trim();
  for (const [pattern, message, fixes] of AI_PROBLEMS) if (pattern.test(text)) return { message, fixes: [...fixes] };
  return text && isPlainGerman(text) ? { message: text, fixes: [] } : { ...SOMETHING };
}

/** "680 MB", "1,2 GB": a download's size, rounded to what matters before starting it. */
export function roundSize(bytes: number): string {
  const mb = bytes / 1024 ** 2;
  if (mb >= 1000) return `${(mb / 1024).toFixed(1).replace(".", ",")} GB`;
  return `${mb >= 100 ? Math.round(mb / 10) * 10 : Math.max(1, Math.round(mb))} MB`;
}

export function loadHearingFix(bytes: number): IslandFix {
  return { label: `Offline-Gehör laden, ${roundSize(bytes)}`, command: { kind: "loadHearing" } };
}

export function settingsFix(page: VoiceSettingsPage): IslandFix {
  return { label: "Windows-Einstellung öffnen", command: { kind: "settings", page } };
}

/** A problem with listening: the sentence comes from Rust (voice.rs `Trouble`), the buttons from what it offers. */
export function voiceProblem(voice: { error: string | null; errorSettings: VoiceSettingsPage | null; offlineBytes: number | null }): Problem | null {
  if (!voice.error) return null;
  const fixes: IslandFix[] = [];
  if (voice.offlineBytes) fixes.push(loadHearingFix(voice.offlineBytes));
  if (voice.errorSettings) fixes.push(settingsFix(voice.errorSettings));
  return { message: voice.error, fixes };
}
