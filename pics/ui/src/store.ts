import { create } from "zustand";
import { initLang, setLang as persistLang, t, tm, type Lang } from "./i18n";
import { api, type CursorEvent, type KeymapDto, type SettingsDto, type Snapshot, type ThemeChoice, type Tool } from "./api";

export type Dialog =
  | { kind: "new" }
  | { kind: "transform" }
  | { kind: "selectOp"; op: "feather" | "grow" | "shrink" }
  | { kind: "shortcuts" }
  | { kind: "about" }
  | { kind: "quit" }
  | { kind: "aiModels" }
  | { kind: "palette" }
  | { kind: "recovery" }
  | { kind: "batch" }
  | { kind: "resize" }
  | { kind: "canvasSize" }
  | { kind: "exportScales"; artboards?: boolean }
  | { kind: "scripts" }
  | { kind: "browser" }
  | { kind: "aiSubject"; remove: boolean }
  | { kind: "confirmClose"; id: number; name: string }
  | null;

export interface Notice {
  kind: "error" | "info";
  text: string;
}

/** Les cinq espaces de travail : chacun ne montre que ses outils. */
export type Space = "retouch" | "cutout" | "paint" | "text" | "export";
/** Onglets de la colonne du mode Expert. */
export type ExpertTab = "tool" | "retouch" | "effects" | "document" | "export";

const SPACE_OF: Partial<Record<Tool, Space>> = {
  crop: "retouch",
  spot_heal: "retouch",
  mask_hide: "cutout",
  mask_reveal: "cutout",
  rect_select: "cutout",
  ellipse_select: "cutout",
  lasso: "cutout",
  polygon_lasso: "cutout",
  magic_wand: "cutout",
  text: "text",
  shape_rect: "text",
  shape_rounded_rect: "text",
  shape_ellipse: "text",
  shape_line: "text",
  pen: "text",
  direct_select: "text",
  brush: "paint",
  pencil: "paint",
  eraser: "paint",
  bucket: "paint",
  gradient: "paint",
  eyedropper: "paint",
  clone_stamp: "paint",
  heal: "paint",
  patch: "paint",
  blur: "paint",
  sharpen: "paint",
  smudge: "paint",
  dodge: "paint",
  burn: "paint",
  sponge: "paint",
  liquify: "paint",
};

/** Espace où aller quand l'état du cœur change : choisir un outil au clavier ou un texte sur l'image y mène. */
export function spaceAfter(space: Space, before: Snapshot | null, after: Snapshot): Space {
  if (before && before.tool !== after.tool) {
    const next = SPACE_OF[after.tool];
    if (next) return next;
  }
  const layer = (s: Snapshot | null) => s?.layers.find((l) => l.id === s.activeLayerId);
  const now = layer(after);
  if (now && before && now.id !== before.activeLayerId && after.tool === "move" && (now.text || now.shape) && space !== "export") return "text";
  return space;
}

interface UiState {
  ready: boolean;
  snapshot: Snapshot | null;
  keymap: KeymapDto["bindings"];
  themeChoice: ThemeChoice;
  lang: Lang;
  gpuError: string | null;
  cursor: CursorEvent | null;
  dialog: Dialog;
  /** Un menu déroulant est ouvert : il recouvre la zone du canvas natif. */
  menuOpen: boolean;
  /** Filtre en cours d'aperçu (panneau ancré : le canvas reste visible). */
  filter: { id: string; values: number[] } | null;
  notice: Notice | null;
  version: string;
  portable: boolean;
  /** Tous les outils et menus d'un coup. */
  expert: boolean;
  space: Space;
  expertTab: ExpertTab;
  /** Nombre de commandes longues en cours. */
  busy: number;
  /** Menu du clic droit, en pixels de la fenêtre. */
  context: { x: number; y: number } | null;
  /** Augmente quand il faut écrire dans le texte choisi. */
  editText: number;

