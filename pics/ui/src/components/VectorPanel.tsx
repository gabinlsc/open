import { t as tr, tm } from "../i18n";
import { save } from "@tauri-apps/plugin-dialog";
import { useEffect, useRef, useState } from "react";
import { api, type LayerDto, type ShapeDto, type TextDto } from "../api";
import { live } from "../live";
import { activeDoc, errorText, useStore } from "../store";
import { Block, Swatches, Switch, Tiny } from "./Bits";
import { Icon, type IconName } from "./Icons";
import { Slider } from "./Slider";

let fontCache: string[] | null = null;

function useFonts(): string[] {
  const [fonts, setFonts] = useState<string[]>(fontCache ?? []);
  useEffect(() => {
    if (fontCache) return;
    void api.fonts().then((f) => {
      fontCache = f;
      setFonts(f);
    }).catch(() => undefined);
  }, []);
  return fonts;
}

/** Choix d'une police : chaque nom est écrit dans sa police. */
function FontPicker({ value, onPick }: { value: string; onPick: (font: string) => void }) {
  const fonts = useFonts();
  const [open, setOpen] = useState(false);
  const [query, setQuery] = useState("");
  const list = useRef<HTMLUListElement>(null);
  useEffect(() => {
    if (open) list.current?.querySelector("[aria-selected=true]")?.scrollIntoView({ block: "center" });
  }, [open]);
  const q = query.trim().toLowerCase();
  const found = fonts.filter((f) => f.toLowerCase().includes(q));
  return (
    <div className="font">
      <button className="font-now" aria-expanded={open} aria-label={tr("Police")} style={{ fontFamily: value ? `"${value}"` : undefined }} onClick={() => setOpen(!open)}>
        <span>{value || tr("Police par défaut")}</span>
        <Icon name="chevron" size={18} />
      </button>
      {open && (
        <div className="font-list" onKeyDown={(e) => e.key === "Escape" && (e.stopPropagation(), setOpen(false))}>
          <input autoFocus value={query} placeholder={tr("Chercher une police")} aria-label={tr("Chercher une police")} onChange={(e) => setQuery(e.target.value)} onKeyDown={(e) => e.key === "Enter" && found[0] && onPick(found[0])} />
          <ul ref={list} role="listbox" aria-label={tr("Polices")}>
            {found.map((f) => (
              <li key={f}>
                <button role="option" aria-selected={f === value} style={{ fontFamily: `"${f}"` }} onClick={() => onPick(f)}>{f}</button>
              </li>
            ))}
          </ul>
        </div>
      )}
    </div>
  );
}

const ALIGNS: { id: TextDto["align"]; icon: IconName; label: string }[] = [
  { id: "left", icon: "textLeft", label: "À gauche" },
  { id: "center", icon: "textCenter", label: "Centré" },
  { id: "right", icon: "textRight", label: "À droite" },
  { id: "justify", icon: "textJustify", label: "Justifié" },
];

