import { Coins, FileText, type LucideIcon, Mountain, RotateCcw, Scissors } from "lucide-react";
import { type CSSProperties, useCallback, useEffect, useRef, useState } from "react";
import { prefersReducedMotion } from "@/design/themeDom";
import { Btn, CardHead, TileBox } from "../../kit";
import { useWidgetData } from "../../runtime";
import { defineWidget, type DockWidgetProps } from "../../types";
import "./coinflip-rps.css";

// ---------------------------------------------------------------------------
// Shared bits
// ---------------------------------------------------------------------------

/** A kept count, whatever was kept (a broken entry counts as 0). */
const count = (value: unknown) => (typeof value === "number" && Number.isFinite(value) && value > 0 ? Math.floor(value) : 0);

/** What a widget kept over its start values; something that isn't an object gives the start values. */
function tidy<T extends object>(raw: unknown, fallback: T): T {
  return raw && typeof raw === "object" && !Array.isArray(raw) ? { ...fallback, ...(raw as Partial<T>) } : fallback;
}

/** A second click within a few seconds confirms (resetting the score). */
function useConfirm(): [boolean, () => void, () => void] {
  const [asking, setAsking] = useState(false);
  const timer = useRef<ReturnType<typeof setTimeout> | null>(null);
  useEffect(() => () => void (timer.current && clearTimeout(timer.current)), []);
  const ask = useCallback(() => {
    setAsking(true);
    if (timer.current) clearTimeout(timer.current);
    timer.current = setTimeout(() => setAsking(false), 3500);
  }, []);
  const clear = useCallback(() => {
    if (timer.current) clearTimeout(timer.current);
    setAsking(false);
  }, []);
  return [asking, ask, clear];
}

// ---------------------------------------------------------------------------
// Münzwurf
// ---------------------------------------------------------------------------

type Side = "h" | "t";

interface CoinData {
  heads: number;
  tails: number;
  last: Side | null;
  /** How many times in a row the last side came up. */
  run: number;
  history: Side[];
}

const COIN_EMPTY: CoinData = { heads: 0, tails: 0, last: null, run: 0, history: [] };
const COIN_SAMPLE: CoinData = { heads: 12, tails: 9, last: "h", run: 2, history: ["h", "h", "t", "h", "t", "t", "h", "t"] };

const sideName = (side: Side) => (side === "h" ? "Kopf" : "Zahl");

function cleanCoin(raw: unknown): CoinData {
  const data = tidy(raw, COIN_EMPTY);
  const history = Array.isArray(data.history) ? data.history.filter((s): s is Side => s === "h" || s === "t").slice(0, 12) : [];
  const last = data.last === "h" || data.last === "t" ? data.last : null;
  return { heads: count(data.heads), tails: count(data.tails), last, run: last ? Math.max(1, count(data.run)) : 0, history };
}

function withFlip(raw: unknown, side: Side): CoinData {
  const now = cleanCoin(raw);
  return {
    heads: now.heads + (side === "h" ? 1 : 0),
    tails: now.tails + (side === "t" ? 1 : 0),
    last: side,
    run: now.last === side ? now.run + 1 : 1,
    history: [side, ...now.history].slice(0, 12),
  };
}

/** One face of the coin: the letter and a ring of beads. */
function CoinFace({ side }: { side: Side }) {
  return (
    <span className="pk-coinflip-rps-face" data-side={side} aria-hidden>
      <b>{side === "h" ? "K" : "Z"}</b>
    </span>
  );
}

function CoinTile({ widget, preview, size }: DockWidgetProps) {
  const [raw] = useWidgetData<CoinData>(widget.id, preview ? COIN_SAMPLE : COIN_EMPTY, !preview);
  const data = cleanCoin(raw);
  return (
    <TileBox className="pk-coinflip-rps-tile">
      <span className="pk-coinflip-rps-disc" data-side={data.last ?? "none"} aria-label={data.last ? sideName(data.last) : "Münze"}>
        {data.last ? (data.last === "h" ? "K" : "Z") : <Coins size="1.1em" strokeWidth={2.2} />}
      </span>
      {size !== "s" && (
        <span className="nova-w-stack">
          <b className="nova-w-big">{data.last ? sideName(data.last) : "Werfen"}</b>
          <span className="nova-w-small">{data.heads + data.tails ? `${data.heads} : ${data.tails}` : "Kopf oder Zahl"}</span>
        </span>
      )}
    </TileBox>
  );
}

