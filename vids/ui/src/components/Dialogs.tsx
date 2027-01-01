import { open as openDialog } from "@tauri-apps/plugin-dialog";
import { useEffect, useMemo, useRef, useState, type ReactNode } from "react";
import { ACTIONS, chosen, customKeys, extOf, keymap, nameOf, opened, placeSequence, runAction, save } from "../actions";
import { api, type RecoveryDto } from "../api";
import type { Part } from "../gen/Part";
import { bytes, comma, decimal, t, tm } from "../i18n";
import { chordFromEvent, prettyChord } from "../keys";
import { findClip, RAMPS, rampKeys } from "../model";
import { ExportFull } from "../panels/Export";
import { complain, project, say, sequence, useStore } from "../store";
import { short } from "../time";
import { ColorInput } from "./Bits";
import { Num, Pick, RatePick, Secs } from "./Fields";
import { Modal } from "./Modal";
import { FindPics, Scenes, Silences } from "./Analysis";
import { Handoff } from "./Handoff";

const close = () => useStore.getState().set({ dialog: null });
const edit = (op: Parameters<typeof api.apply>[0]) => useStore.getState().edit(op);

export function Dialogs() {
  const d = useStore((s) => s.dialog);
  switch (d?.kind) {
    case "shortcuts":
      return <Shortcuts />;
    case "about":
      return <About />;
    case "palette":
      return <Palette />;
    case "quit":
      return <Quit />;
    case "unsaved":
      return <Unsaved then={d.then} />;
    case "recovery":
      return <Recovery />;
    case "missing":
      return <Missing />;
    case "sequence":
      return <SequenceForm create={d.create} />;
    case "speed":
      return <SpeedForm />;
    case "export":
      return (
        <Modal title={t("Exporter")} onClose={close} wide>
          <ExportFull />
        </Modal>
      );
    case "rename":
      return <Rename key={d.title} title={d.title} value={d.value} done={d.done} />;
    case "marker":
      return <MarkerForm id={d.id} />;
    case "multicam":
      return <Multicam ids={d.ids} />;
    case "silences":
      return <Silences />;
    case "handoff":
      return <Handoff />;
    case "scenes":
      return <Scenes />;
    case "pics":
      return <FindPics file={d.file} />;
    case "cache":
      return <Cache />;
    case "pasteLook":
      return <PasteLook />;
    default:
      return null;
  }
}

/** Valider avec Entrée, annuler avec Échap. */
function Form({ title, ok, children, onOk, off }: { title: string; ok: string; children: ReactNode; onOk: () => void; off?: boolean }) {
  return (
    <Modal title={title} onClose={close}>
      <form
        className="form"
        onSubmit={(e) => {
          e.preventDefault();
          // Ce qu'on tapait se valide en quittant le champ.
          (document.activeElement as HTMLElement | null)?.blur();
          if (!off) setTimeout(onOk, 0);
        }}
      >
        {children}
        <div className="actions">
          <button type="button" className="btn ghost" onClick={close}>{t("Annuler")}</button>
          <button type="submit" className="btn" disabled={off}>{ok}</button>
        </div>
      </form>
    </Modal>
  );
}

function Rename({ title, value, done }: { title: string; value: string; done: (v: string) => void }) {
  const [v, setV] = useState(value);
  const input = useRef<HTMLInputElement>(null);
  useEffect(() => input.current?.select(), []);
  return (
    <Form title={title} ok={t("Valider")} off={!v.trim()} onOk={() => (close(), done(v.trim()))}>
      <input ref={input} type="text" aria-label={t("Nom")} value={v} onChange={(e) => setV(e.target.value)} />
    </Form>
  );
}

function MarkerForm({ id }: { id: number }) {
  const m = useStore((s) => sequence(s)?.markers.find((x) => x.id === id));
  const [name, setName] = useState(m?.name ?? "");
  const [color, setColor] = useState(m?.color || "#8a45a0");
  if (!m) return null;
  return (
    <Form title={t("Marqueur")} ok={t("Valider")} onOk={() => (close(), void edit({ op: "patch_marker", id, t: m.t, name: name.trim(), color }))}>
      <div className="row">
        <input type="text" className="grow" aria-label={t("Nom")} placeholder={t("Nom")} value={name} onChange={(e) => setName(e.target.value)} />
        <ColorInput label={t("Couleur")} value={color} onChange={setColor} />
      </div>
      <button type="button" className="btn ghost small start" onClick={() => (close(), void edit({ op: "remove_markers", ids: [id] }))}>{t("Supprimer le marqueur")}</button>
    </Form>
  );
}

