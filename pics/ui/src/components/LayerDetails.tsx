import { t as tr } from "../i18n";
import { api, type LayerDto, type LayerPropsDto } from "../api";
import { useStore } from "../store";
import { AdjustmentPanel } from "./AdjustmentPanel";
import { Block, Tiny } from "./Bits";
import { propsOf } from "./LayerPanel";
import { Slider } from "./Slider";
import { StylePanel } from "./StylePanel";
import { ShapePanel, TextEditor } from "./VectorPanel";

/** Mode Expert : tout ce qui se règle sur le calque choisi. */
export function LayerDetails({ layer }: { layer: LayerDto }) {
  const run = useStore((s) => s.run);
  const patch = (p: Partial<LayerPropsDto>) => void run(() => api.layerSetProps(layer.id, propsOf(layer, p)));
  const lock = (key: "pixels" | "position" | "all", label: string) => (
    <label className="check">
      <input type="checkbox" checked={layer.locks[key]} onChange={(e) => patch({ locks: { ...layer.locks, [key]: e.target.checked } })} /> {label}
    </label>
  );
  return (
    <>
      {layer.adjustment && <AdjustmentPanel layer={layer} adj={layer.adjustment} />}
      {layer.text && <TextEditor layer={layer} text={layer.text} />}
      {layer.shape && <ShapePanel layer={layer} shape={layer.shape} />}
      <Block title={tr("Masque")} action={layer.hasMask ? <Tiny icon="trash" label={tr("Supprimer le masque")} onClick={() => void run(() => api.maskRemove(layer.id))} /> : undefined}>
        {layer.hasMask ? (
          <label className="check">
            <input type="checkbox" checked={layer.maskEnabled} onChange={(e) => void run(() => api.maskSetEnabled(layer.id, e.target.checked))} /> {tr("Masque actif")}
          </label>
        ) : (
          <div className="row">
            <button className="btn small secondary" onClick={() => void run(() => api.maskAdd(layer.id, true))}>{tr("Tout montrer")}</button>
            <button className="btn small secondary" onClick={() => void run(() => api.maskAdd(layer.id, false))}>{tr("Tout cacher")}</button>
          </div>
        )}
      </Block>
      <Block title={tr("Calque")}>
        {!layer.adjustment && <Slider label={tr("Remplissage")} value={layer.fill * 100} min={0} max={100} unit=" %" rest={100} onCommit={(v) => patch({ fill: v / 100 })} />}
        <div className="checks-row">
          {lock("pixels", tr("Verrouiller les pixels"))}
          {lock("position", tr("Verrouiller la position"))}
          {lock("all", tr("Tout verrouiller"))}
          <label className="check"><input type="checkbox" checked={layer.clipToBelow} onChange={(e) => patch({ clipToBelow: e.target.checked })} /> {tr("Limiter au calque du dessous")}</label>
          {layer.isGroup && (
            <label className="check"><input type="checkbox" checked={!layer.isolated} onChange={(e) => patch({ isolated: !e.target.checked })} /> {tr("Traverser (ne pas isoler le groupe)")}</label>
          )}
        </div>
      </Block>
      {!layer.adjustment && !layer.isGroup && <StylePanel layer={layer} />}
    </>
  );
}
