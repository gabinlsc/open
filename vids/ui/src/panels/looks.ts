/** Ambiances et modèles prêts à l'emploi. */
import type { Title } from "../gen/Title";
import { ticks } from "../time";

export interface Mood {
  label: string;
  values: Record<string, number>;
}
export const MOODS: Mood[] = [
  { label: "Éclatant", values: { contrast: 18, vibrance: 40, saturation: 8, highlights: -10 } },
  { label: "Doré", values: { temperature: 34, contrast: 8, shadows: 14, saturation: 6 } },
  { label: "Froid", values: { temperature: -32, contrast: 12, saturation: -10 } },
  { label: "Cinéma", values: { contrast: 24, saturation: -18, temperature: 10, blacks: 12, highlights: -22 } },
  { label: "Pastel", values: { contrast: -24, saturation: -16, shadows: 34, exposure: 0.2 } },
  { label: "Noir et blanc", values: { saturation: -100, contrast: 22 } },
  { label: "Passé", values: { contrast: -14, saturation: -34, temperature: 22, blacks: 30 } },
  { label: "Nuit", values: { exposure: -0.6, temperature: -26, contrast: 16, saturation: -14 } },
];

/** Aperçu approché, pour la vignette seulement : l'image du moniteur, elle, est exacte. */
export function moodFilter(v: Record<string, number>): string {
  const g = (k: string) => v[k] ?? 0;
  const warm = g("temperature");
  return [
    `brightness(${2 ** (g("exposure") * 0.45) + g("shadows") / 400 + g("blacks") / 500})`,
    `contrast(${1 + g("contrast") / 160 - g("blacks") / 300})`,
    `saturate(${Math.max(0, 1 + g("saturation") / 100 + g("vibrance") / 160)})`,
    warm > 0 ? `sepia(${warm / 120})` : warm < 0 ? `hue-rotate(${-warm / 5}deg)` : "",
  ].join(" ");
}

export interface TitleModel {
  label: string;
  /** Texte proposé ; il est traduit. */
  text: string;
  title: Partial<Title>;
  look: [string, number][];
  length?: number;
}
const half = ticks(0.5);
export const TITLES: TitleModel[] = [
  { label: "Grand titre", text: "Votre titre", title: { size: 13, weight: 850, tracking: -40, enter: "rise", leave: "fade", enterTime: half, leaveTime: half }, look: [] },
  { label: "Simple", text: "Votre titre", title: { size: 7, weight: 600, enter: "fade", leave: "fade" }, look: [] },
  { label: "Bandeau", text: "Prénom Nom", title: { size: 5, weight: 700, align: "left", back: "#ffffff", color: "#1a1a1d", backPadding: 45, backRadius: 18, enter: "left", leave: "left", width: 90 }, look: [["look.x", 2], ["look.y", 36]] },
  { label: "Étiquette", text: "Lieu, date", title: { size: 4.5, weight: 700, back: "#1a1a1d", color: "#ffffff", backPadding: 55, backRadius: 60, enter: "pop", leave: "fade" }, look: [["look.y", -38]] },
  { label: "Lettre à lettre", text: "Il était une fois", title: { size: 8, weight: 600, tracking: 0, enter: "type", enterTime: ticks(1.6), leave: "fade" }, look: [], length: 5 },
  { label: "Mot à mot", text: "Chaque mot compte", title: { size: 11, weight: 850, tracking: -30, enter: "words", enterTime: ticks(1.2), leave: "zoom" }, look: [] },
  { label: "Citation", text: "« Une phrase\nqui reste. »", title: { size: 7, weight: 500, italic: true, align: "left", lineHeight: 1.25, tracking: -10, enter: "blur", leave: "blur", width: 70 }, look: [] },
  { label: "Générique", text: "Réalisation\nPrénom Nom\n\nImage\nPrénom Nom\n\nMerci", title: { size: 5.5, weight: 600, lineHeight: 1.5, tracking: 0, enter: "", leave: "", roll: true }, look: [], length: 10 },
];

export const PASSAGES = ["dissolve", "black", "white", "slide_left", "push_left", "zoom", "blur", "circle"];
