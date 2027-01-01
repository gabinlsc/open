import { ENGINE, PATTERNS, UI } from "./en";

/** Les textes sont écrits en français ; l'anglais vient d'un dictionnaire dont ils sont la clé. */
export type Lang = "fr" | "en";

const EN: Record<string, string> = { ...ENGINE, ...UI };
let current: Lang = "fr";

export const lang = (): Lang => current;
/** Séparateur décimal de la langue. */
export const comma = () => (current === "fr" ? "," : ".");

export function detectLang(stored: string | null, browser: string): Lang {
  if (stored === "fr" || stored === "en") return stored;
  return browser.toLowerCase().startsWith("fr") ? "fr" : "en";
}

export function initLang(): Lang {
  let stored: string | null = null;
  try {
    stored = localStorage.getItem("openvids.lang");
  } catch {
    /* stockage indisponible : on suit la langue du système */
  }
  current = detectLang(stored, typeof navigator === "undefined" ? "fr" : navigator.language);
  return current;
}

export function setLang(l: Lang): void {
  current = l;
  try {
    localStorage.setItem("openvids.lang", l);
  } catch {
    /* préférence non mémorisée */
  }
}

/** Libellé dans la langue courante ; sans traduction, le français d'origine. `ctx` distingue deux sens d'un même mot. */
export function t(fr: string, ctx?: string): string {
  if (current !== "en") return fr;
  return (ctx ? EN[`${ctx}:${fr}`] : undefined) ?? EN[fr] ?? fr;
}

export const hasEnglish = (fr: string, ctx?: string): boolean => (ctx ? `${ctx}:${fr}` in EN : false) || fr in EN;

/** Message, étape d'historique ou nom écrits par le moteur, dans la langue courante. */
export function tm(fr: string): string {
  if (current !== "en") return fr;
  const exact = EN[`action:${fr}`] ?? EN[fr];
  if (exact) return exact;
  for (const [re, en] of PATTERNS) {
    const m = re.exec(fr);
    if (m) return en.replace(/\$(\d)/g, (_, i: string) => tm(m[Number(i)] ?? ""));
  }
  return fr;
}

/** « 1 plan », « 3 plans ». */
export const count = (n: number, one: string, many: string) => `${n} ${t(Math.abs(n) > 1 || (n === 0 && current === "en") ? many : one)}`;
export const decimal = (v: number, digits = 1) => v.toFixed(digits).replace(".", comma());

export function bytes(n: number): string {
  const units = current === "fr" ? ["o", "Ko", "Mo", "Go", "To"] : ["B", "KB", "MB", "GB", "TB"];
  let i = 0;
  while (n >= 1000 && i < units.length - 1) {
    n /= 1000;
    i++;
  }
  return `${i < 2 || n >= 100 ? Math.round(n) : decimal(n)} ${units[i]}`;
}