function CoinCard({ widget, preview }: DockWidgetProps) {
  const [raw, setRaw] = useWidgetData<CoinData>(widget.id, preview ? COIN_SAMPLE : COIN_EMPTY, !preview);
  const data = cleanCoin(raw);
  const rest = data.last === "t" ? 180 : 0;
  const [angle, setAngle] = useState<number | null>(null);
  const [flipping, setFlipping] = useState(false);
  const [asking, ask, clearAsk] = useConfirm();
  const timer = useRef<ReturnType<typeof setTimeout> | null>(null);
  const pending = useRef<Side | null>(null);
  const commit = useCallback(() => {
    const side = pending.current;
    if (!side) return;
    pending.current = null;
    setRaw((now) => withFlip(now, side));
  }, [setRaw]);
  // Closed while the coin is in the air: the throw still counts.
  useEffect(
    () => () => {
      if (timer.current) clearTimeout(timer.current);
      if (!preview) commit();
    },
    [commit, preview],
  );
  const flip = () => {
    if (flipping) return;
    const side: Side = Math.random() < 0.5 ? "h" : "t";
    const current = angle ?? rest;
    setAngle(Math.floor(current / 360) * 360 + 1080 + (side === "h" ? 0 : 180));
    pending.current = side;
    if (preview || prefersReducedMotion()) {
      commit();
      return;
    }
    setFlipping(true);
    timer.current = setTimeout(() => {
      setFlipping(false);
      commit();
    }, 1000);
  };
  const total = data.heads + data.tails;
  const share = (n: number) => (total ? `${Math.round((n / total) * 100)} %` : "–");
  return (
    <div className="nova-w-card pk-coinflip-rps-card">
      <CardHead icon={Coins} title="Münzwurf">
        {data.run > 1 && !flipping ? <span className="pk-coinflip-rps-run">{data.run}× {sideName(data.last ?? "h")} in Folge</span> : null}
      </CardHead>
      <button type="button" className="pk-coinflip-rps-stage" onClick={flip} aria-label="Münze werfen">
        <span className="pk-coinflip-rps-toss" data-flying={flipping || undefined}>
          <span className="pk-coinflip-rps-coin" style={{ transform: `rotateY(${angle ?? rest}deg)` } as CSSProperties}>
            <CoinFace side="h" />
            <CoinFace side="t" />
          </span>
        </span>
      </button>
      <p className="pk-coinflip-rps-result" aria-live="polite">
        {flipping ? "…" : data.last ? `${sideName(data.last)}!` : "Kopf oder Zahl?"}
      </p>
      <Btn tone="primary" wide onClick={flip} disabled={flipping}>
        <Coins size={15} /> Werfen
      </Btn>
      <div className="pk-coinflip-rps-tally" aria-label="Würfe">
        <span data-who="h">
          <b>{data.heads}</b>Kopf · {share(data.heads)}
        </span>
        <span data-who="t">
          <b>{data.tails}</b>Zahl · {share(data.tails)}
        </span>
      </div>
      {data.history.length > 0 && (
        <div className="pk-coinflip-rps-history" aria-label="Zuletzt">
          {data.history.map((side, i) => (
            <i key={i} data-side={side} title={sideName(side)}>
              {side === "h" ? "K" : "Z"}
            </i>
          ))}
        </div>
      )}
      {total > 0 && (
        <div className="pk-coinflip-rps-reset">
          <Btn
            tone={asking ? "danger" : "ghost"}
            onClick={() => {
              if (!asking) return ask();
              clearAsk();
              setAngle(null);
              setRaw(COIN_EMPTY);
            }}
          >
            <RotateCcw size={13} /> {asking ? "Wirklich zurücksetzen?" : "Zurücksetzen"}
          </Btn>
        </div>
      )}
    </div>
  );
}

export const coinflipWidget = defineWidget<Record<string, unknown>>({
  kind: "coinflip",
  name: "Münzwurf",
  description: "Kopf oder Zahl: wirf eine Münze und behalte den Überblick, wer öfter Glück hat.",
  category: "games",
  icon: Coins,
  sizes: ["s", "m"],
  defaultSize: "s",
  defaults: {},
  keywords: "münze münzwurf kopf zahl werfen entscheiden zufall glück flip coin",
  cardWidth: 270,
  Tile: CoinTile,
  Card: CoinCard,
});

// ---------------------------------------------------------------------------
// Schere, Stein, Papier gegen NOVA
// ---------------------------------------------------------------------------

