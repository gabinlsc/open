import { describe, expect, it } from "vitest";
import { close, dock, groupOf, HOME, isSplit, panelsIn, read, reopen, resize, WORKSPACES, type Node } from "./tree";

const sums = (n: Node): boolean => !isSplit(n) || (Math.abs(n.sizes.reduce((a, b) => a + b, 0) - 1) < 1e-9 && n.kids.every(sums));

describe("disposition des panneaux", () => {
  it("garde chaque panneau une seule fois, où qu'on le pose", () => {
    const before = panelsIn(HOME).sort();
    for (const side of ["center", "left", "right", "top", "bottom"] as const) {
      const n = dock(HOME, "history", "program", side);
      expect(panelsIn(n).sort()).toEqual(before);
      expect(sums(n)).toBe(true);
    }
  });
  it("détache un onglet de son propre groupe", () => {
    const n = dock(HOME, "effects", "effects", "right");
    expect(groupOf(n, "effects")!.tabs).toEqual(["effects"]);
    expect(panelsIn(n).length).toBe(panelsIn(HOME).length);
  });
  it("referme le vide laissé par un panneau", () => {
    const n = close(HOME, "mixer")!;
    expect(groupOf(n, "mixer")).toBeNull();
    expect(sums(n)).toBe(true);
    expect(groupOf(reopen(n, "mixer"), "mixer")).not.toBeNull();
  });
  it("ne réduit pas un panneau sous le minimum", () => {
    const n = resize(HOME, [], 0, -5, 0.1);
    expect(isSplit(n) && n.sizes[0]).toBeCloseTo(0.1);
    expect(sums(n)).toBe(true);
  });
  it("relit ce qu'il a écrit, et refuse le reste", () => {
    for (const w of WORKSPACES) expect(read(JSON.parse(JSON.stringify(w.root)))).toEqual(w.root);
    expect(read(null)).toBeNull();
    expect(read({ tabs: ["project"], on: "project" })).toBeNull();
    expect(read({ dir: "row", sizes: [1], kids: [{ tabs: ["inconnu"], on: "inconnu" }] })).toBeNull();
  });
});
