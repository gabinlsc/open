// Parcours complets, contrôlés sur l'état du moteur et sur les fichiers produits.
// Usage : node parcours.mjs [nom…]   (sans nom : tous, quatre à la fois)
import { mkdtempSync, readFileSync, rmSync, statSync, existsSync } from "node:fs";
import { tmpdir } from "node:os";
import path from "node:path";
import { PHOTO, banc, finir, page, racine } from "./banc.mjs";

const parcours = {
  async retouche(p, c) {
    await p.ouvrir(PHOTO);
    const depart = (await p.etat()).history.names.length;
    const r = await p.locator(".slider", { hasText: "Contraste" }).locator("input[type=range]").boundingBox();
    await p.mouse.move(r.x + r.width / 2, r.y + r.height / 2);
    await p.mouse.down();
    await p.mouse.move(r.x + r.width * 0.8, r.y + r.height / 2, { steps: 12 });
    await p.calme();
    c.egal("rien dans l'historique pendant le geste", (await p.etat()).canUndo, false);
    await p.mouse.up();
    await p.calme();
    c.egal("une étape, nommée", (await p.etat()).history.names.slice(depart), ["Contraste"]);
    const valeur = p.locator(".slider", { hasText: "Lumière" }).first().locator(".slider-value");
    await valeur.click();
    await valeur.fill("25");
    await valeur.press("Enter");
    await p.calme();
    c.egal("valeur tapée", (await p.etat()).history.names.slice(depart), ["Contraste", "Lumière"]);
    await p.touche("Control+z");
    await p.touche("Control+z");
    c.egal("tout annulé", (await p.etat()).layers.length, 1);
    await p.touche("Control+y");
    c.egal("rétabli", (await p.etat()).layers.length, 2);
    await p.cliquer("text=Ambiances");
    await p.cliquer(".shot >> text=Océan");
    c.vrai("ambiance posée", (await p.etat()).look);
    await p.cliquer(".shot >> text=Aucune");
    c.egal("ambiance retirée", (await p.etat()).look, null);
    await p.cliquer(".segments >> text=Effets");
    await p.cliquer(".shot >> nth=0");
    c.vrai("effet à l'essai", (await p.etat()).filter);
    const n = (await p.etat()).history.names.length;
    await p.cliquer(".foot >> text=Appliquer");
    c.egal("effet gardé", [(await p.etat()).filter, (await p.etat()).history.names.length], [null, n + 1]);
    const avant = JSON.stringify((await p.etat()).layers);
    await p.glisser([[0.5, 0.5], [0.6, 0.6]]);
    c.egal("la photo ne bouge pas", JSON.stringify((await p.etat()).layers), avant);
  },

  async iphone(p, c) {
    // Photo tenue debout, en HEIC, aux couleurs Display P3.
    await p.ouvrir(path.join(racine, "crates/io/tests/fichiers/mire-debout.heic"));
    const e = await p.etat();
    c.vrai("photo d'iPhone ouverte", e.docs.length === 1 && !(await p.isVisible(".toast.error")));
    c.vrai("elle est debout", e.docs[0].height > e.docs[0].width);
    await p.cliquer("text=Auto");
    c.vrai("et se retouche", (await p.etat()).layers.length === 2);
    await p.cliquer(".rail >> text=Exporter");
    c.vrai("le HEIC n'est pas proposé à l'export", !(await p.isVisible(".panel >> text=HEIC")));
  },

  async recadrer(p, c) {
    await p.ouvrir(PHOTO);
    await p.cliquer("text=Recadrer");
    await p.cliquer(".tile >> text=1:1");
    await p.touche("Enter");
    let d = (await p.etat()).docs[0];
    c.egal("carré", d.width, d.height);
    c.egal("outil reposé", (await p.etat()).tool, "hand");
    await p.touche("Control+z");
    d = (await p.etat()).docs[0];
    c.vrai("taille d'origine", d.width !== d.height);
    await p.cliquer("text=Recadrer");
    await p.touche("Escape");
    c.egal("Échap quitte", (await p.etat()).tool, "hand");
  },

  async detourer(p, c) {
    await p.ouvrir(PHOTO);
    await p.click(".rail >> text=Détourer");
    await p.click("text=Enlever le fond");
    await p.waitForSelector("text=Corriger à la main", { timeout: 60000 });
    await p.calme();
    c.vrai("masque", (await p.etat()).layers[0].hasMask);
    c.vrai("fond transparent", await p.moteur("has_transparency"));
    await p.cliquer("text=Faire revenir");
    const n = (await p.etat()).history.names.length;
    await p.glisser([[0.2, 0.3], [0.3, 0.35]]);
    c.egal("retouche du masque", (await p.etat()).history.names.length, n + 1);
    await p.cliquer(".swatch >> nth=5");
    c.egal("nouveau fond", [(await p.etat()).layers.length, await p.moteur("has_transparency")], [2, false]);
    await p.cliquer(".tile >> text=Lasso");
    await p.glisser([[0.4, 0.4], [0.6, 0.4], [0.6, 0.6], [0.4, 0.6]]);
    c.vrai("zone au lasso", (await p.etat()).hasSelection);
    await p.touche("Control+d");
    c.egal("zone levée", (await p.etat()).hasSelection, false);
  },

  async peindre(p, c) {
    await p.ouvrir(PHOTO);
    await p.cliquer(".rail >> text=Peindre");
    await p.cliquer(".swatch >> nth=3");
    await p.glisser([[0.3, 0.3], [0.5, 0.5], [0.7, 0.3]]);
    c.vrai("trait", (await p.etat()).canUndo);
    const { size } = (await p.etat()).paintOptions;
    await p.touche("]");
    c.vrai("] grossit le pinceau", (await p.etat()).paintOptions.size > size);
    await p.cliquer(".tile >> text=Pipette");
    await p.glisser([[0.3, 0.3], [0.3, 0.3]]);
    c.vrai("pipette", /^#[cde]/i.test((await p.etat()).paintOptions.foreground));
    await p.cliquer(".rail >> text=Texte");
    await p.cliquer("text=Ajouter un texte");
    await p.cliquer(".rail >> text=Peindre");
    await p.cliquer("text=Peindre sur un nouveau calque");
    c.vrai("les pinceaux reviennent", await p.isVisible(".tile >> text=Pinceau"));
  },

  async texte(p, c) {
    await p.ouvrir(PHOTO);
    await p.cliquer(".rail >> text=Texte");
    await p.cliquer("text=Ajouter un texte");
    await p.keyboard.type("Bonjour à tous", { delay: 15 });
    await p.calme();
    c.egal("écrit en direct", (await p.etat()).layers[0].text.text, "Bonjour à tous");
    await p.touche("Escape");
    const y = (await p.etat()).frame.y;
    await p.glisser([[0.5, 0.5], [0.5, 0.7]]);
    c.vrai("texte déplacé", (await p.etat()).frame.y > y + 50);
    await p.cliquer('text="Rond"');
    const [forme, mots] = (await p.etat()).layers;
    c.vrai("forme", forme.shape);
    const lignes = await Promise.all((await p.locator(".layer").all()).map((l) => l.boundingBox()));
    await p.mouse.move(lignes[0].x + 80, lignes[0].y + 20);
    await p.mouse.down();
    await p.mouse.move(lignes[2].x + 80, lignes[2].y + lignes[2].height - 6, { steps: 10 });
    await p.mouse.up();
    await p.calme();
    c.egal("calque glissé en bas", (await p.etat()).layers[2].id, forme.id);
    await p.touche("Control+z");
    c.egal("ordre rendu", (await p.etat()).layers[0].id, forme.id);
    const ecrit = () => p.evaluate(() => document.activeElement.tagName === "TEXTAREA");
    await p.doubleClic(0.5, 0.7);
    c.egal("double-clic : on écrit", [(await p.etat()).activeLayerId, await ecrit()], [mots.id, true]);
    await p.touche("Escape");
    await p.cliquer(".rail >> text=Retoucher");
    await p.doubleClic(0.5, 0.7);
    c.vrai("pareil depuis Retoucher", await ecrit());
    await p.touche("Escape");
    await p.cliquer(".layer >> nth=0");
    await p.touche("Delete");
    c.egal("Suppr", (await p.etat()).layers.length, 2);
    await p.dblclick(".layer >> nth=1 >> .layer-name");
    await p.keyboard.type("Fruit");
    await p.touche("Enter");
    c.egal("renommé", (await p.etat()).layers[1].name, "Fruit");
    await p.touche("Control+j");
    c.egal("dupliqué", (await p.etat()).layers.length, 3);
    await p.touche("Control+c");
    await p.touche("Control+v");
    c.egal("collé", (await p.etat()).layers.length, 4);
  },

  async exporter(p, c, dossier) {
    const vers = (nom) => path.join(dossier, nom);
    const enregistrer = async (nom) => {
      await p.reponse(vers(nom));
      await p.click("text=Enregistrer l'image");
      await p.waitForSelector(`.toast-text:has-text("${nom}")`);
    };
    await p.ouvrir(PHOTO);
    await p.cliquer(".rail >> text=Exporter");
    await p.cliquer(".use >> text=Pour le web");
    await p.waitForFunction(() => /\d/.test(document.querySelector(".weigh strong").textContent));
    await p.waitForTimeout(600);
    const annonce = await p.textContent(".weigh strong");
    await enregistrer("a.jpg");
    const reel = statSync(vers("a.jpg")).size;
    c.egal("poids annoncé = poids réel", annonce.replace(/\D/g, ""), String(Math.round(reel / 1000)));
    await p.cliquer(".use >> text=Fond transparent");
    await enregistrer("a.png");
    c.egal("vrai PNG", readFileSync(vers("a.png")).subarray(1, 4).toString(), "PNG");
    await p.cliquer(".segments >> text=WebP");
    await enregistrer("a.webp");
    c.egal("vrai WebP", readFileSync(vers("a.webp")).subarray(8, 12).toString(), "WEBP");
    await p.reponse(vers("projet.ocv"));
    await p.cliquer("text=Enregistrer le projet");
    c.egal("projet enregistré", [existsSync(vers("projet.ocv")), (await p.etat()).docs[0].dirty], [true, false]);
    await p.keyboard.press("Control+w");
    await p.waitForSelector(".recent");
    await p.click(".recent >> nth=0");
    await p.waitForSelector(".canvas-host");
    await p.calme();
    c.egal("rouvert depuis les récents", (await p.etat()).docs.length, 1);
  },

  async quitter(p, c, dossier) {
    const croix = async () => {
      await p.evaluate(() => fetch("/@mouse", { method: "POST", body: JSON.stringify([{ kind: "close" }]) }));
      await p.calme();
    };
    await p.ouvrir(PHOTO);
    await p.cliquer("text=Auto");
    await croix();
    c.vrai("on demande avant de quitter", await p.isVisible(".modal >> text=Quitter sans enregistrer"));
    await p.cliquer(".modal >> text=Annuler");
    c.egal("rien n'est perdu", (await p.etat()).layers.length, 2);
    // Renoncer au choix du fichier, c'est renoncer à quitter.
    await croix();
    await p.reponse(null);
    await p.cliquer('.modal >> text="Enregistrer"');
    c.egal("toujours ouvert", (await p.etat()).docs.length, 1);
    await croix();
    const projet = path.join(dossier, "gardé.ocv");
    await p.reponse(projet);
    await p.click('.modal >> text="Enregistrer"');
    for (let i = 0; i < 50 && !(await p.arrete()); i++) await p.waitForTimeout(100);
    c.egal("enregistré, puis fermé", [existsSync(projet), await p.arrete()], [true, true]);
    p.erreurs.length = 0; // le moteur vient de s'arrêter, comme demandé
  },

  async expert(p, c) {
    const place = async (quoi) => {
      const [a, b] = [await p.locator("#natif").boundingBox(), await p.locator(".canvas-host").boundingBox()];
      for (const k of ["x", "y", "width", "height"]) c.vrai(`${quoi} : ${k}`, Math.abs(a[k] - b[k]) <= 1);
    };
    await p.ouvrir(PHOTO);
    await p.cliquer("text=Expert");
    await place("image à sa place en Expert");
    for (const m of await p.locator(".menubar button[aria-haspopup]").all()) {
      await m.click();
      const b = await p.locator(".menu").first().boundingBox();
      c.vrai(`menu ${await m.textContent()} entier`, b && b.y + b.height <= 812 && b.x + b.width <= 1360);
      await p.keyboard.press("Escape");
    }
    const touches = { v: "move", b: "brush", e: "eraser", t: "text", c: "crop", h: "hand", m: "rect_select", l: "lasso", w: "magic_wand", i: "eyedropper", g: "gradient", p: "pen", u: "shape_rect" };
    for (const [t, outil] of Object.entries(touches)) {
      await p.touche(t);
      c.egal(`touche ${t}`, (await p.etat()).tool, outil);
    }
    for (const b of await p.locator(".tool").all()) await b.click();
    await p.calme();
    await p.cliquer('.menubar >> text="Préférences"');
    await p.cliquer(".menu >> text=À propos");
    await p.click("text=Licences des composants");
    await p.waitForFunction(() => document.querySelector(".licences")?.value.includes("U²-Net"));
    c.vrai("version affichée", /Version \d+\.\d+\.\d+/.test(await p.textContent(".modal")));
    if (process.env.CAPTURES) await p.screenshot({ path: path.join(process.env.CAPTURES, "a-propos.png") });
    await p.cliquer(".modal >> text=Fermer");
    c.egal("fenêtre refermée", await p.locator(".modal").count(), 0);
    c.egal("aucune erreur d'outil", await p.locator(".toast.error").count(), 0);
    await p.cliquer("text=Expert");
    await place("image à sa place au retour");
  },

  async anglais(p, c) {
    // `page` est ouverte en français : on passe par les préférences, comme tout le monde.
    await p.cliquer('.menubar >> text="Préférences"');
    await p.cliquer(".menu >> text=English");
    c.vrai("accueil", await p.isVisible("text=Drop a photo here"));
    await p.ouvrir(PHOTO);
    for (const e of ["Cut out", "Paint", "Text and shapes", "Export", "Retouch"]) await p.cliquer(`.rail >> text=${e}`);
    const reste = await p.evaluate(() => document.body.innerText.match(/[^\n]*[éèàêçù][^\n]*/g) ?? []);
    c.egal("rien n'est resté en français", reste, []);
  },
};

function controle(nom) {
  const ratés = [];
  let bons = 0;
  const vrai = (quoi, v, detail = "") => {
    if (v) bons += 1;
    else ratés.push(`${nom} › ${quoi} ${detail}`);
  };
  return { vrai, egal: (quoi, a, b) => vrai(quoi, JSON.stringify(a) === JSON.stringify(b), `: ${JSON.stringify(a)} au lieu de ${JSON.stringify(b)}`), ratés, bilan: () => bons };
}

const voulus = process.argv.slice(2);
const file = Object.keys(parcours).filter((n) => voulus.length === 0 || voulus.includes(n));
if (file.length === 0) throw new Error(`parcours inconnu ; au choix : ${Object.keys(parcours).join(", ")}`);
const ratés = [];
let port = Number(process.env.PORT ?? 5300);
async function ouvrier() {
  for (let nom = file.shift(); nom; nom = file.shift()) {
    const dossier = mkdtempSync(path.join(tmpdir(), "parcours-"));
    const c = controle(nom);
    const b = await banc(port++);
    const p = await page(b.port);
    p.arrete = async () => b.arrete();
    try {
      await parcours[nom](p, c, dossier);
    } catch (e) {
      c.ratés.push(`${nom} › arrêt : ${e.message.split("\n").slice(0, 3).join(" ")}`);
      if (process.env.CAPTURES) await p.screenshot({ path: path.join(process.env.CAPTURES, `${nom}.png`) }).catch(() => undefined);
    }
    c.ratés.push(...p.erreurs.map((e) => `${nom} › erreur de page : ${e}`));
    ratés.push(...c.ratés);
    console.log(`${c.ratés.length ? "raté " : "bon  "} ${nom} (${c.bilan()} contrôles)`);
    await p.fermerPage();
    await b.fermer();
    rmSync(dossier, { recursive: true, force: true });
  }
}
await Promise.all(Array.from({ length: 4 }, ouvrier));
await finir();
for (const r of ratés) console.log("  ", r);
process.exit(ratés.length ? 1 : 0);