const PARTS: { id: Part; label: string }[] = [
  { id: "look", label: "Cadre et opacité" },
  { id: "color", label: "Couleur" },
  { id: "effects", label: "Autres effets et masques" },
  { id: "sound", label: "Son" },
  { id: "speed", label: "Vitesse" },
  { id: "transitions", label: "Transitions" },
];
function PasteLook() {
  const from = useStore((s) => s.clipboard[0]?.clip);
  const [parts, setParts] = useState<Part[]>(["look", "color", "effects"]);
  if (!from) return null;
  return (
    <Form title={t("Coller les réglages")} ok={t("Coller")} off={!parts.length} onOk={() => (close(), void edit({ op: "paste_look", ids: chosen(), from, parts }))}>
      <div className="checks">
        {PARTS.map((p) => (
          <label key={p.id} className="inline">
            <input type="checkbox" checked={parts.includes(p.id)} onChange={(e) => setParts(e.target.checked ? [...parts, p.id] : parts.filter((x) => x !== p.id))} />
            {t(p.label)}
          </label>
        ))}
      </div>
    </Form>
  );
}

function SpeedForm() {
  const seq = useStore(sequence);
  const ids = chosen();
  const c = findClip(seq, ids[ids.length - 1])?.clip;
  const [percent, setPercent] = useState(c ? (c.speed.num / c.speed.den) * 100 : 100);
  const [reversed, setReversed] = useState(c?.speed.reversed ?? false);
  const [ripple, setRipple] = useState(true);
  const [ramp, setRamp] = useState(c?.speed.ramp.length ? "keep" : "");
  if (!c) return null;
  const natural = (c.duration * c.speed.num) / c.speed.den;
  return (
    <Form title={t("Vitesse et durée")} ok={t("Appliquer")} onOk={() => (close(), ramp === "keep" ? null : void edit(ramp ? { op: "ramp", ids, keys: rampKeys(c, ramp) } : { op: "speed", ids, num: Math.round(percent * 100), den: 10000, reversed, ripple }))}>
      <div className="grid2">
        <Num label={t("Vitesse")} off={!!ramp} value={percent} min={1} max={10000} unit=" %" digits={2} onChange={setPercent} />
        <Secs label={t("Durée")} off={!!ramp} value={Math.round((natural * 100) / percent)} max={360000} onChange={(d) => d > 0 && setPercent(Math.min(10000, Math.max(1, (natural / d) * 100)))} />
      </div>
      <Pick
        label={t("Changer de vitesse en route")}
        value={ramp}
        options={[{ id: "", label: t("Non, vitesse constante") }, ...(c.speed.ramp.length ? [{ id: "keep", label: t("Garder la courbe actuelle") }] : []), ...RAMPS.map((r) => ({ id: r.id, label: t(r.label) }))]}
        onChange={setRamp}
      />
      {ramp && <p className="hint">{t("La courbe se règle ensuite dans le panneau Images clés.")}</p>}
      <label className="inline">
        <input type="checkbox" disabled={!!ramp} checked={reversed} onChange={(e) => setReversed(e.target.checked)} />
        {t("Lire à l'envers", "action")}
      </label>
      <label className="inline">
        <input type="checkbox" disabled={!!ramp} checked={ripple || !!ramp} onChange={(e) => setRipple(e.target.checked)} />
        {t("Décaler la suite du montage")}
      </label>
      <p className="hint">{`${t("Durée actuelle :")} ${short(c.duration, comma())}, ${decimal((c.speed.num / c.speed.den) * 100, 0)} %`}</p>
    </Form>
  );
}

