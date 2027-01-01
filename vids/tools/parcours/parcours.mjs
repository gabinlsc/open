// Parcours complets, contrôlés sur l'état du moteur et sur les fichiers produits.
// Usage : node parcours.mjs [nom…]   (sans nom : tous, trois à la fois)
import { copyFileSync, existsSync, mkdirSync, mkdtempSync, readFileSync, readdirSync, renameSync, rmSync, statSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import path from "node:path";
import { fileURLToPath } from "node:url";
import { S, agite, banc, blancs, lufs, niveau, bips, couleur, fabrique, fabriquer, finir, media, page, peignes, proche, sonde, suite, vertir } from "./banc.mjs";

const ROUGE = [187, 44, 43];
const VERT = [45, 157, 75];
const BLEU = [43, 76, 187];
const secs = (t) => Math.round((t / S) * 1000) / 1000;
/** [début, durée] de chaque clip d'une piste, en secondes. */
const places = (t) => t.clips.map((c) => [secs(c.start), secs(c.duration)]);
const noms = (t) => t.clips.map((c) => c.name.replace(/\..*/, ""));

/** Réglages d'export prêts à changer. */
const reglages = async (p) => {
  const s = await p.seq();
  return { path: "", format: "h264", width: s.width, height: s.height, rate: s.rate, videoKbps: 8000, audioKbps: 192, hardware: false, range: null, reframe: "contain" };
};

const ici = path.dirname(fileURLToPath(import.meta.url));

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

  /** Le pilote se met à jour, l'ordinateur sort de veille : la carte graphique redémarre pendant qu'on monte. */
  async carte(p, c) {
    await p.deposer("rouge.mp4", "vert.mp4");
    const redemarre = () => p.evaluate(() => fetch("/@carte", { method: "POST", body: "{}" }));
    const revient = async (voulu) => {
      const fin = Date.now() + 8000;
      for (;;) {
        const vu = await p.pixel(0.5, 0.1).catch(() => null);
        if (vu && proche(vu, voulu, 6)) return true;
        if (Date.now() > fin) return false;
        await p.waitForTimeout(100);
      }
    };
    await p.aller_a(1);
    c.vrai("image de départ", await revient(ROUGE));
    await redemarre();
    await p.waitForTimeout(600);
    c.vrai("à l'arrêt, l'image revient", await revient(ROUGE));
    await p.touche("Space");
    await redemarre();
    await p.waitForTimeout(1500);
    await p.touche("Space");
    await p.aller_a(secs((await p.seq()).video[0].clips[1].start) + 1);
    c.vrai("en lecture aussi", await revient(VERT));
    c.egal("aucun message qui reste", await p.isVisible(".banner"), false);
  },

  /** Téléphone tenu debout, cadence variable ; image fixe ; mkv ; webm. */
  /** Un pilote de carte graphique figé, puis un affichage qui casse : on continue, et le montage est intact. */
  async panne(p, c) {
    await p.deposer("rouge.mp4", "vert.mp4");
    await p.expert(false);
    // Les pilotes ne répondent jamais, et le catalogue se fait attendre.
    await p.route(/\/(export_hardware|catalog)$/, () => undefined);
    await p.aller();
    // Sans `calme`, qui attendrait ces réponses.
    await p.click(`[data-clip="${(await p.clip(0)).id}"]`);
    await p.click(".expert");
    await p.waitForTimeout(600);
    for (const o of await p.locator(".group-tabs button").all()) await o.click({ timeout: 2000 }).catch(() => undefined);
    c.vrai("Expert s'ouvre quand même", (await p.locator(".group-tabs button").count()) > 5 && p.erreurs.length === 0, JSON.stringify(p.erreurs).slice(0, 300));
    await p.unroute(/\/(export_hardware|catalog)$/);
    // Un catalogue absurde fait casser l'affichage.
    await p.route(/\/catalog$/, (r) => r.fulfill({ json: { effects: 3, transitions: 3, crossfades: 3, titleMoves: 3, blends: 3 } }));
    await p.aller();
    await p.click(`[data-clip="${(await p.clip(0)).id}"]`);
    await p.cliquer(".group-tabs >> text=Réglages");
    await p.waitForSelector(".crash");
    if (process.env.CAPTURES) await p.screenshot({ path: path.join(process.env.CAPTURES, "affichage-casse.png") });
    await p.unroute(/\/catalog$/);
    p.erreurs.length = 0;
    await p.click(".crash >> text=Rouvrir l'affichage");
    await p.waitForSelector(".group-tabs");
    c.egal("le montage est là", noms((await p.seq()).video[0]), ["rouge", "vert"]);
  },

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

  /** Un fichier de caméscope, dont l'image commence après le son : elle ne doit pas rester sur la première. */
  async camescope(p, c, dossier) {
    await p.deposer("camescope.mts");
    const ou = async () => {
      for (let u = 0.01; u < 1; u += 0.02) if (Math.min(...(await p.pixel(u, 0.85))) > 200) return u;
      return -1;
    };
    const vus = [];
    for (const t of [0, 1, 2, 3]) {
      await p.aller_a(t);
      vus.push(await ou());
    }
    c.vrai("l'image avance", vus.every((u, i) => u > 0 && (i === 0 || u > vus[i - 1] + 0.1)), JSON.stringify(vus));
    const film = path.join(dossier, "camescope.mp4");
    await p.cliquer(".rail >> text=Exporter");
    await p.cliquer(".use >> text=Format du film");
    await p.exporter(film);
    const n = suite(film).map((x) => x[1]);
    c.vrai("à l'export aussi, image après image", n.length >= 149 && n.slice(6, 148).every((x, i) => x === n[5] + i + 1), JSON.stringify([n.length, n.slice(0, 20)]));
    // Entrelacé : deux instants mêlés dans chaque image, une ligne sur deux.
    const avant = peignes(media("entrelace.mts"), 1);
    await p.menu("Fichier", "Nouveau projet");
    await p.cliquer("text=Ne pas enregistrer");
    await p.deposer("entrelace.mts");
    const lisse = path.join(dossier, "lisse.mp4");
    await p.cliquer(".rail >> text=Exporter");
    await p.cliquer(".use >> text=Format du film");
    await p.exporter(lisse);
    c.vrai("plus de peignes", avant > 5000 && peignes(lisse, 1) < avant / 50, JSON.stringify([avant, peignes(lisse, 1)]));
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

  // ─── Étape 2 : le montage pro ─────────────────────────────────────────────

  /** Points d'entrée et de sortie, insertion et écrasement, trois et quatre points, retirer et extraire. */
  async points(p, c, dossier) {
    await p.deposer("rouge.mp4", "vert.mp4");
    await p.expert();
    await p.deposer("bleu.mp4");
    const base = [["rouge", 0, 6], ["vert", 6, 5]];
    const vue = async (genre = "video") => (await p.seq())[genre][0].clips.map((k) => [k.name.replace(/\..*/, ""), secs(k.start), secs(k.duration)]);
    c.egal("déposer en Expert range sans poser", await vue(), base);
    await p.source("bleu");
    await p.aller_a(1, "source");
    await p.touche("i");
    await p.aller_a(2.9666, "source");
    await p.touche("o");
    const bleu = (await p.etat()).project.media.find((m) => m.name.startsWith("bleu"));
    c.vrai("points posés sur la source, sur des images entières", secs(bleu.markIn) === 0.968 && secs(bleu.markOut) === 2.97, JSON.stringify([secs(bleu.markIn), secs(bleu.markOut)]));
    // Trois points : la tête de lecture du montage donne le troisième.
    await p.aller_a(2);
    await p.cliquer('.panel-body .media:has-text("bleu")').catch(() => p.cliquer('.media:has-text("bleu")'));
    await p.touche(".");
    let s = await vue();
    c.egal("écraser", s.map((x) => [x[0], x[1]]), [["rouge", 0], ["bleu", 2], ["rouge", s[2]?.[1]], ["vert", 6]]);
    c.vrai("deux secondes de bleu, son compris", Math.abs(s[1][2] - 2) < 0.04 && JSON.stringify(await vue("audio")) === JSON.stringify(s), JSON.stringify(s));
    const ecrase = path.join(dossier, "ecrase.mp4");
    await p.sortir(ecrase);
    const im = suite(ecrase);
    c.egal("image 59 : rouge ; image 60 : bleu dès son point d'entrée", [im[59], im[60][0], Math.abs(im[60][1] - 29) <= 1], [["r", 59], "b", true]);
    const retour = Math.round(s[2][1] * 30);
    c.egal("le rouge reprend où il en serait", im[retour], ["r", retour]);
    c.egal("durée inchangée", im.length, 330);
    await p.touche("Control+z");
    await p.touche(",");
    s = await vue();
    c.vrai("insérer pousse la suite", s.length === 4 && s[1][0] === "bleu" && Math.abs(s[3][1] - 8) < 0.04 && s[2][2] === 4, JSON.stringify(s));
    await p.touche("Control+z");
    // Quatre points : 2 s de source dans 3 s de montage, au ralenti.
    await p.moteur("edit_apply", { op: { op: "marks", markIn: 2 * S, markOut: 5 * S } });
    await p.calme();
    await p.touche(".");
    s = (await p.seq()).video[0].clips;
    c.vrai("quatre points : la vitesse s'adapte", secs(s[1].start) === 2 && secs(s[1].duration) === 3 && Math.abs(s[1].speed.num / s[1].speed.den - 2 / 3) < 0.02, JSON.stringify(s[1].speed));
    await p.touche("Control+z", 2);
    c.egal("tout annulé", await vue(), base);
    // Retirer laisse un trou, extraire referme.
    await p.moteur("edit_apply", { op: { op: "marks", markIn: 4 * S, markOut: 7 * S } });
    await p.calme();
    await p.touche(";");
    c.egal("retirer", await vue(), [["rouge", 0, 4], ["vert", 7, 4]]);
    await p.touche("Control+z");
    if ((await p.seq()).markIn === null) await p.touche("Control+z");
    await p.touche("'");
    c.egal("extraire", await vue(), [["rouge", 0, 4], ["vert", 4, 4]]);
    c.egal("le son suit", await vue("audio"), [["rouge", 0, 4], ["vert", 4, 4]]);
  },

  /** Propagation, compensation, coulissement, déplacement dessous, marqueurs, pistes verrouillées, muettes et solo. */
  async raccords(p, c, dossier) {
    await p.deposer("rouge.mp4", "vert.mp4", "bleu.mp4");
    await p.expert();
    // De la matière de chaque côté des coupes.
    for (const [clip, edge, t] of [[0, "end", -2], [1, "start", 1], [1, "end", -1], [2, "start", 1]]) {
      const s = await p.seq();
      const k = s.video[0].clips[clip];
      const lies = [k.id, s.audio[0].clips[clip].id];
      await p.moteur("edit_apply", { op: { op: "trim", ids: lies, edge, dt: t * S, mode: "ripple" } }).catch((e) => c.vrai("rogner", false, e.message));
    }
    await p.calme();
    await p.touche("\\");
    let s = await p.seq();
    c.egal("départ", places(s.video[0]).map((x) => x.map(Math.round)), [[0, 4], [4, 3], [7, 3]]);
    const [r, v, b] = s.video[0].clips.map((k) => k.id);
    const zoom = (await p.boite(r)).width / 4;
    const bas = async (id) => { const q = await p.boite(id); return q.y + q.height - 5; };
    const image = s.rate.den / s.rate.num;
    // Compenser : la coupe bouge, la durée du film non.
    await p.touche("n");
    let q = await p.boite(v);
    await p.tirer([q.x + 2, await bas(v)], [q.x + 2 + zoom, await bas(v)]);
    s = await p.seq();
    c.vrai("compensation", Math.abs(secs(s.video[0].clips[0].duration) - 5) < 0.15 && s.video[0].clips[1].start === s.video[0].clips[0].duration && Math.abs(secs(s.video[0].clips[2].start) - 7) < 0.04, JSON.stringify(places(s.video[0])));
    c.egal("le son bouge avec", places(s.audio[0]), places(s.video[0]));
    await p.touche("Control+z");
    // Propager : le plan raccourcit, la suite se recolle.
    await p.touche("b");
    q = await p.boite(r);
    await p.tirer([q.x + q.width - 2, await bas(r)], [q.x + q.width - 2 - zoom, await bas(r)]);
    s = await p.seq();
    c.vrai("propagation", Math.abs(secs(s.video[0].clips[0].duration) - 3) < 0.15 && s.video[0].clips[1].start === s.video[0].clips[0].duration && Math.abs(secs(s.video[0].clips[1].duration) - 3) < 0.04, JSON.stringify(places(s.video[0])));
    await p.touche("Control+z");
    // Coulisser : même place, autre moment du plan.
    await p.touche("y");
    q = await p.boite(v);
    const avant = (await p.seq()).video[0].clips[1];
    await p.tirer([q.x + 60, await bas(v)], [q.x + 60 - zoom * 0.5, await bas(v)]);
    s = await p.seq();
    let k = s.video[0].clips[1];
    c.vrai("coulissement", k.start === avant.start && k.duration === avant.duration && Math.abs(secs(k.sourceIn - avant.sourceIn) - 0.5) < 0.1, JSON.stringify([secs(k.sourceIn), secs(avant.sourceIn)]));
    c.egal("le son coulisse aussi", s.audio[0].clips[1].sourceIn, k.sourceIn);
    await p.touche("Control+z");
    // Déplacer dessous : le plan garde son contenu, ses voisins s'ajustent.
    await p.touche("u");
    q = await p.boite(v);
    await p.tirer([q.x + 60, await bas(v)], [q.x + 60 + zoom * 0.8, await bas(v)]);
    s = await p.seq();
    k = s.video[0].clips;
    c.vrai("déplacement dessous", Math.abs(secs(k[1].start) - 4.8) < 0.12 && k[1].sourceIn === avant.sourceIn && k[1].duration === avant.duration && k[0].duration === k[1].start && k[2].start === k[1].start + k[1].duration, JSON.stringify(places(s.video[0])));
    const film = path.join(dossier, "raccords.mp4");
    await p.sortir(film);
    const im = suite(film);
    const f = (t) => Math.round(secs(t) / image);
    c.egal("l'export suit les coupes à l'image près", [im[f(k[1].start) - 1][0], im[f(k[1].start)], im[f(k[2].start) - 1][0], im[f(k[2].start)][0]], ["r", ["v", f(k[1].sourceIn)], "v", "b"]);
    c.egal("nombre d'images", im.length, f(k[2].start + k[2].duration));
    await p.touche("v");
    // Marqueurs.
    await p.aller_a(2);
    await p.touche("m");
    await p.aller_a(0);
    await p.touche("Shift+m");
    c.egal("marqueur retrouvé", await p.evaluate(() => [...document.querySelectorAll(".timecode")].at(-1).value), "00:00:02:00");
    // Pistes : verrouillée, elle ne bouge plus ; muette, elle disparaît de l'image et du son.
    s = await p.seq();
    const [piste, son] = [s.video[0], s.audio[0]];
    await p.moteur("edit_apply", { op: { op: "patch_track", id: piste.id, patch: { locked: true } } });
    await p.moteur("edit_apply", { op: { op: "patch_track", id: son.id, patch: { locked: true } } });
    await p.calme();
    await p.cliquer(`[data-clip="${b}"]`, { force: true });
    await p.touche("Delete");
    c.egal("piste verrouillée : rien ne part", (await p.seq()).video[0].clips.length, 3);
    // Revenu en mode Simple, on n'est pas coincé : un cadenas ouvre l'image et son son.
    await p.expert(false);
    await p.cliquer('[aria-label="Déverrouiller"]');
    await p.calme();
    s = await p.seq();
    c.egal("déverrouillée en mode Simple", [s.video[0].locked, s.audio[0].locked], [false, false]);
    await p.expert();
    await p.moteur("edit_apply", { op: { op: "patch_track", id: piste.id, patch: { locked: false, muted: true } } });
    await p.aller_a(1);
    c.vrai("piste muette : image noire", proche(await p.pixel(0.5, 0.1), [0, 0, 0], 4));
  },

  /** Imbriquer, calque de réglage, vitesse, vitesse variable, image figée, à l'envers. */
  async vitesses(p, c, dossier) {
    await p.deposer("rouge.mp4");
    await p.expert();
    const id = async () => (await p.seq()).video[0].clips[0].id;
    const film = path.join(dossier, "v.mp4");
    const sortir = async (nom) => (await p.sortir(path.join(dossier, nom)), suite(path.join(dossier, nom)));
    // Deux fois plus vite, à l'envers.
    await p.cliquer(`[data-clip="${await id()}"]`);
    await p.touche("Control+r");
    await p.fill('.modal input >> nth=0', "200");
    await p.cliquer(".modal >> text=Lire à l'envers");
    await p.cliquer(".modal .btn:not(.ghost)");
    let s = await p.seq();
    c.egal("3 s à l'envers", [secs(s.video[0].clips[0].duration), s.video[0].clips[0].speed.reversed, secs(s.audio[0].clips[0].duration)], [3, true, 3]);
    let im = await sortir("envers.mp4");
    c.egal("90 images", im.length, 90);
    // Images 179, 177… du plan (le carré revient à 0 toutes les 150 images).
    c.vrai("on remonte deux par deux", [0, 20, 60, 89].every((i) => Math.abs(im[i][1] - ((179 - 2 * i) % 150)) <= 1), JSON.stringify([0, 20, 60, 89].map((i) => im[i])));
    await p.touche("Control+z");
    // Ralenti au milieu.
    await p.cliquer(`[data-clip="${await id()}"]`);
    await p.touche("Control+r");
    await p.selectOption(".modal select", "middle");
    await p.cliquer(".modal .btn:not(.ghost)");
    s = await p.seq();
    let k = s.video[0].clips[0];
    c.vrai("plus long, avec le même contenu", secs(k.duration) > 7 && k.speed.ramp.length === 4 && s.audio[0].clips[0].duration === k.duration, String(secs(k.duration)));
    im = await sortir("rampe.mp4");
    const pas = (i) => (im[i + 10][1] - im[i][1] + 150) % 150;
    const milieu = Math.round(im.length * 0.55);
    c.vrai("vitesse normale au début", Math.abs(pas(5) - 10) <= 1, String(pas(5)));
    c.vrai("un tiers au milieu", Math.abs(pas(milieu) - 3) <= 1, String(pas(milieu)));
    c.vrai("la fin du plan est toujours la fin", Math.abs(im.at(-1)[1] - 29) <= 2, JSON.stringify(im.at(-1)));
    // La courbe se voit et se règle.
    await p.cliquer('.group-tabs >> text="Images clés"');
    c.vrai("courbe de vitesse dans Images clés", await p.isVisible(".keyframes >> text=Vitesse"));
    await p.touche("Control+z");
    c.egal("annulé", secs((await p.seq()).video[0].clips[0].duration), 6);
    // Image figée.
    await p.aller_a(1);
    await p.cliquer(`[data-clip="${await id()}"]`);
    await p.menu("Clip", "Figer l'image ici");
    s = await p.seq();
    c.egal("figée 2 s", places(s.video[0]), [[0, 1], [1, 2], [3, 5]]);
    im = await sortir("figee.mp4");
    c.egal("la même image, puis la suite", [im[29], im[30], im[60], im[89], im[90]], [["r", 29], ["r", 30], ["r", 30], ["r", 30], ["r", 30]]);
    await p.touche("Control+z");
    // Imbriquer, puis un calque de réglage au-dessus.
    await p.cliquer(`[data-clip="${await id()}"]`);
    await p.menu("Clip", "Imbriquer dans une séquence…");
    await p.cliquer(".modal .btn:not(.ghost)");
    let projet = (await p.etat()).project;
    c.egal("deux séquences", projet.sequences.length, 2);
    k = (await p.seq()).video[0].clips[0];
    c.egal("un clip séquence", k.content.kind, "sequence");
    await p.aller_a(2);
    c.vrai("on voit dedans", proche(await p.pixel(0.5, 0.1), ROUGE, 6));
    await p.dblclick(`[data-clip="${k.id}"]`);
    await p.calme();
    c.egal("double-clic : on y entre", (await p.etat()).project.active, k.content.sequence);
    await p.cliquer(".seq-tabs button >> nth=0");
    await p.touche("Home");
    await p.menu("Séquence", "Calque de réglage");
    s = await p.seq();
    const calque = s.video[1].clips[0];
    c.egal("calque posé au-dessus", calque.content.kind, "adjustment");
    await p.moteur("edit_apply", { op: { op: "add_effect", targets: [{ on: "clip", id: calque.id }], kind: "grade", values: { saturation: -100 }, data: {} } });
    await p.aller_a(1);
    const gris = await p.pixel(0.5, 0.1);
    c.vrai("le calque change ce qui est dessous", Math.max(...gris) - Math.min(...gris) < 6 && gris[0] > 40, JSON.stringify(gris));
    await p.sortir(film);
    c.vrai("comme à l'export", proche(couleur(film, 1, 0.5, 0.1), gris, 6), JSON.stringify(couleur(film, 1, 0.5, 0.1)));
    c.egal("le son de la séquence imbriquée", bips(film).map((t) => Math.round(t * 10) / 10), [0, 1, 2, 3, 4, 5]);
  },

  /** Deux caméras calées par le son, puis montées au clavier et à la souris. */
  async cameras(p, c, dossier) {
    await p.deposer("photo.png");
    await p.expert();
    await p.cliquer(`[data-clip="${(await p.clip()).id}"]`);
    await p.touche("Delete");
    await p.deposer("camera-b.mp4", "camera-a.mp4");
    await p.menu("Clip", "Séquence multicaméra…");
    await p.cliquer(".modal .btn:not(.ghost)");
    await p.waitForFunction(() => document.querySelectorAll("[data-clip]").length > 0);
    await p.calme();
    const multi = (await p.etat()).project.sequences.find((x) => x.multicam);
    const debut = Object.fromEntries(multi.video.flatMap((x) => x.clips).map((k) => [k.name.replace(/\..*/, ""), secs(k.start)]));
    c.vrai("calées à l'image près", Math.abs(debut["camera-b"] - debut["camera-a"] - 1.4) < 0.04, JSON.stringify(debut));
    let s = await p.seq();
    c.egal("la séquence est posée", s.video[0].clips.map((k) => k.content.kind), ["angle"]);
    const angle = (t) => s.video[0].clips.find((k) => k.start <= t * S && t * S < k.start + k.duration)?.content.angle;
    await p.aller_a(3);
    const autre = angle(3) === 0 ? "2" : "1";
    await p.touche(autre);
    s = await p.seq();
    c.egal("une touche coupe et change de caméra", [s.video[0].clips.length, angle(2.9), angle(3.1)], [2, 2 - Number(autre), Number(autre) - 1]);
    // La grille : on clique l'autre caméra.
    await p.aller_a(5);
    // Toutes les caméras côte à côte : un clic dans l'image monte l'autre.
    const ecran = await p.locator('[data-monitor="program"]').boundingBox();
    const grille = await p.pixel(0.25, 0.5);
    c.vrai("la grille montre les deux", !proche(grille, await p.pixel(0.75, 0.5), 40), JSON.stringify([grille, await p.pixel(0.75, 0.5)]));
    const vers = angle(5.1) === 0 ? 0.6 : 0.4;
    await p.mouse.click(ecran.x + ecran.width * vers, ecran.y + ecran.height * 0.5);
    await p.calme();
    s = await p.seq();
    c.egal("un clic aussi", [s.video[0].clips.length, angle(5.1) !== angle(4.9)], [3, true]);
    const film = path.join(dossier, "cameras.mp4");
    await p.sortir(film);
    const a = couleur(film, 2, 0.5, 0.5);
    const b = couleur(film, 4, 0.5, 0.5);
    c.vrai("les deux caméras sont dans le film", (proche(a, ROUGE, 8) && proche(b, VERT, 8)) || (proche(a, VERT, 8) && proche(b, ROUGE, 8)), JSON.stringify([a, b]));
  },

  /** Copies légères et passages préparés : plus fluides à lire, absents du fichier exporté. */
  async coulisses(p, c) {
    await p.deposer("lourd.mp4");
    await p.expert();
    await p.menu("Préférences", "Aperçu avec des copies légères");
    await p.waitForSelector(".media .light.ready", { timeout: 60000 });
    c.vrai("retenu", (await p.moteur("app_status")).prefs.proxies);
    await p.aller_a(1);
    c.vrai("mêmes couleurs avec la copie", proche(await p.pixel(0.5, 0.5), BLEU, 6), JSON.stringify(await p.pixel(0.5, 0.5)));
    await p.waitForSelector(".tl-piece");
    await p.touche("Enter");
    await p.waitForSelector(".tl-piece.ready", { timeout: 150000 });
    await p.waitForFunction(() => !document.querySelector(".tl-piece:not(.ready)"), null, { timeout: 150000 });
    const poids = await p.moteur("cache_size");
    c.vrai("le cache pèse quelque chose", poids > 1000, String(poids));
    await p.touche("Home");
    await p.keyboard.press("Space");
    await p.waitForTimeout(1200);
    c.vrai("le passage préparé a les bonnes couleurs", proche(await p.pixel(0.5, 0.5), BLEU, 6), JSON.stringify(await p.pixel(0.5, 0.5)));
    await p.keyboard.press("Space");
    // Un changement dans le montage rend le passage périmé.
    const id = (await p.clip()).id;
    await p.moteur("edit_apply", { op: { op: "add_effect", targets: [{ on: "clip", id }], kind: "grade", values: { saturation: -100 }, data: {} } });
    await p.waitForFunction(() => document.querySelector(".tl-piece:not(.ready)"));
    await p.touche("Control+z");
    await p.waitForFunction(() => !document.querySelector(".tl-piece:not(.ready)"));
    c.vrai("annuler retrouve le passage prêt", true);
    // Sans l'option, rien ne se refait tout seul une fois le cache vidé.
    await p.menu("Préférences", "Aperçu avec des copies légères");
    await p.menu("Préférences", "Vider le cache…");
    await p.waitForSelector(".modal .btn:not(.ghost):not([disabled])");
    await p.cliquer(".modal .btn:not(.ghost)");
    await p.waitForTimeout(300);
    c.egal("vidé", await p.moteur("cache_size"), 0);
  },

  // ─── Étape 3 : l'image ────────────────────────────────────────────────────

  /** Cadre, images clés, fusion, masque, fond vert, stabilisation, HDR : ce qu'on voit est ce qui sort. */
  async cadre(p, c, dossier) {
    await p.deposer("rouge.mp4");
    await p.expert();
    let id = (await p.clip()).id;
    await p.cliquer(`[data-clip="${id}"]`);
    await p.cliquer('.group-tabs >> text="Réglages"');
    // Échelle animée : 100 % au début, 50 % à 2 s.
    await p.aller_a(0);
    await p.cliquer('.slider:has(.slider-name:text-is("Échelle")) button[aria-label="Animer ce réglage"]');
    await p.aller_a(2);
    await p.regler("Échelle", 50);
    const k = (await p.clip()).look.scale.keys.map((x) => [secs(x.t), x.v]);
    c.egal("deux images clés", k, [[0, 100], [2, 50]]);
    await p.aller_a(1);
    c.vrai("à mi-chemin : le bord s'est rapproché", proche(await p.pixel(0.05, 0.5), [0, 0, 0], 4) && proche(await p.pixel(0.2, 0.4), ROUGE, 8), JSON.stringify([await p.pixel(0.05, 0.5), await p.pixel(0.2, 0.4)]));
    // Rotation et opacité au clavier.
    await p.regler("Opacité", 50);
    const film = path.join(dossier, "cadre.mp4");
    const vus = [];
    for (const t of [0, 1, 3]) {
      await p.aller_a(t);
      vus.push(await p.pixel(0.4, 0.4));
    }
    await p.sortir(film);
    [0, 1, 3].forEach((t, i) => c.vrai(`export identique à ${t} s`, proche(couleur(film, t, 0.4, 0.4), vus[i], 6), JSON.stringify([couleur(film, t, 0.4, 0.4), vus[i]])));
    // La courbe des images clés.
    await p.cliquer('.group-tabs >> text="Images clés"');
    c.vrai("la courbe est là", (await p.locator(".graph-keys button").count()) === 2);
    await p.touche("Control+z", 3);
    // Un second plan par-dessus : modes de fusion, masque, fond vert.
    await p.deposer("fondvert.mp4");
    await p.aller_a(0);
    const fond = (await p.etat()).project.media.find((m) => m.name.startsWith("fondvert")).id;
    await p.moteur("edit_apply", { op: { op: "place", sources: [{ content: { kind: "media", media: fond }, name: null, from: null, to: null, duration: null, no_video: false, no_audio: false }], at: 0, mode: "above", video: null, audio: null, ends: { until: null, back: false, fit: false } } });
    await p.calme();
    const dessus = (await p.seq()).video[1].clips[0].id;
    await p.cliquer(`[data-clip="${dessus}"]`);
    await p.cliquer('.group-tabs >> text="Réglages"');
    await p.aller_a(1);
    c.vrai("le fond vert cache tout", proche(await p.pixel(0.05, 0.3), [0, 177, 64], 10), JSON.stringify(await p.pixel(0.05, 0.3)));
    await p.selectOption('.adder[aria-label="Ajouter un effet"]', "key");
    await p.calme();
    c.vrai("fond vert retiré, le rouge apparaît", proche(await p.pixel(0.05, 0.3), ROUGE, 10), JSON.stringify(await p.pixel(0.05, 0.3)));
    c.vrai("le sujet reste", proche(await p.pixel(0.45, 0.5), [232, 176, 144], 14), JSON.stringify(await p.pixel(0.45, 0.5)));
    // Pipette : on prend la couleur dans l'image.
    await p.cliquer("text=Pipette");
    await p.moteur("edit_apply", { op: { op: "remove_effect", targets: [{ on: "clip", id: dessus }], effect: null, kind: "key" } });
    await p.touche("Control+z");
    // Masque ovale : le sujet reste au centre, le reste disparaît.
    await p.moteur("edit_apply", { op: { op: "remove_effect", targets: [{ on: "clip", id: dessus }], effect: null, kind: "key" } });
    await p.moteur("edit_apply", { op: { op: "add_mask", id: dessus, effect: null, form: "ellipse" } });
    await p.calme();
    c.vrai("masque : dedans et dehors", proche(await p.pixel(0.5, 0.5), [232, 176, 144], 14) && proche(await p.pixel(0.02, 0.05), ROUGE, 8), JSON.stringify([await p.pixel(0.5, 0.5), await p.pixel(0.02, 0.05)]));
    const m = (await p.seq()).video[1].clips[0].masks[0];
    // Le masque suit une trajectoire.
    await p.moteur("edit_apply", { op: { op: "set_key", target: { on: "clip", id: dessus }, path: `mask.${m.id}.x`, t: 0, v: 0, ease: "linear" } });
    await p.moteur("edit_apply", { op: { op: "set_key", target: { on: "clip", id: dessus }, path: `mask.${m.id}.x`, t: 2 * S, v: 60, ease: "linear" } });
    await p.aller_a(2);
    c.vrai("masque animé : il est parti à droite", proche(await p.pixel(0.3, 0.5), ROUGE, 8), JSON.stringify(await p.pixel(0.3, 0.5)));
    // Fusion : multiplier assombrit exactement.
    await p.moteur("edit_apply", { op: { op: "remove_mask", id: dessus, effect: null, mask: m.id } });
    await p.moteur("edit_apply", { op: { op: "patch", ids: [dessus], patch: { blend: "multiply" } } });
    await p.aller_a(1);
    const mul = await p.pixel(0.05, 0.3);
    c.vrai("multiplier", proche(mul, [0, Math.round((177 * 44) / 255), Math.round((64 * 43) / 255)], 8), JSON.stringify(mul));
    const film2 = path.join(dossier, "fusion.mp4");
    await p.sortir(film2);
    c.vrai("multiplier à l'export", proche(couleur(film2, 1, 0.05, 0.3), mul, 6));
  },

  /** Étalonnage : exposition, roues, courbes, LUT, copie, comparaison, oscilloscopes, transitions. */
  async couleurs(p, c, dossier) {
    await p.deposer("rouge.mp4", "vert.mp4", "bleu.mp4");
    // Mode Simple : une ambiance, puis partout.
    await p.cliquer('.rail >> text="Image"');
    await p.cliquer(".shot >> text=Noir et blanc");
    const gris = await p.pixel(0.5, 0.1);
    c.vrai("noir et blanc", Math.max(...gris) - Math.min(...gris) < 5, JSON.stringify(gris));
    await p.cliquer("text=Avant et après");
    c.vrai("avant à gauche, après à droite", proche(await p.pixel(0.2, 0.1), ROUGE, 8) && proche(await p.pixel(0.8, 0.1), gris, 6), JSON.stringify([await p.pixel(0.2, 0.1), await p.pixel(0.8, 0.1)]));
    await p.cliquer("text=Avant et après");
    await p.cliquer("text=Appliquer à tous les plans");
    c.egal("copié sur les autres", (await p.seq()).video[0].clips.map((k) => k.effects.map((e) => e.kind)), [["grade"], ["grade"], ["grade"]]);
    await p.touche("Control+z", 2);
    c.vrai("annulé", proche(await p.pixel(0.5, 0.1), ROUGE, 4));
    // Une LUT qui échange le rouge et le bleu.
    const cube = path.join(dossier, "echange.cube");
    const pts = [];
    for (let b = 0; b < 2; b++) for (let g = 0; g < 2; g++) for (let r = 0; r < 2; r++) pts.push(`${b} ${g} ${r}`);
    writeFileSync(cube, `TITLE "essai"\nLUT_3D_SIZE 2\n${pts.join("\n")}\n`);
    await p.expert();
    const id = (await p.clip()).id;
    await p.moteur("edit_apply", { op: { op: "add_effect", targets: [{ on: "clip", id }], kind: "lut", values: {}, data: { path: cube } } });
    await p.calme();
    const lut = await p.pixel(0.5, 0.1);
    c.vrai("LUT exacte", proche(lut, [ROUGE[2], ROUGE[1], ROUGE[0]], 4), JSON.stringify(lut));
    // Oscilloscopes et panneaux de couleur.
    await p.menu("Fenêtre", "Espace Couleur");
    c.vrai("oscilloscopes affichés", await p.isVisible(".scopes, .scope"));
    // Une transition à la coupe : au milieu, un mélange des deux.
    await p.moteur("edit_apply", { op: { op: "remove_effect", targets: [{ on: "clip", id }], effect: null, kind: "lut" } });
    await p.moteur("edit_apply", { op: { op: "trim", ids: [id, (await p.seq()).audio[0].clips[0].id], edge: "end", dt: -S, mode: "ripple" } });
    const suivant = (await p.clip(1)).id;
    await p.moteur("edit_apply", { op: { op: "trim", ids: [suivant, (await p.seq()).audio[0].clips[1].id], edge: "start", dt: S, mode: "ripple" } });
    await p.moteur("edit_apply", { op: { op: "set_transition", ids: [suivant], edge: "start", transition: { kind: "dissolve", duration: S } } });
    await p.aller_a(5);
    const melange = await p.pixel(0.5, 0.1);
    c.vrai("fondu à mi-chemin", proche(melange, ROUGE.map((x, i) => Math.round((x + VERT[i]) / 2)), 8), JSON.stringify(melange));
    const film = path.join(dossier, "etalonne.mp4");
    await p.sortir(film);
    c.vrai("fondu à l'export", proche(couleur(film, 5, 0.5, 0.1), melange, 6), JSON.stringify(couleur(film, 5, 0.5, 0.1)));
    c.vrai("rien ne bave après", proche(couleur(film, 6.5, 0.5, 0.1), VERT, 6));
  },

  /** Un plan qui tremble, et du HDR de téléphone. */
  async vrais(p, c, dossier) {
    await p.deposer("tremble.mp4");
    const avant = path.join(dossier, "avant.mp4");
    await p.exporter(avant);
    await p.cliquer('.rail >> text="Image"');
    await p.cliquer(".tile >> text=Stabiliser");
    // On exporte sans attendre l'analyse : le film doit quand même en tenir compte.
    const apres = path.join(dossier, "apres.mp4");
    await p.expert();
    await p.sortir(apres);
    const [a, b] = [agite(avant), agite(apres)];
    c.vrai("le tremblement disparaît", b < a * 0.35, `${a.toFixed(2)} puis ${b.toFixed(2)}`);
    c.vrai("aucun bord noir", couleur(apres, 1, 0.003, 0.5).some((x) => x > 0) || couleur(avant, 1, 0.03, 0.5).every((x) => x < 12));
    await p.waitForFunction(() => window.__TAURI_INTERNALS__.invoke("backstage").then((x) => x.steady === null));
    await p.expert(false);
    await p.touche("Control+a");
    await p.touche("Delete");
    await p.deposer("hdr.mp4");
    await p.aller_a(0.5);
    const [gris, blanc] = [await p.pixel(0.25, 0.5), await p.pixel(0.75, 0.5)];
    c.vrai("le gris HDR reste neutre", Math.max(...gris) - Math.min(...gris) < 6, JSON.stringify(gris));
    c.vrai("lumineux sans être brûlé", gris[0] > 150 && gris[0] < 235 && blanc[0] > gris[0] + 12, JSON.stringify([gris, blanc]));
    const film = path.join(dossier, "hdr.mp4");
    await p.exporter(film);
    c.vrai("même image à l'export", proche(couleur(film, 0.5, 0.25, 0.5), gris, 6), JSON.stringify(couleur(film, 0.5, 0.25, 0.5)));
    c.egal("le film est en Rec.709", sonde(film).video.couleur.slice(0, 3), ["bt709", "bt709", "bt709"]);
  },

  // ─── Étape 4 : le son ─────────────────────────────────────────────────────

  /** Volume, côtés, fondus, courbes, musique qui s'efface sous la voix, et niveau final mesuré par ailleurs. */
  async son(p, c, dossier) {
    await p.deposer("voix.m4a");
    const place = await p.seq();
    // Une voix seule : sur une piste ordinaire, pas celle de la musique.
    const v = place.audio.flatMap((x) => x.clips)[0];
    c.vrai("la voix est posée", !!v);
    await p.moteur("edit_apply", { op: { op: "patch_track", id: place.audio.find((x) => x.clips.length).id, patch: { role: "voice", duck: 0 } } });
    await p.deposer("musique.wav");
    await p.expert();
    const s = await p.seq();
    const piste = s.audio.find((x) => x.role === "music");
    c.vrai("la musique a sa piste, et s'efface", piste?.clips.length === 1 && piste.duck > 0, JSON.stringify(s.audio.map((x) => [x.role, x.duck, x.clips.length])));
    const m = piste.clips[0].id;
    await p.moteur("edit_apply", { op: { op: "trim", ids: [m], edge: "end", dt: 12 * S - piste.clips[0].duration, mode: "normal" } });
    const film = path.join(dossier, "voix.wav");
    const sortir = async (f) => {
      await p.moteur("export_start", { settings: { ...(await reglages(p)), format: "wav", path: f }, sequence: null });
      await p.fini(f);
    };
    await sortir(film);
    // 277 Hz n'existe que dans la musique, à droite. On parle de 1 à 3 s ; elle bat deux fois par seconde.
    const [parle, tait] = [niveau(film, 1.8, 2.8, 277)[1], niveau(film, 0.3, 0.8, 277)[1]];
    c.vrai("musique baissée de 12 dB sous la voix", Math.abs(tait - parle - 12) < 1.5, `${tait} puis ${parle}`);
    // Volume, panoramique et fondu, au clip.
    await p.moteur("edit_apply", { op: { op: "patch_track", id: piste.id, patch: { duck: 0 } } });
    await p.moteur("edit_apply", { op: { op: "patch", ids: [v.id], patch: { disabled: true } } });
    const base = path.join(dossier, "base.wav");
    await sortir(base);
    await p.moteur("edit_apply", { op: { op: "set_many", target: { on: "clip", id: m }, values: [["sound.gain", -6], ["sound.pan", 1]], t: 0 } });
    await p.moteur("edit_apply", { op: { op: "patch", ids: [m], patch: { fadeIn: 2 * S } } });
    const regle = path.join(dossier, "regle.wav");
    await sortir(regle);
    const [a, b] = [niveau(base, 5, 7), niveau(regle, 5, 7)];
    c.vrai("−6 dB à droite, plus rien à gauche", Math.abs(b[1] - a[1] + 6) < 0.1 && b[0] < -90, JSON.stringify([a, b]));
    const montee = [0.2, 1, 2.5].map((x) => niveau(regle, x, x + 0.1)[1] - niveau(base, x, x + 0.1)[1]);
    c.vrai("arrivée en douceur", montee[0] < -25 && Math.abs(montee[1] + 12) < 1.5 && Math.abs(montee[2] + 6) < 0.1, JSON.stringify(montee));
    // Une courbe de volume sur la piste : 0 dB à 4 s, −20 dB à 8 s.
    for (const [t, db] of [[4, 0], [8, -20]]) await p.moteur("edit_apply", { op: { op: "set_key", target: { on: "track", id: piste.id }, path: "gain", t: t * S, v: db, ease: "linear" } });
    const courbe = path.join(dossier, "courbe.wav");
    await sortir(courbe);
    const chute = niveau(regle, 5.95, 6.05)[1] - niveau(courbe, 5.95, 6.05)[1];
    c.vrai("courbe de volume : −10 dB à mi-chemin", Math.abs(chute - 10) < 0.6, chute);
    // Tout remettre, puis régler le film pour Internet, au bouton.
    await p.touche("Control+z", 5);
    await p.moteur("edit_apply", { op: { op: "patch", ids: [v.id], patch: { disabled: false } } });
    await p.expert(false);
    await p.cliquer('.rail >> text="Son"');
    await p.cliquer("text=Régler le volume pour Internet");
    await p.waitForSelector("text=Volume du film réglé");
    const net = path.join(dossier, "net.wav");
    await sortir(net);
    const n = lufs(net);
    c.vrai("−14 LUFS mesurés ailleurs, crêtes sous −1 dB", Math.abs(n.i + 14) <= 0.5 && n.crete <= -1, JSON.stringify(n));
    await p.cliquer("text=Revenir au volume d'origine");
    c.egal("le réglage s'enlève", (await p.seq()).master.effects.length, 0);
    // Nettoyer le bruit : le souffle entre les mots descend, la voix reste.
    await p.moteur("edit_apply", { op: { op: "patch_track", id: piste.id, patch: { muted: true } } });
    const sale = path.join(dossier, "sale.wav");
    await sortir(sale);
    await p.moteur("edit_apply", { op: { op: "add_effect", targets: [{ on: "clip", id: v.id }], kind: "denoise", values: { amount: 80 }, data: {} } });
    const propre = path.join(dossier, "propre.wav");
    await sortir(propre);
    const [av, ap] = [niveau(sale, 7.6, 8.8)[0], niveau(propre, 7.6, 8.8)[0]];
    const [vv, vp] = [niveau(sale, 5.2, 6.8, 180)[0], niveau(propre, 5.2, 6.8, 180)[0]];
    c.vrai("le souffle descend, la voix reste", av - ap > 8 && Math.abs(vv - vp) < 1, JSON.stringify([av, ap, vv, vp]));
  },

  /** Titres, formes, générique et sous-titres à la main, jusque dans le fichier exporté. */
  async texte(p, c, dossier) {
    await p.deposer("rouge.mp4", "vert.mp4");
    await p.aller_a(1);
    await p.cliquer(".rail >> text=Texte");
    await p.cliquer(".model >> text=Grand titre");
    await p.fill(".side textarea", "Été");
    await p.keyboard.press("Tab");
    await p.calme();
    const clips = async () => (await p.seq()).video.flatMap((x) => x.clips);
    let titre = (await clips()).find((k) => k.content.kind === "title");
    c.egal("le titre commence à la tête de lecture", secs(titre.start), 1);
    // Une étoile, plus loin, en haut à gauche.
    await p.aller_a(7);
    await p.cliquer("text=Un autre titre").catch(() => undefined);
    await p.cliquer('.side button[aria-label="Étoile"]');
    const forme = (await clips()).find((k) => k.content.kind === "shape");
    c.vrai("l'étoile est posée", forme && secs(forme.start) === 7);
    await p.moteur("edit_apply", { op: { op: "set_many", target: { on: "clip", id: forme.id }, values: [["look.x", -30], ["look.y", -25]], t: 7 * S } });
    // Un sous-titre écrit à la main.
    await p.touche("Escape");
    await p.aller_a(3);
    await p.cliquer('.side >> text="Sous-titres"');
    await p.cliquer("text=Sous-titre ici");
    await p.fill(".captions textarea", "Bonjour à tous");
    await p.keyboard.press("Tab");
    await p.calme();
    const st = (await p.seq()).captions.items;
    c.egal("sous-titre écrit", [st.length, st[0].text, secs(st[0].start), secs(st[0].end)], [1, "Bonjour à tous", 3, 5.5]);
    // Dans la timeline, on le tire par sa fin, puis on annule.
    const bande = await p.locator(".tl-line").boundingBox();
    await p.tirer([bande.x + bande.width - 2, bande.y + 10], [bande.x + bande.width - 2 - 60, bande.y + 10]);
    const court = (await p.seq()).captions.items[0];
    c.vrai("raccourci à la souris", secs(court.start) === 3 && court.end < st[0].end - 0.2 * S, secs(court.end));
    await p.touche("Control+z");
    const film = path.join(dossier, "texte.mp4");
    await p.moteur("export_start", { settings: { ...(await reglages(p)), captions: "image", path: film }, sequence: null });
    await p.fini(film);
    c.vrai("titre : absent avant, blanc et centré pendant", blancs(film, 0.9, [0.2, 0.3, 0.6, 0.4]) === 0 && blancs(film, 2.5, [0.2, 0.3, 0.6, 0.4]) > 300, [blancs(film, 0.9, [0.2, 0.3, 0.6, 0.4]), blancs(film, 2.5, [0.2, 0.3, 0.6, 0.4])].join());
    // Le texte est sur un fond presque noir : on compte ses points.
    const sombre = (f, s) => blancs(f, s, [0.2, 0.8, 0.6, 0.18], (v) => v < 48);
    c.vrai("sous-titre : en bas, de 3 à 5,5 s, pas une image de plus", [0, 1, 1, 0].every((v, i) => v === (sombre(film, [2.95, 3.02, 5.45, 5.52][i]) > 1000 ? 1 : 0)), [2.95, 3.02, 5.45, 5.52].map((x) => sombre(film, x)).join());
    const vert = couleur(film, 8, 0.5, 0.5);
    c.vrai("l'étoile est là où on l'a mise", !proche(couleur(film, 8, 0.2, 0.25), vert, 30) && proche(couleur(film, 8, 0.8, 0.25), vert, 10), JSON.stringify([couleur(film, 8, 0.2, 0.25), vert]));
    // Un fichier à part, et plus rien dans l'image.
    const sans = path.join(dossier, "sans.mp4");
    await p.moteur("export_start", { settings: { ...(await reglages(p)), captions: "file", range: [2 * S, 5 * S], path: sans }, sequence: null });
    await p.fini(sans);
    c.egal("fichier SRT à côté, calé sur la partie exportée", readFileSync(path.join(dossier, "sans.srt"), "utf8"), "1\r\n00:00:01,000 --> 00:00:03,000\r\nBonjour à tous\r\n\r\n");
    c.vrai("rien dans l'image", sombre(sans, 1.5) < 100, sombre(sans, 1.5));
    // Enregistrer en VTT, tout effacer, rouvrir.
    const vtt = path.join(dossier, "mes sous-titres.vtt");
    await p.reponse(vtt);
    await p.cliquer("text=Enregistrer en fichier…");
    await p.waitForSelector("text=Sous-titres enregistrés.");
    c.egal("VTT", readFileSync(vtt, "utf8"), "WEBVTT\n\n00:00:03.000 --> 00:00:05.500\nBonjour à tous\n\n");
    writeFileSync(path.join(dossier, "autre.srt"), Buffer.from("1\n00:00:00,500 --> 00:00:02,000\n<i>D\xe9j\xe0</i> vu\n\n2\n00:00:02,000 --> 00:00:03,000\nDeux\nlignes\n", "latin1"));
    await p.deposer(path.join(dossier, "autre.srt"));
    const lus = (await p.seq()).captions.items;
    c.egal("SRT déposé, accents d'un vieux fichier compris", lus.map((x) => [x.text, secs(x.start), secs(x.end)]), [["Déjà vu", 0.5, 2], ["Deux\nlignes", 2, 3]]);
    await p.cliquer('.toast >> text="Annuler"');
    c.egal("les anciens reviennent d'un clic", (await p.seq()).captions.items.map((x) => x.text), ["Bonjour à tous"]);
    writeFileSync(path.join(dossier, "faux.srt"), "rien du tout");
    c.vrai("un faux fichier est refusé avec un message", /sous-titres/.test(await p.refus("captions_import", { path: path.join(dossier, "faux.srt") })));
    // Un générique défile de bas en haut.
    await p.cliquer('.side >> text="Titres"');
    await p.aller_a(0);
    await p.moteur("edit_apply", { op: { op: "delete", ids: [titre.id], ripple: false } });
    await p.touche("Escape");
    await p.cliquer(".model >> text=Générique");
    titre = (await clips()).find((k) => k.content.kind === "title" && k.content.title.roll);
    const gen = path.join(dossier, "gen.mp4");
    await p.moteur("export_start", { settings: { ...(await reglages(p)), captions: "none", path: gen }, sequence: null });
    await p.fini(gen);
    const [haut, pied] = [[0.2, 0, 0.6, 0.4], [0.2, 0.5, 0.6, 0.25]];
    const vu = [3, 6.5].map((x) => [blancs(gen, x, haut), blancs(gen, x, pied)]);
    c.vrai("le générique monte", titre && vu[0][1] > vu[0][0] && vu[1][0] > vu[1][1], JSON.stringify(vu));
  },

  /** Quelqu'un parle : Vids écrit, sur l'ordinateur, avec les bonnes dates. */
  async parole(p, c, dossier) {
    const dit = (s) => s.toLowerCase().normalize("NFD").replace(/[^a-z0-9 ]+/g, " ").split(/\s+/).filter(Boolean);
    await p.deposer(path.join(ici, "medias/parole-fr.ogg"), "musique.wav");
    await p.cliquer(".rail >> text=Texte");
    await p.cliquer('.side >> text="Sous-titres"');
    await p.click(".side .btn.primary");
    await p.waitForSelector(".toast >> text=sous-titres en place", { timeout: 120000 });
    await p.calme();
    const s = await p.seq();
    const mots = dit(s.captions.items.map((x) => x.text).join(" "));
    const attendu = dit("Bonjour à tous. Aujourd'hui, nous allons couper une vidéo en trois minutes, sans rien installer d'autre. Ensuite, on ajoute une musique, un titre, et le film est prêt à être partagé avec toute la famille.");
    const justes = attendu.filter((m) => mots.includes(m)).length / attendu.length;
    c.vrai("neuf mots sur dix, au moins, sont justes", justes >= 0.9, `${justes.toFixed(2)} : ${mots.join(" ")}`);
    const i = s.captions.items;
    c.vrai("le premier arrive quand on se met à parler", Math.abs(secs(i[0].start) - 1.58) < 0.15 && Math.abs(secs(i.at(-1).end) - 13.2) < 0.4, JSON.stringify(i.map((x) => [secs(x.start), secs(x.end)])));
    c.vrai("deux lignes au plus, sans chevauchement", i.every((x, n) => x.text.split("\n").length <= 2 && (n === 0 || i[n - 1].end <= x.start)));
    // On corrige, on annule tout.
    await p.fill(".captions li:first-child textarea", "Bonjour à toutes et à tous !");
    await p.keyboard.press("Tab");
    await p.calme();
    c.egal("corrigé", (await p.seq()).captions.items[0].text, "Bonjour à toutes et à tous !");
    await p.touche("Control+z", 2);
    c.egal("annulé d'un coup", (await p.seq()).captions.items.length, 0);
    // On arrête en route : rien n'est écrit.
    await p.click(".side .btn.primary");
    await p.click('.toast >> text="Arrêter"');
    await p.waitForFunction(() => !document.querySelector(".toast .bar"), null, { timeout: 60000 });
    c.egal("arrêté : rien d'écrit", (await p.seq()).captions.items.length, 0);
    // L'anglais est reconnu tout seul.
    await p.moteur("project_new", { name: "" });
    await p.deposer(path.join(ici, "medias/parole-en.ogg"));
    await p.moteur("transcribe", { language: null });
    const en = dit((await p.seq()).captions.items.map((x) => x.text).join(" ")).join(" ");
    c.vrai("de l'anglais", /today we are going to cut a video in (3|three) minutes/.test(en), en);
    // Un film muet le dit clairement.
    await p.moteur("project_new", { name: "" });
    await p.deposer("photo.png");
    c.vrai("personne ne parle : un message clair", /Personne ne parle/.test(await p.refus("transcribe", { language: null })));
  },

  // ─── Étape 6 : le confort des pros ────────────────────────────────────────

  /** Un film déjà monté se redécoupe, et les silences s'en vont sans la musique. */
  async cherche(p, c, dossier) {
    // Un seul fichier fait de plans rouge, vert, bleu et rouge, avec un flash blanc au milieu du vert.
    const film = path.join(dossier, "monte.mp4");
    fabrique(film, "-f", "lavfi", "-i", "color=0xC03030:s=640x360:r=25:d=2", "-f", "lavfi", "-i", "color=0x30A050:s=640x360:r=25:d=3", "-f", "lavfi", "-i", "color=0x3050C0:s=640x360:r=25:d=1", "-f", "lavfi", "-i", "color=0xC03030:s=640x360:r=25:d=2", "-f", "lavfi", "-i", "aevalsrc='0.3*sin(2*PI*400*t)*(between(t,1,3)+between(t,5,6.5))':s=48000:d=8", "-filter_complex", "[0][1][2][3]concat=n=4,drawbox=c=white:t=fill:enable='eq(n,80)'", "-c:v", "libx264", "-pix_fmt", "yuv420p", "-c:a", "aac");
    await p.deposer(film, "musique.wav");
    let s = await p.seq();
    await p.cliquer(`[data-clip="${s.video[0].clips[0].id}"]`);
    await p.menu("Édition", "Séparer les plans…");
    await p.waitForSelector(".found");
    c.egal("quatre plans, le flash n'en est pas un", await p.textContent(".found strong"), "4");
    await p.cliquer(".modal >> text=Appliquer");
    s = await p.seq();
    c.egal("coupé pile à chaque plan", places(s.video[0]), [[0, 2], [2, 3], [5, 1], [6, 2]]);
    c.egal("le son lié est coupé avec", places(s.audio.find((t) => t.role !== "music" && t.clips.length)).length, 4);
    await p.touche("Control+z");
    c.egal("une seule étape à annuler", (await p.seq()).video[0].clips.length, 1);
    // Les silences : 0 à 1, 3 à 5, 6,5 à 8 s.
    const avant = (await p.seq()).audio.find((t) => t.role === "music").clips[0];
    await p.cliquer(".side >> text=Retirer les silences…");
    await p.waitForSelector(".quiet-bars");
    await p.waitForTimeout(300);
    const { ranges } = await p.moteur("silences", { settings: { threshold: null, least: S / 2, margin: Math.round(0.12 * S) } });
    c.egal("trois silences trouvés", ranges.map((r) => r.map((t) => Math.round((t / S) * 10) / 10)), [[0, 0.9], [3.1, 4.9], [6.6, 8]]);
    await p.cliquer('.modal .actions >> text="Retirer"');
    s = await p.seq();
    const fin = Math.max(...s.video[0].clips.map((k) => k.start + k.duration)) / S;
    c.vrai("le film a raccourci d'autant", Math.abs(fin - (8 - 0.88 - 1.76 - 1.38)) < 0.13, fin);
    c.egal("la musique n'a pas bougé", (({ start, duration }) => [start, duration])(s.audio.find((t) => t.role === "music").clips[0]), [avant.start, avant.duration]);
    await p.cliquer(".strip").catch(() => undefined);
    const sortie = path.join(dossier, "sans-silence.mp4");
    await p.moteur("edit_apply", { op: { op: "patch_track", id: s.audio.find((t) => t.role === "music").id, patch: { muted: true } } });
    await p.moteur("export_start", { settings: { ...(await reglages(p)), captions: "none", path: sortie }, sequence: null });
    await p.fini(sortie);
    const debuts = bips(sortie, 0.05);
    c.vrai("dans le fichier, on parle presque sans pause", debuts.length === 2 && debuts[0] < 0.2 && debuts[1] > 2 && debuts[1] < 2.4, debuts.join());
    c.egal("image et son finissent ensemble", Math.abs(sonde(sortie).duree - fin) < 0.06, true);
  },

  /** Une image du film part dans OpenPics, revient, et le film change. */
  async retouche(p, c, dossier) {
    await p.deposer("rouge.mp4", "photo.png");
    await p.expert();
    await p.touche("Escape");
    await p.aller_a(2);
    // OpenPics n'est pas installé ici : Vids le dit et demande où il est.
    await p.touche("Control+Alt+p");
    await p.waitForSelector("text=OpenPics est introuvable");
    let s = await p.seq();
    const image = s.video.flatMap((t) => t.clips).find((k) => /ocv$/.test(k.name) || /^Image/.test(k.name));
    c.vrai("l'image est posée au-dessus, à la tête de lecture", image && secs(image.start) === 2 && secs(image.duration) === 2, JSON.stringify(image && [image.name, secs(image.start), secs(image.duration)]));
    // Un faux OpenPics : il note ce qu'on lui demande d'ouvrir.
    const trace = path.join(dossier, "ouvert.txt");
    const faux = path.join(dossier, "openpics.exe");
    writeFileSync(faux, `#!/bin/sh\nprintf %s "$1" > "${trace}"\n`, { mode: 0o755 });
    await p.reponse(faux);
    await p.cliquer("text=Montrer OpenPics…");
    for (let i = 0; i < 50 && !existsSync(trace); i++) await p.waitForTimeout(100);
    const ocv = readFileSync(trace, "utf8");
    c.vrai("OpenPics reçoit un fichier .ocv", /Image.*\.ocv$/.test(ocv) && existsSync(ocv), ocv);
    c.vrai("l'image est celle du film", proche(await p.pixel(0.05, 0.1), ROUGE));
    // On l'enregistre retouchée : verte.
    const autre = path.join(dossier, "retouche");
    mkdirSync(autre);
    vertir(ocv, autre);
    for (let i = 0; i < 60 && !proche(await p.pixel(0.05, 0.1), VERT, 25); i++) await p.waitForTimeout(100);
    c.vrai("elle change toute seule dans le montage", proche(await p.pixel(0.05, 0.1), VERT, 25), JSON.stringify(await p.pixel(0.05, 0.1)));
    const film = path.join(dossier, "retouche.mp4");
    await p.sortir(film);
    c.vrai("et dans le film exporté", proche(couleur(film, 1, 0.05, 0.1), ROUGE, 15) && proche(couleur(film, 3, 0.05, 0.1), VERT, 25) && proche(couleur(film, 4.5, 0.05, 0.1), ROUGE, 15), JSON.stringify([1, 3, 4.5].map((x) => couleur(film, x, 0.05, 0.1))));
    // Une photo du montage : son clip montre la version retouchée, l'original ne bouge pas.
    rmSync(trace);
    s = await p.seq();
    const photo = s.video.flatMap((t) => t.clips).find((k) => k.name.startsWith("photo"));
    await p.cliquer(`[data-clip="${photo.id}"]`);
    await p.touche("Control+Alt+p");
    for (let i = 0; i < 50 && !existsSync(trace); i++) await p.waitForTimeout(100);
    c.vrai("la photo part en copie .ocv", /photo\.ocv$/.test(readFileSync(trace, "utf8")));
    const apres = (await p.seq()).video.flatMap((t) => t.clips).find((k) => k.id === photo.id);
    c.vrai("le clip suit la copie", apres.content.media !== photo.content.media && apres.duration === photo.duration);
  },

  /** Un montage part vers un autre logiciel et en revient, dans les trois formats. */
  async echange(p, c, dossier) {
    await p.deposer("rouge.mp4", "vert.mp4", "bleu.mp4", "musique.wav");
    await p.expert();
    let s = await p.seq();
    const [r, v, b] = s.video[0].clips;
    await p.moteur("edit_apply", { op: { op: "set_transition", ids: [v.id], edge: "start", transition: { kind: "dissolve", duration: S } } });
    await p.moteur("edit_apply", { op: { op: "speed", ids: [b.id], num: 2, den: 1, reversed: false, ripple: true } });
    await p.moteur("edit_apply", { op: { op: "split", t: 2 * S, ids: [r.id] } });
    await p.moteur("edit_apply", { op: { op: "add_marker", t: 3 * S } });
    s = await p.seq();
    const plan = (q) => q.video[0].clips.map((k) => [k.start, k.duration, k.sourceIn, k.speed.num / k.speed.den, k.transitionIn?.duration ?? 0].map((x) => (x > 1000 ? Math.round((x / S) * 100) / 100 : x)));
    const voulu = plan(s);
    const avant = path.join(dossier, "avant.mp4");
    await p.sortir(avant);
    for (const [ext, nom] of [["xml", "XML"], ["otio", "OpenTimelineIO"], ["edl", "EDL"]]) {
      await p.menu("Fichier", "Envoyer à un autre logiciel…");
      await p.waitForSelector(".modal .segments");
      await p.cliquer(`.modal .segments >> text="${nom}"`);
      const f = path.join(dossier, `montage.${ext}`);
      await p.reponse(f);
      await p.cliquer(".modal >> text=Enregistrer…");
      await p.waitForSelector(".modal", { state: "detached" });
      const n = (await p.etat()).project.sequences.length;
      await p.reponse(f);
      await p.menu("Fichier", "Ouvrir le montage d'un autre logiciel…");
      for (let i = 0; i < 80 && (await p.etat()).project.sequences.length === n; i++) await p.waitForTimeout(100);
      const q = await p.seq();
      // Le vert commence à sa première image : dans une EDL, son fondu part donc de la coupe, et il est plus court.
      const debuts = (x) => x.map(([a, d, dans, k]) => [Math.round((a - dans / k) * 20) / 20, Math.round((a + d) * 20) / 20, k]);
      if (ext === "edl") c.egal(`${nom} : les mêmes images aux mêmes instants`, debuts(plan(q)), debuts(voulu));
      else c.egal(`${nom} : le même montage revient`, plan(q), voulu);
      c.egal(`${nom} : aucun fichier perdu`, (await p.etat()).missing.length, 0);
      const film = path.join(dossier, `${ext}.mp4`);
      await p.sortir(film);
      const ici = [0.5, 1.5, 3, 7, 13].map((t) => [couleur(avant, t, 0.5, 0.3), couleur(film, t, 0.5, 0.3)]);
      c.vrai(`${nom} : le même film à l'export`, sonde(film).video.images === sonde(avant).video.images && ici.every(([x, y]) => proche(x, y, 6)), JSON.stringify([sonde(film), sonde(avant), ici]));
    }
    // Un montage dont les fichiers ont disparu s'ouvre quand même, et propose de les chercher.
    const loin = path.join(dossier, "loin.edl");
    writeFileSync(loin, "TITLE: Loin\nFCM: NON-DROP FRAME\n001  AX V C 00:00:00:00 00:00:02:00 01:00:00:00 01:00:02:00\n* FROM CLIP NAME: perdu.mov\n");
    await p.reponse(loin);
    await p.menu("Fichier", "Ouvrir le montage d'un autre logiciel…");
    await p.waitForSelector("text=perdu.mov");
    c.egal("un fichier absent garde sa place", (await p.seq()).video[0].clips.length, 1);
    await p.touche("Escape");
    const faux = path.join(dossier, "faux.xml");
    writeFileSync(faux, "<html><body>non</body></html>");
    await p.reponse(faux);
    await p.menu("Fichier", "Ouvrir le montage d'un autre logiciel…");
    await p.waitForSelector("text=Ce fichier n'est pas un montage que Vids sache lire.");
    c.vrai("un fichier étranger est refusé sans casse", (await p.seq()).name === "Loin");
  },

  /** Raccourcis à soi, palette, espaces de travail : gardés d'une fois sur l'autre. */
  async confort(p, c) {
    await p.deposer("rouge.mp4");
    await p.expert();
    await p.touche("Control+Alt+k");
    await p.fill(".modal .find", "ajouter un marqueur");
    c.egal("la recherche isole un raccourci", await p.locator(".shortcuts tr").count(), 1);
    await p.cliquer(".shortcuts tr >> text=Modifier");
    await p.touche("Control+Shift+y");
    c.vrai("la nouvelle touche s'affiche", /Y/.test(await p.textContent(".shortcuts tr kbd")));
    await p.touche("Escape");
    await p.aller_a(2);
    await p.touche("Control+Shift+y");
    c.egal("elle pose un marqueur", (await p.seq()).markers.map((m) => secs(m.t)), [2]);
    await p.aller_a(3);
    await p.touche("m");
    c.egal("l'ancienne ne fait plus rien", (await p.seq()).markers.length, 1);
    // La palette trouve une commande par quelques lettres.
    await p.touche("Control+Shift+p");
    await p.keyboard.type("couper toutes");
    c.vrai("une commande au moins", (await p.locator(".palette-list li").count()) >= 1);
    await p.touche("Enter");
    c.egal("elle s'exécute", (await p.seq()).video[0].clips.length, 2);
    // Un espace de travail : on ferme l'historique, on enregistre, on change, on revient.
    const onglets = () => p.locator(".group-tabs button").allTextContents();
    const tous = await onglets();
    await p.menu("Fenêtre", "Historique");
    const mien = await onglets();
    c.egal("panneau fermé", tous.length - mien.length, 1);
    await p.menu("Fenêtre", "Enregistrer cet espace…");
    await p.fill(".modal input", "Chez moi");
    await p.touche("Enter");
    await p.menu("Fenêtre", "Espace Couleur");
    c.vrai("autre espace, autres panneaux", JSON.stringify(await onglets()) !== JSON.stringify(mien));
    await p.aller();
    await p.waitForSelector(".menubar");
    await p.menu("Fenêtre", "Chez moi");
    c.egal("l'espace enregistré revient après un redémarrage", await onglets(), mien);
    await p.touche("Control+Alt+k");
    await p.cliquer(".modal >> text=Tout remettre comme au départ");
    await p.touche("Escape");
    await p.aller_a(4);
    await p.touche("m");
    c.egal("raccourcis d'origine remis", (await p.seq()).markers.length, 2);
  },

  /** La file d'export, dans tous les formats d'un coup. */
  async file(p, c, dossier) {
    await p.deposer("rouge.mp4", "vert.mp4");
    await p.expert();
    const base = { ...(await reglages(p)), captions: "none", width: 640, height: 360, range: [5 * S, 7 * S] };
    const voulu = { h265: ["mp4", "hevc", "aac"], av1: ["mp4", "av1", "aac"], webm: ["webm", "vp9", "opus"], prores: ["mov", "prores", "pcm_s16le"], dnxhr: ["mov", "dnxhd", "pcm_s16le"], m4a: ["m4a", null, "aac"], mp3: ["mp3", null, "mp3"], wav: ["wav", null, "pcm_s16le"], flac: ["flac", null, "flac"] };
    for (const [format, [ext]] of Object.entries(voulu)) await p.moteur("export_start", { settings: { ...base, format, path: path.join(dossier, `${format}.${ext}`) }, sequence: null });
    await p.touche("Control+m");
    c.egal("neuf exports dans la file", await p.locator(".job").count(), 9);
    for (const [format, [ext, image, son]] of Object.entries(voulu)) {
      const f = path.join(dossier, `${format}.${ext}`);
      await p.fini(f);
      const x = sonde(f);
      c.vrai(`${format} : codecs`, (x.video?.codec ?? null) === image && x.son.codec.replace("s24", "s16") === son, JSON.stringify([x.video?.codec, x.son?.codec]));
      c.vrai(`${format} : durée`, Math.abs(x.duree - 2) < 0.07 && (!image || x.video.images === 60), JSON.stringify([x.duree, x.video?.images]));
      if (image) c.vrai(`${format} : couleurs et coupe`, proche(couleur(f, 0.5, 0.5, 0.3), ROUGE, 6) && proche(couleur(f, 1.5, 0.5, 0.3), VERT, 6), JSON.stringify([couleur(f, 0.5, 0.5, 0.3), couleur(f, 1.5, 0.5, 0.3)]));
    }
  },

  /** GIF et suite d'images. */
  async images(p, c, dossier) {
    await p.deposer("rouge.mp4", "vert.mp4");
    await p.expert();
    await p.touche("Control+m");
    await p.selectOption(".modal select", "gif");
    const gif = path.join(dossier, "film.gif");
    await p.reponse(gif);
    await p.click(".modal >> text=Ajouter à la file et exporter");
    await p.fini(gif);
    const g = sonde(gif);
    c.egal("GIF : taille et durée", [g.video.codec, g.video.w, g.video.h, Math.round(g.duree * 10) / 10, g.son ?? null], ["gif", 640, 360, 11, null]);
    c.vrai("GIF : couleurs", proche(couleur(gif, 2, 0.5, 0.3), ROUGE, 12) && proche(couleur(gif, 8, 0.5, 0.3), VERT, 12), JSON.stringify([couleur(gif, 2, 0.5, 0.3), couleur(gif, 8, 0.5, 0.3)]));
    await p.touche("Escape");
    const png = path.join(dossier, "film.png");
    await p.moteur("export_start", { settings: { ...(await reglages(p)), captions: "none", format: "png", range: [5.8 * S, 6.2 * S], path: png }, sequence: null });
    await p.fini(path.join(dossier, "film"));
    const liste = readdirSync(path.join(dossier, "film")).sort();
    c.egal("une image par image du film", [liste.length, liste[0], liste[11]], [12, "film_000001.png", "film_000012.png"]);
    const point = (n) => couleur(path.join(dossier, "film", liste[n]), 0, 0.5, 0.3);
    c.vrai("la coupe tombe juste", proche(point(5), ROUGE) && proche(point(6), VERT), JSON.stringify([point(5), point(6)]));
  },

  /** Voix off : on parle pendant que le film défile ; la voix se pose où l'on était, sur une piste libre. */
  async voix(p, c, dossier) {
    await p.deposer("rouge.mp4");
    await p.cliquer('.rail >> text="Son"');
    await p.aller_a(2);
    await p.click("text=Enregistrer ma voix");
    await p.waitForSelector(".voice .count");
    await p.waitForSelector(".voice .rec", { timeout: 6000 });
    await p.waitForTimeout(1500);
    const tete = await p.locator(".timecode").first().evaluate((e) => (e.value ?? e.textContent).split(":").reduce((a, x) => a * 60 + Number(x), 0));
    c.vrai("le film défile pendant qu'on parle", (await p.moteur("voice_state")).on && tete >= 3, tete);
    c.vrai("le niveau bouge", await p.locator(".voice .level i").evaluate((e) => e.style.transform !== "scaleX(0)" && e.style.transform !== ""));
    const [dit, clic] = [(await p.moteur("voice_state")).seconds, Date.now()];
    await p.click("text=Terminer");
    await p.waitForSelector("text=Enregistrer ma voix");
    const plus = (Date.now() - clic) / 1000;
    await p.calme();
    const s = await p.seq();
    const pistes = s.audio.filter((x) => x.clips.length);
    const voix = pistes[1]?.clips[0];
    c.vrai("posée à 2 s, sur une piste à elle", pistes.length === 2 && voix.start === 2 * S && dit > 1.5 && secs(voix.duration) >= dit && secs(voix.duration) < dit + plus + 0.3, JSON.stringify([pistes.length, voix && secs(voix.start), voix && secs(voix.duration), dit, plus]));
    const f = path.join(dossier, "voix.mp4");
    await p.exporter(f);
    // Le micro d'essai siffle à 300 Hz.
    const [avant, pendant] = [niveau(f, 1.2, 1.9, 300)[0], niveau(f, 2.3, 3, 300)[0]];
    c.vrai("on l'entend dans le film, au bon endroit", pendant > -25 && avant < -50, `${avant} puis ${pendant}`);
    // La barre d'espace arrête tout, et rien ne se perd.
    await p.cliquer('.rail >> text="Son"');
    await p.aller_a(4);
    await p.click("text=Enregistrer ma voix");
    await p.waitForSelector(".voice .rec", { timeout: 6000 });
    await p.click("text=Jeter et recommencer");
    await p.waitForSelector("text=Enregistrer ma voix");
    await p.calme();
    c.egal("jeté : rien de posé", (await p.seq()).audio.flatMap((x) => x.clips).length, 2);
    await p.touche("Control+z");
    c.egal("annulé d'un coup", (await p.seq()).audio.flatMap((x) => x.clips).length, 1);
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
