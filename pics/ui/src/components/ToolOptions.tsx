import { t as tr } from "../i18n";
import { api } from "../api";
import { useStore } from "../store";
import { Block } from "./Bits";
import { Slider } from "./Slider";

/** Réglages de la baguette et du pot de peinture. */
export function ToolOptions() {
  const tool = useStore((s) => s.snapshot?.tool);
  const options = useStore((s) => s.snapshot?.toolOptions);
  const run = useStore((s) => s.run);
  if ((tool !== "magic_wand" && tool !== "bucket") || !options) return null;
  const set = (patch: Partial<typeof options>) => run(() => api.setToolOptions({ ...options, ...patch }));
  return (
    <Block title={tr(tool === "bucket" ? "Pot de peinture" : "Baguette magique")}>
      <Slider label={tr("Tolérance")} value={options.tolerance} min={0} max={255} rest={32} onCommit={(tolerance) => set({ tolerance })} />
      <label className="check"><input type="checkbox" checked={options.contiguous} onChange={(e) => void set({ contiguous: e.target.checked })} /> {tr("Seulement la zone touchée")}</label>
      <label className="check"><input type="checkbox" checked={options.sampleAllLayers} onChange={(e) => void set({ sampleAllLayers: e.target.checked })} /> {tr("Tous les calques")}</label>
    </Block>
  );
}
