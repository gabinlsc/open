import { t as tr } from "../i18n";
import { api } from "../api";
import { cancelFilter, commitFilter } from "../actions";
import { live } from "../live";
import { useStore } from "../store";
import { Block } from "./Bits";
import { Slider } from "./Slider";

/** Effet en essai : les curseurs relancent l'aperçu ; « Appliquer » le garde. */
export function FilterPanel() {
  const filter = useStore((s) => s.filter);
  const info = useStore((s) => s.snapshot?.filters.find((f) => f.id === filter?.id));
  const selected = useStore((s) => s.snapshot?.hasSelection ?? false);
  const run = useStore((s) => s.run);
  if (!filter || !info) return null;

  const setValue = (i: number, v: number) => {
    const now = useStore.getState().filter;
    if (!now) return Promise.resolve(false);
    const values = now.values.map((x, k) => (k === i ? v : x));
    useStore.getState().setFilter({ id: now.id, values });
    return run(() => api.filterPreview(now.id, values));
  };
  return (
    <>
      <h2>{tr(info.label)}</h2>
      <Block>
        {info.params.length === 0 && <p className="hint">{tr("Cet effet n'a pas de réglage.")}</p>}
        {info.params.map((p, i) => {
          const range = p.max - p.min;
          const step = range > 20 ? 1 : range > 2 ? 0.1 : 0.01;
          return <Slider key={p.id} label={tr(p.label)} value={filter.values[i] ?? p.value} min={p.min} max={p.max} step={step} rest={p.value} curve={range > 60 && p.min >= 0 ? 2 : 1} onLive={(v) => setValue(i, v)} onCommit={(v) => setValue(i, v).then(() => undefined)} />;
        })}
      </Block>
      {selected && <p className="hint">{tr("L'effet ne touche que la zone choisie.")}</p>}
      <div className="foot">
        <button className="btn secondary" onClick={() => void cancelFilter()}>{tr("Annuler")}</button>
        <button className="btn" onClick={() => void live.settled().then(commitFilter)}>{tr("Appliquer")}</button>
      </div>
    </>
  );
}
