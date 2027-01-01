import { useCallback, useEffect, useLayoutEffect, useRef, useState } from "react";
import { api } from "../api";
import { ACTIONS, rateOf, runAction, seek, syncLoop, togglePlay } from "../actions";
import { decodeFrame } from "../frozenFrame";
import type { Which } from "../gen/Which";
import { t } from "../i18n";
import { extentOf, lengthOf } from "../model";
import { head, onHead, playing, useHead } from "../playhead";
import { sequence, useStore } from "../store";
import { SECOND, clock, parseTime, timecode } from "../time";
import { Icon, PlayIcon, type IconName } from "./Icons";

/** Où est posé chaque moniteur, pour placer un menu ouvert depuis l'image. */
export const hosts: Record<Which, HTMLElement | null> = { program: null, source: null };

/**
 * Réserve la place de l'image. Elle n'est PAS dans la page : une fenêtre de Windows est posée par-dessus ce <div>,
 * d'où la règle « rien ne recouvre l'image ». Quand un menu s'ouvre, on la remplace par sa copie figée.
 */
export function Screen({ which }: { which: Which }) {
  const host = useRef<HTMLDivElement>(null);
  const frozen = useRef<HTMLCanvasElement>(null);
  const [still, setStill] = useState(false);
  const covered = useStore((s) => s.dialog !== null || s.menuOpen || s.context !== null || s.covered);
  const last = useRef("");

  const measure = useCallback(() => {
    const el = host.current;
    if (!el) return;
    const r = el.getBoundingClientRect();
    const dpr = window.devicePixelRatio || 1;
    const rect = { x: Math.round(r.left * dpr), y: Math.round(r.top * dpr), width: Math.round(r.width * dpr), height: Math.round(r.height * dpr) };
    const key = JSON.stringify(rect) + dpr;
    if (key === last.current) return;
    last.current = key;
    void api.view(which, rect, dpr).catch(() => undefined);
  }, [which]);

  useLayoutEffect(() => {
    hosts[which] = host.current;
    last.current = "";
    measure();
    return () => {
      hosts[which] = null;
      void api.view(which, { x: 0, y: 0, width: 0, height: 0 }, window.devicePixelRatio || 1).catch(() => undefined);
    };
  }, [which, measure]);

  useEffect(() => {
    const ro = new ResizeObserver(measure);
    if (host.current) ro.observe(host.current);
    window.addEventListener("resize", measure);
    // Un panneau voisin change de taille : l'image bouge sans changer de taille elle-même.
    const timer = setInterval(measure, 250);
    return () => {
      ro.disconnect();
      window.removeEventListener("resize", measure);
      clearInterval(timer);
    };
  }, [measure]);

  useEffect(() => {
    let gone = false;
    if (covered) {
      void (async () => {
        try {
          const frame = decodeFrame(await api.snapshot(which));
          const el = frozen.current;
          const ctx = el?.getContext("2d");
          if (!gone && frame && el && ctx) {
            el.width = frame.width;
            el.height = frame.height;
            ctx.putImageData(new ImageData(frame.data, frame.width, frame.height), 0, 0);
            setStill(true);
          }
        } catch {
          /* sans copie, la zone reste vide le temps du menu */
        }
        if (!gone) await api.visible(false).catch(() => undefined);
      })();
    } else {
      void api
        .visible(true)
        .catch(() => undefined)
        // La fenêtre réapparaît d'abord, la copie s'en va ensuite : pas de clignotement.
        .then(() => setTimeout(() => !gone && setStill(false), 60));
    }
    return () => {
      gone = true;
    };
  }, [covered, which]);

  return (
    <div ref={host} className="screen" data-monitor={which} aria-label={which === "program" ? t("Image du montage") : t("Image de la source")}>
      <canvas ref={frozen} hidden={!still} aria-hidden="true" />
    </div>
  );
}

