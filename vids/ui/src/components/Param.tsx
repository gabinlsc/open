import { api, type Op } from "../api";
import type { Clip } from "../gen/Clip";
import type { Effect } from "../gen/Effect";
import type { Ease } from "../gen/Ease";
import type { Param } from "../gen/Param";
import type { Target } from "../gen/Target";
import { t } from "../i18n";
import { fromKeyTime, keyTime, paramOf, valueAt } from "../model";
import { head, useHead } from "../playhead";
import { seek } from "../actions";
import { useStore } from "../store";
import { Icon } from "./Icons";
import { Slider } from "./Slider";

/** Ce qu'on règle : un clip, une piste ou la sortie générale. */
export interface Owner {
  target: Target;
  box: { look?: unknown; sound?: unknown; effects: Effect[]; masks?: unknown };
  /** Présent pour un clip : ses images clés comptent depuis son début. */
  clip?: Clip;
}
export const ofClip = (c: Clip): Owner => ({ target: { on: "clip", id: c.id }, box: c, clip: c });

const own = (o: Owner, time: number) => (o.clip ? keyTime(o.clip, time) : time);
const back = (o: Owner, time: number) => (o.clip ? fromKeyTime(o.clip, time) : time);
const NONE: Param = { v: 0, keys: [] };

/** Valeur d'un réglage à la tête de lecture. */
export function useParam(o: Owner, path: string): { param: Param; value: number } {
  const specs = useStore((s) => s.catalog?.effects);
  const param = paramOf(o.box, path, specs) ?? NONE;
  const value = useHead((time) => (param.keys.length ? valueAt(param, own(o, time)) : param.v));
  return { param, value };
}

export const setOp = (o: Owner, path: string, v: number): Op => ({ op: "set", target: o.target, path, t: head(), v });

interface Props {
  owner: Owner;
  path: string;
  label: string;
  min: number;
  max: number;
  step?: number;
  rest?: number;
  unit?: string;
  curve?: number;
  /** Sans images clés : mode Simple. */
  plain?: boolean;
}

/** Curseur branché sur un réglage : aperçu pendant le geste, une seule étape à la fin. */
export function ParamSlider({ owner, path, label, plain, ...range }: Props) {
  const expert = useStore((s) => s.expert);
  const { param, value } = useParam(owner, path);
  return (
    <Slider
      label={label}
      value={value}
      {...range}
      extra={expert && !plain ? <Keys owner={owner} path={path} param={param} value={value} /> : undefined}
      onLive={(v) => api.preview(setOp(owner, path, v), true)}
      onCommit={(v) => useStore.getState().edit(setOp(owner, path, v))}
    />
  );
}

/** Le losange : anime le réglage, pose ou retire une image clé ; les flèches vont à la précédente et à la suivante. */
export function Keys({ owner, path, param, value }: { owner: Owner; path: string; param: Param; value: number }) {
  const edit = useStore.getState().edit;
  const on = param.keys.length > 0;
  const here = useHead((time) => param.keys.find((k) => Math.abs(k.t - own(owner, time)) < 1_000_000)?.t ?? null);
  const go = (dir: 1 | -1) => {
    const now = own(owner, head());
    const list = param.keys.map((k) => k.t);
    const next = dir > 0 ? list.find((x) => x > now + 1) : list.filter((x) => x < now - 1).pop();
    if (next !== undefined) seek(back(owner, next), "program");
  };
  return (
    <span className="keys">
      {on && (
        <button className="key-go" aria-label={t("Image clé précédente")} title={t("Image clé précédente")} onClick={() => go(-1)}>
          <Icon name="prev" size={13} />
        </button>
      )}
      <button
        className={`key${on ? " on" : ""}${here !== null ? " here" : ""}`}
        aria-pressed={on}
        aria-label={!on ? t("Animer ce réglage") : here !== null ? t("Retirer l'image clé") : t("Ajouter une image clé")}
        title={!on ? t("Animer ce réglage") : here !== null ? t("Retirer l'image clé") : t("Ajouter une image clé")}
        onClick={() => {
          const target = owner.target;
          if (!on) void edit({ op: "animate", target, path, t: head(), on: true });
          else if (here !== null) void edit({ op: "remove_key", target, path, t: back(owner, here) });
          else void edit({ op: "set_key", target, path, t: head(), v: value, ease: null });
        }}
        onContextMenu={(e) => {
          // Clic droit : tout remettre fixe.
          e.preventDefault();
          if (on) void edit({ op: "animate", target: owner.target, path, t: head(), on: false });
        }}
      >
        <Icon name="key" size={13} />
      </button>
      {on && (
        <button className="key-go" aria-label={t("Image clé suivante")} title={t("Image clé suivante")} onClick={() => go(1)}>
          <Icon name="next" size={13} />
        </button>
      )}
    </span>
  );
}

export const EASES: { id: Ease; label: string }[] = [
  { id: "linear", label: "Régulier" },
  { id: "smooth", label: "Doux" },
  { id: "in", label: "Départ doux" },
  { id: "out", label: "Arrivée douce" },
  { id: "hold", label: "Sans transition" },
];
