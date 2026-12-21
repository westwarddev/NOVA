import { getCurrentWindow } from "@tauri-apps/api/window";
import { type ReactNode, useEffect, useState } from "react";
import { flushDashboardSaves } from "@/features/dashboard/store";
import { noteDraft } from "@/features/productivity/store";
import { isDesktop } from "@/lib/native";
import { cn } from "@/lib/cn";

/** Whether the main window fills the screen (maximized or snapped full), kept up to date. */
export function useMaximized(): boolean {
  const [maximized, setMaximized] = useState(false);
  const desktop = isDesktop();

  useEffect(() => {
    if (!desktop) return;
    const win = getCurrentWindow();
    let disposed = false;
    let unlisten: (() => void) | undefined;

    const sync = () => {
      win.isMaximized().then((value) => !disposed && setMaximized(value), () => {});
    };
    sync();
    win.onResized(sync).then(
      (fn) => (disposed ? fn() : (unlisten = fn)),
      () => {},
    );
    return () => {
      disposed = true;
      unlisten?.();
    };
  }, [desktop]);
  return maximized;
}

/** Whether the main window has the focus, kept up to date. */
function useWindowFocused(): boolean {
  const [focused, setFocused] = useState(true);
  const desktop = isDesktop();

  useEffect(() => {
    if (!desktop) return;
    let disposed = false;
    let unlisten: (() => void) | undefined;
    getCurrentWindow()
      .onFocusChanged(({ payload }) => !disposed && setFocused(payload))
      .then(
        (fn) => (disposed ? fn() : (unlisten = fn)),
        () => {},
      );
    return () => {
      disposed = true;
      unlisten?.();
    };
  }, [desktop]);
  return focused;
}

/** The frameless main window's own buttons, wired to the window. */
export function WindowControls() {
  const maximized = useMaximized();
  const focused = useWindowFocused();
  const desktop = isDesktop();

  if (!desktop) return null;
  const win = getCurrentWindow();

  return (
    <TrafficLights
      maximized={maximized}
      active={focused}
      onMinimize={() => void win.minimize()}
      onToggleMaximize={() => void win.toggleMaximize()}
      onClose={() => {
        // Let in-flight saves finish before the window goes away.
        void Promise.allSettled([flushDashboardSaves(), noteDraft.flush()]).finally(() => void win.close());
      }}
    />
  );
}

type Tone = "minimize" | "maximize" | "close";

const TONES: Record<Tone, string> = {
  minimize: "bg-window-minimize",
  maximize: "bg-window-maximize",
  close: "bg-window-close",
};

/** While another window has the focus the dots are gray; the pointer brings their colors back. */
const RESTING_TONES: Record<Tone, string> = {
  minimize: "bg-white/20 group-hover/lights:bg-window-minimize group-focus-within/lights:bg-window-minimize",
  maximize: "bg-white/20 group-hover/lights:bg-window-maximize group-focus-within/lights:bg-window-maximize",
  close: "bg-white/20 group-hover/lights:bg-window-close group-focus-within/lights:bg-window-close",
};

/**
 * Three dots like on a Mac, in the places Windows users know: minimize, maximize and,
 * at the far right, close. Their signs show while the pointer or the keyboard is on the group.
 */
export function TrafficLights({
  maximized,
  active = true,
  onMinimize,
  onToggleMaximize,
  onClose,
}: {
  maximized: boolean;
  /** Whether the window has the focus. */
  active?: boolean;
  onMinimize: () => void;
  onToggleMaximize: () => void;
  onClose: () => void;
}) {
  return (
    <div data-active={active} className="group/lights flex h-full items-center gap-0.5 pr-4 pl-1">
      <Light label="Minimieren" tone="minimize" active={active} onClick={onMinimize}>
        <path d="M2.4 5h5.2" />
      </Light>
      <Light label={maximized ? "Wiederherstellen" : "Maximieren"} tone="maximize" active={active} onClick={onToggleMaximize}>
        {maximized ? (
          <path d="M4.5 1.9v2.6H1.9zM5.5 8.1V5.5h2.6z" fill="currentColor" stroke="none" />
        ) : (
          <path d="M2.3 5.7V2.3h3.4zM7.7 4.3v3.4H4.3z" fill="currentColor" stroke="none" />
        )}
      </Light>
      <Light label="Schließen" tone="close" active={active} onClick={onClose}>
        <path d="M3 3l4 4M7 3l-4 4" />
      </Light>
    </div>
  );
}

function Light({ label, tone, active, onClick, children }: { label: string; tone: Tone; active: boolean; onClick: () => void; children: ReactNode }) {
  return (
    <button
      type="button"
      aria-label={label}
      title={label}
      onClick={onClick}
      className="grid size-[22px] place-items-center rounded-full outline-none focus-visible:ring-2 focus-visible:ring-white/55"
    >
      <span
        className={cn(
          "grid size-[13px] place-items-center rounded-full text-black/60 transition-[filter,background-color] duration-150 active:brightness-75",
          "shadow-[inset_0_0_0_0.5px_rgb(0_0_0/0.22),0_0.5px_1.5px_rgb(0_0_0/0.3)]",
          active ? TONES[tone] : RESTING_TONES[tone],
        )}
      >
        <svg
          width="9"
          height="9"
          viewBox="0 0 10 10"
          fill="none"
          stroke="currentColor"
          strokeWidth="1.3"
          strokeLinecap="round"
          className="opacity-0 transition-opacity duration-150 group-focus-within/lights:opacity-100 group-hover/lights:opacity-100"
          aria-hidden
        >
          {children}
        </svg>
      </span>
    </button>
  );
}