/** Édition d'un calque de texte : on le voit s'écrire sur l'image, et tout ce qu'on tape d'un trait s'annule d'un coup. */
export function TextEditor({ layer, text }: { layer: LayerDto; text: TextDto }) {
  const run = useStore((s) => s.run);
  const expert = useStore((s) => s.expert);
  const docWidth = useStore((s) => activeDoc(s)?.width ?? 1000);
  const docHeight = useStore((s) => activeDoc(s)?.height ?? 1000);
  const asked = useStore((s) => s.editText);
  const [draft, setDraft] = useState<string | null>(null);
  const area = useRef<HTMLTextAreaElement>(null);

  // « Ajouter un texte » ou double-clic sur l'image : on écrit tout de suite.
  const handled = useRef(useStore.getState().editText - (freshRequest() ? 1 : 0));
  useEffect(() => {
    if (asked === handled.current) return;
    handled.current = asked;
    area.current?.focus();
    area.current?.select();
  }, [asked]);

  /** Relit le calque : deux réglages coup sur coup ne s'effacent pas l'un l'autre. */
  const next = (patch: Partial<TextDto>): TextDto => ({ ...(useStore.getState().snapshot?.layers.find((l) => l.id === layer.id)?.text ?? text), ...patch });
  const preview = (patch: Partial<TextDto>) => run(() => api.textPreview(layer.id, next(patch)));
  const set = (patch: Partial<TextDto>) => run(() => api.textSet(layer.id, next(patch)));
  const settle = async (patch: Partial<TextDto>) => {
    await preview(patch);
    await run(api.adjustCommit);
  };
  const big = Math.max(200, Math.round(docHeight / 2));
  return (
    <Block title={tr("Texte")}>
      <textarea
        ref={area}
        rows={3}
        aria-label={tr("Texte")}
        value={draft ?? text.text}
        onChange={(e) => {
          const value = e.target.value;
          setDraft(value);
          void live.push(() => preview({ text: value }));
        }}
        onBlur={() => {
          setDraft(null);
          void live.settled().then(() => run(api.adjustCommit));
        }}
        onKeyDown={(e) => {
          if (e.key === "Escape" || (e.key === "Enter" && e.ctrlKey)) {
            e.stopPropagation();
            e.currentTarget.blur();
          }
        }}
      />
      <FontPicker value={text.font} onPick={(font) => void set({ font })} />
      <div className="row between">
        <div className="tinies">
          <Tiny icon="bold" label={tr("Gras")} on={text.bold} onClick={() => void set({ bold: !text.bold })} />
          <Tiny icon="italic" label={tr("Italique")} on={text.italic} onClick={() => void set({ italic: !text.italic })} />
        </div>
        <div className="tinies">
          {ALIGNS.map((a) => <Tiny key={a.id} icon={a.icon} label={tr(a.label)} on={text.align === a.id} onClick={() => void set({ align: a.id })} />)}
        </div>
      </div>
      <Swatches label={tr("Couleur du texte")} value={text.color} onChange={(color) => void set({ color })} />
      <Slider label={tr("Taille")} value={text.size} min={4} max={Math.max(big, text.size)} curve={2} unit=" px" rest={Math.min(big, 32)} onLive={(size) => preview({ size })} onCommit={(size) => settle({ size })} />
      <Slider label={tr("Interligne")} value={text.lineHeight} min={0.5} max={3} step={0.05} rest={1.25} onLive={(lineHeight) => preview({ lineHeight })} onCommit={(lineHeight) => settle({ lineHeight })} />
      <label className="check">
        <input type="checkbox" checked={text.boxWidth !== null} onChange={(e) => void set({ boxWidth: e.target.checked ? Math.round(docWidth * 0.8) : null })} /> {tr("Aller à la ligne tout seul")}
      </label>
      {text.boxWidth !== null && <Slider label={tr("Largeur du bloc")} value={text.boxWidth} min={20} max={Math.max(docWidth, text.boxWidth)} unit=" px" rest={docWidth} onLive={(boxWidth) => preview({ boxWidth })} onCommit={(boxWidth) => settle({ boxWidth })} />}
      {expert && <TextPath layer={layer} text={text} />}
    </Block>
  );
}

let lastAsked = 0;
/** Vrai une seule fois par demande : le panneau peut n'apparaître qu'après elle. */
function freshRequest(): boolean {
  const now = useStore.getState().editText;
  const fresh = now !== lastAsked;
  lastAsked = now;
  return fresh;
}

function TextPath({ layer, text }: { layer: LayerDto; text: TextDto }) {
  const run = useStore((s) => s.run);
  const layers = useStore((s) => s.snapshot?.layers ?? []);
  const shapes = layers.filter((l) => l.shape);
  if (shapes.length === 0 && !text.hasPath) return null;
  return (
    <label className="field-line">
      <span>{tr("Suivre une forme")}</span>
      <select value={text.hasPath ? "path" : ""} onChange={(e) => void run(() => api.textSetPath(layer.id, e.target.value === "" ? null : Number(e.target.value)))}>
        <option value="">{tr("Aucune")}</option>
        {text.hasPath && <option value="path" disabled>{tr("Tracé actuel")}</option>}
        {shapes.map((s) => <option key={s.id} value={s.id}>{tm(s.name)}</option>)}
      </select>
    </label>
  );
}

