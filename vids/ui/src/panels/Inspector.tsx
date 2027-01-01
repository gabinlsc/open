import { REST_LOOK, runAction } from "../actions";
import type { Op } from "../api";
import { ColorInput, Switch, Tiny } from "../components/Bits";
import { Fold, Pick, Secs } from "../components/Fields";
import { Icon } from "../components/Icons";
import { ofClip, ParamSlider, type Owner } from "../components/Param";
import type { Channels } from "../gen/Channels";
import type { Clip } from "../gen/Clip";
import type { Mask } from "../gen/Mask";
import type { MaskKind } from "../gen/MaskKind";
import type { Transition } from "../gen/Transition";
import { decimal, t } from "../i18n";
import { findClip, speedOf } from "../model";
import { current, sequence, useStore } from "../store";
import { SECOND } from "../time";
import { EffectBody } from "./Color";
import { FrameFull } from "./Frame";
import { ShapeFields } from "./Simple";
import { TitleEditor } from "./Title";

const edit = (op: Op) => useStore.getState().edit(op);

/** Tous les réglages de ce qui est choisi. */
export function Inspector() {
  const seq = useStore(sequence);
  const c = useStore(current);
  const n = useStore((s) => s.selection.length);
  const f = seq && c ? findClip(seq, c.id) : null;
  if (!c || !f || !seq)
    return (
      <div className="panel-pad">
        <p className="hint">{t("Choisissez un clip dans le montage.")}</p>
      </div>
    );
  const o = ofClip(c);
  const many = n > 1 && !(n === 2 && c.link !== null);
  const speed = speedOf(c);
  const timed = c.content.kind === "media" || c.content.kind === "sequence" || c.content.kind === "angle";
  return (
    <div className="panel-pad inspector" key={c.id}>
      <header className="who">
        <strong title={c.name}>{c.name || (c.content.kind === "title" ? t("Titre") : t("Clip"))}</strong>
        {many && <small>{`+ ${n - 1}`}</small>}
        {timed && (
          <button className="btn ghost small nums" onClick={() => runAction("clip.speed")} title={t("Vitesse et durée")}>
            {c.speed.frozen ? t("Figée") : c.speed.ramp.length ? t("Variable") : `${decimal(speed * 100, 0)} %`}
          </button>
        )}
      </header>
      {c.content.kind === "title" && (
        <Fold id="title" title={t("Titre")}>
          <TitleEditor clip={c} />
        </Fold>
      )}
      {c.content.kind === "shape" && (
        <Fold id="shape" title={t("Forme")}>
          <ShapeFields clip={c} />
        </Fold>
      )}
      {c.content.kind === "solid" && (
        <Fold id="solid" title={t("Fond de couleur")}>
          <ColorInput label={t("Couleur")} value={c.content.color} onChange={(color) => void edit({ op: "patch", ids: [c.id], patch: { color } })} />
        </Fold>
      )}
      {f.video ? (
        <>
          {c.content.kind !== "adjustment" && (
            <Fold id="frame" title={t("Cadre")} action={<Tiny icon="undo" label={t("Remettre le cadre à zéro")} onClick={() => void edit({ op: "set_many", target: o.target, values: REST_LOOK, t: c.start })} />}>
              <FrameFull clip={c} />
            </Fold>
          )}
          <Fold id="masks" title={t("Masques")} action={<AddMask clip={c} effect={null} />} closed={c.masks.length === 0}>
            {c.masks.length === 0 ? <p className="hint">{t("Un masque ne garde qu'une partie de l'image.")}</p> : c.masks.map((m) => <MaskFields key={m.id} clip={c} mask={m} effect={null} />)}
          </Fold>
        </>
      ) : (
        <Fold id="sound" title={t("Son")}>
          <SoundFields clip={c} />
        </Fold>
      )}
      <EffectStack owner={o} sound={!f.video} masks={f.video ? c : null} />
      <Fold id="passages" title={f.video ? t("Transitions") : t("Fondus sonores")} closed={!c.transitionIn && !c.transitionOut}>
        <Passage clip={c} edge="start" sound={!f.video} />
        <Passage clip={c} edge="end" sound={!f.video} />
      </Fold>
    </div>
  );
}

