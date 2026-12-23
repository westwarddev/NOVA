// NOVA's views in the opened island (2.0): what NOVA hears, thinks, says and asks, and
// what the user can do about it. Text from the engine only ever goes in as text. Nothing
// here talks to Rust or the engine directly: every action goes through IslandActions.

import { ArrowUp, Check, ChevronUp, CloudSun, Copy, FileText, FolderSearch, Globe, Keyboard, Mic, MonitorPlay, Paperclip, Power, RotateCcw, ScanEye, Square, Timer, TriangleAlert, X } from "lucide-react";
import { type CSSProperties, type FocusEvent, Fragment, type FormEvent, type KeyboardEvent, type MouseEvent, type ReactNode, useEffect, useMemo, useRef, useState } from "react";
import type { AssistantState, AttachmentView } from "@/features/nova-assistant/types";
import { type IslandAssistant, type IslandLinkSpot, type IslandResult, shownAddress } from "./assistant";
import { useNow } from "./hooks";
import { Orb, useIslandActions } from "./modules";
import { bytesDe, heardTail, type NovaView, PROBLEM_WITHOUT_WORDS, problemLines, problemTitle, replyBox, shownText, speechProgress, useSpeechClock, weatherWords, wholeText, type Word, wordsOf } from "./nova";
import { clock } from "./priority";

const THINKING: Partial<Record<AssistantState, string>> = {
  activating: "Ja?",
  processing: "Versteht …",
  thinking: "Denkt nach …",
  searching: "Sucht …",
  analyzingScreen: "Schaut auf deinen Bildschirm …",
  executing: "Arbeitet daran …",
};

/** Keeps a click on a control from opening or closing the island. */
function quiet(handler: () => void) {
  return (event: MouseEvent) => {
    event.stopPropagation();
    handler();
  };
}

function Tool({ label, onPress, children, tone }: { label: string; onPress: () => void; children: ReactNode; tone?: "accent" }) {
  return (
    <button type="button" className="nova-tool" data-tone={tone} aria-label={label} title={label} onClick={quiet(onPress)}>
      {children}
    </button>
  );
}

const NO_LINKS: readonly IslandLinkSpot[] = [];

/**
 * Text as words: new ones come out of a soft blur, and while NOVA speaks the ones not yet
 * said wait dimmed. `caret`: more is coming; it breathes after the last word, on its line.
 * Words of an address open it; `onAddress` hears which one the pointer or the keyboard is on.
 */
function Words({ text, links = NO_LINKS, caret = false, onAddress }: { text: string; links?: readonly IslandLinkSpot[]; caret?: boolean; onAddress?: (url: string | null) => void }) {
  const words = useMemo(() => wordsOf(text, links), [text, links]);
  const gap = (word: Word) => (word.gap === "line" ? <br /> : word.gap === "space" ? " " : null);
  const shown = (word: Word, index: number) => (
    <span className="nova-word" style={{ "--at": word.at.toFixed(4) } as CSSProperties}>
      {word.text}
      {index === words.length - 1 && caret && <i className="nova-caret" aria-hidden />}
    </span>
  );
  const parts: ReactNode[] = [];
  for (let index = 0; index < words.length; index++) {
    const word = words[index]!;
    if (!word.link || !onAddress) {
      parts.push(
        <Fragment key={index}>
          {gap(word)}
          {shown(word, index)}
        </Fragment>,
      );
      continue;
    }
    // All words of one address are one thing to press.
    const first = index;
    const inside: ReactNode[] = [];
    while (words[index]?.link === word.link) {
      inside.push(
        <Fragment key={index}>
          {index > first && gap(words[index]!)}
          {shown(words[index]!, index)}
        </Fragment>,
      );
      index++;
    }
    index--;
    parts.push(
      <Fragment key={first}>
        {gap(word)}
        <Address url={word.link.url} onAddress={onAddress}>
          {inside}
        </Address>
      </Fragment>,
    );
  }
  return <>{parts}</>;
}

