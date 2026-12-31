import { open, save } from "@tauri-apps/plugin-dialog";
import { api, type OpenResult, type Tool } from "./api";
import { activeDoc, activeLayer as layerOf, errorText, useStore, type Space } from "./store";

export interface ActionDef {
  label: string;
  run: () => void | Promise<void>;
  enabled?: () => boolean;
}

const IMAGE_FILTERS = [
  { name: "Images et documents OpenPics", extensions: ["ocv", "png", "jpg", "jpeg", "webp", "tif", "tiff", "bmp", "gif", "heic", "heif", "hif", "svg"] },
  { name: "Tous les fichiers", extensions: ["*"] },
];

const st = () => useStore.getState();
const hasDoc = () => activeDoc(st()) !== null;
const hasSelection = () => st().snapshot?.hasSelection ?? false;

/** Ouvre des fichiers par chemin ; les échecs sont regroupés dans une seule notification. */
export async function openPaths(paths: string[]): Promise<void> {
  if (paths.length === 0) return;
  // Une photo se retouche d'abord. (Refermé, l'espace d'avant n'a plus de sens.)
  st().setSpace("retouch");
  await take(() => api.docOpen(paths));
}

/** Affiche le résultat d'une ouverture ou d'un collage ; les échecs sont regroupés dans une seule notification. */
async function take(task: () => Promise<OpenResult>): Promise<boolean> {
  let failures: string[] = [];
  const ok = await st().run(async () => {
    const result = await task();
    failures = result.failures;
    return result.snapshot;
  });
  if (failures.length > 0) st().notify({ kind: "error", text: failures.join("\n") });
  return ok;
}

/** Page vide : on y ajoute d'abord du texte, des formes, des images. */
export async function newPage(name: string | null, width: number, height: number): Promise<boolean> {
  st().setSpace("text");
  return st().run(() => api.docNew(name, width, height));
}

/** Comme `take`, pour ce qui arrive dans l'image : on va là où ça se déplace et s'agrandit. */
async function place(task: () => Promise<OpenResult>): Promise<boolean> {
  const before = [st().snapshot?.activeId, st().snapshot?.activeLayerId].join();
  const ok = await take(task);
  if (ok && !st().expert && [st().snapshot?.activeId, st().snapshot?.activeLayerId].join() !== before) goTo("text");
  return ok;
}

/** Fichiers lâchés sur la fenêtre : dans l'image ouverte s'il y en a une, sinon chacun dans son onglet. */
export async function dropPaths(paths: string[]): Promise<void> {
  if (paths.length === 0) return;
  if (hasDoc() && !paths.some((p) => /\.ocv$/i.test(p))) await place(() => api.placeFiles(paths));
  else await openPaths(paths);
}

/** Outil d'attente. Hors de « Texte et formes », glisser déplace la vue : on ne décale pas sa photo sans le vouloir. */
export function restTool(space: Space = st().space): Tool {
  if (st().expert) return "move";
  return space === "paint" ? "brush" : space === "text" ? "move" : "hand";
}
/** Prend un outil, ou le repose s'il est déjà en main. */
export function toggleTool(tool: Tool): void {
  void st().run(() => api.setTool(st().snapshot?.tool === tool ? restTool() : tool));
}

/** Change d'espace de travail ; l'outil en main suit. */
export function goTo(space: Space): void {
  const s = st();
  s.setSpace(space);
  // Une erreur d'un autre espace n'a plus rien à dire ici.
  if (s.notice?.kind === "error") s.notify(null);
  if (!hasDoc()) return;
  if (s.filter) void cancelFilter();
  const tool = restTool(space);
  if (s.snapshot?.tool !== tool) void s.run(() => api.setTool(tool)).then(() => st().setSpace(space));
}

export async function applyCrop(): Promise<void> {
  if (await st().run(api.cropApply)) await st().run(() => api.setTool(restTool()));
}

