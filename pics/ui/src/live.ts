/** Une seule demande d'aperçu à la fois : pendant un calcul, on ne garde que la dernière. */
export function createLive() {
  let next: (() => Promise<unknown>) | null = null;
  let idle: Promise<void> = Promise.resolve();
  let busy = false;
  const loop = async () => {
    while (next) {
      const task = next;
      next = null;
      try {
        await task();
      } catch {
        /* chaque tâche signale elle-même ses erreurs */
      }
    }
    busy = false;
  };
  return {
    push(task: () => Promise<unknown>): Promise<void> {
      next = task;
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
