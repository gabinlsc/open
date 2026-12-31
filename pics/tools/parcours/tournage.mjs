// Les écrans du film : la vraie appli, pilotée pas à pas. À côté des images, `plan.js` retient où se trouve ce que le
// curseur vise, en pixels du film (1920 × 1080).
// Usage : node tournage.mjs <dossier> [en]
import { mkdirSync, writeFileSync } from "node:fs";
import path from "node:path";
import { banc, finir, page, racine } from "./banc.mjs";
import { traduire } from "./langue.mjs";

const sortie = path.resolve(process.argv[2]);
const en = process.argv[3] === "en";
const TITRE = en ? "Fresh brew." : "Bien serré."; // onze signes, comptés par film.js
mkdirSync(sortie, { recursive: true });
const photo = (nom) => path.join(racine, `tools/showcase/assets/${nom}.png`);
const plan = {};
const [NUIT, ROSE] = ["#3b1248", 11];

const prendre = async (p, nom, cibles = {}) => {
  await p.calme();
  await p.screenshot({ path: path.join(sortie, `${nom}.jpg`), type: "jpeg", quality: 95 });
  const v = (await p.etat()).view;
  const hote = await p.locator(".canvas-host").boundingBox().catch(() => null);
  const e = { cibles: {} };
  if (hote && v) e.image = { x: (hote.x + v.originX / 2) * 1.5, y: (hote.y + v.originY / 2) * 1.5, k: (v.zoom / 2) * 1.5 };
  for (const [cle, quoi] of Object.entries(cibles)) {
    const r = await p.locator(quoi).first().boundingBox();
    e.cibles[cle] = { x: r.x * 1.5, y: r.y * 1.5, w: r.width * 1.5, h: r.height * 1.5 };
  }
  plan[nom] = e;
};
/** Le titre de l'affiche, à une taille donnée, centré en haut. */
const titrer = async (p, mots, taille) => {
  const c = (await p.etat()).layers[0];
  await p.moteur("text_set", { id: c.id, text: { ...c.text, text: mots, font: "Onest", size: taille, color: NUIT, bold: true } });
  const f = (await p.etat()).frame;
  await p.moteur("layer_set_frame", { frame: { ...f, x: 800 - f.width / 2, y: 60 } });
  await p.cliquer(".layer >> nth=1");
  await p.cliquer(".layer >> nth=0"); // relit l'état, changé ici sans passer par l'interface
};
const detourer = async (p) => {
  await p.ouvrir(photo("tasse"));
  await p.cliquer(".rail >> text=Détourer");
  await p.click("text=Enlever le fond");
  await p.waitForSelector("text=Corriger à la main", { timeout: 60000 });
};
const affiche = async (p) => {
  await detourer(p);
  await p.cliquer(`.swatch >> nth=${ROSE}`);
  await p.cliquer(".rail >> text=Texte et formes");
  await p.cliquer("text=Ajouter un texte");
  await p.keyboard.type(TITRE);
  await p.touche("Escape");
  await titrer(p, TITRE, 215);
};

const scenes = {
  async lac(p) {
    await prendre(p, "accueil", { choisir: ".drop .btn" });
    await p.ouvrir(photo("montagne"));
    await prendre(p, "lac-gris", { auto: "text=Auto" });
    await p.cliquer("text=Auto");
    await prendre(p, "lac-auto", { onglet: "text=Ambiances" });
    await p.cliquer("text=Ambiances");
    for (const nom of ["Éclat", "Doré", "Océan", "Cinéma"]) {
      await p.cliquer(`.shot >> text="${nom}"`);
      await prendre(p, `lac-${nom}`, { vignette: `.shot:has-text("${nom}")` });
    }
    await p.cliquer(".segments >> text=Effets");
    await prendre(p, "effets");
    await p.cliquer(".shot >> nth=1");
    await prendre(p, "effet");
  },
  async tasse(p) {
    await p.ouvrir(photo("tasse"));
    await prendre(p, "tasse-ouverte");
    await p.cliquer(".rail >> text=Détourer");
    await prendre(p, "tasse", { enlever: "text=Enlever le fond" });
    await p.click("text=Enlever le fond");
    await p.waitForSelector("text=Corriger à la main", { timeout: 60000 });
    await p.mouse.move(640, 5);
    await prendre(p, "tasse-0");
    for (const [i, n] of [5, 7, 10, ROSE].entries()) {
      await p.cliquer(`.swatch >> nth=${n}`);
      await prendre(p, `tasse-${i + 1}`, { pastille: `.swatch >> nth=${n}` });
    }
  },
  async titre(p) {
    await affiche(p);
    const mots = TITRE;
    for (let i = 1; i <= mots.length; i++) {
      await titrer(p, mots.slice(0, i), 80);
      await prendre(p, `titre-${String(i).padStart(2, "0")}`);
    }
    for (let i = 0; i <= 9; i++) {
      await titrer(p, mots, 80 + (135 * i) / 9);
      await prendre(p, `grand-${i}`);
      const f = (await p.etat()).frame;
      plan[`grand-${i}`].coin = { x: f.x + f.width, y: f.y + f.height };
    }
    await p.cliquer(".rail >> text=Exporter");
    await p.waitForTimeout(1500);
    await prendre(p, "exporter", { enregistrer: "text=Enregistrer l'image" });
  },
  async divers(p) {
    await p.ouvrir(photo("montagne"));
    await p.cliquer("text=Auto");
    await p.cliquer("text=Recadrer");
    await prendre(p, "recadrer");
    await p.touche("Escape");
    await p.cliquer("text=Ambiances");
    await p.cliquer('.shot >> text="Éclat"');
    // Un sourire au soleil.
    await p.cliquer(".rail >> text=Peindre");
    await p.cliquer(".swatch >> nth=3");
    await p.glisser([[0.696, 0.355], [0.696, 0.362]]);
    await p.glisser([[0.718, 0.355], [0.718, 0.362]]);
    await p.glisser([[0.69, 0.379], [0.697, 0.392], [0.707, 0.397], [0.717, 0.392], [0.724, 0.379]]);
    await prendre(p, "peindre");
  },
  async expert(p) {
    await affiche(p);
    await p.cliquer("text=Expert");
    await prendre(p, "expert");
    await p.click('.menubar >> text="Filtre"');
    await p.waitForTimeout(300);
    await prendre(p, "expert-menu", { menu: ".menu" });
    await p.keyboard.press("Escape");
    await p.cliquer(".layer >> nth=1");
    await p.cliquer('.tabs >> text="Photo"').catch(() => p.cliquer("text=Photo"));
    await prendre(p, "expert-photo");
    await p.keyboard.press("Control+k");
    await p.waitForTimeout(300);
    await prendre(p, "expert-palette");
  },
};
await Promise.all(
  Object.entries(scenes).map(async ([nom, jouer], i) => {
    const b = await banc(5700 + i);
    const p = await page(b.port, { taille: { width: 1280, height: 720 }, finesse: 2, sombre: nom === "expert", langue: en ? "en-US" : undefined });
    if (en) traduire(p);
    try {
      await jouer(p);
    } catch (e) {
      console.error(nom, e.message.slice(0, 400));
      await p.screenshot({ path: path.join(sortie, `arret-${nom}.jpg`), type: "jpeg" });
      process.exitCode = 1;
    }
    await p.fermerPage();
    await b.fermer();
  }),
);
await finir();
// Un script plutôt qu'un JSON : une page ouverte depuis le disque ne peut pas lire de fichier.
writeFileSync(path.join(sortie, "plan.js"), `const PLAN = ${JSON.stringify(plan)};\n`);
