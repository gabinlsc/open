import { t as tr } from "../../i18n";
import { api } from "../../api";
import { applyCrop, toggleTool } from "../../actions";
import { activeDoc, useStore } from "../../store";
import { Block, Tiny } from "../Bits";
import { Slider } from "../Slider";

const RATIOS: { label: string; w: number; h: number }[] = [
  { label: "1:1", w: 1, h: 1 },
  { label: "4:5", w: 4, h: 5 },
  { label: "9:16", w: 9, h: 16 },
  { label: "2:3", w: 2, h: 3 },
  { label: "16:9", w: 16, h: 9 },
  { label: "3:2", w: 3, h: 2 },
  { label: "4:3", w: 4, h: 3 },
];

/** Rectangle aux proportions, dans une case de 26 px. */
const Shape = ({ w, h }: { w: number; h: number }) => {
  const k = 24 / Math.max(w, h);
  return <i className="ratio" style={{ width: w * k, height: h * k }} />;
};

export function CropPanel() {
  const crop = useStore((s) => s.snapshot?.crop);
  const doc = useStore(activeDoc);
  const run = useStore((s) => s.run);
  if (!crop || !doc) return null;
  const same = (r: number | null) => (r === null ? crop.ratio === null : crop.ratio !== null && Math.abs(crop.ratio - r) < 0.001);
  const set = (ratio: number | null) => void run(() => api.cropSet(ratio, crop.angle));
  const original = doc.width / doc.height;
  return (
    <>
      <h2>{tr("Recadrer")}</h2>
      <Block>
        <div className="tiles four">
          <button className={same(null) ? "tile on" : "tile"} aria-pressed={same(null)} onClick={() => set(null)}>
            <i className="ratio free" />
            <span>{tr("Libre")}</span>
          </button>
          <button className={same(original) ? "tile on" : "tile"} aria-pressed={same(original)} onClick={() => set(original)}>
            <Shape w={doc.width} h={doc.height} />
            <span>{tr("Original")}</span>
          </button>
          {RATIOS.filter((r) => Math.abs(r.w / r.h - original) > 0.001).map((r) => (
            <button key={r.label} className={same(r.w / r.h) ? "tile on" : "tile"} aria-pressed={same(r.w / r.h)} onClick={() => set(r.w / r.h)}>
              <Shape w={r.w} h={r.h} />
              <span>{r.label}</span>
            </button>
          ))}
        </div>
      </Block>
      <Block>
        <Slider label={tr("Redresser")} value={crop.angle} min={-45} max={45} step={0.1} unit="°" rest={0} onLive={(v) => run(() => api.cropSet(crop.ratio, v))} onCommit={(v) => run(() => api.cropSet(crop.ratio, v)).then(() => undefined)} />
        <div className="tinies">
          <Tiny icon="rotateLeft" label={tr("Tourner à gauche")} onClick={() => void run(() => api.imageRotate(false))} />
          <Tiny icon="rotateRight" label={tr("Tourner à droite")} onClick={() => void run(() => api.imageRotate(true))} />
          <Tiny icon="flipH" label={tr("Retourner de gauche à droite")} onClick={() => void run(() => api.imageFlip(true))} />
          <Tiny icon="flipV" label={tr("Retourner de haut en bas")} onClick={() => void run(() => api.imageFlip(false))} />
        </div>
      </Block>
      <p className="hint">{Math.round(crop.width)} × {Math.round(crop.height)} px</p>
      <div className="foot">
        <button className="btn secondary" onClick={() => toggleTool("crop")}>{tr("Annuler")}</button>
        <button className="btn" onClick={() => void applyCrop()}>{tr("Recadrer")}</button>
      </div>
    </>
  );
}
