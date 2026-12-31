import { useEffect, useRef, useState } from "react";
import { decodeFrame, type Frame } from "../frozenFrame";

const cache = new Map<string, Frame>();
const MAX_CACHED = 160;
let chain: Promise<unknown> = Promise.resolve();

/** Une vignette à la fois : le moteur doit rester disponible pour le geste en cours. */
function ask(key: string, load: () => Promise<ArrayBuffer>, wanted: () => boolean): Promise<Frame | null> {
  const hit = cache.get(key);
  if (hit) return Promise.resolve(hit);
  const job = chain.then(async () => {
    if (!wanted()) return null;
    const frame = decodeFrame(await load());
    if (frame) {
      cache.set(key, frame);
      const oldest = cache.keys().next();
      if (cache.size > MAX_CACHED && !oldest.done) cache.delete(oldest.value);
    }
    return frame;
  });
  chain = job.catch(() => undefined);
  return job.catch(() => null);
}

/** Vignette dessinée par le moteur. `id` dit ce qu'elle montre et dans quel état : s'il change, on la redemande. */
export function Thumb({ id, load, className }: { id: string; load: () => Promise<ArrayBuffer>; className?: string }) {
  const ref = useRef<HTMLCanvasElement>(null);
  const [ready, setReady] = useState(false);
  useEffect(() => {
    let alive = true;
    void ask(id, load, () => alive).then((frame) => {
      const el = ref.current;
      if (!alive || !frame || !el) return;
      el.width = frame.width;
      el.height = frame.height;
      el.getContext("2d")?.putImageData(new ImageData(frame.data, frame.width, frame.height), 0, 0);
      setReady(true);
    });
    return () => {
      alive = false;
    };
    // `load` est recréée à chaque rendu : seul `id` compte.
  }, [id]);
  return <canvas ref={ref} aria-hidden="true" className={`thumb ${ready ? "ready" : ""} ${className ?? ""}`} />;
}

/** La valeur, une fois qu'elle ne bouge plus depuis `ms`. */
export function useSettled<T>(value: T, ms = 300): T {
  const [settled, setSettled] = useState(value);
  useEffect(() => {
    const timer = setTimeout(() => setSettled(value), ms);
    return () => clearTimeout(timer);
  }, [value, ms]);
  return settled;
}
