import { t as tr } from "../../i18n";
import { api, type Tool } from "../../api";
import { addImages, runAction } from "../../actions";
import { activeLayer, useStore } from "../../store";
import { Block, Swatches, Tile, Tiny } from "../Bits";
import { EllipseSelectIcon, Icon, LassoIcon, RectSelectIcon, WandIcon } from "../Icons";
import { BrushSize } from "./PaintPanel";
import { Slider } from "../Slider";

const SELECT: { id: Tool; label: string; icon: JSX.Element }[] = [
  { id: "rect_select", label: "Rectangle", icon: <RectSelectIcon /> },
  { id: "ellipse_select", label: "Ovale", icon: <EllipseSelectIcon /> },
  { id: "lasso", label: "Lasso", icon: <LassoIcon /> },
  { id: "magic_wand", label: "Baguette", icon: <WandIcon /> },
];

/** Ce qu'on peut faire de la zone choisie. */
export function SelectionActions() {
  const run = useStore((s) => s.run);
  const color = useStore((s) => s.snapshot?.paintOptions.foreground ?? "#000000");
  return (
    <>
      <div className="list">
        <button onClick={() => void run(api.selectionToMask)}><Icon name="mask" size={18} /> {tr("Garder seulement cette zone")}</button>
        <button onClick={() => void run(api.selectionClear)}><Icon name="trash" size={18} /> {tr("Effacer la zone")}</button>
        <button onClick={() => void run(api.aiInpaint)}><Icon name="heal" size={18} /> {tr("Faire disparaître l'objet")}</button>
        <button onClick={() => void run(() => api.selectionToLayer(false))}><Icon name="duplicate" size={18} /> {tr("Copier sur un calque")}</button>
        <button onClick={() => void run(() => api.selectionFill(color))}><i className="dot" style={{ background: color }} /> {tr("Remplir de couleur")}</button>
        <button onClick={() => void run(api.cropToSelection)}><Icon name="crop" size={18} /> {tr("Recadrer sur la zone")}</button>
      </div>
      <div className="row">
        <button className="btn ghost small" onClick={() => void run(api.selectInvert)}>{tr("Inverser")}</button>
        <button className="btn ghost small" onClick={() => void run(api.selectNone)}>{tr("Désélectionner")}</button>
      </div>
    </>
  );
}

/** Détourer : enlever le fond, corriger à la main, en mettre un autre. */
export function CutoutPanel() {
  const layer = useStore(activeLayer);
  const tool = useStore((s) => s.snapshot?.tool);
  const selected = useStore((s) => s.snapshot?.hasSelection ?? false);
  const options = useStore((s) => s.snapshot?.toolOptions);
  const run = useStore((s) => s.run);
  const busy = useStore((s) => s.busy > 0);
  const pick = (t: Tool) => void run(() => api.setTool(tool === t ? "move" : t));
  return (
    <>
      <button className="btn wide big" disabled={!layer?.paintable || busy} onClick={() => runAction("ai.cutout")}>
        <Icon name="cutout" /> {tr(busy ? "Un instant…" : "Enlever le fond")}
      </button>
      {layer && !layer.paintable && <p className="hint">{tr("Choisissez d'abord une photo dans les calques.")}</p>}

      {layer?.hasMask && (
        <Block title={tr("Corriger à la main")} action={<Tiny icon="trash" label={tr("Remettre le fond")} onClick={() => void run(() => api.maskRemove(layer.id))} />}>
          <div className="tiles two">
            <Tile icon={<Icon name="hide" />} label={tr("Effacer")} on={tool === "mask_hide"} onClick={() => pick("mask_hide")} />
            <Tile icon={<Icon name="reveal" />} label={tr("Faire revenir")} on={tool === "mask_reveal"} onClick={() => pick("mask_reveal")} />
          </div>
          {(tool === "mask_hide" || tool === "mask_reveal") && <BrushSize />}
        </Block>
      )}

      {layer?.hasMask && (
        <Block title={tr("Nouveau fond")}>
          <Swatches label={tr("Couleur du fond")} value={null} onChange={(c) => void run(() => api.backgroundAdd(c))} />
          <button className="btn secondary small start" onClick={() => void addImages(true)}><Icon name="image" size={18} /> {tr("Une autre image…")}</button>
        </Block>
      )}

      <Block title={tr("Choisir une zone")}>
        <div className="tiles four">
          {SELECT.map((s) => <Tile key={s.id} icon={s.icon} label={tr(s.label)} on={tool === s.id} onClick={() => pick(s.id)} />)}
        </div>
        {tool === "magic_wand" && options && (
          <Slider label={tr("Tolérance")} value={options.tolerance} min={0} max={255} rest={32} onCommit={(tolerance) => run(() => api.setToolOptions({ ...options, tolerance })).then(() => undefined)} />
        )}
        {selected ? <SelectionActions /> : <p className="hint">{tr("Entourez une partie de l'image pour l'effacer, la copier ou la remplir.")}</p>}
      </Block>
    </>
  );
}
