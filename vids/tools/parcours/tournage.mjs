// Tourne les plans du film : la vraie interface et le vrai moteur, pilotés image par image, curseur compris.
// Usage : node tournage.mjs <dossier des vidéos> <dossier de sortie> [en] [plan,plan…]
import { spawnSync } from "node:child_process";
import { existsSync, mkdirSync, rmSync, writeFileSync } from "node:fs";
import path from "node:path";
import { S, banc, finir, page } from "./banc.mjs";
import { applique, monter, rushs, video } from "./demo.mjs";

const args = process.argv.slice(2);
const en = args.includes("en");
const [videos, out, choix] = args.filter((x) => x !== "en");
const L = (fr, a) => (en ? a : fr);
const sortie = path.resolve(out);
mkdirSync(sortie, { recursive: true });
const r = rushs(path.resolve(videos), en);
const doux = (x) => x * x * (3 - 2 * x);

/** Un plan : des captures, et pour chaque image du film laquelle montrer et où est le curseur. */
class Plan {
  constructor(p, nom) {
    Object.assign(this, { p, nom, vues: 0, images: [], x: 1330, y: 560, bas: false, porte: 0 });
    this.dossier = path.join(sortie, nom);
    rmSync(this.dossier, { recursive: true, force: true });
    mkdirSync(this.dossier, { recursive: true });
  }
  async vue() {
    await this.p.evaluate(() => window.__calme());
    await this.p.screenshot({ path: path.join(this.dossier, `${String(this.vues++).padStart(4, "0")}.jpg`), type: "jpeg", quality: 93 });
  }
  note() {
    this.images.push([this.vues - 1, Math.round(this.x), Math.round(this.y), this.bas ? 1 : 0, this.porte]);
  }
  async image() {
    await this.vue();
    this.note();
  }
  tiens(n) {
    for (let i = 0; i < n; i++) this.note();
  }
  /** Amène le curseur là, en `n` images. Sans survol utile, une seule capture sert à tout le trajet. */
  async va(x, y, n, o = {}) {
    const [x0, y0] = [this.x, this.y];
    for (let i = 1; i <= n; i++) {
      const u = doux(i / n);
      this.x = x0 + (x - x0) * u;
      this.y = y0 + (y - y0) * u - (o.arc ?? 0) * Math.sin(Math.PI * u);
      await this.p.mouse.move(this.x, this.y);
      if (o.vivant || i === n) await this.image();
      else this.note();
    }
  }
  async vers(cible, n, o = {}) {
    const b = await this.p.locator(cible).first().boundingBox();
    await this.va(b.x + b.width * (o.u ?? 0.5), b.y + b.height * (o.v ?? 0.5), n, o);
  }
  async clic(tenu = 2) {
    this.bas = true;
    this.tiens(tenu);
    await this.p.mouse.down();
    await this.p.mouse.up();
    this.bas = false;
    await this.image();
  }
  async lecture(de, n) {
    for (let i = 0; i < n; i++) {
      await this.p.moteur("seek", { monitor: "program", t: Math.round((de + i / 30) * S) });
      await this.image();
    }
  }
}
const x_de = async (p, id, s) => {
  // L'abscisse d'un instant du montage, d'après la place d'un clip à l'écran.
  const k = (await p.seq()).video.flatMap((t) => t.clips).find((c) => c.id === id);
  const b = await p.boite(id);
  return b.x + (b.width * (s * S - k.start)) / k.duration;
};
const attendre = async (p, ms = 2500) => {
  await p.waitForTimeout(ms); // vignettes et formes d'onde
  await p.calme();
};
const mer = async (p) => (await video(p))[0];

