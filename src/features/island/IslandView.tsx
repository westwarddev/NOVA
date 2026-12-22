import { type CSSProperties, type ReactNode, type Ref, useEffect, useMemo, useState } from "react";
import { NovaGlyph } from "@/components/icons";
import { type IslandActions, type IslandData, type IslandLive, layoutOf } from "./data";
import type { IslandAssistant } from "./assistant";
import { LiveBubble, liveCard, type LiveLabel, novaInLive, useLiveLabel, useNovaMoment, usePassed } from "./LiveBubble";
import { islandTone, islandVariables, type MorphCurve, morphCurves, motionTiming, shownTheme } from "./look";
import { CallOpen, CallRinging, Compact, Indicator, IslandActionsProvider, MusicOpen, NoticeOpen, Orb, SystemOpen } from "./modules";
import { type NovaView, novaSize, novaView } from "./nova";
import { NovaOpen } from "./NovaViews";
import { type ContentKind, liveSize, pillSize } from "./priority";
import type { IslandPrefs } from "./types";

/** The resting pill: what NOVA Live's bubble grows out of when nothing was there before. */
const RESTING = { width: 120, height: 30 };
/** How much longer than other content the bubble takes to turn back (--live-land in island.css). */
const LANDING = 1.7;

/** What one layer of the pill shows, laid out at its own final size. */
interface Layer {
  key: string;
  kind: ContentKind | null;
  open: boolean;
  /** Music's lyrics as this layer last showed them: a layer fading out keeps its own. */
  lyrics: boolean;
  /** NOVA's view, for an opened NOVA layer: one fading out keeps its own. */
  view: NovaView | null;
  /** NOVA Live, for its bubble, and what stands under it: one fading out keeps its own. */
  live: IslandLive | null;
  label: LiveLabel | null;
  card: NovaView | null;
  size: { width: number; height: number };
}

export interface IslandViewProps {
  prefs: IslandPrefs;
  data: IslandData;
  actions: IslandActions;
  /** The user opened the island (a ringing call opens it by itself). */
  expanded: boolean;
  lyrics: boolean;
  /** The pointer is over the pill. */
  hovered: boolean;
  onExpanded: (expanded: boolean) => void;
  onLyrics: (lyrics: boolean) => void;
  onHovered?: (hovered: boolean) => void;
  /** The pill's element; the visualizer's level is written onto it as `--level`. */
  pillRef?: Ref<HTMLDivElement>;
  /** The pill's size (logical px, before the size setting), whenever it changes. */
  onSize?: (size: { width: number; height: number }) => void;
  /** Island Studio: the side a dragged chip hovers over lights up. */
  slotHint?: "left" | "right" | null;
  /** Island Studio: something is being dragged onto the island. */
  dropHint?: boolean;
  /** The user writes to NOVA in the island. */
  typing?: boolean;
  onTyping?: (typing: boolean) => void;
  /** Grows each time NOVA wakes up: a soft light spreads from the pill. */
  wake?: number;
  /** On the edge: slid into the edge, only a lip peeking out (a window lies under it). */
  tucked?: boolean;
  /** The first time it slides in: how to get it back. */
  tuckTip?: boolean;
  /** A call or a notification lights the lip up before the island comes out. */
  tuckFlash?: "call" | "notice" | null;
  /** The island is switched off and NOVA has nothing (more) to show: it has gone. */
  away?: boolean;
  /** Escape, where it does something else than closing the island. */
  onEscape?: () => void;
}

/**
 * Nova Island as a picture of its preferences and one moment's data: props in, pill
 * out. No Tauri calls and no timers of its own beyond the fade of replaced content,
 * so the island's window (IslandApp) and Island Studio's stage draw the very same thing.
 */
