// Ouvre la vraie interface branchée sur le vrai moteur (exemple `banc` de l'appli), et la pilote comme une personne.
import { spawn, spawnSync } from "node:child_process";
import { copyFileSync, existsSync, linkSync, mkdirSync, mkdtempSync, renameSync, rmSync, writeFileSync } from "node:fs";
import { createRequire } from "node:module";
import path from "node:path";
import { fileURLToPath } from "node:url";

const ici = path.dirname(fileURLToPath(import.meta.url));
export const racine = path.resolve(ici, "../..");
export const cible = process.env.CARGO_TARGET_DIR ?? path.join(racine, "target");
const medias = path.join(cible, "medias");
export const media = (nom) => path.join(medias, nom);
const require = createRequire(import.meta.url);
const { chromium } = require("playwright");
/** Une seconde, en tops. */
export const S = 705_600_000;

export function fabriquer() {
  const r = spawnSync("bash", [path.join(racine, "tools/medias.sh"), medias], { stdio: ["ignore", "ignore", "inherit"] });
  if (r.status !== 0) throw new Error("médias d'essai non fabriqués");
}

/** Un banc neuf : préférences et récents vides, dans un dossier jeté à la fin. */
export async function banc(port, prefs) {
  const programme = process.env.BANC ?? path.join(cible, "debug/examples/banc");
  if (!existsSync(programme)) throw new Error(`banc absent : ${programme} (voir tools/README.md)`);
  // Un lien, pas une copie : en mode test, le programme pèse plusieurs centaines de Mo.
  const dossier = mkdtempSync(path.join(cible, "banc-"));
  linkSync(programme, path.join(dossier, "banc"));
  writeFileSync(path.join(dossier, "portable"), "");
  mkdirSync(path.join(dossier, "data"));
  if (prefs) writeFileSync(path.join(dossier, "data/prefs.json"), JSON.stringify(prefs));
  let p;
  const lancer = async () => {
    const env = { ...process.env };
    const lib = path.join(racine, "ffmpeg/sortie/lib");
    if (process.platform === "linux") env.LD_LIBRARY_PATH = [lib, env.LD_LIBRARY_PATH].filter(Boolean).join(":");
    p = spawn(path.join(dossier, "banc"), [path.join(racine, "ui/dist"), String(port)], { cwd: dossier, env });
    p.stderr.on("data", (d) => process.stderr.write(d));
    await new Promise((bon, mauvais) => {
      p.stdout.on("data", (d) => String(d).includes("prêt") && bon());
      p.on("exit", (code) => mauvais(new Error(`le banc s'est arrêté (${code})`)));
    });
  };
  const tuer = (signal) =>
    new Promise((fini) => {
      p.removeAllListeners("exit");
      if (p.exitCode !== null || p.signalCode !== null) return fini();
      p.on("exit", fini);
      p.kill(signal);
    });
  await lancer();
  return {
    port,
    dossier,
    arrete: () => p.exitCode !== null || p.signalCode !== null,
    /** Coupe net, comme une panne de courant, et relance. */
    async planter() {
      await tuer("SIGKILL");
      await lancer();
    },
    async fermer() {
      await tuer();
      rmSync(dossier, { recursive: true, force: true });
    },
  };
}

let navigateur = null;

