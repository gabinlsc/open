import { describe, expect, it, vi } from "vitest";
import type { Snapshot } from "./api";
import { dropAt } from "./components/LayerPanel";
import { weight } from "./components/panels/ExportPanel";
import { setLang } from "./i18n";
import { spaceAfter, useStore } from "./store";

const etat = (o: Partial<Record<keyof Snapshot, unknown>>) => ({ seq: 1, tool: "hand", layers: [], activeLayerId: null, filter: null, ...o }) as unknown as Snapshot;

describe("état de l'application", () => {
  it("ignore un état plus ancien arrivé en retard", () => {
    const { apply } = useStore.getState();
    apply(etat({ seq: 5, tool: "brush" }));
    apply(etat({ seq: 4, tool: "hand" }));
    expect(useStore.getState().snapshot?.tool).toBe("brush");
    apply(etat({ seq: 6, tool: "hand" }));
    expect(useStore.getState().snapshot?.tool).toBe("hand");
  });

  it("suit l'outil et le calque choisis", () => {
    expect(spaceAfter("retouch", etat({}), etat({ tool: "brush" }))).toBe("paint");
    const texte = etat({ tool: "move", activeLayerId: 2, layers: [{ id: 2, text: {} }] });
    expect(spaceAfter("retouch", etat({ tool: "move", activeLayerId: 1 }), texte)).toBe("text");
    // On ne quitte pas l'export parce qu'un calque a été touché.
    expect(spaceAfter("export", etat({ tool: "move", activeLayerId: 1 }), texte)).toBe("export");
  });
});

describe("pile des calques", () => {
  const lignes = [
    { id: 1, group: false, top: 0, height: 40 },
    { id: 2, group: true, top: 40, height: 40 },
  ];
  it("dit où le calque glissé va tomber", () => {
    expect(dropAt(lignes, 5)).toEqual({ target: 1, place: "above" });
    expect(dropAt(lignes, 35)).toEqual({ target: 1, place: "below" });
    expect(dropAt(lignes, 60)).toEqual({ target: 2, place: "into" });
    expect(dropAt(lignes, 500)).toEqual({ target: 2, place: "below" });
    expect(dropAt([], 5)).toBeNull();
  });
});

describe("poids d'un fichier", () => {
  it("se lit d'un coup d'œil", () => {
    setLang("fr");
    vi.stubGlobal("document", { documentElement: { lang: "fr" } });
    expect([weight(900), weight(43_114), weight(4_846_975)]).toEqual(["900 o", "43 Ko", "4,8 Mo"]);
    vi.unstubAllGlobals();
  });
});
