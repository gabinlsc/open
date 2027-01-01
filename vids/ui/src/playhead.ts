/** Où en est la lecture. Hors de React : la tête de lecture bouge soixante fois par seconde, le reste de l'écran non. */
import { useSyncExternalStore } from "react";
import type { Tick } from "./gen/Tick";
import type { Which } from "./gen/Which";
import { SECOND } from "./time";

interface Head {
  t: number;
  speed: number | null;
  /** Date de réception, pour avancer entre deux nouvelles du moteur. */
  at: number;
}

const heads: Record<Which, Head> = { program: { t: 0, speed: null, at: 0 }, source: { t: 0, speed: null, at: 0 } };
const listeners = new Set<() => void>();
let last: Tick | null = null;
let frame = 0;

function loop() {
  frame = 0;
  listeners.forEach((f) => f());
  if (playing("program") || playing("source")) wake();
}
function wake() {
  if (!frame && typeof requestAnimationFrame !== "undefined") frame = requestAnimationFrame(loop);
}

/** Dernier déplacement demandé : les nouvelles parties avant lui ne doivent pas ramener la tête en arrière. */
let asked: { which: Which; t: number; until: number } | null = null;
let held: ReturnType<typeof setTimeout> | undefined;

/** Nouvelle d'avant le dernier déplacement ? Si le moteur insiste, c'est lui qui a raison. */
function stale(tick: Tick): boolean {
  clearTimeout(held);
  if (!asked || asked.which !== tick.monitor) return false;
  const left = asked.until - performance.now();
  const near = SECOND / 500 + Math.abs(tick.speed ?? 0) * SECOND * 0.4;
  if (left <= 0 || Math.abs(tick.t - asked.t) <= near) return (asked = null) !== null;
  held = setTimeout(() => ((asked = null), onTick(tick)), left);
  return true;
}

export function onTick(tick: Tick): void {
  last = tick;
  if (stale(tick)) return;
  heads[tick.monitor] = { t: tick.t, speed: tick.speed, at: performance.now() };
  const other = tick.monitor === "program" ? "source" : "program";
  heads[other].speed = null;
  wake();
}

/** Position dite par le moteur, sans attendre qu'il la confirme : la tête suit la souris. */
export function setHead(which: Which, t: number): void {
  heads[which] = { t: Math.max(0, Math.round(t)), speed: null, at: performance.now() };
  asked = { which, t: heads[which].t, until: performance.now() + 400 };
  wake();
}

export function head(which: Which = "program"): number {
  const h = heads[which];
  if (h.speed === null) return h.t;
  // Jamais plus d'un dixième de seconde d'avance : si le moteur peine, la tête l'attend.
  // Le moteur compte en entiers : une tête à virgule ferait refuser le geste.
  return Math.round(h.t + Math.min(0.1, (performance.now() - h.at) / 1000) * h.speed * SECOND);
}

/** Vitesse demandée, sans attendre le moteur : deux appuis rapprochés sur L doublent bien la vitesse. */
export function setSpeed(which: Which, speed: number): void {
  heads[which] = { t: head(which), speed, at: performance.now() };
  wake();
}

export const playing = (which: Which = "program") => heads[which].speed;
export const lastTick = () => last;

export function onHead(f: () => void): () => void {
  listeners.add(f);
  return () => void listeners.delete(f);
}

/** Position arrondie par `f`, pour les composants qui ne changent qu'avec elle (image, plan montré…). */
export function useHead<T extends string | number | boolean | null | undefined>(f: (t: number) => T, which: Which = "program"): T {
  return useSyncExternalStore(onHead, () => f(head(which)));
}
