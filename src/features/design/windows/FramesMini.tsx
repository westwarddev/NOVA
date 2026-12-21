import { Minus, Plus, Search, Square, X } from "lucide-react";
import { type CSSProperties, useState } from "react";
import { type FramesLook, type Wear, wearOf } from "./frames";
import "./all-windows.css";

type Sample = "notes" | "browser";
const NAMES: Record<Sample, string> = { notes: "Notizen", browser: "Browser" };
const ROUND: Record<number, string> = { 1: "0px", 2: "8px", 3: "4px" };

/** A sample window's frame, corners and title bar as CSS; what is missing stays as Windows draws it. */
function styleOf(wear: Wear): CSSProperties {
  return {
    "--aw-border": wear.border === "none" ? "transparent" : (wear.border ?? undefined),
    "--aw-round": wear.corners === null ? undefined : ROUND[wear.corners],
    "--aw-bar": wear.title?.back,
    "--aw-ink": wear.title?.text,
  } as CSSProperties;
}

const BORDERS: Record<FramesLook["border"], string> = { windows: "Rahmen wie Windows", accent: "Rahmen im Akzent", own: "Rahmen in eigener Farbe" };
const CORNERS: Record<FramesLook["corners"], string> = { windows: "Ecken wie Windows", round: "runde Ecken", slight: "leicht runde Ecken", square: "eckige Ecken" };
const TITLES: Record<FramesLook["titleBar"], string> = { windows: "Titelleiste wie Windows", dark: "dunkle Titelleiste", accent: "Titelleiste im Akzent", own: "Titelleiste in eigener Farbe" };

/**
 * A small desktop with two windows: one whose title bar Windows draws, and one that draws its
 * own (as browsers do), where only frame and corners change. A click brings a window to the front.
 */
export function FramesMini({ look, accent, wallpaper }: { look: FramesLook; accent: string; wallpaper: string | null }) {
  const [front, setFront] = useState<Sample>("notes");
  return (
    <div role="group" aria-label={`Vorschau: ${BORDERS[look.border]}, ${CORNERS[look.corners]}, ${TITLES[look.titleBar]}`} className="aw-screen" style={wallpaper ? { backgroundImage: `url("${wallpaper}")` } : undefined}>
      {(["browser", "notes"] as const).map((sample) => {
        const active = front === sample;
        return (
          <button
            key={sample}
            type="button"
            aria-pressed={active}
            aria-label={`${NAMES[sample]} nach vorn holen`}
            onClick={() => setFront(sample)}
            data-window={sample}
            data-front={active || undefined}
            className="aw-window"
            style={styleOf(wearOf(look, accent, active))}
          >
            {sample === "notes" ? <Notes /> : <Browser />}
          </button>
        );
      })}
    </div>
  );
}

function Buttons() {
  return (
    <span className="aw-buttons">
      <Minus />
      <Square />
      <X />
    </span>
  );
}

function Notes() {
  return (
    <span aria-hidden className="aw-body">
      <span className="aw-bar">
        <i className="aw-app" />
        <span className="aw-title">Notizen</span>
        <Buttons />
      </span>
      <span className="aw-page">
        <i style={{ width: "46%" }} data-strong />
        <i style={{ width: "88%" }} />
        <i style={{ width: "74%" }} />
        <i style={{ width: "81%" }} />
        <i style={{ width: "38%" }} />
      </span>
    </span>
  );
}

/** Paints its own title bar, tabs and all: Windows' colours don't reach it. */
function Browser() {
  return (
    <span aria-hidden className="aw-body" data-own-bar>
      <span className="aw-bar">
        <span className="aw-tab">
          <i className="aw-app" />
          Browser
        </span>
        <Plus className="aw-plus" />
        <Buttons />
      </span>
      <span className="aw-address">
        <Search />
      </span>
      <span className="aw-page aw-tiles">
        <b />
        <b />
        <b />
      </span>
    </span>
  );
}

/** A corner of a window, for the corner cards. */
export function CornerPicture({ round }: { round: string }) {
  return (
    <span className="aw-corner">
      <span style={{ borderTopLeftRadius: round }} />
    </span>
  );
}

/** A title bar, for the title bar cards. */
export function BarPicture({ back, text }: { back: string; text: string }) {
  return (
    <span className="aw-strip" style={{ "--aw-bar": back, "--aw-ink": text } as CSSProperties}>
      <span>
        <i />
        <Buttons />
      </span>
    </span>
  );
}
