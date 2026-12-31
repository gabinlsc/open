/** La disposition des panneaux : un arbre de partages et de groupes d'onglets. Fonctions pures. */
export const PANELS = {
  source: "Source",
  program: "Programme",
  timeline: "Montage",
  project: "Projet",
  inspector: "Réglages",
  effects: "Effets",
  titles: "Titres",
  captions: "Sous-titres",
  mixer: "Mixeur",
  voice: "Voix off",
  scopes: "Mesures",
  keyframes: "Images clés",
  markers: "Marqueurs",
  history: "Historique",
} as const;
export type PanelId = keyof typeof PANELS;

export interface Group {
  tabs: PanelId[];
  on: PanelId;
}
export interface Split {
  dir: "row" | "col";
  /** Parts, dont la somme fait 1. */
  sizes: number[];
  kids: Node[];
}
export type Node = Group | Split;
export type Side = "center" | "left" | "right" | "top" | "bottom";

export const isSplit = (n: Node): n is Split => "kids" in n;
const g = (...tabs: PanelId[]): Group => ({ tabs, on: tabs[0]! });
const s = (dir: Split["dir"], sizes: number[], ...kids: Node[]): Split => ({ dir, sizes, kids });

/** Espaces de travail livrés avec l'appli. */
export const WORKSPACES: { id: string; label: string; root: Node }[] = [
  { id: "edit", label: "Montage", root: s("col", [0.54, 0.46], s("row", [0.42, 0.58], g("source", "inspector", "keyframes"), g("program")), s("row", [0.24, 0.65, 0.11], g("project", "effects", "titles", "markers", "history"), g("timeline"), g("mixer"))) },
  { id: "color", label: "Couleur", root: s("row", [0.72, 0.28], s("col", [0.62, 0.38], s("row", [0.34, 0.66], g("scopes"), g("program")), g("timeline")), g("inspector", "effects", "keyframes")) },
  { id: "sound", label: "Son", root: s("row", [0.7, 0.3], s("col", [0.4, 0.6], s("row", [0.4, 0.6], g("project", "effects"), g("program")), g("timeline")), s("col", [0.5, 0.5], g("inspector", "voice"), g("mixer"))) },
  { id: "text", label: "Texte", root: s("col", [0.6, 0.4], s("row", [0.26, 0.48, 0.26], g("captions", "titles"), g("program"), g("inspector")), g("timeline")) },
];
export const HOME = WORKSPACES[0]!.root;

export const panelsIn = (n: Node): PanelId[] => (isSplit(n) ? n.kids.flatMap(panelsIn) : n.tabs);

/** Retire les groupes vides et les partages d'un seul enfant, et remet les parts à 1. */
export function tidy(n: Node): Node | null {
  if (!isSplit(n)) return n.tabs.length ? { tabs: n.tabs, on: n.tabs.includes(n.on) ? n.on : n.tabs[0]! } : null;
  const kept = n.kids.map((k, i) => ({ kid: tidy(k), size: n.sizes[i] ?? 0 })).filter((x): x is { kid: Node; size: number } => x.kid !== null);
  if (kept.length < 2) return kept[0]?.kid ?? null;
  // Un partage dans un partage du même sens n'en fait qu'un.
  const flat = kept.flatMap(({ kid, size }) => (isSplit(kid) && kid.dir === n.dir ? kid.kids.map((k, i) => ({ kid: k, size: size * kid.sizes[i]! })) : [{ kid, size }]));
  const sum = flat.reduce((a, x) => a + x.size, 0) || 1;
  return { dir: n.dir, sizes: flat.map((x) => x.size / sum), kids: flat.map((x) => x.kid) };
}

export function close(n: Node, id: PanelId): Node | null {
  const drop = (x: Node): Node => (isSplit(x) ? { ...x, kids: x.kids.map(drop) } : { ...x, tabs: x.tabs.filter((p) => p !== id) });
  return tidy(drop(n));
}

