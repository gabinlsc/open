import { api } from "../api";
import { tm } from "../i18n";
import { useStore } from "../store";

export function HistoryList() {
  const h = useStore((s) => s.snapshot?.history);
  if (!h) return null;
  const go = (at: number) => void useStore.getState().run(() => api.historyGo(at));
  return (
    <ol className="history panel-pad">
      {h.labels.map((label, i) => (
        <li key={i} className={i === h.at ? "now" : i > h.at ? "undone" : ""}>
          <button onClick={() => go(i)}>{tm(label)}</button>
        </li>
      ))}
    </ol>
  );
}
