// Pilote l'appli installée : l'interface par WebView2, l'image par la vraie souris de Windows.
// Usage : node essai.mjs <dossier des captures>   (lancé par essai.ps1)
import { execFileSync } from "node:child_process";
import { mkdirSync, readFileSync, statSync } from "node:fs";
import path from "node:path";
import { chromium } from "playwright-core";

const sortie = path.resolve(process.argv[2]);
mkdirSync(sortie, { recursive: true });
const powershell = (fichier, ...args) =>
  execFileSync("powershell", ["-NoProfile", "-ExecutionPolicy", "Bypass", "-File", path.join(import.meta.dirname, fichier), ...args.map(String)]);
const attendre = (ms) => new Promise((r) => setTimeout(r, ms));
const capture = async (nom) => {
  await attendre(700);
  powershell("capture.ps1", path.join(sortie, `${nom}.png`));
};

let ratés = 0;
const verifier = (quoi, vrai, detail = "") => {
  console.log(vrai ? "bon  " : "raté ", quoi, vrai ? "" : JSON.stringify(detail));
  if (!vrai) ratés += 1;
};

async function connecter() {
  for (let i = 0; i < 40; i++) {
    try {
      // WebView2 répond parfois avant d'avoir créé la page : on repart alors d'une connexion neuve.
      const vue = await chromium.connectOverCDP("http://127.0.0.1:9222");
      const page = vue.contexts()[0]?.pages()[0];
      if (page) return page;
      await vue.close();
    } catch {
      // Pas encore prêt.
    }
    await attendre(1000);
  }
  throw new Error("WebView2 injoignable");
}

const p = await connecter().catch(async (e) => {
  await capture("injoignable");
  throw e;
});
p.setDefaultTimeout(8000);
p.on("pageerror", (e) => verifier("erreur de page", false, e.message));

const moteur = (nom, args) => p.evaluate(([n, a]) => window.__TAURI_INTERNALS__.invoke(n, a ?? {}), [nom, args]);
const etat = () => moteur("app_snapshot");
const calqueActif = (e) => e.layers.find((l) => l.id === e.activeLayerId);
/** Geste de souris sur l'image, en fractions de sa zone ; ou de stylet, avec sa pression (0 à 1024) et ses drapeaux. */
const glisser = async (points, stylet) => {
  const r = await p.locator(".canvas-host").boundingBox();
  const finesse = await p.evaluate(() => devicePixelRatio);
  const pixels = points.flatMap(([x, y]) => [Math.round((r.x + x * r.width) * finesse), Math.round((r.y + y * r.height) * finesse)]);
  if (stylet) powershell("stylet.ps1", ...stylet, ...pixels);
  else powershell("souris.ps1", ...pixels);
  await attendre(500);
};
const etape = async (nom, faire) => {
  try {
    await faire();
  } catch (e) {
    verifier(nom, false, e.message.split("\n").slice(0, 3).join(" | "));
    await capture(`arret-${nom}`);
  }
};

await p.waitForSelector(".appbar");
await p.evaluate(() => localStorage.setItem("openpics.lang", "fr"));
await p.reload();
await p.waitForSelector(".appbar");
await attendre(1000);
const etatAppli = await moteur("app_status");
console.log(JSON.stringify(etatAppli));
verifier("carte graphique", etatAppli.gpuError === null, etatAppli.gpuError);

