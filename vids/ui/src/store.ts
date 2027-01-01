import { create } from "zustand";
import { api, CommandError, type AppStatus, type Backstage, type Catalog, type JobDto, type Op, type Snapshot, type Task, type ThemeChoice } from "./api";
import type { Copied } from "./gen/Copied";
import type { Done } from "./gen/Done";
import type { HandleTool } from "./gen/HandleTool";
import type { Sequence } from "./gen/Sequence";
import { count, initLang, setLang as persistLang, t, tm, type Lang } from "./i18n";
import { live } from "./live";
import { activeSequence, clipsOf, findClip, share, shownClip } from "./model";
import { head, setHead } from "./playhead";

export type Space = "cut" | "image" | "sound" | "text" | "export";
export type EditTool = "select" | "track" | "ripple" | "roll" | "razor" | "slip" | "slide" | "stretch" | "hand" | "zoom";
export type Focus = "timeline" | "program" | "source" | "project";

export type Dialog =
  | { kind: "shortcuts" }
  | { kind: "about" }
  | { kind: "palette" }
  | { kind: "quit" }
  /** Ce qu'on fait une fois le projet enregistré ou abandonné. */
  | { kind: "unsaved"; then: () => void }
  | { kind: "recovery" }
  | { kind: "missing" }
  | { kind: "sequence"; create: boolean }
  | { kind: "speed" }
  | { kind: "export" }
  | { kind: "rename"; title: string; value: string; done: (v: string) => void }
  | { kind: "marker"; id: number }
  | { kind: "pasteLook" }
  | { kind: "multicam"; ids: number[] }
  | { kind: "cache" }
  | { kind: "silences" }
  | { kind: "scenes" }
  | { kind: "handoff" }
  | { kind: "pics"; file: string }
  | null;

export interface Notice {
  kind: "info" | "error";
  text: string;
  action?: { label: string; run: () => void };
}

export interface ContextAt {
  x: number;
  y: number;
  /** Ce sur quoi on a cliqué. */
  on: "clip" | "gap" | "track" | "media" | "monitor" | "ruler" | "bin" | "sequence";
  id?: number;
  t?: number;
}

/** Quelque chose que l'on transporte à la souris d'un panneau vers la timeline. */
export type Cargo =
  | { kind: "media"; ids: number[]; sequence?: number; label: string; video?: boolean; audio?: boolean }
  | { kind: "effect"; id: string; label: string }
  | { kind: "transition"; id: string; label: string; sound: boolean };

export interface UiState {
  ready: boolean;
  snapshot: Snapshot | null;
  status: AppStatus | null;
  catalog: Catalog | null;
  /** Par format d'export, l'encodeur de la carte graphique. */
  encoders: [string, string][];
  fonts: string[];
  lang: Lang;
  theme: ThemeChoice;
  expert: boolean;
  space: Space;
  gpuError: string | null;
  dialog: Dialog;
  menuOpen: boolean;
  context: ContextAt | null;
  notice: Notice | null;
  busy: number;
  importing: { done: number; total: number } | null;
  /** Transcription en cours : de 0 à 1. */
  task: Task | null;
  /** Langue parlée dans le film ; vide : la reconnaître. */
  speech: string;
  jobs: JobDto[];
  /** Un projet neuf est ouvert exprès : on ne montre plus l'accueil. */
  started: boolean;

  /** Clips choisis dans la timeline ; le dernier est celui qu'on règle. */
  selection: number[];
  /** Médias choisis dans le panneau Projet. */
  picked: number[];
  tool: EditTool;
  snapping: boolean;
  /** Pixels par seconde. */
  zoom: number;
  /** Séquence telle qu'elle serait si on lâchait la souris. */
  ghost: Sequence | null;
  source: number | null;
  /** Pistes où se posent les médias (mode Expert) ; rien : la première. */
  targets: { video: number | null; audio: number | null };
  clipboard: Copied[];
  cargo: (Cargo & { x: number; y: number }) | null;
  focus: Focus;
  /** Ce que montrent les poignées sur l'image. */
  handle: HandleTool;
  mask: { effect: number | null; mask: number } | null;
  /** Augmente quand il faut écrire dans le titre choisi. */
  editText: number;
  loop: boolean;
  /** Toutes les caméras côte à côte dans le moniteur. */
  cameras: boolean;
  /** Avant et après l'étalonnage, côte à côte. */
  compare: boolean;
  /** Copies légères et morceaux rendus. */
  backstage: Backstage;
  /** Repères de cadrage sur l'image. */
  guides: boolean;
  quality: number;
  /** Une partie de l'interface passe devant l'image (panneau transporté) : on fige celle-ci. */
  covered: boolean;

  init(): Promise<void>;
  apply(s: Snapshot): void;
  set(p: Partial<UiState>): void;
  select(ids: number[]): void;
  /** Lance une commande ; toute erreur devient un message. */
  run<T>(task: () => Promise<T>): Promise<T | null>;
  edit(op: Op): Promise<Done | null>;
  setExpert(on: boolean): void;
  setLang(l: Lang): void;
  setHardware(on: boolean): void;
  setLights(on: boolean): void;
  /** Mémorise un réglage de l'interface. */
  keep(key: string, value: unknown): void;
}

export function errorText(e: unknown): string {
  return tm(e instanceof Error ? e.message : String(e));
}

/** Attend que l'état ait dépassé cette révision. S'il tarde, on va le chercher. */
async function renewed(revision: number | undefined): Promise<void> {
  const fresh = () => useStore.getState().snapshot?.revision !== revision;
  if (fresh()) return;
  await new Promise<void>((done) => {
    const end = () => (off(), clearTimeout(timer), done());
    const off = useStore.subscribe(() => fresh() && end());
    const timer = setTimeout(end, 300);
  });
  if (fresh()) return;
  const s = await api.state().catch(() => null);
  if (s && !fresh()) useStore.getState().apply(s);
}

