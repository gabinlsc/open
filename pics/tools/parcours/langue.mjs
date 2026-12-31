// Les scripts désignent les boutons par leur nom français. En anglais, on traduit ce nom avec le dictionnaire de l'appli.
import { UI } from "../../ui/src/en.ts";

const MOTS = { ...UI, Filtre: "Filter" }; // ce menu-là est traduit dans i18n.ts

const enAnglais = (cible) =>
  cible.replace(/(text=|has-text\()("?)([^"]+?)\2(\))?$/, (_, avant, g, mots, fin = "") => `${avant}${g}${MOTS[mots] ?? mots}${g}${fin}`);

/** Fait comprendre à la page les noms français, même quand l'interface est en anglais. */
export const traduire = (p) => {
  for (const geste of ["click", "cliquer", "locator", "waitForSelector"]) {
    const vrai = p[geste].bind(p);
    p[geste] = (cible, ...reste) => vrai(enAnglais(cible), ...reste);
  }
};