/** Position qu'on peut taper. */
export function Timecode({ which }: { which: Which }) {
  const expert = useStore((s) => s.expert);
  const rate = rateOf(which);
  const shown = useHead((time) => (expert ? timecode(time, rate) : clock(time)), which);
  const [text, setText] = useState<string | null>(null);
  return (
    <input
      className="timecode nums"
      aria-label={t("Position")}
      title={t("Position")}
      value={text ?? shown}
      style={{ width: expert ? "7.2em" : "3.4em" }}
      onFocus={(e) => {
        setText(shown);
        const el = e.currentTarget;
        requestAnimationFrame(() => document.activeElement === el && el.select());
      }}
      onChange={(e) => setText(e.target.value)}
      onBlur={() => {
        const v = text !== null && text !== shown ? parseTime(text, rate, head(which)) : null;
        setText(null);
        if (v !== null) seek(v, which);
      }}
      onKeyDown={(e) => {
        if (e.key === "Enter") e.currentTarget.blur();
        if (e.key === "Escape") {
          setText(null);
          e.currentTarget.blur();
        }
      }}
    />
  );
}

const Go = ({ id, icon, which }: { id: string; icon: IconName; which: Which }) => (
  <button
    className="tiny"
    aria-label={t(ACTIONS[id]!.label)}
    title={t(ACTIONS[id]!.label)}
    onClick={() => {
      useStore.getState().set({ focus: which });
      runAction(id);
    }}
  >
    <Icon name={icon} size={18} />
  </button>
);

function useDuration(which: Which): number {
  return useStore((s) => {
    if (which === "source") return s.snapshot?.project.media.find((m) => m.id === s.source)?.duration ?? 0;
    const q = sequence(s);
    return q ? lengthOf(q) : 0;
  });
}

/** Barre de position sous l'image, avec l'entrée et la sortie. */
function Scrub({ which }: { which: Which }) {
  const bar = useRef<HTMLDivElement>(null);
  const dot = useRef<HTMLElement>(null);
  const long = useDuration(which);
  const box = useStore((s) => (which === "source" ? s.snapshot?.project.media.find((m) => m.id === s.source) : sequence(s)));
  useLayoutEffect(() => {
    const place = () => dot.current && (dot.current.style.left = `${long > 0 ? Math.min(100, (head(which) / long) * 100) : 0}%`);
    place();
    return onHead(place);
  }, [long, which]);
  const go = (e: React.PointerEvent) => {
    const r = bar.current!.getBoundingClientRect();
    seek(Math.max(0, Math.min(1, (e.clientX - r.left) / r.width)) * long, which);
  };
  const part = (v: number | null | undefined, or: number) => ((v ?? or) / Math.max(1, long)) * 100;
  return (
    <div
      ref={bar}
      className="scrub"
      role="slider"
      tabIndex={-1}
      aria-label={t("Position")}
      aria-valuemin={0}
      aria-valuemax={Math.round(long / SECOND)}
      aria-valuenow={Math.round(head(which) / SECOND)}
      onPointerDown={(e) => {
        e.currentTarget.setPointerCapture(e.pointerId);
        useStore.getState().set({ focus: which });
        if (playing(which) !== null) void api.pause();
        go(e);
      }}
      onPointerMove={(e) => e.currentTarget.hasPointerCapture(e.pointerId) && go(e)}
    >
      <s />
      {(box?.markIn != null || box?.markOut != null) && <u style={{ left: `${part(box?.markIn, 0)}%`, right: `${100 - part(box?.markOut, long)}%` }} />}
      <i ref={dot} />
    </div>
  );
}

const QUALITY = [1, 2, 4];
const ZOOMS = [0.25, 0.5, 1, 2];

