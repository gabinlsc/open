import { useRef, useState } from "react";
import { Icon } from "../components/Icons";
import { t } from "../i18n";
import { sequence, useStore } from "../store";
import type { Row } from "./layout";

/** Tête de chaque piste : son nom, et ce qu'on peut faire d'elle. */
export function Headers({ rows, height, expert, onHeight }: { rows: Row[]; height: number; expert: boolean; onHeight: (id: number, h: number) => void }) {
  return (
    <div className="tl-heads" style={{ height: Math.max(height, 40) }}>
      {rows.map((r) => (expert ? <Head key={r.track.id} row={r} onHeight={onHeight} /> : <Plain key={r.track.id} row={r} />))}
    </div>
  );
}

const patch = (id: number, p: object) => void useStore.getState().edit({ op: "patch_track", id, patch: p });

/** Mode Simple : un dessin, et un bouton pour couper le son ou cacher. Une piste verrouillée en mode Expert se déverrouille ici aussi. */
function Plain({ row }: { row: Row }) {
  const { track, video, main } = row;
  if (row.locked.length) {
    return (
      <div className="tl-head plain" style={{ top: row.y, height: row.height }}>
        <button aria-label={t("Déverrouiller")} title={t("Déverrouiller")} onClick={() => row.locked.forEach((id) => patch(id, { locked: false }))}>
          <Icon name="lock" size={20} />
        </button>
      </div>
    );
  }
  const label = track.muted ? (video ? t("Montrer") : t("Remettre le son")) : video ? t("Cacher") : t("Couper le son");
  return (
    <div className="tl-head plain" style={{ top: row.y, height: row.height }}>
      <button className={track.muted ? "off" : ""} aria-pressed={track.muted} aria-label={label} title={label} onClick={() => patch(track.id, { muted: !track.muted })}>
        <Icon name={main ? "film" : video ? "text" : track.muted ? "mute" : "music"} size={20} />
      </button>
    </div>
  );
}

function Head({ row, onHeight }: { row: Row; onHeight: (id: number, h: number) => void }) {
  const { track, video, index } = row;
  const target = useStore((s) => (video ? s.targets.video : s.targets.audio));
  const [name, setName] = useState<string | null>(null);
  const drag = useRef<{ y: number; h: number } | null>(null);
  const code = `${video ? "V" : "A"}${index + 1}`;
  const aimed = target === track.id || (target === null && index === 0);
  const aim = () => {
    const s = useStore.getState();
    s.set({ targets: { ...s.targets, [video ? "video" : "audio"]: index === 0 ? null : track.id } });
  };
  return (
    <div
      className={`tl-head${track.locked ? " locked" : ""}`}
      style={{ top: row.y, height: row.height }}
      onContextMenu={(e) => {
        e.preventDefault();
        useStore.getState().set({ context: { x: e.clientX, y: e.clientY, on: "track", id: track.id } });
      }}
    >
      <button className={aimed ? "aim on" : "aim"} aria-pressed={aimed} title={t("Piste où se posent les médias")} onClick={aim}>
        {code}
      </button>
      {name === null ? (
        <span className="tl-title" title={track.name} onDoubleClick={() => setName(track.name)}>
          {track.name === code ? "" : track.name}
        </span>
      ) : (
        <input
          autoFocus
          value={name}
          aria-label={t("Nom de la piste")}
          onChange={(e) => setName(e.target.value)}
          onBlur={() => {
            if (name.trim() && name !== track.name) patch(track.id, { name: name.trim() });
            setName(null);
          }}
          onKeyDown={(e) => {
            if (e.key === "Enter") e.currentTarget.blur();
            if (e.key === "Escape") setName(null);
          }}
        />
      )}
      <span className="tl-buttons">
        <Tog on={track.locked} icon={track.locked ? "lock" : "unlock"} label={t("Verrouiller")} onClick={() => patch(track.id, { locked: !track.locked })} />
        {video ? (
          <Tog on={track.muted} icon={track.muted ? "hidden" : "eye"} label={t("Cacher")} onClick={() => patch(track.id, { muted: !track.muted })} />
        ) : (
          <>
            <Tog on={track.muted} text="M" label={t("Muet")} onClick={() => patch(track.id, { muted: !track.muted })} />
            <Tog on={track.solo} text="S" label={t("Solo")} onClick={() => patch(track.id, { solo: !track.solo })} />
          </>
        )}
      </span>
      <i
        className="tl-size"
        title={t("Hauteur de la piste")}
        onPointerDown={(e) => {
          drag.current = { y: e.clientY, h: row.height };
          e.currentTarget.setPointerCapture(e.pointerId);
        }}
        onPointerMove={(e) => drag.current && onHeight(track.id, Math.max(26, Math.min(220, drag.current.h + e.clientY - drag.current.y)))}
        onPointerUp={() => (drag.current = null)}
      />
    </div>
  );
}

function Tog({ on, icon, text, label, onClick }: { on: boolean; icon?: "lock" | "unlock" | "eye" | "hidden"; text?: string; label: string; onClick: () => void }) {
  return (
    <button className={on ? "tog on" : "tog"} aria-pressed={on} aria-label={label} title={label} onClick={onClick}>
      {icon ? <Icon name={icon} size={15} /> : text}
    </button>
  );
}

export const trackCount = () => {
  const s = sequence(useStore.getState());
  return s ? s.video.length + s.audio.length : 0;
};
