import { useEffect, useRef, useState } from "react";
import { api } from "../api";
import { Block, ColorInput, Segments, Swatches, Tiny } from "../components/Bits";
import { FontPick, Pick, Secs } from "../components/Fields";
import { Icon } from "../components/Icons";
import { ParamSlider, ofClip } from "../components/Param";
import { Slider } from "../components/Slider";
import type { Clip } from "../gen/Clip";
import type { Title } from "../gen/Title";
import { t } from "../i18n";
import { live } from "../live";
import { head } from "../playhead";
import { useStore } from "../store";

const WEIGHTS = [400, 600, 800] as const;

/** Réglages communs aux titres et aux sous-titres. `send` change, `peek` essaie. */
export function TypeFields({ title, send, peek, moves }: { title: Title; send: (p: Partial<Title>) => Promise<unknown>; peek: (p: Partial<Title>) => Promise<unknown>; moves?: boolean }) {
  const catalog = useStore((s) => s.catalog);
  const expert = useStore((s) => s.expert);
  const num = (key: "size" | "tracking" | "lineHeight" | "width" | "backPadding" | "backRadius" | "outlineWidth" | "shadow" | "backOpacity", label: string, min: number, max: number, step: number, rest?: number, unit = "") => (
    <Slider label={label} value={title[key]} min={min} max={max} step={step} rest={rest} unit={unit} onLive={(v) => peek({ [key]: v })} onCommit={(v) => send({ [key]: v })} />
  );
  const enter = [{ id: "", label: t("Aucune") }, ...(catalog?.titleMoves ?? []).map((m) => ({ id: m.id, label: t(m.label) }))];
  return (
    <>
      <Block>
        <FontPick value={title.font} onChange={(font) => void send({ font })} />
        <div className="row between">
          <Segments label={t("Épaisseur")} value={String(WEIGHTS.reduce((a, b) => (Math.abs(b - title.weight) < Math.abs(a - title.weight) ? b : a)))} options={WEIGHTS.map((w) => ({ id: String(w), label: <span style={{ fontWeight: w }}>Aa</span>, title: w === 400 ? t("Fin") : w === 600 ? t("Moyen") : t("Gras") }))} onChange={(w) => void send({ weight: Number(w) })} />
          <Tiny icon="italic" label={t("Italique")} on={title.italic} onClick={() => void send({ italic: !title.italic })} />
          <Segments label={t("Alignement")} value={title.align} options={(["left", "center", "right"] as const).map((a) => ({ id: a, label: <Icon name={a === "left" ? "textLeft" : a === "center" ? "textCenter" : "textRight"} size={16} />, title: a === "left" ? t("À gauche") : a === "center" ? t("Au centre") : t("À droite") }))} onChange={(align) => void send({ align })} />
        </div>
        {num("size", t("Taille"), 1, 40, 0.1)}
        {expert && (
          <>
            {num("tracking", t("Espace entre les lettres"), -100, 300, 1, 0)}
            {num("lineHeight", t("Espace entre les lignes"), 0.7, 2.5, 0.05, 1.1)}
            {num("width", t("Largeur du bloc"), 5, 100, 1, 80, " %")}
          </>
        )}
      </Block>
      <Block title={t("Couleur")}>
        <Swatches label={t("Couleur")} value={title.color} onChange={(color) => void send({ color })} />
      </Block>
      <Block
        title={t("Fond")}
        action={
          <Segments
            label={t("Fond")}
            value={title.back ? "on" : "off"}
            options={[
              { id: "off", label: t("Aucun") },
              { id: "on", label: t("Couleur") },
            ]}
            onChange={(v) => void send({ back: v === "on" ? (title.color === "#1a1a1d" ? "#ffffff" : "#1a1a1d") : "" })}
          />
        }
      >
        {title.back && (
          <>
            <Swatches label={t("Fond")} value={title.back} onChange={(back) => void send({ back })} />
            {num("backOpacity", t("Opacité"), 0, 100, 1, 100, " %")}
            {expert && num("backPadding", t("Marge"), 0, 150, 1, 30)}
            {num("backRadius", t("Arrondi"), 0, 100, 1, 20)}
          </>
        )}
      </Block>
      {expert && (
        <Block title={t("Contour et ombre")}>
          <div className="row between">
            <label className="check">
              <input type="checkbox" checked={title.outline !== ""} onChange={(e) => void send({ outline: e.target.checked ? "#1a1a1d" : "" })} />
              {t("Contour")}
            </label>
            {title.outline && <ColorInput label={t("Couleur du contour")} value={title.outline} onChange={(outline) => void send({ outline })} />}
          </div>
          {title.outline && num("outlineWidth", t("Épaisseur"), 0, 40, 0.5)}
          {num("shadow", t("Ombre"), 0, 100, 1, 0)}
        </Block>
      )}
      {moves && (
        <Block title={t("Animation")}>
          {!title.roll && (
            <div className="grid2">
              <Pick label={t("Arrivée")} value={title.enter} options={enter} onChange={(e) => void send({ enter: e })} />
              <Pick label={t("Départ")} value={title.leave} options={enter} onChange={(e) => void send({ leave: e })} />
              {expert && (
                <>
                  <Secs label={t("Durée d'arrivée")} value={title.enterTime} max={20} onChange={(enterTime) => void send({ enterTime })} />
                  <Secs label={t("Durée du départ")} value={title.leaveTime} max={20} onChange={(leaveTime) => void send({ leaveTime })} />
                </>
              )}
            </div>
          )}
          <label className="check">
            <input type="checkbox" checked={title.roll} onChange={(e) => void send({ roll: e.target.checked })} />
            {t("Faire défiler, comme un générique")}
          </label>
        </Block>
      )}
    </>
  );
}

