import { useEffect, useRef, useState } from "react";
import { levelOutput } from "../actions";
import { api } from "../api";
import { type Owner, useParam } from "../components/Param";
import type { Track } from "../gen/Track";
import { decimal, t } from "../i18n";
import { live } from "../live";
import { head, lastTick, onHead, playing } from "../playhead";
import { sequence, useStore } from "../store";
import { EffectStack } from "./Inspector";

/** Course du curseur : 0 dB aux trois quarts, comme sur une console. */
export const toDb = (p: number) => (p <= 0.001 ? -60 : p >= 0.75 ? ((p - 0.75) / 0.25) * 12 : -60 * (1 - p / 0.75) ** 1.6);
export const fromDb = (db: number) => (db >= 0 ? 0.75 + (Math.min(12, db) / 12) * 0.25 : 0.75 * (1 - (Math.min(60, -db) / 60) ** (1 / 1.6)));

const peakDb = (v: number) => (v > 0 ? 20 * Math.log10(v) : -Infinity);

/** Niveaux gauche et droite, avec la crête qui retombe doucement. Dessinés hors de React. */
function Meter({ read }: { read: () => [number, number] }) {
  const ref = useRef<HTMLCanvasElement>(null);
  const get = useRef(read);
  get.current = read;
  useEffect(() => {
    const hold: [number, number] = [0, 0];
    const shown: [number, number] = [0, 0];
    let last = performance.now();
    const paint = () => {
      const el = ref.current;
      const ctx = el?.getContext("2d");
      if (!el || !ctx) return;
      const now = performance.now();
      const dt = Math.min(0.2, (now - last) / 1000);
      last = now;
      const on = playing() !== null;
      const v = on ? get.current() : ([0, 0] as [number, number]);
      const dpr = window.devicePixelRatio || 1;
      const [w, h] = [Math.max(1, Math.round(el.clientWidth * dpr)), Math.max(1, Math.round(el.clientHeight * dpr))];
      if (el.width !== w || el.height !== h) [el.width, el.height] = [w, h];
      ctx.clearRect(0, 0, w, h);
      const half = (w - dpr) / 2;
      for (const i of [0, 1] as const) {
        shown[i] = Math.max(v[i], shown[i] * 10 ** (-dt));
        hold[i] = Math.max(v[i], hold[i] * 10 ** (-dt * 0.35));
        const x = i * (half + dpr);
        const y = (db: number) => h - fromDb(db) * h;
        ctx.fillStyle = "rgba(128,128,128,.22)";
        ctx.fillRect(x, 0, half, h);
        const top = y(peakDb(shown[i]));
        for (const [from, to, color] of [[-60, -12, "#30a46c"], [-12, -3, "#e8b51c"], [-3, 12, "#e5484d"]] as const) {
          const [a, b] = [Math.max(top, y(to)), from === -60 ? h : y(from)];
          if (b > a) {
            ctx.fillStyle = color;
            ctx.fillRect(x, a, half, b - a);
          }
        }
        if (hold[i] > 0.001) {
          ctx.fillStyle = hold[i] >= 1 ? "#e5484d" : "rgba(128,128,128,.9)";
          ctx.fillRect(x, y(peakDb(hold[i])), half, dpr);
        }
      }
    };
    paint();
    const off = onHead(paint);
    // À l'arrêt, plus rien ne prévient : on laisse retomber.
    const timer = setInterval(() => playing() === null && paint(), 100);
    return () => {
      off();
      clearInterval(timer);
    };
  }, []);
  return <canvas ref={ref} className="meter" aria-hidden="true" />;
}

function Fader({ owner, label }: { owner: Owner; label: string }) {
  const { param, value } = useParam(owner, "gain");
  const [local, setLocal] = useState<number | null>(null);
  const v = local ?? value;
  const op = (db: number) => ({ op: "set" as const, target: owner.target, path: "gain", t: head(), v: Math.round(db * 10) / 10 });
  const commit = () => {
    if (local === null) return;
    void useStore.getState().edit(op(local)).then(() => setLocal(null));
  };
  return (
    <>
      <input
        type="range"
        className={param.keys.length ? "fader-in keyed" : "fader-in"}
        min={0}
        max={1000}
        value={Math.round(fromDb(v) * 1000)}
        aria-label={`${t("Volume")}, ${label}`}
        title={t("Double-clic pour revenir à 0 dB")}
        onChange={(e) => {
          const db = toDb(Number(e.target.value) / 1000);
          setLocal(db);
          void live.push(() => api.preview(op(db), true));
        }}
        onPointerUp={commit}
        onKeyUp={commit}
        onDoubleClick={() => void useStore.getState().edit(op(0)).then(() => setLocal(null))}
      />
      <span className="fader-db nums">{v <= -60 ? "−∞" : decimal(v, 1)}</span>
    </>
  );
}

