/** Lit un nombre tapé, avec virgule ou point, avec ou sans unité. Hors des bornes : la plus proche. Illisible : `fallback`. */
export function parseNumber(text: string, fallback: number, min: number, max: number): number {
  const m = /^\s*([+-]?\d*[.,]?\d+)/.exec(text);
  const v = m ? Number(m[1]!.replace(",", ".")) : NaN;
  return Number.isFinite(v) ? Math.min(max, Math.max(min, v)) : fallback;
}