export async function page(port, o = {}) {
  navigateur ??= chromium.launch(); // la promesse, pas son résultat : plusieurs pages s'ouvrent à la fois
  const contexte = await (await navigateur).newContext({
    viewport: o.taille ?? { width: 1440, height: 860 },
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
  p.aller = async () => {
    // La première page d'une machine froide peut être longue : navigateur, polices et carte graphique logicielle démarrent.
    await p.goto(`http://127.0.0.1:${port}/`, { timeout: 60000 });
    await p.waitForSelector(".appbar", { timeout: 60000 });
  };
  await p.aller();

  p.calme = async () => {
    await p.evaluate(() => window.__calme());
    await p.waitForTimeout(60);
    await p.evaluate(() => window.__calme());
  };
  p.moteur = (nom, args) => p.evaluate(([n, a]) => window.__TAURI_INTERNALS__.invoke(n, a ?? {}), [nom, args]);
  /** Le message d'une commande que le moteur refuse ; rien si elle passe. */
  p.refus = (nom, args) => p.evaluate(([n, a]) => window.__TAURI_INTERNALS__.invoke(n, a ?? {}).then(() => null, (e) => e.message), [nom, args]);
  p.etat = () => p.moteur("project_state");
  /** La séquence ouverte. */
  p.seq = async () => {
    const { project } = await p.etat();
    return project.sequences.find((s) => s.id === project.active);
  };
  /** Prépare la réponse de la prochaine boîte de fichiers du système. */
  p.reponse = (r) => p.evaluate((x) => window.__fichiers.push(x), r);
  /** Dépose des fichiers, comme depuis l'explorateur. */
  p.deposer = async (...noms) => {
    await p.evaluate((x) => window.__deposer(x), noms.map((n) => (path.isAbsolute(n) ? n : media(n))));
    await p.waitForTimeout(150);
    await p.waitForFunction(() => !document.querySelector(".toast .bar"));
    await p.calme();
  };
  p.cliquer = async (cible, options) => {
    await p.click(cible, options);
    await p.calme();
  };
  p.touche = async (t, n = 1) => {
    for (let i = 0; i < n; i++) await p.keyboard.press(t);
    await p.calme();
  };
  /** Le `n`-ième clip d'une piste (0 : la première), vidéo ou son. */
  p.clip = async (n = 0, piste = 0, genre = "video") => {
    const s = await p.seq();
    return (s[genre][piste]?.clips ?? [])[n];
  };
  p.boite = async (id) => p.locator(`[data-clip="${id}"]`).boundingBox();
  /** Tire de (x0, y0) à (x1, y1) à l'écran. */
  p.tirer = async (de, a, o = {}) => {
    for (const k of o.touches ?? []) await p.keyboard.down(k);
    await p.mouse.move(...de);
    await p.mouse.down();
    await p.mouse.move(de[0] + (a[0] - de[0]) / 3, de[1] + (a[1] - de[1]) / 3, { steps: 3 });
    await p.mouse.move(...a, { steps: 6 });
    if (o.avant) await o.avant();
    await p.mouse.up();
    for (const k of o.touches ?? []) await p.keyboard.up(k);
    await p.calme();
  };
  /** Amène la tête de lecture à cet instant (secondes). */
  p.aller_a = async (s, monitor = "program") => {
    await p.moteur("seek", { monitor, t: Math.round(s * S) });
    await p.calme();
  };
  /** Couleur [r, v, b] de l'image du montage à cet endroit (fractions). */
  p.pixel = (u, v, monitor = "program") =>
    p.evaluate(
      async ([u, v, monitor]) => {
        const buf = await window.__TAURI_INTERNALS__.invoke("view_shot", { monitor, width: 320 });
        const d = new DataView(buf);
        const [w, h] = [d.getUint32(0, true), d.getUint32(4, true)];
        const i = 8 + (Math.min(h - 1, Math.floor(v * h)) * w + Math.min(w - 1, Math.floor(u * w))) * 4;
        return [...new Uint8Array(buf, i, 3)];
      },
      [u, v, monitor],
    );
  /** Règle un curseur en tapant sa valeur. */
  p.regler = async (nom, valeur, dans = "") => {
    const champ = p.locator(`${dans} .slider`, { has: p.locator(`.slider-name:text-is("${nom}")`) }).first().locator(".slider-value");
    await champ.click();
    await champ.fill(String(valeur));
    await champ.press("Enter");
    await p.calme();
  };
  p.expert = async (on = true) => {
    if ((await p.getAttribute(".expert", "aria-checked")) !== String(on)) await p.cliquer(".expert");
    if (on) await p.touche("\\"); // tout le montage à l'écran
  };
  /** Attend la fin de l'export vers ce fichier. */
  p.fini = async (fichier) => {
    const fin = Date.now() + 150000;
    for (;;) {
      const j = (await p.moteur("export_list")).find((x) => x.path === fichier && !["running", "waiting"].includes(x.state));
      if (j) return void (await p.calme());
      if (Date.now() > fin) throw new Error(`export trop long : ${fichier}`);
      await p.waitForTimeout(100);
    }
  };
  /** Exporte par l'interface du mode Simple et attend la fin. */
  p.exporter = async (fichier) => {
    await p.cliquer(".rail >> text=Exporter");
    await p.reponse(fichier);
    await p.click(".side >> text=Exporter la vidéo");
    await p.fini(fichier);
  };
  /** Ouvre un média du panneau Projet dans la source (mode Expert). */
  p.source = async (nom) => {
    await p.dblclick(`.media:has-text("${nom}")`);
    await p.calme();
  };
  /** Choisit une ligne d'un menu. */
  p.menu = async (menu, ligne) => {
    await p.click(`.menubar >> text="${menu}"`);
    await p.cliquer(`.menu .item:has(.label:text-is("${ligne}"))`);
  };
  /** Exporte depuis le mode Expert, sans passer par la fenêtre. */
  p.sortir = async (fichier) => {
    await p.touche("Control+m");
    await p.reponse(fichier);
    await p.click(".modal >> text=Ajouter à la file et exporter");
    await p.fini(fichier);
    await p.touche("Escape");
  };
  p.fermerPage = () => contexte.close();
  return p;
}

export async function finir() {
  await (await navigateur)?.close();
  navigateur = null;
}

// ─── Contrôle des fichiers produits ─────────────────────────────────────────

const lire = (outil, args) => {
  // Le ffmpeg du système charge ses bibliothèques, pas celles que Vids fabrique.
  const { LD_LIBRARY_PATH: _, ...env } = process.env;
  const r = spawnSync(outil, args, { maxBuffer: 1 << 28, env });
  if (r.status !== 0) throw new Error(`${outil} : ${r.stderr}`);
  return r.stdout;
};
/** Fabrique un média d'essai propre à un parcours. */
export const fabrique = (fichier, ...args) => void lire("ffmpeg", ["-v", "error", "-y", ...args, fichier]);
/** Fait ce que ferait OpenPics en enregistrant : même document, repeint en vert, écrit d'un coup. `ailleurs` : dossier vide où travailler. */
export function vertir(ocv, ailleurs) {
  const doc = path.join(ailleurs, "doc.ocv");
  copyFileSync(ocv, doc);
  mkdirSync(path.join(ailleurs, "layers"));
  const calque = spawnSync("unzip", ["-Z1", doc]).stdout.toString().split("\n").find((n) => n.startsWith("layers/"));
  const { width, height } = JSON.parse(spawnSync("unzip", ["-p", doc, "document.json"]).stdout.toString());
  fabrique(path.join(ailleurs, calque), "-f", "lavfi", "-i", `color=0x2D9D4B:s=${width}x${height}`, "-frames:v", "1", "-pix_fmt", "rgba");
  const r = spawnSync("zip", ["-q", doc, calque], { cwd: ailleurs });
  if (r.status !== 0) throw new Error(`zip : ${r.stderr}`);
  renameSync(doc, ocv);
}
/** Flux, durée, nombre d'images, cadence. */
export function sonde(fichier) {
  const j = JSON.parse(lire("ffprobe", ["-v", "error", "-count_frames", "-show_streams", "-show_format", "-of", "json", fichier]));
  const v = j.streams.find((s) => s.codec_type === "video");
  const a = j.streams.find((s) => s.codec_type === "audio");
  return { duree: Number(j.format.duration), octets: Number(j.format.size), video: v && { codec: v.codec_name, w: v.width, h: v.height, cadence: v.avg_frame_rate, images: Number(v.nb_read_frames), couleur: [v.color_space, v.color_transfer, v.color_primaries, v.color_range], debut: Number(v.start_time) }, son: a && { codec: a.codec_name, hz: Number(a.sample_rate), voies: a.channels, debut: Number(a.start_time) } };
}
/** Couleur d'un point d'une image du fichier. */
export function couleur(fichier, s, u, v) {
  const px = lire("ffmpeg", ["-v", "error", "-ss", String(s), "-i", fichier, "-frames:v", "1", "-vf", "scale=320:180:out_range=pc:in_color_matrix=bt709", "-f", "rawvideo", "-pix_fmt", "rgb24", "-"]);
  const i = (Math.floor(v * 180) * 320 + Math.floor(u * 320)) * 3;
  return [...px.subarray(i, i + 3)];
}
/** Points presque blancs (ou retenus par `garde`) d'une partie de l'image (x, y, largeur, hauteur de 0 à 1), sur une image réduite à 640 × 360. */
export function blancs(fichier, s, [x, y, l, h], garde = (v) => v > 225) {
  const px = lire("ffmpeg", ["-v", "error", "-ss", String(s), "-i", fichier, "-frames:v", "1", "-vf", `scale=640:360:out_range=pc,crop=${l * 640}:${h * 360}:${x * 640}:${y * 360}`, "-f", "rawvideo", "-pix_fmt", "gray", "-"]);
  return px.reduce((n, v) => n + garde(v), 0);
}
/** Niveau de chaque voie en dB, filtré à une fréquence ou non, entre deux instants. */
export function niveau(fichier, de, a, hz) {
  const filtre = `atrim=${de}:${a},${hz ? `bandpass=f=${hz}:w=20,` : ""}astats=metadata=0`;
  const { LD_LIBRARY_PATH: _, ...env } = process.env;
  const r = spawnSync("ffmpeg", ["-hide_banner", "-i", fichier, "-af", filtre, "-f", "null", "-"], { env, maxBuffer: 1 << 26 });
  const v = [...String(r.stderr).matchAll(/RMS level dB: (-?[\d.]+|-inf)/g)].map((m) => (m[1] === "-inf" ? -120 : Number(m[1])));
  return v.slice(0, 2);
}
/** Niveau perçu (LUFS) et crête vraie (dBTP) du fichier, mesurés par un autre logiciel que le nôtre. */
export function lufs(fichier) {
  const { LD_LIBRARY_PATH: _, ...env } = process.env;
  const r = String(spawnSync("ffmpeg", ["-hide_banner", "-i", fichier, "-af", "ebur128=peak=true", "-f", "null", "-"], { env, maxBuffer: 1 << 26 }).stderr);
  const fin = r.slice(r.lastIndexOf("Summary:"));
  return { i: Number(fin.match(/I:\s+(-?[\d.]+)/)[1]), crete: Number(fin.match(/Peak:\s+(-?[\d.]+)/)[1]) };
}
/** Instants (secondes) où le son démarre après un silence. */
export function bips(fichier, seuil = 0.1) {
  const b = lire("ffmpeg", ["-v", "error", "-i", fichier, "-ac", "1", "-ar", "8000", "-f", "f32le", "-"]);
  const f = new Float32Array(b.buffer.slice(b.byteOffset, b.byteOffset + (b.byteLength & ~3)));
  const out = [];
  let quiet = 1e9;
  f.forEach((x, i) => {
    if (Math.abs(x) > seuil) {
      if (quiet > 800) out.push(i / 8000);
      quiet = 0;
    } else quiet++;
  });
  return out;
}
export const proche = (a, b, ecart = 12) => a.every((x, i) => Math.abs(x - b[i]) <= ecart);

/** Chaque image d'un film de 720 lignes fait avec rouge, vert et bleu : ['r', 12] pour la 12e image du rouge (0 à 149). */
export function suite(fichier) {
  const [w, l] = [1280, 1280 * 2 * 3];
  const px = lire("ffmpeg", ["-v", "error", "-i", fichier, "-vf", "crop=1280:2:0:600,scale=out_range=pc:in_color_matrix=bt709", "-fps_mode", "passthrough", "-f", "rawvideo", "-pix_fmt", "rgb24", "-"]);
  const out = [];
  for (let k = 0; k + l <= px.length; k += l) {
    let x = 0;
    while (x < w && !(px[k + x * 3] > 215 && px[k + x * 3 + 1] > 215 && px[k + x * 3 + 2] > 215)) x++;
    const rgb = [0, 1, 2].map((i) => px[k + ((x + 640) % w) * 3 + i]);
    const max = Math.max(...rgb);
    out.push([max < 40 ? "n" : "rvb"[rgb.indexOf(max)], x === w ? null : (Math.round(x / 8) + 149) % 150]); // le carré part de 8
  }
  return out;
}

/** Points qui jurent avec ceux du dessus et du dessous : les peignes d'un film entrelacé, sur la partie haute de l'image. */
export function peignes(fichier, s) {
  const px = lire("ffmpeg", ["-v", "error", "-ss", String(s), "-i", fichier, "-frames:v", "1", "-vf", "crop=1280:600:0:60", "-f", "rawvideo", "-pix_fmt", "gray", "-"]);
  let n = 0;
  for (let i = 1280; i < px.length - 1280; i++) n += (px[i] - px[i - 1280]) * (px[i] - px[i + 1280]) > 900;
  return n;
}

/** À quel point l'image change d'une image à l'autre (0 : fixe). */
export function agite(fichier) {
  const t = String(lire("ffmpeg", ["-v", "error", "-i", fichier, "-vf", "scale=640:360,crop=560:300,tblend=all_mode=difference,signalstats,metadata=print:key=lavfi.signalstats.YAVG:file=-", "-f", "null", "-"]));
  const v = [...t.matchAll(/YAVG=([\d.]+)/g)].map((m) => Number(m[1])).slice(5, -5);
  return v.reduce((a, b) => a + b, 0) / v.length;
}
