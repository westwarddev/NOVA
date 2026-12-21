/**
 * Arrow keys for every group of options (role "radiogroup") and every tab row (role "tablist"),
 * wherever they are drawn: ←/→/↑/↓ go to the neighbour, Home and End to the ends, and what one
 * lands on is chosen, as in any radio group. Groups that handle their keys themselves
 * (SegmentedControl, the Studio's tabs) have called preventDefault by then and are left alone.
 *
 * An option that asks something first (aria-haspopup), and every option of a group marked
 * `data-arrows="focus"` (choices with consequences), only gets the focus; Enter or Space choose it.
 * Inside `data-arrows="off"` the arrows mean something else (a piano's octave, a metronome's tempo)
 * and stay with it. The mark may sit on the group or on anything around it; the nearest counts.
 */

const GROUPS = { radio: "[role=radiogroup]", tab: "[role=tablist]" } as const;

function neighbour(key: string, at: number, count: number): number | null {
  if (key === "ArrowRight" || key === "ArrowDown") return (at + 1) % count;
  if (key === "ArrowLeft" || key === "ArrowUp") return (at - 1 + count) % count;
  if (key === "Home") return 0;
  if (key === "End") return count - 1;
  return null;
}

export function onArrowKey(event: KeyboardEvent): void {
  if (event.defaultPrevented || event.ctrlKey || event.altKey || event.metaKey || event.shiftKey) return;
  const from = event.target instanceof HTMLElement ? event.target : null;
  const role = from?.getAttribute("role");
  if (!from || (role !== "radio" && role !== "tab")) return;
  const rule = from.closest<HTMLElement>("[data-arrows]")?.dataset.arrows;
  if (rule === "off") return;
  const group = from.closest<HTMLElement>(GROUPS[role]);
  if (!group) return;
  const options = [...group.querySelectorAll<HTMLElement>(`[role=${role}]`)].filter(
    (option) => option.closest(GROUPS[role]) === group && !option.matches(":disabled, [aria-disabled=true]") && !option.closest("[inert], [hidden]"),
  );
  const at = options.indexOf(from);
  if (at === -1) return;
  const next = neighbour(event.key, at, options.length);
  if (next === null) return;
  // Also at the only option: the arrow belongs to the group, the page doesn't scroll away.
  event.preventDefault();
  const to = options[next]!;
  if (to === from) return;
  to.focus();
  if (rule !== "focus" && !to.hasAttribute("aria-haspopup")) to.click();
}

/** For a window's whole page, once at its start. Returns how to stop. */
export function installArrowKeys(): () => void {
  window.addEventListener("keydown", onArrowKey);
  return () => window.removeEventListener("keydown", onArrowKey);
}
