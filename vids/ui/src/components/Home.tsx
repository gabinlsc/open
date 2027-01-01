import { useEffect, useState } from "react";
import { api, type RecentDto } from "../api";
import { openProject, pickFiles } from "../actions";
import { t } from "../i18n";
import { decodeFrame } from "../frozenFrame";
import { useStore } from "../store";
import { Icon } from "./Icons";

function Recent({ item }: { item: RecentDto }) {
  const [canvas, setCanvas] = useState<HTMLCanvasElement | null>(null);
  useEffect(() => {
    if (!canvas || !item.hasThumb) return;
    void api
      .recentThumb(item.path)
      .then((b) => {
        const f = decodeFrame(b);
        if (!f) return;
        canvas.width = f.width;
        canvas.height = f.height;
        canvas.getContext("2d")?.putImageData(new ImageData(f.data, f.width, f.height), 0, 0);
        canvas.classList.add("ready");
      })
      .catch(() => undefined);
  }, [canvas, item]);
  return (
    <button className="recent" title={item.path} onClick={() => void openProject(item.path)}>
      <span className="recent-image">{item.hasThumb ? <canvas ref={setCanvas} className="thumb" aria-hidden="true" /> : <Icon name="film" size={28} />}</span>
      <span className="recent-name">{item.name}</span>
    </button>
  );
}

/** Sans rien d'ouvert : déposer ses vidéos, ou reprendre un film. */
export function Home() {
  const [list, setList] = useState<RecentDto[]>([]);
  useEffect(() => {
    void api.recents().then(setList).catch(() => undefined);
  }, []);
  return (
    <div className="home">
      <div className="home-in">
        <section className="drop">
          <div className="drop-text">
            <h1>{t("Déposez vos vidéos ici")}</h1>
            <p>{t("Elles se posent à la suite. Il ne reste qu'à couper.")}</p>
            <div className="row">
              <button className="btn sun big" onClick={() => void pickFiles()}>{t("Choisir des vidéos")}</button>
              <button className="btn big on-prune" onClick={() => useStore.getState().set({ started: true })}>{t("Partir de rien")}</button>
            </div>
          </div>
          <svg className="drop-art" viewBox="0 0 200 200" aria-hidden="true">
            <path className="q1" d="M4 4a92 92 0 0 1 92 92H4z" />
            <path className="q2" d="M104 4a92 92 0 0 1 92 92h-92z" />
            <path className="q3" d="M96 104a92 92 0 0 1-92 92v-92z" />
            <path className="q4" d="M196 104a92 92 0 0 1-92 92v-92z" />
          </svg>
        </section>
        {list.length > 0 && (
          <section className="recents" aria-labelledby="h-recents">
            <header>
              <h2 id="h-recents">{t("Reprendre")}</h2>
              <button className="btn ghost small" onClick={() => void api.recentsClear().then(() => setList([]))}>{t("Vider la liste")}</button>
            </header>
            <ul>
              {list.map((r) => (
                <li key={r.path}>
                  <Recent item={r} />
                </li>
              ))}
            </ul>
          </section>
        )}
      </div>
    </div>
  );
}