type Move = "rock" | "paper" | "scissors";
type Outcome = "won" | "lost" | "draw";

const MOVES: readonly { id: Move; label: string; icon: LucideIcon }[] = [
  { id: "scissors", label: "Schere", icon: Scissors },
  { id: "rock", label: "Stein", icon: Mountain },
  { id: "paper", label: "Papier", icon: FileText },
];
const MOVE_IDS: readonly Move[] = ["scissors", "rock", "paper"];
const BEATS: Record<Move, Move> = { rock: "scissors", scissors: "paper", paper: "rock" };
const BEAT_TEXT: Record<Move, string> = { rock: "Stein schleift Schere", scissors: "Schere schneidet Papier", paper: "Papier wickelt Stein ein" };
const moveInfo = (move: Move) => MOVES.find((m) => m.id === move) ?? MOVES[0]!;

const judge = (you: Move, nova: Move): Outcome => (you === nova ? "draw" : BEATS[you] === nova ? "won" : "lost");

interface RpsData {
  won: number;
  lost: number;
  draw: number;
  last: { you: Move; nova: Move } | null;
  /** Wins in a row. */
  streak: number;
  best: number;
}

const RPS_EMPTY: RpsData = { won: 0, lost: 0, draw: 0, last: null, streak: 0, best: 0 };
const RPS_SAMPLE: RpsData = { won: 7, lost: 5, draw: 3, last: { you: "rock", nova: "scissors" }, streak: 2, best: 4 };

const isMove = (value: unknown): value is Move => value === "rock" || value === "paper" || value === "scissors";

function cleanRps(raw: unknown): RpsData {
  const data = tidy(raw, RPS_EMPTY);
  const last = data.last && isMove(data.last.you) && isMove(data.last.nova) ? { you: data.last.you, nova: data.last.nova } : null;
  const streak = count(data.streak);
  return { won: count(data.won), lost: count(data.lost), draw: count(data.draw), last, streak, best: Math.max(streak, count(data.best)) };
}

function withRound(raw: unknown, you: Move, nova: Move): RpsData {
  const now = cleanRps(raw);
  const outcome = judge(you, nova);
  const streak = outcome === "won" ? now.streak + 1 : outcome === "draw" ? now.streak : 0;
  return {
    won: now.won + (outcome === "won" ? 1 : 0),
    lost: now.lost + (outcome === "lost" ? 1 : 0),
    draw: now.draw + (outcome === "draw" ? 1 : 0),
    last: { you, nova },
    streak,
    best: Math.max(now.best, streak),
  };
}

const OUTCOME_TEXT: Record<Outcome, string> = { won: "Gewonnen!", lost: "NOVA gewinnt", draw: "Unentschieden" };

function RpsTile({ widget, preview, size }: DockWidgetProps) {
  const [raw] = useWidgetData<RpsData>(widget.id, preview ? RPS_SAMPLE : RPS_EMPTY, !preview);
  const data = cleanRps(raw);
  const outcome = data.last ? judge(data.last.you, data.last.nova) : null;
  return (
    <TileBox className="pk-coinflip-rps-rps-tile">
      <span className="pk-coinflip-rps-rps-glyph" data-outcome={outcome ?? undefined}>
        <Scissors size="1.3em" strokeWidth={2.1} />
      </span>
      {size !== "s" && (
        <span className="nova-w-stack">
          <b className="nova-w-big">
            {data.won} : {data.lost}
          </b>
          <span className="nova-w-small">Du : NOVA</span>
        </span>
      )}
    </TileBox>
  );
}

