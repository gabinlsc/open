import { useEffect, useState } from "react";
import { t as tr } from "../i18n";
import { api, type RecentDto } from "../api";
import { newPage, openPaths, runAction } from "../actions";
import { useStore } from "../store";
import { Icon } from "./Icons";
import { Thumb } from "./Thumb";

export interface PaperFormat {
  label: string;
  detail: string;
  w: number;
  h: number;
}

export const FORMATS: PaperFormat[] = [
  { label: "Carré", detail: "1080 × 1080", w: 1080, h: 1080 },
  { label: "Portrait", detail: "1080 × 1350", w: 1080, h: 1350 },
  { label: "Story", detail: "1080 × 1920", w: 1080, h: 1920 },
  { label: "Paysage", detail: "1920 × 1080", w: 1920, h: 1080 },
  { label: "Page A4", detail: "2480 × 3508", w: 2480, h: 3508 },
];

/** Feuille aux bonnes proportions. */
const Sheet = ({ w, h, side }: { w: number; h: number; side: number }) => {
  const k = side / Math.max(w, h);
  return (
    <span className="sheet">
      <i style={{ width: w * k, height: h * k }} />
    </span>
  );
};

export function FormatList({ onPick, picked, side = 40 }: { onPick: (f: PaperFormat) => void; picked?: string; side?: number }) {
  return (
    <div className="formats">
      {FORMATS.map((f) => (
        <button key={f.label} className={picked === f.label ? "format on" : "format"} onClick={() => onPick(f)} type="button">
          <Sheet w={f.w} h={f.h} side={side} />
          <strong>{tr(f.label)}</strong>
          <span>{f.detail}</span>
        </button>
      ))}
    </div>
  );
}

function Recents() {
  const [list, setList] = useState<RecentDto[]>([]);
  useEffect(() => {
    void api.recents().then(setList).catch(() => undefined);
  }, []);
  if (list.length === 0) return null;
  const forget = (path: string | null) => void api.recentsClear(path).then(setList).catch(() => undefined);
  return (
    <section className="recents" aria-labelledby="h-recents">
      <header>
        <h2 id="h-recents">{tr("Reprendre")}</h2>
        <button className="btn ghost small" onClick={() => forget(null)}>{tr("Vider la liste")}</button>
      </header>
      <ul>
        {list.map((r) => (
          <li key={r.path}>
            <button
              className="recent"
              title={r.path}
              onClick={() =>
                void openPaths([r.path]).then(() => {
                  // Fichier déplacé ou effacé : il n'a plus rien à faire dans la liste.
                  if (useStore.getState().notice?.kind === "error") forget(r.path);
                })
              }
            >
              <span className="recent-image">{r.hasThumb ? <Thumb id={`recent:${r.path}`} load={() => api.recentThumb(r.path)} /> : <Icon name="image" size={28} />}</span>
              <span className="recent-name">{r.name}</span>
            </button>
          </li>
        ))}
      </ul>
    </section>
  );
}

/** Ce qu'on voit sans image ouverte : déposer une photo, partir d'un format, reprendre. */
export function Home() {
  return (
    <div className="home">
      <div className="home-in">
        <section className="drop">
          <div className="drop-text">
            <h1>{tr("Déposez une photo ici")}</h1>
            <button className="btn sun big" onClick={() => runAction("file.open")}>{tr("Choisir une photo")}</button>
          </div>
          <svg className="drop-art" viewBox="0 0 200 200" aria-hidden="true">
            <path className="q1" d="M96 4v92H4A92 92 0 0 1 96 4z" />
            <path className="q2" d="M104 4a92 92 0 0 1 92 92h-92z" />
            <path className="q3" d="M196 104a92 92 0 0 1-92 92v-92z" />
            <path className="q4" d="M4 104h92v92A92 92 0 0 1 4 104z" />
          </svg>
        </section>
        <Recents />
        <section className="blank" aria-labelledby="h-blank">
          <h2 id="h-blank">{tr("Partir d'une page vide")}</h2>
          <FormatList side={88} onPick={(f) => void newPage(null, f.w, f.h)} />
          <button className="btn ghost small start" onClick={() => runAction("file.new")}>{tr("Autre taille…")}</button>
        </section>
      </div>
    </div>
  );
}
