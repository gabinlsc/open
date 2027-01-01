// Pilote l'appli installée : l'interface par WebView2, l'image par la vraie souris de Windows.
// Usage : node essai.mjs <dossier des captures> <dossier des médias>   (lancé par essai.ps1)
import { execFileSync } from "node:child_process";
import { existsSync, mkdirSync, statSync } from "node:fs";
import path from "node:path";
import { chromium } from "playwright-core";

const S = 705_600_000;
const sortie = path.resolve(process.argv[2]);
const medias = path.resolve(process.argv[3]);
mkdirSync(sortie, { recursive: true });
const powershell = (fichier, ...args) =>
  execFileSync("powershell", ["-NoProfile", "-ExecutionPolicy", "Bypass", "-File", path.resolve(import.meta.dirname, fichier), ...args.map(String)]);
const attendre = (ms) => new Promise((r) => setTimeout(r, ms));
const capture = async (nom) => {
  await attendre(700);
  powershell("../../../pics/tools/windows/capture.ps1", path.join(sortie, `${nom}.png`));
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
p.setDefaultTimeout(10000);
p.on("pageerror", (e) => verifier("erreur de page", false, e.message));

const moteur = (nom, args) =>
  p.evaluate(([n, a]) => window.__TAURI_INTERNALS__.invoke(n, a ?? {}).catch((e) => Promise.reject(new Error(e.message ?? String(e)))), [nom, args]);
const etat = () => moteur("project_state");
const sequence = async () => {
  const { project } = await etat();
  return project.sequences.find((s) => s.id === project.active);
};
/** Couleur de l'image composée à cet endroit. */
const pixel = (u, v) =>
  p.evaluate(
    async ([u, v]) => {
      const buf = await window.__TAURI_INTERNALS__.invoke("view_shot", { monitor: "program", width: 320 });
      const d = new DataView(buf);
      const [w, h] = [d.getUint32(0, true), d.getUint32(4, true)];
      return [...new Uint8Array(buf, 8 + (Math.floor(v * h) * w + Math.floor(u * w)) * 4, 3)];
    },
    [u, v],
  );
const proche = (a, b) => a.every((x, i) => Math.abs(x - b[i]) <= 8);
const [ROUGE, VERT] = [[187, 44, 43], [45, 157, 75]];
/** Geste de souris sur l'image, en fractions de sa zone. */
const glisser = async (points) => {
  const r = await p.locator(".screen").first().boundingBox();
  const finesse = await p.evaluate(() => devicePixelRatio);
  powershell("souris.ps1", ...points.flatMap(([x, y]) => [Math.round((r.x + x * r.width) * finesse), Math.round((r.y + y * r.height) * finesse)]));
  await attendre(500);
};
const etape = async (nom, faire) => {
  const debut = Date.now();
  try {
    await faire();
  } catch (e) {
    verifier(nom, false, e.message.split("\n").slice(0, 3).join(" | "));
    await capture(`arret-${nom}`);
  }
  console.log(`      (${nom} : ${Date.now() - debut} ms)`);
};

await p.waitForSelector(".appbar");
// Les machines de GitHub sont en anglais : l'essai lit les boutons en français.
await p.evaluate(() => localStorage.setItem("openvids.lang", "fr"));
await p.reload();
await p.waitForSelector(".appbar");
await attendre(1500);
const appli = await moteur("app_status");
console.log(JSON.stringify(appli));
verifier("carte graphique", appli.gpuError === null, appli.gpuError);

await etape("ouvrir", async () => {
  verifier("vidéos ouvertes en les donnant à l'appli", (await sequence()).video[0].clips.length === 2);
  await p.waitForSelector(".timeline");
  await moteur("seek", { monitor: "program", t: S });
  await attendre(800);
  verifier("image décodée, aux bonnes couleurs", proche(await pixel(0.5, 0.1), ROUGE), await pixel(0.5, 0.1));
  await capture("1-ouvertes");
});
await etape("lire", async () => {
  await moteur("seek", { monitor: "program", t: 0 });
  await p.keyboard.press("Space");
  const debut = Date.now();
  await attendre(3000);
  await p.keyboard.press("Space");
  const passe = (Date.now() - debut) / 1000;
  await attendre(300);
  const lu = (await p.evaluate(() => document.querySelector(".timecode").value)).split(":").map(Number);
  verifier("la lecture suit la montre, même sans haut-parleur", Math.abs(lu[0] * 60 + lu[1] - passe) <= 1.1, [lu, passe]);
});
await etape("couper", async () => {
  await moteur("seek", { monitor: "program", t: 2 * S });
  await attendre(300);
  await p.click(".strip >> text=Couper ici");
  await attendre(400);
  verifier("coupé", (await sequence()).video[0].clips.length === 3);
  await p.keyboard.press("Control+z");
  await attendre(400);
  verifier("annulé", (await sequence()).video[0].clips.length === 2);
});
await etape("titre", async () => {
  await moteur("seek", { monitor: "program", t: S / 2 });
  await p.click(".rail >> text=Texte");
  await p.click(".model >> text=Grand titre");
  await p.fill(".side textarea", "Bonjour Windows");
  await p.keyboard.press("Tab");
  await attendre(500);
  const titre = async () => (await sequence()).video.flatMap((t) => t.clips).find((c) => c.content.kind === "title");
  verifier("titre écrit", (await titre())?.content.title.text === "Bonjour Windows");
  await moteur("seek", { monitor: "program", t: 2 * S });
  await attendre(500);
  const y = (await titre()).look.y.v;
  await glisser([[0.5, 0.5], [0.5, 0.55], [0.5, 0.7]]);
  verifier("titre déplacé à la vraie souris", (await titre()).look.y.v > y + 5, [y, (await titre()).look.y.v]);
  await capture("2-titre");
  const polices = await moteur("fonts_list");
  verifier("polices de Windows", polices.includes("Arial") && polices.length > 20, polices.length);
});
await etape("musique", async () => {
  await moteur("media_import", { paths: [path.join(medias, "musique.wav"), path.join(medias, "telephone.mov")], mode: "append", at: 0, bin: null });
  await attendre(800);
  const s = await sequence();
  verifier("musique et vidéo de téléphone", s.audio.some((t) => t.role === "music" && t.clips.length) && s.video[0].clips.length === 3);
});
const exporter = async (nom, reglages) => {
  const fichier = path.join(sortie, nom);
  const debut = Date.now();
  await moteur("export_start", {
    settings: { path: fichier, format: "h264", width: 1280, height: 720, rate: { num: 30, den: 1 }, videoKbps: 5000, audioKbps: 192, range: [0, 8 * S], reframe: "contain", hardware: false, ...reglages },
    sequence: null,
  });
  for (;;) {
    const j = (await moteur("export_list")).find((x) => x.path === fichier);
    if (j && !["running", "waiting"].includes(j.state)) {
      console.log(`      ${nom} : ${j.state}, ${Date.now() - debut} ms, ${j.bytes} octets ${j.error ?? ""}`);
      return [j, fichier];
    }
    // Sans carte graphique, ces machines mettent une à quatre minutes.
    if (Date.now() - debut > 420000) throw new Error(`export trop long : ${JSON.stringify(j)}`);
    await attendre(500);
  }
};
await etape("encodeurs de la carte", async () => {
  const debut = Date.now();
  const trouves = await moteur("export_hardware");
  // Trois formats, dix secondes au plus par pilote, même figé.
  verifier("les pilotes répondent, ou on fait sans eux", Date.now() - debut < 120000, trouves);
  console.log(`      ${JSON.stringify(trouves)}, ${Date.now() - debut} ms`);
});
await etape("exporter", async () => {
  for (const [nom, r] of [["export.mp4", {}], ["export-carte.mp4", { hardware: true }]]) {
    const [j, fichier] = await exporter(nom, r);
    verifier(`${nom} terminé`, j.state === "done" && existsSync(fichier) && statSync(fichier).size > 20000, j);
    // On rouvre le fichier avec Vids lui-même.
    await moteur("media_import", { paths: [fichier], mode: null, at: null, bin: null });
    const m = (await etat()).project.media.find((x) => x.path === fichier);
    verifier(`${nom} relu`, m && Math.abs(m.duration / S - 8) < 0.05 && m.video.width === 1280 && m.audio.rate === 48000, m);
  }
  await p.click(".rail >> text=Exporter");
  await capture("3-exporter");
});
await etape("expert", async () => {
  await p.click(".expert");
  await attendre(800);
  await p.click('.menubar >> text="Séquence"');
  await capture("4-expert-menu");
  await p.keyboard.press("Escape");
  for (const onglet of await p.locator(".group-tabs button").all()) await onglet.click();
  await attendre(500);
  await capture("5-expert");
  verifier("aucune erreur affichée", (await p.locator(".toast.error").count()) === 0);
});
await etape("enregistrer", async () => {
  await moteur("project_save", { path: path.join(sortie, "essai.ovid") });
  verifier("projet enregistré", existsSync(path.join(sortie, "essai.ovid")) && !(await etat()).dirty);
});
/** La croix de la fenêtre. */
const croix = () => execFileSync("powershell", ["-NoProfile", "-Command", "(Get-Process openvids | Where-Object MainWindowHandle).CloseMainWindow()"]);
await etape("quitter", async () => {
  await p.keyboard.press("Control+a");
  await p.keyboard.press("Delete");
  await attendre(400);
  croix();
  await p.waitForSelector(".modal >> text=Ne pas enregistrer");
  await capture("6-quitter");
  await p.click(".modal >> text=Rester");
  verifier("la croix demande avant de perdre le travail", (await etat()).dirty);
  croix();
  const parti = p.waitForEvent("close").then(() => true, () => false);
  await p.click('.modal >> text="Ne pas enregistrer"', { noWaitAfter: true }).catch(() => undefined);
  verifier("quitté pour de bon", await parti);
});
console.log(ratés ? `${ratés} problème(s)` : "tout est bon");
process.exit(ratés ? 1 : 0);