export const useStore = create<UiState>()((set, get) => ({
  ready: false,
  snapshot: null,
  status: null,
  catalog: null,
  encoders: [],
  fonts: [],
  lang: initLang(),
  theme: "system",
  expert: false,
  space: "cut",
  gpuError: null,
  dialog: null,
  menuOpen: false,
  context: null,
  notice: null,
  busy: 0,
  importing: null,
  task: null,
  speech: "",
  jobs: [],
  started: false,

  selection: [],
  picked: [],
  tool: "select",
  snapping: true,
  zoom: 60,
  ghost: null,
  source: null,
  targets: { video: null, audio: null },
  clipboard: [],
  cargo: null,
  focus: "timeline",
  handle: "transform",
  mask: null,
  editText: 0,
  loop: false,
  cameras: false,
  compare: false,
  backstage: { lights: [], pieces: [], renders: null, steady: null },
  guides: false,
  quality: 1,
  covered: false,

  async init() {
    try {
      const [status, snapshot, jobs] = await Promise.all([api.status(), api.state(), api.exports()]);
      const ui = status.prefs.ui;
      set({
        ready: true,
        status,
        snapshot,
        jobs,
        theme: status.prefs.theme,
        expert: status.prefs.expert,
        quality: status.prefs.quality,
        gpuError: status.gpuError,
        snapping: ui.snapping !== false,
        guides: ui.guides === true,
      });
      if ((await api.recoveryList().catch(() => [])).length > 0) set({ dialog: { kind: "recovery" } });
      // L'un après l'autre, mais aucun n'attend l'essai des pilotes de la carte graphique.
      void api.encoders().then((encoders) => set({ encoders }), () => undefined);
      set({ catalog: await api.catalog() });
      set({ fonts: await api.fonts() });
    } catch (e) {
      set({ ready: true, notice: { kind: "error", text: `${t("Démarrage impossible :")} ${errorText(e)}` } });
    }
  },

  apply(next) {
    const old = get().snapshot;
    const snapshot = old ? share(old, next) : next;
    set({ snapshot, ghost: null });
  },

  set(p) {
    set(p);
  },

  select(ids) {
    const old = get().selection;
    if (old.length === ids.length && old.every((x, i) => x === ids[i])) return;
    set({ selection: ids, mask: null });
  },

  async run(task) {
    // Une commande qui dure se voit ; une commande instantanée ne fait rien clignoter.
    let shown = false;
    const timer = setTimeout(() => {
      shown = true;
      set({ busy: get().busy + 1 });
    }, 250);
    try {
      return await task();
    } catch (e) {
      // « Rien à faire ici » : inutile de le dire.
      if (!(e instanceof CommandError && e.code === "nothing")) set({ notice: { kind: "error", text: errorText(e) } });
      return null;
    } finally {
      clearTimeout(timer);
      if (shown) set({ busy: Math.max(0, get().busy - 1) });
    }
  },

  async edit(op) {
    await live.settled();
    const before = get().snapshot?.revision;
    const done = await get().run(() => api.apply(op));
    if (!done) set({ ghost: null });
    if (done?.select) get().select(done.select);
    // Le nouvel état arrive à part, parfois après cette réponse : qui attend `edit` doit pouvoir le lire.
    if (done) await renewed(before);
    if (done?.go != null) setHead("program", done.go);
    return done;
  },

  setExpert(expert) {
    set({ expert, tool: "select" });
    void api.prefs({ expert }).catch(() => undefined);
  },

  setLang(l) {
    persistLang(l);
    set({ lang: l });
  },

  setHardware(hardware) {
    const status = get().status;
    if (status) set({ status: { ...status, prefs: { ...status.prefs, hardware } } });
    void api.prefs({ hardware }).catch(() => undefined);
  },

  setLights(proxies) {
    const status = get().status;
    if (status) set({ status: { ...status, prefs: { ...status.prefs, proxies } } });
    void api.prefs({ proxies }).catch(() => undefined);
  },

  keep(key, value) {
    const status = get().status;
    if (status) set({ status: { ...status, prefs: { ...status.prefs, ui: { ...status.prefs.ui, [key]: value } } } });
    void api.prefsUi(key, value).catch(() => undefined);
  },
}));

/** Le projet, la séquence ouverte, le clip réglé : ce que presque tous les panneaux lisent. */
export const project = (s: UiState) => s.snapshot?.project;
export const sequence = (s: UiState) => activeSequence(s.snapshot?.project);
export const current = (s: UiState) => findClip(sequence(s), s.selection[s.selection.length - 1])?.clip ?? null;

export const isEmpty = (s: UiState) => {
  const p = s.snapshot?.project;
  return !p || (p.media.length === 0 && p.sequences.every((q) => clipsOf(q).length === 0));
};

/** Choisit le plan sous la tête de lecture si rien n'est choisi : les réglages ont toujours quelque chose à régler. */
export function selectShown(image = false): void {
  const s = useStore.getState();
  const seq = sequence(s);
  const now = findClip(seq, s.selection[s.selection.length - 1]);
  if (!seq || (now && (now.video || !image))) return;
  const c = shownClip(seq, head());
  if (c) s.select([c.id]);
}

export const say = (text: string) => useStore.getState().set({ notice: { kind: "info", text } });
export const complain = (text: string) => useStore.getState().set({ notice: { kind: "error", text } });
export const plans = (n: number) => count(n, "plan", "plans");
