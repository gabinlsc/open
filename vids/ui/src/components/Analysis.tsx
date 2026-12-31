/** Ce que Vids cherche tout seul : les silences et les changements de plan. */
import { open as openDialog } from "@tauri-apps/plugin-dialog";
import { useEffect, useRef, useState } from "react";
import { chosen } from "../actions";
import { api, type Task } from "../api";
import type { Quiet } from "../gen/Quiet";
import { comma, t } from "../i18n";
import { complain, say, useStore } from "../store";
import { clock, short, ticks } from "../time";
import { Segments } from "./Bits";
import { Modal } from "./Modal";
import { Slider } from "./Slider";

const close = () => {
  const s = useStore.getState();
  if (s.task) void api.taskStop();
  s.set({ dialog: null });
};

function Progress({ what }: { what: Task["what"] }) {
  const done = useStore((s) => (s.task?.what === what ? s.task.done : 0));
  return (
    <div className="seeking" role="status">
      <p className="hint">{`${t(what === "scenes" ? "Vids regarde votre vidéo" : "Vids écoute votre film")} ${Math.floor(done * 100)} %`}</p>
      <div className="bar">
        <i style={{ width: `${done * 100}%` }} />
      </div>
    </div>
  );
}

/** Une demande à la fois ; la dernière gagne. Rien : encore en route. */
function useAnswer<T>(ask: () => Promise<T | null>, deps: unknown[]): T | null {
  const [answer, setAnswer] = useState<T | null>(null);
  const turn = useRef(0);
  useEffect(() => {
    const mine = ++turn.current;
    const timer = setTimeout(() => {
      void useStore.getState().run(ask).then((r) => {
        if (mine !== turn.current) return;
        if (r === null) close();
        else setAnswer(r);
      });
    }, 120);
    return () => clearTimeout(timer);
  }, deps);
  useEffect(() => () => void turn.current++, []);
  return answer;
}

export function Silences() {
  const expert = useStore((s) => s.expert);
  const [least, setLeast] = useState(0.5);
  const [margin, setMargin] = useState(0.12);
  const [threshold, setThreshold] = useState<number | null>(null);
  const q = useAnswer(() => api.silences({ threshold, least: ticks(least), margin: ticks(margin) }), [least, margin, threshold]);
  const go = async () => {
    if (!q) return;
    close();
    if (await useStore.getState().edit({ op: "ranges", ranges: q.ranges })) say(`${t("Silences retirés :")} ${short(q.removed, comma())}`);
  };
  return (
    <Modal title={t("Retirer les silences")} onClose={close} wide>
      {!q ? (
        <Progress what="silences" />
      ) : (
        <div className="form">
          <Bars q={q} />
          <p className="found">
            {q.ranges.length ? (
              <>
                <strong className="nums">{`− ${short(q.removed, comma())}`}</strong>
                <span className="nums">{`${q.ranges.length} ${t(q.ranges.length > 1 ? "silences" : "silence")}, ${t("le film passe de")} ${clock(q.length)} ${t("à", "durée")} ${clock(q.length - q.removed)}`}</span>
              </>
            ) : (
              <span>{t("Aucun silence aussi long.")}</span>
            )}
          </p>
          <Slider label={t("Retirer les pauses de plus de")} value={least} min={0.2} max={3} step={0.1} unit=" s" onCommit={setLeast} />
          {expert && (
            <>
              <Slider label={t("Garder autour des mots")} value={margin} min={0} max={0.5} step={0.01} unit=" s" onCommit={setMargin} />
              <Slider label={t("C'est un silence en dessous de")} value={threshold ?? q.advised} min={-70} max={-15} rest={q.advised} unit=" dB" onCommit={(v) => setThreshold(v === q.advised ? null : v)} />
            </>
          )}
          <p className="hint">{t("La musique ne bouge pas. Tout s'annule avec Ctrl+Z.")}</p>
          <div className="actions">
            <button className="btn secondary" onClick={close}>{t("Fermer")}</button>
            <button className="btn" disabled={!q.ranges.length} onClick={() => void go()}>{t("Retirer", "action")}</button>
          </div>
        </div>
      )}
    </Modal>
  );
}

