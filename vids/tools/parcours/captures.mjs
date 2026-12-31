// Captures du site : la vraie interface et le vrai moteur, en 1920 × 1080.
// Usage : node captures.mjs <dossier des vidéos> <dossier de sortie> [en]
import { mkdirSync } from "node:fs";
import path from "node:path";
import { S, banc, finir, page } from "./banc.mjs";
import { applique, monter, rushs, titre, video } from "./demo.mjs";

const [videos, out, langue] = process.argv.slice(2);
const en = langue === "en";
const L = (fr, a) => (en ? a : fr);
const sortie = path.resolve(out);
mkdirSync(sortie, { recursive: true });
const r = rushs(path.resolve(videos), en);
const grade = (p, id, values, kind = "grade") => applique(p, { op: "add_effect", targets: [{ on: "clip", id }], kind, values, data: {} });

const vues = {
  async monter(p) {
    await monter(p, r, en);
    await p.touche("Escape");
    await p.cliquer(".rail button >> nth=0");
    await p.cliquer(`[data-clip="${(await video(p))[1].id}"]`);
    await p.aller_a(7.4);
  },
  async titre(p) {
    await monter(p, r, en);
    await p.aller_a(2.2);
  },
  async image(p) {
    await monter(p, r, en);
    await p.touche("Escape");
    await p.aller_a(11.5);
    await p.cliquer(`[data-clip="${(await video(p))[2].id}"]`);
    await p.cliquer(".rail button >> nth=1");
    await p.waitForTimeout(800);
    await p.cliquer(".shot >> nth=2");
  },
  async sous_titres(p) {
    await monter(p, r, en, true);
    const phrases = en
      ? ["We left at sunset.", "By morning, the first snow.", "Then three days of sand.", "And that night by the lake."]
      : ["On est partis au coucher du soleil.", "Au matin, les premières neiges.", "Puis trois jours de sable.", "Et cette nuit au bord du lac."];
    await applique(p, { op: "set_captions", items: phrases.map((text, i) => ({ id: 0, text, start: Math.round([0.6, 5.4, 9.6, 14.6][i] * S), end: Math.round([3.8, 8.4, 12.6, 18.4][i] * S) })) });
    await p.cliquer(".rail button >> nth=3");
    await p.cliquer(`.side >> text="${L("Sous-titres", "Subtitles")}"`);
    await p.aller_a(17);
  },
  async exporter(p) {
    await monter(p, r, en);
    await p.touche("Escape");
    await p.aller_a(16);
    await p.cliquer(".rail button >> nth=4");
  },
  async couleur(p) {
    await monter(p, r, en);
    await p.touche("Escape");
    const [, , dunes] = await video(p);
    await grade(p, dunes.id, { contrast: 14, temperature: 8 });
    await grade(p, dunes.id, { lift_x: -0.22, lift_y: 0.08, gamma_x: 0.06, gain_x: 0.2, gain_y: -0.05 }, "wheels");
    await p.expert();
    await p.menu(L("Fenêtre", "Window"), L("Espace Couleur", "Colour workspace"));
    await p.cliquer(`[data-clip="${dunes.id}"]`);
    await p.aller_a(11.5);
    await p.evaluate(() => document.querySelector(".wheels").scrollIntoView({ block: "center" }));
  },
  async expert(p) {
    await monter(p, r, en);
    await p.touche("Escape");
    await applique(p, { op: "add_marker", t: 5 * S, name: "", color: "" });
    await applique(p, { op: "add_marker", t: 14 * S, name: "", color: "" });
    await p.expert();
    await p.cliquer(`[data-clip="${(await titre(p)).id}"]`);
    await p.source(L("Nuit au lac", "Night by the lake"));
    await p.aller_a(3, "source");
    await p.aller_a(2.4);
  },
};
const grand = { taille: { width: 1600, height: 900 }, finesse: 1.2 };
const LISTE = [["monter", "monter"], ["titre", "titre"], ["image", "image"], ["sous-titres", "sous_titres"], ["exporter", "exporter"], ["couleur", "couleur", { ...grand, sombre: true }], ["expert", "expert", grand]];
const choix = process.argv[5]?.split(",");
await Promise.all(
  LISTE.filter(([n]) => !choix || choix.includes(n)).map(async ([nom, vue, o], i) => {
    const b = await banc(5600 + i);
    const p = await page(b.port, { taille: { width: 1280, height: 720 }, finesse: 1.5, langue: en ? "en-US" : undefined, ...o });
    p.setDefaultTimeout(40000);
    try {
      await vues[vue](p);
    } catch (e) {
      console.error(nom, e.message.slice(0, 500));
      process.exitCode = 1;
    }
    await p.mouse.move(640, 5);
    await p.waitForTimeout(3500); // vignettes et formes d'onde
    await p.calme();
    await p.screenshot({ path: path.join(sortie, `${nom}.png`) });
    if (p.erreurs.length) console.error(nom, p.erreurs);
    await p.fermerPage();
    await b.fermer();
  }),
);
await finir();
