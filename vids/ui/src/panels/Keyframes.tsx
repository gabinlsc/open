import { useLayoutEffect, useMemo, useRef, useState } from "react";
import { api, type Op } from "../api";
import { seek } from "../actions";
import { Tiny } from "../components/Bits";
import { EASES } from "../components/Param";
import type { Clip } from "../gen/Clip";
import type { Ease } from "../gen/Ease";
import type { EffectSpec } from "../gen/EffectSpec";
import type { Param } from "../gen/Param";
import { decimal, t } from "../i18n";
import { live } from "../live";
import { clipsOf, animated, drawn, fromKeyTime, keyTime, valueAt } from "../model";
import { head, onHead } from "../playhead";
import { current, sequence, useStore } from "../store";
import { snapFrame, timecode } from "../time";

const NAMES: Record<string, string> = {
  "look.x": "Position X",
  "look.y": "Position Y",
  "look.scale": "Échelle",
  "look.stretch": "Étirement",
  "look.rotation": "Rotation",
  "look.anchorX": "Ancrage X",
  "look.anchorY": "Ancrage Y",
  "look.opacity": "Opacité",
  "look.cropLeft": "Recadrage gauche",
  "look.cropRight": "Recadrage droite",
  "look.cropTop": "Recadrage haut",
  "look.cropBottom": "Recadrage bas",
  speed: "Vitesse",
  "sound.gain": "Volume",
  "sound.pan": "Gauche et droite",
  x: "Position X",
  y: "Position Y",
  width: "Largeur",
  height: "Hauteur",
  rotation: "Rotation",
  feather: "Bord progressif",
  opacity: "Opacité",
};

function nameOf(c: Clip, path: string, specs: EffectSpec[]): string {
  if (NAMES[path]) return t(NAMES[path]);
  const parts = path.split(".");
  const last = parts[parts.length - 1]!;
  if (parts[0] === "mask") return `${t("Masque")}, ${t(NAMES[last] ?? last)}`;
  const fx = c.effects.find((e) => String(e.id) === parts[1]);
  const spec = specs.find((s) => s.id === fx?.kind);
  const of = parts[2] === "mask" ? `${t("Masque")}, ${t(NAMES[last] ?? last)}` : t(spec?.params.find((p) => p.id === last)?.label ?? last);
  return `${t(spec?.label ?? "")} › ${of}`;
}

const W = 1000;
const H = 260;

/** Courbes des réglages animés du clip choisi : on déplace les clés, on choisit la façon d'aller de l'une à l'autre. */
export function Keyframes() {
  const c = useStore(current);
  const specs = useStore((s) => s.catalog?.effects ?? []);
  const [path, setPath] = useState<string | null>(null);
  const list = useMemo(() => (c ? animated(c) : []), [c]);
  const now = list.find((x) => x.path === path) ?? list[0];
  if (!c || !now)
    return (
      <div className="panel-pad">
        <p className="hint">{t("Aucun réglage animé. Cliquez le losange à côté d'un réglage pour qu'il change au fil du temps.")}</p>
      </div>
    );
  return (
    <div className="keyframes">
      <ul className="rows" role="listbox" aria-label={t("Réglages animés")}>
        {list.map((x) => (
          <li key={x.path}>
            <button role="option" aria-selected={x.path === now.path} className={x.path === now.path ? "row-main on" : "row-main"} onClick={() => setPath(x.path)}>
              <span>{nameOf(c, x.path, specs)}</span>
              <small>{x.param.keys.length}</small>
            </button>
          </li>
        ))}
      </ul>
      <Graph key={`${c.id} ${now.path}`} clip={c} path={now.path} param={now.param} />
    </div>
  );
}

