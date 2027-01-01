import { useEffect, useLayoutEffect, useRef, useState } from "react";
import { addAbove, customKeys, keymap, openSource, placeMedia, placeSequence, removeMedia } from "../actions";
import { api } from "../api";
import { t } from "../i18n";
import { clipAt, findClip, tracksOf } from "../model";
import { current, project, sequence, useStore, type ContextAt } from "../store";
import { Items, type Item } from "./MenuBar";

/** Menu du clic droit : seulement ce qui sert à ce moment-là. */
export function ContextMenu() {
  const at = useStore((s) => s.context);
  return at ? <Menu key={`${at.x},${at.y}`} at={at} /> : null;
}

const SEP: Item = { sep: true };
const go = (...ids: (string | null)[]): Item[] => ids.map((id) => (id === null ? SEP : { action: id }));

function entries(at: ContextAt): Item[] {
  const s = useStore.getState();
  const q = sequence(s);
  const p = project(s);
  if (!q || !p) return [];
  const edit = s.edit;
  switch (at.on) {
    case "clip": {
      const f = findClip(q, at.id);
      const c = f?.clip;
      if (!c) return [];
      if (!s.expert) return go("clip.split", "edit.duplicate", "edit.delete", null, ...(f.video ? ["clip.freeze", "clip.reverse", "clip.retouch"] : []), "clip.link", null, "edit.cut", "edit.copy", "edit.paste");
      const labels: Item[] = [0, 1, 2, 3, 4, 5, 6, 7].map((n) => ({ label: LABELS[n]!, checked: c.label === n, onSelect: () => void edit({ op: "patch", ids: s.selection, patch: { label: c.label === n ? 255 : n } }) }));
      return [
        ...go("edit.cut", "edit.copy", "edit.paste_look", "edit.duplicate", null, "edit.delete", "edit.ripple_delete", null, "clip.split", "clip.speed", ...(f.video ? ["clip.freeze", "clip.scenes", "clip.retouch"] : []), "clip.link", "clip.group", "clip.ungroup", "clip.sync", "clip.nest", null, "clip.enable", "clip.rename", "clip.reset", ...(c.content.kind === "media" ? ["clip.match"] : []), null),
        ...labels.slice(0, 4),
      ];
    }
    case "gap": {
      const track = tracksOf(q).find((x) => x.id === at.id);
      const time = at.t ?? 0;
      const gap = track && !clipAt(track, time) && track.clips.some((c) => c.start > time);
      return [...(gap ? [{ label: "Refermer ce trou", onSelect: () => void edit({ op: "close_gap", track: track.id, t: time }) }, SEP] : []), ...go("edit.paste", ...(s.expert ? ["edit.paste_insert"] : []), "edit.select_all", null, "sequence.title", ...(s.expert ? ["sequence.adjust", "sequence.solid"] : []))];
    }
    case "ruler":
      return go("mark.in", "mark.out", "mark.clear", null, "marker.add", "marker.next", "marker.prev", null, "view.fit");
    case "track": {
      const video = q.video.some((x) => x.id === at.id);
      const list = video ? q.video : q.audio;
      const track = list.find((x) => x.id === at.id);
      if (!track) return [];
      const i = list.indexOf(track);
      const role = (id: "voice" | "music" | "other", label: string): Item => ({ label, checked: track.role === id, onSelect: () => void edit({ op: "patch_track", id: track.id, patch: { role: id } }) });
      return [
        { label: "Ajouter une piste ici", onSelect: () => void edit({ op: "add_track", video, above: track.id }) },
        { label: "Monter la piste", onSelect: () => void edit({ op: "move_track", id: track.id, index: video ? i + 1 : Math.max(0, i - 1) }) },
        { label: "Descendre la piste", onSelect: () => void edit({ op: "move_track", id: track.id, index: video ? Math.max(0, i - 1) : i + 1 }) },
        ...(video ? [] : [SEP, role("voice", "Piste de voix"), role("music", "Piste de musique"), role("other", "Autre piste")]),
        SEP,
        { label: "Supprimer la piste", onSelect: () => void edit({ op: "remove_track", id: track.id }) },
      ];
    }
    case "media": {
      const m = p.media.find((x) => x.id === at.id);
      if (!m) return [];
      const ids = s.picked.includes(m.id) ? s.picked : [m.id];
      const bins: Item[] = p.bins.filter((b) => b.id !== m.bin).map((b) => ({ label: `${t("Ranger dans")} ${b.name}`, onSelect: () => void edit({ op: "to_bin", ids, bin: b.id }) }));
      return [
        { label: "Ouvrir dans la source", onSelect: () => openSource(m.id) },
        { label: "Ajouter à la fin du montage", onSelect: () => placeMedia(ids, "append") },
        { label: "Insérer à la tête de lecture", onSelect: () => placeMedia(ids, "insert") },
        SEP,
        ...(s.expert ? [...go("media.multicam", "media.light"), SEP] : []),
        ...bins,
        ...(m.bin !== null ? [{ label: "Sortir du dossier", onSelect: () => void edit({ op: "to_bin", ids, bin: null }) }] : []),
        ...(bins.length || m.bin !== null ? [SEP] : []),
        { label: "Renommer…", onSelect: () => s.set({ dialog: { kind: "rename", title: t("Renommer"), value: m.name, done: (name) => void edit({ op: "rename_media", id: m.id, name }) } }) },
        { label: "Voir le fichier", onSelect: () => void api.reveal(m.path) },
        { label: "Retirer du projet", onSelect: () => removeMedia(ids) },
      ];
    }
    case "bin": {
      const b = p.bins.find((x) => x.id === at.id);
      if (!b) return [];
      return [
        { label: "Renommer…", onSelect: () => s.set({ dialog: { kind: "rename", title: t("Renommer"), value: b.name, done: (name) => void edit({ op: "rename_bin", id: b.id, name }) } }) },
        { label: "Supprimer le dossier", onSelect: () => void edit({ op: "remove_bin", id: b.id }) },
      ];
    }
    case "sequence": {
      const x = p.sequences.find((y) => y.id === at.id);
      if (!x) return [];
      const here = x.id === q.id;
      return [
        { label: "Ouvrir", onSelect: () => void edit({ op: "open_sequence", id: x.id }) },
        ...(here ? [] : [{ label: "Insérer à la tête de lecture", onSelect: () => placeSequence(x, "insert") }, { label: "Ajouter à la fin du montage", onSelect: () => placeSequence(x, "append") }]),
        SEP,
        { label: "Dupliquer", onSelect: () => void edit({ op: "duplicate_sequence", id: x.id }) },
        { label: "Supprimer", onSelect: () => void edit({ op: "remove_sequence", id: x.id }) },
      ];
    }
    case "monitor":
      return current(s) ? go("clip.split", "edit.copy", "edit.delete", null, "clip.freeze", "clip.retouch", "clip.reset") : [{ action: "sequence.title" }, { label: "Fond de couleur", onSelect: () => addAbove({ kind: "solid", color: "#1a1a1d" }) }];
  }
}

