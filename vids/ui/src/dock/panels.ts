import type { Item } from "../components/MenuBar";
import { t } from "../i18n";
import { useStore } from "../store";
import { close, groupOf, HOME, PANELS, read, reopen, WORKSPACES, type Node, type PanelId } from "./tree";

type Saved = { name: string; root: Node };
export const layoutOf = (v: unknown): Node => read(v) ?? HOME;
export const setLayout = (root: Node) => useStore.getState().keep("layout", root);
const saved = (): Saved[] => {
  const v = useStore.getState().status?.prefs.ui.workspaces;
  return Array.isArray(v) ? (v as Saved[]).filter((w) => typeof w?.name === "string" && read(w.root)) : [];
};

/** Montre un panneau, en l'ouvrant s'il le faut. */
export function reveal(id: PanelId): void {
  const root = layoutOf(useStore.getState().status?.prefs.ui.layout);
  const g = groupOf(root, id);
  if (g?.on !== id) setLayout(reopen(root, id));
}

/** Menu Fenêtre : espaces de travail, puis chaque panneau. */
export function panelItems(layout: unknown): Item[] {
  const root = layoutOf(layout);
  const keep = useStore.getState().keep;
  const mine = saved();
  return [
    ...WORKSPACES.map((w): Item => ({ label: t("Espace {0}").replace("{0}", t(w.label, "espace")), onSelect: () => setLayout(w.root) })),
    ...mine.map((w): Item => ({ label: w.name, onSelect: () => setLayout(w.root) })),
    {
      label: "Enregistrer cet espace…",
      onSelect: () => useStore.getState().set({ dialog: { kind: "rename", title: t("Enregistrer cet espace"), value: t("Mon espace"), done: (name) => keep("workspaces", [...mine.filter((w) => w.name !== name), { name, root }]) } }),
    },
    ...(mine.length ? [{ label: "Oublier mes espaces", onSelect: () => keep("workspaces", []) }] : []),
    { sep: true },
    ...(Object.keys(PANELS) as PanelId[]).map((id): Item => {
      const open = groupOf(root, id) !== null;
      return { label: PANELS[id], checked: open, onSelect: () => setLayout(open && id !== "timeline" && id !== "program" ? (close(root, id) ?? root) : reopen(root, id)) };
    }),
  ];
}
