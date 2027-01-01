/** Le temps, en tops : 705 600 000 par seconde, divisible par toutes les cadences courantes. Toujours des entiers. */
import type { FrameRate } from "./gen/FrameRate";

export const SECOND = 705_600_000;
export const secs = (t: number) => t / SECOND;
export const ticks = (s: number) => Math.round(s * SECOND);

/** Date de l'image `n`, comme le moteur : arrondie au top le plus proche. */
export function timeOf(n: number, r: FrameRate): number {
  const [q, rest] = [Math.floor(n / r.num), n - Math.floor(n / r.num) * r.num];
  return q * r.den * SECOND + Math.round((rest * r.den * SECOND) / r.num);
}
export const frameLength = (r: FrameRate) => timeOf(1, r);

/** Image affichée à cet instant. */
export function frameAt(t: number, r: FrameRate): number {
  let n = Math.floor((secs(t) * r.num) / r.den + 1e-6);
  while (timeOf(n, r) > t) n--;
  while (timeOf(n + 1, r) <= t) n++;
  return n;
}
export const snapFrame = (t: number, r: FrameRate) => {
  const n = frameAt(t, r);
  const [a, b] = [timeOf(n, r), timeOf(n + 1, r)];
  return t - a <= b - t ? a : b;
};

const two = (n: number) => String(n).padStart(2, "0");

/** 00:01:05:12, heures, minutes, secondes, images. 29,97 et 59,94 comptent en temps réel (« drop frame », avec un point-virgule). */
export function timecode(t: number, r: FrameRate): string {
  const minus = t < 0;
  let n = frameAt(Math.abs(t), r);
  const base = Math.round(r.num / r.den);
  const drop = r.den === 1001 && base % 30 === 0;
  if (drop) {
    // Les numéros 0 et 1 (0 à 3 en 59,94) sautent à chaque minute, sauf toutes les dix minutes.
    const skip = base / 15;
    const ten = base * 600 - skip * 9;
    const minute = base * 60 - skip;
    const [d, rest] = [Math.floor(n / ten), n % ten];
    n += skip * 9 * d + (rest >= base * 60 ? skip * (1 + Math.floor((rest - base * 60) / minute)) : 0);
  }
  const s = Math.floor(n / base);
  return `${minus ? "-" : ""}${two(Math.floor(s / 3600))}:${two(Math.floor(s / 60) % 60)}:${two(s % 60)}${drop ? ";" : ":"}${two(n % base)}`;
}

/** 1:05 ou 1:02:03, pour les listes et le mode Simple. */
export function clock(t: number): string {
  const s = Math.max(0, Math.floor(secs(t)));
  const h = Math.floor(s / 3600);
  return h ? `${h}:${two(Math.floor(s / 60) % 60)}:${two(s % 60)}` : `${Math.floor(s / 60)}:${two(s % 60)}`;
}

/** Durée courte et lisible : « 4,2 s ». */
export function short(t: number, comma = ","): string {
  const s = secs(t);
  return s >= 60 ? clock(t) : `${(Math.round(s * 10) / 10).toFixed(1).replace(".", comma)} s`;
}

/** Lit « 1:05:12 », « 65 », « 5,5 s », « 512 » (images collées, comme sur un banc) ou « +12 » (depuis `from`). */
export function parseTime(text: string, r: FrameRate, from = 0): number | null {
  const s = text.trim().replace(/\s*s$/, "").replace(",", ".");
  const sign = /^[+-]/.exec(s)?.[0];
  const body = sign ? s.slice(1) : s;
  if (!/^[\d:;.]+$/.test(body)) return null;
  const base = Math.round(r.num / r.den);
  let t: number;
  if (body.includes(".") || / s$/.test(text)) {
    const v = Number(body);
    if (!Number.isFinite(v)) return null;
    t = snapFrame(ticks(v), r);
  } else if (/[:;]/.test(body)) {
    const parts = body.split(/[:;]/).map(Number);
    if (parts.length > 4 || parts.some((p) => !Number.isFinite(p))) return null;
    const [f = 0, sec = 0, min = 0, h = 0] = parts.reverse();
    t = timeOf(labelToFrame((h * 3600 + min * 60 + sec) * base + f, r), r);
  } else if (sign) {
    t = timeOf(Number(body), r);
  } else {
    // Chiffres collés : les deux derniers sont des images.
    const n = body.padStart(8, "0");
    const [h, m, sec, f] = [n.slice(0, -6), n.slice(-6, -4), n.slice(-4, -2), n.slice(-2)].map(Number) as [number, number, number, number];
    t = timeOf(labelToFrame((h * 3600 + m * 60 + sec) * base + f, r), r);
  }
  return sign === "+" ? from + t : sign === "-" ? from - t : t;
}

function labelToFrame(label: number, r: FrameRate): number {
  const base = Math.round(r.num / r.den);
  if (r.den !== 1001 || base % 30 !== 0) return label;
  const minutes = Math.floor(label / (base * 60));
  return label - (base / 15) * (minutes - Math.floor(minutes / 10));
}

/** « 25 », « 29,97 ». */
export const rateLabel = (r: FrameRate, comma = ",") => (r.num / r.den).toFixed(r.den === 1 ? 0 : 3).replace(/0+$/, r.den === 1 ? "$&" : "").replace(/\.$/, "").replace(".", comma);