/** Choisit des images et les pose en calques. `behind` : sous le calque choisi, en couvrant toute l'image (un fond). */
export async function addImages(behind = false): Promise<void> {
  const picked = await open({ multiple: !behind, filters: IMAGE_FILTERS });
  if (!picked) return;
  const under = layerOf(st());
  if (!(await (behind ? take : place)(() => api.placeFiles(Array.isArray(picked) ? picked : [picked]))) || !behind || !under) return;
  const added = layerOf(st());
  if (!added || added.id === under.id) return;
  await st().run(() => api.layerAlign("fill"));
  await st().run(() => api.layerDrop(added.id, under.id, "below"));
}

const setTool = (tool: Tool) => () => void st().run(() => api.setTool(tool));

async function saveAs(): Promise<void> {
  const doc = activeDoc(st());
  if (!doc) return;
  const path = await save({ defaultPath: `${doc.name}.ocv`, filters: [{ name: "Document OpenPics", extensions: ["ocv"] }] });
  if (path) await st().run(() => api.docSave(path));
}

async function saveCurrent(): Promise<void> {
  const doc = activeDoc(st());
  if (!doc) return;
  // Sans chemin connu, le cœur répond `needs_path` : on bascule alors sur « Enregistrer sous ».
  try {
    st().apply(await api.docSave(null));
  } catch (e) {
    if (e instanceof Error && "code" in e && (e as { code: string }).code === "needs_path") await saveAs();
    else st().notify({ kind: "error", text: errorText(e) });
  }
}

/** Démarre l'aperçu d'un filtre avec ses valeurs par défaut. */
export async function startFilter(id: string): Promise<void> {
  const info = st().snapshot?.filters.find((f) => f.id === id);
  if (!info) return;
  if (st().filter) await cancelFilter();
  const values = info.params.map((p) => p.value);
  st().setFilter({ id, values });
  if (!(await st().run(() => api.filterPreview(id, values)))) st().setFilter(null);
}

export async function cancelFilter(): Promise<void> {
  st().setFilter(null);
  await st().run(api.filterCancel);
}

export async function commitFilter(): Promise<void> {
  st().setFilter(null);
  await st().run(api.filterCommit);
}

export function requestClose(id: number): void {
  const doc = st().snapshot?.docs.find((d) => d.id === id);
  if (!doc) return;
  if (doc.dirty) st().setDialog({ kind: "confirmClose", id, name: doc.name });
  else void st().run(() => api.docClose(id));
}

function cycleTab(step: number): void {
  const snap = st().snapshot;
  if (!snap || snap.docs.length < 2) return;
  const idx = snap.docs.findIndex((d) => d.id === snap.activeId);
  const next = snap.docs[(idx + step + snap.docs.length) % snap.docs.length];
  if (next) void st().run(() => api.docActivate(next.id));
}

const activeLayer = () => layerOf(st());
/** Une commande sur le calque choisi. */
const onLayer = (f: (id: number) => ReturnType<typeof api.undo>) => () => {
  const l = activeLayer();
  if (l) void st().run(() => f(l.id));
};
/** Change la taille du pinceau d'un cran, d'au moins un pixel. */
function brush(factor: number): void {
  const o = st().snapshot?.paintOptions;
  if (!o) return;
  const size = Math.max(1, Math.min(2000, factor < 1 ? Math.min(o.size - 1, Math.round(o.size * factor)) : Math.max(o.size + 1, Math.round(o.size * factor))));
  void st().run(() => api.setPaintOptions({ ...o, size }));
}
const canAddMask = () => activeLayer() !== null && !activeLayer()?.hasMask;
function maskAdd(reveal: boolean): void {
  const layer = activeLayer();
  if (layer) void st().run(() => api.maskAdd(layer.id, reveal));
}