/** An address in the reply. Not an `<a>`: the island's own page must never go anywhere, whatever is dragged or pressed. */
function Address({ url, onAddress, children }: { url: string; onAddress: (url: string | null) => void; children: ReactNode }) {
  const actions = useIslandActions();
  const open = () => actions.command({ kind: "openLink", url });
  return (
    <span
      role="link"
      tabIndex={0}
      className="nova-link"
      title={url}
      onClick={quiet(open)}
      onKeyDown={(event) => {
        if (event.key !== "Enter") return;
        event.preventDefault();
        event.stopPropagation();
        open();
      }}
      onPointerEnter={() => onAddress(url)}
      onPointerLeave={() => onAddress(null)}
      onFocus={() => onAddress(url)}
      onBlur={() => onAddress(null)}
    >
      {children}
    </span>
  );
}

/** Copies something and says so for a moment. */
function useCopied(copy: () => Promise<unknown>): { said: "copied" | "failed" | null; run: () => void } {
  const [said, setSaid] = useState<"copied" | "failed" | null>(null);
  useEffect(() => {
    if (!said) return;
    const timer = setTimeout(() => setSaid(null), 1800);
    return () => clearTimeout(timer);
  }, [said]);
  return {
    said,
    run: () =>
      void copy().then(
        () => setSaid("copied"),
        () => setSaid("failed"),
      ),
  };
}

/** A long reply scrolls along with what NOVA is saying, until the user scrolls by hand. */
function useFollowSpeech(nova: IslandAssistant, box: { current: HTMLElement | null }, scrolls: boolean) {
  const speech = useRef(nova.speech);
  speech.current = nova.speech;
  const byHand = useRef(false);
  const speaking = nova.speech !== null;
  useEffect(() => {
    if (!speaking || !scrolls) return;
    byHand.current = false;
    const timer = setInterval(() => {
      const element = box.current;
      const share = speechProgress(speech.current, Date.now())?.share;
      if (!element || share == null || byHand.current) return;
      // The line being said stays a little above the middle.
      element.scrollTo?.({ top: Math.max(0, share * element.scrollHeight - element.clientHeight * 0.45), behavior: "smooth" });
    }, 500);
    return () => clearInterval(timer);
  }, [speaking, scrolls, box]);
  return () => {
    byHand.current = true;
  };
}

function Listening({ nova, onTyping }: { nova: IslandAssistant; onTyping: (typing: boolean) => void }) {
  const actions = useIslandActions();
  const heard = nova.heard.trim();
  // Called, and the microphone isn't open yet: NOVA greets, or its hearing is being loaded.
  const opening = nova.state === "activating";
  const line = nova.line?.trim();
  return (
    <div className="nova nova--side" data-view="listening">
      <Orb state={!opening ? "listening" : line ? "speaking" : "activating"} size={46} />
      <div className="nova-stack">
        <span className="nova-label">{line || (opening ? "Ja?" : "Ich höre zu")}</span>
        <p className="nova-heard" aria-live="polite">
          {heard ? (
            <Words text={heardTail(heard)} />
          ) : opening ? (
            <span className="nova-placeholder nova-late">Gleich geht’s los …</span>
          ) : (
            <span className="nova-placeholder nova-ready">Sag einfach, was du brauchst …</span>
          )}
        </p>
      </div>
      <div className="nova-tools" data-drop>
        <Tool
          label="Lieber tippen"
          onPress={() => {
            actions.command({ kind: "stop" });
            onTyping(true);
          }}
        >
          <Keyboard size={15} />
        </Tool>
        <Tool label="Abbrechen" onPress={() => actions.command({ kind: "stop" })}>
          <X size={15} />
        </Tool>
      </div>
    </div>
  );
}

function Thinking({ nova }: { nova: IslandAssistant }) {
  const actions = useIslandActions();
  const heard = nova.heard.trim();
  const label = nova.task ? `${nova.task} …` : nova.line?.trim() || THINKING[nova.state] || "Denkt nach …";
  return (
    <div className="nova nova--side" data-view="thinking">
      <Orb state={nova.state === "activating" ? "thinking" : nova.state} size={46} />
      <div className="nova-stack">
        {heard && <p className="nova-asked">„{heardTail(heard, 84)}“</p>}
        <span className="nova-label nova-shimmer" key={label}>
          {label}
        </span>
      </div>
      <div className="nova-tools" data-drop>
        <Tool label="Stopp" onPress={() => actions.command({ kind: "stop" })}>
          <Square size={12} fill="currentColor" />
        </Tool>
      </div>
    </div>
  );
}