  init(): Promise<void>;
  /** Remplace l'état venu du cœur (réponse de commande ou événement). */
  apply(snapshot: Snapshot): void;
  setCursor(c: CursorEvent | null): void;
  setDialog(d: Dialog): void;
  setMenuOpen(open: boolean): void;
  setFilter(f: { id: string; values: number[] } | null): void;
  notify(n: Notice | null): void;
  /** Exécute une commande IPC et applique son résultat ; toute erreur devient une notification. */
  run(task: () => Promise<Snapshot>): Promise<boolean>;
  setSetting<K extends keyof SettingsDto>(key: K, value: SettingsDto[K]): Promise<void>;
  setKeymap(bindings: KeymapDto["bindings"]): void;
  setThemeChoice(choice: ThemeChoice): void;
  setLang(lang: Lang): void;
  setGpuError(message: string | null): void;
  setExpert(on: boolean): void;
  setSpace(space: Space): void;
  setExpertTab(tab: ExpertTab): void;
  setContext(at: { x: number; y: number } | null): void;
  askText(): void;
}

export function errorText(e: unknown): string {
  const text = e instanceof Error ? e.message : String(e);
  return tm(text.charAt(0).toUpperCase() + text.slice(1));
}

export const useStore = create<UiState>()((set, get) => ({
  ready: false,
  snapshot: null,
  keymap: {},
  themeChoice: "system",
  lang: initLang(),
  gpuError: null,
  cursor: null,
  dialog: null,
  menuOpen: false,
  filter: null,
  notice: null,
  version: "",
  portable: false,
  expert: false,
  space: "retouch",
  expertTab: "tool",
  busy: 0,
  context: null,
  editText: 0,

  async init() {
    try {
      const [status, snapshot, keymap] = await Promise.all([api.status(), api.snapshot(), api.keymap()]);
      set({
        ready: true,
        snapshot,
        keymap: keymap.bindings,
        themeChoice: status.theme,
        gpuError: status.gpuError,
        version: status.version,
        portable: status.portable,
        expert: status.expert,
      });
      // Des copies de récupération au démarrage = la session précédente s'est mal terminée.
      if ((await api.recoveryList().catch(() => [])).length > 0) set({ dialog: { kind: "recovery" } });
    } catch (e) {
      set({ ready: true, notice: { kind: "error", text: `${t("Démarrage impossible :")} ${errorText(e)}` } });
    }
  },

  apply(snapshot) {
    const s = get();
    // Un état plus ancien, arrivé en retard : le nôtre est meilleur.
    if (s.snapshot && snapshot.seq < s.snapshot.seq) return;
    // Un essai de filtre abandonné côté cœur (autre calque, autre document) referme son panneau.
    const filter = s.filter && !snapshot.filter && s.snapshot?.filter ? null : s.filter;
    set({ snapshot, space: spaceAfter(s.space, s.snapshot, snapshot), filter });
  },

  setCursor(cursor) {
    set({ cursor });
  },

  setDialog(dialog) {
    set({ dialog });
  },

  setMenuOpen(menuOpen) {
    set({ menuOpen });
  },

  setFilter(filter) {
    set({ filter });
  },

  notify(notice) {
    set({ notice });
  },

  async run(task) {
    // Une commande qui dure se voit ; une commande instantanée ne fait rien clignoter.
    let shown = false;
    const timer = setTimeout(() => {
      shown = true;
      set({ busy: get().busy + 1 });
    }, 180);
    try {
      get().apply(await task());
      return true;
    } catch (e) {
      set({ notice: { kind: "error", text: errorText(e) } });
      return false;
    } finally {
      clearTimeout(timer);
      if (shown) set({ busy: Math.max(0, get().busy - 1) });
    }
  },

  async setSetting(key, value) {
    const current = get().snapshot?.settings;
    if (!current) return;
    await get().run(() => api.setSettings({ ...current, [key]: value }));
  },

  setKeymap(keymap) {
    set({ keymap });
  },

  setLang(lang) {
    persistLang(lang);
    set({ lang });
  },
  setThemeChoice(themeChoice) {
    set({ themeChoice });
  },

  setGpuError(gpuError) {
    set({ gpuError });
  },

  setExpert(expert) {
    set({ expert });
    void api.expertSet(expert).catch(() => undefined);
  },

  setSpace(space) {
    set({ space });
  },

  setExpertTab(expertTab) {
    set({ expertTab });
  },

  setContext(context) {
    set({ context });
  },

  askText() {
    set({ editText: get().editText + 1, expertTab: "tool" });
  },
}));

export function activeDoc(s: { snapshot: Snapshot | null }) {
  const snap = s.snapshot;
  return snap?.docs.find((d) => d.id === snap.activeId) ?? null;
}

export function activeLayer(s: { snapshot: Snapshot | null }) {
  const snap = s.snapshot;
  return snap?.layers.find((l) => l.id === snap.activeLayerId) ?? null;
}
