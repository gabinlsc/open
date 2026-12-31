import { t as tr } from "../i18n";
import { useEffect, useState } from "react";
import { api, type TransformDto } from "../api";
import { parseNumber } from "../styles";
import { ACTIONS, newPage } from "../actions";
import { chordFromEvent, prettyChord } from "../keys";
import { activeDoc, errorText, useStore } from "../store";
import { AiModelsDialog, AiSubjectDialog } from "./AiDialogs";
import { BrowserDialog, ExportScalesDialog, ResizeDialog, ScriptsDialog } from "./ToolDialogs";
import { BatchDialog, PaletteDialog, RecoveryDialog } from "./ProductivityDialogs";
import { FORMATS, FormatList } from "./Home";
import { Modal } from "./Modal";

const MAX_SIZE = 30000;
const sane = (n: number) => Number.isInteger(n) && n >= 1 && n <= MAX_SIZE;

export function NewDocumentDialog() {
  const close = () => useStore.getState().setDialog(null);
  const [name, setName] = useState("");
  const [w, setW] = useState("1080");
  const [h, setH] = useState("1080");
  const width = Number(w);
  const height = Number(h);
  const valid = sane(width) && sane(height);

  const submit = async (e: React.FormEvent) => {
    e.preventDefault();
    if (valid && (await newPage(name.trim() || null, width, height))) close();
  };

  return (
    <Modal title={tr("Nouvelle page")} onClose={close} wide>
      <form onSubmit={submit} className="form">
        <FormatList
          picked={FORMATS.find((f) => f.w === width && f.h === height)?.label}
          onPick={(f) => {
            setW(String(f.w));
            setH(String(f.h));
          }}
        />
        <div className="row">
          <label>{tr("Largeur (px)")}<input inputMode="numeric" value={w} onChange={(e) => setW(e.target.value)} aria-invalid={!sane(width)} /></label>
          <label>{tr("Hauteur (px)")}<input inputMode="numeric" value={h} onChange={(e) => setH(e.target.value)} aria-invalid={!sane(height)} /></label>
          <label>{tr("Nom")}<input value={name} onChange={(e) => setName(e.target.value)} placeholder={tr("Sans titre")} /></label>
        </div>
        {!valid && <p className="error" role="alert">{tr("Les dimensions doivent être des entiers de 1 à ")}{MAX_SIZE}.</p>}
        <div className="actions">
          <button type="button" className="btn secondary" onClick={close}>{tr("Annuler")}</button>
          <button type="submit" className="btn" disabled={!valid}>{tr("Créer")}</button>
        </div>
      </form>
    </Modal>
  );
}

/** Change la place autour de l'image sans toucher à l'image. */
export function CanvasSizeDialog() {
  const close = () => useStore.getState().setDialog(null);
  const doc = useStore(activeDoc);
  const [w, setW] = useState(String(doc?.width ?? 1));
  const [h, setH] = useState(String(doc?.height ?? 1));
  const [anchor, setAnchor] = useState(4);
  if (!doc) return null;
  const valid = sane(Number(w)) && sane(Number(h));
  const submit = async (e: React.FormEvent) => {
    e.preventDefault();
    if (valid && (await useStore.getState().run(() => api.canvasResize(Number(w), Number(h), anchor)))) close();
  };
  const NAMES = ["En haut à gauche", "En haut", "En haut à droite", "À gauche", "Au milieu", "À droite", "En bas à gauche", "En bas", "En bas à droite"];
  return (
    <Modal title={tr("Taille de la toile")} onClose={close}>
      <form onSubmit={submit} className="form">
        <div className="row">
          <label>{tr("Largeur (px)")}<input inputMode="numeric" value={w} onChange={(e) => setW(e.target.value)} aria-invalid={!sane(Number(w))} /></label>
          <label>{tr("Hauteur (px)")}<input inputMode="numeric" value={h} onChange={(e) => setH(e.target.value)} aria-invalid={!sane(Number(h))} /></label>
        </div>
        <div className="anchor-line">
          <span>{tr("L'image reste")} {tr(NAMES[anchor] ?? "Au milieu").toLowerCase()}.</span>
          <div className="anchor" role="radiogroup" aria-label={tr("Place de l'image")}>
            {NAMES.map((n, i) => <button key={n} type="button" role="radio" aria-checked={anchor === i} aria-label={tr(n)} title={tr(n)} className={anchor === i ? "on" : ""} onClick={() => setAnchor(i)} />)}
          </div>
        </div>
        <div className="actions">
          <button type="button" className="btn secondary" onClick={close}>{tr("Annuler")}</button>
          <button type="submit" className="btn" disabled={!valid}>{tr("Appliquer")}</button>
        </div>
      </form>
    </Modal>
  );
}

