import { useEffect, useRef, useState } from "react";
import { ACTIONS, customKeys, keymap, runAction } from "../actions";
import { type ThemeChoice } from "../api";
import { panelItems } from "../dock/panels";
import { t } from "../i18n";
import { prettyChord } from "../keys";
import { isEmpty, useStore } from "../store";

interface Menu {
  label: string;
  items: Item[];
}
export type Item = { sep: true } | { action: string; checked?: boolean } | { label: string; onSelect: () => void; checked?: boolean };
const SEP: Item = { sep: true };
const go = (...ids: (string | null)[]): Item[] => ids.map((id) => (id === null ? SEP : { action: id }));

export function MenuBar() {
  const custom = useStore((s) => customKeys(s.status?.prefs.ui));
  const theme = useStore((s) => s.theme);
  const lang = useStore((s) => s.lang);
  const expert = useStore((s) => s.expert);
  const home = useStore((s) => isEmpty(s) && !s.started);
  const guides = useStore((s) => s.guides);
  const snapping = useStore((s) => s.snapping);
  const loop = useStore((s) => s.loop);
  const hardware = useStore((s) => s.status?.prefs.hardware ?? true);
  const lights = useStore((s) => s.status?.prefs.proxies ?? false);
  const cameras = useStore((s) => s.cameras);
  const compare = useStore((s) => s.compare);
  // Les panneaux ouverts sont cochés : on relit la disposition à chaque ouverture.
  const layout = useStore((s) => s.status?.prefs.ui.layout);
  const [open, setOpen] = useState<number | null>(null);
  const bar = useRef<HTMLDivElement>(null);
  const keys = keymap(custom);
  const set = useStore.getState().set;

  const themes: [ThemeChoice, string][] = [
    ["system", "Comme Windows"],
    ["light", "Clair"],
    ["dark", "Sombre"],
  ];
  const prefs: Item[] = [
    { label: "Français", onSelect: () => useStore.getState().setLang("fr"), checked: lang === "fr" },
    { label: "English", onSelect: () => useStore.getState().setLang("en"), checked: lang === "en" },
    SEP,
    ...themes.map(([id, label]): Item => ({ label, onSelect: () => set({ theme: id }), checked: theme === id })),
    SEP,
    { label: "Utiliser la carte graphique", onSelect: () => useStore.getState().setHardware(!hardware), checked: hardware },
    { action: "view.lights", checked: lights },
    { action: "view.expert", checked: expert },
    ...go("app.cache", null, "app.shortcuts", "app.about"),
  ];
  const file = go("file.new", "file.open", "file.import", null, "file.save", "file.save_as", null, "file.export", "file.handoff", "file.montage", null, "file.missing");
  const simple: Menu[] = [
    { label: "Fichier", items: file },
    { label: "Édition", items: go("edit.undo", "edit.redo", null, "edit.cut", "edit.copy", "edit.paste", "edit.duplicate", "edit.delete", null, "sequence.silences", "clip.scenes", "clip.retouch", null, "edit.select_all") },
    { label: "Préférences", items: prefs },
  ];
  const full: Menu[] = [
    { label: "Fichier", items: file },
    { label: "Édition", items: go("edit.undo", "edit.redo", null, "edit.cut", "edit.copy", "edit.paste", "edit.paste_insert", "edit.paste_look", "edit.duplicate", null, "edit.delete", "edit.ripple_delete", null, "edit.select_all", "edit.select_none", "edit.select_track", null, "app.palette") },
    { label: "Clip", items: go("clip.split", "clip.split_all", "clip.trim_start", "clip.trim_end", null, "clip.speed", "clip.reverse", "clip.freeze", "clip.retouch", null, "clip.link", "clip.group", "clip.ungroup", "clip.enable", "clip.nest", null, "clip.scenes", "clip.sync", "clip.level", "media.multicam", null, "clip.match", "clip.rename", "clip.reset") },
    { label: "Séquence", items: go("sequence.new", "sequence.settings", "sequence.render", "sequence.silences", null, "sequence.title", "sequence.adjust", "sequence.solid", null, "caption.add", "caption.transcribe", "caption.import", "caption.export", null, "track.add_video", "track.add_audio", null, "transition.video", "transition.sound", "transition.everywhere", null, "mark.lift", "mark.extract") },
    { label: "Marques", items: go("mark.in", "mark.out", "mark.clip", "mark.clear", "mark.go_in", "mark.go_out", null, "marker.add", "marker.next", "marker.prev") },
    {
      label: "Affichage",
      items: [...go("view.zoom_in", "view.zoom_out", "view.fit"), SEP, { action: "view.snap", checked: snapping }, { action: "view.guides", checked: guides }, { action: "view.compare", checked: compare }, { action: "clip.cameras", checked: cameras }, { action: "play.loop", checked: loop }],
    },
    { label: "Fenêtre", items: panelItems(layout) },
    { label: "Préférences", items: prefs },
  ];
  const menus = expert && !home ? full : simple.filter((m) => !home || m.label !== "Édition");

  // Les menus passent devant l'image native : on la fige le temps de l'ouverture.
  useEffect(() => {
    set({ menuOpen: open !== null });
    return () => set({ menuOpen: false });
  }, [open]);
  useEffect(() => {
    if (open === null) return;
    const down = (e: MouseEvent) => !bar.current?.contains(e.target as Node) && setOpen(null);
    window.addEventListener("mousedown", down);
    return () => window.removeEventListener("mousedown", down);
  }, [open]);
  useEffect(() => {
    if (open !== null) bar.current?.querySelector<HTMLElement>(`[data-menu="${open}"] .item:not([aria-disabled=true])`)?.focus();
  }, [open]);

  const key = (e: React.KeyboardEvent) => {
    if (open === null) return;
    const items = [...(bar.current?.querySelectorAll<HTMLElement>(`[data-menu="${open}"] .item:not([aria-disabled=true])`) ?? [])];
    const at = items.indexOf(document.activeElement as HTMLElement);
    if (e.key === "ArrowDown") items[(at + 1) % items.length]?.focus();
    else if (e.key === "ArrowUp") items[(at - 1 + items.length) % items.length]?.focus();
    else if (e.key === "ArrowRight") setOpen((open + 1) % menus.length);
    else if (e.key === "ArrowLeft") setOpen((open - 1 + menus.length) % menus.length);
    else if (e.key === "Escape") {
      setOpen(null);
      bar.current?.querySelectorAll<HTMLElement>("[data-top]")[open]?.focus();
    } else return;
    e.preventDefault();
  };

  return (
    <div className="menubar" role="menubar" aria-label={t("Menu principal")} ref={bar} onKeyDown={key}>
      {menus.map((menu, i) => (
        <div key={menu.label} className="menu" data-menu={i}>
          <button data-top role="menuitem" aria-haspopup="menu" aria-expanded={open === i} className={open === i ? "top active" : "top"} onClick={() => setOpen(open === i ? null : i)} onMouseEnter={() => open !== null && setOpen(i)}>
            {t(menu.label)}
          </button>
          {open === i && (
            <div className="dropdown" role="menu" aria-label={t(menu.label)}>
              <Items items={menu.items} keys={keys} close={() => setOpen(null)} ticks />
            </div>
          )}
        </div>
      ))}
    </div>
  );
}

/** Les lignes d'un menu. */
export function Items({ items, keys, close, ticks }: { items: Item[]; keys: Record<string, string[]>; close: () => void; ticks?: boolean }) {
  return (
    <>
      {items.map((item, k) => {
        if ("sep" in item) return <hr key={k} role="separator" />;
        const def = "action" in item ? ACTIONS[item.action] : undefined;
        const label = "action" in item ? t(def?.label ?? item.action, "action") : t(item.label);
        const off = def?.on?.(useStore.getState()) === false;
        const chord = "action" in item ? keys[item.action]?.[0] : undefined;
        return (
          <button
            key={k}
            role={item.checked === undefined ? "menuitem" : "menuitemcheckbox"}
            aria-checked={item.checked}
            aria-disabled={off}
            tabIndex={-1}
            className="item"
            onClick={() => {
              if (off) return;
              close();
              if ("action" in item) runAction(item.action);
              else item.onSelect();
            }}
          >
            {ticks && <span className="check" aria-hidden="true">{item.checked ? "✓" : ""}</span>}
            <span className="label">{label}</span>
            {chord && <kbd>{prettyChord(chord)}</kbd>}
          </button>
        );
      })}
    </>
  );
}
