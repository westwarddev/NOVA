import { useCallback, useEffect, useMemo } from "react";
import { cornersOf, materialOf, type NovaDesign } from "@/design/design";
import type { Heights } from "@/features/desktop/arrange";
import { DesktopCanvas } from "@/features/desktop/DesktopCanvas";
import type { DesktopDress } from "@/features/desktop/DesktopWidgetView";
import { arrange, layoutOf, useDesktopStatus } from "@/features/desktop/store";
import type { DesktopLayout } from "@/features/desktop/types";
import { WallDataContext } from "@/features/desktop/wall/parts";
import { useWallFrom } from "@/features/desktop/wallpaper";
import { useSettings } from "@/stores/settings";
import { onStage, setDeskStage, STAGE, shownDisplay, useDeskStage } from "./stage";

interface DeskOnStageProps {
  /** What lies behind them: a picture's address, or a plain colour. */
  ground: string;
  design: NovaDesign;
  /** The Desktop tab is open: they can be moved, stretched and taken off right here. */
  editing: boolean;
}

/** The desktop's widgets on the studio's stage, behind NOVA's window, each where it lies on the real desktop. */
export function DeskOnStage({ ground, design, editing }: DeskOnStageProps) {
  const { status, ready } = useDesktopStatus();
  const { display: chosen, picked, peek } = useDeskStage();
  const name = useSettings((s) => s.displayName);
  const wall = useWallFrom(ground);
  const display = shownDisplay(status.displays, chosen);
  const key = display?.key ?? chosen;
  const dress: DesktopDress = useMemo(() => ({ material: materialOf(design), corners: cornersOf(design) }), [design]);
  const known = useMemo(() => ({ name }), [name]);
  const stage = useMemo(() => (display ? onStage(display, design.dock) : null), [display, design.dock]);
  const whole = useMemo(() => (stage ? { x: -stage.free.x, y: -stage.free.y, w: stage.width, h: stage.height } : null), [stage]);
  const keep = useCallback((heights: Heights) => setDeskStage({ heights }), []);
  const pick = useCallback((id: string | null) => setDeskStage({ picked: id }), []);
  const change = useCallback((layout: DesktopLayout, tag?: string) => void arrange(key, layout, tag), [key]);
  useEffect(() => setDeskStage({ wall }), [wall]);
  useEffect(() => setDeskStage({ room: stage?.room ?? null }), [stage]);
  useEffect(() => {
    if (!editing) setDeskStage({ picked: null, peek: null });
  }, [editing]);

  // Switched off they only show where they are arranged.
  if (!ready || !stage || !whole || !(editing || status.prefs.enabled)) return null;
  const layout = peek ?? layoutOf(status, key);
  return (
    <WallDataContext.Provider value={known}>
      <div
        className="absolute top-0 left-0 origin-top-left"
        data-desk={editing ? "editing" : ""}
        style={{ width: stage.width, height: stage.height, transform: `scale(${STAGE.w / stage.width})` }}
        inert={!editing}
        onPointerDown={() => editing && pick(null)}
      >
        <div className="absolute" style={{ left: stage.free.x, top: stage.free.y }}>
          <DesktopCanvas
            layout={layout}
            room={stage.room}
            display={whole}
            wall={wall}
            dress={dress}
            preview
            editing={editing && !peek}
            hair={2}
            picked={peek ? null : picked}
            onPick={pick}
            onChange={change}
            onHeights={peek ? undefined : keep}
          />
        </div>
        {editing && layout.widgets.length === 0 && (
          <p className="absolute top-[40%] left-1/2 w-[520px] -translate-x-1/2 rounded-[22px] bg-black/45 px-8 py-6 text-center text-[22px] leading-snug text-white/85">
            <b className="block font-semibold text-white">Hier ist noch Platz</b>
            Wähl rechts eine Anordnung oder such dir einzelne Widgets aus.
          </p>
        )}
      </div>
    </WallDataContext.Provider>
  );
}
