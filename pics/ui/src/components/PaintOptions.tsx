import { t as tr } from "../i18n";
import type { PaintOptionsDto, Tool } from "../api";
import { useStore } from "../store";
import { Block, ColorInput, Swatches, Tiny } from "./Bits";
import { usePaint } from "./panels/PaintPanel";
import { Slider } from "./Slider";

const BRUSH_TOOLS: Tool[] = ["brush", "pencil", "eraser", "clone_stamp", "heal", "blur", "sharpen", "smudge", "dodge", "burn", "sponge", "spot_heal", "liquify", "mask_hide", "mask_reveal"];
const OPACITY_TOOLS: Tool[] = [...BRUSH_TOOLS, "gradient", "bucket"];
const COLOR_TOOLS: Tool[] = ["brush", "pencil", "bucket", "gradient", "eyedropper", "text", "pen", "shape_rect", "shape_rounded_rect", "shape_ellipse", "shape_line"];

function Choice<T extends string>({ label, value, options, onChange }: { label: string; value: T; options: [T, string][]; onChange: (v: T) => void }) {
  return (
    <label className="field-line">
      <span>{label}</span>
      <select value={value} onChange={(e) => onChange(e.target.value as T)}>
        {options.map(([id, name]) => <option key={id} value={id}>{tr(name)}</option>)}
      </select>
    </label>
  );
}

/** Mode Expert : couleurs et tous les réglages des outils de peinture et de retouche. */
export function PaintOptions() {
  const tool = useStore((s) => s.snapshot?.tool);
  const { options: o, set } = usePaint();
  if (!tool || !o || (!OPACITY_TOOLS.includes(tool) && !COLOR_TOOLS.includes(tool))) return null;
  const brush = BRUSH_TOOLS.includes(tool);
  const colors = COLOR_TOOLS.includes(tool);
  const percent = (label: string, key: "hardness" | "opacity" | "flow" | "spacing" | "smoothing", rest: number, min = 0) => (
    <Slider label={label} value={o[key] * 100} min={min} max={100} unit=" %" rest={rest} onCommit={(v) => set({ [key]: v / 100 })} />
  );
  return (
    <>
      {colors && (
        <Block title={tr("Couleur")}>
          <div className="row">
            <ColorInput label={tr("Premier plan")} value={o.foreground} onChange={(foreground) => void set({ foreground })} />
            <Tiny icon="swap" label={tr("Permuter les couleurs")} onClick={() => void set({ foreground: o.background, background: o.foreground })} />
            <ColorInput label={tr("Arrière-plan")} value={o.background} onChange={(background) => void set({ background })} />
          </div>
          <Swatches label={tr("Couleur")} value={o.foreground} onChange={(foreground) => void set({ foreground })} />
        </Block>
      )}
      {OPACITY_TOOLS.includes(tool) && (
        <Block title={tr("Pinceau")}>
          {brush && <Slider label={tr("Taille")} value={o.size} min={1} max={2000} curve={2.6} unit=" px" rest={40} onLive={(size) => set({ size })} onCommit={(size) => set({ size })} />}
          {brush && tool !== "pencil" && percent(tr("Dureté"), "hardness", 80)}
          {percent(tr("Opacité"), "opacity", 100)}
          {brush && percent(tr("Flux"), "flow", 100)}
          {brush && percent(tr("Espacement"), "spacing", 15, 2)}
          {brush && percent(tr("Lissage"), "smoothing", 0)}
          {brush && (
            <>
              <label className="check"><input type="checkbox" checked={o.sizeFromPressure} onChange={(e) => void set({ sizeFromPressure: e.target.checked })} /> {tr("Taille selon la pression")}</label>
              <label className="check"><input type="checkbox" checked={o.opacityFromPressure} onChange={(e) => void set({ opacityFromPressure: e.target.checked })} /> {tr("Opacité selon la pression")}</label>
            </>
          )}
          {tool === "gradient" && (
            <>
              <Choice<PaintOptionsDto["gradient"]> label={tr("Forme")} value={o.gradient} options={[["linear", "Linéaire"], ["radial", "Radial"], ["angular", "Angulaire"], ["reflected", "Réfléchi"], ["diamond", "Losange"]]} onChange={(gradient) => void set({ gradient })} />
              <label className="check"><input type="checkbox" checked={o.gradientToTransparent} onChange={(e) => void set({ gradientToTransparent: e.target.checked })} /> {tr("Finir en transparent")}</label>
            </>
          )}
          {(tool === "dodge" || tool === "burn") && <Choice<PaintOptionsDto["tonalRange"]> label={tr("Tons")} value={o.tonalRange} options={[["shadows", "Ombres"], ["midtones", "Tons moyens"], ["highlights", "Hautes lumières"]]} onChange={(tonalRange) => void set({ tonalRange })} />}
          {tool === "liquify" && <Choice<PaintOptionsDto["liquifyMode"]> label={tr("Mode")} value={o.liquifyMode} options={[["push", "Pousser"], ["bloat", "Gonfler"], ["pucker", "Pincer"], ["twirl", "Tourbillon"], ["reconstruct", "Reconstruire"]]} onChange={(liquifyMode) => void set({ liquifyMode })} />}
          {tool === "sponge" && <label className="check"><input type="checkbox" checked={o.saturate} onChange={(e) => void set({ saturate: e.target.checked })} /> {tr("Saturer (sinon désaturer)")}</label>}
        </Block>
      )}
    </>
  );
}
