/** Géométrie de la timeline. Fonctions pures. */
import type { Clip } from "../gen/Clip";
import type { FrameRate } from "../gen/FrameRate";
import type { Sequence } from "../gen/Sequence";
import type { Track } from "../gen/Track";
import { clipsOf, endOf } from "../model";
import { SECOND, frameLength } from "../time";

export interface Row {
  track: Track;
  video: boolean;
  /** Rang parmi les pistes du même genre. */
  index: number;
  /** Mode Simple : la piste où les plans se suivent. */
  main: boolean;
  y: number;
  height: number;
  clips: Clip[];
  /** Pistes verrouillées que montre cette rangée : la sienne et, en mode Simple, celles du son dessiné dans l'image. */
  locked: number[];
}

export const HEIGHTS = { film: 92, above: 38, sound: 50, video: 58, audio: 50 };
const GAP = 2;

/** Clips son dont l'image est juste au-dessus, calée pareil : en mode Simple, leur onde se dessine dans l'image. */
export function twins(s: Sequence): Map<number, Clip> {
  const sounds = new Map<number, Clip>();
  for (const c of s.audio.flatMap((t) => t.clips)) if (c.link !== null) sounds.set(c.link, c);
  const out = new Map<number, Clip>();
  for (const c of s.video.flatMap((t) => t.clips)) {
    const twin = c.link !== null ? sounds.get(c.link) : undefined;
    if (twin && twin.start === c.start && twin.duration === c.duration) out.set(c.id, twin);
  }
  return out;
}

export function rows(s: Sequence, expert: boolean, heights: Record<number, number>): Row[] {
  const out: Row[] = [];
  const sounds = expert ? new Map<number, Clip>() : twins(s);
  let y = 0;
  const add = (track: Track, video: boolean, index: number, main: boolean, height: number, clips: Clip[]) => {
    const shown = new Set(expert || !video ? [] : clips.map((c) => sounds.get(c.id)?.id));
    const under = s.audio.filter((a) => shown.size && a.clips.some((c) => shown.has(c.id)));
    out.push({ track, video, index, main, y, height, clips, locked: [track, ...under].filter((x) => x.locked).map((x) => x.id) });
    y += height + GAP;
  };
  if (expert) {
    for (let i = s.video.length - 1; i >= 0; i--) add(s.video[i]!, true, i, false, heights[s.video[i]!.id] ?? HEIGHTS.video, s.video[i]!.clips);
    y += 4;
    s.audio.forEach((t, i) => add(t, false, i, false, heights[t.id] ?? HEIGHTS.audio, t.clips));
    return out;
  }
  const hidden = new Set([...sounds.values()].map((c) => c.id));
  for (let i = s.video.length - 1; i > 0; i--) if (s.video[i]!.clips.length) add(s.video[i]!, true, i, false, HEIGHTS.above, s.video[i]!.clips);
  if (s.video[0]) add(s.video[0], true, 0, true, HEIGHTS.film, s.video[0].clips);
  s.audio.forEach((t, i) => {
    const clips = t.clips.filter((c) => !hidden.has(c.id));
    if (clips.length) add(t, false, i, false, HEIGHTS.sound, clips);
  });
  return out;
}

export const heightOf = (list: Row[]) => (list.length ? list[list.length - 1]!.y + list[list.length - 1]!.height : 0);

/** Rangée sous ce point ; au-delà des bords, la plus proche. */
export function rowAt(list: Row[], y: number): Row | null {
  return list.find((r) => y < r.y + r.height + GAP) ?? list[list.length - 1] ?? null;
}

/** Instants sur lesquels on s'aimante. */
export function anchors(s: Sequence, moving: Set<number>, playhead: number): number[] {
  const out = new Set<number>([0, playhead]);
  for (const c of clipsOf(s)) if (!moving.has(c.id)) out.add(c.start).add(endOf(c));
  for (const m of s.markers) out.add(m.t);
  if (s.markIn !== null) out.add(s.markIn);
  if (s.markOut !== null) out.add(s.markOut);
  return [...out];
}

/** Décale `dt` pour que l'un des bords tombe pile sur un repère, s'il en est proche. */
export function snap(dt: number, edges: number[], to: number[], tolerance: number): { dt: number; at: number | null } {
  let best = tolerance + 1;
  let out: { dt: number; at: number | null } = { dt, at: null };
  for (const e of edges) {
    for (const a of to) {
      const d = Math.abs(e + dt - a);
      if (d < best) {
        best = d;
        out = { dt: a - e, at: a };
      }
    }
  }
  return best <= tolerance ? out : { dt, at: null };
}

/** Écart entre deux repères de la règle : lisible à toute échelle, en images, secondes ou minutes. */
export function rulerStep(pps: number, r: FrameRate): { major: number; minor: number } {
  const frame = frameLength(r) / SECOND;
  const fps = Math.round(r.num / r.den);
  const steps: [number, number][] = [
    [frame, frame],
    [5 * frame, frame],
    [10 * frame, frame],
    [1, 1 / fps < 0.034 ? 0.2 : 0.2],
    [2, 0.5],
    [5, 1],
    [10, 2],
    [15, 5],
    [30, 5],
    [60, 10],
    [120, 30],
    [300, 60],
    [600, 120],
    [1800, 300],
    [3600, 600],
  ];
  const [major, minor] = steps.find(([m]) => m * pps >= 84) ?? [7200, 1200];
  return { major, minor };
}

/** Pas entre deux vignettes, en secondes du média : une puissance de deux, pour resservir d'une échelle à l'autre. */
export const thumbStep = (seconds: number) => 2 ** Math.ceil(Math.log2(Math.max(seconds, 1 / 32)));

/** Avant quel plan de la piste principale tomberait celui qu'on tient. */
export function beforeAt(clips: Clip[], id: number, t: number): number | null {
  const others = clips.filter((c) => c.id !== id);
  return others.find((c) => t < c.start + c.duration / 2)?.id ?? null;
}
