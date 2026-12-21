import { useQuery, useQueryClient } from "@tanstack/react-query";
import { useCallback, useEffect, useRef, useState } from "react";
import { STATUS_KEY } from "@/features/design/desktop/icons";
import { notifyError } from "@/features/notifications/store";
import { callNative } from "@/lib/native";

/** The look of every program's windows; mirrors `Look` in src-tauri/src/windows_look/windows.rs. */
export interface FramesLook {
  on: boolean;
  /** The frame of the window in front. */
  border: "windows" | "accent" | "own";
  borderColor: string;
  /** The frame of all others. */
  others: "windows" | "quiet" | "none";
  corners: "windows" | "round" | "slight" | "square";
  titleBar: "windows" | "dark" | "accent" | "own";
  titleColor: string;
  /** Programs left alone, by the ids Rust hands out. */
  except: string[];
}

export interface FramesProgram {
  id: string;
  name: string;
  icon: string | null;
}

export interface WindhawkState {
  installed: boolean;
  version: string | null;
  /** The mod with the Mac dots. */
  dots: "on" | "off" | null;
  /** Mods switched on that change the same things as NOVA here. */
  rivals: string[];
}

export interface FramesState {
  look: FramesLook;
  /** How many windows wear it right now. */
  wearing: number;
  /** Programs with a window open now, and the exceptions. */
  programs: FramesProgram[];
  windhawk: WindhawkState;
  /** "26200.9974" */
  build: string | null;
}

// ---------------------------------------------------------------------------
// What a window gets: the same rules as windows_look/windows/wear.rs, for the preview.
// Both are tested against frames-colors.json, so the preview can't promise another colour.
// ---------------------------------------------------------------------------

type Rgb = readonly [number, number, number];

export interface Wear {
  /** "#rrggbb", "none" for no frame at all, or null: as Windows has it. */
  border: string | null;
  /** Windows' number for the corners (1 square, 2 round, 3 slightly round). */
  corners: number | null;
  title: { back: string; text: string; dark: boolean } | null;
}

const WHITE: Rgb = [0xff, 0xff, 0xff];
const DARK: Rgb = [0x20, 0x20, 0x20];
const DARK_BEHIND: Rgb = [0x2b, 0x2b, 0x2b];
const BLACK: Rgb = [0x14, 0x15, 0x19];
const LIGHT_BEHIND: Rgb = [0xd9, 0xda, 0xde];
const QUIET: Rgb = [0x4b, 0x4e, 0x57];

const parse = (hex: string): Rgb => {
  const number = Number.parseInt(hex.slice(1), 16);
  return [(number >> 16) & 255, (number >> 8) & 255, number & 255];
};
const write = (color: Rgb) => `#${color.map((part) => part.toString(16).padStart(2, "0")).join("")}`;
const mix = (color: Rgb, other: Rgb, share: number): Rgb => {
  const part = (i: 0 | 1 | 2) => Math.floor((color[i] * (100 - share) + other[i] * share + 50) / 100);
  return [part(0), part(1), part(2)];
};

/** White is readable on it (contrast 4.5 and up). */
function carriesWhite(color: Rgb): boolean {
  const light = (part: number) => (part / 255 <= 0.04045 ? part / 255 / 12.92 : ((part / 255 + 0.055) / 1.055) ** 2.4);
  return 1.05 / (0.2126 * light(color[0]) + 0.7152 * light(color[1]) + 0.0722 * light(color[2]) + 0.05) >= 4.5;
}

/** The accent as a title bar: darkened until white reads on it. */
function deep(accent: Rgb): Rgb {
  for (let share = 0; share <= 80; share += 10) {
    const color = mix(accent, BLACK, share);
    if (carriesWhite(color)) return color;
  }
  return DARK;
}

function titleOf(back: Rgb, front: boolean): Wear["title"] {
  const dark = carriesWhite(back);
  const ink = dark ? WHITE : BLACK;
  if (front) return { back: write(back), text: write(ink), dark };
  const quiet = mix(back, dark ? DARK_BEHIND : LIGHT_BEHIND, 65);
  return { back: write(quiet), text: write(mix(ink, quiet, 40)), dark };
}

const CORNERS: Record<FramesLook["corners"], number | null> = { windows: null, square: 1, round: 2, slight: 3 };

