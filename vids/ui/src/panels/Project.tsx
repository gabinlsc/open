import { useMemo, useState } from "react";
import { openSource, pickFiles, runAction } from "../actions";
import { startCargo } from "../cargo";
import { Tiny } from "../components/Bits";
import { Icon } from "../components/Icons";
import type { Media } from "../gen/Media";
import { comma, t } from "../i18n";
import { project, useStore } from "../store";
import { clock, rateLabel, SECOND } from "../time";
import { Frame } from "./Simple";

/** Tout ce que contient le projet : on range, on cherche, on glisse vers le montage. */
export function ProjectPanel() {
  const p = useStore(project);
  const picked = useStore((s) => s.picked);
  const missing = useStore((s) => s.snapshot?.missing);
  const list = useStore((s) => s.status?.prefs.ui.mediaList === true);
  const [find, setFind] = useState("");
  const [bin, setBin] = useState<number | null>(null);
  const inside = p?.bins.some((b) => b.id === bin) ? bin : null;
  const shown = useMemo(() => {
    const q = find.trim().toLowerCase();
    return (p?.media ?? []).filter((m) => (q ? m.name.toLowerCase().includes(q) : m.bin === inside));
  }, [p?.media, find, inside]);
  if (!p) return null;
  const set = useStore.getState().set;
  const edit = useStore.getState().edit;

  const pick = (e: React.PointerEvent, m: Media) => {
    set({ focus: "project" });
    if (e.button !== 0) return;
    const old = useStore.getState().picked;
    if (e.shiftKey && old.length) {
      const ids = shown.map((x) => x.id);
      const [a, b] = [ids.indexOf(old[old.length - 1]!), ids.indexOf(m.id)].sort((x, y) => x - y) as [number, number];
      set({ picked: ids.slice(Math.max(0, a), b + 1) });
    } else if (e.ctrlKey) set({ picked: old.includes(m.id) ? old.filter((x) => x !== m.id) : [...old, m.id] });
    else if (!old.includes(m.id)) set({ picked: [m.id] });
    startCargo(e, () => {
      const ids = useStore.getState().picked;
      return { kind: "media", ids, label: ids.length > 1 ? `${ids.length} ${t("fichiers")}` : m.name };
    });
  };
  const detail = (m: Media) =>
    [m.video && `${m.video.width} × ${m.video.height}`, m.kind === "video" && m.video && `${rateLabel(m.video.rate, comma())} ${t("i/s")}`, m.kind !== "image" && clock(m.duration + SECOND / 2)].filter(Boolean).join("  ");
  const item = (m: Media) => {
    const lost = missing?.includes(m.id);
    return (
      <li key={m.id}>
        <button
          className={`media${picked.includes(m.id) ? " on" : ""}${lost ? " lost" : ""}`}
          title={`${m.name}\n${detail(m)}${lost ? `\n${t("fichier introuvable")}` : ""}`}
          onPointerDown={(e) => pick(e, m)}
          onClick={(e) => !e.ctrlKey && !e.shiftKey && set({ picked: [m.id] })}
          onDoubleClick={() => openSource(m.id)}
          onContextMenu={(e) => {
            e.preventDefault();
            if (!picked.includes(m.id)) set({ picked: [m.id] });
            set({ focus: "project", context: { x: e.clientX, y: e.clientY, on: "media", id: m.id } });
          }}
        >
          <span className="media-image">{m.video ? <Frame media={m.id} at={m.markIn ?? Math.min(m.duration / 4, 2 * SECOND)} /> : <Icon name="music" size={list ? 16 : 26} />}</span>
          <span className="media-name">{m.name}</span>
          <small className="nums">{list ? detail(m) : m.kind === "image" ? t("Image") : clock(m.duration + SECOND / 2)}</small>
        </button>
      </li>
    );
  };
  return (
    <div className="project" onPointerDown={(e) => e.target === e.currentTarget && set({ picked: [] })}>
      <div className="row panel-top">
        <Tiny icon="plus" label={t("Ajouter des fichiers…")} onClick={() => void pickFiles()} />
        <Tiny
          icon="folder"
          label={t("Nouveau dossier")}
          onClick={() => set({ dialog: { kind: "rename", title: t("Nouveau dossier"), value: t("Dossier"), done: (name) => void edit({ op: "add_bin", name }) } })}
        />
        <input className="find" type="text" placeholder={t("Chercher")} aria-label={t("Chercher")} value={find} onChange={(e) => setFind(e.target.value)} />
        <Tiny icon={list ? "grid" : "list"} label={list ? t("Voir en vignettes") : t("Voir en liste")} onClick={() => useStore.getState().keep("mediaList", !list)} />
      </div>
      {inside !== null && !find && (
        <button className="btn ghost small start back" onClick={() => setBin(null)}>
          <Icon name="chevron" size={14} />
          {p.bins.find((b) => b.id === inside)?.name}
        </button>
      )}
      <div className="project-in" onPointerDown={(e) => (e.target as HTMLElement).tagName !== "BUTTON" && !(e.target as HTMLElement).closest("button") && set({ picked: [] })}>
        {inside === null && !find && p.bins.length > 0 && (
          <ul className="bins">
            {p.bins.map((b) => (
              <li key={b.id}>
                <button
                  className="row-main"
                  onClick={() => setBin(b.id)}
                  onContextMenu={(e) => {
                    e.preventDefault();
                    set({ context: { x: e.clientX, y: e.clientY, on: "bin", id: b.id } });
                  }}
                >
                  <Icon name="folder" size={18} />
                  <span>{b.name}</span>
                  <small className="nums">{p.media.filter((m) => m.bin === b.id).length}</small>
                </button>
              </li>
            ))}
          </ul>
        )}
        {shown.length > 0 ? (
          <ul className={list ? "media-list" : "media-grid"}>{shown.map(item)}</ul>
        ) : (
          <p className="hint empty-hint">{find ? t("Rien à ce nom.") : inside !== null ? t("Ce dossier est vide. Clic droit sur un fichier pour l'y ranger.") : t("Déposez ici vos vidéos, vos sons et vos images.")}</p>
        )}
      </div>
      <div className="row panel-foot">
        <button className="btn ghost small" onClick={() => runAction("sequence.new")}>{t("Nouvelle séquence…", "action")}</button>
      </div>
    </div>
  );
}
