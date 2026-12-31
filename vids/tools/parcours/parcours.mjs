// Parcours complets, contrôlés sur l'état du moteur et sur les fichiers produits.
// Usage : node parcours.mjs [nom…]   (sans nom : tous, trois à la fois)
import { copyFileSync, existsSync, mkdirSync, mkdtempSync, readFileSync, readdirSync, renameSync, rmSync, statSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import path from "node:path";
import { S, banc, bips, couleur, fabriquer, finir, media, page, proche, sonde } from "./banc.mjs";

const ROUGE = [187, 44, 43];
const VERT = [45, 157, 75];
const BLEU = [43, 76, 187];
const secs = (t) => Math.round((t / S) * 1000) / 1000;
/** [début, durée] de chaque clip d'une piste, en secondes. */
const places = (t) => t.clips.map((c) => [secs(c.start), secs(c.duration)]);
const noms = (t) => t.clips.map((c) => c.name.replace(/\..*/, ""));

const parcours = {
  // ─── Étape 1 : le cœur ────────────────────────────────────────────────────

  /** Ce que fait quelqu'un qui n'a jamais monté. */
  async premier(p, c, dossier) {
    await p.reponse([media("rouge.mp4"), media("vert.mp4"), media("bleu.mp4")]);
    await p.cliquer("text=Choisir des vidéos");
    await p.waitForSelector(".timeline");
    await p.calme();
    let s = await p.seq();
    c.egal("les plans se suivent", places(s.video[0]).slice(0, 2), [[0, 6], [6, 5]]);
    c.egal("format du premier plan", [s.width, s.height, s.rate], [1280, 720, { num: 30, den: 1 }]);
    // On coupe le vert en deux et on jette la seconde moitié : le bleu se recolle.
    await p.aller_a(8);
    await p.cliquer(".strip >> text=Couper ici");
    s = await p.seq();
    c.egal("coupé en deux", places(s.video[0]).slice(1, 3), [[6, 2], [8, 3]]);
    await p.cliquer(`[data-clip="${s.video[0].clips[2].id}"]`);
    await p.touche("Delete");
    s = await p.seq();
    c.egal("la suite s'est recollée", [noms(s.video[0]), secs(s.video[0].clips[2].start), secs(s.audio[0].clips[2].start)], [["rouge", "vert", "bleu"], 8, 8]);
    // Titre et musique.
    await p.aller_a(0.5);
    await p.cliquer(".rail >> text=Texte");
    await p.cliquer(".model >> text=Grand titre");
    await p.fill(".side textarea", "Mes vacances");
    await p.keyboard.press("Tab");
    await p.calme();
    s = await p.seq();
    const titre = s.video.flatMap((t) => t.clips).find((k) => k.content.kind === "title");
    c.egal("titre écrit", titre?.content.title.text, "Mes vacances");
    await p.aller_a(2);
    c.vrai("titre visible", (await p.pixel(0.5, 0.5)).every((v) => v > 0) && (await compteBlancs(p)) > 200);
    await p.cliquer(".rail >> text=Son");
    await p.reponse([media("musique.wav")]);
    await p.cliquer("text=Ajouter une musique");
    s = await p.seq();
    c.vrai("musique sur sa piste", s.audio.some((t) => t.role === "music" && t.clips.length === 1));
    const film = path.join(dossier, "vacances.mp4");
    await p.exporter(film);
    const f = sonde(film);
    c.egal("format YouTube", [f.video.codec, f.video.w, f.video.h, f.video.cadence, f.son.codec, f.son.hz], ["h264", 1920, 1080, "30/1", "aac", 48000]);
    // 6 + 2 + le bleu : 4 s à 29,97, arrondies à l'image du montage.
    c.vrai("durée et nombre d'images", Math.abs(f.video.images - 360) <= 1 && Math.abs(f.duree - 12) < 0.06, `${f.video.images} images, ${f.duree} s`);
    c.egal("couleurs annoncées", f.video.couleur, ["bt709", "bt709", "bt709", "tv"]);
    for (const [t, attendu, nom] of [[4.5, ROUGE, "rouge"], [7, VERT, "vert"], [10, BLEU, "bleu"]]) {
      const vu = couleur(film, t, 0.5, 0.1);
      c.vrai(`couleur du plan ${nom}`, proche(vu, attendu, 6), JSON.stringify(vu));
    }
  },

  /** Son et image calés : chaque bip tombe où il doit, à moins d'une demi-image. */
  async synchro(p, c, dossier) {
    await p.deposer("rouge.mp4", "vert.mp4", "bleu.mp4");
    const film = path.join(dossier, "synchro.mp4");
    await p.cliquer(".rail >> text=Exporter");
    await p.cliquer(".use >> text=Format du film");
    await p.exporter(film);
    const f = sonde(film);
    const attendus = [0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14];
    const vus = bips(film);
    const ecart = Math.max(...attendus.map((t, i) => Math.abs((vus[i] ?? 99) - t)));
    c.vrai("bips à leur place", vus.length === attendus.length && ecart < 0.017, `${vus.length} bips, écart ${ecart.toFixed(4)} s`);
    c.vrai("image et son partent ensemble", Math.abs(f.video.debut - f.son.debut) < 0.001);
    // Le premier vert est à l'image 180 pile.
    c.vrai("coupe à l'image près", proche(couleur(film, 5.95, 0.5, 0.1), ROUGE, 6) && proche(couleur(film, 5.99, 0.5, 0.1), VERT, 6));
  },

  async coupes(p, c) {
    await p.deposer("rouge.mp4", "vert.mp4", "bleu.mp4");
    const depart = JSON.stringify((await p.seq()).video);
    let s = await p.seq();
    // Raccourcir en tirant le bord droit du rouge : la suite se recolle.
    const [r, v, b] = s.video[0].clips.map((k) => k.id);
    await p.cliquer(`[data-clip="${r}"]`);
    let q = await p.boite(r);
    await p.tirer([q.x + q.width - 4, q.y + 40], [q.x + q.width / 2, q.y + 40]);
    s = await p.seq();
    c.vrai("bord tiré", Math.abs(secs(s.video[0].clips[0].duration) - 3) < 0.15 && s.video[0].clips[1].start === s.video[0].clips[0].duration, JSON.stringify(places(s.video[0])));
    c.egal("le son suit", places(s.audio[0]).slice(0, 2), places(s.video[0]).slice(0, 2));
    // Changer l'ordre en faisant glisser le bleu devant.
    q = await p.boite(b);
    const premier = await p.boite(r);
    await p.tirer([q.x + q.width / 2, q.y + 40], [premier.x + 6, q.y + 40]);
    s = await p.seq();
    c.egal("l'ordre a changé", noms(s.video[0]), ["bleu", "rouge", "vert"]);
    c.egal("sans trou", s.video[0].clips.every((k, i, l) => i === 0 || k.start === l[i - 1].start + l[i - 1].duration), true);
    // Annuler sans limite, puis rétablir.
    const fin = JSON.stringify((await p.seq()).video);
    await p.touche("Control+z");
    await p.touche("Control+z");
    c.egal("tout annulé", JSON.stringify((await p.seq()).video), depart);
    await p.touche("Control+y", 2);
    c.egal("tout rétabli", JSON.stringify((await p.seq()).video), fin);
    for (let i = 0; i < 40; i++) await p.moteur("edit_apply", { op: { op: "patch", ids: [v], patch: { name: `nom ${i}` } } });
    await p.moteur("history_undo").catch(() => undefined);
    for (let i = 0; i < 39; i++) await p.moteur("history_undo");
    c.egal("quarante étapes défaites", JSON.stringify((await p.seq()).video), fin);
  },

  async expert(p, c) {
    await p.deposer("rouge.mp4", "vert.mp4");
    await p.expert();
    c.vrai("le mode est retenu", (await p.moteur("app_status")).prefs.expert);
    let s = await p.seq();
    c.egal("même projet", noms(s.video[0]), ["rouge", "vert"]);
    const [r, v] = s.video[0].clips.map((k) => k.id);
    // Cutter : C, un clic, une coupe sur l'image et sur le son.
    await p.touche("c");
    let q = await p.boite(r);
    await p.mouse.click(q.x + q.width / 2, q.y + q.height - 6);
    await p.calme();
    s = await p.seq();
    c.egal("cutter", [s.video[0].clips.length, s.audio[0].clips.length], [3, 3]);
    await p.touche("v");
    // Supprimer laisse un trou ; supprimer et refermer n'en laisse pas.
    await p.cliquer(`[data-clip="${v}"]`);
    const debut = secs(s.video[0].clips[2].start);
    const milieu = s.video[0].clips[1].id;
    await p.cliquer(`[data-clip="${milieu}"]`);
    await p.touche("Delete");
    s = await p.seq();
    c.egal("un trou reste", [s.video[0].clips.length, secs(s.video[0].clips[1].start)], [2, debut]);
    await p.touche("Control+z");
    await p.cliquer(`[data-clip="${milieu}"]`);
    await p.touche("Shift+Delete");
    s = await p.seq();
    c.egal("refermé, image et son", [secs(s.video[0].clips[1].start) < debut, s.video[0].clips[1].start === s.audio[0].clips[1].start], [true, true]);
    // Délier : le son se déplace seul.
    await p.cliquer(`[data-clip="${v}"]`);
    await p.touche("Control+l");
    s = await p.seq();
    const son = s.audio[0].clips[1];
    c.egal("son délié", son.link, null);
    await p.touche("Escape");
    q = await p.boite(son.id);
    await p.tirer([q.x + 60, q.y + q.height - 6], [q.x + 160, q.y + q.height - 6]);
    s = await p.seq();
    c.vrai("le son bouge seul", s.audio[0].clips[1].start > s.video[0].clips[1].start, JSON.stringify([places(s.video[0]), places(s.audio[0])]));
    // Grouper : tout part ensemble.
    await p.cliquer(`[data-clip="${v}"]`);
    await p.keyboard.down("Shift");
    await p.cliquer(`[data-clip="${son.id}"]`);
    await p.keyboard.up("Shift");
    await p.touche("Control+g");
    s = await p.seq();
    c.vrai("groupés", s.video[0].clips[1].group !== null && s.video[0].clips[1].group === s.audio[0].clips[1].group);
    // Glisser vers une autre piste.
    await p.touche("Escape");
    q = await p.boite(v);
    const avant = s.audio[0].clips[1].start - s.video[0].clips[1].start;
    await p.tirer([q.x + 40, q.y + 20], [q.x + 90, q.y - 22]);
    s = await p.seq();
    const monte = s.video[1]?.clips.find((k) => k.id === v);
    const suit = s.audio.flatMap((t) => t.clips).find((k) => k.id === son.id);
    c.vrai("monté d'une piste avec son groupe", monte && suit.start - monte.start === avant);
    // Aimant : on approche le bord d'une coupe, il s'y colle.
    await p.touche("Control+z");
    q = await p.boite(r);
    const w = await p.boite(v);
    const zoom = q.width / secs((await p.seq()).video[0].clips[0].duration);
    await p.touche("Escape");
    await p.tirer([w.x + 50, w.y + 20], [w.x + 50 + zoom * 2, w.y + 20]);
    await p.tirer([w.x + 50 + zoom * 2, w.y + 20], [w.x + 54, w.y + 20]);
    s = await p.seq();
    c.egal("aimanté à la fin du rouge", s.video[0].clips[1].start, s.video[0].clips[0].duration);
  },

  async projet(p, c, dossier, b) {
    // Des copies à nous, qu'on pourra déplacer.
    const la = path.join(dossier, "rushs");
    mkdirSync(la);
    for (const n of ["rouge.mp4", "vert.mp4"]) copyFileSync(media(n), path.join(la, n));
    await p.deposer(path.join(la, "rouge.mp4"), path.join(la, "vert.mp4"));
    const ovid = path.join(dossier, "vacances.ovid");
    await p.reponse(ovid);
    await p.touche("Control+s");
    c.vrai("enregistré", existsSync(ovid) && !(await p.etat()).dirty);
    c.egal("lisible", JSON.parse(readFileSync(ovid, "utf8")).project?.sequences?.length ?? JSON.parse(readFileSync(ovid, "utf8")).sequences?.length, 1);
    // Panne : on modifie, on attend la copie de secours, on coupe le courant.
    await p.aller_a(3);
    await p.touche("Control+k");
    const voulu = places((await p.seq()).video[0]);
    const secours = path.join(b.dossier, "data");
    const fin = Date.now() + 25000;
    const cherche = () => readdirSync(secours, { recursive: true }).some((f) => String(f).endsWith(".secours") || /recov|secours/.test(String(f)) && String(f).endsWith(".ovid"));
    while (!cherche() && Date.now() < fin) await p.waitForTimeout(400);
    await p.waitForTimeout(400);
    await b.planter();
    p.erreurs.length = 0; // la page a perdu son moteur : c'est voulu
    // Les fichiers ont été déplacés entre-temps.
    renameSync(la, path.join(dossier, "ailleurs"));
    await p.aller();
    await p.waitForSelector(".modal");
    await p.cliquer(".modal .btn >> text=Reprendre");
    c.egal("travail retrouvé après la panne", places((await p.seq()).video[0]), voulu);
    if (!(await p.isVisible(".modal"))) await p.waitForSelector(".modal", { timeout: 4000 }).catch(() => undefined);
    c.vrai("fichiers manquants signalés", await p.isVisible(".modal >> text=rouge.mp4"));
    await p.reponse(path.join(dossier, "ailleurs"));
    await p.cliquer(".modal >> text=Chercher dans un dossier…");
    const etat = await p.etat();
    c.vrai("fichiers retrouvés", etat.project.media.every((m) => m.path.includes("ailleurs")) && !(await p.isVisible(".modal")));
    await p.aller_a(1);
    c.vrai("l'image revient", proche(await p.pixel(0.5, 0.1), ROUGE, 6), JSON.stringify(await p.pixel(0.5, 0.1)));
    // Rouvrir depuis le disque.
    await p.touche("Control+s");
    await p.reponse(ovid);
    await p.touche("Control+o");
    c.egal("rouvert", places((await p.seq()).video[0]), voulu);
    c.vrai("chemins relatifs dans le fichier", !readFileSync(ovid, "utf8").includes(`"relative": null`));
  },

  async abime(p, c, dossier) {
    // Un fichier abîmé ou qui n'est pas une vidéo : un message, et les bons entrent quand même.
    const texte = path.join(dossier, "notes.mp4");
    writeFileSync(texte, "ceci n'est pas une vidéo");
    await p.deposer("casse.mp4", texte, "vert.mp4");
    c.vrai("message clair", await p.isVisible(".toast"));
    c.egal("le bon est entré", noms((await p.seq()).video[0]).includes("vert"), true);
    const faux = path.join(dossier, "faux.ovid");
    writeFileSync(faux, "{\"rien\":");
    c.vrai("projet abîmé refusé", /abîmé/.test(await p.refus("project_open", { path: faux })));
    c.egal("le montage est toujours là", (await p.seq()).video[0].clips.length > 0, true);
    // Exporter sur un des fichiers du montage : refusé.
    const avant = statSync(media("vert.mp4")).size;
    await p.cliquer(".rail >> text=Exporter");
    await p.reponse(media("vert.mp4"));
    await p.cliquer(".side >> text=Exporter la vidéo");
    await p.waitForTimeout(300);
    c.egal("source jamais écrasée", statSync(media("vert.mp4")).size, avant);
  },

  /** Téléphone tenu debout, cadence variable ; image fixe ; mkv ; webm. */
  async formats(p, c, dossier) {
    await p.deposer("telephone.mov", "ecran.mkv", "web.webm", "photo.png");
    const s = await p.seq();
    c.egal("le film prend la forme du téléphone", s.width < s.height, true);
    c.egal("quatre plans", noms(s.video[0]), ["telephone", "ecran", "web", "photo"]);
    const m = (await p.etat()).project.media;
    c.vrai("durée du téléphone", Math.abs(secs(m[0].duration) - 4) < 0.1, String(secs(m[0].duration)));
    const film = path.join(dossier, "mix.mp4");
    await p.cliquer(".rail >> text=Exporter");
    await p.cliquer(".use >> text=TikTok et Reels");
    await p.exporter(film);
    const f = sonde(film);
    c.egal("vertical", [f.video.w, f.video.h], [1080, 1920]);
    c.vrai("durée", Math.abs(f.duree - secs((await p.seq()).video[0].clips.at(-1).start + (await p.seq()).video[0].clips.at(-1).duration)) < 0.08, String(f.duree));
  },

  async export(p, c, dossier) {
    await p.deposer("rouge.mp4", "vert.mp4");
    await p.cliquer(".rail >> text=Exporter");
    const poids = async () => Number((await p.textContent(".weigh")).replace(",", ".").match(/[\d.]+/)[0]) * (/(Go|Mo|Ko)/.exec(await p.textContent(".weigh"))[1] === "Ko" ? 1e3 : 1e6);
    await p.cliquer(".use >> text=Instagram carré");
    const estime = await poids();
    const film = path.join(dossier, "carre.mp4");
    await p.exporter(film);
    const f = sonde(film);
    c.egal("carré", [f.video.w, f.video.h, f.video.images], [1080, 1080, 330]);
    c.vrai("taille estimée du bon ordre", f.octets < estime * 1.6, `${f.octets} pour ${estime}`);
    c.vrai("le film entier est dans le carré", proche(couleur(film, 1, 0.5, 0.5), ROUGE, 6));
    // Arrêter en route : aucun fichier ne reste.
    await p.deposer("ecran.mkv");
    for (let i = 0; i < 5; i++) await p.moteur("edit_apply", { op: { op: "paste", clips: [], at: 0, insert: false } }).catch(() => undefined);
    const coupe = path.join(dossier, "coupe.mp4");
    await p.cliquer(".rail >> text=Exporter");
    await p.cliquer(".use >> text=YouTube");
    await p.reponse(coupe);
    await p.click(".side >> text=Exporter la vidéo");
    await p.waitForSelector(".job.running");
    await p.click(".job.running button");
    await p.waitForFunction(() => !document.querySelector(".job.running"));
    c.egal("rien ne reste", readdirSync(dossier).sort(), ["carre.mp4"]);
  },

  async lecture(p, c) {
    await p.deposer("rouge.mp4", "vert.mp4");
    await p.touche("Home");
    await p.keyboard.press("Space");
    const t0 = Date.now();
    await p.waitForTimeout(2500);
    const quand = async () => (await p.evaluate(() => document.querySelector(".timecode").value ?? document.querySelector(".timecode").textContent)).split(":").reduce((a, x) => a * 60 + Number(x), 0);
    const lu = await quand();
    const passe = (Date.now() - t0) / 1000;
    c.vrai("la lecture avance au rythme du son", Math.abs(lu - passe) <= 1, `${lu} pour ${passe.toFixed(2)}`);
    await p.keyboard.press("Space");
    await p.calme();
    await p.touche("Home");
    await p.expert();
    await p.touche("ArrowRight", 3);
    const code = () => p.evaluate(() => [...document.querySelectorAll(".timecode")].at(-1).value);
    c.egal("trois images plus loin", await code(), "00:00:00:03");
    await p.touche("Shift+ArrowRight");
    c.egal("cinq de plus", await code(), "00:00:00:08");
    await p.touche("ArrowDown");
    c.egal("coupe suivante", await code(), "00:00:06:00");
    c.vrai("première image du vert", proche(await p.pixel(0.5, 0.1), VERT, 6));
    await p.touche("ArrowLeft");
    c.vrai("dernière image du rouge", proche(await p.pixel(0.5, 0.1), ROUGE, 6));
    // L, L : deux fois plus vite ; K arrête ; J recule.
    await p.touche("Home");
    await p.keyboard.press("l");
    await p.keyboard.press("l");
    await p.waitForTimeout(1500);
    await p.keyboard.press("k");
    await p.calme();
    const vite = (await code()).split(":").map(Number);
    c.vrai("L deux fois : lecture rapide", vite[2] >= 2, vite.join(":"));
    await p.keyboard.press("j");
    await p.waitForTimeout(900);
    await p.keyboard.press("k");
    await p.calme();
    const recule = (await code()).split(":").map(Number);
    c.vrai("J recule", recule[2] * 30 + recule[3] < vite[2] * 30 + vite[3] - 10, recule.join(":"));
  },

  async langue(p, c) {
    await p.cliquer('.menubar >> text="Préférences"');
    await p.cliquer(".menu >> text=English");
    c.vrai("accueil", await p.isVisible("text=Drop your videos here"));
    await p.deposer("rouge.mp4", "vert.mp4", "musique.wav");
    for (const e of ["Edit", "Picture", "Sound", "Text", "Export"]) await p.cliquer(`.rail >> text="${e}"`);
    const francais = () => p.evaluate(() => document.body.innerText.match(/[^\n]*(?:[éèàêçù]| de | la | le )[^\n]*/g) ?? []);
    c.egal("mode Simple en anglais", await francais(), []);
    await p.expert();
    for (const o of await p.locator(".group-tabs button").all()) {
      await o.click();
      await p.calme();
      c.egal(`panneau « ${await o.textContent()} » en anglais`, await francais(), []);
    }
    for (const m of await p.locator(".menubar > *").allTextContents()) if (/[éèàêç]/.test(m)) c.vrai(`menu ${m}`, false);
  },
};

/** Points blancs de l'image du montage, sur 320 de large. */
const compteBlancs = (p) =>
  p.evaluate(async () => {
    const px = new Uint8Array(await window.__TAURI_INTERNALS__.invoke("view_shot", { monitor: "program", width: 320 }), 8);
    let n = 0;
    for (let i = 0; i < px.length; i += 4) if (px[i] > 230 && px[i + 1] > 230 && px[i + 2] > 230) n++;
    return n;
  });

function controle(nom) {
  const ratés = [];
  let bons = 0;
  const vrai = (quoi, v, detail = "") => {
    if (v) bons += 1;
    else ratés.push(`${nom} › ${quoi} ${detail}`);
  };
  return { vrai, egal: (quoi, a, b) => vrai(quoi, JSON.stringify(a) === JSON.stringify(b), `: ${JSON.stringify(a)?.slice(0, 600)} au lieu de ${JSON.stringify(b)?.slice(0, 600)}`), ratés, bilan: () => bons };
}

fabriquer();
const voulus = process.argv.slice(2);
// PART=1/2 : la première moitié, pour partager les parcours entre plusieurs machines.
const [part, parts] = (process.env.PART ?? "1/1").split("/").map(Number);
const file = Object.keys(parcours).filter((n, i) => (voulus.length === 0 ? i % parts === part - 1 : voulus.includes(n)));
if (file.length === 0) throw new Error(`parcours inconnu ; au choix : ${Object.keys(parcours).join(", ")}`);
const ratés = [];
let port = Number(process.env.PORT ?? 5400);
async function ouvrier() {
  for (let nom = file.shift(); nom; nom = file.shift()) {
    const depart = Date.now();
    const dossier = mkdtempSync(path.join(tmpdir(), "parcours-"));
    const c = controle(nom);
    const b = await banc(port++);
    const p = await page(b.port);
    try {
      await parcours[nom](p, c, dossier, b);
    } catch (e) {
      c.ratés.push(`${nom} › arrêt : ${e.message.split("\n").slice(0, 3).join(" ")}  ${/parcours\.mjs:\d+/.exec(e.stack)?.[0] ?? ""}`);
      if (process.env.CAPTURES) await p.screenshot({ path: path.join(process.env.CAPTURES, `${nom}.png`) }).catch(() => undefined);
    }
    c.ratés.push(...p.erreurs.map((e) => `${nom} › erreur de page : ${e}`));
    ratés.push(...c.ratés);
    console.log(`${c.ratés.length ? "raté " : "bon  "} ${nom} (${c.bilan()} contrôles, ${((Date.now() - depart) / 1000).toFixed(0)} s)`);
    await p.fermerPage();
    await b.fermer();
    rmSync(dossier, { recursive: true, force: true });
  }
}
await Promise.all(Array.from({ length: Number(process.env.A_LA_FOIS ?? 3) }, ouvrier));
await finir();
for (const r of ratés) console.log("  ", r);
process.exit(ratés.length ? 1 : 0);