type How = "sound" | "in" | "start";
/** Plusieurs caméras, un seul montage : on les cale, puis on choisit laquelle on voit. */
function Multicam({ ids }: { ids: number[] }) {
  const media = (useStore(project)?.media ?? []).filter((m) => ids.includes(m.id) && m.kind === "video");
  const [name, setName] = useState(t("Multicaméra"));
  const [how, setHow] = useState<How>(media.every((m) => m.audio) ? "sound" : "in");
  const go = async () => {
    close();
    const s = useStore.getState();
    // Celle qui a du son en premier : c'est elle qu'on entendra.
    const list = [...media].sort((a, b) => Number(!!b.audio) - Number(!!a.audio));
    let at: (number | null)[] = list.map((m) => (how === "in" ? -(m.markIn ?? 0) : 0));
    if (how === "sound") {
      const found = await s.run(() => api.align(list.map((m) => m.id)));
      if (!found) return;
      at = found;
      const lost = list.filter((_, i) => at[i] === null);
      if (lost.length) complain(`${t("Caméras posées au début, faute d'un son qui ressemble à celui des autres :")} ${lost.map((m) => m.name).join(", ")}`);
    }
    if (!(await edit({ op: "add_multicam", name: name.trim(), angles: list.map((m, i) => [m.id, at[i] ?? 0]) }))) return;
    const now = await api.state();
    s.apply(now);
    const made = now.project.sequences[now.project.sequences.length - 1];
    if (made) placeSequence(made, "append");
    s.set({ cameras: true });
  };
  return (
    <Form title={t("Séquence multicaméra")} ok={t("Créer")} off={!name.trim() || media.length < 2} onOk={() => void go()}>
      <input type="text" aria-label={t("Nom")} value={name} onChange={(e) => setName(e.target.value)} />
      <p className="hint">{media.map((m) => m.name).join(", ")}</p>
      <Pick
        label={t("Caler les caméras")}
        value={how}
        options={[
          { id: "sound", label: t("Par leur son") },
          { id: "in", label: t("Par leur point d'entrée") },
          { id: "start", label: t("Par leur début") },
        ]}
        onChange={(v) => setHow(v as How)}
      />
      <p className="hint">{t("Pendant la lecture, cliquez une caméra dans l'image, ou tapez son numéro : le montage se fait tout seul.")}</p>
    </Form>
  );
}

function Cache() {
  const [size, setSize] = useState<number | null>(null);
  useEffect(() => void api.cacheSize().then(setSize, () => setSize(0)), []);
  return (
    <Form title={t("Vider le cache")} ok={t("Vider")} off={!size} onOk={() => (close(), void useStore.getState().run(api.cacheClear).then(() => say(t("Le cache est vide."))))}>
      <p>{size === null ? t("Calcul en cours") : `${t("Copies légères et passages préparés :")} ${bytes(size)}`}</p>
      <p className="hint">{t("Vos vidéos et vos projets ne sont pas touchés. Vids refait ce qu'il lui faut.")}</p>
    </Form>
  );
}

