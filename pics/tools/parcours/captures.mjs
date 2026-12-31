// Captures du site et de la vidéo : la vraie interface et le vrai moteur, en 1920 × 1080.
// Usage : node captures.mjs <dossier> [en]
import { mkdirSync } from "node:fs";
import path from "node:path";
import { PHOTO, banc, finir, page } from "./banc.mjs";
import { traduire } from "./langue.mjs";

const sortie = path.resolve(process.argv[2]);
const en = process.argv[3] === "en";
mkdirSync(sortie, { recursive: true });

/** Un texte centré, à la hauteur voulue. */
const texte = async (p, mots, taille, couleur, y) => {
  await p.cliquer("text=Ajouter un texte");
  await p.keyboard.type(mots);
  await p.calme();
  await p.touche("Escape");
  const c = (await p.etat()).layers[0];
  await p.moteur("text_set", { id: c.id, text: { ...c.text, font: "Onest", size: taille, color: couleur, bold: true } });
  const f = (await p.etat()).frame;
  await p.moteur("layer_set_frame", { frame: { ...f, x: Math.round((1600 - f.width) / 2), y } });
  await p.cliquer(".layer >> nth=1");
  await p.cliquer(".layer >> nth=0"); // relit l'état, changé ici sans passer par l'interface
};

const vues = {
  async editeur(p) {
    await p.ouvrir(PHOTO);
    await p.cliquer("text=Auto");
  },
  async detourer(p) {
    await p.ouvrir(PHOTO);
    await p.click(".rail >> text=Détourer");
    await p.click("text=Enlever le fond");
    await p.waitForSelector("text=Corriger à la main", { timeout: 60000 });
  },
  async effets(p) {
    await p.ouvrir(PHOTO);
    await p.cliquer("text=Ambiances");
    await p.cliquer(".shot >> text=Océan");
  },
  async texte(p) {
    await vues.detourer(p);
    await p.calme();
    await p.cliquer(".swatch >> nth=11");
    await p.cliquer(".rail >> text=Texte et formes");
    await texte(p, en ? "100% zest" : "100 % zeste", 236, "#3b1248", 590);
  },
  async expert(p) {
    await vues.texte(p);
    await p.cliquer("text=Expert");
  },
};

const faire = async ([nom, vue, options], i) => {
  const b = await banc(5400 + i);
  const p = await page(b.port, { taille: { width: 1280, height: 720 }, finesse: 1.5, langue: en ? "en-US" : undefined, ...options });
  if (en) traduire(p);
  await vues[vue](p);
  await p.mouse.move(640, 5);
  await p.waitForTimeout(2500);
  await p.calme();
  await p.screenshot({ path: path.join(sortie, `${nom}.png`) });
  await p.fermerPage();
  await b.fermer();
};
const grand = { taille: { width: 1600, height: 900 }, finesse: 1.2 };
const liste = [["editeur", "editeur"], ["arriere-plan", "detourer"], ["texte-formes", "texte"], ["ambiances", "effets"], ["expert", "expert", grand], ["expert-sombre", "expert", { ...grand, sombre: true }]];
await Promise.all(liste.map(faire));
await finir();
