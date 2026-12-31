// Les photos de démonstration, dessinées ici (aucune image extérieure). Usage : node dessins.mjs
import { createRequire } from "node:module";
import path from "node:path";
const { chromium } = createRequire(path.join(import.meta.dirname, "../parcours/"))("playwright");
const navigateur = await chromium.launch();
const page = await navigateur.newPage({ viewport: { width: 1600, height: 1067 } });
for (const nom of ["montagne", "tasse"]) {
  await page.goto(`file://${import.meta.dirname}/dessins/${nom}.svg`);
  // Le lac est pris un jour gris : c'est lui que « Auto » réveille.
  if (nom === "montagne") await page.evaluate(() => (document.documentElement.style.filter = "saturate(.62) contrast(.56) brightness(.92)"));
  await page.screenshot({ path: path.join(import.meta.dirname, `assets/${nom}.png`) });
}
await navigateur.close();