function Passage({ clip, edge, sound }: { clip: Clip; edge: "start" | "end"; sound: boolean }) {
  const catalog = useStore((s) => s.catalog);
  const now = edge === "start" ? clip.transitionIn : clip.transitionOut;
  const list = (sound ? catalog?.crossfades : catalog?.transitions) ?? [];
  const send = (transition: Transition | null) => void edit({ op: "set_transition", ids: [clip.id], edge, transition });
  return (
    <div className="grid2">
      <Pick label={edge === "start" ? t("Au début") : t("À la fin")} value={now?.kind ?? ""} options={[{ id: "", label: t("Aucune") }, ...list.map((x) => ({ id: x.id, label: t(x.label) }))]} onChange={(kind) => send(kind ? { kind, duration: now?.duration ?? SECOND / 2 } : null)} />
      {now && <Secs label={t("Durée")} value={now.duration} max={20} onChange={(duration) => send({ kind: now.kind, duration })} />}
    </div>
  );
}

const CHANNELS: { id: Channels; label: string }[] = [
  { id: "stereo", label: "Stéréo" },
  { id: "mono", label: "Mono" },
  { id: "left", label: "Gauche partout" },
  { id: "right", label: "Droite partout" },
];

function SoundFields({ clip: c }: { clip: Clip }) {
  const o = ofClip(c);
  const patch = (p: object) => void edit({ op: "patch", ids: [c.id], patch: p });
  return (
    <>
      <ParamSlider owner={o} path="sound.gain" label={t("Volume")} min={-60} max={12} step={0.1} rest={0} unit=" dB" />
      <ParamSlider owner={o} path="sound.pan" label={t("Gauche et droite")} min={-1} max={1} step={0.01} rest={0} />
      <div className="grid2">
        <Secs label={t("Fondu d'entrée")} value={c.sound.fadeIn} max={c.duration / SECOND} onChange={(fadeIn) => patch({ fadeIn })} />
        <Secs label={t("Fondu de sortie")} value={c.sound.fadeOut} max={c.duration / SECOND} onChange={(fadeOut) => patch({ fadeOut })} />
      </div>
      <Pick label={t("Canaux")} value={c.sound.channels} options={CHANNELS.map((x) => ({ id: x.id, label: t(x.label) }))} onChange={(channels) => patch({ channels })} />
      <label className="check">
        <input type="checkbox" checked={c.sound.keepPitch} onChange={(e) => patch({ keepPitch: e.target.checked })} />
        {t("Garder la hauteur de la voix quand la vitesse change")}
      </label>
    </>
  );
}

/** Les effets d'un clip, d'une piste ou de la sortie, dans l'ordre où ils s'appliquent. */
export function EffectStack({ owner: o, sound, masks }: { owner: Owner; sound: boolean; masks: Clip | null }) {
  const specs = useStore((s) => s.catalog?.effects) ?? [];
  const list = specs.filter((s) => (s.family === "sound") === sound);
  return (
    <Fold
      id={`effects-${o.target.on}`}
      title={t("Effets")}
      action={
        <select
          className="adder"
          value=""
          aria-label={t("Ajouter un effet")}
          title={t("Ajouter un effet")}
          onChange={(e) => void edit({ op: "add_effect", targets: [o.target], kind: e.target.value, values: {}, data: {} })}
        >
          <option value="">{t("Ajouter…")}</option>
          {list.map((s) => (
            <option key={s.id} value={s.id}>{t(s.label)}</option>
          ))}
        </select>
      }
    >
      {o.box.effects.length === 0 && <p className="hint">{t("Aucun effet.")}</p>}
      {o.box.effects.map((fx, i) => {
        const spec = specs.find((s) => s.id === fx.kind);
        if (!spec) return null;
        const patch = (p: { disabled?: boolean; reset?: boolean }) => void edit({ op: "patch_effect", target: o.target, effect: fx.id, patch: { reset: false, ...p } });
        return (
          <article key={fx.id} className={fx.disabled ? "fx off" : "fx"}>
            <header>
              <Switch label={t("Activer l'effet")} on={!fx.disabled} onChange={(on) => patch({ disabled: !on })} />
              <h4>{t(spec.label)}</h4>
              {i > 0 && (
                <button className="tiny up" aria-label={t("Monter l'effet")} title={t("Monter l'effet")} onClick={() => void edit({ op: "move_effect", target: o.target, effect: fx.id, index: i - 1 })}>
                  <Icon name="chevron" size={15} />
                </button>
              )}
              <Tiny icon="undo" label={t("Remettre à zéro")} onClick={() => patch({ reset: true })} />
              <Tiny icon="trash" label={t("Retirer l'effet")} onClick={() => void edit({ op: "remove_effect", targets: [o.target], effect: fx.id, kind: null })} />
            </header>
            <EffectBody owner={o} fx={fx} spec={spec} />
            {masks && (fx.mask ? <MaskFields clip={masks} mask={fx.mask} effect={fx.id} /> : <AddMask clip={masks} effect={fx.id} words />)}
          </article>
        );
      })}
    </Fold>
  );
}