const SIZES: [string, number, number][] = [
  ["4K", 3840, 2160],
  ["1080p", 1920, 1080],
  ["720p", 1280, 720],
  ["Vertical", 1080, 1920],
  ["Carré", 1080, 1080],
];
function SequenceForm({ create }: { create: boolean }) {
  const seq = useStore(sequence);
  const [name, setName] = useState(create ? `${t("Séquence")} ${(useStore.getState().snapshot?.project.sequences.length ?? 0) + 1}` : tm(seq?.name ?? ""));
  const [[w, h], setSize] = useState<[number, number]>([seq?.width ?? 1920, seq?.height ?? 1080]);
  const [rate, setRate] = useState(seq?.rate ?? { num: 30, den: 1 });
  const [background, setBackground] = useState(seq?.background || "#000000");
  if (!seq) return null;
  const go = async () => {
    close();
    let id = seq.id;
    if (create) {
      if (!(await edit({ op: "add_sequence", name: name.trim() }))) return;
      id = useStore.getState().snapshot?.project.active ?? id;
      const now = await api.state();
      useStore.getState().apply(now);
      id = now.project.active;
    }
    await edit({ op: "patch_sequence", id, patch: { name: name.trim(), width: w, height: h, rate, background } });
  };
  const only = (useStore.getState().snapshot?.project.sequences.length ?? 1) < 2;
  return (
    <Form title={create ? t("Nouvelle séquence") : t("Format de la séquence")} ok={create ? t("Créer") : t("Appliquer")} off={!name.trim()} onOk={() => void go()}>
      <input type="text" aria-label={t("Nom")} value={name} onChange={(e) => setName(e.target.value)} />
      <div className="row wrap">
        {SIZES.map(([label, x, y]) => (
          <button key={label} type="button" className={w === x && h === y ? "btn secondary small" : "btn ghost small"} onClick={() => setSize([x, y])}>{t(label)}</button>
        ))}
      </div>
      <div className="grid4 three">
        <Num label={t("Largeur")} value={w} min={16} max={8192} onChange={(v) => setSize([Math.round(v / 2) * 2, h])} />
        <Num label={t("Hauteur")} value={h} min={16} max={8192} onChange={(v) => setSize([w, Math.round(v / 2) * 2])} />
        <RatePick value={rate} onChange={setRate} />
      </div>
      <div className="row between">
        {t("Couleur du fond")}
        <ColorInput label={t("Couleur du fond")} value={background} onChange={setBackground} />
      </div>
      {!create && (
        <div className="row">
          <button type="button" className="btn ghost small" onClick={() => (close(), void edit({ op: "duplicate_sequence", id: seq.id }))}>{t("Dupliquer")}</button>
          <button type="button" className="btn ghost small" disabled={only} onClick={() => (close(), void edit({ op: "remove_sequence", id: seq.id }))}>{t("Supprimer")}</button>
        </div>
      )}
    </Form>
  );
}

function Quit() {
  const working = useStore((s) => s.jobs.some((j) => j.state === "running" || j.state === "waiting"));
  const dirty = useStore((s) => s.snapshot?.dirty ?? false);
  return (
    <Modal title={working ? t("Un export est en cours") : t("Enregistrer avant de partir ?")} onClose={close}>
      <div className="form">
        <p>{working ? t("Si vous quittez maintenant, il s'arrête et aucun fichier ne reste.") : t("Votre montage a changé depuis le dernier enregistrement.")}</p>
        <div className="actions">
          <button className="btn ghost" onClick={() => void api.quit()}>{working ? t("Quitter quand même") : t("Ne pas enregistrer")}</button>
          <button className="btn secondary" onClick={close}>{t("Rester")}</button>
          {dirty && !working && <button className="btn" onClick={() => void save().then((ok) => (ok ? api.quit() : undefined))}>{t("Enregistrer")}</button>}
        </div>
      </div>
    </Modal>
  );
}

function Unsaved({ then }: { then: () => void }) {
  return (
    <Modal title={t("Enregistrer ce montage ?")} onClose={close}>
      <div className="form">
        <p>{t("Il a changé depuis le dernier enregistrement.")}</p>
        <div className="actions">
          <button className="btn ghost" onClick={() => (close(), then())}>{t("Ne pas enregistrer")}</button>
          <button className="btn secondary" onClick={close}>{t("Annuler")}</button>
          <button className="btn" onClick={() => void save().then((ok) => ok && (close(), then()))}>{t("Enregistrer")}</button>
        </div>
      </div>
    </Modal>
  );
}

export function ago(s: number): string {
  if (s < 90) return t("à l'instant");
  if (s < 5400) return `${Math.round(s / 60)} min`;
  if (s < 129600) return `${Math.round(s / 3600)} h`;
  return `${Math.round(s / 86400)} ${t("jours")}`;
}

function Recovery() {
  const [list, setList] = useState<RecoveryDto[] | null>(null);
  const load = () => api.recoveryList().then((l) => (setList(l), l.length || close()));
  useEffect(() => void load().catch(close), []);
  if (!list) return null;
  return (
    <Modal title={t("Reprendre là où vous étiez")} onClose={close}>
      <div className="form">
        <p>{t("Vids s'est arrêté sans prévenir. Votre travail a été gardé.")}</p>
        <ul className="rows">
          {list.map((r) => (
            <li key={r.file}>
              <span className="row-main still">
                <span>{r.name}</span>
                <small>{ago(r.age)}</small>
              </span>
              <button className="btn ghost small" onClick={() => void api.recoveryDiscard(r.file).then(load)}>{t("Jeter")}</button>
              <button
                className="btn small"
                onClick={() =>
                  void useStore
                    .getState()
                    .run(() => api.recoveryRestore(r.file))
                    .then((s) => {
                      if (!s) return;
                      close();
                      opened(s);
                    })
                }
              >
                {t("Reprendre")}
              </button>
            </li>
          ))}
        </ul>
        <div className="actions">
          <button className="btn secondary" onClick={close}>{t("Plus tard")}</button>
        </div>
      </div>
    </Modal>
  );
}

