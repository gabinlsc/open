import { t as tr } from "../i18n";
import { api } from "../api";
import { runAction } from "../actions";
import { prettyChord } from "../keys";
import { useStore } from "../store";
import { Icon, type IconName } from "./Icons";
import { MenuBar } from "./MenuBar";

function BarButton({ icon, label, action, off }: { icon: IconName; label: string; action: string; off?: boolean }) {
  const chord = useStore((s) => s.keymap[action]?.[0]);
  return (
    <button className="bar-btn" aria-label={label} title={chord ? `${label} (${prettyChord(chord)})` : label} disabled={off} onClick={() => runAction(action)}>
      <Icon name={icon} />
    </button>
  );
}

/** Maintenir pour revoir l'original ; au clavier, une pression bascule. */
function Compare() {
  const on = useStore((s) => s.snapshot?.comparing ?? false);
  const changed = useStore((s) => s.snapshot?.canUndo ?? false);
  const run = useStore((s) => s.run);
  const set = (v: boolean) => v !== useStore.getState().snapshot?.comparing && void run(() => api.compareSet(v));
  return (
    <button
      className={on ? "bar-btn on" : "bar-btn"}
      aria-pressed={on}
      aria-label={tr("Voir l'original")}
      title={tr("Voir l'original (maintenir)")}
      disabled={!changed && !on}
      onPointerDown={(e) => {
        if (e.button !== 0) return;
        e.currentTarget.setPointerCapture(e.pointerId);
        set(true);
      }}
      onPointerUp={() => set(false)}
      onPointerCancel={() => set(false)}
      onClick={(e) => e.detail === 0 && set(!on)}
    >
      <Icon name="compare" />
    </button>
  );
}

export function TopBar() {
  const hasDoc = useStore((s) => (s.snapshot?.docs.length ?? 0) > 0);
  const canUndo = useStore((s) => s.snapshot?.canUndo ?? false);
  const canRedo = useStore((s) => s.snapshot?.canRedo ?? false);
  const expert = useStore((s) => s.expert);
  const busy = useStore((s) => s.busy > 0);
  return (
    <header className="appbar">
      <img className="brand" src="/pics-blanc.svg" alt="" width={28} height={28} />
      <MenuBar />
      {hasDoc && (
        <div className="bar-group">
          <BarButton icon="undo" label={tr("Annuler", "action")} action="edit.undo" off={!canUndo} />
          <BarButton icon="redo" label={tr("Rétablir")} action="edit.redo" off={!canRedo} />
          <Compare />
        </div>
      )}
      <span className="bar-gap" />
      <button className="expert" role="switch" aria-checked={expert} title={tr("Tous les outils et tous les menus")} onClick={() => useStore.getState().setExpert(!expert)}>
        <span>{tr("Expert")}</span>
        <i aria-hidden="true" />
      </button>
      {busy && <div className="busy" role="progressbar" aria-label={tr("Calcul en cours")} />}
    </header>
  );
}