export function IslandView({ prefs, data, actions, expanded, lyrics, hovered, onExpanded, onLyrics, onHovered, pillRef, onSize, slotHint, dropHint, typing = false, onTyping, wake = 0, tucked = false, tuckTip = false, tuckFlash = null, away = false, onEscape }: IslandViewProps) {
  const { arrangement, ringing, showDot, live } = layoutOf(prefs, data);
  const primary = arrangement.primary;
  // NOVA Live's bubble never opens and never goes: what there is to say stands under it, in a
  // line or on a card.
  const heardLive = live ? (data.live ?? null) : null;
  const moment = useNovaMoment(data.nova);
  // Of an answer and what Live did after it, the newer one stands there.
  const passed = usePassed(heardLive, data.nova, moment, hovered) && !typing;
  const forLive: IslandAssistant | null = useMemo(() => (heardLive && !passed && (data.novaFocus || typing) ? novaInLive(data.nova) : null), [heardLive, passed, data.novaFocus, data.nova, typing]);
  const card = heardLive && forLive ? liveCard(heardLive, forLive, typing) : null;
  const line = useLiveLabel(heardLive, hovered, forLive, moment.begunAt);
  const label = card ? null : line;
  const cardSize = card && forLive ? novaSize(card, forLive) : undefined;
  const liveNow = live ? liveSize(label?.kind ?? null, prefs.edge, cardSize, label?.lines) : undefined;
  const open = (expanded || ringing) && primary !== null && !live;
  const timing = useMemo(() => motionTiming(prefs.motion), [prefs.motion]);
  const edge = prefs.edge;
  // On the edge the pill is plain black, whatever design is chosen: it runs on into the bezel.
  const variables = useMemo(() => islandVariables({ ...prefs, theme: shownTheme(prefs) }), [prefs.theme, prefs.edge, prefs.look, prefs.motion]);
  // NOVA leads and is opened: which of its views, and the size that view needs.
  const view = primary === "ai" && open ? novaView(data.nova, typing) : null;
  const nova = view ? novaSize(view, data.nova) : undefined;
  const setTyping = onTyping ?? (() => {});

  // The window has room for the largest pill and never moves: the pill morphs inside it.
  const slots = primary ? prefs.slots[primary] : undefined;
  const target = useMemo(
    () => pillSize(arrangement, open, { dot: showDot, lyrics, ringing, slots, closedHeight: prefs.look.closedHeight, nova, live: liveNow }),
    [arrangement.primary, arrangement.secondary, open, showDot, lyrics, ringing, slots?.left, slots?.right, prefs.look.closedHeight, nova?.width, nova?.height, liveNow?.width, liveNow?.height],
  );
  useEffect(() => {
    onSize?.(target);
  }, [target, onSize]);

  // Each axis eases by its direction: spring while growing, no overshoot while shrinking.
  // Worked out during render, so the curve lands in the same commit as the new size.
  const [morph, setMorph] = useState<{ width: number; height: number; before: { width: number; height: number }; curves: { width: MorphCurve; height: MorphCurve } }>(() => ({
    ...target,
    before: RESTING,
    curves: { width: "spring", height: "spring" },
  }));
  if (morph.width !== target.width || morph.height !== target.height) {
    setMorph({ ...target, before: { width: morph.width, height: morph.height }, curves: morphCurves(morph, target) });
  }
  const curve = (axis: MorphCurve) => (axis === "settle" ? "var(--island-ease)" : "var(--island-spring)");

  // Closed with the pointer still on it (a click on the pill): no hover lift until the
  // pointer has left once, or the lift would pulse into the collapse.
  const [wasOpen, setWasOpen] = useState(open);
  const [held, setHeld] = useState(false);
  if (wasOpen !== open) {
    setWasOpen(open);
    setHeld(!open && hovered);
  } else if (held && !hovered) {
    setHeld(false);
  }

  // Content is laid out at its final size at once and revealed by the growing pill, so
  // nothing reflows mid-morph. What it replaces fades out on top instead of vanishing.
  // NOVA's views cross-fade into each other like different content; within one view, text
  // and size just grow.
  const layer: Layer = { key: live ? "live" : primary ? `${primary}:${open}${view ? `:${view}` : ""}` : "idle", kind: primary, open, lyrics, view, live: heardLive, label, card, size: target };
  // Worked out during render (React's "state from the previous render"), not in an
  // effect: a render without the old layer would unmount it before it could fade.
  const [shown, setShown] = useState(layer);
  const [leaving, setLeaving] = useState<Layer[]>([]);
  if (shown.key !== layer.key) {
    setLeaving((now) => [...now.filter((l) => l.key !== shown.key && l.key !== layer.key), shown].slice(-2));
    setShown(layer);
  } else if (shown.size !== layer.size || shown.lyrics !== layer.lyrics) {
    // Same view, new size (lyrics opened, a slot changed): it leaves as it last looked.
    setShown(layer);
  }
  // NOVA Live is over: its bubble turns into the pane that comes next, which shows once it has.
  const landing = !live && leaving.some((l) => l.live !== null);
  useEffect(() => {
    if (leaving.length === 0) return;
    const timer = setTimeout(() => setLeaving((now) => now.filter((l) => !leaving.includes(l))), landing ? timing.leave * LANDING : timing.leave);
    return () => clearTimeout(timer);
  }, [leaving, timing.leave, landing]);

  const toggle = () => {
    // NOVA Live has nothing to open: a stray click mustn't open what waits behind it either.
    if (ringing || live) return;
    if (primary) onExpanded(!open);
    else actions.talk();
  };

  const content = ({ kind, open: opened, lyrics: withLyrics, view: novaLayer, live: liveLayer, label: under, card: cardLayer }: Layer, over: boolean): ReactNode => {
    if (kind === null) return null;
    if (liveLayer) {
      const shownNova = novaInLive(data.nova);
      return <LiveBubble live={liveLayer} label={under} card={cardLayer && { view: cardLayer, size: novaSize(cardLayer, shownNova) }} nova={shownNova} onTyping={setTyping} from={morph.before} to={target} anchor={prefs.anchor} edge={edge} over={over} />;
    }
    if (!opened && !(kind === "call" && ringing)) return <Compact kind={kind} data={data} prefs={prefs} dot={showDot} />;
    switch (kind) {
      case "music":
        return <MusicOpen media={data.media} lyrics={withLyrics} onLyrics={() => onLyrics(!lyrics)} />;
      case "notification":
        return data.notice ? <NoticeOpen notice={data.notice} /> : null;
      case "call":
        if (!data.call) return null;
        return data.call.state === "ringing" ? <CallRinging call={data.call} error={data.callError} /> : <CallOpen call={data.call} since={data.callSince} />;
      case "system":
        return <SystemOpen load={data.load} />;
      case "ai":
        return <NovaOpen nova={data.nova} view={novaLayer ?? novaView(data.nova, typing)} onTyping={setTyping} />;
    }
  };

  const name = live ? "NOVA Live hört zu" : primary ? (open ? "Nova Island schließen" : "Nova Island öffnen") : "Mit NOVA sprechen";
  const orbState = data.nova.confirm ? "confirm" : data.nova.state;

  const renderLayer = (l: Layer, leavingNow: boolean) => (
    <div
      key={l.key}
      className="island-layer"
      data-open={l.open || (l.kind === "call" && ringing)}
      data-nova={(l.kind === "ai" && l.open) || undefined}
      data-live={l.live !== null || undefined}
      data-leaving={leavingNow || undefined}
      aria-hidden={leavingNow || undefined}
      style={{ width: l.size.width, height: l.size.height }}
    >
      {showDot && l.kind !== null && !l.open && l.live === null && !(l.kind === "call" && ringing) && (
        <button
          type="button"
          className="island-dot"
          aria-label="Mit NOVA sprechen"
          title="Mit NOVA sprechen"
          tabIndex={leavingNow ? -1 : 0}
          onClick={(event) => {
            event.stopPropagation();
            actions.talk();
          }}
        >
          <Orb state={orbState} size={20} />
        </button>
      )}
      {showDot && l.kind === null && (
        <span className="island-dot" aria-hidden>
          <Orb state={orbState} size={20} />
        </span>
      )}
      {l.kind ? (
        <div className="island-main">{content(l, leavingNow)}</div>
      ) : (
        !showDot && (
          <div className="island-main island-idle">
            <NovaGlyph className="island-mark" />
          </div>
        )
      )}
      {!l.open && !leavingNow && l.live === null && arrangement.secondary && l.key === layer.key && (
        <span className="island-secondary" key={arrangement.secondary}>
          <Indicator kind={arrangement.secondary} data={data} />
        </span>
      )}
    </div>
  );

  return (
    <IslandActionsProvider value={actions}>
      <div className="island-stage" data-anchor={prefs.anchor} data-motion-style={prefs.motion.style} data-edge={edge || undefined} style={variables as CSSProperties}>
        <div className="island-anchor" data-tucked={(edge && tucked) || undefined} data-lifted={(edge && hovered && !held && !open && !tucked) || undefined} data-flash={(edge && tuckFlash) || undefined} data-away={away || undefined} data-live={live || undefined} data-landing={landing || undefined}>
        {/* On the edge: the screen's edge flows into the pill through two concave corners, and
         * a black band above covers the gap while the island springs back out of the edge. */}
        {edge && (
          <>
            <span className="island-ear" data-side="left" aria-hidden />
            <span className="island-ear" data-side="right" aria-hidden />
            {/* Under the pill, so it follows the island up and points at the lip once it is in. */}
            <span className="island-tip" data-shown={tuckTip || undefined} aria-hidden={!tuckTip} role="status">
              Fahr mit dem Zeiger an den Rand, und ich bin wieder da.
            </span>
          </>
        )}
        {/* NOVA woke up: a soft light spreads from the pill, once (keyed, so each wake plays it anew). */}
        {wake > 0 && <span key={wake} className="island-wake" aria-hidden />}
        <div
          ref={pillRef}
          className="island"
          data-theme={shownTheme(prefs)}
          data-tone={live ? "light" : islandTone(prefs)}
          data-open={open}
          data-nova={view !== null || undefined}
          data-live={live || undefined}
          data-attention={(view === "confirm" && !hovered) || undefined}
          data-ringing={ringing || undefined}
          data-empty={!primary || undefined}
          data-hovered={(hovered && !held) || undefined}
          data-slot-hint={slotHint ?? undefined}
          data-drop-hint={dropHint || undefined}
          style={{ width: target.width, height: target.height, "--island-curve-w": curve(morph.curves.width), "--island-curve-h": curve(morph.curves.height) } as CSSProperties}
          role="button"
          tabIndex={0}
          aria-label={name}
          aria-expanded={open}
          title={primary ? undefined : name}
          onPointerEnter={() => onHovered?.(true)}
          onPointerLeave={() => onHovered?.(false)}
          onClick={toggle}
          onKeyDown={(event) => {
            if (event.key === "Escape") (onEscape ?? (() => onExpanded(false)))();
            // Only the pill's own keys: Space on a button inside must stay that button's.
            if (event.target === event.currentTarget && (event.key === "Enter" || event.key === " ")) {
              event.preventDefault();
              toggle();
            }
          }}
          onContextMenu={(event) => {
            event.preventDefault();
            actions.menu();
          }}
        >
          {/* One keyed list: the layer being replaced keeps its element and just fades out. */}
          {[...leaving.map((l) => ({ l, out: true })), { l: layer, out: false }].map(({ l, out }) => renderLayer(l, out))}
          {wake > 0 && <span key={wake} className="island-sheen" aria-hidden />}
          {/* Tucked in: a small grip on the lip, beating with the music (it reads the pill's --level). */}
          {edge && <span className="island-grip" aria-hidden />}
        </div>
        </div>
      </div>
    </IslandActionsProvider>
  );
}