function RpsCard({ widget, preview }: DockWidgetProps) {
  const [raw, setRaw] = useWidgetData<RpsData>(widget.id, preview ? RPS_SAMPLE : RPS_EMPTY, !preview);
  const data = cleanRps(raw);
  const [thinking, setThinking] = useState<Move | null>(null);
  const [asking, ask, clearAsk] = useConfirm();
  const timer = useRef<ReturnType<typeof setTimeout> | null>(null);
  const pending = useRef<{ you: Move; nova: Move } | null>(null);
  const commit = useCallback(() => {
    const round = pending.current;
    if (!round) return;
    pending.current = null;
    setRaw((now) => withRound(now, round.you, round.nova));
  }, [setRaw]);
  // Closed in the middle of a round: it still counts.
  useEffect(
    () => () => {
      if (timer.current) clearTimeout(timer.current);
      if (!preview) commit();
    },
    [commit, preview],
  );
  const play = (you: Move) => {
    if (thinking) return;
    const nova = MOVE_IDS[Math.floor(Math.random() * MOVE_IDS.length)] ?? "rock";
    pending.current = { you, nova };
    if (preview || prefersReducedMotion()) {
      commit();
      return;
    }
    setThinking(you);
    timer.current = setTimeout(() => {
      setThinking(null);
      commit();
    }, 650);
  };
  const last = data.last;
  const outcome = last ? judge(last.you, last.nova) : null;
  const shown = thinking ? null : last;
  const youMove = thinking ?? shown?.you;
  const YouIcon = youMove ? moveInfo(youMove).icon : Mountain;
  const NovaIcon = shown ? moveInfo(shown.nova).icon : Mountain;
  const total = data.won + data.lost + data.draw;
  return (
    <div className="nova-w-card pk-coinflip-rps-card">
      <CardHead icon={Scissors} title="Schere, Stein, Papier">
        {data.streak > 1 ? <span className="pk-coinflip-rps-run">Serie {data.streak}</span> : null}
      </CardHead>
      <div className="pk-coinflip-rps-arena" data-thinking={thinking ? "" : undefined} data-outcome={thinking ? undefined : (outcome ?? undefined)}>
        <span className="pk-coinflip-rps-seat" data-who="you">
          <span className="pk-coinflip-rps-hand">{youMove ? <YouIcon size={30} strokeWidth={1.8} /> : <span className="pk-coinflip-rps-q">?</span>}</span>
          <em>Du</em>
        </span>
        <span className="pk-coinflip-rps-vs">vs</span>
        <span className="pk-coinflip-rps-seat" data-who="nova">
          <span className="pk-coinflip-rps-hand">{shown ? <NovaIcon size={30} strokeWidth={1.8} /> : <span className="pk-coinflip-rps-q">?</span>}</span>
          <em>NOVA</em>
        </span>
      </div>
      <p className="pk-coinflip-rps-result" data-outcome={thinking ? undefined : (outcome ?? undefined)} aria-live="polite">
        {thinking ? "…" : last && outcome ? OUTCOME_TEXT[outcome] : "Wähle deinen Zug"}
      </p>
      {!thinking && last && outcome && outcome !== "draw" && <p className="nova-w-foot pk-coinflip-rps-why">{outcome === "won" ? BEAT_TEXT[last.you] : BEAT_TEXT[last.nova]}</p>}
      <div className="pk-coinflip-rps-moves" role="group" aria-label="Dein Zug">
        {MOVES.map(({ id, label, icon: Icon }) => (
          <button key={id} type="button" className="pk-coinflip-rps-move" data-picked={thinking === id || undefined} disabled={Boolean(thinking)} onClick={() => play(id)} aria-label={label}>
            <Icon size={20} strokeWidth={1.9} />
            <span>{label}</span>
          </button>
        ))}
      </div>
      <div className="pk-coinflip-rps-tally" data-three aria-label="Spielstand">
        <span data-who="you">
          <b>{data.won}</b>Siege
        </span>
        <span data-who="draw">
          <b>{data.draw}</b>Remis
        </span>
        <span data-who="nova">
          <b>{data.lost}</b>NOVA
        </span>
      </div>
      {data.best > 1 && <p className="nova-w-foot">Beste Serie: {data.best} Siege in Folge</p>}
      {total > 0 && (
        <div className="pk-coinflip-rps-reset">
          <Btn
            tone={asking ? "danger" : "ghost"}
            onClick={() => {
              if (!asking) return ask();
              clearAsk();
              setRaw(RPS_EMPTY);
            }}
          >
            <RotateCcw size={13} /> {asking ? "Wirklich zurücksetzen?" : "Zurücksetzen"}
          </Btn>
        </div>
      )}
    </div>
  );
}

export const rpsWidget = defineWidget<Record<string, unknown>>({
  kind: "rps",
  name: "Schere, Stein, Papier gegen NOVA",
  description: "Eine schnelle Runde gegen NOVA: Schere, Stein oder Papier, mit Spielstand und Siegesserie.",
  category: "games",
  icon: Scissors,
  sizes: ["s", "m"],
  defaultSize: "s",
  defaults: {},
  keywords: "schere stein papier schnick schnack schnuck rock paper scissors spiel nova gegen",
  cardWidth: 280,
  Tile: RpsTile,
  Card: RpsCard,
});
