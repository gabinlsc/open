// Des gestes au hasard, comme quelqu'un qui appuie partout. Sort en erreur si le moteur tombe, si la page casse ou si
// l'interface envoie au moteur un ordre mal formé.
// Usage : node tools/parcours/singe.mjs <graine> [simple|expert] [secondes]. La même graine rejoue les mêmes choix.
import { mkdtempSync, rmSync } from "node:fs";
import path from "node:path";
import { banc, cible, fabriquer, finir, page } from "./banc.mjs";

const graine = Number(process.argv[2] ?? 1);
const expert = process.argv[3] === "expert";
const secondes = Number(process.argv[4] ?? 45);
let g = graine;
const hasard = () => (g = (g * 48271) % 2147483647) / 2147483647;
const entier = (n) => Math.floor(hasard() * n);
const un = (liste) => liste[entier(liste.length)];

const TOUCHES = [
  ..."jklimovbcnraypqwsx,.=-/10\\", "Space", "Delete", "Shift+Delete", "Control+z", "Control+Shift+z", "Control+k", "Control+c", "Control+v",
  "Control+x", "Control+d", "Control+a", "Control+l", "Control+g", "Control+Shift+g", "Control+r", "Control+Shift+k", "Control+t", "Control+m",
  "ArrowLeft", "ArrowRight", "ArrowUp", "ArrowDown", "Alt+ArrowLeft", "Alt+ArrowRight", "Home", "End", "Escape", "Enter", "Tab", "Shift+e",
];
const TEXTES = ["12", "abc", "-5", "1e9", "é\"'<b>", "0"];
const CIBLES = "button:visible:not([disabled]), select:visible, input:visible, [data-clip]:visible, .model:visible";

fabriquer();
const dossier = mkdtempSync(path.join(cible, "singe-"));
const b = await banc(5700 + (graine % 90));
const p = await page(b.port);
await p.evaluate(() => {
  const vrai = window.__TAURI_INTERNALS__.invoke;
  window.__refus = [];
  window.__TAURI_INTERNALS__.invoke = (nom, args) => {
    const r = vrai(nom, args);
    r.catch((e) => window.__refus.push(`${nom} ${args?.op?.op ?? ""} ${JSON.stringify(e)}`));
    return r;
  };
});
await p.deposer("rouge.mp4", "vert.mp4", "telephone.mov", "photo.png", "musique.wav");
if (expert) await p.expert();

const gestes = [];
const noter = (x) => gestes.push(x);
async function geste() {
  const q = hasard();
  if (q < 0.4) {
    const k = un(TOUCHES);
    noter(`touche ${k}`);
    await p.keyboard.press(k);
  } else if (q < 0.75) {
    const tous = p.locator(CIBLES);
    const n = await tous.count();
    if (!n) return;
    const e = tous.nth(entier(n));
    noter(`clic ${await e.evaluate((x) => (x.getAttribute("aria-label") || x.title || x.textContent || x.tagName).slice(0, 40), null, { timeout: 500 }).catch(() => "?")}`);
    await e.click({ timeout: 400, button: hasard() < 0.1 ? "right" : "left" }).catch(() => {});
  } else if (q < 0.9) {
    const point = () => [entier(1440), 480 + entier(370)];
    const [de, a] = [point(), point()];
    noter(`glissé ${de} vers ${a}`);
    await p.mouse.move(...de);
    await p.mouse.down();
    await p.mouse.move(...a, { steps: 4 });
    await p.mouse.up();
  } else {
    noter("écrit");
    await p.keyboard.type(un(TEXTES));
  }
}

let panne = null;
const fin = Date.now() + secondes * 1000;
try {
  while (Date.now() < fin && !panne) {
    // De quoi répondre aux boîtes de dialogue de Windows.
    await p.evaluate((f) => window.__fichiers.length < 2 && window.__fichiers.push(f), path.join(dossier, "sortie.mp4"));
    await geste();
    if (b.arrete()) panne = "le moteur est tombé";
    else if (p.erreurs.length) panne = `erreur de page : ${p.erreurs[0]}`;
    else if (await p.evaluate(() => !document.querySelector(".app"))) panne = "page vide";
    else panne = await p.evaluate(() => window.__refus.find((x) => x.includes("invalid")) ?? null);
  }
} catch (e) {
  panne = String(e.message).slice(0, 300);
}
console.log(`${panne ? "raté" : "bon "}  graine ${graine}, mode ${expert ? "Expert" : "Simple"}, ${gestes.length} gestes`);
if (panne) console.log(`   ${panne}\n   derniers gestes : ${gestes.slice(-15).join(" | ")}`);
await b.fermer();
await finir();
rmSync(dossier, { recursive: true, force: true });
process.exitCode = panne ? 1 : 0;