/** Enregistre un document. `false` si la personne a renoncé en route : il est resté modifié. */
async function saveDoc(id: number): Promise<boolean> {
  const st = useStore.getState();
  if (st.snapshot?.activeId !== id && !(await st.run(() => api.docActivate(id)))) return false;
  await Promise.resolve(ACTIONS["file.save"]?.run());
  return !useStore.getState().snapshot?.docs.find((d) => d.id === id)?.dirty;
}

/** Il reste du travail non enregistré : on demande quoi en faire, avant de fermer un document ou de quitter. */
function UnsavedDialog({ title, docs, leave }: { title: string; docs: { id: number; name: string }[]; leave: () => Promise<unknown> }) {
  const close = () => useStore.getState().setDialog(null);
  const saveAll = async () => {
    close();
    for (const d of docs) if (!(await saveDoc(d.id))) return;
    await leave();
  };
  return (
    <Modal title={title} onClose={close}>
      {docs.map((d) => <p key={d.id}>« {d.name} {tr("» contient des modifications non enregistrées.")}</p>)}
      <div className="actions">
        <button className="btn secondary" onClick={close}>{tr("Annuler")}</button>
        <button className="btn secondary danger" onClick={() => (close(), void leave())}>{tr("Ne pas enregistrer")}</button>
        <button className="btn" onClick={() => void saveAll()}>{tr("Enregistrer")}</button>
      </div>
    </Modal>
  );
}

export function ConfirmCloseDialog({ id, name }: { id: number; name: string }) {
  return <UnsavedDialog title={tr("Fermer sans enregistrer ?")} docs={[{ id, name }]} leave={() => useStore.getState().run(() => api.docClose(id))} />;
}

/** La croix de la fenêtre, avec du travail en cours. */
export function QuitDialog() {
  const docs = useStore((s) => s.snapshot?.docs);
  return <UnsavedDialog title={tr("Quitter sans enregistrer ?")} docs={(docs ?? []).filter((d) => d.dirty)} leave={api.quit} />;
}

