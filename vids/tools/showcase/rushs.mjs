// Les vidéos de démonstration, dessinées ici image par image : aucun plan extérieur, donc aucun droit à gérer.
// Usage : node rushs.mjs <dossier> [scène]        fabrique les vidéos
//         node rushs.mjs <dossier> <scène> <s>    une seule image, pour regarder
import { spawn } from "node:child_process";
import { createRequire } from "node:module";
import { mkdirSync, writeFileSync } from "node:fs";
import path from "node:path";
const { chromium } = createRequire(import.meta.url)("playwright");
const [out, seule, instant] = process.argv.slice(2);
/** Nom, scène, taille, durée, premier instant. */
const PLANS = [
  ["Mer au couchant.mp4", "mer", 1920, 1080, 9, 0],
  ["Crêtes au matin.mp4", "montagne", 1920, 1080, 8, 0],
  ["Dunes.mp4", "dunes", 1920, 1080, 8, 2],
  ["Nuit au lac.mp4", "nuit", 1920, 1080, 9, 3],
  ["Ballon.mov", "ballon", 1080, 1920, 7, 0],
];
mkdirSync(out, { recursive: true });
const nav = await chromium.launch({ args: ["--use-angle=swiftshader", "--enable-unsafe-swiftshader"] });
const env = { ...process.env };
delete env.LD_LIBRARY_PATH;
for (const [nom, scene, w, h, duree, debut] of PLANS.filter((p) => !seule || p[1] === seule)) {
  const page = await nav.newPage();
  await page.goto("file://" + path.join(import.meta.dirname, "rushs.html"));
  await page.evaluate(([s, w, h]) => window.scene(s, w, h), [scene, w, h]);
  const image = async (t) => Buffer.from(await page.evaluate((t) => window.image(t), t), "base64");
  if (instant) {
    writeFileSync(path.join(out, `${scene}.jpg`), await image(Number(instant)));
  } else {
    // Le son : un souffle de vent ou de vagues, fabriqué lui aussi.
    const souffle = `anoisesrc=color=brown:amplitude=0.35:sample_rate=48000:duration=${duree},highpass=f=90,lowpass=f=900,tremolo=f=0.18:d=0.6,volume=0.5,aformat=channel_layouts=stereo`;
    const f = spawn("ffmpeg", ["-v", "error", "-y", "-f", "image2pipe", "-framerate", "30", "-c:v", "mjpeg", "-i", "-", "-f", "lavfi", "-i", souffle, "-vf", "scale=in_range=pc:out_range=tv:out_color_matrix=bt709,format=yuv420p", "-c:v", "libx264", "-crf", "17", "-preset", "medium", "-g", "30", "-color_primaries", "bt709", "-color_trc", "bt709", "-colorspace", "bt709", "-c:a", "aac", "-b:a", "128k", "-shortest", "-movflags", "+faststart", path.join(out, nom)], { env, stdio: ["pipe", "inherit", "inherit"] });
    const fini = new Promise((ok, non) => f.on("close", (code) => (code ? non(new Error(`ffmpeg : ${code}`)) : ok())));
    for (let i = 0; i < duree * 30; i++) if (!f.stdin.write(await image(debut + i / 30))) await new Promise((r) => f.stdin.once("drain", r));
    f.stdin.end();
    await fini;
  }
  await page.close();
}
await nav.close();
