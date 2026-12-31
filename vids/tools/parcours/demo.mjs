// Le film de démonstration, monté comme le ferait une personne : sert aux captures du site et au tournage du spot.
import { existsSync, linkSync, mkdirSync, rmSync } from "node:fs";
import path from "node:path";
import { S, cible } from "./banc.mjs";

const NOMS = {
  mer: ["Mer au couchant.mp4", "Sea at sunset.mp4"],
  cretes: ["Crêtes au matin.mp4", "Ridges at dawn.mp4"],
  dunes: ["Dunes.mp4", "Dunes.mp4"],
  nuit: ["Nuit au lac.mp4", "Night by the lake.mp4"],
  musique: ["Musique.wav", "Music.wav"],
};
/** Les vidéos fabriquées par `showcase/rushs.mjs` et `promo/musique.py`, sous leur nom français ou anglais. */
export function rushs(dossier, en) {
  const ici = path.join(cible, en ? "demo-en" : "demo-fr");
  rmSync(ici, { recursive: true, force: true });
  mkdirSync(ici, { recursive: true });
  const o = {};
  for (const [cle, noms] of Object.entries(NOMS)) {
    const source = path.join(dossier, noms[0]);
    if (!existsSync(source)) throw new Error(`${source} manque : voir tools/README.md`);
    o[cle] = path.join(ici, noms[en ? 1 : 0]);
    linkSync(source, o[cle]);
  }
  return o;
}

export const applique = (p, op) => p.moteur("edit_apply", { op });
export const video = async (p) => (await p.seq()).video[0].clips;
export const titre = async (p) => (await p.seq()).video.flatMap((t) => t.clips).find((k) => k.content.kind === "title");
/** Raccourcit le plan `n` à `s` secondes en tirant sa fin : la suite se resserre. */
export async function durees(p, voulu) {
  for (const [n, s] of voulu.entries()) {
    const k = (await video(p))[n];
    // Le son lié suit son image, comme à la souris.
    const lies = [k.id, ...(await p.seq()).audio.flatMap((t) => t.clips).filter((c) => c.link && c.link === k.link).map((c) => c.id)];
    await applique(p, { op: "trim", ids: lies, edge: "end", dt: Math.round(s * S) - k.duration, mode: "ripple" });
  }
}
export async function monter(p, r, en, sansTitre) {
  await p.deposer(r.mer, r.cretes, r.dunes, r.nuit);
  await durees(p, [5, 4, 5, 6]);
  await p.cliquer(`[aria-label="${en ? "See the whole timeline" : "Voir tout le montage"}"]`);
  await p.deposer(r.musique);
  for (const k of (await video(p)).slice(1)) await applique(p, { op: "set_transition", ids: [k.id], edge: "start", transition: { kind: "dissolve", duration: S } });
  if (sansTitre) return;
  await p.aller_a(0.5);
  await p.cliquer(`.rail >> text=${en ? "Text" : "Texte"}`);
  await p.cliquer(".model >> nth=0");
  await p.fill(".side textarea", en ? "Heading south" : "Cap au sud");
  await p.keyboard.press("Tab");
  await p.calme();
}
