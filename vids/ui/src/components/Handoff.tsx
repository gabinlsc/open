/** Envoyer le montage à un autre logiciel : on choisit la langue qu'il comprend, et on sait ce qui restera ici. */
import { save as saveDialog } from "@tauri-apps/plugin-dialog";
import { useEffect, useState } from "react";
import { api } from "../api";
import type { Left } from "../gen/Left";
import { t } from "../i18n";
import { say, useStore } from "../store";
import { Segments } from "./Bits";
import { Modal } from "./Modal";

type Format = "xml" | "otio" | "edl";
const FORMATS: { id: Format; name: string; for: string }[] = [
  { id: "xml", name: "XML", for: "Le plus répandu : la plupart des logiciels de montage lisent ce XML de Final Cut Pro 7." },
  { id: "otio", name: "OpenTimelineIO", for: "Le format ouvert, pour les logiciels récents et les outils de fabrication." },
  { id: "edl", name: "EDL", for: "Le plus ancien : une piste d'image et quatre de son, coupées juste. Pour l'étalonnage et la conformation." },
];

export function Handoff() {
  const [format, setFormat] = useState<Format>("xml");
  const [left, setLeft] = useState<Left[] | null>(null);
  const close = () => useStore.getState().set({ dialog: null });
  useEffect(() => {
    let live = true;
    setLeft(null);
    void useStore.getState().run(() => api.montageExport(format, null)).then((l) => live && setLeft(l ?? []));
    return () => void (live = false);
  }, [format]);
  const go = async () => {
    const s = useStore.getState();
    const name = (s.snapshot?.name || t("Mon film")).replace(/[<>:"/\\|?*]/g, "-");
    const path = await saveDialog({ defaultPath: `${name}.${format}`, filters: [{ name: FORMATS.find((f) => f.id === format)?.name ?? "", extensions: [format] }] });
    if (path && (await s.run(() => api.montageExport(format, path)))) {
      close();
      say(t("Montage enregistré pour un autre logiciel."));
    }
  };
  return (
    <Modal title={t("Envoyer à un autre logiciel")} onClose={close}>
      <div className="form">
        <Segments label={t("Format")} value={format} options={FORMATS.map((f) => ({ id: f.id, label: f.name }))} onChange={setFormat} />
        <p className="hint">{t(FORMATS.find((f) => f.id === format)?.for ?? "")}</p>
        <p>{t("Les coupes, les fondus, les vitesses et les volumes passent. Vos vidéos restent où elles sont : l'autre logiciel ira les y chercher.")}</p>
        {!!left?.length && (
          <div className="stays">
            <p>{t("Ceci reste dans Vids :")}</p>
            <ul>
              {left.map((l) => (
                <li key={l.what}>
                  <span>{t(l.what)}</span>
                  <span className="nums">{l.count}</span>
                </li>
              ))}
            </ul>
          </div>
        )}
        <div className="actions">
          <button className="btn secondary" onClick={close}>{t("Fermer")}</button>
          <button className="btn" disabled={!left} onClick={() => void go()}>{t("Enregistrer…")}</button>
        </div>
      </div>
    </Modal>
  );
}