function Pan({ owner }: { owner: Owner }) {
  const { value } = useParam(owner, "pan");
  const [local, setLocal] = useState<number | null>(null);
  const v = local ?? value;
  const op = (x: number) => ({ op: "set" as const, target: owner.target, path: "pan", t: head(), v: x });
  const commit = () => local !== null && void useStore.getState().edit(op(local)).then(() => setLocal(null));
  return (
    <input
      type="range"
      className="pan"
      min={-1}
      max={1}
      step={0.01}
      value={v}
      aria-label={t("Gauche et droite")}
      title={`${t("Gauche et droite")} : ${Math.abs(v) < 0.01 ? t("au centre") : `${Math.round(Math.abs(v) * 100)} ${v < 0 ? t("à gauche") : t("à droite")}`}`}
      onChange={(e) => {
        const x = Number(e.target.value);
        setLocal(Math.abs(x) < 0.04 ? 0 : x);
        void live.push(() => api.preview(op(x), true));
      }}
      onPointerUp={commit}
      onKeyUp={commit}
      onDoubleClick={() => void useStore.getState().edit(op(0)).then(() => setLocal(null))}
    />
  );
}

const ofTrack = (x: Track): Owner => ({ target: { on: "track", id: x.id }, box: { ...x.bus, effects: x.bus.effects } as Owner["box"] });

/** Une tranche par piste son, et la sortie. */
export function Mixer() {
  const seq = useStore(sequence);
  const [open, setOpen] = useState<number | "master" | null>(null);
  const lufs = useRef<HTMLDListElement>(null);
  useEffect(
    () =>
      onHead(() => {
        const l = lastTick()?.lufs;
        const el = lufs.current;
        if (!el || !l) return;
        const show = (v: number) => (Number.isFinite(v) && v > -99 ? decimal(v, 1) : "–");
        const cells = el.querySelectorAll("dd");
        [l.momentary, l.short, l.integrated, l.peak].forEach((v, i) => cells[i] && (cells[i].textContent = show(v)));
      }),
    [],
  );
  if (!seq) return null;
  const master: Owner = { target: { on: "master" }, box: { ...seq.master, effects: seq.master.effects } as Owner["box"] };
  const patch = (id: number, p: object) => void useStore.getState().edit({ op: "patch_track", id, patch: p });
  const strip = (key: number | "master", name: string, o: Owner, x: Track | null) => (
    <div key={key} className={key === "master" ? "channel master" : "channel"}>
      <strong title={name}>{name}</strong>
      {x ? (
        <span className="row">
          <button className={x.muted ? "tog on" : "tog"} aria-pressed={x.muted} aria-label={t("Muet")} title={t("Muet")} onClick={() => patch(x.id, { muted: !x.muted })}>M</button>
          <button className={x.solo ? "tog on" : "tog"} aria-pressed={x.solo} aria-label={t("Solo")} title={t("Solo")} onClick={() => patch(x.id, { solo: !x.solo })}>S</button>
        </span>
      ) : (
        <span className="tog-gap" />
      )}
      <Pan owner={o} />
      <div className="fader-box">
        <Meter
          read={() => {
            const k = lastTick();
            if (key === "master") return k?.master ?? [0, 0];
            const l = k?.levels.find(([id]) => id === key);
            return l ? [l[1], l[2]] : [0, 0];
          }}
        />
        <Fader owner={o} label={name} />
      </div>
      <button className={open === key ? "btn small" : "btn ghost small"} aria-expanded={open === key} onClick={() => setOpen(open === key ? null : key)}>{`${t("Effets")}${o.box.effects.length ? ` ${o.box.effects.length}` : ""}`}</button>
    </div>
  );
  const chosen = open === "master" ? master : (seq.audio.filter((x) => x.id === open).map(ofTrack)[0] ?? null);
  return (
    <div className="mixer">
      <div className="channels">
        {seq.audio.map((x, i) => strip(x.id, x.name || `A${i + 1}`, ofTrack(x), x))}
        <div className="outs">
        {strip("master", t("Sortie"), master, null)}
        <div className="lufs-box">
        <dl ref={lufs} className="lufs">
          <dt title={t("Sur 0,4 seconde")}>{t("Instant")}</dt>
          <dd className="nums">–</dd>
          <dt title={t("Sur 3 secondes")}>{t("Court")}</dt>
          <dd className="nums">–</dd>
          <dt title={t("Depuis le début de la lecture. Les plateformes visent −14 LUFS.")}>{t("Intégré")}</dt>
          <dd className="nums big">–</dd>
          <dt title={t("Crête vraie, en dBTP")}>{t("Crête")}</dt>
          <dd className="nums">–</dd>
          <dt className="unit">LUFS</dt>
        </dl>
        <select className="adder" aria-label={t("Régler le volume du film")} title={t("Mesure le film entier, puis règle la sortie")} value="" onChange={(e) => void levelOutput(Number(e.target.value))}>
          <option value="" disabled>{t("Régler…")}</option>
          <option value={-14}>{t("Internet, −14 LUFS")}</option>
          <option value={-16}>{t("Podcast, −16 LUFS")}</option>
          <option value={-23}>{t("Télévision, −23 LUFS")}</option>
        </select>
        </div>
        </div>
      </div>
      {chosen && (
        <div className="panel-pad">
          <EffectStack owner={chosen} sound masks={null} />
        </div>
      )}
    </div>
  );
}
