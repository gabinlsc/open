/** Transporter quelque chose d'un panneau à un autre, à la souris. (Le glisser du navigateur est pris par les fichiers de Windows.) */
import { useStore, type Cargo } from "./store";

export interface Target {
  over: (c: Cargo, x: number, y: number) => void;
  leave: () => void;
  drop: (c: Cargo, x: number, y: number) => void;
}
/** Touches tenues pendant qu'on transporte. */
export const keys = { ctrl: false };

const targets = new Map<string, Target>();

export function onCargo(name: string, target: Target): () => void {
  targets.set(name, target);
  return () => void targets.delete(name);
}

/** À appeler quand on appuie : rien ne part avant que la souris ait vraiment bougé. */
export function startCargo(e: React.PointerEvent, cargo: () => Cargo | null): void {
  if (e.button !== 0) return;
  const [x0, y0] = [e.clientX, e.clientY];
  let held: Cargo | null = null;
  let under: Target | null = null;
  const find = (x: number, y: number) => {
    const el = document.elementFromPoint(x, y)?.closest("[data-drop]");
    return targets.get(el?.getAttribute("data-drop") ?? "") ?? null;
  };
  const move = (m: PointerEvent) => {
    keys.ctrl = m.ctrlKey;
    if (!held) {
      if (Math.hypot(m.clientX - x0, m.clientY - y0) < 5) return;
      held = cargo();
      if (!held) return stop();
      document.body.classList.add("carrying");
    }
    useStore.getState().set({ cargo: { ...held, x: m.clientX, y: m.clientY } });
    const now = find(m.clientX, m.clientY);
    if (under && under !== now) under.leave();
    under = now;
    under?.over(held, m.clientX, m.clientY);
  };
  const stop = () => {
    window.removeEventListener("pointermove", move);
    window.removeEventListener("pointerup", up);
    window.removeEventListener("pointercancel", cancel);
    window.removeEventListener("keydown", key, true);
    document.body.classList.remove("carrying");
    useStore.getState().set({ cargo: null });
  };
  const up = (m: PointerEvent) => {
    stop();
    if (held && under) under.drop(held, m.clientX, m.clientY);
  };
  const cancel = () => {
    under?.leave();
    stop();
  };
  const key = (k: KeyboardEvent) => {
    if (k.key !== "Escape") return;
    k.stopPropagation();
    cancel();
  };
  window.addEventListener("pointermove", move);
  window.addEventListener("pointerup", up);
  window.addEventListener("pointercancel", cancel);
  window.addEventListener("keydown", key, true);
}