function Reply({ nova, onTyping, live }: { nova: IslandAssistant; onTyping: (typing: boolean) => void; live: boolean }) {
  const actions = useIslandActions();
  const root = useRef<HTMLDivElement>(null);
  const left = useRef<HTMLSpanElement>(null);
  const box = useRef<HTMLDivElement>(null);
  const [address, setAddress] = useState<string | null>(null);
  useSpeechClock(nova.speech, root, left);
  const speaking = nova.speech !== null;
  const listening = nova.state === "listening";
  const busy = speaking || nova.streaming || (nova.state !== "idle" && nova.state !== "completed" && nova.state !== "error" && !listening);
  const text = shownText(nova);
  const { height, scrolls } = replyBox(nova);
  const onScrollByHand = useFollowSpeech(nova, box, scrolls);
  // Once it is all there; as NOVA wrote it, so code and lists arrive whole.
  const copy = useCopied(() => navigator.clipboard.writeText(nova.source ?? text));
  // With the keyboard in it, the reply stays (a click alone doesn't keep it: the pointer does that).
  const hold = useRef(actions.hold);
  hold.current = actions.hold;
  useEffect(() => () => hold.current?.(false), []);
  return (
    <div
      className="nova nova--reply"
      data-view="reply"
      data-speaking={speaking || undefined}
      data-address={address !== null || undefined}
      ref={root}
      onFocus={(event: FocusEvent) => actions.hold?.(event.target.matches(":focus-visible"))}
      onBlur={() => actions.hold?.(false)}
    >
      <div className="nova-head">
        <Orb state={speaking ? "speaking" : nova.state === "completed" ? "completed" : busy ? nova.state : "idle"} size={24} />
        <span className="nova-name">NOVA</span>
        {nova.task && busy && <span className="nova-task">· {nova.task}</span>}
        {/* The microphone stayed open: nobody should have to guess. */}
        {listening && <span className="nova-ear">Ich höre noch zu</span>}
        {/* Where a click leads, before it is made. */}
        {address !== null && <span className="nova-address">{shownAddress(address)}</span>}
        <span className="nova-left" ref={left} aria-live="off" />
        <div className="nova-tools nova-tools--head">
          {!nova.streaming && nova.reply.trim() !== "" && (
            <Tool label={copy.said === "copied" ? "Kopiert" : copy.said === "failed" ? "Das ließ sich nicht kopieren" : "Antwort kopieren"} onPress={copy.run}>
              {copy.said === "copied" ? <Check size={14} /> : copy.said === "failed" ? <X size={14} /> : <Copy size={13} />}
            </Tool>
          )}
          {busy ? (
            <Tool label="Stopp" onPress={() => actions.command({ kind: "stop" })}>
              <Square size={11} fill="currentColor" />
            </Tool>
          ) : (
            <>
              {!listening && !live && (
                <Tool label="Weiter sprechen" onPress={actions.talk} tone="accent">
                  <Mic size={14} />
                </Tool>
              )}
              <Tool
                label="Tippen"
                onPress={() => {
                  // The microphone may still be open after the reply: not while the user types.
                  if (listening) actions.command({ kind: "stop" });
                  onTyping(true);
                }}
              >
                <Keyboard size={14} />
              </Tool>
              <Tool label="Schließen" onPress={() => actions.command({ kind: "dismiss" })}>
                <X size={14} />
              </Tool>
            </>
          )}
        </div>
      </div>
      {/* As tall as the island made room for (nova.ts measures the text): a longer one scrolls.
       * A click on the words is for them (an address, marking something), not for the island. */}
      <div
        ref={box}
        className="nova-reply"
        data-streaming={nova.streaming || undefined}
        data-scroll={scrolls || undefined}
        style={{ height }}
        {...(scrolls ? { tabIndex: 0, role: "region", "aria-label": "Antwort von NOVA" } : {})}
        onClick={(event) => event.stopPropagation()}
        onWheel={onScrollByHand}
        onPointerDown={onScrollByHand}
        onKeyDown={onScrollByHand}
      >
        <Words text={text} links={nova.links} caret={nova.streaming} onAddress={setAddress} />
      </div>
      {nova.result && <Result result={nova.result} />}
      {speaking && (
        <span className="nova-progress" aria-hidden>
          <i />
        </span>
      )}
    </div>
  );
}

