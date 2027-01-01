/** Lecture du projet : tout ce que l'interface calcule sans demander au moteur. Fonctions pures. */
import type { Clip } from "./gen/Clip";
import type { Ease } from "./gen/Ease";
import type { EffectSpec } from "./gen/EffectSpec";
import type { Effect } from "./gen/Effect";
import type { Key } from "./gen/Key";
import type { Media } from "./gen/Media";
import type { Param } from "./gen/Param";
import type { Project } from "./gen/Project";
import type { Sequence } from "./gen/Sequence";
import type { Sketch } from "./gen/Sketch";
import type { Track } from "./gen/Track";

export const endOf = (c: Clip) => c.start + c.duration;
export const tracksOf = (s: Sequence) => [...s.video, ...s.audio];
export const clipsOf = (s: Sequence) => tracksOf(s).flatMap((t) => t.clips);
/** Fin du dernier clip, musique comprise. */
export const extentOf = (s: Sequence) => tracksOf(s).reduce((m, t) => Math.max(m, trackEnd(t)), 0);
const trackEnd = (t: Track) => (t.clips.length ? endOf(t.clips[t.clips.length - 1]!) : 0);
/** Durée du film : la musique s'arrête avec le reste, elle ne compte que si elle est seule. */
export function lengthOf(s: Sequence): number {
  const end = (music: boolean) => tracksOf(s).reduce((m, t) => ((t.role === "music") === music ? Math.max(m, trackEnd(t)) : m), 0);
  const captions = s.captions.hidden ? 0 : s.captions.items.reduce((m, c) => Math.max(m, c.end), 0);
  return Math.max(end(false) || end(true), captions);
}
export const activeSequence = (p: Project | undefined) => p?.sequences.find((s) => s.id === p.active) ?? null;

export interface Found {
  clip: Clip;
  track: Track;
  video: boolean;
  /** Rang de la piste parmi celles du même genre. */
  index: number;
}

export function findClip(s: Sequence | null, id: number | null | undefined): Found | null {
  if (!s || id == null) return null;
  for (const video of [true, false]) {
    const list = video ? s.video : s.audio;
    for (let index = 0; index < list.length; index++) {
      const track = list[index]!;
      const clip = track.clips.find((c) => c.id === id);
      if (clip) return { clip, track, video, index };
    }
  }
  return null;
}

/** Une prise et son son, un groupe : on touche à l'un, on touche à tout. */
export function expand(s: Sequence, ids: Iterable<number>): number[] {
  const all = clipsOf(s);
  const out = new Set(ids);
  for (let again = true; again; ) {
    again = false;
    const links = new Set<number>();
    const groups = new Set<number>();
    for (const c of all) {
      if (!out.has(c.id)) continue;
      if (c.link !== null) links.add(c.link);
      if (c.group !== null) groups.add(c.group);
    }
    for (const c of all) {
      if (out.has(c.id)) continue;
      if ((c.link !== null && links.has(c.link)) || (c.group !== null && groups.has(c.group))) {
        out.add(c.id);
        again = true;
      }
    }
  }
  return [...out];
}

export function clipAt(t: Track, time: number): Clip | null {
  return t.clips.find((c) => c.start <= time && time < endOf(c)) ?? null;
}

/** Le plan qu'on regarde : le plus haut qui n'est ni titre ni forme, sinon ce qu'il y a. */
export function shownClip(s: Sequence, time: number): Clip | null {
  let other: Clip | null = null;
  for (const t of [...s.video].reverse()) {
    if (t.muted) continue;
    const c = clipAt(t, time);
    if (!c || c.disabled) continue;
    if (c.content.kind === "media" || c.content.kind === "sequence" || c.content.kind === "angle") return c;
    other ??= c;
  }
  return other;
}

// ─── Valeurs animées ────────────────────────────────────────────────────────

function bezier(p: number, x1: number, y1: number, x2: number, y2: number): number {
  const at = (a: number, b: number, u: number) => 3 * a * u * (1 - u) ** 2 + 3 * b * u * u * (1 - u) + u ** 3;
  let [lo, hi] = [0, 1];
  for (let i = 0; i < 40; i++) {
    const mid = (lo + hi) / 2;
    if (at(x1, x2, mid) < p) lo = mid;
    else hi = mid;
  }
  return at(y1, y2, (lo + hi) / 2);
}

export function ease(e: Ease, p: number): number {
  const x = Math.min(1, Math.max(0, p));
  if (typeof e === "object") return bezier(x, ...e.bezier);
  if (e === "hold") return x >= 1 ? 1 : 0;
  if (e === "smooth") return x * x * (3 - 2 * x);
  if (e === "in") return x * x;
  if (e === "out") return 1 - (1 - x) * (1 - x);
  return x;
}

