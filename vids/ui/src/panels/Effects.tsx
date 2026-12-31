import { useState } from "react";
import type { Target } from "../gen/Target";
import { ticks } from "../time";
import { startCargo } from "../cargo";
import { Fold } from "../components/Fields";
import { Icon, type IconName } from "../components/Icons";
import { t } from "../i18n";
import { findClip } from "../model";
import { say, sequence, useStore, type Cargo } from "../store";

const FAMILIES: [string, string, IconName][] = [
  ["color", "Couleur", "drop"],
  ["image", "Image", "wand"],
  ["sound", "Son", "sound"],
];

/** Bibliothèque : on glisse sur un clip, ou on double-clique pour l'ajouter aux clips choisis. */
export function Effects() {
  const c = useStore((s) => s.catalog);
  const [find, setFind] = useState("");
  if (!c) return null;
  const hit = (label: string) => t(label).toLowerCase().includes(find.trim().toLowerCase());
  const add = (cargo: Cargo) => {
    const s = useStore.getState();
    const seq = sequence(s);
    const sound = cargo.kind === "transition" ? cargo.sound : c.effects.find((e) => cargo.kind === "effect" && e.id === cargo.id)?.family === "sound";
    const ids = s.selection.filter((id) => findClip(seq, id)?.video === !sound);
    if (!ids.length) return say(sound ? t("Choisissez d'abord un son dans le montage.") : t("Choisissez d'abord un plan dans le montage."));
    if (cargo.kind === "effect") void s.edit({ op: "add_effect", targets: ids.map((id): Target => ({ on: "clip", id })), kind: cargo.id, values: {}, data: {} });
    else if (cargo.kind === "transition") void s.edit({ op: "set_transition", ids, edge: "start", transition: { kind: cargo.id, duration: ticks(cargo.sound ? 0.3 : 0.5) } });
  };
  const row = (cargo: Cargo, icon: IconName) => (
    <li key={cargo.label}>
      <button className="row-main" title={t("Glisser sur un clip, ou double-cliquer")} onPointerDown={(e) => startCargo(e, () => cargo)} onDoubleClick={() => add(cargo)}>
        <Icon name={icon} size={16} />
        <span>{cargo.label}</span>
      </button>
    </li>
  );
  return (
    <div className="panel-pad">
      <input className="find" type="text" placeholder={t("Chercher un effet")} aria-label={t("Chercher un effet")} value={find} onChange={(e) => setFind(e.target.value)} />
      {FAMILIES.map(([id, label, icon]) => {
        const list = c.effects.filter((e) => e.family === id && hit(e.label));
        return list.length ? <Fold key={id} id={`fx-${id}`} title={t(label)}><ul className="rows">{list.map((e) => row({ kind: "effect", id: e.id, label: t(e.label) }, icon))}</ul></Fold> : null;
      })}
      {c.transitions.some((x) => hit(x.label)) && (
        <Fold id="fx-tr" title={t("Transitions")}>
          <ul className="rows">{c.transitions.filter((x) => hit(x.label)).map((x) => row({ kind: "transition", id: x.id, label: t(x.label), sound: false }, "swap"))}</ul>
        </Fold>
      )}
      {c.crossfades.some((x) => hit(x.label)) && (
        <Fold id="fx-cf" title={t("Fondus sonores")}>
          <ul className="rows">{c.crossfades.filter((x) => hit(x.label)).map((x) => row({ kind: "transition", id: x.id, label: t(x.label), sound: true }, "music"))}</ul>
        </Fold>
      )}
    </div>
  );
}