function Countdown({ until }: { until: number }) {
  const now = useNow(true, 250);
  return <b className="nova-countdown">{clock(until - now)}</b>;
}

function Result({ result }: { result: IslandResult }) {
  const actions = useIslandActions();
  switch (result.kind) {
    case "timer":
      return (
        <div className="nova-result" data-drop>
          <span className="nova-result-icon">
            <Timer size={15} />
          </span>
          <span className="nova-result-label">{result.label || "Timer"}</span>
          <Countdown until={result.endsAt} />
          <button type="button" className="nova-chip" onClick={quiet(() => actions.command({ kind: "cancelTimer", id: result.id }))}>
            Abbrechen
          </button>
        </div>
      );
    case "power":
      return (
        <div className="nova-result" data-drop data-tone="warn">
          <span className="nova-result-icon">
            <Power size={15} />
          </span>
          <span className="nova-result-label">{result.action === "restart" ? "Neustart in" : "Herunterfahren in"}</span>
          <Countdown until={result.at} />
          <button type="button" className="nova-chip" onClick={quiet(() => actions.command({ kind: "cancelPower" }))}>
            Abbrechen
          </button>
        </div>
      );
    case "files":
      return (
        <ul className="nova-files" data-drop>
          {result.items.map((item) => (
            <li key={item.path}>
              <button type="button" className="nova-file" title={item.path} onClick={quiet(() => actions.command({ kind: "open", path: item.path }))}>
                <FileText size={14} />
                <span>{item.name}</span>
              </button>
            </li>
          ))}
        </ul>
      );
    case "videos":
      return (
        <ul className="nova-files" data-drop aria-label={result.playing ? "Läuft auf YouTube" : "Videos auf YouTube"}>
          {result.items.map((item, index) => (
            <li key={item.url}>
              <button type="button" className="nova-file" data-playing={(result.playing && index === 0) || undefined} title={`${item.title}\n${item.url}`} onClick={quiet(() => actions.command({ kind: "openLink", url: item.url }))}>
                <MonitorPlay size={14} />
                <span>{item.title}</span>
                {(result.playing && index === 0 ? "Läuft gerade" : item.channel) && <small>{result.playing && index === 0 ? "Läuft gerade" : item.channel}</small>}
              </button>
            </li>
          ))}
        </ul>
      );
    case "link":
      return (
        <div className="nova-result" data-drop title={result.url}>
          <span className="nova-result-icon">
            <Globe size={15} />
          </span>
          <span className="nova-result-label">
            <b>{result.title || shownAddress(result.url)}</b>
            {result.title && <small>{shownAddress(result.url)}</small>}
          </span>
          <button type="button" className="nova-chip" onClick={quiet(() => actions.command({ kind: "openLink", url: result.url }))}>
            Öffnen
          </button>
        </div>
      );
    case "document":
      return (
        <div className="nova-result" data-drop title={result.path}>
          <span className="nova-result-icon">
            <FileText size={15} />
          </span>
          <span className="nova-result-label">
            <b>{result.name}</b>
            <small>{result.folder}</small>
          </span>
          <button type="button" className="nova-chip" onClick={quiet(() => actions.command({ kind: "open", path: result.path }))}>
            Öffnen
          </button>
        </div>
      );
    case "screenshot":
      return <Seen label={result.label} picture={result.picture} />;
    case "finderHint":
      return (
        <div className="nova-result" data-drop>
          <span className="nova-result-icon">
            <FolderSearch size={15} />
          </span>
          <span className="nova-result-label">
            <b>Liegt es woanders?</b>
            <small>Ich suche nur in Ordnern, die du freigibst.</small>
          </span>
          <button type="button" className="nova-chip" onClick={quiet(() => actions.command({ kind: "openNova", section: "finder" }))}>
            Ordner wählen
          </button>
        </div>
      );
    case "weather":
      return (
        <div className="nova-result" data-drop>
          <span className="nova-result-icon">
            <CloudSun size={15} />
          </span>
          <span className="nova-result-label">
            {result.place} · {weatherWords(result.weatherCode)}
          </span>
          <b className="nova-countdown">{Math.round(result.temperature)} °C</b>
        </div>
      );
    case "freed":
      return (
        <div className="nova-result" data-drop data-tone="good">
          <span className="nova-result-icon">
            <Check size={15} />
          </span>
          <span className="nova-result-label">Freigegeben</span>
          <b className="nova-countdown">{bytesDe(result.bytes)}</b>
        </div>
      );
  }
}

