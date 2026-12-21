import { Minus, Plus, SquarePlus, Undo2, X } from "lucide-react";
import { type KeyboardEvent, type PointerEvent, useRef, useState } from "react";
import { SegmentedControl } from "@/components/settings-kit";
import { Button, IconButton } from "@/components/ui/Button";
import { cn } from "@/lib/cn";
import { type Area, areaBetween, type Corner, growArea, meant, MOST_BARS, moveArea, pullCorner, type Shot, type ShotEdit } from "./shot";

type Tool = "black" | "crop";
type Point = { x: number; y: number };
/** What the mouse is doing: drawing something new, or moving or resizing a bar (its number) or the crop. */
type Drag = { kind: "draw"; from: Point } | { kind: "move" | Corner; which: number | "crop"; from: Point; before: Area };

const ZOOMS = [1, 1.5, 2, 3, 4] as const;
/** The fourth corner holds the ✕. */
const CORNERS: Partial<Record<Corner, string>> = {
  nw: "-top-1.5 -left-1.5 cursor-nwse-resize",
  sw: "-bottom-1.5 -left-1.5 cursor-nesw-resize",
  se: "-right-1.5 -bottom-1.5 cursor-nwse-resize",
};
/** One press of an arrow key. */
const STEP = 0.01;

const percent = (area: Area) => ({ left: `${area.x * 100}%`, top: `${area.y * 100}%`, width: `${area.width * 100}%`, height: `${area.height * 100}%` });

function Corners() {
  return (Object.keys(CORNERS) as Corner[]).map((corner) => (
    <span key={corner} data-corner={corner} aria-hidden className={cn("absolute z-10 size-3 rounded-full border-2 border-accent bg-white shadow-[0_1px_4px_rgb(0_0_0/0.6)]", CORNERS[corner])} />
  ));
}

/**
 * The picture, big, with black bars and a crop drawn right on it. What the bars cover here is
 * what Rust paints black before anything leaves the PC.
 */
