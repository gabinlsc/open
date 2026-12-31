import { t as tr } from "../../i18n";
import { api, type PaintOptionsDto, type Tool } from "../../api";
import { runAction } from "../../actions";
import { activeLayer, useStore } from "../../store";
import { Block, Swatches, Tile } from "../Bits";
import { BlurIcon, BrushIcon, BucketIcon, BurnIcon, CloneIcon, DodgeIcon, EraserIcon, GradientIcon, HealIcon, Icon, LiquifyIcon, PencilIcon, SharpenIcon, SmudgeIcon } from "../Icons";
import { Slider } from "../Slider";

const DRAW: { id: Tool; label: string; icon: JSX.Element }[] = [
  { id: "brush", label: "Pinceau", icon: <BrushIcon /> },
  { id: "pencil", label: "Crayon", icon: <PencilIcon /> },
  { id: "eraser", label: "Gomme", icon: <EraserIcon /> },
  { id: "bucket", label: "Remplir", icon: <BucketIcon /> },
  { id: "gradient", label: "Dégradé", icon: <GradientIcon /> },
  { id: "eyedropper", label: "Pipette", icon: <Icon name="eyedropper" /> },
];
const TOUCH: { id: Tool; label: string; icon: JSX.Element }[] = [
  { id: "clone_stamp", label: "Copier", icon: <CloneIcon /> },
  { id: "heal", label: "Réparer", icon: <HealIcon /> },
  { id: "blur", label: "Flouter", icon: <BlurIcon /> },
  { id: "sharpen", label: "Préciser", icon: <SharpenIcon /> },
  { id: "smudge", label: "Étaler", icon: <SmudgeIcon /> },
  { id: "dodge", label: "Éclaircir", icon: <DodgeIcon /> },
  { id: "burn", label: "Assombrir", icon: <BurnIcon /> },
  { id: "liquify", label: "Déformer", icon: <LiquifyIcon /> },
];
const HINTS: Partial<Record<Tool, string>> = {
  clone_stamp: "Alt + clic sur l'endroit à copier, puis peignez.",
  heal: "Alt + clic sur un endroit propre, puis peignez sur le défaut.",
  gradient: "Tirez un trait sur l'image, du début à la fin du dégradé.",
  bucket: "Cliquez sur la zone à remplir.",
  eyedropper: "Cliquez sur l'image pour prendre sa couleur.",
  liquify: "Poussez l'image comme de la pâte.",
};
const SIZED: Tool[] = ["brush", "pencil", "eraser", "clone_stamp", "heal", "spot_heal", "blur", "sharpen", "smudge", "dodge", "burn", "liquify", "mask_hide", "mask_reveal", "sponge"];
const COLORED: Tool[] = ["brush", "pencil", "bucket", "gradient", "eyedropper"];

export function usePaint() {
  const options = useStore((s) => s.snapshot?.paintOptions);
  const run = useStore((s) => s.run);
  const set = (patch: Partial<PaintOptionsDto>) => {
    // On relit l'état : deux réglages changés coup sur coup ne doivent pas s'effacer l'un l'autre.
    const now = useStore.getState().snapshot?.paintOptions;
    return now ? run(() => api.setPaintOptions({ ...now, ...patch })) : Promise.resolve(false);
  };
  return { options, set };
}

/** Taille et douceur du pinceau. */
export function BrushSize({ soft = true }: { soft?: boolean }) {
  const { options: o, set } = usePaint();
  if (!o) return null;
  return (
    <>
      <Slider label={tr("Taille")} value={o.size} min={1} max={1000} curve={2.6} unit=" px" rest={40} onLive={(size) => set({ size })} onCommit={(size) => set({ size })} />
      {soft && <Slider label={tr("Douceur du bord")} value={(1 - o.hardness) * 100} min={0} max={100} unit=" %" rest={20} onLive={(v) => set({ hardness: 1 - v / 100 })} onCommit={(v) => set({ hardness: 1 - v / 100 })} />}
    </>
  );
}

export function PaintPanel() {
  const tool = useStore((s) => s.snapshot?.tool);
  const run = useStore((s) => s.run);
  const layer = useStore(activeLayer);
  const { options: o, set } = usePaint();
  if (!tool || !o) return null;
  const tiles = (list: typeof DRAW) => list.map((t) => <Tile key={t.id} icon={t.icon} label={tr(t.label)} on={tool === t.id} onClick={() => void run(() => api.setTool(t.id))} />);
  const hint = HINTS[tool];
  if (layer && !layer.paintable && !layer.isGroup)
    return (
      <>
        <p className="hint">{tr("On ne peint pas directement sur un texte, une forme ou un réglage.")}</p>
        <button className="btn wide" onClick={() => runAction("layer.new")}>{tr("Peindre sur un nouveau calque")}</button>
      </>
    );
  return (
    <>
      <div className="tiles three">{tiles(DRAW)}</div>
      {COLORED.includes(tool) && (
        <Block title={tr("Couleur")}>
          <Swatches label={tr("Couleur")} value={o.foreground} onChange={(foreground) => void set({ foreground })} />
        </Block>
      )}
      {tool === "gradient" && (
        <Block title={tr(o.gradientToTransparent ? "Vers le transparent" : "Vers la couleur")}>
          <Swatches label={tr("Couleur d'arrivée")} value={o.gradientToTransparent ? null : o.background} onChange={(background) => void set({ background, gradientToTransparent: false })} />
          <label className="check"><input type="checkbox" checked={o.gradientToTransparent} onChange={(e) => void set({ gradientToTransparent: e.target.checked })} /> {tr("Finir en transparent")}</label>
        </Block>
      )}
      {(SIZED.includes(tool) || COLORED.includes(tool)) && tool !== "eyedropper" && (
        <Block>
          {SIZED.includes(tool) && <BrushSize soft={tool !== "pencil"} />}
          <Slider label={tr("Force")} value={o.opacity * 100} min={1} max={100} unit=" %" rest={100} onCommit={(v) => set({ opacity: v / 100 })} />
        </Block>
      )}
      {hint && <p className="hint">{tr(hint)}</p>}
      <Block title={tr("Retoucher au pinceau")}>
        <div className="tiles four">{tiles(TOUCH)}</div>
      </Block>
    </>
  );
}