/** What NOVA looked at, small; whole on the clipboard. */
function Seen({ label, picture }: { label: string; picture: string | null }) {
  const actions = useIslandActions();
  const copy = useCopied(() => actions.copyPicture?.() ?? Promise.reject(new Error("nothing to copy")));
  return (
    <div className="nova-result" data-drop>
      {picture ? (
        <img className="nova-seen" src={picture} alt="Was NOVA gesehen hat" draggable={false} />
      ) : (
        <span className="nova-result-icon">
          <ScanEye size={15} />
        </span>
      )}
      <span className="nova-result-label">
        <b>Das habe ich gesehen</b>
        <small>{label}</small>
      </span>
      <button type="button" className="nova-chip" onClick={quiet(copy.run)}>
        {copy.said === "copied" ? "Kopiert" : copy.said === "failed" ? "Ging nicht" : "Bild kopieren"}
      </button>
    </div>
  );
}

function Confirm({ nova, live }: { nova: IslandAssistant; live: boolean }) {
  const actions = useIslandActions();
  const confirm = nova.confirm;
  if (!confirm) return null;
  const high = confirm.risk === "high";
  const whole = wholeText(confirm);
  return (
    <div className="nova nova--confirm" data-view="confirm" data-risk={confirm.risk}>
      <div className="nova-confirm-top">
        <Orb state="confirm" size={40} />
        <div className="nova-stack">
          {/* In Live everything else is said: a spoken yes doesn't count (Rust), so this says what does. */}
          <span className="nova-label">{live ? "NOVA möchte, klick auf deine Antwort" : "NOVA möchte"}</span>
          <b className="nova-title">{confirm.title}</b>
          {confirm.detail && whole === null && (
            // Beside a picture there is no room for a box: long words scroll in their two lines.
            <span className="nova-detail" data-scroll={confirm.picture ? "" : undefined} tabIndex={confirm.picture ? 0 : undefined}>
              {confirm.detail}
            </span>
          )}
          {high && (
            <span className="nova-risk">
              <TriangleAlert size={13} /> Lässt sich nicht rückgängig machen
            </span>
          )}
        </div>
      </div>
      {whole !== null && (
        // A mail before it leaves, a long command: all of it, to scroll through.
        <section className="nova-whole" tabIndex={0} aria-label="Was NOVA tun will">
          {whole}
        </section>
      )}
      {confirm.picture && (
        <div className="nova-picture">
          <img src={confirm.picture} alt="Das Bild, das NOVA schicken will" draggable={false} />
        </div>
      )}
      <div className="nova-actions" data-drop>
        <button type="button" className="nova-button" onClick={quiet(() => actions.command({ kind: "confirm", id: confirm.id, approved: false }))}>
          Ablehnen
        </button>
        {confirm.picture && (
          <button type="button" className="nova-button" onClick={quiet(() => actions.command({ kind: "editPicture", id: confirm.id }))}>
            Schwärzen …
          </button>
        )}
        <button type="button" className="nova-button" data-tone={high ? "danger" : "accent"} onClick={quiet(() => actions.command({ kind: "confirm", id: confirm.id, approved: true }))}>
          Erlauben
        </button>
      </div>
    </div>
  );
}

