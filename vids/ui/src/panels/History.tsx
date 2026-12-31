import { api } from "../api";
import { t, tm } from "../i18n";
import { useStore } from "../store";

export function HistoryList() {
  const h = useStore((s) => s.snapshot?.history);
  if (!h) return null;
  const go = (at: number) => void useStore.getState().run(() => api.historyGo(at));
  return (
    <ol className="history panel-pad">
      <li className={h.at === 0 ? "now" : ""}>
        <button onClick={() => go(0)}>{t("Au départ")}</button>
      </li>
      {h.labels.map((label, i) => (
        <li key={i} className={i + 1 === h.at ? "now" : i + 1 > h.at ? "undone" : ""}>
          <button onClick={() => go(i + 1)}>{tm(label)}</button>
        </li>
      ))}
    </ol>
  );
}
