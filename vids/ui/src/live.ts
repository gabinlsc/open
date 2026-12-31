/** Une seule demande à la fois : pendant un calcul, on ne garde que la dernière de chaque sorte. */
export function createLive() {
  const next = new Map<string, () => Promise<unknown>>();
  let idle: Promise<void> = Promise.resolve();
  let busy = false;
  const loop = async () => {
    while (next.size) {
      const [kind, task] = next.entries().next().value!;
      next.delete(kind);
      try {
        await task();
      } catch {
        /* chaque tâche signale elle-même ses erreurs */
      }
    }
    busy = false;
  };
  return {
    /** `kind` : un déplacement de la tête ne doit pas effacer un aperçu qui attend, ni l'inverse. */
    push(task: () => Promise<unknown>, kind = "preview"): Promise<void> {
      next.set(kind, task);
      if (!busy) {
        busy = true;
        idle = loop();
      }
      return idle;
    },
    /** Quand tout ce qui a été demandé est fait. */
    settled: () => idle,
  };
}

/** Partagée par toute l'interface : deux curseurs ne se marchent pas dessus. */
export const live = createLive();
