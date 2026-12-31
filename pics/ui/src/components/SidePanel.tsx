import { t as tr } from "../i18n";
import { api } from "../api";
import { activeLayer, useStore, type ExpertTab, type Space } from "../store";
import { Block, Tile } from "./Bits";
import { DocumentPanel, Histogram } from "./DocumentPanel";
import { FilterPanel } from "./FilterPanel";
import { Icon } from "./Icons";
import { LayerDetails } from "./LayerDetails";
import { LayerPanel } from "./LayerPanel";
import { PaintOptions } from "./PaintOptions";
import { CropPanel } from "./panels/CropPanel";
import { CutoutPanel, SelectionActions } from "./panels/CutoutPanel";
import { ExportPanel } from "./panels/ExportPanel";
import { PaintPanel } from "./panels/PaintPanel";
import { Effects, RetouchPanel } from "./panels/RetouchPanel";
import { PlaceBlock, TextPanel } from "./panels/TextPanel";
import { SPACES } from "./Rail";
import { ToolOptions } from "./ToolOptions";

const PANELS: Record<Space, React.ComponentType> = {
  retouch: RetouchPanel,
  cutout: CutoutPanel,
  paint: PaintPanel,
  text: TextPanel,
  export: ExportPanel,
};

const TABS: { id: ExpertTab; label: string }[] = [
  { id: "tool", label: "Outil" },
  { id: "retouch", label: "Photo" },
  { id: "effects", label: "Effets" },
  { id: "document", label: "Image" },
  { id: "export", label: "Export" },
];

function ToolTab() {
  const layer = useStore(activeLayer);
  const selected = useStore((s) => s.snapshot?.hasSelection ?? false);
  const tool = useStore((s) => s.snapshot?.tool);
  return (
    <>
      <ToolOptions />
      <PaintOptions />
      {selected && <Block title={tr("Zone choisie")}><SelectionActions /></Block>}
      {(tool === "move" || tool === "text") && <PlaceBlock exact />}
      {layer && <LayerDetails layer={layer} />}
    </>
  );
}

function EffectsTab() {
  const kinds = useStore((s) => s.snapshot?.adjustmentKinds ?? []);
  const run = useStore((s) => s.run);
  return (
    <>
      <Block title={tr("Calques de réglage")}>
        <div className="tiles three">
          {kinds.map((k) => (
            <Tile key={k.id} icon={<Icon name="retouch" size={18} />} label={tr(k.label)} onClick={() => void run(() => api.adjustmentAdd(k.id)).then((ok) => ok && useStore.getState().setExpertTab("tool"))} />
          ))}
        </div>
      </Block>
      <Effects />
    </>
  );
}

function ExpertPanel() {
  const tab = useStore((s) => s.expertTab);
  switch (tab) {
    case "tool":
      return <ToolTab />;
    case "retouch":
      return <><Histogram /><RetouchPanel effects={false} /></>;
    case "effects":
      return <EffectsTab />;
    case "document":
      return <DocumentPanel />;
    case "export":
      return <ExportPanel />;
  }
}

/** Colonne de droite : ce qui se règle maintenant, puis les calques. */
export function SidePanel() {
  const expert = useStore((s) => s.expert);
  const space = useStore((s) => s.space);
  const tab = useStore((s) => s.expertTab);
  const filter = useStore((s) => s.filter !== null);
  const cropping = useStore((s) => s.snapshot?.tool === "crop");
  const Panel = PANELS[space];
  const title = SPACES.find((s) => s.id === space)?.label ?? "";
  // Un filtre en essai ou un recadrage prend toute la place : il faut le finir ou l'annuler.
  const task = filter ? "filter" : cropping ? "crop" : null;
  return (
    <aside className="side" aria-label={tr("Réglages")}>
      {expert && !task && (
        <div className="side-tabs" role="tablist" aria-label={tr("Panneaux")}>
          {TABS.map((t) => (
            <button key={t.id} role="tab" aria-selected={tab === t.id} className={tab === t.id ? "on" : ""} onClick={() => useStore.getState().setExpertTab(t.id)}>
              {tr(t.label)}
            </button>
          ))}
        </div>
      )}
      <div className="side-body" key={task ?? (expert ? tab : space)}>
        {task === "filter" ? (
          <FilterPanel />
        ) : task === "crop" ? (
          <CropPanel />
        ) : expert ? (
          <ExpertPanel />
        ) : (
          <>
            <h2>{tr(title)}</h2>
            <Panel />
          </>
        )}
      </div>
      {!task && (expert || space !== "export") && <LayerPanel />}
    </aside>
  );
}
