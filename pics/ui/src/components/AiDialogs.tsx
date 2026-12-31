import { t as tr } from "../i18n";
import { open } from "@tauri-apps/plugin-dialog";
import { useEffect, useState } from "react";
import { api, type ModelDto } from "../api";
import { errorText, useStore } from "../store";
import { Modal } from "./Modal";

/** Méthode par couleur, côté cœur (`ai::BY_COLOR`). */
const COLOR = "color";

const close = () => useStore.getState().setDialog(null);

/** Sélection du sujet ou retrait du fond, avec le choix de la méthode. */
export function AiSubjectDialog({ remove }: { remove: boolean }) {
  const [tolerance, setTolerance] = useState(15);
  const [models, setModels] = useState<ModelDto[]>([]);
  const [model, setModel] = useState("");
  useEffect(() => {
    api.aiModels().then((m) => setModels(m.filter((x) => x.installed && x.isolatesSubject))).catch(() => undefined);
  }, []);
  const submit = async (e: React.FormEvent) => {
    e.preventDefault();
    const t = tolerance / 100;
    const id = model || null;
    if (await useStore.getState().run(() => (remove ? api.aiRemoveBackground(t, id) : api.aiSelectSubject(t, id)))) close();
  };
  return (
    <Modal title={tr(remove ? "Enlever le fond" : "Choisir le sujet")} onClose={close}>
      <form onSubmit={submit} className="form">
        <p className="hint">
          {tr(model === COLOR ? "Le fond est deviné d'après la couleur des bords. Idéal pour un logo ou un fond uni." : "Pics reconnaît le sujet tout seul, sur votre machine.")}
          {remove ? ` ${tr("Rien n'est effacé : le fond est seulement caché.")}` : ""}
        </p>
        <label>
          {tr("Méthode")}
          <select value={model} onChange={(e) => setModel(e.target.value)}>
            <option value="">{tr("Automatique")}</option>
            <option value={COLOR}>{tr("D'après la couleur du fond")}</option>
            {models.map((m) => <option key={m.id} value={m.id}>{tr("Modèle : ")}{m.name}</option>)}
          </select>
        </label>
        {model === COLOR && (
          <label>
            {tr("Tolérance du fond : ")}{tolerance} %
            <input type="range" min={1} max={60} value={tolerance} onChange={(e) => setTolerance(Number(e.target.value))} />
          </label>
        )}
        <div className="actions">
          <button type="button" className="btn secondary" onClick={close}>{tr("Annuler")}</button>
          <button type="submit" className="btn">{tr("Appliquer")}</button>
        </div>
      </form>
    </Modal>
  );
}

const mb = (n: number) => `${(n / 1_048_576).toFixed(1)} ${tr("Mo")}`;

/** Catalogue local des modèles : import depuis un fichier, vérifié par empreinte SHA-256. */
export function AiModelsDialog() {
  const [models, setModels] = useState<ModelDto[] | null>(null);
  const [error, setError] = useState<string | null>(null);
  useEffect(() => {
    api.aiModels().then(setModels).catch((e) => setError(errorText(e)));
  }, []);
  const act = async (f: () => Promise<ModelDto[]>) => {
    try {
      setModels(await f());
      setError(null);
    } catch (e) {
      setError(errorText(e));
    }
  };
  const importModel = async (m: ModelDto) => {
    const picked = await open({ multiple: false, filters: [{ name: tr("Modèle ONNX"), extensions: ["onnx"] }] });
    if (typeof picked === "string") await act(() => api.aiModelImport(m.id, picked));
  };
  return (
    <Modal title={tr("Modèles d'IA")} onClose={close} wide>
      <div className="form">
        <p className="hint">
          {tr("Le détourage est livré avec Pics : rien à installer. Vous pouvez y ajouter d'autres modèles ONNX, à déclarer dans le fichier")} <code>models.json</code> {tr("du dossier de configuration. Chaque modèle est vérifié par son empreinte SHA-256 et s'exécute sur votre machine avec")} <code>onnxruntime.dll</code>, {tr("à placer à côté du logiciel.")}
        </p>
        {error && <p role="alert" className="error">{error}</p>}
        {models === null ? (
          <p>{tr("Chargement…")}</p>
        ) : models.length === 0 ? (
          <p>{tr("Le catalogue est vide.")}</p>
        ) : (
          <ul className="model-list">
            {models.map((m) => (
              <li key={m.id}>
                <strong>{m.name}</strong>, {m.task}, {m.licence}, {mb(m.sizeBytes)}
                <br />
                <small>{m.source}</small>
                <div className="row">
                  {m.installed ? (
                    <button className="btn small secondary" onClick={() => void act(() => api.aiModelRemove(m.id))}>{tr("Supprimer")}</button>
                  ) : (
                    <button className="btn small" onClick={() => void importModel(m)}>{tr("Importer depuis un fichier…")}</button>
                  )}
                </div>
              </li>
            ))}
          </ul>
        )}
        <div className="actions"><button className="btn" onClick={close}>{tr("Fermer")}</button></div>
      </div>
    </Modal>
  );
}