export function ShotEditor({ shot, edit, onChange, disabled = false }: { shot: Shot; edit: ShotEdit; onChange: (edit: ShotEdit) => void; disabled?: boolean }) {
  const stage = useRef<HTMLDivElement>(null);
  const [tool, setTool] = useState<Tool>("black");
  const [zoom, setZoom] = useState(0);
  const [drag, setDrag] = useState<Drag | null>(null);
  const [draft, setDraft] = useState<Area | null>(null);
  const [chosen, setChosen] = useState<number | "crop" | null>(null);
  const [past, setPast] = useState<ShotEdit[]>([]);

  const commit = (next: ShotEdit) => {
    setPast((before) => [...before.slice(-40), edit]);
    onChange(next);
  };
  const undo = () => {
    const before = past.at(-1);
    if (!before) return;
    setPast(past.slice(0, -1));
    setChosen(null);
    onChange(before);
  };
  const at = (event: PointerEvent): Point => {
    const box = stage.current!.getBoundingClientRect();
    return { x: (event.clientX - box.left) / box.width, y: (event.clientY - box.top) / box.height };
  };
  const replaced = (which: number | "crop", area: Area): ShotEdit => (which === "crop" ? { ...edit, crop: area } : { ...edit, black: edit.black.map((bar, i) => (i === which ? area : bar)) });
  const remove = (which: number | "crop") => {
    setChosen(null);
    commit(which === "crop" ? { ...edit, crop: null } : { ...edit, black: edit.black.filter((_, i) => i !== which) });
  };
  const add = (area: Area) => {
    if (tool === "crop") {
      setChosen("crop");
      commit({ ...edit, crop: area });
    } else if (edit.black.length < MOST_BARS) {
      setChosen(edit.black.length);
      commit({ ...edit, black: [...edit.black, area] });
    }
  };

  const down = (event: PointerEvent<HTMLDivElement>) => {
    if (disabled || event.button !== 0) return;
    const target = event.target as HTMLElement;
    if (target.closest("[data-remove]")) return;
    const holder = target.closest<HTMLElement>("[data-area]");
    const from = at(event);
    const which = holder ? (holder.dataset.area === "crop" ? "crop" : Number(holder.dataset.area)) : null;
    stage.current?.setPointerCapture?.(event.pointerId);
    if (which !== null) {
      const before = which === "crop" ? edit.crop : edit.black[which];
      if (!before) return;
      setChosen(which);
      setDrag({ kind: (target.dataset.corner as Corner | undefined) ?? "move", which, from, before });
      setDraft(before);
      return;
    }
    setChosen(null);
    setDrag({ kind: "draw", from });
  };
  const move = (event: PointerEvent<HTMLDivElement>) => {
    if (!drag) return;
    const to = at(event);
    if (drag.kind === "draw") setDraft(areaBetween(drag.from, to));
    else if (drag.kind === "move") setDraft(moveArea(drag.before, to.x - drag.from.x, to.y - drag.from.y));
    else setDraft(pullCorner(drag.before, drag.kind, to));
  };
  const up = () => {
    if (drag && draft && stage.current) {
      const fine = meant(draft, stage.current.getBoundingClientRect());
      if (drag.kind === "draw") {
        if (fine) add(draft);
      } else if (fine && draft !== drag.before) commit(replaced(drag.which, draft));
    }
    setDrag(null);
    setDraft(null);
  };
  const cancel = () => {
    setDrag(null);
    setDraft(null);
  };

  const keys = (event: KeyboardEvent, which: number | "crop", area: Area) => {
    if (disabled) return;
    if (event.key === "Delete" || event.key === "Backspace") {
      event.preventDefault();
      remove(which);
      return;
    }
    const dx = event.key === "ArrowRight" ? STEP : event.key === "ArrowLeft" ? -STEP : 0;
    const dy = event.key === "ArrowDown" ? STEP : event.key === "ArrowUp" ? -STEP : 0;
    if (!dx && !dy) return;
    event.preventDefault();
    commit(replaced(which, event.shiftKey ? growArea(area, dx, dy) : moveArea(area, dx, dy)));
  };

  const shown = (which: number | "crop", area: Area) => (drag && drag.kind !== "draw" && drag.which === which && draft ? draft : area);
  const crop = drag?.kind === "draw" && tool === "crop" && draft ? draft : edit.crop ? shown("crop", edit.crop) : null;
  const factor = ZOOMS[zoom]!;
  const ratio = shot.width / shot.height;

  return (
    <div>
      <div className="mb-3 flex flex-wrap items-center gap-2">
        <SegmentedControl<Tool>
          label="Werkzeug"
          value={tool}
          onChange={setTool}
          options={[
            { value: "black", label: "Schwärzen" },
            { value: "crop", label: "Zuschneiden" },
          ]}
        />
        <IconButton label={tool === "black" ? "Schwarzen Balken einfügen" : "Ausschnitt einfügen"} disabled={disabled} onClick={() => add(tool === "black" ? { x: 0.35, y: 0.46, width: 0.3, height: 0.08 } : { x: 0.1, y: 0.1, width: 0.8, height: 0.8 })}>
          <SquarePlus size={16} aria-hidden />
        </IconButton>
        <Button size="sm" variant="ghost" icon={<Undo2 size={14} aria-hidden />} disabled={disabled || past.length === 0} onClick={undo}>
          Rückgängig
        </Button>
        <span className="flex-1" />
        <div role="group" aria-label="Vergrößerung" className="flex items-center gap-0.5 rounded-full border border-white/[0.08] bg-black/25 p-0.5">
          <IconButton size="sm" label="Kleiner" disabled={zoom === 0} onClick={() => setZoom(zoom - 1)}>
            <Minus size={14} aria-hidden />
          </IconButton>
          <span className="min-w-11 text-center text-[12px] text-fg-muted tabular-nums">{Math.round(factor * 100)} %</span>
          <IconButton size="sm" label="Größer" disabled={zoom === ZOOMS.length - 1} onClick={() => setZoom(zoom + 1)}>
            <Plus size={14} aria-hidden />
          </IconButton>
        </div>
      </div>

      {/* The padding leaves room for the handles at the picture's edges. */}
      <div className="max-h-[min(52vh,520px)] overflow-auto rounded-[18px] border border-line bg-[repeating-conic-gradient(rgb(255_255_255/0.035)_0_25%,transparent_0_50%)] bg-black/35 bg-[length:18px_18px] p-2.5">
        <div
          ref={stage}
          data-testid="shot-stage"
          onPointerDown={down}
          onPointerMove={move}
          onPointerUp={up}
          onPointerCancel={cancel}
          className={cn("relative mx-auto touch-none select-none", disabled ? "cursor-default" : "cursor-crosshair")}
          style={{ width: `calc(min(100%, (min(52vh, 520px) - 22px) * ${ratio.toFixed(4)}) * ${factor})`, aspectRatio: `${shot.width} / ${shot.height}` }}
        >
          <img src={shot.preview} alt={`Dein Bild: ${shot.label}`} draggable={false} className="absolute inset-0 size-full" />
          {crop && (
            <div aria-hidden className="pointer-events-none absolute inset-0 overflow-hidden">
              <div className="absolute shadow-[0_0_0_4000px_rgb(6_8_14/0.72)]" style={percent(crop)} />
            </div>
          )}
          {edit.black.map((bar, index) => {
            const area = shown(index, bar);
            const active = chosen === index;
            return (
              <div key={index} data-area={index} className={cn("group absolute", tool === "crop" && "pointer-events-none")} style={percent(area)}>
                <button
                  type="button"
                  aria-label={`Schwarzer Balken ${index + 1}. Pfeiltasten verschieben ihn, mit Umschalt ändern sie die Größe, Entf löscht ihn.`}
                  disabled={disabled}
                  onFocus={() => setChosen(index)}
                  onKeyDown={(event) => keys(event, index, bar)}
                  className={cn("absolute inset-0 cursor-move bg-black outline-none", active && tool === "black" ? "ring-2 ring-accent" : "ring-1 ring-white/25")}
                />
                {!disabled && tool === "black" && (
                  <button
                    type="button"
                    data-remove
                    aria-label={`Balken ${index + 1} löschen`}
                    title="Löschen"
                    onClick={() => remove(index)}
                    className={cn(
                      "absolute -top-3 -right-3 z-20 flex size-6 cursor-pointer items-center justify-center rounded-full bg-white text-black shadow-[0_2px_8px_rgb(0_0_0/0.5)] transition-opacity focus-visible:opacity-100",
                      active ? "opacity-100" : "opacity-0 group-hover:opacity-100",
                    )}
                  >
                    <X size={13} strokeWidth={2.5} aria-hidden />
                  </button>
                )}
                {active && !disabled && tool === "black" && <Corners />}
              </div>
            );
          })}
          {crop && edit.crop && drag?.kind !== "draw" && (
            <div data-area={tool === "crop" ? "crop" : undefined} className={cn("absolute", tool !== "crop" && "pointer-events-none")} style={percent(crop)}>
              <button
                type="button"
                aria-label="Ausschnitt. Pfeiltasten verschieben ihn, mit Umschalt ändern sie die Größe, Entf hebt ihn auf."
                disabled={disabled || tool !== "crop"}
                onFocus={() => setChosen("crop")}
                onKeyDown={(event) => keys(event, "crop", edit.crop!)}
                className="absolute inset-0 cursor-move rounded-[2px] border-2 border-accent outline-none focus-visible:ring-2 focus-visible:ring-white/60"
              />
              {tool === "crop" && !disabled && (
                <>
                  <button type="button" data-remove aria-label="Ausschnitt aufheben" title="Ganzes Bild" onClick={() => remove("crop")} className="absolute -top-3 -right-3 z-20 flex size-6 cursor-pointer items-center justify-center rounded-full bg-white text-black shadow-[0_2px_8px_rgb(0_0_0/0.5)]">
                    <X size={13} strokeWidth={2.5} aria-hidden />
                  </button>
                  <Corners />
                </>
              )}
            </div>
          )}
          {drag?.kind === "draw" && draft && <div aria-hidden className={cn("pointer-events-none absolute", tool === "black" ? "bg-black ring-2 ring-accent" : "border-2 border-accent")} style={percent(draft)} />}
        </div>
      </div>
      <p className="mt-2 text-[12px] leading-relaxed text-fg-subtle">
        {tool === "black" ? "Zieh mit der Maus über alles, was keiner sehen soll. Geschwärztes ist im verschickten Bild wirklich weg." : "Zieh über den Teil, den du zeigen willst. Der Rest wird abgeschnitten."}
      </p>
    </div>
  );
}

/** The picture exactly as it goes out: cut, with its black bars. */
export function EditedPicture({ shot, edit, most, className }: { shot: Shot; edit: ShotEdit; /** At most this big on the page (px). */ most: { width: number; height: number }; className?: string }) {
  const crop = edit.crop ?? { x: 0, y: 0, width: 1, height: 1 };
  const inside = (area: Area): Area => ({ x: (area.x - crop.x) / crop.width, y: (area.y - crop.y) / crop.height, width: area.width / crop.width, height: area.height / crop.height });
  const whole = inside({ x: 0, y: 0, width: 1, height: 1 });
  const ratio = (shot.width * crop.width) / (shot.height * crop.height);
  return (
    <div role="img" aria-label={`So kommt es an: ${shot.label}`} className={cn("relative overflow-hidden bg-black", className)} style={{ aspectRatio: String(ratio), width: `min(100%, ${Math.round(Math.min(most.width, most.height * ratio))}px)` }}>
      <img src={shot.preview} alt="" draggable={false} className="absolute max-w-none" style={percent(whole)} />
      {edit.black.map((bar, index) => (
        <span key={index} className="absolute bg-black" style={percent(inside(bar))} />
      ))}
    </div>
  );
}