function Missing() {
  const p = useStore(project);
  const missing = useStore((s) => s.snapshot?.missing) ?? [];
  const run = useStore.getState().run;
  useEffect(() => {
    if (!missing.length) close();
  }, [missing]);
  const list = (p?.media ?? []).filter((m) => missing.includes(m.id));
  const one = async (id: number, path: string) => {
    const at = await openDialog({ multiple: false, title: nameOf(path), filters: [{ name: extOf(path).toUpperCase(), extensions: [extOf(path)] }, { name: t("Tous les fichiers"), extensions: ["*"] }] });
    if (typeof at === "string") await run(() => api.relink(id, at));
  };
  const folder = async () => {
    const at = await openDialog({ directory: true, title: t("Dossier où chercher") });
    if (typeof at !== "string") return;
    const n = await run(() => api.find(at));
    if (n !== null) say(n ? `${n} ${n > 1 ? t("fichiers retrouvés.") : t("fichier retrouvé.")}` : t("Aucun de ces fichiers n'est dans ce dossier."));
  };
  return (
    <Modal title={t("Des fichiers ont bougé")} onClose={close}>
      <div className="form">
        <p>{t("Vids ne les trouve plus. Montrez-lui le dossier où ils sont : il cherche partout dedans.")}</p>
        <ul className="rows tall">
          {list.map((m) => (
            <li key={m.id}>
              <span className="row-main still" title={m.path}>
                <span>{m.name}</span>
              </span>
              <button className="btn ghost small" onClick={() => void one(m.id, m.path)}>{t("Choisir…")}</button>
            </li>
          ))}
        </ul>
        <div className="actions">
          <button className="btn ghost" onClick={close}>{t("Plus tard")}</button>
          <button className="btn" onClick={() => void folder()}>{t("Chercher dans un dossier…")}</button>
        </div>
      </div>
    </Modal>
  );
}

/** Une seule action par combinaison : celle qu'on donne à l'une est retirée aux autres. */
export function assign(all: Record<string, string[]>, custom: Record<string, string[]>, id: string, chord: string): Record<string, string[]> {
  const next = { ...custom };
  for (const [other, list] of Object.entries(all)) if (other !== id && list.includes(chord)) next[other] = list.filter((c) => c !== chord);
  next[id] = [chord, ...(all[id] ?? []).slice(1).filter((c) => c !== chord)];
  return next;
}

function Shortcuts() {
  const custom = useStore((s) => customKeys(s.status?.prefs.ui));
  const all = keymap(custom);
  const [capture, setCapture] = useState<string | null>(null);
  const [find, setFind] = useState("");
  const keep = (v: Record<string, string[]> | null) => useStore.getState().keep("keys", v);
  useEffect(() => {
    if (!capture) return;
    const key = (e: KeyboardEvent) => {
      e.preventDefault();
      e.stopPropagation();
      if (e.key === "Escape") return setCapture(null);
      const chord = chordFromEvent(e);
      if (!chord) return;
      setCapture(null);
      keep(assign(all, custom, capture, chord));
    };
    window.addEventListener("keydown", key, true);
    return () => window.removeEventListener("keydown", key, true);
  });
  const name = (id: string) => t(ACTIONS[id]!.label, id.startsWith("tool.") ? "outil" : "action").replace("…", "");
  const list = Object.keys(ACTIONS)
    .filter((id) => `${name(id)} ${(all[id] ?? []).join(" ")}`.toLowerCase().includes(find.toLowerCase()))
    .sort((a, b) => name(a).localeCompare(name(b)));
  return (
    <Modal title={t("Raccourcis clavier")} onClose={close} wide>
      <input type="text" className="find" placeholder={t("Chercher")} aria-label={t("Chercher")} value={find} onChange={(e) => setFind(e.target.value)} />
      <div className="shortcuts-box">
        <table className="shortcuts">
          <tbody>
            {list.map((id) => (
              <tr key={id}>
                <td>{name(id)}</td>
                <td>{capture === id ? <em>{t("Appuyez sur une combinaison… (Échap pour annuler)")}</em> : (all[id] ?? []).map((c) => <kbd key={c}>{prettyChord(c)}</kbd>)}</td>
                <td className="cell-actions">
                  <button className="btn small secondary" onClick={() => setCapture(capture === id ? null : id)}>{t("Modifier")}</button>
                  <button className="btn small ghost" disabled={!all[id]?.length} onClick={() => keep({ ...custom, [id]: [] })}>{t("Retirer", "action")}</button>
                </td>
              </tr>
            ))}
          </tbody>
        </table>
      </div>
      <div className="actions">
        <button className="btn secondary" onClick={() => keep(null)}>{t("Tout remettre comme au départ")}</button>
        <button className="btn" onClick={close}>{t("Fermer")}</button>
      </div>
    </Modal>
  );
}

