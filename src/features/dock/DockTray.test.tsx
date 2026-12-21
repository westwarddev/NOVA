import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { act, fireEvent, render, screen } from "@testing-library/react";
import type { ReactNode } from "react";
import { afterEach, describe, expect, it, vi } from "vitest";
import { badgeText, DOCK_TRAY_KEY, DockTray, SAMPLE_TRAY, splitTray, type TrayItem, trayLabel, useDockTray } from "./DockTray";

const item = (id: string, extra: Partial<TrayItem> = {}): TrayItem => ({ id, name: id, tooltip: id, icon: null, badge: null, hidden: false, live: true, ...extra });

const wrap = (node: ReactNode) => <QueryClientProvider client={new QueryClient({ defaultOptions: { queries: { retry: false } } })}>{node}</QueryClientProvider>;

afterEach(() => {
  vi.useRealTimers();
});

describe("the dock's tray", () => {
  it("keeps the taskbar's icons in the row, then those with a count", () => {
    const items = [item("a", { hidden: true }), item("b"), item("c", { hidden: true, badge: 2 }), item("d"), item("e", { hidden: true })];
    const { row, more } = splitTray(items, 3);
    // In the order given, not in the order chosen.
    expect(row.map((i) => i.id)).toEqual(["b", "c", "d"]);
    expect(more.map((i) => i.id)).toEqual(["a", "e"]);
    // Room to spare: the overflow's other icons still wait behind "^", as on the taskbar.
    expect(splitTray(items, 10).more.map((i) => i.id)).toEqual(["a", "e"]);
    // Too little room: the taskbar's own come first.
    expect(splitTray(items, 1).row.map((i) => i.id)).toEqual(["b"]);
    expect(splitTray(items, 0).row).toEqual([]);
    expect(splitTray(items, Number.NaN).more).toHaveLength(5);
    // The user's pinned icons get a place like the taskbar's own.
    expect(splitTray(items, 4, ["e"]).row.map((i) => i.id)).toEqual(["b", "c", "d", "e"]);
    expect(splitTray(items, 3, ["e"]).row.map((i) => i.id)).toEqual(["b", "d", "e"]);
  });

  it("writes counts and labels", () => {
    expect(badgeText(3)).toBe("3");
    expect(badgeText(100)).toBe("99+");
    expect(trayLabel(item("x", { tooltip: " OneDrive – Persönlich \n\n Nicht angemeldet " }))).toBe("OneDrive – Persönlich, Nicht angemeldet");
    expect(trayLabel(item("x", { name: "Steam", tooltip: "  " }))).toBe("Steam");
  });

  it("shows samples as a picture, without buttons", () => {
    const onClick = vi.fn();
    const { container, rerender } = render(wrap(<DockTray items={[]} preview onClick={onClick} max={2} />));
    expect(container.querySelectorAll(".nova-dock-tray-icon")).toHaveLength(2);
    expect(container.querySelector("button")).toBeNull();
    // The samples' counts and the "^" for the rest, with a dot: one of them counts too.
    expect(screen.getByText("3")).toBeInTheDocument();
    expect(screen.getByRole("img", { name: `Weitere Symbole (${SAMPLE_TRAY.length - 2})` })).toBeInTheDocument();
    expect(container.querySelector(".nova-dock-tray-dot")).not.toBeNull();
    // With one more place, the icon with the count comes into the row; the rest stay behind "^".
    rerender(wrap(<DockTray items={[]} preview onClick={onClick} max={6} />));
    expect(screen.getByText("12")).toBeInTheDocument();
    expect(container.querySelectorAll(".nova-dock-tray-icon")).toHaveLength(3);
    expect(container.querySelector(".nova-dock-tray-dot")).toBeNull();
  });

  it("is nothing without icons", () => {
    const { container } = render(<DockTray items={[]} />);
    expect(container.firstChild).toBeNull();
  });

  it("passes clicks and right clicks on, a double click as one click", () => {
    vi.useFakeTimers();
    const onClick = vi.fn();
    render(<DockTray items={[item("chat", { name: "Chat", tooltip: "Chat – 3 ungelesene Nachrichten", badge: 3 })]} onClick={onClick} />);
    const chat = screen.getByRole("button", { name: "Chat – 3 ungelesene Nachrichten" });
    expect(chat).toHaveTextContent("3");
    fireEvent.click(chat);
    fireEvent.click(chat);
    fireEvent.doubleClick(chat);
    expect(onClick).toHaveBeenCalledTimes(1);
    expect(onClick).toHaveBeenLastCalledWith("chat", "left");
    act(() => {
      vi.advanceTimersByTime(600);
    });
    fireEvent.click(chat);
    expect(onClick).toHaveBeenCalledTimes(2);
    const menu = fireEvent.contextMenu(chat);
    // The page's own menu stays shut; the app's opens.
    expect(menu).toBe(false);
    expect(onClick).toHaveBeenLastCalledWith("chat", "right");
  });

  it("keeps the rest behind ^ and opens them in a popover", () => {
    const onClick = vi.fn();
    const onBusy = vi.fn();
    const items = [item("a"), item("b"), item("x"), item("c", { hidden: true, live: false, tooltip: "Spiele – synchronisiert" }), item("d", { hidden: true, badge: 120 })];
    const { rerender } = render(<DockTray items={items} onClick={onClick} onBusy={onBusy} max={3} />);
    expect(screen.queryByRole("dialog")).toBeNull();
    const more = screen.getByRole("button", { name: "Weitere Symbole (2)" });
    fireEvent.click(more);
    const popover = screen.getByRole("dialog", { name: "Weitere Symbole" });
    expect(onBusy).toHaveBeenLastCalledWith(true);
    expect(popover).toHaveTextContent("99+");
    // The hovered icon's tooltip below the grid.
    fireEvent.pointerEnter(screen.getByRole("button", { name: "Spiele – synchronisiert" }));
    expect(popover).toHaveTextContent("Spiele – synchronisiert");
    // A click there is the app's, and the popover closes.
    fireEvent.click(screen.getByRole("button", { name: "Spiele – synchronisiert" }));
    expect(onClick).toHaveBeenLastCalledWith("c", "left");
    expect(screen.queryByRole("dialog")).toBeNull();
    expect(onBusy).toHaveBeenLastCalledWith(false);
    // Open again: Escape, a click elsewhere and the pointer leaving the dock close it.
    fireEvent.click(more);
    fireEvent.keyDown(window, { key: "Escape" });
    expect(screen.queryByRole("dialog")).toBeNull();
    fireEvent.click(more);
    fireEvent.pointerDown(document.body);
    expect(screen.queryByRole("dialog")).toBeNull();
    fireEvent.click(more);
    rerender(<DockTray items={items} onClick={onClick} onBusy={onBusy} max={3} pointerGone={1} />);
    expect(screen.queryByRole("dialog")).toBeNull();
  });

  it("shows the app's tooltip over an icon", () => {
    render(<DockTray items={[item("cloud", { tooltip: "Cloud – Persönlich\nAuf dem neuesten Stand" })]} />);
    fireEvent.pointerEnter(screen.getByRole("button", { name: "Cloud – Persönlich, Auf dem neuesten Stand" }));
    expect(screen.getByRole("tooltip").textContent).toBe("Cloud – Persönlich\nAuf dem neuesten Stand");
    fireEvent.pointerLeave(screen.getByRole("button", { name: "Cloud – Persönlich, Auf dem neuesten Stand" }));
    expect(screen.queryByRole("tooltip")).toBeNull();
  });

  it("stands in a column at the side", () => {
    const { container } = render(<DockTray items={[item("a"), item("b")]} vertical />);
    expect(container.querySelector(".nova-dock-tray")).toHaveAttribute("data-vertical");
  });

  it("asks nothing while the tray is off", () => {
    function Probe() {
      const items = useDockTray(false);
      return <span>{items.length}</span>;
    }
    render(wrap(<Probe />));
    expect(screen.getByText("0")).toBeInTheDocument();
  });

  it("keeps the last icons while the dock is slid away, without asking", () => {
    const client = new QueryClient({ defaultOptions: { queries: { retry: false } } });
    client.setQueryData(DOCK_TRAY_KEY, [item("a"), item("b")]);
    function Probe({ keep }: { keep: boolean }) {
      const items = useDockTray(false, keep);
      return <span>{items.length}</span>;
    }
    const { rerender } = render(<QueryClientProvider client={client}><Probe keep /></QueryClientProvider>);
    // Gone, the bar would get narrower while it slides.
    expect(screen.getByText("2")).toBeInTheDocument();
    rerender(<QueryClientProvider client={client}><Probe keep={false} /></QueryClientProvider>);
    expect(screen.getByText("0")).toBeInTheDocument();
  });
});
