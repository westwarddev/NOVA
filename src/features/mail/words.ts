import type { Kind, Link, Person, Place, Server, Tone } from "./api";

export const PLACES: Record<Place | "drafts", string> = {
  inbox: "Posteingang",
  drafts: "Entwürfe",
  sent: "Gesendet",
  archive: "Archiv",
  trash: "Papierkorb",
};

export const KINDS: Record<Kind, string> = { gmail: "Gmail", proton: "Proton Mail", other: "Anderes Postfach" };

export const TONES: { value: Tone; label: string }[] = [
  { value: "mine", label: "Wie ich sonst" },
  { value: "casual", label: "Locker" },
  { value: "neutral", label: "Neutral" },
  { value: "formal", label: "Förmlich" },
];

const day = (date: Date) => new Date(date.getFullYear(), date.getMonth(), date.getDate()).getTime();

/** When a mail came, as short as it can be said: "09:41", "Gestern", "Mo.", "12. Jan.", "12.01.24". */
export function shortDate(at: number, now = new Date()): string {
  if (!at) return "";
  const date = new Date(at);
  const days = Math.round((day(now) - day(date)) / 86_400_000);
  if (days <= 0) return date.toLocaleTimeString("de-DE", { hour: "2-digit", minute: "2-digit" });
  if (days === 1) return "Gestern";
  if (days < 7) return date.toLocaleDateString("de-DE", { weekday: "short" }).replace(/\.?$/, ".");
  if (date.getFullYear() === now.getFullYear()) return date.toLocaleDateString("de-DE", { day: "numeric", month: "short" });
  return date.toLocaleDateString("de-DE", { day: "2-digit", month: "2-digit", year: "2-digit" });
}

/** The same in full, above the mail. */
export function longDate(at: number): string {
  return at ? new Date(at).toLocaleString("de-DE", { weekday: "long", day: "numeric", month: "long", year: "numeric", hour: "2-digit", minute: "2-digit" }) : "";
}

export const called = (person: Person) => person.name || person.address || "Unbekannt";

/** One or two letters for the round picture beside a mail. */
export function initials(person: Person): string {
  const words = called(person)
    .replace(/@.*/, "")
    .split(/[\s._-]+/)
    .map((word) => [...word].find((letter) => /[\p{L}\p{N}]/u.test(letter)))
    .filter((letter) => letter !== undefined);
  const first = words[0] ?? "?";
  const last = words.length > 1 ? words.at(-1)! : "";
  return (first + last).toLocaleUpperCase("de-DE");
}

/** The same person always gets the same colour. */
export function hueOf(person: Person): number {
  let sum = 7;
  for (const letter of person.address.toLowerCase()) sum = (sum * 31 + letter.codePointAt(0)!) % 360;
  return sum;
}

/** What is odd about where a link leads, in a few words; null: nothing. */
export function linkWarning(link: Link): string | null {
  switch (link.odd) {
    case "elsewhere":
      return "führt woandershin, als er sagt";
    case "number":
      return "führt zu einer Nummer statt zu einem Namen";
    case "letters":
      return "benutzt Buchstaben, die nur so aussehen wie andere";
    case "open":
      return "ist nicht verschlüsselt";
    case undefined:
      return null;
  }
}

export const isMailto = (link: Link) => link.url.startsWith("mailto:");

/** Gmail shows its app passwords in four groups of four letters. */
export function groupAppPassword(typed: string): string {
  const letters = typed.toLowerCase().replace(/[^a-z]/g, "").slice(0, 16);
  return letters.replace(/(.{4})(?=.)/g, "$1 ");
}

export const isAppPassword = (typed: string) => typed.replace(/[^a-z]/gi, "").length === 16;

export const looksLikeAddress = (text: string) => /^[^\s@]+@[^\s@]+\.[^\s@]+$/.test(text.trim());

const tls = (host: string, port: number): Server => ({ host, port, security: port === 587 ? "starttls" : "tls" });

/** The servers most providers have, from the address; the user can change them. */
export function guessServers(address: string): { imap: Server; smtp: Server } {
  const host = address.split("@")[1]?.trim().toLowerCase() ?? "";
  const known: Record<string, [string, string, number?]> = {
    "gmx.de": ["imap.gmx.net", "mail.gmx.net"],
    "gmx.net": ["imap.gmx.net", "mail.gmx.net"],
    "gmx.at": ["imap.gmx.net", "mail.gmx.net"],
    "web.de": ["imap.web.de", "smtp.web.de"],
    "t-online.de": ["secureimap.t-online.de", "securesmtp.t-online.de"],
    "icloud.com": ["imap.mail.me.com", "smtp.mail.me.com", 587],
    "me.com": ["imap.mail.me.com", "smtp.mail.me.com", 587],
    "posteo.de": ["posteo.de", "posteo.de"],
    "mailbox.org": ["imap.mailbox.org", "smtp.mailbox.org"],
  };
  const [imap, smtp, port = 465] = known[host] ?? (host.includes(".") ? [`imap.${host}`, `smtp.${host}`] : ["", ""]);
  return { imap: tls(imap, 993), smtp: tls(smtp, port) };
}