function Problem({ nova, live }: { nova: IslandAssistant; live: boolean }) {
  const actions = useIslandActions();
  const fixes = nova.fixes ?? [];
  // A step that is missing is no failure: it waits in the colors of a question.
  const missing = fixes.some((fix) => fix.command.kind === "loadHearing");
  return (
    <div className="nova nova--problem" data-view="problem" data-fixes={fixes.length > 0 || undefined}>
      <div className="nova-problem-top">
        <Orb state={missing ? "confirm" : "error"} size={fixes.length > 0 ? 40 : 46} />
        <div className="nova-stack">
          <span className="nova-label">{problemTitle(nova)}</span>
          <p className="nova-problem" role="status" style={{ WebkitLineClamp: problemLines(nova.problem) }}>
            {nova.problem?.trim() || PROBLEM_WITHOUT_WORDS}
          </p>
        </div>
        <div className="nova-tools" data-drop>
          {!live && (
            <Tool label="Noch mal sprechen" onPress={actions.talk} tone="accent">
              <RotateCcw size={14} />
            </Tool>
          )}
          <Tool label="Schließen" onPress={() => actions.command({ kind: "dismiss" })}>
            <X size={15} />
          </Tool>
        </div>
      </div>
      {fixes.length > 0 && (
        <div className="nova-actions" data-drop>
          {/* The main one last, where the eye ends up, as with a question's answers. */}
          {[...fixes].reverse().map((fix) => (
            <button key={fix.label} type="button" className="nova-button" data-tone={fix === fixes[0] ? "accent" : undefined} onClick={quiet(() => actions.command(fix.command))}>
              {fix.label}
            </button>
          ))}
        </div>
      )}
    </div>
  );
}

/** NOVA's offline hearing is on its way: how far, and that it listens by itself afterwards. */
function Loading({ nova }: { nova: IslandAssistant }) {
  const actions = useIslandActions();
  const percent = Math.min(100, Math.max(0, Math.round(nova.loading?.percent ?? 0)));
  return (
    <div className="nova nova--side" data-view="loading">
      <Orb state="thinking" size={46} />
      <div className="nova-stack">
        <span className="nova-label">Ich lade mein Gehör</span>
        <p className="nova-problem">Danach höre ich dir gleich zu.</p>
        <span className="nova-load" role="progressbar" aria-label="Mein Gehör wird geladen" aria-valuemin={0} aria-valuemax={100} aria-valuenow={percent}>
          <span className="nova-load-track">
            <i style={{ width: `${percent}%` }} />
          </span>
          <b>{percent} %</b>
        </span>
      </div>
      <div className="nova-tools" data-drop>
        <Tool label="Im Hintergrund weiterladen" onPress={() => actions.command({ kind: "dismiss" })}>
          <ChevronUp size={16} />
        </Tool>
        <Tool label="Download abbrechen" onPress={() => actions.command({ kind: "cancelHearing" })}>
          <X size={15} />
        </Tool>
      </div>
    </div>
  );
}

function Done({ nova }: { nova: IslandAssistant }) {
  return (
    <div className="nova nova--side nova--done" data-view="done">
      <Orb state="completed" size={36} />
      <div className="nova-stack">
        <span className="nova-title">Erledigt</span>
        {nova.task && <span className="nova-detail">{nova.task}</span>}
      </div>
    </div>
  );
}

