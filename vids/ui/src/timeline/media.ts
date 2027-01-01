/** Vignettes et formes d'onde, demandées au moteur quand elles deviennent visibles, gardées en mémoire. */
import { api } from "../api";

const MAX_THUMBS = 1600;
const thumbs = new Map<string, ImageBitmap | null>();
const waves = new Map<number, Int8Array | null>();
const listeners = new Map<number, Set<() => void>>();

/** Prévenu quand quelque chose arrive pour ce média. */
export function onMedia(id: number, f: () => void): () => void {
  const set = listeners.get(id) ?? new Set();
  listeners.set(id, set.add(f));
  return () => void set.delete(f);
}
const tell = (id: number) => listeners.get(id)?.forEach((f) => f());

interface Wanted {
  id: number;
  t: number;
  height: number;
}
const wanted = new Map<string, Wanted>();
const asked = new Set<string>();
let running = 0;

async function pump(): Promise<void> {
  // Les dernières demandées d'abord : c'est là qu'on regarde.
  const last = [...wanted.values()].pop();
  if (!last || running >= 2) return;
  running++;
  const batch = [...wanted.entries()].filter(([, w]) => w.id === last.id && w.height === last.height).slice(-8);
  for (const [k] of batch) {
    wanted.delete(k);
    asked.add(k);
  }
  void pump();
  try {
    const buf = await api.thumbs(last.id, batch.map(([, w]) => w.t), last.height);
    const view = new DataView(buf);
    let at = 0;
    for (const [k] of batch) {
      const n = at + 4 <= buf.byteLength ? view.getUint32(at, true) : 0;
      thumbs.set(k, n ? await createImageBitmap(new Blob([new Uint8Array(buf, at + 4, n)], { type: "image/jpeg" })) : null);
      at += 4 + n;
    }
  } catch {
    // Illisible : le plan garde son aplat de couleur.
    for (const [k] of batch) thumbs.set(k, null);
  }
  for (const [k] of batch) asked.delete(k);
  while (thumbs.size > MAX_THUMBS) {
    const oldest = thumbs.keys().next().value!;
    thumbs.get(oldest)?.close();
    thumbs.delete(oldest);
  }
  running--;
  tell(last.id);
  void pump();
}

/** Vignette du média à cet instant, ou rien en attendant. */
export function thumb(id: number, t: number, height: number): ImageBitmap | null {
  const key = `${id}:${t}:${height}`;
  const hit = thumbs.get(key);
  if (hit !== undefined) {
    // Remise en fin de liste : utile récemment.
    thumbs.delete(key);
    thumbs.set(key, hit);
    return hit;
  }
  if (!asked.has(key)) {
    wanted.delete(key);
    wanted.set(key, { id, t, height });
    // Ce qui n'est plus à l'écran depuis longtemps ne sera pas calculé.
    while (wanted.size > 300) wanted.delete(wanted.keys().next().value!);
    void Promise.resolve().then(pump);
  }
  return null;
}

/** Minimum et maximum de chaque centième de seconde, de -127 à 127. */
export function wave(id: number): Int8Array | null {
  const hit = waves.get(id);
  if (hit !== undefined) return hit;
  waves.set(id, null);
  void api
    .wave(id)
    .then((b) => {
      waves.set(id, new Int8Array(b));
      tell(id);
    })
    .catch(() => undefined);
  return null;
}

/** Ces fichiers ont changé sur le disque : leurs vignettes se redemandent. */
export function refreshMedia(ids: number[]): void {
  for (const [k, b] of thumbs) {
    if (!ids.includes(Number(k.split(":")[0]))) continue;
    b?.close();
    thumbs.delete(k);
  }
  ids.forEach(tell);
}

/** Un fichier a été remplacé, ou un autre projet est ouvert. */
export function forgetMedia(): void {
  thumbs.forEach((b) => b?.close());
  thumbs.clear();
  waves.clear();
  wanted.clear();
}
