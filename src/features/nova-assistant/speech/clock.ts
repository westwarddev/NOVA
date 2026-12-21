import type { IslandSpeech } from "@/features/island/assistant";

/** How long a character takes to say when no piece has told yet (about 16 characters a second). */
export const DEFAULT_MS_PER_CHAR = 62;

interface Piece {
  start: number;
  end: number;
  chars: number;
  /** The speaker said how long it lasts (NOVA's own and online voices do; Windows voices don't). */
  measured: boolean;
}

/**
 * Knows how long NOVA will still speak: the reply's pieces as they are put on the timeline,
 * with their lengths, and how much text has been handed to the voice but is not ready yet.
 * Until the whole reply is known the end is open.
 */
export class SpeechClock {
  private pieces: Piece[] = [];
  private handedChars = 0;
  private complete = false;
  private readonly listeners = new Set<() => void>();

  /** A new reply starts, or the old one stopped: nothing is being said. */
  reset(): void {
    if (this.pieces.length === 0 && this.handedChars === 0 && !this.complete) return;
    this.pieces = [];
    this.handedChars = 0;
    this.complete = false;
    this.changed();
  }

  /** Text of the reply went to the voice (to be made into sound). */
  handed(chars: number): void {
    this.handedChars += Math.max(0, chars);
    if (this.complete) this.changed();
  }

  /** A piece of the reply is on the timeline: it starts at `start` (Date.now() ms). */
  scheduled(chars: number, start: number, durationMs?: number): void {
    const measured = durationMs !== undefined && Number.isFinite(durationMs) && durationMs > 0;
    const length = measured ? durationMs! : chars * this.msPerChar();
    this.pieces.push({ start, end: start + length, chars, measured });
    this.changed();
  }

  /** No more text will come for this reply. */
  finish(): void {
    if (this.complete) return;
    this.complete = true;
    this.changed();
  }

  /** What the island shows: when speaking started and, once known, when it ends. */
  read(now = Date.now()): IslandSpeech | null {
    const first = this.pieces[0];
    if (!first) return null;
    if (!this.complete) return { startedAt: first.start, endsAt: null };
    const scheduledChars = this.pieces.reduce((sum, piece) => sum + piece.chars, 0);
    const lastEnd = this.pieces.reduce((latest, piece) => Math.max(latest, piece.end), first.end);
    const waiting = Math.max(0, this.handedChars - scheduledChars) * this.msPerChar();
    // Rounded to tenths of a second, so small differences don't count as a change.
    const endsAt = Math.round((Math.max(lastEnd, waiting > 0 ? now : lastEnd) + waiting) / 100) * 100;
    return { startedAt: first.start, endsAt };
  }

  subscribe(listener: () => void): () => void {
    this.listeners.add(listener);
    return () => this.listeners.delete(listener);
  }

  /** Measured from the pieces that told their length; a usual pace until one has. */
  private msPerChar(): number {
    let chars = 0;
    let ms = 0;
    for (const piece of this.pieces) {
      if (!piece.measured || piece.chars === 0) continue;
      chars += piece.chars;
      ms += piece.end - piece.start;
    }
    return chars > 0 ? ms / chars : DEFAULT_MS_PER_CHAR;
  }

  private changed(): void {
    for (const listener of this.listeners) listener();
  }
}

/** The clock of the reply NOVA is reading aloud right now. */
export const speechClock = new SpeechClock();