function Graph({ clip: c, path, param }: { clip: Clip; path: string; param: Param }) {
  const seq = useStore(sequence);
  const box = useRef<SVGSVGElement>(null);
  const line = useRef<SVGLineElement>(null);
  const [chosen, setChosen] = useState<number | null>(null);
  const held = useRef<{ from: number; op: Op | null; range: [number, number] } | null>(null);
  const target = { on: "clip" as const, id: c.id };
  const [a, b] = [c.lead, c.lead + c.duration];
  const samples = useMemo(() => Array.from({ length: 201 }, (_, i) => valueAt(param, a + ((b - a) * i) / 200)), [param, a, b]);
  // Pendant un geste, l'échelle ne bouge pas : la clé resterait sous la souris mais tout le reste glisserait.
  const range = useMemo((): [number, number] => {
    const all = [...samples, ...param.keys.map((k) => k.v)];
    const [lo, hi] = [Math.min(...all), Math.max(...all)];
    const pad = Math.max((hi - lo) * 0.15, Math.abs(hi) * 0.02, 0.5);
    return [lo - pad, hi + pad];
  }, [samples, param]);
  const [lo, hi] = held.current?.range ?? range;
  const x = (k: number) => ((k - a) / (b - a)) * W;
  const y = (v: number) => H - ((v - lo) / (hi - lo)) * H;
  useLayoutEffect(() => {
    const place = () => {
      const at = String(x(keyTime(c, head())));
      line.current?.setAttribute("x1", at);
      line.current?.setAttribute("x2", at);
    };
    place();
    return onHead(place);
  });
  if (!seq) return null;
  const at = (e: { clientX: number; clientY: number }): [number, number] => {
    const r = box.current!.getBoundingClientRect();
    const time = a + ((e.clientX - r.left) / r.width) * (b - a);
    return [snapFrame(fromKeyTime(c, Math.max(a, Math.min(b, time))), seq.rate), lo + (1 - (e.clientY - r.top) / r.height) * (hi - lo)];
  };
  const key = param.keys.find((k) => k.t === chosen) ?? param.keys.find((k) => Math.abs(k.t - (chosen ?? -1)) < 1000);
  /** La vitesse variable se règle d'un bloc : toute la courbe part à chaque changement. */
  const real = (op: Op): Op => {
    if (path !== "speed" || !("path" in op)) return op;
    let keys = c.speed.ramp;
    // Le son lié change de vitesse avec l'image.
    const both = clipsOf(seq).filter((x) => x.id === c.id || (c.link !== null && x.link === c.link)).map((x) => x.id);
    const drop = (time: number) => (keys = keys.filter((k) => Math.abs(k.t - keyTime(c, time)) > 1000));
    if (op.op === "set_key") {
      const old = keys.find((k) => Math.abs(k.t - keyTime(c, op.t)) <= 1000);
      drop(op.t);
      keys = [...keys, { t: keyTime(c, op.t), v: op.v / 100, ease: op.ease ?? old?.ease ?? "smooth" }];
    } else if (op.op === "move_key") {
      const old = keys.find((k) => Math.abs(k.t - keyTime(c, op.from)) <= 1000);
      drop(op.from);
      drop(op.to);
      keys = [...keys, { t: keyTime(c, op.to), v: Math.max(1, op.v) / 100, ease: old?.ease ?? "smooth" }];
    } else if (op.op === "remove_key") drop(op.t);
    // Plus de clé : la vitesse redevient normale.
    if (!keys.length) return { op: "speed", ids: both, num: 1, den: 1, reversed: c.speed.reversed, ripple: true };
    return { op: "ramp", ids: both, keys: [...keys].sort((x, y) => x.t - y.t) };
  };
  const edit = (op: Op) => useStore.getState().edit(real(op));
  const ease = (e: Ease) => key && void edit({ op: "set_key", target, path, t: fromKeyTime(c, key.t), v: key.v, ease: e });
  const kind = key ? (typeof key.ease === "object" ? "bezier" : key.ease) : null;
  const next = key ? param.keys[param.keys.indexOf(key) + 1] : undefined;
  const bez = key && typeof key.ease === "object" ? key.ease.bezier : null;
  return (
    <div className="graph">
      <div className="row wrap">
        {key ? (
          <>
            <span className="nums">{`${timecode(fromKeyTime(c, key.t), seq.rate)}  ${decimal(key.v, 1)}`}</span>
            <select value={kind ?? "linear"} aria-label={t("Façon d'aller à la suivante")} title={t("Façon d'aller à la suivante")} onChange={(e) => ease(e.target.value === "bezier" ? { bezier: [0.4, 0, 0.2, 1] } : (e.target.value as Ease))}>
              {EASES.map((o) => (
                <option key={String(o.id)} value={o.id as string}>{t(o.label)}</option>
              ))}
              <option value="bezier">{t("Courbe libre")}</option>
            </select>
            <Tiny icon="trash" label={t("Retirer l'image clé")} onClick={() => void edit({ op: "remove_key", target, path, t: fromKeyTime(c, key.t) }).then(() => setChosen(null))} />
          </>
        ) : (
          <span className="hint">{t("Tirez une clé pour la déplacer. Double-clic pour en ajouter une.")}</span>
        )}
      </div>
      <svg
        ref={box}
        viewBox={`0 0 ${W} ${H}`}
        preserveAspectRatio="none"
        role="group"
        aria-label={t("Courbe")}
        onPointerDown={(e) => {
          if (e.target !== box.current) return;
          setChosen(null);
          seek(at(e)[0], "program");
        }}
        onDoubleClick={(e) => {
          const [time, v] = at(e);
          void edit({ op: "set_key", target, path, t: time, v: Math.round(v * 10) / 10, ease: null });
        }}
      >
        <path className="grid" d={[0.25, 0.5, 0.75].map((k) => `M0 ${H * k}H${W}`).join("")} />
        <line ref={line} className="now" y1={0} y2={H} />
        <path className="line" d={samples.map((v, i) => `${i ? "L" : "M"}${(i / 200) * W} ${y(v).toFixed(1)}`).join("")} />
      </svg>
      {/* Les clés sont hors du dessin étiré : elles restent carrées. */}
      <div className="graph-keys">
        {param.keys.map((k) => (
          <button
            key={k.t}
            className={k === key ? "on" : ""}
            style={{ left: `${(x(k.t) / W) * 100}%`, top: `${(y(k.v) / H) * 100}%` }}
            aria-label={`${timecode(fromKeyTime(c, k.t), seq.rate)}, ${decimal(k.v, 1)}`}
            onPointerDown={(e) => {
              e.currentTarget.setPointerCapture(e.pointerId);
              setChosen(k.t);
              held.current = { from: fromKeyTime(c, k.t), op: null, range };
            }}
            onPointerMove={(e) => {
              const h = held.current;
              if (!h) return;
              const [time, v] = at(e);
              h.op = { op: "move_key", target, path, from: h.from, to: time, v: Math.round((e.shiftKey ? k.v : v) * 10) / 10 };
              const op = h.op;
              void live.push(async () => {
                const s = await api.preview(real(op));
                useStore.getState().set({ ghost: s && drawn(sequence(useStore.getState()) ?? null, s) });
              });
            }}
            onPointerUp={() => {
              const h = held.current;
              held.current = null;
              if (h?.op?.op !== "move_key") return;
              const to = keyTime(c, h.op.to);
              void edit(h.op).then(() => setChosen(to));
            }}
          />
        ))}
        {key && next && bez && [0, 1].map((i) => <Handle key={i} i={i as 0 | 1} from={key} to={next} bez={bez} place={(kt, v) => ({ left: `${(x(kt) / W) * 100}%`, top: `${(y(v) / H) * 100}%` })} at={(e) => { const [time, v] = at(e); return [keyTime(c, time), v]; }} done={(bezier) => ease({ bezier })} />)}
      </div>
    </div>
  );
}

