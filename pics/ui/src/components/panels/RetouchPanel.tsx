import { useEffect, useState } from "react";
import { t as tr } from "../../i18n";
import { api } from "../../api";
import { startFilter, toggleTool } from "../../actions";
import { activeLayer, useStore } from "../../store";
import { Block, Segments, Tile } from "../Bits";
import { Icon, SpotHealIcon } from "../Icons";
import { BrushSize } from "./PaintPanel";
import { Slider } from "../Slider";
import { Thumb, useSettled } from "../Thumb";

const SIDE = 176;

/** Ce qui change quand l'image change : les aperçus sont alors à refaire. */
function useLookVersion(): string {
  const snapshot = useStore((s) => s.snapshot);
  const layers = snapshot?.layers.map((l) => `${l.id}.${l.thumb}.${l.visible ? 1 : 0}.${l.opacity}`).join() ?? "";
  return useSettled(`${snapshot?.activeId}|${layers}`);
}

function Light() {
  const retouch = useStore((s) => s.snapshot?.retouch);
  const run = useStore((s) => s.run);
  if (!retouch) return null;
  const touched = retouch.params.some((p) => Math.abs(p.value) > 0.001);
  return (
    <Block>
      {retouch.params.map((p) => (
        <Slider
          key={p.id}
          label={tr(p.label)}
          value={p.value * 100}
          min={p.min * 100}
          max={p.max * 100}
          rest={0}
          onLive={(v) => run(() => api.retouchPreview(p.id, v / 100))}
          onCommit={(v) => run(async () => (await api.retouchPreview(p.id, v / 100), api.adjustCommit()))}
        />
      ))}
      <button className="btn ghost small start" disabled={!touched} onClick={() => void run(api.retouchReset)}>
        {tr("Tout remettre à zéro")}
      </button>
    </Block>
  );
}

function Looks() {
  const looks = useStore((s) => s.snapshot?.looks ?? []);
  const look = useStore((s) => s.snapshot?.look ?? null);
  const run = useStore((s) => s.run);
  const version = useLookVersion();
  // L'ambiance posée ne change pas les aperçus : ils partent de l'image sans elle.
  return (
    <Block>
      <div className="gallery">
        {[{ id: null, label: "Aucune" }, ...looks].map((l) => (
          <button key={l.id ?? ""} className={look === l.id ? "shot on" : "shot"} aria-pressed={look === l.id} onClick={() => void run(() => api.lookSet(l.id))}>
            <Thumb id={`look:${l.id}:${version}`} load={() => api.lookThumb(l.id, SIDE)} />
            <span>{tr(l.label)}</span>
          </button>
        ))}
      </div>
    </Block>
  );
}

export function Effects() {
  const filters = useStore((s) => s.snapshot?.filters ?? []);
  const layer = useStore(activeLayer);
  // Les numéros de calque repartent de zéro dans chaque document.
  const doc = useStore((s) => s.snapshot?.activeId);
  const version = useSettled(`${doc}.${layer?.id}.${layer?.thumb}`);
  // Un réglage n'a pas d'image à transformer : l'effet va à la photo juste en dessous.
  const below = useStore((s) => {
    const list = s.snapshot?.layers ?? [];
    const i = list.findIndex((l) => l.id === s.snapshot?.activeLayerId);
    return list[i]?.adjustment ? (list.slice(i).find((l) => l.paintable && l.visible)?.id ?? null) : null;
  });
  useEffect(() => {
    if (below !== null) void useStore.getState().run(() => api.layerSelect(below));
  }, [below]);
  if (!layer?.paintable) return <p className="hint">{tr("Les effets s'appliquent à une photo ou à un dessin. Choisissez-en un dans les calques.")}</p>;
  const groups = [...new Set(filters.map((f) => f.category))];
  return (
    <>
      {groups.map((g) => (
        <Block key={g} title={tr(g)}>
          <div className="gallery">
            {filters
              .filter((f) => f.category === g)
              .map((f) => (
                <button key={f.id} className="shot" onClick={() => void startFilter(f.id)}>
                  <Thumb id={`filter:${f.id}:${version}`} load={() => api.filterThumb(f.id, SIDE)} />
                  <span>{tr(f.label)}</span>
                </button>
              ))}
          </div>
        </Block>
      ))}
    </>
  );
}

type Tab = "light" | "looks" | "effects";
let lastTab: Tab = "light";

/** Retoucher : l'essentiel d'une photo en une colonne. `effects` : avec l'onglet des effets (le mode Expert a le sien). */
export function RetouchPanel({ effects = true }: { effects?: boolean }) {
  const [tab, setTab] = useState<Tab>(effects || lastTab !== "effects" ? lastTab : "light");
  const run = useStore((s) => s.run);
  const tool = useStore((s) => s.snapshot?.tool);
  const pick = (t: Tab) => {
    lastTab = t;
    setTab(t);
  };
  return (
    <>
      <div className="tiles three">
        <Tile icon={<Icon name="wand" />} label={tr("Auto")} hint={tr("Corrige la lumière et les couleurs d'un coup")} onClick={() => void run(api.retouchAuto)} />
        <Tile icon={<Icon name="crop" />} label={tr("Recadrer")} onClick={() => void run(() => api.setTool("crop"))} />
        <Tile icon={<SpotHealIcon />} label={tr("Effacer un défaut")} on={tool === "spot_heal"} onClick={() => toggleTool("spot_heal")} />
      </div>
      {tool === "spot_heal" && <BrushSize />}
      <Segments
        label={tr("Réglages de la photo")}
        value={tab}
        options={[{ id: "light" as const, label: tr("Lumière") }, { id: "looks" as const, label: tr("Ambiances") }, ...(effects ? [{ id: "effects" as const, label: tr("Effets") }] : [])]}
        onChange={pick}
      />
      {tab === "light" ? <Light /> : tab === "looks" ? <Looks /> : <Effects />}
    </>
  );
}
