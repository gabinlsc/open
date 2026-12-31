import { t as tr } from "../../i18n";
import { api, type AlignTo, type FrameDto, type Tool } from "../../api";
import { addImages } from "../../actions";
import { activeLayer, useStore } from "../../store";
import { Block, Tile, Tiny } from "../Bits";
import { EllipseIcon, Icon, LineIcon, RectIcon, RoundedRectIcon, type IconName } from "../Icons";
import { StylePanel } from "../StylePanel";
import { ShapePanel, TextEditor } from "../VectorPanel";
import { Slider } from "../Slider";

const SHAPES: { id: Tool; label: string; icon: JSX.Element }[] = [
  { id: "shape_rect", label: "Rectangle", icon: <RectIcon /> },
  { id: "shape_rounded_rect", label: "Arrondi", icon: <RoundedRectIcon /> },
  { id: "shape_ellipse", label: "Rond", icon: <EllipseIcon /> },
  { id: "shape_line", label: "Trait", icon: <LineIcon /> },
];

const ALIGN: { to: AlignTo; icon: IconName; label: string }[] = [
  { to: "left", icon: "alignLeft", label: "Coller à gauche" },
  { to: "center_x", icon: "alignCenterX", label: "Centrer en largeur" },
  { to: "right", icon: "alignRight", label: "Coller à droite" },
  { to: "top", icon: "alignTop", label: "Coller en haut" },
  { to: "center_y", icon: "alignCenterY", label: "Centrer en hauteur" },
  { to: "bottom", icon: "alignBottom", label: "Coller en bas" },
  { to: "fit", icon: "contain", label: "Tenir dans l'image" },
  { to: "fill", icon: "fill", label: "Couvrir l'image" },
  { to: "flip_h", icon: "flipH", label: "Retourner de gauche à droite" },
  { to: "flip_v", icon: "flipV", label: "Retourner de haut en bas" },
];

/** Placer le calque choisi : boutons d'alignement, rotation et, en mode Expert, position et taille exactes. */
export function PlaceBlock({ exact }: { exact?: boolean }) {
  const frame = useStore((s) => s.snapshot?.frame);
  const run = useStore((s) => s.run);
  if (!frame) return null;
  const set = (patch: Partial<FrameDto>) => run(() => api.layerSetFrame({ ...frame, ...patch }));
  const field = (key: "x" | "y" | "width" | "height", label: string) => (
    <label className="num">
      <span>{label}</span>
      <input
        key={`${key}-${frame[key]}`}
        inputMode="decimal"
        defaultValue={Math.round(frame[key] * 10) / 10}
        onKeyDown={(e) => e.key === "Enter" && e.currentTarget.blur()}
        onBlur={(e) => {
          const v = Number(e.target.value.replace(",", "."));
          if (Number.isFinite(v) && Math.abs(v - frame[key]) > 0.05) void set({ [key]: v });
        }}
      />
    </label>
  );
  return (
    <Block title={tr("Placer")}>
      <div className="tinies five">
        {ALIGN.map((a) => <Tiny key={a.to} icon={a.icon} label={tr(a.label)} onClick={() => void run(() => api.layerAlign(a.to))} />)}
      </div>
      <Slider label={tr("Tourner")} value={frame.rotation} min={-180} max={180} step={0.1} unit="°" rest={0} onCommit={(rotation) => set({ rotation }).then(() => undefined)} />
      {exact && (
        <div className="grid4">
          {field("x", "X")}
          {field("y", "Y")}
          {field("width", tr("Largeur"))}
          {field("height", tr("Hauteur"))}
        </div>
      )}
    </Block>
  );
}

/** Texte et formes : on ajoute d'un clic, on règle ce qui est choisi. */
export function TextPanel() {
  const layer = useStore(activeLayer);
  const run = useStore((s) => s.run);
  const askText = useStore((s) => s.askText);
  const addText = async () => {
    if (await run(() => api.textInsert(tr("Votre texte")))) askText();
  };
  return (
    <>
      <div className="tiles two">
        <Tile icon={<Icon name="text" />} label={tr("Ajouter un texte")} onClick={() => void addText()} />
        <Tile icon={<Icon name="image" />} label={tr("Ajouter une image")} onClick={() => void addImages()} />
      </div>
      <div className="tiles four">
        {SHAPES.map((s) => <Tile key={s.id} icon={s.icon} label={tr(s.label)} onClick={() => void run(() => api.shapeInsert(s.id))} />)}
      </div>
      {layer?.text && <TextEditor layer={layer} text={layer.text} />}
      {layer?.shape && <ShapePanel layer={layer} shape={layer.shape} />}
      {layer && !layer.adjustment && !layer.isGroup && (layer.text || layer.shape || layer.placed) && <StylePanel layer={layer} simple />}
      <PlaceBlock />
    </>
  );
}