/** Édition d'une forme vectorielle : remplissage, contour et, en mode Expert, combinaisons et SVG. */
export function ShapePanel({ layer, shape }: { layer: LayerDto; shape: ShapeDto }) {
  const run = useStore((s) => s.run);
  const expert = useStore((s) => s.expert);
  const layers = useStore((s) => s.snapshot?.layers ?? []);
  const [other, setOther] = useState<number | null>(null);
  const set = (patch: Partial<ShapeDto>) => run(() => api.shapeSetStyle(layer.id, { ...shape, ...patch }));
  const others = layers.filter((l) => l.shape && l.id !== layer.id);
  const { fill, stroke } = shape;
  const exportSvg = async () => {
    const path = await save({ defaultPath: `${layer.name}.svg`, filters: [{ name: "SVG", extensions: ["svg"] }] });
    if (!path) return;
    try {
      await api.shapeExportSvg(layer.id, path);
      useStore.getState().notify({ kind: "info", text: `${tr("Exporté :")} ${path}` });
    } catch (e) {
      useStore.getState().notify({ kind: "error", text: errorText(e) });
    }
  };
  return (
    <>
      <Block title={tr("Remplissage")} action={<Switch label={tr("Remplissage")} on={fill !== null} onChange={(on) => void set({ fill: on ? { color: "#ffc93c", opacity: 1 } : null })} />}>
        {fill && (
          <>
            <Swatches label={tr("Couleur de remplissage")} value={fill.color} onChange={(color) => void set({ fill: { ...fill, color } })} />
            {expert && <Slider label={tr("Opacité")} value={fill.opacity * 100} min={0} max={100} unit=" %" rest={100} onCommit={(v) => set({ fill: { ...fill, opacity: v / 100 } })} />}
          </>
        )}
      </Block>
      <Block title={tr("Contour")} action={<Switch label={tr("Contour")} on={stroke !== null} onChange={(on) => void set({ stroke: on ? { color: "#5e2370", opacity: 1, width: 8, roundCaps: true } : null })} />}>
        {stroke && (
          <>
            <Swatches label={tr("Couleur du contour")} value={stroke.color} onChange={(color) => void set({ stroke: { ...stroke, color } })} />
            <Slider label={tr("Épaisseur")} value={stroke.width} min={1} max={Math.max(200, stroke.width)} curve={2} unit=" px" rest={8} onCommit={(width) => set({ stroke: { ...stroke, width } })} />
            {expert && <label className="check"><input type="checkbox" checked={stroke.roundCaps} onChange={(e) => void set({ stroke: { ...stroke, roundCaps: e.target.checked } })} /> {tr("Bouts ronds")}</label>}
          </>
        )}
      </Block>
      {expert && (
        <Block title={tr("Forme")}>
          <label className="check"><input type="checkbox" checked={shape.evenOdd} onChange={(e) => void set({ evenOdd: e.target.checked })} /> {tr("Règle pair-impair (trous)")}</label>
          {others.length > 0 && (
            <>
              <label className="field-line">
                <span>{tr("Combiner avec")}</span>
                <select value={other ?? ""} onChange={(e) => setOther(e.target.value === "" ? null : Number(e.target.value))}>
                  <option value="">{tr("Choisir…")}</option>
                  {others.map((l) => <option key={l.id} value={l.id}>{tm(l.name)}</option>)}
                </select>
              </label>
              <div className="row wrap">
                {([["union", "Réunir"], ["intersect", "Croiser"], ["subtract", "Découper"], ["xor", "Exclure"]] as const).map(([op, label]) => (
                  <button key={op} className="btn small secondary" disabled={other === null} onClick={() => other !== null && void run(() => api.shapeBoolean(layer.id, other, op))}>{tr(label)}</button>
                ))}
              </div>
            </>
          )}
          <div className="row wrap">
            <button className="btn small secondary" onClick={() => void run(() => api.shapeToSelection(layer.id))}>{tr("En faire une sélection")}</button>
            <button className="btn small secondary" onClick={() => void exportSvg()}>{tr("Exporter en SVG…")}</button>
          </div>
        </Block>
      )}
    </>
  );
}