/** What a window gets. `front`: it has the focus. */
export function wearOf(look: FramesLook, accent: string, front: boolean): Wear {
  const tint = parse(accent);
  const border = front
    ? { windows: null, accent: write(tint), own: look.borderColor }[look.border]
    : { windows: null, quiet: write(mix(QUIET, tint, 18)), none: "none" }[look.others];
  const title = {
    windows: () => null,
    dark: () => (front ? { back: write(DARK), text: write(WHITE), dark: true } : titleOf(DARK_BEHIND, false)),
    accent: () => titleOf(deep(tint), front),
    own: () => titleOf(parse(look.titleColor), front),
  }[look.titleBar]();
  return { border, corners: CORNERS[look.corners], title };
}

/** The look changes nothing about windows, even switched on. */
export const isPlain = (look: FramesLook) => look.border === "windows" && look.others === "windows" && look.corners === "windows" && look.titleBar === "windows";

/** Something is chosen differently than the page starts with (`Default for Look` in Rust). */
export const isChosen = (look: FramesLook) => look.border !== "accent" || look.others !== "windows" || look.corners !== "windows" || look.titleBar !== "windows";

// ---------------------------------------------------------------------------
// With Windows
// ---------------------------------------------------------------------------

export const FRAMES_KEY = ["windows", "frames"] as const;

/** Dragging through colours saves once the hand rests this long (ms). */
const REST_MS = 120;

/** Opens one of the pages Rust knows by name. */
export const openFramesPage = (page: "dots" | "windhawk") => callNative<void>("windows_frames_open", { page }).catch((error: unknown) => notifyError("Die Seite ließ sich nicht öffnen", error));

/**
 * The look of all windows and everything to change it with. What is chosen shows at once; it
 * goes to Windows one change after the other, and only the newest of several waiting.
 */
export function useWindowFrames() {
  const client = useQueryClient();
  const query = useQuery({ queryKey: FRAMES_KEY, queryFn: () => callNative<FramesState>("windows_frames_state"), retry: false, refetchOnWindowFocus: true });
  /** Chosen here and not with Windows yet. */
  const [draft, setDraft] = useState<FramesLook | null>(null);
  const waiting = useRef<FramesLook | null>(null);
  const work = useRef<Promise<void> | null>(null);
  const timer = useRef<ReturnType<typeof setTimeout> | null>(null);
  const [restoring, setRestoring] = useState(false);

  const hold = useCallback(() => {
    if (timer.current) clearTimeout(timer.current);
    timer.current = null;
  }, []);

  const save = useCallback(() => {
    hold();
    // Already on it: it takes what is waiting when it is through.
    if (work.current) return;
    const send = async () => {
      try {
        while (waiting.current) {
          const look: FramesLook = waiting.current;
          const state = await callNative<FramesState>("windows_frames_set", { look });
          // A look at Windows from before this change knows less than the answer.
          await client.cancelQueries({ queryKey: FRAMES_KEY });
          client.setQueryData(FRAMES_KEY, state);
          if (waiting.current === look) waiting.current = null;
        }
      } catch (error) {
        waiting.current = null;
        hold();
        notifyError("Der Look der Fenster ließ sich nicht ändern", error);
        await client.invalidateQueries({ queryKey: FRAMES_KEY });
      }
      work.current = null;
      // Still moving through colours: the next save clears it.
      if (!waiting.current) setDraft(null);
      void client.invalidateQueries({ queryKey: STATUS_KEY });
    };
    work.current = send();
  }, [client, hold]);

  // Leaving the page doesn't lose the last choice.
  useEffect(
    () => () => {
      if (timer.current) save();
    },
    [save],
  );

  const look = draft ?? query.data?.look;
  return {
    state: query.data,
    look,
    error: query.error,
    refresh: () => void query.refetch(),
    /** `moving`: one of many on the way, as from a colour field. */
    set: (change: Partial<FramesLook>, moving = false) => {
      if (!look) return;
      const next = { ...look, ...change };
      hold();
      waiting.current = next;
      setDraft(next);
      if (moving) timer.current = setTimeout(save, REST_MS);
      else save();
    },
    restoring,
    restore: async () => {
      hold();
      waiting.current = null;
      setRestoring(true);
      try {
        await work.current;
        const state = await callNative<FramesState>("windows_frames_restore");
        await client.cancelQueries({ queryKey: FRAMES_KEY });
        client.setQueryData(FRAMES_KEY, state);
      } catch (error) {
        notifyError("Nicht alle Fenster sind zurück auf Original", error);
        void client.invalidateQueries({ queryKey: FRAMES_KEY });
      }
      setDraft(null);
      setRestoring(false);
      void client.invalidateQueries({ queryKey: STATUS_KEY });
    },
  };
}
