import { open as openDialog } from "@tauri-apps/plugin-dialog";
import { useRef, useState } from "react";
import { api, type Op } from "../api";
import { Block, Segments } from "../components/Bits";
import { ParamSlider, useParam, type Owner } from "../components/Param";
import { Slider } from "../components/Slider";
import { addPoint, normalizePoints, type Point } from "../curves";
import type { Effect } from "../gen/Effect";
import type { EffectSpec } from "../gen/EffectSpec";
import type { ParamSpec } from "../gen/ParamSpec";
import { t } from "../i18n";
import { live } from "../live";
import { head } from "../playhead";
import { useStore } from "../store";

const edit = (op: Op) => useStore.getState().edit(op);

/** Réglage d'un effet que le clip n'a peut-être pas encore : y toucher l'ajoute. */
export function FxSlider({ owner, kind, id, label, plain }: { owner: Owner; kind: string; id: string; label?: string; plain?: boolean }) {
  const spec = useStore((s) => s.catalog?.effects.find((e) => e.id === kind)?.params.find((p) => p.id === id));
  const fx = owner.box.effects.find((e) => e.kind === kind);
  if (!spec) return null;
  const range = rangeOf(spec);
  if (fx) return <ParamSlider owner={owner} path={`effect.${fx.id}.${id}`} label={label ?? t(spec.label)} {...range} plain={plain} />;
  const add = (v: number): Op => ({ op: "add_effect", targets: [owner.target], kind, values: { [id]: v }, data: {} });
  return <Slider label={label ?? t(spec.label)} value={spec.default} {...range} onLive={(v) => api.preview(add(v), true)} onCommit={(v) => (v === spec.default ? api.cancel() : edit(add(v)))} />;
}

export const rangeOf = (p: ParamSpec) => ({
  min: p.min,
  max: p.max,
  step: p.step,
  rest: p.default,
  unit: p.unit,
  // Les fréquences et les durées se règlent mieux avec un début de course fin.
  curve: p.unit === " Hz" || p.unit === " ms" ? 2.4 : 1,
});

/** Donnée d'effet qui n'est pas un nombre : courbes, couleur, fichier. */
export function setData(owner: Owner, kind: string, data: Record<string, string>): Op {
  const fx = owner.box.effects.find((e) => e.kind === kind);
  return fx ? { op: "patch_effect", target: owner.target, effect: fx.id, patch: { data, reset: false } } : { op: "add_effect", targets: [owner.target], kind, values: {}, data };
}

const WHEELS: [string, string][] = [
  ["lift", "Ombres"],
  ["gamma", "Tons moyens"],
  ["gain", "Hautes lumières"],
];

/** Trois roues : ombres, tons moyens, hautes lumières. On tire le point vers une couleur ; l'anneau règle la lumière. */
export function Wheels({ owner }: { owner: Owner }) {
  return (
    <div className="wheels">
      {WHEELS.map(([id, label]) => (
        <Wheel key={id} owner={owner} id={id} label={t(label)} />
      ))}
    </div>
  );
}

function Wheel({ owner, id, label }: { owner: Owner; id: string; label: string }) {
  const fx = owner.box.effects.find((e) => e.kind === "wheels");
  const path = (k: string) => `effect.${fx?.id ?? 0}.${id}_${k}`;
  const x = useParam(owner, path("x")).value;
  const y = useParam(owner, path("y")).value;
  const [held, setHeld] = useState<[number, number] | null>(null);
  const disc = useRef<HTMLDivElement>(null);
  const [px, py] = held ?? [x, y];
  const op = (nx: number, ny: number): Op =>
    fx
      ? { op: "set_many", target: owner.target, values: [[path("x"), nx], [path("y"), ny]], t: head() }
      : { op: "add_effect", targets: [owner.target], kind: "wheels", values: { [`${id}_x`]: nx, [`${id}_y`]: ny }, data: {} };
  const at = (e: React.PointerEvent): [number, number] => {
    const r = disc.current!.getBoundingClientRect();
    let [nx, ny] = [((e.clientX - r.left) / r.width) * 2 - 1, 1 - ((e.clientY - r.top) / r.height) * 2];
    const d = Math.hypot(nx, ny);
    if (d > 1) [nx, ny] = [nx / d, ny / d];
    return [Math.round(nx * 100) / 100, Math.round(ny * 100) / 100];
  };
  return (
    <div className="wheel">
      <div
        ref={disc}
        className="disc"
        role="group"
        aria-label={label}
        title={t("Double-clic pour remettre au centre")}
        onPointerDown={(e) => {
          e.currentTarget.setPointerCapture(e.pointerId);
          const p = at(e);
          setHeld(p);
          void live.push(() => api.preview(op(...p), true));
        }}
        onPointerMove={(e) => {
          if (!held) return;
          const p = at(e);
          setHeld(p);
          void live.push(() => api.preview(op(...p), true));
        }}
        onPointerUp={() => {
          if (held) void edit(op(...held)).then(() => setHeld(null));
        }}
        onDoubleClick={() => fx && void edit(op(0, 0))}
      >
        <i style={{ left: `${(px + 1) * 50}%`, top: `${(1 - py) * 50}%` }} />
      </div>
      <FxSlider owner={owner} kind="wheels" id={`${id}_l`} label={label} />
    </div>
  );
}

