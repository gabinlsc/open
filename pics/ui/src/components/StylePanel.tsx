import { t as tr } from "../i18n";
import { useEffect, useState } from "react";
import { api, type BlendInfo, type LayerDto, type StyleDto } from "../api";
import { useStore } from "../store";
import { Block, ColorInput, Switch } from "./Bits";
import { parseNumber, replaceStyle, STYLE_KINDS, toggleStyle } from "../styles";

/** Champ numérique : n'envoie la valeur (donc un état d'historique) qu'à la validation. */
function Num({ label, value, min, max, step = 1, onCommit }: { label: string; value: number; min: number; max: number; step?: number; onCommit: (v: number) => void }) {
  const [text, setText] = useState(String(value));
  useEffect(() => setText(String(value)), [value]);
  const commit = () => {
    const n = parseNumber(text, value, min, max);
    setText(String(n));
    if (n !== value) onCommit(n);
  };
  return (
    <label className="num">
      <span>{label}</span>
      <input inputMode="decimal" step={step} value={text} onChange={(e) => setText(e.target.value)} onBlur={commit} onKeyDown={(e) => e.key === "Enter" && e.currentTarget.blur()} />
    </label>
  );
}

function Color({ label, value, onChange }: { label: string; value: string; onChange: (v: string) => void }) {
  return (
    <label className="num">
      <span>{label}</span>
      <ColorInput label={label} value={value} onChange={onChange} />
    </label>
  );
}

function Blend({ value, modes, onChange }: { value: string; modes: BlendInfo[]; onChange: (v: string) => void }) {
  return (
    <label className="num wide">
      <span>{tr("Mode")}</span>
      <select value={value} onChange={(e) => onChange(e.target.value)}>
        {modes.map((m) => <option key={m.id} value={m.id}>{tr(m.label)}</option>)}
      </select>
    </label>
  );
}

function Editor({ style, modes, onChange }: { style: StyleDto; modes: BlendInfo[]; onChange: (s: StyleDto) => void }) {
  const opacity = <Num label={tr("Opacité %")} value={Math.round(style.opacity * 100)} min={0} max={100} onCommit={(v) => onChange({ ...style, opacity: v / 100 })} />;
  switch (style.kind) {
    case "drop_shadow":
      return (
        <div className="style-fields">
          <Color label={tr("Couleur")} value={style.color} onChange={(color) => onChange({ ...style, color })} />
          {opacity}
          <Num label={tr("Angle °")} value={style.angleDeg} min={-360} max={360} onCommit={(angleDeg) => onChange({ ...style, angleDeg })} />
          <Num label={tr("Distance")} value={style.distance} min={0} max={500} onCommit={(distance) => onChange({ ...style, distance })} />
          <Num label={tr("Flou")} value={style.size} min={0} max={250} onCommit={(size) => onChange({ ...style, size })} />
        </div>
      );
    case "outer_glow":
      return (
        <div className="style-fields">
          <Color label={tr("Couleur")} value={style.color} onChange={(color) => onChange({ ...style, color })} />
          {opacity}
          <Num label={tr("Taille")} value={style.size} min={0} max={250} onCommit={(size) => onChange({ ...style, size })} />
        </div>
      );
    case "stroke":
      return (
        <div className="style-fields">
          <Color label={tr("Couleur")} value={style.color} onChange={(color) => onChange({ ...style, color })} />
          {opacity}
          <Num label={tr("Épaisseur")} value={style.size} min={0} max={250} onCommit={(size) => onChange({ ...style, size })} />
          <label className="num wide">
            <span>{tr("Position")}</span>
            <select value={style.position} onChange={(e) => onChange({ ...style, position: e.target.value as typeof style.position })}>
              <option value="outside">{tr("Extérieur")}</option>
              <option value="center">{tr("Centré")}</option>
              <option value="inside">{tr("Intérieur")}</option>
            </select>
          </label>
        </div>
      );
    case "color_overlay":
      return (
        <div className="style-fields">
          <Color label={tr("Couleur")} value={style.color} onChange={(color) => onChange({ ...style, color })} />
          {opacity}
          <Blend value={style.blend} modes={modes} onChange={(blend) => onChange({ ...style, blend })} />
        </div>
      );
    case "gradient_overlay":
      return (
        <div className="style-fields">
          <Color label={tr("Début")} value={style.from} onChange={(from) => onChange({ ...style, from })} />
          <Color label={tr("Fin")} value={style.to} onChange={(to) => onChange({ ...style, to })} />
          {opacity}
          <Num label={tr("Angle °")} value={style.angleDeg} min={-360} max={360} onCommit={(angleDeg) => onChange({ ...style, angleDeg })} />
          <Blend value={style.blend} modes={modes} onChange={(blend) => onChange({ ...style, blend })} />
        </div>
      );
  }
}

const SIMPLE_NAMES: Record<string, string> = { drop_shadow: "Ombre", outer_glow: "Lueur", stroke: "Contour", color_overlay: "Couleur", gradient_overlay: "Dégradé" };

/** Effets autour et sur le calque. `simple` : l'ombre, la lueur et le contour seulement. */
export function StylePanel({ layer, simple }: { layer: LayerDto; simple?: boolean }) {
  const run = useStore((s) => s.run);
  const modes = useStore((s) => s.snapshot?.blendModes ?? []);
  const set = (styles: StyleDto[]) => void run(() => api.layerSetStyles(layer.id, styles));
  // Le contour d'une forme se règle déjà au-dessus.
  const kinds = STYLE_KINDS.filter(({ kind }) => !simple || kind === "drop_shadow" || kind === "outer_glow" || (kind === "stroke" && !layer.shape));
  return (
    <Block title={tr("Relief")}>
      {kinds.map(({ kind }) => {
        const style = layer.styles.find((s) => s.kind === kind);
        const name = tr(SIMPLE_NAMES[kind] ?? kind);
        return (
          <div key={kind} className="style-row">
            <div className="row between">
              <span>{name}</span>
              <Switch label={name} on={style !== undefined} onChange={(on) => set(toggleStyle(layer.styles, kind, on))} />
            </div>
            {style && <Editor style={style} modes={modes} onChange={(next) => set(replaceStyle(layer.styles, next))} />}
          </div>
        );
      })}
    </Block>
  );
}
