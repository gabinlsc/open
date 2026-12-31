import { useEffect, useRef, useState } from "react";
import { t as tr, tm } from "../i18n";
import { api, type DropPlace, type LayerDto, type LayerPropsDto } from "../api";
import { goTo, runAction } from "../actions";
import { live } from "../live";
import { activeLayer, useStore } from "../store";
import { Tiny } from "./Bits";
import { Icon, type IconName } from "./Icons";
import { Slider } from "./Slider";
import { Thumb } from "./Thumb";

export function propsOf(l: LayerDto, patch: Partial<LayerPropsDto> = {}): LayerPropsDto {
  return { name: l.name, visible: l.visible, opacity: l.opacity, fill: l.fill, blend: l.blend, locks: l.locks, clipToBelow: l.clipToBelow, isolated: l.isolated, ...patch };
}

const THUMB = 72;

function LayerImage({ layer }: { layer: LayerDto }) {
  const doc = useStore((s) => s.snapshot?.activeId);
  // Un réglage n'a pas d'image à lui : un dessin dit ce que c'est.
  if (layer.adjustment) {
    const icon: IconName = layer.adjustment.kind === "lut3d" ? "image" : "retouch";
    return <span className="layer-image kind"><Icon name={icon} size={20} /></span>;
  }
  return (
    <span className="layer-image">
      <Thumb id={`layer:${doc}:${layer.id}:${layer.thumb}`} load={() => api.layerThumb(layer.id, THUMB)} />
    </span>
  );
}

interface Drop {
  target: number;
  place: DropPlace;
}

/** Où tomberait le calque si on le lâchait à cette hauteur. */
export function dropAt(rows: { id: number; group: boolean; top: number; height: number }[], y: number): Drop | null {
  const last = rows[rows.length - 1];
  if (!last) return null;
  const row = rows.find((r) => y < r.top + r.height) ?? last;
  const t = (y - row.top) / row.height;
  if (row.group && t > 0.28 && t < 0.72) return { target: row.id, place: "into" };
  return { target: row.id, place: t < 0.5 ? "above" : "below" };
}

