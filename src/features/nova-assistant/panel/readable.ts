import { type IslandLinkSpot, safeLink, shownAddress } from "@/features/island/assistant";

/** Private characters that stand for something while the formatting is taken out. */
const LINK_OPEN = "\uE000";
const LINK_CLOSE = "\uE001";
const CODE = "\uE002";
/** Which link or piece of code it is: this plus its number. */
const NUMBER = 0xe100;
const MOST = 0x1000;
const PRIVATE = /[\uE000-\uF8FF]/g;

/** An address written out in the text is shown up to here; the rest is in its title. */
const LONGEST_ADDRESS = 56;

const numbered = (index: number) => String.fromCharCode(NUMBER + index);

/** A bare address is cut where a sentence goes on: "… auf https://nova.app/hilfe." */
function trimAddress(address: string): string {
  let url = address.replace(/[.,;:!?'"“”„…*_]+$/, "");
  // "(siehe https://…)": the bracket is the sentence's, unless the address opened one itself.
  while (url.endsWith(")") && !url.includes("(")) url = url.slice(0, -1).replace(/[.,;:!?'"“”…]+$/, "");
  return url;
}

function shortAddress(url: string): string {
  const shown = shownAddress(url);
  return shown.length > LONGEST_ADDRESS ? `${shown.slice(0, LONGEST_ADDRESS - 1)}…` : shown;
}

/** Words that look like an address themselves: the click must not lead somewhere else than they say. */
const looksLikeAddress = (label: string) => /^\s*(https?:\/\/|www\.)/i.test(label) || /^\s*[\w-]+(\.[\w-]+)*\.[a-z]{2,}(\/\S*)?\s*$/i.test(label);

/**
 * Markdown as the island shows it: plain words, lines that stay lines, and where the addresses
 * in them are. `streaming`: more is coming, so an address at the very end may not be whole yet.
 */
export function readable(markdown: string, streaming = false): { text: string; links: IslandLinkSpot[] } {
  const urls: string[] = [];
  const codes: string[] = [];
  const link = (label: string, address: string) => {
    const url = safeLink(address);
    if (!url || urls.length >= MOST) return label;
    urls.push(url);
    return `${LINK_OPEN}${numbered(urls.length - 1)}${looksLikeAddress(label) ? shortAddress(url) : label}${LINK_CLOSE}`;
  };
  const code = (text: string) => {
    if (codes.length >= MOST) return text;
    codes.push(text);
    return `${CODE}${numbered(codes.length - 1)}`;
  };

  const marked = markdown
    .replace(PRIVATE, "")
    // Code first: nothing in it is formatting. A block still coming in has no end yet.
    .replace(/^[^\S\n]*```[^\n]*\n([\s\S]*?)(?:\n?[^\S\n]*```[^\S\n]*$|$(?![\s\S]))/gm, (_, body: string) => `\n${code(body)}\n`)
    .replace(/```/g, "")
    .replace(/`([^`\n]*)`/g, (_, body: string) => code(body))
    .replace(/!\[[^\]]*\]\([^)]*\)/g, "")
    .replace(/\[([^\]]+)\]\(\s*<?((?:[^\s()<>]|\([^\s()<>]*\))+)>?(?:\s+"[^"]*")?\s*\)/g, (_, label: string, address: string) => link(label, address))
    .replace(/\[([^\]]+)\]\([^)]*\)/g, "$1")
    .replace(/<(https?:\/\/[^\s<>]+)>/gi, (whole, address: string) => (safeLink(address) ? link(address, address) : whole))
    .replace(/(^|[^\uE100-\uF8FF\w/])(https?:\/\/[^\s<>\uE000-\uF8FF]+)/gi, (whole: string, before: string, address: string, at: number, all: string) => {
      if (streaming && at + whole.length === all.length) return whole;
      const url = trimAddress(address);
      return safeLink(url) ? `${before}${link(url, url)}${address.slice(url.length)}` : whole;
    })
    .replace(/^[^\S\n]*(?:[-*_][^\S\n]*){3,}$/gm, "")
    .replace(/^[^\S\n]*\|?[^\S\n]*:?-{2,}:?[^\S\n]*(?:\|[^\S\n]*:?-{2,}:?[^\S\n]*)+\|?[^\S\n]*$/gm, "")
    .replace(/^\s{0,3}#{1,6}\s+/gm, "")
    .replace(/^\s{0,3}>\s?/gm, "")
    .replace(/^\s*[-*+]\s+/gm, "• ")
    .replace(/(\*\*|__)(.+?)\1/g, "$2")
    .replace(/\*(.+?)\*/g, "$1")
    .replace(/~~(.+?)~~/g, "$1")
    .replace(new RegExp(`${CODE}([\\uE100-\\uF8FF])`, "g"), (_, number: string) => codes[number.charCodeAt(0) - NUMBER] ?? "")
    .replace(/[^\S\n]+/g, " ")
    .replace(/ ?\n[ \n]*/g, "\n")
    .trim();

  const links: IslandLinkSpot[] = [];
  let text = "";
  let open: { start: number; url: string } | null = null;
  for (let index = 0; index < marked.length; index++) {
    const char = marked[index]!;
    if (char === LINK_OPEN) {
      open = { start: text.length, url: urls[marked.charCodeAt(++index) - NUMBER] ?? "" };
    } else if (char === LINK_CLOSE) {
      if (open?.url && text.length > open.start) links.push({ start: open.start, end: text.length, url: open.url });
      open = null;
    } else text += char;
  }
  return { text, links };
}