type Bez = [number, number, number, number];
/** Poignée d'une courbe libre. */
function Handle({ i, from, to, bez, place, at, done }: { i: 0 | 1; from: { t: number; v: number }; to: { t: number; v: number }; bez: Bez; place: (t: number, v: number) => React.CSSProperties; at: (e: React.PointerEvent) => [number, number]; done: (b: Bez) => void }) {
  const [local, setLocal] = useState<Bez | null>(null);
  const b = local ?? bez;
  const [u, w] = [b[i * 2]!, b[i * 2 + 1]!];
  // Deux clés de même valeur : la hauteur de la poignée n'aurait pas d'échelle.
  const tall = Math.abs(to.v - from.v) > 1e-6 ? to.v - from.v : 1;
  return (
    <button
      className="bez"
      aria-label={t("Poignée de courbe")}
      style={place(from.t + u * (to.t - from.t), from.v + w * tall)}
      onPointerDown={(e) => {
        e.currentTarget.setPointerCapture(e.pointerId);
        setLocal(bez);
      }}
      onPointerMove={(e) => {
        if (!local) return;
        const [time, v] = at(e);
        const n = [...local] as Bez;
        n[i * 2] = Math.round(Math.max(0, Math.min(1, (time - from.t) / (to.t - from.t))) * 100) / 100;
        n[i * 2 + 1] = Math.round(((v - from.v) / tall) * 100) / 100;
        setLocal(n);
      }}
      onPointerUp={() => {
        if (local) done(local);
        setLocal(null);
      }}
    />
  );
}