const toggle = (key: "showRulers" | "showGrid" | "showGuides" | "snapEnabled") => () => {
  const s = st().snapshot?.settings;
  if (s) void st().setSetting(key, !s[key]);
};

/** Identifiants alignés sur `DEFAULT_BINDINGS` du cœur ; les actions sans raccourci n'y figurent pas. */
export const ACTIONS: Record<string, ActionDef> = {
  "file.new": { label: "Nouveau…", run: () => st().setDialog({ kind: "new" }) },
  "file.open": {
    label: "Ouvrir…",
    run: async () => {
      const picked = await open({ multiple: true, filters: IMAGE_FILTERS });
      if (picked) await openPaths(Array.isArray(picked) ? picked : [picked]);
    },
  },
  "file.save": { label: "Enregistrer", run: saveCurrent, enabled: hasDoc },
  "file.save_as": { label: "Enregistrer sous…", run: saveAs, enabled: hasDoc },
  "file.export": { label: "Exporter en image…", run: () => {
      st().setExpertTab("export");
      goTo("export");
    }, enabled: hasDoc },
  "file.close": {
    label: "Fermer le document",
    run: () => {
      const doc = activeDoc(st());
      if (doc) requestClose(doc.id);
    },
    enabled: hasDoc,
  },
  "edit.undo": { label: "Annuler", run: () => void st().run(api.undo), enabled: () => st().snapshot?.canUndo ?? false },
  "edit.redo": { label: "Rétablir", run: () => void st().run(api.redo), enabled: () => st().snapshot?.canRedo ?? false },
  "edit.copy": { label: "Copier", run: () => void st().run(api.copy), enabled: hasDoc },
  "edit.cut": { label: "Couper", run: () => void st().run(api.cut), enabled: hasDoc },
  "edit.paste": { label: "Coller", run: async () => void (await place(api.paste)) },
  "file.place": { label: "Ajouter une image…", run: () => addImages(), enabled: hasDoc },
  "ai.cutout": {
    label: "Enlever le fond",
    run: async () => {
      // La correction au pinceau est dans l'espace Détourer : on y mène, d'où que vienne la demande.
      if ((await st().run(() => api.aiRemoveBackground(0.15, null))) && !st().expert) goTo("cutout");
    },
    enabled: () => activeLayer()?.paintable ?? false,
  },
  "ai.subject": { label: "Choisir le sujet…", run: () => st().setDialog({ kind: "aiSubject", remove: false }), enabled: hasDoc },
  "ai.remove_background": { label: "Enlever le fond, réglages…", run: () => st().setDialog({ kind: "aiSubject", remove: true }), enabled: hasDoc },
  "ai.inpaint": { label: "Faire disparaître l'objet", run: () => void st().run(api.aiInpaint), enabled: hasSelection },
  "ai.models": { label: "Modèles d'IA…", run: () => st().setDialog({ kind: "aiModels" }) },
  "app.palette": { label: "Palette de commandes…", run: () => st().setDialog({ kind: "palette" }) },
  "file.batch": { label: "Traitement par lot…", run: () => st().setDialog({ kind: "batch" }) },
  "image.resize": { label: "Taille de l'image…", run: () => st().setDialog({ kind: "resize" }), enabled: hasDoc },
  "file.export_artboards": {
    label: "Exporter les plans de travail…",
    run: () => st().setDialog({ kind: "exportScales", artboards: true }),
    enabled: () => (st().snapshot?.artboards.length ?? 0) > 0,
  },
  "tool.artboard": { label: "Plan de travail", run: setTool("artboard") },
  "file.export_scales": { label: "Exporter à plusieurs échelles…", run: () => st().setDialog({ kind: "exportScales" }), enabled: hasDoc },
  "view.compare": { label: "Comparer avec l'original", run: () => void st().run(() => api.compareSet(!st().snapshot?.comparing)), enabled: hasDoc },
  "tools.scripts": { label: "Scripts et actions…", run: () => st().setDialog({ kind: "scripts" }) },
  "file.browser": { label: "Explorateur de dossier…", run: () => st().setDialog({ kind: "browser" }) },
  "app.about": { label: "À propos de Pics…", run: () => st().setDialog({ kind: "about" }) },
  "edit.shortcuts": { label: "Raccourcis clavier…", run: () => st().setDialog({ kind: "shortcuts" }) },
  "image.canvas": { label: "Agrandir ou réduire la toile…", run: () => st().setDialog({ kind: "canvasSize" }), enabled: hasDoc },
  "image.rotate_left": { label: "Tourner à gauche", run: () => void st().run(() => api.imageRotate(false)), enabled: hasDoc },
  "image.rotate_right": { label: "Tourner à droite", run: () => void st().run(() => api.imageRotate(true)), enabled: hasDoc },
  "image.flip_h": { label: "Retourner de gauche à droite", run: () => void st().run(() => api.imageFlip(true)), enabled: hasDoc },
  "image.flip_v": { label: "Retourner de haut en bas", run: () => void st().run(() => api.imageFlip(false)), enabled: hasDoc },
  "image.invert": { label: "Inverser les couleurs", run: () => void st().run(() => api.op("invert")), enabled: () => activeLayer()?.paintable ?? false },
  "image.flatten": { label: "Tout fusionner en un calque", run: () => void st().run(api.layersFlatten), enabled: () => (st().snapshot?.layers.length ?? 0) > 1 },
  "image.crop_selection": { label: "Recadrer sur la sélection", run: () => void st().run(api.cropToSelection), enabled: hasSelection },
  "view.expert": { label: "Mode Expert", run: () => st().setExpert(!st().expert) },
  "view.zoom_in": { label: "Zoom avant", run: () => void st().run(() => api.zoom(true)), enabled: hasDoc },
  "view.zoom_out": { label: "Zoom arrière", run: () => void st().run(() => api.zoom(false)), enabled: hasDoc },
  "view.fit": { label: "Ajuster à l'écran", run: () => void st().run(api.fit), enabled: hasDoc },
  "view.actual_size": { label: "Taille réelle (100 %)", run: () => void st().run(api.actualSize), enabled: hasDoc },
  "view.toggle_rulers": { label: "Règles", run: toggle("showRulers") },
  "view.toggle_guides": { label: "Repères", run: toggle("showGuides") },
  "view.toggle_grid": { label: "Grille", run: toggle("showGrid") },
  "view.toggle_snap": { label: "Aimantation", run: toggle("snapEnabled") },
  "view.clear_guides": {
    label: "Effacer les repères",
    run: () => void st().run(api.guidesClear),
    enabled: () => (st().snapshot?.guides.length ?? 0) > 0,
  },
  "layer.new": { label: "Nouveau calque", run: () => void st().run(api.layerAdd), enabled: hasDoc },
  "layer.delete": {
    label: "Supprimer le calque",
    run: () => {
      const id = st().snapshot?.activeLayerId;
      if (id != null) void st().run(() => api.layerRemove(id));
    },
    enabled: () => (st().snapshot?.layers.length ?? 0) > 1,
  },
  "layer.duplicate": { label: "Dupliquer le calque", run: onLayer(api.layerDuplicate), enabled: () => activeLayer() !== null },
  "layer.group": { label: "Nouveau groupe", run: () => void st().run(api.groupAdd), enabled: hasDoc },
  "layer.merge_down": { label: "Fusionner avec le calque du dessous", run: onLayer(api.layerMergeDown), enabled: () => activeLayer() !== null && (st().snapshot?.layers.length ?? 0) > 1 },
  "layer.background": { label: "Ajouter un fond blanc", run: () => void st().run(() => api.backgroundAdd("#ffffff")), enabled: hasDoc },
  "layer.up": { label: "Monter le calque", run: onLayer((id) => api.layerMoveStep(id, true)), enabled: () => activeLayer() !== null },
  "layer.down": { label: "Descendre le calque", run: onLayer((id) => api.layerMoveStep(id, false)), enabled: () => activeLayer() !== null },
  "layer.edit_text": { label: "Modifier le texte", run: () => st().askText(), enabled: () => activeLayer()?.text != null },
  "layer.transform": { label: "Transformer…", run: () => st().setDialog({ kind: "transform" }), enabled: () => activeLayer() !== null },
  "layer.mask_reveal": { label: "Ajouter un masque (tout révéler)", run: () => maskAdd(true), enabled: canAddMask },
  "layer.mask_hide": { label: "Ajouter un masque (tout masquer)", run: () => maskAdd(false), enabled: canAddMask },
  "tab.next": { label: "Onglet suivant", run: () => cycleTab(1) },
  "tab.prev": { label: "Onglet précédent", run: () => cycleTab(-1) },
  "select.all": { label: "Tout sélectionner", run: () => void st().run(api.selectAll), enabled: hasDoc },
  "select.none": { label: "Désélectionner", run: () => void st().run(api.selectNone), enabled: () => st().snapshot?.hasSelection ?? false },
  "select.invert": { label: "Inverser la sélection", run: () => void st().run(api.selectInvert), enabled: hasDoc },
  "select.clear": { label: "Effacer la zone", run: () => void st().run(api.selectionClear), enabled: hasSelection },
  "select.keep": { label: "Garder seulement cette zone", run: () => void st().run(api.selectionToMask), enabled: hasSelection },
  "select.to_layer": { label: "Copier la zone sur un calque", run: () => void st().run(() => api.selectionToLayer(false)), enabled: hasSelection },
  "select.fill": {
    label: "Remplir la zone de couleur",
    run: () => {
      const color = st().snapshot?.paintOptions.foreground;
      if (color) void st().run(() => api.selectionFill(color));
    },
    enabled: hasSelection,
  },
  "select.feather": { label: "Contour progressif…", run: () => st().setDialog({ kind: "selectOp", op: "feather" }), enabled: hasSelection },
  "select.grow": { label: "Agrandir…", run: () => st().setDialog({ kind: "selectOp", op: "grow" }), enabled: hasSelection },
  "select.shrink": { label: "Contracter…", run: () => st().setDialog({ kind: "selectOp", op: "shrink" }), enabled: hasSelection },
  "tool.rect_select": { label: "Sélection rectangulaire", run: setTool("rect_select") },
  "tool.ellipse_select": { label: "Sélection elliptique", run: setTool("ellipse_select") },
  "tool.lasso": { label: "Lasso", run: setTool("lasso") },
  "tool.polygon_lasso": { label: "Lasso polygonal", run: setTool("polygon_lasso") },
  "tool.wand": { label: "Baguette magique", run: setTool("magic_wand") },
  "tool.finish": {
    label: "Valider",
    run: () => {
      if (st().filter) void commitFilter();
      else if (st().snapshot?.tool === "crop") void applyCrop();
      else void st().run(api.toolFinish);
    },
  },
  "tool.cancel": {
    label: "Annuler le geste en cours",
    run: () => {
      // Échap ferme d'abord un filtre en aperçu, sinon abandonne le geste d'outil.
      if (st().filter) void cancelFilter();
      else if (st().snapshot?.tool === "crop") toggleTool("crop");
      else void st().run(api.toolCancel);
    },
  },
  "tool.brush": { label: "Pinceau", run: setTool("brush") },
  "tool.pencil": { label: "Crayon", run: setTool("pencil") },
  "tool.eraser": { label: "Gomme", run: setTool("eraser") },
  "tool.gradient": { label: "Dégradé", run: setTool("gradient") },
  "tool.bucket": { label: "Pot de peinture", run: setTool("bucket") },
  "tool.clone": { label: "Tampon de duplication", run: setTool("clone_stamp") },
  "tool.heal": { label: "Correcteur", run: setTool("heal") },
  "tool.spot_heal": { label: "Correcteur localisé", run: setTool("spot_heal") },
  "tool.patch": { label: "Pièce", run: setTool("patch") },
  "tool.blur": { label: "Goutte d'eau (flou)", run: setTool("blur") },
  "tool.sharpen": { label: "Netteté", run: setTool("sharpen") },
  "tool.smudge": { label: "Doigt", run: setTool("smudge") },
  "tool.dodge": { label: "Densité −", run: setTool("dodge") },
  "tool.burn": { label: "Densité +", run: setTool("burn") },
  "tool.sponge": { label: "Éponge", run: setTool("sponge") },
  "paint.swap_colors": {
    label: "Permuter les couleurs",
    run: () => {
      const o = st().snapshot?.paintOptions;
      if (o) void st().run(() => api.setPaintOptions({ ...o, foreground: o.background, background: o.foreground }));
    },
  },
  "tool.liquify": { label: "Fluidité", run: setTool("liquify") },
  "tool.text": { label: "Texte", run: setTool("text") },
  "tool.shape_rect": { label: "Rectangle", run: setTool("shape_rect") },
  "tool.shape_rounded": { label: "Rectangle arrondi", run: setTool("shape_rounded_rect") },
  "tool.shape_ellipse": { label: "Ellipse", run: setTool("shape_ellipse") },
  "tool.shape_line": { label: "Ligne", run: setTool("shape_line") },
  "tool.direct_select": { label: "Sélection directe", run: setTool("direct_select") },
  "tool.delete_point": {
    label: "Supprimer (point, zone ou calque)",
    run: () => {
      const s = st().snapshot;
      if (!s || s.docs.length === 0) return;
      if (s.tool === "direct_select" || s.tool === "pen" || s.tool === "polygon_lasso") void st().run(api.nodeDelete);
      else if (s.hasSelection) void st().run(api.selectionClear);
      else runAction("layer.delete");
    },
  },
  "tool.pen": { label: "Plume", run: setTool("pen") },
  "layer.rasterize": {
    label: "Rastériser le calque",
    run: () => {
      const l = activeLayer();
      if (l) void st().run(() => api.layerRasterize(l.id));
    },
    enabled: () => {
      const l = activeLayer();
      return !!l && (!!l.text || !!l.shape);
    },
  },
  "file.import_svg": {
    label: "Importer un SVG…",
    run: async () => {
      const picked = await open({ multiple: false, filters: [{ name: "SVG", extensions: ["svg"] }] });
      if (typeof picked === "string") await st().run(() => api.svgImport(picked));
    },
    enabled: hasDoc,
  },
  "tool.move": { label: "Déplacer", run: setTool("move") },
  "tool.crop": { label: "Recadrer", run: setTool("crop"), enabled: hasDoc },
  "tool.eyedropper": { label: "Pipette", run: setTool("eyedropper") },
  "tool.shape": { label: "Rectangle", run: setTool("shape_rect") },
  "tool.mask_hide": { label: "Effacer au pinceau", run: setTool("mask_hide"), enabled: hasDoc },
  "tool.mask_reveal": { label: "Faire revenir au pinceau", run: setTool("mask_reveal"), enabled: hasDoc },
  "paint.smaller": { label: "Pinceau plus petit", run: () => brush(0.8) },
  "paint.larger": { label: "Pinceau plus grand", run: () => brush(1.25) },
  "tool.hand": { label: "Outil Main", run: setTool("hand") },
  "tool.zoom": { label: "Outil Zoom", run: setTool("zoom") },
};

export function runAction(id: string): void {
  const action = ACTIONS[id];
  if (!action || action.enabled?.() === false) return;
  void Promise.resolve(action.run()).catch((e) => st().notify({ kind: "error", text: errorText(e) }));
}
