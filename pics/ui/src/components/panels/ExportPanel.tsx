import { save } from "@tauri-apps/plugin-dialog";
import { useEffect, useState } from "react";
import { t as tr } from "../../i18n";
import { api, type ExportDto } from "../../api";
import { runAction } from "../../actions";
import { activeDoc, errorText, useStore } from "../../store";
import { Block, Segments } from "../Bits";
import { Icon } from "../Icons";
import { Slider } from "../Slider";
import { useSettled } from "../Thumb";

interface Preset {
  id: string;
  label: string;
  detail: string;
  format: string;
  max: number | null;
  quality: number;
}

const PRESETS: Preset[] = [
  { id: "web", label: "Pour le web", detail: "Léger, 2048 px au plus", format: "jpg", max: 2048, quality: 85 },
  { id: "best", label: "Pour imprimer", detail: "Taille réelle, qualité maximale", format: "jpg", max: null, quality: 97 },
  { id: "alpha", label: "Fond transparent", detail: "PNG, sans perte", format: "png", max: null, quality: 90 },
];
const FORMATS = [
  { id: "jpg", label: "JPEG" },
  { id: "png", label: "PNG" },
  { id: "webp", label: "WebP" },
];
const MORE = [
  { id: "tiff", label: "TIFF" },
  { id: "bmp", label: "BMP" },
  { id: "gif", label: "GIF" },
];

export function weight(bytes: number): string {
  const [n, unit] = bytes < 1000 ? [bytes, "o"] : bytes < 1e6 ? [bytes / 1000, "Ko"] : [bytes / 1e6, "Mo"];
  return `${n.toLocaleString(document.documentElement.lang || "fr", { maximumFractionDigits: n < 10 ? 1 : 0 })} ${tr(unit)}`;
}

/** Exporter : choisir l'usage, voir le poids, enregistrer. */
export function ExportPanel() {
  const doc = useStore(activeDoc);
  const expert = useStore((s) => s.expert);
  const version = useStore((s) => `${s.snapshot?.activeId}|${s.snapshot?.history.position}|${s.snapshot?.history.names.length}`);
  const [options, setOptions] = useState<ExportDto>({ format: "jpg", width: null, quality: 85 });
  const [preset, setPreset] = useState<string | null>(null);
  const [size, setSize] = useState<number | null>(null);
  const [holes, setHoles] = useState(false);
  const [saving, setSaving] = useState(false);
  const wanted = useSettled(JSON.stringify([options, version]), 350);

  const choose = (p: Preset) => {
    if (!doc) return;
    const side = Math.max(doc.width, doc.height);
    const width = p.max && side > p.max ? Math.round((doc.width * p.max) / side) : null;
    setPreset(p.id);
    setOptions({ format: p.format, width, quality: p.quality });
  };

  // À l'arrivée sur un document : l'usage qui lui va, d'après sa transparence.
  const docId = doc?.id;
  useEffect(() => {
    let alive = true;
    void api.hasTransparency().then((yes) => {
      if (!alive) return;
      setHoles(yes);
      choose(PRESETS[yes ? 2 : 0]!);
    }).catch(() => undefined);
    return () => {
      alive = false;
    };
  }, [docId]);

  useEffect(() => {
    let alive = true;
    setSize(null);
    void api.exportEstimate(options).then((n) => alive && setSize(n)).catch(() => undefined);
    return () => {
      alive = false;
    };
  }, [wanted]);

  if (!doc) return null;
  const width = options.width ?? doc.width;
  const height = Math.max(1, Math.round((width * doc.height) / doc.width));
  const set = (patch: Partial<ExportDto>) => {
    setPreset(null);
    setOptions({ ...options, ...patch });
  };
  const write = async () => {
    const path = await save({ defaultPath: `${doc.name}.${options.format}`, filters: [{ name: options.format.toUpperCase(), extensions: [options.format] }] });
    if (!path) return;
    setSaving(true);
    try {
      const bytes = await api.exportWrite(options, path);
      useStore.getState().notify({ kind: "info", text: `${tr("Image enregistrée :")} ${path.split(/[\\/]/).pop()}, ${weight(bytes)}` });
    } catch (e) {
      useStore.getState().notify({ kind: "error", text: errorText(e) });
    }
    setSaving(false);
  };
  return (
    <>
      <div className="uses">
        {PRESETS.map((p) => (
          <button key={p.id} className={preset === p.id ? "use on" : "use"} aria-pressed={preset === p.id} onClick={() => choose(p)}>
            <strong>{tr(p.label)}</strong>
            <span>{tr(p.detail)}</span>
          </button>
        ))}
      </div>
      <Block title={tr("Format")}>
        <Segments label={tr("Format")} value={options.format} options={FORMATS} onChange={(format) => set({ format })} />
        {expert && <Segments label={tr("Autres formats")} value={options.format} options={MORE} onChange={(format) => set({ format })} />}
        {options.format === "jpg" && <Slider label={tr("Qualité")} value={options.quality} min={1} max={100} rest={85} onLive={async (quality) => set({ quality })} onCommit={(quality) => set({ quality })} />}
        {holes && ["jpg", "bmp"].includes(options.format) && <p className="hint warn">{tr("Ce format ne connaît pas la transparence : le vide deviendra blanc.")}</p>}
      </Block>
      <Block title={tr("Taille")}>
        <Slider label={tr("Largeur")} value={width} min={Math.min(16, doc.width)} max={doc.width} unit=" px" rest={doc.width} onLive={async (v) => set({ width: v >= doc.width ? null : v })} onCommit={(v) => set({ width: v >= doc.width ? null : v })} />
      </Block>
      <div className="weigh" aria-live="polite">
        <strong>{size === null ? "…" : weight(size)}</strong>
        <span>{width} × {height} px</span>
      </div>
      <button className="btn wide big" disabled={saving} onClick={() => void write()}>
        <Icon name="export" /> {tr(saving ? "Un instant…" : "Enregistrer l'image")}
      </button>
      <p className="hint">{tr("Pour reprendre plus tard avec les calques, gardez aussi le projet.")}</p>
      <button className="btn secondary wide" onClick={() => runAction("file.save")}>{tr("Enregistrer le projet")}</button>
      {expert && (
        <div className="row wrap">
          <button className="btn ghost small" onClick={() => runAction("file.export_scales")}>{tr("Plusieurs tailles…")}</button>
          <button className="btn ghost small" onClick={() => runAction("file.export_artboards")}>{tr("Plans de travail…")}</button>
        </div>
      )}
    </>
  );
}