const LABELS = ["Étiquette prune", "Étiquette lilas", "Étiquette jaune", "Étiquette rose", "Étiquette bleue", "Étiquette verte", "Étiquette orange", "Étiquette grise"];

function Menu({ at }: { at: ContextAt }) {
  const ref = useRef<HTMLDivElement>(null);
  const [pos, setPos] = useState({ left: at.x, top: at.y });
  const custom = useStore((s) => customKeys(s.status?.prefs.ui));
  const [items] = useState(() => entries(at));
  const close = () => useStore.getState().set({ context: null });

  useLayoutEffect(() => {
    const el = ref.current;
    if (!el) return;
    setPos({ left: Math.max(8, Math.min(at.x, window.innerWidth - el.offsetWidth - 8)), top: Math.max(8, Math.min(at.y, window.innerHeight - el.offsetHeight - 8)) });
    el.querySelector<HTMLElement>(".item:not([aria-disabled=true])")?.focus();
  }, [at]);
  useEffect(() => {
    if (!items.length) return close();
    const down = (e: MouseEvent) => !ref.current?.contains(e.target as Node) && close();
    window.addEventListener("mousedown", down);
    window.addEventListener("blur", close);
    window.addEventListener("resize", close);
    return () => {
      window.removeEventListener("mousedown", down);
      window.removeEventListener("blur", close);
      window.removeEventListener("resize", close);
    };
  }, []);
  const key = (e: React.KeyboardEvent) => {
    const list = [...(ref.current?.querySelectorAll<HTMLElement>(".item:not([aria-disabled=true])") ?? [])];
    const i = list.indexOf(document.activeElement as HTMLElement);
    if (e.key === "ArrowDown") list[(i + 1) % list.length]?.focus();
    else if (e.key === "ArrowUp") list[(i - 1 + list.length) % list.length]?.focus();
    else if (e.key === "Escape" || e.key === "Tab") close();
    else return;
    e.preventDefault();
    e.stopPropagation();
  };
  return (
    <div ref={ref} className="dropdown context" role="menu" aria-label={t("Actions")} style={pos} onKeyDown={key} onContextMenu={(e) => e.preventDefault()}>
      <Items items={items} keys={keymap(custom)} close={close} ticks={items.some((x) => "checked" in x)} />
    </div>
  );
}