export function ShortcutsDialog() {
  const close = () => useStore.getState().setDialog(null);
  const keymap = useStore((s) => s.keymap);
  const [capturing, setCapturing] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);

  const apply = async (action: string, chords: string[]) => {
    try {
      const dto = action === "*" ? await api.keymapReset() : await api.keymapSet(action, chords);
      useStore.getState().setKeymap(dto.bindings);
      setError(null);
    } catch (e) {
      setError(errorText(e));
    }
  };

  useEffect(() => {
    if (!capturing) return;
    // Phase de capture : on intercepte la prochaine combinaison avant le gestionnaire global.
    const onKey = (e: KeyboardEvent) => {
      e.preventDefault();
      e.stopPropagation();
      if (e.key === "Escape") return setCapturing(null);
      const chord = chordFromEvent(e);
      if (!chord) return;
      const action = capturing;
      setCapturing(null);
      void apply(action, [chord]);
    };
    window.addEventListener("keydown", onKey, true);
    return () => window.removeEventListener("keydown", onKey, true);
  }, [capturing]);

  const name = (id: string) => tr(ACTIONS[id]?.label ?? id, "action");
  const actions = Object.keys(keymap).sort((a, b) => name(a).localeCompare(name(b)));

  return (
    <Modal title={tr("Raccourcis clavier")} onClose={close} wide>
      {error && <p className="error" role="alert">{error}</p>}
      <table className="shortcuts">
        <thead><tr><th>{tr("Action")}</th><th>{tr("Raccourci")}</th><th /></tr></thead>
        <tbody>
          {actions.map((a) => (
            <tr key={a}>
              <td>{name(a)}</td>
              <td>{capturing === a ? <em>{tr("Appuyez sur une combinaison… (Échap pour annuler)")}</em> : (keymap[a] ?? []).map((c) => <kbd key={c}>{prettyChord(c)}</kbd>)}</td>
              <td className="cell-actions">
                <button className="btn small secondary" onClick={() => setCapturing(capturing === a ? null : a)}>{tr("Modifier")}</button>
                <button className="btn small ghost" disabled={(keymap[a] ?? []).length === 0} onClick={() => void apply(a, [])}>{tr("Retirer")}</button>
              </td>
            </tr>
          ))}
        </tbody>
      </table>
      <div className="actions">
        <button className="btn secondary" onClick={() => void apply("*", [])}>{tr("Tout réinitialiser")}</button>
        <button className="btn" onClick={close}>{tr("Fermer")}</button>
      </div>
    </Modal>
  );
}

/** Transformation libre : échelle, rotation et déplacement autour du centre du document. */
export function TransformDialog() {
  const close = () => useStore.getState().setDialog(null);
  const [v, setV] = useState({ scaleX: "100", scaleY: "100", rotationDeg: "0", translateX: "0", translateY: "0" });
  const [linked, setLinked] = useState(true);
  const set = (key: keyof typeof v, value: string) =>
    setV((p) => (linked && (key === "scaleX" || key === "scaleY") ? { ...p, scaleX: value, scaleY: value } : { ...p, [key]: value }));
  const t: TransformDto = {
    scaleX: parseNumber(v.scaleX, 100, 1, 1000),
    scaleY: parseNumber(v.scaleY, 100, 1, 1000),
    rotationDeg: parseNumber(v.rotationDeg, 0, -360, 360),
    translateX: parseNumber(v.translateX, 0, -100000, 100000),
    translateY: parseNumber(v.translateY, 0, -100000, 100000),
  };
  const submit = async (e: React.FormEvent) => {
    e.preventDefault();
    if (await useStore.getState().run(() => api.layerTransform(t))) close();
  };
  const field = (key: keyof typeof v, label: string) => (
    <label>{tr(label)}<input inputMode="decimal" value={v[key]} onChange={(e) => set(key, e.target.value)} /></label>
  );
  return (
    <Modal title={tr("Transformer le calque")} onClose={close}>
      <form onSubmit={submit} className="form">
        <div className="row">{field("scaleX", "Largeur (%)")}{field("scaleY", "Hauteur (%)")}</div>
        <label className="inline"><input type="checkbox" checked={linked} onChange={(e) => setLinked(e.target.checked)} /> {tr("Conserver les proportions")}</label>
        {field("rotationDeg", "Rotation (° sens horaire)")}
        <div className="row">{field("translateX", "Déplacement X (px)")}{field("translateY", "Déplacement Y (px)")}</div>
        <p className="muted">{tr("Autour du centre du document. La taille du calque ne change pas : ce qui sort du cadre est perdu (annulable).")}</p>
        <div className="actions">
          <button type="button" className="btn secondary" onClick={close}>{tr("Annuler")}</button>
          <button type="submit" className="btn">{tr("Appliquer")}</button>
        </div>
      </form>
    </Modal>
  );
}

