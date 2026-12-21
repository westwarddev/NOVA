import { describe, expect, it } from "vitest";
import type { DockWidget } from "../types";
import { groupStacks, normalizeStacks, stackNeighbour, stackOf, stackWithNeighbour, unstack } from "./stacks";
import { tuneOf } from "./WidgetTune";

const w = (id: string, zone: DockWidget["zone"] = "tail", config: Record<string, unknown> = {}, index = 0): DockWidget => ({ id, kind: id, zone, index, size: "s", config });

describe("widget stacks", () => {
  it("groups neighbours that share a stack and leaves the rest alone", () => {
    const list = [w("a"), w("b", "tail", { _stack: "x" }), w("c", "tail", { _stack: "x" }), w("d")];
    expect(groupStacks(list).map((g) => g.map((x) => x.id))).toEqual([["a"], ["b", "c"], ["d"]]);
  });

  it("stacks a widget with the next one in its place, else the one before", () => {
    const list = [w("a"), w("b"), w("lead", "lead")];
    expect(stackNeighbour(list, "a")?.id).toBe("b");
    expect(stackNeighbour(list, "b")?.id).toBe("a");
    expect(stackNeighbour(list, "lead")).toBeNull();
  });

  it("never stacks across places or app slots", () => {
    const list = [w("a", "apps", {}, 0), w("b", "apps", {}, 2)];
    expect(stackNeighbour(list, "a")).toBeNull();
  });

  it("joins two widgets into one stack, side by side", () => {
    const list = [w("a"), w("x", "lead"), w("b")];
    const next = stackWithNeighbour(list, "a");
    expect(next.map((x) => x.id)).toEqual(["a", "b", "x"]);
    expect(stackOf(next[0]!)).toBe(stackOf(next[1]!));
    expect(stackOf(next[2]!)).toBeNull();
  });

  it("grows an existing stack instead of making a second one", () => {
    const list = stackWithNeighbour([w("a"), w("b"), w("c")], "a");
    const next = stackWithNeighbour(list, "b");
    expect(new Set(next.map(stackOf))).toEqual(new Set([stackOf(list[0]!)]));
    expect(groupStacks(next)).toHaveLength(1);
  });

  it("unstacks: the widget stands after the stack, a stack of one dissolves", () => {
    const list = stackWithNeighbour([w("a"), w("b")], "a");
    const next = unstack(list, "a");
    expect(next.map((x) => x.id)).toEqual(["b", "a"]);
    expect(next.every((x) => stackOf(x) === null)).toBe(true);
    expect(next.every((x) => !("_stack" in x.config))).toBe(true);
  });
});

describe("stacks after any change", () => {
  it("puts a stack split by a drop back together where its first member is", () => {
    const list = [w("a", "tail", { _stack: "x" }), w("new"), w("b", "tail", { _stack: "x" }), w("c")];
    const next = normalizeStacks(list);
    expect(next.map((x) => x.id)).toEqual(["a", "b", "new", "c"]);
    expect(groupStacks(next).map((g) => g.length)).toEqual([2, 1, 1]);
  });

  it("frees a member left alone (the other was removed or dragged elsewhere)", () => {
    expect(normalizeStacks([w("a", "tail", { _stack: "x" }), w("b")]).every((x) => stackOf(x) === null)).toBe(true);
    const moved = normalizeStacks([w("a", "lead", { _stack: "x" }), w("b", "tail", { _stack: "x" })]);
    expect(moved.every((x) => stackOf(x) === null)).toBe(true);
  });

  it("unstacks a lone member where it stands", () => {
    const list = [w("a", "tail", { _stack: "x" }), w("b")];
    expect(unstack(list, "a").map((x) => [x.id, stackOf(x)])).toEqual([["a", null], ["b", null]]);
  });
});

describe("a widget's own look", () => {
  it("reads only valid colours and styles", () => {
    expect(tuneOf(w("a", "tail", { _accent: "#ff00aa", _style: "bold" }))).toEqual({ accent: "#ff00aa", style: "bold", stack: null });
    expect(tuneOf(w("a", "tail", { _accent: "red; background: url(x)", _style: "weird" }))).toEqual({ accent: null, style: "glass", stack: null });
  });
});
