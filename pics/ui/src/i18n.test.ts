import { describe, expect, it } from "vitest";
import { hasEnglish, setLang, t, tm } from "./i18n";

// Chaque texte d'interface passé à t()/tr() doit avoir sa traduction anglaise : ce test échoue sinon,
// pour qu'une nouvelle boîte de dialogue ne reste pas en français en mode anglais.
const sources = import.meta.glob(["./components/**/*.tsx", "./App.tsx", "./store.ts", "./actions.ts"], {
  query: "?raw",
  import: "default",
  eager: true,
}) as Record<string, string>;

function literals(): string[] {
  const out = new Set<string>();
  const one = /\bt(?:r)?\(\s*"((?:[^"\\]|\\.)*)"\s*[,)]/g;
  const ternary = /\bt(?:r)?\([^()]*?\?\s*"((?:[^"\\]|\\.)*)"\s*:\s*"((?:[^"\\]|\\.)*)"\s*\)/g;
  for (const src of Object.values(sources)) {
    for (const m of src.matchAll(one)) out.add(JSON.parse(`"${m[1]}"`));
    for (const m of src.matchAll(ternary)) {
      out.add(JSON.parse(`"${m[1]}"`));
      out.add(JSON.parse(`"${m[2]}"`));
    }
  }
  return [...out].filter((s) => /[A-Za-zÀ-ÿ]{2,}/.test(s));
}

describe("traduction des boîtes de dialogue", () => {
  it("trouve bien les textes de l'interface", () => {
    expect(Object.keys(sources).length).toBeGreaterThan(15);
    expect(literals().length).toBeGreaterThan(200);
  });
  it("a une version anglaise pour chaque texte affiché", () => {
    expect(literals().filter((s) => !hasEnglish(s))).toEqual([]);
  });
  it("garde les espaces de bord et distingue le contexte", () => {
    setLang("en");
    expect(t(" Gras")).toBe(" Bold");
    expect(t("Les dimensions doivent être des entiers de 1 à ")).toBe("Dimensions must be whole numbers from 1 to ");
    expect(t("Annuler")).toBe("Cancel");
    expect(t("Annuler", "action")).toBe("Undo");
    expect(t("Enregistrer", "action")).toBe("Save");
    setLang("fr");
    expect(t(" Gras")).toBe(" Gras");
    expect(t("Annuler", "action")).toBe("Annuler");
  });
});

describe("registre d'actions et tables de libellés", () => {
  it("ont une version anglaise", () => {
    const files = import.meta.glob(["./actions.ts", "./styles.ts", "./components/**/*.tsx"], { query: "?raw", import: "default", eager: true }) as Record<string, string>;
    const missing = new Set<string>();
    for (const [file, src] of Object.entries(files)) {
      const labels = [...src.matchAll(/\b(?:label|detail|title): "((?:[^"\\]|\\.)*)"/g)].map((m) => m[1] ?? "");
      // Aides d'outils et paires [identifiant, libellé].
      if (/StatusBar|PaintPanel/.test(file)) labels.push(...[...src.matchAll(/^ {2}\w+: "((?:[^"\\]|\\.)*)",$/gm)].map((m) => m[1] ?? ""));
      labels.push(...[...src.matchAll(/\["[a-z#0-9_]+", "([^"]+)"\]/g)].map((m) => m[1] ?? ""));
      for (const l of labels) if (/[A-Za-zÀ-ÿ]{2,}/.test(l) && !hasEnglish(l) && !hasEnglish(l, "action")) missing.add(l);
    }
    expect([...missing]).toEqual([]);
  });
});

describe("messages du moteur", () => {
  it("traduit les phrases, les noms et ce qu'elles contiennent", () => {
    setLang("en");
    expect(tm("aucune sélection")).toBe("Nothing is selected");
    expect(tm("Ambiance Océan")).toBe("Look: Ocean");
    expect(tm("Arrière-plan copie")).toBe("Background copy");
    expect(tm("Le calque « Calque 2 » est verrouillé")).toBe('Layer "Layer 2" is locked');
    expect(tm("photo.jpg : format non pris en charge : xyz")).toBe("photo.jpg: Unsupported format: xyz");
    expect(tm("Mon calque")).toBe("Mon calque");
    setLang("fr");
    expect(tm("aucune sélection")).toBe("aucune sélection");
  });
});
