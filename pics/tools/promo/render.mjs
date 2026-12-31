// Usage : node render.mjs <dossier> <image,image,…>      quelques images, pour regarder
// LANGUE=en rend la version anglaise.
//         node render.mjs <dossier> <rang> <équipe>      une image sur <équipe>, pour tourner à plusieurs
import { createRequire } from "node:module";
import path from "node:path";
import { mkdirSync } from "node:fs";
const { chromium } = createRequire(import.meta.url)("playwright");
const [out, choix, equipe] = process.argv.slice(2);
mkdirSync(out, { recursive: true });
const browser = await chromium.launch();
const page = await browser.newPage({ viewport: { width: 1920, height: 1080 }, deviceScaleFactor: 1 });
page.on("pageerror", (e) => { console.error(e.message); process.exitCode = 1; });
await page.goto("file://" + path.resolve(import.meta.dirname, "index.html") + (process.env.LANGUE === "en" ? "?en" : ""));
await page.evaluate(() => window.__ready);
const total = await page.evaluate(() => window.IMAGES);
const images = equipe ? Array.from({ length: total }, (_, i) => i).filter((i) => i % equipe === Number(choix)) : choix.split(",").map(Number);
for (const f of images) {
  await page.evaluate((f) => window.seek(f), f);
  await page.screenshot({ path: path.join(out, `f${String(f).padStart(5, "0")}.jpg`), type: "jpeg", quality: 96 });
}
await browser.close();