const SELECT_OPS = {
  feather: { title: "Contour progressif", label: "Rayon (px)", initial: "5", run: (r: number) => api.selectFeather(r) },
  grow: { title: "Agrandir la sélection", label: "De (px)", initial: "3", run: (r: number) => api.selectGrow(r, true) },
  shrink: { title: "Contracter la sélection", label: "De (px)", initial: "3", run: (r: number) => api.selectGrow(r, false) },
} as const;

export function SelectOpDialog({ op }: { op: keyof typeof SELECT_OPS }) {
  const close = () => useStore.getState().setDialog(null);
  const def = SELECT_OPS[op];
  const [text, setText] = useState<string>(def.initial);
  const value = parseNumber(text, 0, 0, 250);
  const submit = async (e: React.FormEvent) => {
    e.preventDefault();
    if (await useStore.getState().run(() => def.run(value))) close();
  };
  return (
    <Modal title={tr(def.title)} onClose={close}>
      <form onSubmit={submit} className="form">
        <label>{tr(def.label)}<input inputMode="decimal" value={text} onChange={(e) => setText(e.target.value)} /></label>
        <div className="actions">
          <button type="button" className="btn secondary" onClick={close}>{tr("Annuler")}</button>
          <button type="submit" className="btn">{tr("Appliquer")}</button>
        </div>
      </form>
    </Modal>
  );
}

/** Version, licence, et textes des composants livrés (`tools/licences.py`), lus seulement si on les demande. */
export function AboutDialog() {
  const close = () => useStore.getState().setDialog(null);
  const [version, setVersion] = useState("");
  const [licences, setLicences] = useState<string | null>(null);
  useEffect(() => {
    void api.status().then((s) => setVersion(s.version)).catch(() => undefined);
  }, []);
  const read = () => {
    if (licences === null) void fetch("licences.txt").then((r) => r.text()).then(setLicences).catch(() => setLicences("open.glsc.fr"));
  };
  return (
    <Modal title={tr("À propos de Pics")} onClose={close}>
      <div className="form">
        <p>{tr("Version")} {version}</p>
        <p>{tr("Pics est un logiciel libre (GPL-3.0), un module d'Open. Rien n'est envoyé sur Internet : vos images restent sur votre ordinateur.")}</p>
        <p>open.glsc.fr<br />github.com/gabinlsc/open</p>
        <details onToggle={read}>
          <summary>{tr("Licences des composants")}</summary>
          <textarea className="licences" readOnly rows={12} value={licences ?? ""} aria-label={tr("Licences des composants")} />
        </details>
        <div className="actions"><button className="btn" onClick={close}>{tr("Fermer")}</button></div>
      </div>
    </Modal>
  );
}

export function Dialogs() {
  const dialog = useStore((s) => s.dialog);
  if (!dialog) return null;
  switch (dialog.kind) {
    case "new":
      return <NewDocumentDialog />;
    case "canvasSize":
      return <CanvasSizeDialog />;
    case "quit":
      return <QuitDialog />;
    case "about":
      return <AboutDialog />;
    case "shortcuts":
      return <ShortcutsDialog />;
    case "resize":
      return <ResizeDialog />;
    case "exportScales":
      return <ExportScalesDialog artboards={dialog.artboards ?? false} />;
    case "scripts":
      return <ScriptsDialog />;
    case "browser":
      return <BrowserDialog />;
    case "palette":
      return <PaletteDialog />;
    case "recovery":
      return <RecoveryDialog />;
    case "batch":
      return <BatchDialog />;
    case "aiModels":
      return <AiModelsDialog />;
    case "aiSubject":
      return <AiSubjectDialog remove={dialog.remove} />;
    case "transform":
      return <TransformDialog />;
    case "selectOp":
      return <SelectOpDialog op={dialog.op} />;
    case "confirmClose":
      return <ConfirmCloseDialog id={dialog.id} name={dialog.name} />;
  }
}