await etape("ouvrir", async () => {
  verifier("photo ouverte en la lançant avec l'appli", (await etat()).docs.length === 1);
  await capture("1-ouverte");
});
await etape("retoucher", async () => {
  await p.click("text=Auto");
  await attendre(500);
  verifier("retouche automatique", (await etat()).layers.length === 2);
  await p.click("text=Ambiances");
  await p.click(".shot >> text=Océan");
  await attendre(500);
  verifier("ambiance", (await etat()).look !== null);
});
await etape("peindre", async () => {
  await p.click(".layer >> nth=-1");
  await p.click(".rail >> text=Peindre");
  await p.click(".swatch >> nth=3");
  await attendre(300);
  const n = (await etat()).history.names.length;
  await glisser([[0.3, 0.3], [0.5, 0.5], [0.7, 0.3]]);
  verifier("trait à la souris", (await etat()).history.names.length === n + 1);
  await capture("2-peindre");
});
await etape("stylet", async () => {
  // Le BMP se compare octet par octet, sans rien décoder.
  const image = async () => {
    const fichier = path.join(sortie, "stylet.bmp");
    await moteur("export_write", { options: { format: "bmp", width: null, quality: 90 }, path: fichier });
    return readFileSync(fichier);
  };
  const ecart = (a, b) => a.reduce((n, v, i) => n + (Math.abs(v - b[i]) > 8 ? 1 : 0), 0);
  const trait = async (y, pression, drapeaux = 0) => {
    const avant = await image();
    await glisser([[0.35, y], [0.65, y]], [pression, drapeaux]);
    return ecart(avant, await image());
  };
  const [leger, appuye] = [await trait(0.2, 200), await trait(0.8, 1000)];
  console.log("stylet : trait léger", leger, "trait appuyé", appuye);
  verifier("le stylet dessine", leger > 100, leger);
  verifier("le trait s'épaissit quand on appuie", appuye > 2.5 * leger, [leger, appuye]);
  await capture("2-stylet");
  const gomme = await trait(0.8, 1000, 6);
  verifier("la gomme du stylet efface", gomme > 0.7 * appuye && (await etat()).history.names.at(-1) === "Gomme", [gomme, (await etat()).history.names.at(-1)]);
  const n = (await etat()).history.names.length;
  await glisser([[0.35, 0.6], [0.65, 0.6]], [600, 1]);
  verifier("le bouton du stylet ne dessine pas", (await etat()).history.names.length === n);
  await p.keyboard.press("Escape");
  await glisser([[0.3, 0.65], [0.7, 0.65]]);
  verifier("la souris marche encore après le stylet", (await etat()).history.names.length === n + 1);
});
await etape("texte", async () => {
  await p.click(".rail >> text=Texte");
  const debut = Date.now();
  await p.click("text=Ajouter un texte");
  await p.waitForFunction(() => document.activeElement.tagName === "TEXTAREA");
  console.log("premier texte :", Date.now() - debut, "ms");
  await p.keyboard.type("Bonjour Windows");
  await attendre(400);
  await p.keyboard.press("Escape");
  await attendre(300);
  verifier("texte écrit", calqueActif(await etat())?.text?.text === "Bonjour Windows", (await etat()).layers.map((l) => l.name));
  const { y } = (await etat()).frame;
  await glisser([[0.5, 0.5], [0.5, 0.55], [0.5, 0.7]]);
  verifier("texte déplacé", (await etat()).frame.y > y + 20);
  await capture("3-texte");
  const polices = await moteur("fonts_list");
  verifier("polices de Windows", polices.includes("Arial") && polices.length > 20, polices.length);
  const n = (await etat()).layers.length;
  await moteur("edit_copy");
  await moteur("edit_paste");
  verifier("copier-coller", (await etat()).layers.length === n + 1);
});
await etape("detourer", async () => {
  await p.click(".layer >> nth=-1");
  await p.click(".rail >> text=Détourer");
  const debut = Date.now();
  await p.click("text=Enlever le fond");
  await p.waitForSelector("text=Corriger à la main", { timeout: 60000 });
  console.log("fond enlevé :", Date.now() - debut, "ms");
  verifier("fond enlevé", (await etat()).layers.at(-1).hasMask);
  await capture("4-detourer");
});
await etape("exporter", async () => {
  for (const format of ["jpg", "png", "webp"]) {
    const fichier = path.join(sortie, `sortie.${format}`);
    await moteur("export_write", { options: { format, width: null, quality: 85 }, path: fichier });
    verifier(`export ${format}`, statSync(fichier).size > 2000);
  }
  await moteur("doc_save", { path: path.join(sortie, "projet.ocv") });
  await p.click(".rail >> text=Exporter");
  await capture("5-exporter");
});
await etape("expert", async () => {
  await p.click("text=Expert");
  await p.click('.menubar >> text="Calque"');
  await capture("6-expert");
  await p.keyboard.press("Escape");
  for (const outil of await p.locator(".tool").all()) await outil.click();
  verifier("aucun outil en erreur", (await p.locator(".toast.error").count()) === 0);
});
/** La croix de la fenêtre. */
const croix = () => execFileSync("powershell", ["-NoProfile", "-Command", "(Get-Process openpics | Where-Object MainWindowHandle).CloseMainWindow()"]);
await etape("fermer", async () => {
  await p.click(".tab-close");
  // Le projet vient d'être enregistré, mais l'interface peut encore proposer de le faire.
  const refus = p.locator('.modal >> text="Ne pas enregistrer"');
  await refus.or(p.locator(".recent").first()).first().waitFor();
  if (await refus.isVisible()) await refus.click();
  await p.waitForSelector(".recent");
  verifier("fichiers récents", (await p.locator(".recent").count()) >= 1);
  await capture("7-accueil");
});
await etape("quitter", async () => {
  await p.click(".recent");
  await p.click("text=Expert");
  await p.click(".rail >> text=Texte");
  await p.click("text=Ajouter un texte");
  await p.waitForFunction(() => document.activeElement.tagName === "TEXTAREA");
  croix();
  await p.waitForSelector(".modal >> text=Quitter sans enregistrer");
  await capture("8-quitter");
  await p.click(".modal >> text=Annuler");
  verifier("la croix demande avant de perdre le travail", (await etat()).docs.length === 1);
  croix();
  const parti = p.waitForEvent("close").then(() => true, () => false);
  await p.click('.modal >> text="Ne pas enregistrer"', { noWaitAfter: true }).catch(() => undefined);
  verifier("quitté pour de bon", await parti);
});
console.log(ratés ? `${ratés} problème(s)` : "tout est bon");
process.exit(ratés ? 1 : 0);
