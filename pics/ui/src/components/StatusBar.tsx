import { t as tr } from "../i18n";
import { api, type Tool } from "../api";
import { activeDoc, useStore } from "../store";
import { Tiny } from "./Bits";

const ZOOMS = [0.125, 0.25, 0.5, 1, 2, 4, 8];

const HINTS: Partial<Record<Tool, string>> = {
  move: "Glissez pour déplacer. Les coins agrandissent, la poignée du haut fait tourner.",
  hand: "Molette pour zoomer, glissez pour vous déplacer.",
  zoom: "Cliquez pour grossir, Alt + clic pour réduire.",
  crop: "Réglez le cadre, puis Entrée pour valider.",
  rect_select: "Glissez pour choisir une zone. Maj pour en ajouter, Alt pour en retirer.",
  ellipse_select: "Glissez pour choisir une zone. Maj pour en ajouter, Alt pour en retirer.",
  lasso: "Entourez la zone à main levée.",
  polygon_lasso: "Cliquez point par point, puis Entrée pour fermer.",
  magic_wand: "Cliquez sur une couleur pour choisir la zone autour.",
  spot_heal: "Peignez sur le défaut : il disparaît.",
  mask_hide: "Peignez ce qui doit disparaître.",
  mask_reveal: "Peignez ce qui doit revenir.",
  clone_stamp: "Alt + clic sur l'endroit à copier, puis peignez.",
  heal: "Alt + clic sur un endroit propre, puis peignez sur le défaut.",
  patch: "Choisissez une zone, puis glissez-la vers ce qu'il faut copier.",
  bucket: "Cliquez sur la zone à remplir.",
  gradient: "Tirez un trait, du début à la fin du dégradé.",
  eyedropper: "Cliquez pour prendre une couleur.",
  text: "Cliquez là où doit aller le texte.",
  pen: "Cliquez pour poser des points, glissez pour courber, Entrée pour finir.",
  direct_select: "Glissez un point ou sa poignée. Suppr le retire.",
  artboard: "Glissez pour dessiner un plan de travail.",
  shape_rect: "Glissez pour dessiner. Maj garde les côtés égaux.",
  shape_rounded_rect: "Glissez pour dessiner. Maj garde les côtés égaux.",
  shape_ellipse: "Glissez pour dessiner. Maj garde les côtés égaux.",
  shape_line: "Glissez pour tracer un trait.",
};

/** Sous l'image : quoi faire avec l'outil en main, et le zoom. */
export function StatusBar() {
  const view = useStore((s) => s.snapshot?.view);
  const tool = useStore((s) => s.snapshot?.tool);
  const doc = useStore(activeDoc);
  const cursor = useStore((s) => s.cursor);
  const expert = useStore((s) => s.expert);
  const run = useStore((s) => s.run);
  if (!doc || !view || !tool) return null;
  const { zoom } = view;
  const known = ZOOMS.includes(zoom);
  return (
    <div className="statusbar">
      <span className="status-hint">{tr(HINTS[tool] ?? "Crochets [ et ] : taille du pinceau. Espace : se déplacer.")}</span>
      {expert && cursor?.inside && <span className="nums">{Math.floor(cursor.x)}, {Math.floor(cursor.y)}</span>}
      <span className="nums">{doc.width} × {doc.height}</span>
      <div className="zoom">
        <Tiny icon="minus" label={tr("Zoom arrière")} onClick={() => void run(() => api.zoom(false))} />
        <select aria-label={tr("Zoom")} value={known ? String(zoom) : "custom"} onChange={(e) => e.target.value !== "custom" && void run(() => api.zoomTo(Number(e.target.value)))}>
          {!known && <option value="custom">{Math.round(zoom * 100)} %</option>}
          {ZOOMS.map((p) => <option key={p} value={p}>{p * 100} %</option>)}
        </select>
        <Tiny icon="plus" label={tr("Zoom avant")} onClick={() => void run(() => api.zoom(true))} />
        <Tiny icon="fit" label={tr("Voir toute l'image")} onClick={() => void run(api.fit)} />
      </div>
    </div>
  );
}