export function show(n: Node, id: PanelId): Node {
  return isSplit(n) ? { ...n, kids: n.kids.map((k) => show(k, id)) } : n.tabs.includes(id) ? { ...n, on: id } : n;
}

/** Pose un panneau contre celui qui contient `beside`, ou parmi ses onglets. */
export function dock(root: Node, id: PanelId, beside: PanelId, side: Side): Node {
  if (id === beside && side === "center") return root;
  const alone = !isSplit(root) && root.tabs.length === 1;
  if (alone && root.tabs[0] === id) return root;
  // Le groupe d'où il part peut être celui où il arrive : on vise un autre onglet du groupe.
  const near = id === beside ? (groupOf(root, id)?.tabs.find((p) => p !== id) ?? null) : beside;
  if (near === null) return root;
  const without = close(root, id);
  if (!without) return root;
  const put = (n: Node): Node => {
    if (isSplit(n)) return { ...n, kids: n.kids.map(put) };
    if (!n.tabs.includes(near)) return n;
    if (side === "center") return { tabs: [...n.tabs, id], on: id };
    const mine: Group = { tabs: [id], on: id };
    const first = side === "left" || side === "top";
    return { dir: side === "left" || side === "right" ? "row" : "col", sizes: [0.5, 0.5], kids: first ? [mine, n] : [n, mine] };
  };
  return tidy(put(without)) ?? root;
}

export function groupOf(n: Node, id: PanelId): Group | null {
  if (!isSplit(n)) return n.tabs.includes(id) ? n : null;
  for (const k of n.kids) {
    const f = groupOf(k, id);
    if (f) return f;
  }
  return null;
}

/** Déplace la gouttière `i` du partage au bout de `path`. `d` : part du partage. */
export function resize(n: Node, path: number[], i: number, d: number, min: number): Node {
  if (!isSplit(n)) return n;
  if (path.length) return { ...n, kids: n.kids.map((k, j) => (j === path[0] ? resize(k, path.slice(1), i, d, min) : k)) };
  const [a, b] = [n.sizes[i]!, n.sizes[i + 1]!];
  const by = Math.max(Math.min(min, a) - a, Math.min(b - Math.min(min, b), d));
  return { ...n, sizes: n.sizes.map((x, j) => (j === i ? a + by : j === i + 1 ? b - by : x)) };
}

/** Ouvre un panneau fermé là où il a le plus de sens : avec le premier cousin ouvert. */
export function reopen(root: Node, id: PanelId): Node {
  if (groupOf(root, id)) return show(root, id);
  const cousins: PanelId[] = id === "timeline" ? ["program", "source"] : ["project", "effects", "inspector", "captions", "titles", "scopes", "history", "source", "program", "timeline"];
  const near = cousins.find((c) => groupOf(root, c)) ?? panelsIn(root)[0]!;
  return dock(root, id, near, id === "timeline" ? "bottom" : "center");
}

/** Relit une disposition enregistrée ; rien si elle ne tient pas debout. */
export function read(v: unknown): Node | null {
  const seen = new Set<string>();
  const node = (x: unknown): Node | null => {
    if (typeof x !== "object" || x === null) return null;
    const o = x as Partial<Split & Group>;
    if (Array.isArray(o.kids) && Array.isArray(o.sizes) && (o.dir === "row" || o.dir === "col")) {
      const kids = o.kids.map(node);
      if (kids.some((k) => !k) || o.sizes.length !== kids.length || o.sizes.some((n) => typeof n !== "number" || !(n > 0))) return null;
      return { dir: o.dir, sizes: o.sizes, kids: kids as Node[] };
    }
    if (!Array.isArray(o.tabs)) return null;
    const tabs = o.tabs.filter((p): p is PanelId => p in PANELS && !seen.has(p) && !!seen.add(p));
    return { tabs, on: tabs.includes(o.on as PanelId) ? (o.on as PanelId) : tabs[0]! };
  };
  const n = node(v);
  const root = n && tidy(n);
  return root && groupOf(root, "timeline") && groupOf(root, "program") ? root : null;
}