/** Le son du film : en couleur ce qui reste, pâle ce qui part. */
function Bars({ q }: { q: Quiet }) {
  const ref = useRef<HTMLCanvasElement>(null);
  const theme = useStore((s) => s.theme);
  useEffect(() => {
    const el = ref.current;
    const ctx = el?.getContext("2d");
    if (!el || !ctx) return;
    const dpr = window.devicePixelRatio || 1;
    const [w, h] = [el.clientWidth, el.clientHeight];
    [el.width, el.height] = [w * dpr, h * dpr];
    ctx.setTransform(dpr, 0, 0, dpr, 0, 0);
    const css = getComputedStyle(el);
    const x = (time: number) => (time / Math.max(1, q.length)) * w;
    ctx.fillStyle = css.getPropertyValue("--accent-pale");
    for (const [a, b] of q.ranges) ctx.fillRect(x(a), 0, Math.max(1, x(b) - x(a)), h);
    const [on, off] = [css.getPropertyValue("--accent"), css.color];
    const step = x(q.span);
    q.bars.forEach((v, i) => {
      const mid = (i + 0.5) * q.span;
      const gone = q.ranges.some(([a, b]) => a <= mid && mid < b);
      const tall = Math.max(1.5, (v / 255) ** 1.6 * (h - 8));
      ctx.fillStyle = gone ? off : on;
      ctx.globalAlpha = gone ? 0.35 : 1;
      ctx.fillRect(i * step, (h - tall) / 2, Math.max(0.7, step - (step > 3 ? 1 : 0)), tall);
    });
  }, [q, theme]);
  return <canvas ref={ref} className="quiet-bars" role="img" aria-label={t("Le son du film")} />;
}

export function Scenes() {
  const [ids] = useState(chosen);
  const [keen, setKeen] = useState(50);
  const [how, setHow] = useState<"cut" | "mark">("cut");
  const list = useAnswer(() => api.scenes(ids, keen / 100), [keen]);
  const go = async () => {
    if (!list) return;
    close();
    const ok = await useStore.getState().edit(how === "cut" ? { op: "splits", times: list, ids } : { op: "add_markers", times: list });
    if (ok) say(`${list.length + 1} ${t("plans trouvés.")}`);
  };
  return (
    <Modal title={t("Séparer les plans")} onClose={close}>
      {!list ? (
        <Progress what="scenes" />
      ) : (
        <div className="form">
          <p className="found">
            <strong className="nums">{list.length + 1}</strong>
            <span>{t(list.length ? "plans dans cette vidéo" : "seul plan dans cette vidéo")}</span>
          </p>
          <Slider label={t("Sensibilité")} value={keen} min={0} max={100} step={5} rest={50} unit=" %" onCommit={setKeen} />
          <Segments
            label={t("Que faire")}
            value={how}
            options={[
              { id: "cut", label: t("Couper à chaque plan") },
              { id: "mark", label: t("Poser des marqueurs") },
            ]}
            onChange={setHow}
          />
          <div className="actions">
            <button className="btn secondary" onClick={close}>{t("Fermer")}</button>
            <button className="btn" disabled={!list.length} onClick={() => void go()}>{t("Appliquer")}</button>
          </div>
        </div>
      )}
    </Modal>
  );
}

/** OpenPics n'est pas là où on l'attend : on peut le montrer. */
export function FindPics({ file }: { file: string }) {
  const pick = async () => {
    const program = await openDialog({ multiple: false, filters: [{ name: "OpenPics", extensions: ["exe"] }] });
    if (typeof program !== "string") return;
    if (await api.picsOpen(file, program)) close();
    else complain(t("Ce programme n'a pas pu s'ouvrir."));
  };
  return (
    <Modal title={t("OpenPics est introuvable")} onClose={close}>
      <div className="form">
      <p>{t("OpenPics est l'éditeur d'images de la même famille, libre lui aussi. S'il est déjà sur cet ordinateur, montrez-le une fois : Vids s'en souviendra.")}</p>
      <p className="hint">{t("L'image est prête. Dès que vous l'enregistrerez dans OpenPics, elle changera dans le film.")}</p>
      <div className="actions">
        <button className="btn secondary" onClick={() => void api.reveal(file)}>{t("Voir le fichier")}</button>
        <button className="btn" onClick={() => void pick()}>{t("Montrer OpenPics…")}</button>
      </div>
      </div>
    </Modal>
  );
}