const CHANNELS = [
  { id: "rgb", label: "Tout", color: "var(--ink)" },
  { id: "r", label: "R", color: "#e5484d" },
  { id: "g", label: "V", color: "#30a46c" },
  { id: "b", label: "B", color: "#3b82f6" },
] as const;

const parse = (s: string | undefined): Point[] => {
  try {
    const v: unknown = JSON.parse(s ?? "");
    if (Array.isArray(v) && v.length > 1) return normalizePoints(v as Point[]);
  } catch {
    /* pas encore de courbe */
  }
  return [[0, 0], [1, 1]];
};

/** Courbe lisse passant par les points, comme celle du moteur (cubique monotone). */
export function smooth(points: Point[], steps = 64): Point[] {
  const n = points.length;
  const d = points.slice(1).map((p, i) => (p[1] - points[i]![1]) / Math.max(1e-6, p[0] - points[i]![0]));
  const m = points.map((_, i) => (i === 0 ? d[0]! : i === n - 1 ? d[n - 2]! : d[i - 1]! * d[i]! <= 0 ? 0 : (d[i - 1]! + d[i]!) / 2));
  for (let i = 0; i < n - 1; i++) {
    if (d[i] === 0) m[i] = m[i + 1] = 0;
    else {
      const [a, b] = [m[i]! / d[i]!, m[i + 1]! / d[i]!];
      const s = a * a + b * b;
      if (s > 9) {
        const k = 3 / Math.sqrt(s);
        m[i] = k * a * d[i]!;
        m[i + 1] = k * b * d[i]!;
      }
    }
  }
  return Array.from({ length: steps + 1 }, (_, k): Point => {
    const x = k / steps;
    if (x <= points[0]![0]) return [x, points[0]![1]];
    if (x >= points[n - 1]![0]) return [x, points[n - 1]![1]];
    const i = points.findIndex((p) => p[0] > x) - 1;
    const [p, q] = [points[i]!, points[i + 1]!];
    const h = q[0] - p[0];
    const u = (x - p[0]) / h;
    const y = (2 * u ** 3 - 3 * u ** 2 + 1) * p[1] + (u ** 3 - 2 * u ** 2 + u) * h * m[i]! + (-2 * u ** 3 + 3 * u ** 2) * q[1] + (u ** 3 - u ** 2) * h * m[i + 1]!;
    return [x, Math.min(1, Math.max(0, y))];
  });
}

