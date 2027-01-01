import { useRef } from "react";
import { ACTIONS, ZOOM, customKeys, fit, keymap, runAction, zoomTo } from "../actions";
import { t, tm } from "../i18n";
import { prettyChord } from "../keys";
import { current, project, sequence, useStore, type EditTool } from "../store";
import { Icon, type IconName } from "./Icons";

export const useChord = (id: string) => useStore((s) => keymap(customKeys(s.status?.prefs.ui))[id]?.[0]);

/** Bouton d'une commande : son dessin, son nom et son raccourci au survol. */
export function Do({ id, icon, label, on, words }: { id: string; icon: IconName; label?: string; on?: boolean; words?: boolean }) {
  const a = ACTIONS[id]!;
  const off = useStore((s) => a.on?.(s) === false);
  const chord = useChord(id);
  const name = label ?? t(a.label, "action").replace("…", "");
  return (
    <button className={`${words ? "strip-word" : "tiny"}${on ? " on" : ""}`} aria-pressed={on} aria-label={name} title={chord ? `${name} (${prettyChord(chord)})` : name} disabled={off} onClick={() => runAction(id)}>
      <Icon name={icon} size={18} />
      {words && name}
    </button>
  );
}

/** Échelle de la timeline : un curseur logarithmique. */
export function ZoomBar() {
  const zoom = useStore((s) => s.zoom);
  const [a, b] = [Math.log(ZOOM.min), Math.log(ZOOM.max)];
  return (
    <div className="zoombar">
      <Do id="view.zoom_out" icon="minus" />
      <input type="range" min={0} max={1000} value={Math.round(((Math.log(zoom) - a) / (b - a)) * 1000)} aria-label={t("Échelle de la timeline")} onChange={(e) => zoomTo(Math.exp(a + (Number(e.target.value) / 1000) * (b - a)))} />
      <Do id="view.zoom_in" icon="plus" />
      <button className="tiny" aria-label={t("Voir tout le montage")} title={t("Voir tout le montage")} onClick={fit}>
        <Icon name="fit" size={18} />
      </button>
    </div>
  );
}

/** Mode Simple : les gestes de base, toujours sous la main. */
export function Strip() {
  const some = useStore((s) => current(s) !== null);
  return (
    <div className="strip">
      <Do id="clip.split" icon="scissors" words />
      {some && <Do id="edit.delete" icon="trash" words />}
      <span className="bar-gap" />
      <ZoomBar />
    </div>
  );
}

const TOOLS: [EditTool, IconName][] = [
  ["select", "arrow"],
  ["track", "track"],
  ["ripple", "ripple"],
  ["roll", "roll"],
  ["stretch", "stretch"],
  ["razor", "razor"],
  ["slip", "slip"],
  ["slide", "slide"],
  ["hand", "hand"],
  ["zoom", "zoom"],
];

/** Outils de montage du mode Expert, en colonne à gauche de la timeline. */
export function Tools() {
  const tool = useStore((s) => s.tool);
  return (
    <div className="toolbar" role="toolbar" aria-orientation="vertical" aria-label={t("Outils")}>
      {TOOLS.map(([id, icon]) => (
        <ToolButton key={id} id={id} icon={icon} on={tool === id} />
      ))}
    </div>
  );
}
function ToolButton({ id, icon, on }: { id: EditTool; icon: IconName; on: boolean }) {
  const chord = useChord(`tool.${id}`);
  const name = t(ACTIONS[`tool.${id}`]!.label, "outil");
  return (
    <button className={on ? "tool active" : "tool"} aria-pressed={on} aria-label={name} title={chord ? `${name} (${prettyChord(chord)})` : name} onClick={() => runAction(`tool.${id}`)}>
      <Icon name={icon} size={19} />
    </button>
  );
}

/** Barre au-dessus de la timeline, en mode Expert : les séquences ouvertes, et les gestes courants. */
export function TimelineBar() {
  const p = useStore(project);
  const seq = useStore(sequence);
  const snapping = useStore((s) => s.snapping);
  if (!p || !seq) return null;
  return (
    <div className="strip expert-strip">
      <div className="seq-tabs" role="tablist" aria-label={t("Séquences")}>
        {p.sequences.map((q) => (
          <button key={q.id} role="tab" aria-selected={q.id === seq.id} className={q.id === seq.id ? "on" : ""} onClick={() => q.id !== seq.id && void useStore.getState().edit({ op: "open_sequence", id: q.id })} onDoubleClick={() => runAction("sequence.settings")}>
            {tm(q.name)}
          </button>
        ))}
        <button className="tiny" aria-label={t("Nouvelle séquence")} title={t("Nouvelle séquence")} onClick={() => runAction("sequence.new")}>
          <Icon name="plus" size={16} />
        </button>
      </div>
      <span className="bar-gap" />
      <Do id="view.snap" icon="magnet" on={snapping} />
      <Do id="clip.link" icon="link" />
      <Do id="clip.split" icon="scissors" />
      <Do id="marker.add" icon="marker" />
      <Do id="transition.video" icon="swap" />
      <ZoomBar />
    </div>
  );
}

/** Geste maintenu sur une poignée : renvoie le déplacement en pixels. */
export function useDrag(move: (dx: number, dy: number) => void, end?: () => void) {
  const from = useRef<[number, number] | null>(null);
  return {
    onPointerDown: (e: React.PointerEvent) => {
      from.current = [e.clientX, e.clientY];
      e.currentTarget.setPointerCapture(e.pointerId);
      e.preventDefault();
    },
    onPointerMove: (e: React.PointerEvent) => {
      if (!from.current) return;
      const [x, y] = from.current;
      from.current = [e.clientX, e.clientY];
      move(e.clientX - x, e.clientY - y);
    },
    onPointerUp: () => {
      from.current = null;
      end?.();
    },
  };
}
