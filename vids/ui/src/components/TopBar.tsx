import { t } from "../i18n";
import { useStore, isEmpty } from "../store";
import { runAction } from "../actions";
import { prettyChord } from "../keys";
import { Icon, type IconName } from "./Icons";
import { MenuBar } from "./MenuBar";
import { useChord } from "./Strip";

function BarButton({ icon, label, action, off }: { icon: IconName; label: string; action: string; off?: boolean }) {
  const chord = useChord(action);
  return (
    <button className="bar-btn" aria-label={label} title={chord ? `${label} (${prettyChord(chord)})` : label} disabled={off} onClick={() => runAction(action)}>
      <Icon name={icon} />
    </button>
  );
}

export function TopBar() {
  const snap = useStore((s) => s.snapshot);
  const home = useStore((s) => isEmpty(s) && !s.started);
  const expert = useStore((s) => s.expert);
  const busy = useStore((s) => s.busy > 0);
  const job = useStore((s) => s.jobs.find((j) => j.state === "running"));
  return (
    <header className="appbar">
      <img className="brand" src="/vids-blanc.svg" alt="" width={28} height={28} />
      <MenuBar />
      {!home && (
        <div className="bar-group">
          <BarButton icon="undo" label={t("Annuler", "action")} action="edit.undo" off={!snap?.canUndo} />
          <BarButton icon="redo" label={t("Rétablir")} action="edit.redo" off={!snap?.canRedo} />
        </div>
      )}
      <span className="bar-gap" />
      {!home && (
        <span className="film-name" title={snap?.path ?? undefined}>
          {snap?.name || t("Mon film")}
          {snap?.dirty && <i className="dirty" title={t("Pas encore enregistré")} />}
        </span>
      )}
      <span className="bar-gap" />
      {job && (
        <button className="bar-job nums" title={job.name} onClick={() => runAction("file.export")}>
          <i style={{ width: `${job.done * 100}%` }} />
          <span>{`${t("Export")} ${Math.floor(job.done * 100)} %`}</span>
        </button>
      )}
      <button className="expert" role="switch" aria-checked={expert} title={t("Tous les outils et tous les panneaux")} onClick={() => useStore.getState().setExpert(!expert)}>
        <span>{t("Expert")}</span>
        <i aria-hidden="true" />
      </button>
      {busy && <div className="busy" role="progressbar" aria-label={t("Calcul en cours")} />}
    </header>
  );
}