export function Curves({ owner }: { owner: Owner }) {
  const fx = owner.box.effects.find((e) => e.kind === "curves");
  const [channel, setChannel] = useState<(typeof CHANNELS)[number]["id"]>("rgb");
  const [held, setHeld] = useState<{ points: Point[]; i: number } | null>(null);
  const box = useRef<SVGSVGElement>(null);
  const points = held?.points ?? parse(fx?.data[channel]);
  const op = (p: Point[]) => setData(owner, "curves", { [channel]: JSON.stringify(p.map(([x, y]) => [Math.round(x * 1000) / 1000, Math.round(y * 1000) / 1000])) });
  const at = (e: React.PointerEvent): Point => {
    const r = box.current!.getBoundingClientRect();
    return [Math.min(1, Math.max(0, (e.clientX - r.left) / r.width)), Math.min(1, Math.max(0, 1 - (e.clientY - r.top) / r.height))];
  };
  const color = CHANNELS.find((c) => c.id === channel)!.color;
  return (
    <div className="curve">
      <Segments label={t("Courbes")} value={channel} options={CHANNELS.map((c) => ({ id: c.id, label: t(c.label) }))} onChange={setChannel} />
      <svg
        ref={box}
        viewBox="0 0 100 100"
        role="group"
        aria-label={t("Courbes")}
        onPointerDown={(e) => {
          e.currentTarget.setPointerCapture(e.pointerId);
          const [x, y] = at(e);
          let list = points;
          let i = list.findIndex((p) => Math.hypot(p[0] - x, p[1] - y) < 0.06);
          if (i < 0) {
            list = addPoint(points, x);
            i = list.findIndex((p) => Math.abs(p[0] - x) < 1e-3);
            if (i < 0) return;
            list = list.map((p, k): Point => (k === i ? [x, y] : p));
          }
          setHeld({ points: list, i });
        }}
        onPointerMove={(e) => {
          if (!held) return;
          const [x, y] = at(e);
          const { points: list, i } = held;
          const last = list.length - 1;
          // Les bouts restent aux bords, un point ne passe pas son voisin.
          const nx = i === 0 ? 0 : i === last ? 1 : Math.min(list[i + 1]![0] - 0.02, Math.max(list[i - 1]![0] + 0.02, x));
          const next = list.map((p, k): Point => (k === i ? [nx, y] : p));
          setHeld({ points: next, i });
          void live.push(() => api.preview(op(next), true));
        }}
        onPointerUp={() => {
          if (held) void edit(op(held.points)).then(() => setHeld(null));
        }}
        onDoubleClick={(e) => {
          const r = box.current!.getBoundingClientRect();
          const [x, y] = [(e.clientX - r.left) / r.width, 1 - (e.clientY - r.top) / r.height];
          const i = points.findIndex((p) => Math.hypot(p[0] - x, p[1] - y) < 0.07);
          if (i > 0 && i < points.length - 1) void edit(op(points.filter((_, k) => k !== i)));
        }}
      >
        <path className="grid" d="M25 0V100M50 0V100M75 0V100M0 25H100M0 50H100M0 75H100M0 100L100 0" />
        <path d={smooth(points).map(([x, y], i) => `${i ? "L" : "M"}${(x * 100).toFixed(1)} ${((1 - y) * 100).toFixed(1)}`).join("")} style={{ stroke: color }} />
        {points.map(([x, y], i) => (
          <circle key={i} cx={x * 100} cy={(1 - y) * 100} r={2.6} style={{ fill: color }} />
        ))}
      </svg>
    </div>
  );
}

const HUES: [string, string, string][] = [
  ["red", "Rouges", "#e5484d"],
  ["orange", "Oranges", "#f2821f"],
  ["yellow", "Jaunes", "#e8c51c"],
  ["green", "Verts", "#30a46c"],
  ["aqua", "Cyans", "#1cb5c4"],
  ["blue", "Bleus", "#3b6cf6"],
  ["purple", "Violets", "#8b5cf6"],
  ["magenta", "Magentas", "#e054b5"],
];

export function Hues({ owner }: { owner: Owner }) {
  const [hue, setHue] = useState("red");
  return (
    <>
      <div className="hues" role="radiogroup" aria-label={t("Teinte à régler")}>
        {HUES.map(([id, label, color]) => (
          <button key={id} role="radio" aria-checked={hue === id} aria-label={t(label)} title={t(label)} className={hue === id ? "on" : ""} style={{ background: color }} onClick={() => setHue(id)} />
        ))}
      </div>
      <FxSlider owner={owner} kind="hues" id={`${hue}_h`} label={t("Teinte")} />
      <FxSlider owner={owner} kind="hues" id={`${hue}_s`} label={t("Saturation")} />
      <FxSlider owner={owner} kind="hues" id={`${hue}_l`} label={t("Luminosité")} />
    </>
  );
}

