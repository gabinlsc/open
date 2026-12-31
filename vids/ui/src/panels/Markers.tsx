import { runAction, seek } from "../actions";
import { Tiny } from "../components/Bits";
import { Icon } from "../components/Icons";
import { t } from "../i18n";
import { sequence, useStore } from "../store";
import { timecode } from "../time";

export function Markers() {
  const seq = useStore(sequence);
  if (!seq) return null;
  const list = [...seq.markers].sort((a, b) => a.t - b.t);
  return (
    <div className="panel-pad">
      <button className="btn secondary small start" onClick={() => runAction("marker.add")}>
        <Icon name="plus" size={16} />
        {t("Marqueur ici")}
      </button>
      {list.length === 0 && <p className="hint">{t("Un marqueur retient un endroit du montage. Touche M.")}</p>}
      <ul className="rows">
        {list.map((m) => (
          <li key={m.id}>
            <button className="row-main" onClick={() => seek(m.t, "program")} onDoubleClick={() => useStore.getState().set({ dialog: { kind: "marker", id: m.id } })}>
              <i className="dot" style={{ background: m.color || "var(--accent-text)" }} />
              <span>{m.name || t("Sans nom")}</span>
              <small className="nums">{timecode(m.t, seq.rate)}</small>
            </button>
            <Tiny icon="trash" label={t("Supprimer")} onClick={() => void useStore.getState().edit({ op: "remove_markers", ids: [m.id] })} />
          </li>
        ))}
      </ul>
    </div>
  );
}