function Palette() {
  const custom = useStore((s) => customKeys(s.status?.prefs.ui));
  const keys = keymap(custom);
  const [find, setFind] = useState("");
  const [at, setAt] = useState(0);
  const list = useMemo(() => {
    const q = find.trim().toLowerCase().split(/\s+/);
    return Object.entries(ACTIONS)
      .filter(([id, a]) => id !== "app.palette" && a.on?.(useStore.getState()) !== false)
      .map(([id, a]) => ({ id, name: t(a.label, id.startsWith("tool.") ? "outil" : "action") }))
      .filter((x) => q.every((w) => x.name.toLowerCase().includes(w)))
      .slice(0, 60);
  }, [find]);
  const go = (id: string | undefined) => {
    close();
    // La boîte d'abord fermée : la commande peut ouvrir la sienne.
    if (id) setTimeout(() => runAction(id), 0);
  };
  return (
    <Modal title={t("Chercher une commande")} onClose={close}>
      <input
        type="text"
        className="find"
        placeholder={t("Que voulez-vous faire ?")}
        aria-label={t("Chercher une commande")}
        value={find}
        onChange={(e) => (setFind(e.target.value), setAt(0))}
        onKeyDown={(e) => {
          if (e.key === "ArrowDown") setAt(Math.min(list.length - 1, at + 1));
          else if (e.key === "ArrowUp") setAt(Math.max(0, at - 1));
          else if (e.key === "Enter") go(list[at]?.id);
          else return;
          e.preventDefault();
        }}
      />
      <ul className="palette-list" role="listbox">
        {list.map((x, i) => (
          <li key={x.id} role="option" aria-selected={i === at} className={i === at ? "active" : ""} ref={(el) => void (i === at && el?.scrollIntoView({ block: "nearest" }))} onClick={() => go(x.id)}>
            <span>{x.name}</span>
            {keys[x.id]?.[0] && <kbd>{prettyChord(keys[x.id]![0]!)}</kbd>}
          </li>
        ))}
      </ul>
    </Modal>
  );
}

function About() {
  const version = useStore((s) => s.status?.version ?? "");
  const [text, setText] = useState<string | null>(null);
  const read = () => void (text === null && fetch("licences.txt").then((r) => r.text()).then(setText).catch(() => setText("open.glsc.fr")));
  return (
    <Modal title={t("À propos de Vids")} onClose={close}>
      <div className="form">
        <p>{`${t("Version")} ${version}`}</p>
        <p>{t("Vids est un logiciel libre (GPL-3.0), un module d'Open. Rien n'est envoyé sur Internet : vos vidéos restent sur votre ordinateur.")}</p>
        <p>
          open.glsc.fr
          <br />
          github.com/gabinlsc/open
        </p>
        <details onToggle={read}>
          <summary>{t("Licences des composants")}</summary>
          <textarea className="licences" readOnly rows={12} value={text ?? ""} aria-label={t("Licences des composants")} />
        </details>
        <div className="actions">
          <button className="btn" onClick={close}>{t("Fermer")}</button>
        </div>
      </div>
    </Modal>
  );
}

