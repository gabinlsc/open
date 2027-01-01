/** Ce qui se dessine dans un clip : vignettes, forme d'onde, fondus. Seule la partie visible est dessinée. */
import type { Clip } from "../gen/Clip";
import type { Media } from "../gen/Media";
import { keyTime, sourceTime, valueAt } from "../model";
import { SECOND } from "../time";
import { thumbStep } from "./layout";
import { thumb, wave } from "./media";

export interface Art {
  clip: Clip;
  media: Media | null;
  /** Son du même plan, dessiné sous l'image en mode Simple. */
  sound: Clip | null;
  pps: number;
  /** Partie visible, en pixels depuis le début du clip. */
  from: number;
  to: number;
  height: number;
  video: boolean;
  colors: { wave: string; line: string; ink: string };
}

/** La taille d'une vidéo est celle qu'on voit, rotation comprise : pas de quart de tour à refaire. */
export const shownRatio = (m: Media) => m.video!.width / m.video!.height;

export function draw(ctx: CanvasRenderingContext2D, a: Art): void {
  const w = a.to - a.from;
  ctx.clearRect(0, 0, w, a.height);
  const soundHeight = a.video && a.sound ? Math.round(a.height * 0.3) : a.video ? 0 : a.height;
  if (a.video && a.media?.video) strip(ctx, a, a.height - soundHeight);
  const heard = a.video ? a.sound : a.clip;
  if (heard && soundHeight > 6 && a.media?.audio) sound(ctx, a, heard, a.height - soundHeight, soundHeight);
}

function strip(ctx: CanvasRenderingContext2D, a: Art, height: number) {
  const m = a.media!;
  const k = shownRatio(m);
  // Une vidéo verticale : on garde des vignettes assez larges pour être lisibles.
  const width = Math.max(24, Math.round(height * k));
  const size = height > 70 ? 96 : 64;
  const still = m.kind === "image";
  const step = thumbStep((width / a.pps) * Math.max(0.05, a.clip.speed.num / a.clip.speed.den));
  for (let i = Math.floor(a.from / width); i * width < a.to; i++) {
    const x = i * width - a.from;
    const into = Math.min(((i + 0.5) * width * SECOND) / a.pps, a.clip.duration - 1);
    const at = sourceTime(a.clip, Math.max(0, into));
    const t = still ? 0 : Math.max(0, Math.min(Math.round(at / SECOND / step) * step * SECOND, m.duration - SECOND / 20));
    const b = thumb(m.id, Math.round(t), size);
    if (b) ctx.drawImage(b, x, 0, width, height);
  }
}

const db = (v: number) => (v <= -60 ? 0 : 10 ** (v / 20));

function sound(ctx: CanvasRenderingContext2D, a: Art, c: Clip, top: number, height: number) {
  const peaks = wave(a.media!.id);
  if (a.video) {
    ctx.fillStyle = a.colors.line;
    ctx.fillRect(0, top, a.to - a.from, height);
  }
  if (!peaks) return;
  const mid = top + height / 2;
  const half = height / 2 - 2;
  const n = peaks.length / 2;
  ctx.fillStyle = a.colors.wave;
  ctx.beginPath();
  const time = (x: number) => ((a.from + x) * SECOND) / a.pps;
  for (let x = 0; x < a.to - a.from; x++) {
    const into = time(x);
    if (into > c.duration) break;
    const s0 = sourceTime(c, into) / SECOND;
    const s1 = sourceTime(c, Math.min(c.duration, time(x + 1))) / SECOND;
    const i0 = Math.max(0, Math.floor(Math.min(s0, s1) * 100));
    const i1 = Math.min(n, Math.max(i0 + 1, Math.ceil(Math.max(s0, s1) * 100)));
    let [lo, hi] = [0, 0];
    // Très loin, une barre couvre des milliers de valeurs : quelques-unes suffisent.
    const jump = Math.max(1, Math.floor((i1 - i0) / 64));
    for (let i = i0; i < i1; i += jump) {
      lo = Math.min(lo, peaks[2 * i] ?? 0);
      hi = Math.max(hi, peaks[2 * i + 1] ?? 0);
    }
    let g = db(valueAt(c.sound.gain, keyTime(c, c.start + into)));
    if (into < c.sound.fadeIn) g *= into / c.sound.fadeIn;
    if (c.duration - into < c.sound.fadeOut) g *= (c.duration - into) / c.sound.fadeOut;
    const [y0, y1] = [mid - Math.min(1, (hi / 127) * g) * half, mid - Math.max(-1, (lo / 127) * g) * half];
    ctx.rect(x, y0, 1, Math.max(1, y1 - y0));
  }
  ctx.fill();
}