/** Valeur à cet instant, compté comme les images clés. */
export function valueAt(p: Param, t: number): number {
  const k = p.keys;
  if (k.length === 0) return p.v;
  if (t <= k[0]!.t) return k[0]!.v;
  for (let i = 0; i < k.length - 1; i++) {
    const [a, b] = [k[i]!, k[i + 1]!];
    if (t < b.t) return a.v + (b.v - a.v) * ease(a.ease, (t - a.t) / (b.t - a.t));
  }
  return k[k.length - 1]!.v;
}

/** Instant de la séquence, vu par les images clés du clip. */
export const keyTime = (c: Clip, t: number) => t - (c.start - c.lead);
export const fromKeyTime = (c: Clip, t: number) => t + (c.start - c.lead);

const isParam = (v: unknown): v is Param => typeof v === "object" && v !== null && "keys" in v;

/** Réglage nommé par son chemin (`look.x`, `effect.12.radius`), avec sa valeur de repos si l'effet ne l'a pas encore. */
export function paramOf(c: { look?: unknown; sound?: unknown; effects: Effect[]; masks?: unknown }, path: string, specs: EffectSpec[] = []): Param | null {
  const [head, ...rest] = path.split(".");
  if (head === "effect") {
    const e = c.effects.find((x) => String(x.id) === rest[0]);
    if (!e) return null;
    if (rest[1] === "mask") {
      const p = (e.mask as unknown as Record<string, unknown> | null)?.[rest[2] ?? ""];
      return isParam(p) ? p : null;
    }
    const spec = specs.find((s) => s.id === e.kind)?.params.find((p) => p.id === rest[1]);
    return e.params[rest[1] ?? ""] ?? (spec ? { v: spec.default, keys: [] } : null);
  }
  if (head === "mask") {
    const m = (c.masks as { id: number }[] | undefined)?.find((x) => String(x.id) === rest[0]);
    const p = (m as Record<string, unknown> | undefined)?.[rest[1] ?? ""];
    return isParam(p) ? p : null;
  }
  const box = (c as Record<string, unknown>)[head ?? ""];
  if (isParam(box)) return box;
  const p = (box as Record<string, unknown> | undefined)?.[rest[0] ?? ""];
  return isParam(p) ? p : null;
}

export function animated(c: Clip): { path: string; param: Param }[] {
  const out: { path: string; param: Param }[] = [];
  const add = (path: string, box: unknown) => {
    for (const [k, v] of Object.entries((box as object | null) ?? {})) if (isParam(v) && v.keys.length) out.push({ path: `${path}.${k}`, param: v });
  };
  add("look", c.look);
  add("sound", c.sound);
  if (c.speed.ramp.length) out.push({ path: "speed", param: { v: 100, keys: c.speed.ramp.map((k) => ({ ...k, v: k.v * 100 })) } });
  for (const m of c.masks) add(`mask.${m.id}`, m);
  for (const e of c.effects) {
    add(`effect.${e.id}`, e.params);
    add(`effect.${e.id}.mask`, e.mask);
  }
  return out;
}

// ─── Clips et médias ────────────────────────────────────────────────────────

export const mediaOf = (p: Project | undefined, c: Clip): Media | null => (c.content.kind === "media" ? (p?.media.find((m) => m.id === (c.content as { media: number }).media) ?? null) : null);

/** Vitesse du clip : 1 pour normale, négative à l'envers. */
export const speedOf = (c: Clip) => (c.speed.frozen ? 0 : (c.speed.num / c.speed.den) * (c.speed.reversed ? -1 : 1));

/** Temps du média montré à cet instant du clip (vitesse constante ; une rampe est lue à sa vitesse moyenne). */
export function sourceTime(c: Clip, into: number): number {
  const v = c.speed.num / c.speed.den;
  if (c.speed.frozen) return c.sourceIn;
  if (c.speed.ramp.length) return c.sourceIn + rampAdvance(c, into);
  return c.speed.reversed ? c.sourceIn + (c.duration - into) * v : c.sourceIn + into * v;
}