const FORMS: { id: MaskKind; icon: "ellipse" | "rect" | "path"; label: string }[] = [
  { id: "ellipse", icon: "ellipse", label: "Masque ovale" },
  { id: "rect", icon: "rect", label: "Masque rectangle" },
  { id: "path", icon: "path", label: "Masque tracé" },
];

function AddMask({ clip, effect, words }: { clip: Clip; effect: number | null; words?: boolean }) {
  const add = async (form: MaskKind) => {
    const done = await edit({ op: "add_mask", id: clip.id, effect, form });
    if (!done) return;
    // Le nouveau masque se règle tout de suite dans l'image.
    const s = useStore.getState();
    const c = findClip(sequence(s), clip.id)?.clip;
    const m = effect === null ? c?.masks[c.masks.length - 1] : c?.effects.find((e) => e.id === effect)?.mask;
    if (m) s.set({ mask: { effect, mask: m.id } });
  };
  return (
    <span className="row add-mask">
      {words && <small>{t("Limiter à une zone")}</small>}
      {FORMS.map((f) => (
        <Tiny key={f.id} icon={f.icon} label={t(f.label)} onClick={() => void add(f.id)} />
      ))}
    </span>
  );
}

function MaskFields({ clip, mask: m, effect }: { clip: Clip; mask: Mask; effect: number | null }) {
  const open = useStore((s) => s.mask?.mask === m.id && s.mask.effect === effect);
  const o = ofClip(clip);
  const path = (k: string) => (effect === null ? `mask.${m.id}.${k}` : `effect.${effect}.mask.${k}`);
  const toggle = () => useStore.getState().set({ mask: open ? null : { effect, mask: m.id } });
  return (
    <div className="mask">
      <div className="row between">
        <button className={open ? "btn small" : "btn secondary small"} aria-pressed={open} onClick={toggle}>
          <Icon name={FORMS.find((f) => f.id === m.kind)?.icon ?? "ellipse"} size={16} />
          {open ? t("Terminé") : t("Régler dans l'image")}
        </button>
        <span className="tinies">
          <Tiny icon="mask" label={t("Inverser le masque")} on={m.inverted} onClick={() => void edit({ op: "patch_mask", id: clip.id, effect, mask: m.id, patch: { inverted: !m.inverted } })} />
          <Tiny
            icon="trash"
            label={t("Retirer le masque")}
            onClick={() => {
              if (open) useStore.getState().set({ mask: null });
              void edit({ op: "remove_mask", id: clip.id, effect, mask: m.id });
            }}
          />
        </span>
      </div>
      {open && (
        <>
          <ParamSlider owner={o} path={path("x")} label={t("Position X")} min={-100} max={100} step={0.1} rest={0} unit=" %" />
          <ParamSlider owner={o} path={path("y")} label={t("Position Y")} min={-100} max={100} step={0.1} rest={0} unit=" %" />
          <ParamSlider owner={o} path={path("width")} label={t("Largeur")} min={1} max={300} step={0.1} unit=" %" />
          <ParamSlider owner={o} path={path("height")} label={t("Hauteur")} min={1} max={300} step={0.1} unit=" %" />
          <ParamSlider owner={o} path={path("rotation")} label={t("Rotation")} min={-180} max={180} step={0.5} rest={0} unit="°" />
          <ParamSlider owner={o} path={path("opacity")} label={t("Opacité")} min={0} max={100} step={1} rest={100} unit=" %" />
        </>
      )}
      <ParamSlider owner={o} path={path("feather")} label={t("Bord progressif")} min={0} max={100} step={0.5} rest={0} unit=" %" />
    </div>
  );
}