/** Pile des calques : on les choisit, on les glisse pour les ranger, on les renomme d'un double-clic. */
export function LayerPanel() {
  const snapshot = useStore((s) => s.snapshot);
  const active = useStore(activeLayer);
  const run = useStore((s) => s.run);
  const expert = useStore((s) => s.expert);
  const [renaming, setRenaming] = useState<number | null>(null);
  const [drag, setDrag] = useState<{ id: number; drop: Drop | null } | null>(null);
  const list = useRef<HTMLUListElement>(null);
  const press = useRef<{ id: number; y: number; moved: boolean } | null>(null);

  // Le calque choisi reste visible dans la pile, même choisi depuis l'image.
  useEffect(() => {
    list.current?.querySelector("[aria-selected=true]")?.scrollIntoView({ block: "nearest" });
  }, [active?.id]);

  if (!snapshot || snapshot.docs.length === 0) return null;
  const { layers, blendModes } = snapshot;
  const patch = (l: LayerDto, p: Partial<LayerPropsDto>) => run(() => api.layerSetProps(l.id, propsOf(l, p)));
  const select = (id: number) => id !== active?.id && run(() => api.layerSelect(id));

  const rows = () =>
    [...(list.current?.querySelectorAll<HTMLElement>("[data-layer]") ?? [])].map((el) => {
      const r = el.getBoundingClientRect();
      return { id: Number(el.dataset.layer), group: el.dataset.group === "1", top: r.top, height: r.height };
    });

  const rename = (l: LayerDto, name: string) => {
    setRenaming(null);
    if (name.trim() && name.trim() !== l.name) void patch(l, { name: name.trim() });
  };

  // Le nom d'un calque de texte est son texte : c'est lui qu'on corrige.
  const edit = (l: LayerDto) => {
    if (!l.text) return setRenaming(l.id);
    if (!expert) goTo("text");
    useStore.getState().askText();
  };

  return (
    <section className="layers-panel" aria-labelledby="p-layers">
      <header>
        <h3 id="p-layers">{tr("Calques")}</h3>
        <Tiny icon="plus" label={tr("Nouveau calque")} onClick={() => runAction("layer.new")} />
        <Tiny icon="image" label={tr("Ajouter une image")} onClick={() => runAction("file.place")} />
        {expert && <Tiny icon="folder" label={tr("Nouveau groupe")} onClick={() => runAction("layer.group")} />}
        <Tiny icon="duplicate" label={tr("Dupliquer")} disabled={!active} onClick={() => runAction("layer.duplicate")} />
        <Tiny icon="trash" label={tr("Supprimer")} disabled={!active || layers.length <= 1} onClick={() => runAction("layer.delete")} />
      </header>
      <ul
        ref={list}
        className={drag ? "layers dragging" : "layers"}
        role="listbox"
        aria-label={tr("Pile de calques, du haut vers le bas")}
        onKeyDown={(e) => {
          if (renaming !== null || (e.key !== "ArrowUp" && e.key !== "ArrowDown")) return;
          e.preventDefault();
          e.stopPropagation();
          const i = layers.findIndex((l) => l.id === active?.id) + (e.key === "ArrowUp" ? -1 : 1);
          const next = layers[i];
          if (!next) return;
          void run(() => api.layerSelect(next.id)).then(() => list.current?.querySelector<HTMLElement>("[aria-selected=true]")?.focus());
        }}
      >
        {layers.map((l) => {
          const drop = drag?.drop?.target === l.id ? drag.drop.place : null;
          const locked = l.locks.all || l.locks.pixels || l.locks.position;
          return (
            <li
              key={l.id}
              data-layer={l.id}
              data-group={l.isGroup ? 1 : 0}
              role="option"
              tabIndex={l.id === active?.id ? 0 : -1}
              aria-selected={l.id === active?.id}
              aria-label={tm(l.name)}
              className={["layer", l.id === active?.id && "active", !l.visible && "hidden-layer", drag?.id === l.id && "held", drop && `drop-${drop}`].filter(Boolean).join(" ")}
              style={{ paddingLeft: 6 + l.depth * 16 }}
              onPointerDown={(e) => {
                if (e.button !== 0 || (e.target as HTMLElement).closest("button, input")) return;
                press.current = { id: l.id, y: e.clientY, moved: false };
                e.currentTarget.setPointerCapture(e.pointerId);
                void select(l.id);
              }}
              onPointerMove={(e) => {
                const p = press.current;
                if (!p || (!p.moved && Math.abs(e.clientY - p.y) < 5)) return;
                p.moved = true;
                const drop = dropAt(rows(), e.clientY);
                setDrag({ id: p.id, drop: drop?.target === p.id ? null : drop });
              }}
              onPointerUp={() => {
                const d = drag;
                press.current = null;
                setDrag(null);
                if (d?.drop) void run(() => api.layerDrop(d.id, d.drop!.target, d.drop!.place));
              }}
              onPointerCancel={() => {
                press.current = null;
                setDrag(null);
              }}
              onDoubleClick={(e) => {
                if ((e.target as HTMLElement).closest("button")) return;
                edit(l);
              }}
              onKeyDown={(e) => {
                if (e.key === "F2") edit(l);
              }}
              onContextMenu={(e) => {
                e.preventDefault();
                const at = { x: e.clientX, y: e.clientY };
                void Promise.resolve(select(l.id)).then(() => useStore.getState().setContext(at));
              }}
            >
              <LayerImage layer={l} />
              {renaming === l.id ? (
                <input
                  className="layer-rename"
                  defaultValue={l.name}
                  aria-label={tr("Nom du calque")}
                  autoFocus
                  onFocus={(e) => e.currentTarget.select()}
                  onBlur={(e) => rename(l, e.target.value)}
                  onKeyDown={(e) => {
                    e.stopPropagation();
                    if (e.key === "Enter") e.currentTarget.blur();
                    if (e.key === "Escape") setRenaming(null);
                  }}
                />
              ) : (
                <span className="layer-name">{l.text ? l.text.text.split("\n")[0] || tm(l.name) : tm(l.name)}</span>
              )}
              {l.clipToBelow && <span className="mark" title={tr("Limité au calque du dessous")}><Icon name="clip" size={15} /></span>}
              {l.hasMask && <span className={l.maskEnabled ? "mark" : "mark off"} title={tr("Masque")}><Icon name="mask" size={15} /></span>}
              {locked && <span className="mark" title={tr("Verrouillé")}><Icon name="lock" size={15} /></span>}
              <button className="eye" aria-pressed={l.visible} aria-label={`${tr(l.visible ? "Masquer" : "Afficher")} ${tm(l.name)}`} title={tr(l.visible ? "Masquer" : "Afficher")} onClick={() => void patch(l, { visible: !l.visible })}>
                <Icon name={l.visible ? "eye" : "eyeOff"} size={18} />
              </button>
            </li>
          );
        })}
      </ul>
      {active && (
        <div className="layer-foot">
          {expert && !active.adjustment && (
            <label className="field-line">
              <span>{tr("Fusion")}</span>
              <select value={active.blend} onChange={(e) => void patch(active, { blend: e.target.value })}>
                {blendModes.map((m) => <option key={m.id} value={m.id}>{tr(m.label)}</option>)}
              </select>
            </label>
          )}
          <Slider
            key={active.id}
            label={tr("Opacité")}
            value={active.opacity * 100}
            min={0}
            max={100}
            unit=" %"
            rest={100}
            onLive={(v) => run(() => api.layerPreviewProps(active.id, propsOf(active, { opacity: v / 100 })))}
            onCommit={async (v) => {
              await live.settled();
              await run(() => api.layerPreviewProps(active.id, propsOf(active, { opacity: v / 100 })));
              await run(api.adjustCommit);
            }}
          />
        </div>
      )}
    </section>
  );
}
