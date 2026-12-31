import { t as tr, tm } from "../i18n";
import { api } from "../api";
import { runAction } from "../actions";
import { activeDoc, useStore } from "../store";
import { ArtboardPanel } from "./ArtboardPanel";
import { Block, Tiny } from "./Bits";
import { useEffect, useRef, useState } from "react";

/** Répartition des tons de l'image, du noir au blanc. */
export function Histogram() {
  const version = useStore((s) => `${s.snapshot?.activeId}|${s.snapshot?.history.position}|${s.snapshot?.layers.map((l) => `${l.thumb}${l.visible}${l.opacity}`).join()}|${s.snapshot?.retouch.params.map((p) => p.value).join()}`);
  const [bins, setBins] = useState<number[] | null>(null);
  const alive = useRef(true);
  useEffect(() => {
    alive.current = true;
    const timer = setTimeout(() => void api.histogram().then((b) => alive.current && setBins(b)).catch(() => undefined), 250);
    return () => {
      alive.current = false;
      clearTimeout(timer);
    };
  }, [version]);
  if (!bins) return <div className="histogram" />;
  const n = bins.length / 3;
  const top = Math.max(1, ...bins.slice(1).filter((_, i) => i % n < n - 2));
  const shape = (c: number) => `M0 60${bins.slice(c * n, (c + 1) * n).map((v, i) => `L${((i / (n - 1)) * 256).toFixed(1)} ${(60 - 58 * Math.min(1, v / top)).toFixed(1)}`).join("")}L256 60z`;
  return (
    <svg className="histogram" viewBox="0 0 256 60" preserveAspectRatio="none" role="img" aria-label={tr("Histogramme")}>
      <path d={shape(0)} fill="#e5484d" />
      <path d={shape(1)} fill="#30a46c" />
      <path d={shape(2)} fill="#3b82f6" />
    </svg>
  );
}

/** Mode Expert : le document entier (taille, plans de travail, repères, historique). */
export function DocumentPanel() {
  const snapshot = useStore((s) => s.snapshot);
  const doc = useStore(activeDoc);
  const run = useStore((s) => s.run);
  if (!snapshot || !doc) return null;
  const { history, guides } = snapshot;
  return (
    <>
      <Block title={doc.name}>
        <p className="hint">{doc.width} × {doc.height} px{doc.path ? <><br />{doc.path}</> : null}</p>
        <div className="row wrap">
          <button className="btn small secondary" onClick={() => runAction("image.resize")}>{tr("Taille de l'image…")}</button>
          <button className="btn small secondary" onClick={() => runAction("image.canvas")}>{tr("Taille de la toile…")}</button>
        </div>
      </Block>
      <Block title={tr("Historique")}>
        <ol className="history">
          <li className={history.position === 0 ? "now" : ""}>
            <button onClick={() => void run(() => api.historyGoto(0))}>{tr("Ouverture")}</button>
          </li>
          {history.names.map((name, i) => (
            <li key={i} className={i === history.position - 1 ? "now" : i >= history.position ? "undone" : ""} aria-current={i === history.position - 1 ? "step" : undefined}>
              <button onClick={() => void run(() => api.historyGoto(i + 1))}>{tm(name)}</button>
            </li>
          ))}
        </ol>
      </Block>
      <ArtboardPanel />
      <Block title={tr("Repères")} action={guides.length > 0 ? <Tiny icon="trash" label={tr("Effacer les repères")} onClick={() => void run(api.guidesClear)} /> : undefined}>
        {guides.length === 0 ? (
          <p className="hint">{tr("Glissez depuis une règle pour créer un repère.")}</p>
        ) : (
          <ul className="guides">
            {guides.map((g) => {
              const label = `${tr(g.axis === "vertical" ? "Vertical" : "Horizontal")}, ${Math.round(g.position * 100) / 100} px`;
              return (
                <li key={g.id}>
                  <span>{label}</span>
                  <Tiny icon="trash" label={`${tr("Supprimer")} ${label}`} onClick={() => void run(() => api.guideRemove(g.id))} />
                </li>
              );
            })}
          </ul>
        )}
      </Block>
    </>
  );
}