const scenes = {
  async ouverture(p, f) {
    await monter(p, r, en);
    await p.touche("Escape");
    await p.cliquer(".rail button >> nth=0");
    await attendre(p);
    await f.lecture(0.35, 140);
  },
  async deposer(p, f) {
    const glisse = (type, x, y) => p.evaluate(([type, paths, x, y]) => window.__emettre(`tauri://drag-${type}`, { type, paths, position: { x, y } }), [type, [r.mer], x, y]);
    f.x = 1400;
    f.y = 640;
    f.porte = 4;
    await f.vue();
    f.note();
    await f.va(1180, 560, 8);
    await glisse("enter", 1180, 560);
    await f.va(560, 330, 26, { arc: 60 });
    f.tiens(4);
    f.porte = 0;
    await p.deposer(r.mer, r.cretes, r.dunes, r.nuit);
    await attendre(p);
    await f.image();
    f.tiens(14);
    await f.va(640, 470, 20);
    f.tiens(20);
  },
  async couper(p, f) {
    await p.deposer(r.mer, r.cretes, r.dunes, r.nuit);
    await attendre(p);
    let k = await mer(p);
    f.x = 700;
    f.y = 480;
    await f.image();
    const b = await p.boite(k.id);
    // La tête de lecture suit le curseur dans la règle.
    await f.va(await x_de(p, k.id, 2), b.y - 14, 12);
    f.bas = true;
    await p.mouse.down();
    await f.va(await x_de(p, k.id, 5), b.y - 14, 16, { vivant: true });
    await p.mouse.up();
    f.bas = false;
    f.tiens(3);
    await f.vers(`.strip >> text=${L("Couper ici", "Split here")}`, 12);
    await f.clic();
    f.tiens(8);
    const reste = (await video(p))[1];
    await f.va(await x_de(p, reste.id, 7), b.y + b.height * 0.45, 10);
    await f.clic();
    f.tiens(3);
    await f.vers(`.strip >> text=${L("Supprimer", "Delete")}`, 11);
    await f.clic();
    f.tiens(9);
    k = (await video(p))[1];
    const c = await p.boite(k.id);
    await f.va(c.x + c.width - 3, c.y + c.height * 0.5, 13);
    f.bas = true;
    await p.mouse.down();
    await f.va(await x_de(p, k.id, 9), c.y + c.height * 0.5, 22, { vivant: true });
    f.tiens(3);
    await p.mouse.up();
    f.bas = false;
    await attendre(p, 800);
    await f.image();
    f.tiens(20);
  },
  async musique(p, f) {
    await monter(p, { ...r }, en, true);
    const son = (await p.seq()).audio.flatMap((t) => t.clips).find((k) => k.duration > 15 * S);
    await applique(p, { op: "delete", ids: [son.id], ripple: false });
    await attendre(p);
    f.x = 1290;
    f.y = 420;
    f.porte = 1;
    await f.image();
    await f.va(560, 640, 20, { arc: 40 });
    f.tiens(2);
    f.porte = 0;
    await p.deposer(r.musique);
    await attendre(p);
    await f.image();
    f.tiens(12);
    await f.va(700, 560, 16);
    f.tiens(8);
  },
  async titre(p, f) {
    await monter(p, r, en, true);
    await p.aller_a(0.5);
    await p.cliquer(".rail button >> nth=3");
    await attendre(p);
    f.x = 760;
    f.y = 330;
    await f.image();
    await f.vers(".model >> nth=0", 14);
    f.bas = true;
    f.tiens(2);
    f.bas = false;
    await p.cliquer(".model >> nth=0");
    await p.aller_a(1.6);
    await f.image();
    f.tiens(5);
    await p.click(".side textarea");
    await p.keyboard.press("Control+a");
    await f.vers(".side textarea", 8);
    for (const lettre of L("Cap au sud", "Heading south")) {
      await p.keyboard.type(lettre);
      await p.waitForTimeout(60);
      await f.image();
      f.tiens(2);
    }
    await p.keyboard.press("Tab");
    await p.calme();
    await f.image();
    f.tiens(24);
  },
  async ambiance(p, f) {
    await monter(p, r, en);
    await p.touche("Escape");
    await p.aller_a(11.4);
    await p.cliquer(`[data-clip="${(await video(p))[2].id}"]`);
    await p.cliquer(".rail button >> nth=1");
    await attendre(p);
    f.x = 860;
    f.y = 380;
    await f.image();
    for (const n of [1, 3, 6, 8, 2]) {
      await f.vers(`.shot >> nth=${n}`, 5);
      await p.waitForTimeout(260); // le survol se montre après un court instant
      await f.image();
      f.tiens(n === 2 ? 2 : 7);
    }
    await f.clic();
    f.tiens(24);
  },
  async bascule(p, f) {
    await monter(p, r, en);
    await p.touche("Escape");
    await p.cliquer(".rail button >> nth=0");
    await p.aller_a(7.4);
    await attendre(p);
    f.x = 900;
    f.y = 330;
    await f.image();
    await f.vers(".expert", 16);
    f.bas = true;
    f.tiens(2);
    f.bas = false;
    await p.expert();
    await p.source(L("Nuit au lac", "Night by the lake"));
    await p.aller_a(4, "source");
    await p.aller_a(7.4);
    await attendre(p);
    await p.mouse.move(f.x, f.y);
    await f.image();
    f.tiens(40);
  },
  async couleur(p, f) {
    await monter(p, r, en);
    await p.touche("Escape");
    const [, , dunes] = await video(p);
    await applique(p, { op: "add_effect", targets: [{ on: "clip", id: dunes.id }], kind: "wheels", values: {}, data: {} });
    await p.expert();
    await p.menu(L("Fenêtre", "Window"), L("Espace Couleur", "Colour workspace"));
    await p.cliquer(`[data-clip="${dunes.id}"]`);
    await p.aller_a(10.6);
    // Le panneau s'ouvre là où sont les roues.
    await p.evaluate(() => document.querySelector(".wheels").scrollIntoView({ block: "center" }));
    await attendre(p);
    const disques = await p.locator(".disc").all();
    // On va trop loin, puis on revient : l'image et l'onde suivent.
    for (const [i, dx, dy, n] of [[0, -0.12, 0.05, 22], [2, 0.11, -0.01, 24]]) {
      const b = await disques[i].boundingBox();
      const [cx, cy] = [b.x + b.width / 2, b.y + b.height / 2];
      if (!i) {
        f.x = cx - 160;
        f.y = cy + 90;
        await p.mouse.move(f.x, f.y);
        await f.image();
      }
      await f.va(cx, cy, 9);
      f.bas = true;
      await p.mouse.down();
      await f.va(cx + dx * 2.4 * b.width, cy - dy * 2.4 * b.width, n / 2, { vivant: true });
      await f.va(cx + dx * b.width, cy - dy * b.width, n / 2, { vivant: true });
      await p.mouse.up();
      f.bas = false;
      f.tiens(2);
    }
    await f.lecture(10.6, 62);
  },
  async exporter(p, f) {
    await monter(p, r, en);
    await p.touche("Escape");
    await p.aller_a(16);
    await p.cliquer(".rail button >> nth=4");
    await attendre(p);
    f.x = 800;
    f.y = 300;
    await f.image();
    const film = path.join(path.dirname(r.mer), L("Cap au sud.mp4", "Heading south.mp4"));
    rmSync(film, { force: true });
    await p.reponse(film);
    const bouton = `.side >> text=${L("Exporter la vidéo", "Export the video")}`;
    await f.vers(bouton, 14);
    f.bas = true;
    f.tiens(2);
    f.bas = false;
    f.debut = f.images.length;
    await p.click(bouton);
    // L'export avance à sa vitesse ; le film en garde quelques images, dans l'ordre.
    for (let n = 0; n < 400; n++) {
      await p.screenshot({ path: path.join(f.dossier, `${String(f.vues++).padStart(4, "0")}.jpg`), type: "jpeg", quality: 93 });
      f.note();
      const j = (await p.moteur("export_list")).find((x) => x.path === film);
      if (j && !["running", "waiting"].includes(j.state)) break;
      await p.waitForTimeout(150);
    }
    f.fin = f.images.length;
    await p.calme();
    await f.image();
    f.tiens(30);
    if (!existsSync(film)) throw new Error("le film d'exemple n'est pas sorti");
  },
};
// Les fichiers que le curseur porte, au début : une image de chaque vidéo.
mkdirSync(path.join(sortie, "fiches"), { recursive: true });
for (const cle of ["mer", "cretes", "dunes", "nuit"]) spawnSync("ffmpeg", ["-v", "error", "-y", "-ss", "2", "-i", r[cle], "-frames:v", "1", "-vf", "scale=300:-1", path.join(sortie, "fiches", `${cle}.jpg`)]);
const voulus = Object.entries(scenes).filter(([n]) => !choix || choix.split(",").includes(n));
const equipes = 3;
await Promise.all(
  Array.from({ length: equipes }, async (_, e) => {
    for (const [i, [nom, jouer]] of voulus.entries()) {
      if (i % equipes !== e) continue;
      const b = await banc(5700 + i);
      const p = await page(b.port, { taille: { width: 1280, height: 720 }, finesse: nom === "ouverture" ? 3 : 2, sombre: nom === "couleur", langue: en ? "en-US" : undefined });
      p.setDefaultTimeout(40000);
      const f = new Plan(p, nom);
      try {
        await jouer(p, f);
        // Un script plutôt qu'un JSON : une page ouverte depuis le disque ne peut pas lire de fichier.
        writeFileSync(path.join(f.dossier, "plan.js"), `(window.PLANS ??= {}).${nom} = ${JSON.stringify({ images: f.images, debut: f.debut, fin: f.fin })};\n`);
        console.log(nom, f.images.length, "images,", f.vues, "captures");
      } catch (x) {
        console.error(nom, x.message.slice(0, 500));
        await p.screenshot({ path: path.join(sortie, `arret-${nom}.jpg`), type: "jpeg" });
        process.exitCode = 1;
      }
      await p.fermerPage();
      await b.fermer();
    }
  }),
);
await finir();