/** Vitesses variables toutes prêtes : instants de 0 à 1, vitesse (1 : normale). */
export const RAMPS: { id: string; label: string; keys: [number, number][] }[] = [
  { id: "middle", label: "Ralenti au milieu", keys: [[0.3, 1], [0.42, 0.3], [0.68, 0.3], [0.8, 1]] },
  { id: "faster", label: "De plus en plus vite", keys: [[0, 0.5], [1, 2]] },
  { id: "slower", label: "De plus en plus lent", keys: [[0, 2], [1, 0.5]] },
  { id: "burst", label: "Accélération au milieu", keys: [[0.3, 1], [0.42, 4], [0.68, 4], [0.8, 1]] },
];
/** Images clés d'une vitesse toute prête, posées pour que le clip montre la même portion du média. */
export function rampKeys(c: Clip, preset: string): Key[] {
  const shape = RAMPS.find((r) => r.id === preset)?.keys ?? [];
  const at = (long: number) => shape.map(([k, v]): Key => ({ t: Math.round(c.lead + k * long), v, ease: "smooth" }));
  const used = c.speed.ramp.length ? Math.abs(rampAdvance(c, c.duration)) : (c.duration * c.speed.num) / c.speed.den;
  const unit = at(used).map((k) => ({ ...k, t: k.t - c.lead }));
  let sum = 0;
  for (let i = 0; i < 200; i++) sum += valueAt({ v: 1, keys: unit }, ((i + 0.5) / 200) * used);
  return at((used * 200) / sum);
}

/** Avance dans le média sous une vitesse variable (1 : normale), par petits pas : assez juste pour une vignette. */
function rampAdvance(c: Clip, into: number): number {
  const steps = 32;
  let sum = 0;
  for (let i = 0; i < steps; i++) sum += valueAt({ v: 1, keys: c.speed.ramp }, c.lead + ((i + 0.5) / steps) * into);
  return (sum / steps) * into;
}

/** Clip qui montre une caméra parmi plusieurs. */
export const hasAngles = (s: Sequence | null | undefined) => !!s?.video.some((x) => x.clips.some((c) => c.content.kind === "angle"));

export type Tint = "film" | "still" | "sound" | "title" | "shape" | "nest" | "adjust";
export function tintOf(media: Media | null, c: Clip, video: boolean): Tint {
  if (!video) return "sound";
  switch (c.content.kind) {
    case "media":
      return media?.kind === "image" ? "still" : "film";
    case "title":
      return "title";
    case "shape":
    case "solid":
      return "shape";
    case "adjustment":
      return "adjust";
    default:
      return "nest";
  }
}

/**
 * Garde les morceaux d'avant quand ils n'ont pas changé : après chaque action, le moteur renvoie tout le projet, et
 * seule la partie touchée doit être redessinée.
 */
export function share<T>(old: T, now: T): T {
  if (Object.is(old, now)) return old;
  if (typeof old !== "object" || typeof now !== "object" || old === null || now === null) return now;
  if (Array.isArray(old) !== Array.isArray(now)) return now;
  if (Array.isArray(now)) {
    const [a, b] = [old as unknown[], now as unknown[]];
    // Un plan ajouté ou retiré décale les suivants : on les retrouve par leur numéro.
    const byId = new Map<unknown, unknown>();
    for (const x of a) if (typeof x === "object" && x !== null && "id" in x) byId.set((x as { id: unknown }).id, x);
    let same = a.length === b.length;
    const out = b.map((x, i) => {
      const twin = typeof x === "object" && x !== null && "id" in x ? byId.get((x as { id: unknown }).id) : a[i];
      const kept = share(twin, x);
      if (kept !== a[i]) same = false;
      return kept;
    });
    return same ? old : (out as T);
  }
  const [a, b] = [old as Record<string, unknown>, now as Record<string, unknown>];
  const keys = Object.keys(b);
  let same = keys.length === Object.keys(a).length;
  const out: Record<string, unknown> = {};
  for (const k of keys) {
    out[k] = share(a[k], b[k]);
    if (out[k] !== a[k]) same = false;
  }
  return same ? old : (out as T);
}

/** Refait la séquence d'un geste à partir de celle qu'on a : le moteur n'envoie que les plans qui changent. */
export function drawn(was: Sequence | null, s: Sketch): Sequence | null {
  if (!was) return null;
  const known = new Map(clipsOf(was).map((c) => [c.id, c]));
  const n = s.sequence.video.length;
  let lost = false;
  const fill = (track: Track, i: number): Track => ({
    ...track,
    clips: (s.clips[i] ?? []).flatMap((c) => {
      if (typeof c !== "number") return [c];
      const k = known.get(c);
      if (!k) lost = true;
      return k ? [k] : [];
    }),
  });
  const now = { ...s.sequence, video: s.sequence.video.map(fill), audio: s.sequence.audio.map((x, i) => fill(x, n + i)) };
  // Un plan inconnu : l'état affiché n'est plus celui du moteur. Mieux vaut ne rien montrer que montrer faux.
  return lost ? null : share(was, now);
}
