// Monte le film à partir des plans tournés par tools/parcours/tournage.mjs.
// Usage : node render.mjs <dossier des plans> <sortie.mp4> [en]            le film entier
//         node render.mjs <dossier des plans> <dossier> [en] <image,image>  quelques images, pour regarder
import { spawn, spawnSync } from "node:child_process";
import { createRequire } from "node:module";
import { mkdirSync, rmSync, writeFileSync } from "node:fs";
import path from "node:path";
const { chromium } = createRequire(import.meta.url)("playwright");
const args = process.argv.slice(2), en = args.includes("en");
const [plans, sortie, choix] = args.filter((x) => x !== "en");
const env = { ...process.env };
delete env.LD_LIBRARY_PATH;
const EQUIPES = 4;
const nav = await chromium.launch({ args: ["--allow-file-access-from-files"] });
const ouvrir = async () => {
  const page = await nav.newPage({ viewport: { width: 1920, height: 1080 }, deviceScaleFactor: 1 });
  page.on("pageerror", (e) => { console.error(e.message); process.exitCode = 1; });
  await page.goto(`file://${path.join(import.meta.dirname, "film.html")}?plans=${encodeURIComponent("file://" + path.resolve(plans))}${en ? "&langue=en" : ""}`);
  await page.evaluate(() => window.__ready);
  return page;
};
const tirer = async (page, f, dossier) => {
  await page.evaluate((f) => window.seek(f), f);
  await page.screenshot({ path: path.join(dossier, `f${String(f).padStart(5, "0")}.jpg`), type: "jpeg", quality: 96 });
};
if (choix) {
  mkdirSync(sortie, { recursive: true });
  const page = await ouvrir();
  for (const f of choix.split(",").map(Number)) await tirer(page, f, sortie);
} else {
  const travail = sortie + ".images";
  rmSync(travail, { recursive: true, force: true });
  mkdirSync(travail, { recursive: true });
  let total = 0;
  await Promise.all(Array.from({ length: EQUIPES }, async (_, e) => {
    const page = await ouvrir();
    total = await page.evaluate(() => window.IMAGES);
    if (e === 0) writeFileSync(path.join(travail, "sons.json"), JSON.stringify(await page.evaluate(() => window.sons())));
    for (let f = e; f < total; f += EQUIPES) await tirer(page, f, travail);
  }));
  const son = path.join(travail, "son.wav");
  const r = spawnSync("python3", [path.join(import.meta.dirname, "musique.py"), "film", son, path.join(travail, "sons.json")], { stdio: "inherit" });
  if (r.status !== 0) throw new Error("bande-son non fabriquée");
  await new Promise((ok, non) => spawn("ffmpeg", ["-v", "error", "-y", "-framerate", "30", "-i", path.join(travail, "f%05d.jpg"), "-i", son, "-vf", "scale=in_range=pc:out_range=tv:out_color_matrix=bt709,format=yuv420p", "-c:v", "libx264", "-preset", "slow", "-crf", "21", "-tune", "animation", "-color_primaries", "bt709", "-color_trc", "bt709", "-colorspace", "bt709", "-af", "loudnorm=I=-15:TP=-1.5:LRA=9", "-ar", "48000", "-c:a", "aac", "-b:a", "160k", "-shortest", "-movflags", "+faststart", sortie], { env, stdio: "inherit" }).on("close", (c) => (c ? non(new Error(`ffmpeg : ${c}`)) : ok())));
  rmSync(travail, { recursive: true, force: true });
}
await nav.close();