/** Commandes sous l'image. */
export function Transport({ which }: { which: Which }) {
  const expert = useStore((s) => s.expert);
  const quality = useStore((s) => s.quality);
  const loop = useStore((s) => s.loop);
  const compare = useStore((s) => s.compare);
  const on = useHead(() => playing(which) !== null, which);
  const long = useDuration(which);
  const rate = rateOf(which);
  const [zoom, setZoom] = useState<number | null>(null);
  useEffect(() => {
    const f = (e: Event) => {
      const d = (e as CustomEvent<{ monitor: Which; zoom: number | null }>).detail;
      if (d.monitor === which) setZoom(d.zoom);
    };
    window.addEventListener("monitor-zoom", f);
    return () => window.removeEventListener("monitor-zoom", f);
  }, [which]);
  return (
    <div className="transport">
      <Scrub which={which} />
      <div className="transport-row">
        <div className="transport-side">
          <Timecode which={which} />
        </div>
        <div className="transport-mid">
          {expert && (
            <>
              <Go id="mark.in" icon="markIn" which={which} />
              <Go id="mark.out" icon="markOut" which={which} />
            </>
          )}
          <Go id={expert ? "play.prev_frame" : "play.start"} icon={expert ? "prev" : "start"} which={which} />
          <button
            className="play"
            aria-label={on ? t("Pause") : t("Lire")}
            title={on ? t("Pause") : t("Lire")}
            onClick={() => {
              useStore.getState().set({ focus: which });
              togglePlay(which);
            }}
          >
            <PlayIcon on={on} />
          </button>
          <Go id={expert ? "play.next_frame" : "play.end"} icon={expert ? "next" : "end"} which={which} />
          {expert && which === "source" && (
            <>
              <Go id="source.insert" icon="insert" which="source" />
              <Go id="source.overwrite" icon="overwrite" which="source" />
            </>
          )}
          {expert && which === "program" && (
            <>
              <button
                className={loop ? "tiny on" : "tiny"}
                aria-pressed={loop}
                aria-label={t("Lire en boucle")}
                title={t("Lire en boucle")}
                onClick={() => {
                  useStore.getState().set({ loop: !loop });
                  syncLoop();
                }}
              >
                <Icon name="loop" size={18} />
              </button>
              <Go id="marker.add" icon="marker" which="program" />
              <button className={compare ? "tiny on" : "tiny"} aria-pressed={compare} aria-label={t("Avant et après")} title={t("Avant et après")} onClick={() => runAction("view.compare")}>
                <Icon name="compare" size={18} />
              </button>
            </>
          )}
        </div>
        <div className="transport-side right">
          {expert && (
            <>
              <select
                aria-label={t("Taille à l'écran")}
                title={t("Taille à l'écran")}
                value={zoom === null ? "fit" : ZOOMS.includes(zoom) ? String(zoom) : "other"}
                onChange={(e) => {
                  const v = e.target.value === "fit" ? null : Number(e.target.value);
                  setZoom(v);
                  void api.zoom(which, v);
                }}
              >
                <option value="fit">{t("Ajuster")}</option>
                {ZOOMS.map((z) => (
                  <option key={z} value={z}>{`${z * 100} %`}</option>
                ))}
                {zoom !== null && !ZOOMS.includes(zoom) && <option value="other">{`${Math.round(zoom * 100)} %`}</option>}
              </select>
              {which === "program" && (
                <select
                  aria-label={t("Finesse de l'aperçu")}
                  title={t("Finesse de l'aperçu : l'export est toujours en pleine qualité")}
                  value={quality}
                  onChange={(e) => {
                    const q = Number(e.target.value);
                    useStore.getState().set({ quality: q });
                    void api.prefs({ quality: q });
                  }}
                >
                  {QUALITY.map((q) => (
                    <option key={q} value={q}>{q === 1 ? t("Entière") : `1/${q}`}</option>
                  ))}
                </select>
              )}
            </>
          )}
          <span className="nums length" title={t("Durée")}>{expert ? timecode(long, rate) : clock(long + SECOND / 2)}</span>
        </div>
      </div>
    </div>
  );
}

export function Monitor({ which }: { which: Which }) {
  const focus = useStore((s) => s.focus === which);
  const empty = useStore((s) => {
    if (which === "source") return s.source === null;
    const q = sequence(s);
    return !q || extentOf(q) === 0;
  });
  if (empty && which === "source") {
    return (
      <div className="monitor blank-monitor">
        <p className="hint">{t("Double-cliquez sur un média pour le voir ici et choisir ce que vous en gardez.")}</p>
      </div>
    );
  }
  return (
    <div className={focus ? "monitor focus" : "monitor"} onPointerDownCapture={() => useStore.getState().set({ focus: which })}>
      <Screen which={which} />
      <Transport which={which} />
    </div>
  );
}

