import { useEffect, useRef, useState } from "react";
import { runAction, seek } from "../actions";
import { api } from "../api";
import { Block, Switch, Tiny } from "../components/Bits";
import { Icon } from "../components/Icons";
import { Slider } from "../components/Slider";
import type { Caption } from "../gen/Caption";
import { t } from "../i18n";
import { head, useHead } from "../playhead";
import { sequence, useStore } from "../store";
import { parseTime, timecode } from "../time";
import { TypeFields } from "./Title";

const edit = (op: Parameters<typeof api.apply>[0]) => useStore.getState().edit(op);

/** Les sous-titres du film : on écrit, on corrige, on règle leur allure. */
export function Captions() {
  const seq = useStore(sequence);
  const now = useHead((time) => seq?.captions.items.find((c) => c.start <= time && time < c.end)?.id ?? null);
  const [style, setStyle] = useState(false);
  if (!seq) return null;
  const { items, hidden, bottom } = seq.captions;
  const look = { op: "caption_style" as const, style: seq.captions.style, bottom };
  return (
    <>
      <div className="row between">
        <button className="btn secondary small" disabled={now !== null} onClick={() => runAction("caption.add")}>
          <Icon name="plus" size={16} />
          {t("Sous-titre ici")}
        </button>
        <span className="row">
          {t("Afficher")}
          <Switch label={t("Afficher les sous-titres")} on={!hidden} onChange={(on) => void edit({ op: "patch_sequence", id: seq.id, patch: { captionsHidden: !on } })} />
        </span>
      </div>
      {items.length === 0 ? (
        <p className="hint">{t("Placez la tête de lecture où quelqu'un parle, ajoutez un sous-titre et écrivez.")}</p>
      ) : (
        <>
          <ol className="captions">
            {items.map((c) => (
              <Line key={c.id} item={c} on={c.id === now} last={c === items[items.length - 1]} />
            ))}
          </ol>
          <button className="btn ghost small start" aria-expanded={style} onClick={() => setStyle(!style)}>{style ? t("Cacher l'allure") : t("Régler l'allure")}</button>
          {style && (
            <>
              <TypeFields title={seq.captions.style} send={(p) => edit({ ...look, style: { ...look.style, ...p } })} peek={(p) => api.preview({ ...look, style: { ...look.style, ...p } }, true)} />
              <Block title={t("Place")}>
                <Slider label={t("Hauteur dans l'image")} value={bottom} min={0} max={90} step={1} rest={8} unit=" %" onLive={(v) => api.preview({ ...look, bottom: v }, true)} onCommit={(v) => edit({ ...look, bottom: v })} />
              </Block>
            </>
          )}
        </>
      )}
    </>
  );
}

function Line({ item: c, on, last }: { item: Caption; on: boolean; last: boolean }) {
  const rate = useStore((s) => sequence(s)!.rate);
  const [text, setText] = useState(c.text);
  const row = useRef<HTMLLIElement>(null);
  const area = useRef<HTMLTextAreaElement>(null);
  useEffect(() => setText(c.text), [c.text]);
  useEffect(() => {
    if (!on) return;
    row.current?.scrollIntoView({ block: "nearest" });
    // Tout juste ajouté : on écrit tout de suite.
    if (c.text === "") area.current?.focus();
  }, [on]);
  const send = (p: Partial<Caption>) => void edit({ op: "patch_caption", id: c.id, start: c.start, end: c.end, text, ...p });
  const time = (value: number, set: (v: number) => void, label: string) => (
    <input
      key={value}
      className="nums"
      aria-label={label}
      defaultValue={timecode(value, rate)}
      onBlur={(e) => {
        const v = parseTime(e.target.value, rate, value);
        if (v !== null && v !== value) set(v);
        else e.target.value = timecode(value, rate);
      }}
      onKeyDown={(e) => e.key === "Enter" && e.currentTarget.blur()}
    />
  );
  return (
    <li ref={row} className={on ? "on" : ""}>
      <div className="row between">
        <span className="caption-times">
          <button className="tiny" aria-label={t("Aller à ce sous-titre")} title={t("Aller à ce sous-titre")} onClick={() => seek(c.start, "program")}>
            <Icon name="next" size={14} />
          </button>
          {time(c.start, (start) => send({ start }), t("Début"))}
          {time(c.end, (end) => send({ end }), t("Fin"))}
        </span>
        <span className="tinies">
          <Tiny icon="scissors" label={t("Couper en deux")} disabled={text.trim().length < 2} onClick={() => {
            const at = area.current && area.current.selectionStart > 0 && area.current.selectionStart < text.length ? area.current.selectionStart : middle(text);
            const now = head();
            void edit({ op: "split_caption", id: c.id, t: now > c.start && now < c.end ? now : Math.round((c.start + c.end) / 2), at: [...text.slice(0, at)].length });
          }} />
          {!last && <Tiny icon="link" label={t("Joindre au suivant")} onClick={() => void edit({ op: "merge_caption", id: c.id })} />}
          <Tiny icon="trash" label={t("Supprimer")} onClick={() => void edit({ op: "remove_captions", ids: [c.id] })} />
        </span>
      </div>
      <textarea
        ref={area}
        rows={Math.max(1, text.split("\n").length)}
        aria-label={t("Texte du sous-titre")}
        placeholder={t("Écrivez ici")}
        value={text}
        onFocus={() => {
          const now = head();
          if (now < c.start || now >= c.end) seek(c.start, "program");
        }}
        onChange={(e) => setText(e.target.value)}
        onBlur={() => text !== c.text && send({ text })}
      />
    </li>
  );
}

/** Coupe entre deux mots, au plus près du milieu. */
function middle(text: string): number {
  const half = text.length / 2;
  const spaces = [...text.matchAll(/\s/g)].map((m) => m.index);
  return spaces.length ? spaces.reduce((a, b) => (Math.abs(b - half) < Math.abs(a - half) ? b : a)) : Math.floor(half);
}
