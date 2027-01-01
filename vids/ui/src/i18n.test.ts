import { describe, expect, it } from "vitest";
import { hasEnglish, setLang, t, tm } from "./i18n";

// Chaque texte d'interface passé à t() doit avoir sa traduction anglaise : ce test échoue sinon, pour qu'une nouvelle boîte de
// dialogue ne reste pas en français en mode anglais.
const sources = import.meta.glob(["./components/**/*.tsx", "./panels/**/*.{ts,tsx}", "./dock/**/*.{ts,tsx}", "./timeline/**/*.{ts,tsx}", "./*.{ts,tsx}", "!./en.ts", "!./**/*.test.ts"], {
  query: "?raw",
  import: "default",
  eager: true,
}) as Record<string, string>;
const S = '"((?:[^"\\\\]|\\\\.)*)"';
const text = (s: string | undefined) => JSON.parse(`"${s ?? ""}"`) as string;

function missing(res: RegExp[]) {
  const out = new Set<string>();
  let seen = 0;
  for (const src of Object.values(sources))
    for (const re of res)
      for (const m of src.matchAll(re))
        for (const s of m.slice(1).map(text)) {
          if (!/[A-Za-zÀ-ÿ]{2,}/.test(s)) continue;
          seen++;
          if (!hasEnglish(s) && !hasEnglish(s, "action") && !hasEnglish(s, "outil") && !hasEnglish(s, "espace")) out.add(s);
        }
  return { seen, list: [...out] };
}

describe("traduction", () => {
  it("couvre chaque texte affiché", () => {
    const r = missing([new RegExp(`\\bt\\(\\s*${S}\\s*[,)]`, "g"), new RegExp(`\\bt\\([^()]*?\\?\\s*${S}\\s*:\\s*${S}\\s*[,)]`, "g")]);
    expect(r.seen).toBeGreaterThan(300);
    expect(r.list).toEqual([]);
  });
  it("couvre les actions et les tables de libellés", () => {
    const r = missing([new RegExp(`\\b(?:label|title): ${S}`, "g"), new RegExp(`\\["[\\w#./-]+", ${S}`, "g"), new RegExp(`\\btool\\("\\w+", ${S}`, "g")]);
    expect(r.seen).toBeGreaterThan(100);
    expect(r.list.filter((s) => !/^(shapeArrow|KB|[a-z0-9_.]+)$/.test(s))).toEqual([]);
  });
  it("traduit les choix écrits sur place", () => {
    const bruts = Object.values(sources).flatMap((src) =>
      [...src.matchAll(/options=\{\[([\s\S]*?)\]\}/g)].flatMap((m) => [...(m[1] ?? "").matchAll(/label: "([^"]*[A-Za-zÀ-ÿ]{2,}[^"]*)"/g)].map((x) => x[1])),
    );
    expect(bruts).toEqual([]);
  });
  it("distingue les sens, et traduit le moteur", () => {
    setLang("en");
    expect(t("Annuler")).toBe("Cancel");
    expect(t("Annuler", "action")).toBe("Undo");
    expect(t("Monter", "espace")).toBe("Edit");
    expect(tm("Couper")).toBe("Split");
    expect(tm("Séquence 2")).toBe("Sequence 2");
    expect(tm("Le fichier est introuvable : C:\\a.mp4")).toBe("The file can't be found: C:\\a.mp4");
    expect(tm("Mon film à moi")).toBe("Mon film à moi");
    setLang("fr");
    expect(t("Annuler", "action")).toBe("Annuler");
  });
});
