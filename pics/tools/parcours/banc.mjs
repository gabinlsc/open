// Ouvre la vraie interface branchée sur le vrai moteur (exemple `banc` de l'appli), et la pilote comme une personne.
import { spawn } from "node:child_process";
import { existsSync, linkSync, mkdirSync, mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { createRequire } from "node:module";
import path from "node:path";
import { fileURLToPath } from "node:url";

const ici = path.dirname(fileURLToPath(import.meta.url));
export const racine = path.resolve(ici, "../..");
export const PHOTO = path.join(racine, "tools/showcase/assets/orange.png");
const require = createRequire(import.meta.url);
const { chromium } = require("playwright");

/** Un banc neuf : préférences et récents vides, dans un dossier jeté à la fin. */
export async function banc(port, prefs) {
  const cible = process.env.CARGO_TARGET_DIR ?? path.join(racine, "target");
  const programme = path.join(cible, "debug/examples/banc");
  if (!existsSync(programme)) throw new Error(`banc absent : ${programme} (voir tools/README.md)`);
  // Un lien, pas une copie : en mode test, le programme pèse plusieurs centaines de Mo.
  const dossier = mkdtempSync(path.join(cible, "banc-"));
  linkSync(programme, path.join(dossier, "banc"));
  writeFileSync(path.join(dossier, "portable"), "");
  if (prefs) {
    mkdirSync(path.join(dossier, "data"));
    writeFileSync(path.join(dossier, "data/prefs.json"), JSON.stringify(prefs));
  }
  const p = spawn(path.join(dossier, "banc"), [path.join(racine, "ui/dist"), String(port)], { cwd: dossier });
  p.stderr.on("data", (d) => process.stderr.write(d));
  await new Promise((bon, mauvais) => {
    p.stdout.on("data", (d) => String(d).includes("prêt") && bon());
    p.on("exit", (code) => mauvais(new Error(`le banc s'est arrêté (${code})`)));
  });
  return {
    port,
    arrete: () => p.exitCode !== null,
    fermer: () =>
      new Promise((fini) => {
        const ranger = () => {
          rmSync(dossier, { recursive: true, force: true });
          fini();
        };
        p.removeAllListeners("exit");
        if (p.exitCode !== null) return ranger();
        p.on("exit", ranger);
        p.kill();
      }),
  };
}

let navigateur = null;

export async function page(port, o = {}) {
  navigateur ??= chromium.launch(); // la promesse, pas son résultat : plusieurs pages s'ouvrent à la fois
  const contexte = await (await navigateur).newContext({
    viewport: o.taille ?? { width: 1360, height: 812 },
    locale: o.langue ?? "fr-FR",
    colorScheme: o.sombre ? "dark" : "light",
    deviceScaleFactor: o.finesse ?? 1,
  });
  const p = await contexte.newPage();
  p.setDefaultTimeout(8000);
  p.erreurs = [];
  p.on("pageerror", (e) => p.erreurs.push(e.message));
  // Un refus du moteur (400) arrive à l'interface, qui le montre : ce n'est pas une panne.
  p.on("console", (m) => m.type() === "error" && !m.text().includes("400") && p.erreurs.push(m.text()));
  await p.goto(`http://127.0.0.1:${port}/`);
  await p.waitForSelector(".appbar");

  p.calme = async () => {
    await p.evaluate(() => window.__calme());
    await p.waitForTimeout(120);
    await p.evaluate(() => window.__calme());
  };
  p.moteur = (nom, args) => p.evaluate(([n, a]) => window.__TAURI_INTERNALS__.invoke(n, a ?? {}), [nom, args]);
  p.etat = () => p.moteur("app_snapshot");
  /** Prépare la réponse de la prochaine boîte de fichiers du système. */
  p.reponse = (r) => p.evaluate((x) => window.__fichiers.push(x), r);
  p.ouvrir = async (fichier) => {
    await p.reponse([fichier]);
    if (await p.isVisible(".home")) await p.click(".drop .btn");
    else await p.keyboard.press("Control+o");
    await p.waitForSelector(".canvas-host");
    await p.calme();
  };
  p.cliquer = async (cible, options) => {
    await p.click(cible, options);
    await p.calme();
  };
  p.touche = async (t) => {
    await p.keyboard.press(t);
    await p.calme();
  };
  /** Geste sur l'image, en fractions de la zone d'affichage. */
  p.glisser = async (points) => {
    const r = await p.locator("#natif").boundingBox();
    const en = ([x, y]) => [r.x + x * r.width, r.y + y * r.height];
    await p.mouse.move(...en(points[0]));
    await p.mouse.down();
    for (const q of points.slice(1)) await p.mouse.move(...en(q), { steps: 8 });
    await p.mouse.up();
    await p.calme();
  };
  p.doubleClic = async (x, y) => {
    const r = await p.locator("#natif").boundingBox();
    await p.mouse.dblclick(r.x + x * r.width, r.y + y * r.height);
    await p.calme();
  };
  p.fermerPage = () => contexte.close();
  return p;
}

export async function finir() {
  await (await navigateur)?.close();
  navigateur = null;
}
