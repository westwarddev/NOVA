// When the island hanging from the edge slides into it, and how it tells about it: the
// tip the first time, and a flash on the lip before a call or a notification brings it out.

import { useEffect, useState } from "react";
import { useSettled } from "./hooks";

/** How long a window must lie under the island before it slides in (ms). */
export const TUCK_AFTER_MS = 700;
/** The first time: how long the tip shows with the island still out (ms)... */
export const TIP_OUT_MS = 1600;
/** ...and how long it stays once the island has gone in, pointing at the lip (ms). */
export const TIP_IN_MS = 2600;
/** A call or a notification lights the lip up for this long before the island comes out (ms). */
export const FLASH_MS = 520;
/** Kept in the island window's own storage: the tip shows once per PC. */
export const TIP_KEY = "nova.island.tuckTipSeen";

/** What brings the island out of the edge by itself, and lights the lip up first. */
export type TuckAlert = "call" | "notice";

type Tip = "unseen" | "out" | "in" | "seen";

type TipStorage = Pick<Storage, "getItem" | "setItem">;

function islandStorage(): TipStorage | null {
  try {
    return window.localStorage;
  } catch {
    return null;
  }
}

export interface Tuck {
  /** Slid into the edge (or about to come out, while the lip lights up). */
  tucked: boolean;
  /** The first time it goes in: "Fahr mit dem Zeiger an den Rand ...". */
  tip: boolean;
  /** The lip lights up in this alert's color, just before the island comes out. */
  flash: TuckAlert | null;
}

/**
 * `wanted`: a window lies under the island and nothing needs it out. `alert`: what is
 * bringing it out right now, if anything (left out while the pointer is on it).
 */
export function useTuck(wanted: boolean, alert: TuckAlert | null, storage: TipStorage | null = islandStorage()): Tuck {
  const settled = useSettled(wanted, TUCK_AFTER_MS);
  const [tip, setTip] = useState<Tip>(() => (storage?.getItem(TIP_KEY) ? "seen" : "unseen"));

  // The very first time: say how to get it back, with the island still out, then go in.
  useEffect(() => {
    if (!settled || tip !== "unseen") return;
    storage?.setItem(TIP_KEY, "1");
    setTip("out");
  }, [settled, tip, storage]);
  useEffect(() => {
    if (tip !== "out" && tip !== "in") return;
    const timer = setTimeout(() => setTip(tip === "out" ? "in" : "seen"), tip === "out" ? TIP_OUT_MS : TIP_IN_MS);
    return () => clearTimeout(timer);
  }, [tip]);
  const tucked = settled && (tip === "in" || tip === "seen");

  // Brought out by a call or a notification: the lip lights up first, then out it comes.
  // Worked out during render, so the island never starts out before the flash.
  const [flash, setFlash] = useState<TuckAlert | null>(null);
  const [wasTucked, setWasTucked] = useState(tucked);
  if (wasTucked !== tucked) {
    setWasTucked(tucked);
    if (!tucked && alert) setFlash(alert);
  }
  useEffect(() => {
    if (!flash) return;
    const timer = setTimeout(() => setFlash(null), FLASH_MS);
    return () => clearTimeout(timer);
  }, [flash]);

  return { tucked: tucked || flash !== null, tip: settled && (tip === "out" || tip === "in"), flash };
}