/** Écrit le titre choisi. */
export function TitleEditor({ clip }: { clip: Clip }) {
  const title = clip.content.kind === "title" ? clip.content.title : null;
  const ask = useStore((s) => s.editText);
  const area = useRef<HTMLTextAreaElement>(null);
  const [text, setText] = useState(title?.text ?? "");
  const pending = useRef<ReturnType<typeof setTimeout> | null>(null);
  const seen = useRef(ask);
  const now = useRef({ clip, text });
  now.current = { clip, text };

  const patch = (p: Partial<Title>) => {
    const c = now.current.clip;
    return { op: "patch" as const, ids: [c.id], patch: { title: { ...(c.content as { title: Title }).title, text: now.current.text, ...p } } };
  };
  const send = (p: Partial<Title>) => useStore.getState().edit(patch(p));
  const peek = (p: Partial<Title>) => api.preview(patch(p), true);

  useEffect(() => {
    if (!pending.current) setText(title?.text ?? "");
  }, [title?.text, clip.id]);
  useEffect(() => {
    if (ask === seen.current) return;
    seen.current = ask;
    area.current?.focus();
    area.current?.select();
  }, [ask]);
  // Ouvert exprès pour écrire.
  useEffect(() => {
    if (ask > 0) requestAnimationFrame(() => (area.current?.focus(), area.current?.select()));
  }, []);

  const commit = () => {
    if (!pending.current) return;
    clearTimeout(pending.current);
    pending.current = null;
    void send({});
  };
  useEffect(() => commit, []);
  if (!title) return null;
  return (
    <>
      <Block>
        <textarea
          ref={area}
          rows={Math.min(6, Math.max(2, text.split("\n").length))}
          aria-label={t("Texte")}
          value={text}
          onChange={(e) => {
            setText(e.target.value);
            now.current.text = e.target.value;
            void live.push(() => peek({}));
            if (pending.current) clearTimeout(pending.current);
            pending.current = setTimeout(commit, 700);
          }}
          onBlur={commit}
        />
      </Block>
      <TypeFields title={title} send={send} peek={peek} moves />
      <Block title={t("Place")}>
        <Places clip={clip} />
        <ParamSlider owner={ofClip(clip)} path="look.scale" label={t("Zoom")} min={10} max={400} step={1} rest={100} unit=" %" curve={2} />
      </Block>
    </>
  );
}

/** Neuf places toutes prêtes. */
export function Places({ clip }: { clip: Clip }) {
  const spots = [-36, 0, 36];
  const [x, y] = [clip.look.x.v, clip.look.y.v];
  const set = (nx: number, ny: number) =>
    void useStore.getState().edit({
      op: "set_many",
      target: { on: "clip", id: clip.id },
      values: [
        ["look.x", nx],
        ["look.y", ny],
      ],
      t: head(),
    });
  const names = [t("En haut"), t("Au milieu"), t("En bas")];
  const sides = [t("à gauche"), t("au centre"), t("à droite")];
  return (
    <div className="anchor-line">
      <span>{t("Où dans l'image")}</span>
      <div className="anchor" role="group" aria-label={t("Où dans l'image")}>
        {spots.map((sy, j) =>
          spots.map((sx, i) => (
            <button key={`${i}${j}`} className={Math.abs(x - sx * 0.8) < 3 && Math.abs(y - sy) < 3 ? "on" : ""} aria-label={`${names[j]}, ${sides[i]}`} title={`${names[j]}, ${sides[i]}`} onClick={() => set(sx * 0.8, sy)} />
          )),
        )}
      </div>
    </div>
  );
}