function Typing({ onTyping }: { onTyping: (typing: boolean) => void }) {
  const actions = useIslandActions();
  const [text, setText] = useState("");
  const [files, setFiles] = useState<AttachmentView[]>([]);
  const [problem, setProblem] = useState<string | null>(null);
  // Windows' dialog is open: the field waits for it, however long that takes.
  const [picking, setPicking] = useState(false);
  const field = useRef<HTMLInputElement>(null);
  const leaveTimer = useRef<ReturnType<typeof setTimeout> | null>(null);
  // Closed without sending: a file must not ride along with whatever is asked next.
  const unsent = useRef<(() => void) | null>(null);
  unsent.current = files.length > 0 ? (actions.detach ?? null) : null;
  useEffect(() => () => {
    if (leaveTimer.current) clearTimeout(leaveTimer.current);
    unsent.current?.();
  }, []);
  const stay = () => {
    if (leaveTimer.current) clearTimeout(leaveTimer.current);
    leaveTimer.current = null;
  };
  // Left without a word: the field goes. With something in it, it waits a little.
  const leaveSoon = (attached = files.length > 0) => {
    stay();
    leaveTimer.current = setTimeout(() => onTyping(false), attached ? 60_000 : text.trim() ? 12_000 : 150);
  };
  const send = (event?: FormEvent) => {
    event?.preventDefault();
    const request = text.trim();
    if (!request) return;
    unsent.current = null;
    setFiles([]);
    actions.send(request);
    setText("");
    onTyping(false);
  };
  const attach = async () => {
    if (picking || !actions.attach) return;
    stay();
    setPicking(true);
    setProblem(null);
    let now = files;
    try {
      now = await actions.attach();
      setFiles(now);
    } catch (error) {
      setProblem(error instanceof Error ? error.message : String(error));
    }
    setPicking(false);
    field.current?.focus();
    // The dialog may have given the keyboard to another window: then this waits like a field left alone.
    if (!document.hasFocus()) leaveSoon(now.length > 0);
  };
  const detach = () => {
    setFiles([]);
    actions.detach?.();
    field.current?.focus();
  };
  const onKeyDown = (event: KeyboardEvent<HTMLInputElement>) => {
    // The pill's own keys (Escape closes it, Enter and Space toggle it) stay out of the field.
    event.stopPropagation();
    if (event.key === "Escape") {
      event.preventDefault();
      onTyping(false);
    }
  };
  return (
    <form className="nova nova--typing" data-view="typing" onSubmit={send} onClick={(event) => event.stopPropagation()} onPointerDown={(event) => event.stopPropagation()}>
      <div className="nova-field">
        <Orb state="idle" size={26} />
        <input
          ref={field}
          className="island-input"
          // The click that opened the field already brought the window forward.
          autoFocus
          aria-label="Nachricht an NOVA"
          placeholder={files.length > 0 ? "Was soll ich damit machen?" : "Schreib NOVA …"}
          value={text}
          maxLength={2000}
          onChange={(event) => setText(event.target.value)}
          onKeyDown={onKeyDown}
          onFocus={stay}
          onBlur={() => {
            if (!picking) leaveSoon();
          }}
        />
        {actions.attach && (
          <button
            type="button"
            className="nova-tool nova-attach"
            aria-label="Datei anhängen"
            title="Datei anhängen"
            disabled={picking}
            // The field keeps the keyboard, or it would close while the button is pressed.
            onMouseDown={(event) => event.preventDefault()}
            onFocus={stay}
            onClick={() => void attach()}
          >
            <Paperclip size={15} />
          </button>
        )}
        <button type="submit" className="nova-send" aria-label="An NOVA schicken" disabled={!text.trim()}>
          <ArrowUp size={16} />
        </button>
      </div>
      {problem ? (
        <span className="nova-hint" role="alert" data-tone="warn">
          {problem}
        </span>
      ) : files.length > 0 ? (
        <span className="nova-attached">
          <span className="nova-attached-name" title={files.map((file) => file.label).join("\n")}>
            {files.at(-1)!.preview ? <img src={files.at(-1)!.preview!} alt="" draggable={false} /> : <FileText size={12} />}
            <span>{files.length === 1 ? files[0]!.label : `${files.length} Dateien`}</span>
          </span>
          <button type="button" className="nova-detach" aria-label={files.length === 1 ? "Anhang entfernen" : "Anhänge entfernen"} title="Entfernen" onMouseDown={(event) => event.preventDefault()} onFocus={stay} onClick={detach}>
            <X size={11} />
          </button>
        </span>
      ) : (
        <span className="nova-hint">Enter schickt · Esc schließt</span>
      )}
    </form>
  );
}

/** NOVA's opened island, for one view. `live`: under NOVA Live's bubble, where the microphone is open anyway. */
export function NovaOpen({ nova, view, onTyping, live = false }: { nova: IslandAssistant; view: NovaView; onTyping: (typing: boolean) => void; live?: boolean }) {
  switch (view) {
    case "listening":
      return <Listening nova={nova} onTyping={onTyping} />;
    case "thinking":
      return <Thinking nova={nova} />;
    case "reply":
      return <Reply nova={nova} onTyping={onTyping} live={live} />;
    case "confirm":
      return <Confirm nova={nova} live={live} />;
    case "problem":
      return <Problem nova={nova} live={live} />;
    case "loading":
      return <Loading nova={nova} />;
    case "typing":
      return <Typing onTyping={onTyping} />;
    case "done":
      return <Done nova={nova} />;
  }
}
