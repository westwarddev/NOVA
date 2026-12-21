import { ChevronDown } from "lucide-react";
import { useState } from "react";
import { cn } from "@/lib/cn";
import type { Block, Link, Span } from "./api";
import { isMailto, linkWarning } from "./words";

interface MailTextProps {
  blocks: Block[];
  links: Link[];
  quotedFrom: number | null;
  onLink: (index: number) => void;
}

/**
 * A mail's text. Rust took the HTML apart and hands over blocks and words only: nothing here
 * can run, load a picture or look like a part of NOVA. Behind every link stands where it
 * really leads.
 */
export function MailText({ blocks, links, quotedFrom, onLink }: MailTextProps) {
  const [more, setMore] = useState(false);
  const own = quotedFrom === null ? blocks : blocks.slice(0, quotedFrom);
  const quoted = quotedFrom === null ? [] : blocks.slice(quotedFrom);
  return (
    <div className="max-w-[680px] space-y-3 text-[14px] leading-[1.65] wrap-anywhere text-fg/95 select-text">
      <Blocks blocks={own} links={links} onLink={onLink} />
      {quoted.length > 0 && (
        <>
          <button
            type="button"
            aria-expanded={more}
            onClick={() => setMore(!more)}
            className="flex items-center gap-1.5 rounded-full border border-line bg-white/[0.03] py-1 pr-3 pl-2 text-[12.5px] text-fg-muted transition-colors select-none hover:bg-white/[0.07] hover:text-fg"
          >
            <ChevronDown size={14} aria-hidden className={cn("transition-transform duration-200", !more && "-rotate-90")} />
            {more ? "Frühere Mails ausblenden" : "Frühere Mails anzeigen"}
          </button>
          {more && (
            <div className="space-y-3 border-l-2 border-line pl-4 text-fg-muted">
              <Blocks blocks={quoted} links={links} onLink={onLink} />
            </div>
          )}
        </>
      )}
    </div>
  );
}

function Blocks({ blocks, links, onLink }: { blocks: Block[]; links: Link[]; onLink: (index: number) => void }) {
  return blocks.map((block, index) => {
    const key = index;
    switch (block.t) {
      case "hr":
        return <hr key={key} className="border-line" />;
      case "quote":
        return (
          <blockquote key={key} className="space-y-3 border-l-2 border-line pl-4 text-fg-muted">
            <Blocks blocks={block.b} links={links} onLink={onLink} />
          </blockquote>
        );
      case "li":
        return (
          <div key={key} className="flex gap-2.5 [&+&]:mt-1.5" style={{ paddingLeft: Math.min(block.depth, 6) * 18 }}>
            <span className="shrink-0 text-fg-subtle tabular-nums">{block.mark}</span>
            <p className="min-w-0 whitespace-pre-wrap">
              <Spans spans={block.s} links={links} onLink={onLink} />
            </p>
          </div>
        );
      case "h":
        return (
          // Not a heading of the page: it is the sender's, and only looks like one.
          <p key={key} className="pt-1.5 text-[16px] leading-snug font-semibold whitespace-pre-wrap text-fg">
            <Spans spans={block.s} links={links} onLink={onLink} />
          </p>
        );
      case "p":
        return (
          <p key={key} className="whitespace-pre-wrap">
            <Spans spans={block.s} links={links} onLink={onLink} />
          </p>
        );
    }
  });
}

/** Neighbouring words of one link belong together, so its host is said once, at its end. */
function Spans({ spans, links, onLink }: { spans: Span[]; links: Link[]; onLink: (index: number) => void }) {
  return spans.map((span, index) => {
    const text = <span className={cn(span.b && "font-semibold", span.i && "italic")}>{span.x}</span>;
    const key = index;
    const link = span.a === undefined ? undefined : links[span.a];
    if (!link || span.a === undefined) return <span key={key}>{text}</span>;
    const at = span.a;
    const ends = spans[index + 1]?.a !== at;
    const warning = linkWarning(link);
    const saysItself = isMailto(link) || span.x.toLowerCase().includes(link.host.toLowerCase());
    return (
      <span key={key}>
        <button
          type="button"
          onClick={() => onLink(at)}
          title={link.url}
          className={cn("inline text-left underline decoration-1 underline-offset-[3px] transition-colors select-text", warning ? "text-warning decoration-warning/50 hover:decoration-warning" : "text-accent-text decoration-accent/40 hover:decoration-accent")}
        >
          {text}
        </button>
        {ends && (!saysItself || warning) && <span className={cn("ml-1 text-[11.5px]", warning ? "text-warning" : "text-fg-subtle")}>({link.host})</span>}
      </span>
    );
  });
}