export function Lut({ owner }: { owner: Owner }) {
  const fx = owner.box.effects.find((e) => e.kind === "lut");
  const path = fx?.data.path;
  const pick = async () => {
    const p = await openDialog({ multiple: false, filters: [{ name: "LUT", extensions: ["cube"] }] });
    if (typeof p === "string") await edit(setData(owner, "lut", { path: p }));
  };
  return (
    <>
      <div className="row between">
        <span className="file-name" title={path}>{path ? (path.split(/[\\/]/).pop() ?? path) : t("Aucune LUT")}</span>
        <button className="btn secondary small" onClick={() => void pick()}>{path ? t("Changer…") : t("Choisir un fichier .cube…")}</button>
      </div>
      {fx && path && <FxSlider owner={owner} kind="lut" id="amount" />}
    </>
  );
}

/** Le corps d'un effet : ses curseurs, ou un outil fait pour lui. */
export function EffectBody({ owner, fx, spec }: { owner: Owner; fx: Effect; spec: EffectSpec }) {
  if (fx.kind === "wheels") return <Wheels owner={owner} />;
  if (fx.kind === "curves") return <Curves owner={owner} />;
  if (fx.kind === "hues") return <Hues owner={owner} />;
  if (fx.kind === "lut") return <Lut owner={owner} />;
  return (
    <>
      {fx.kind === "stabilize" && <Steady />}
      {fx.kind === "key" && <KeyColor owner={owner} fx={fx} />}
      {spec.params.map((p) => (
        <ParamSlider key={p.id} owner={owner} path={`effect.${fx.id}.${p.id}`} label={t(p.label)} {...rangeOf(p)} />
      ))}
    </>
  );
}

/** L'analyse du mouvement se fait en coulisses : on dit où elle en est. */
export function Steady() {
  const done = useStore((s) => s.backstage.steady);
  return done === null ? null : (
    <div className="hint" role="status">
      {`${t("Analyse du mouvement")} ${Math.round(done * 100)} %`}
      <div className="bar">
        <i style={{ width: `${done * 100}%` }} />
      </div>
    </div>
  );
}

/** Couleur du fond à retirer, prise à la pipette dans l'image. */
export function KeyColor({ owner, fx }: { owner: Owner; fx: Effect | undefined }) {
  const picking = useStore((s) => s.handle === "pick");
  const color = fx?.data.color ?? "#00b140";
  return (
    <Block>
      <div className="row between">
        <span className="row">
          <i className="dot" style={{ background: color }} />
          {t("Couleur à retirer")}
        </span>
        <button className={picking ? "btn small" : "btn secondary small"} aria-pressed={picking} onClick={() => useStore.getState().set({ handle: picking ? "transform" : "pick" })}>
          {picking ? t("Cliquez dans l'image") : t("Pipette")}
        </button>
      </div>
      <div className="row">
        {[["#00b140", t("Vert")], ["#0047bb", t("Bleu")]].map(([c, label]) => (
          <button key={c} className={color === c ? "btn secondary small" : "btn ghost small"} onClick={() => void edit(setData(owner, "key", { color: c! }))}>{label}</button>
        ))}
      </div>
    </Block>
  );
}

/** La pipette a touché l'image : la couleur va au fond vert du clip réglé. */
export async function pickColor(owner: Owner, u: number, v: number): Promise<void> {
  const buf = await api.shot("program", 640);
  const view = new DataView(buf);
  const [w, h] = [view.getUint32(0, true), view.getUint32(4, true)];
  const px = new Uint8Array(buf, 8);
  const [x0, y0] = [Math.floor(u * w), Math.floor(v * h)];
  // Moyenne d'un petit carré : un seul pixel porterait le bruit de la caméra.
  const sum = [0, 0, 0];
  let n = 0;
  for (let y = Math.max(0, y0 - 2); y <= Math.min(h - 1, y0 + 2); y++)
    for (let x = Math.max(0, x0 - 2); x <= Math.min(w - 1, x0 + 2); x++) {
      for (let k = 0; k < 3; k++) sum[k]! += px[(y * w + x) * 4 + k]!;
      n++;
    }
  const color = `#${sum.map((c) => Math.round(c / n).toString(16).padStart(2, "0")).join("")}`;
  useStore.getState().set({ handle: "transform" });
  await edit(setData(owner, "key", { color }));
}

