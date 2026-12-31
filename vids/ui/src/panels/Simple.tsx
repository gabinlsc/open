/** Les cinq espaces du mode Simple : Monter, Image, Son, Texte, Exporter. */
import { useEffect, useRef, useState } from "react";
import { api, type Op } from "../api";
import { AUDIO, addTitle, chosen, pickFiles, runAction } from "../actions";
import { Block, Segments, Switch, Swatches, Tile } from "../components/Bits";
import { Icon } from "../components/Icons";
import { ParamSlider, ofClip, type Owner } from "../components/Param";
import { Slider } from "../components/Slider";
import type { Clip } from "../gen/Clip";
import type { Sequence } from "../gen/Sequence";
import type { Track } from "../gen/Track";
import { comma, t } from "../i18n";
import { live } from "../live";
import { findClip, mediaOf, speedOf } from "../model";
import { head, useHead } from "../playhead";
import { current, plans, project, say, sequence, useStore } from "../store";
import { SECOND, ticks } from "../time";
import { onMedia, thumb } from "../timeline/media";
import { Captions } from "./Captions";
import { FxSlider, KeyColor, setData, Steady } from "./Color";
import { ExportSimple } from "./Export";
import { CropTile, FitPick, Flips, peek } from "./Frame";
import { MOODS, PASSAGES, TITLES, moodFilter, type Mood } from "./looks";
import { TitleEditor } from "./Title";
import { VoiceOver } from "./VoiceOver";

const edit = (op: Op) => useStore.getState().edit(op);

export function SimplePanel() {
  const space = useStore((s) => s.space);
  return (
    <aside className="side" aria-label={t("Réglages")}>
      <div className="side-body" key={space}>
        {space === "cut" && <Cut />}
        {space === "image" && <Picture />}
        {space === "sound" && <Sound />}
        {space === "text" && <Text />}
        {space === "export" && <ExportSimple />}
      </div>
    </aside>
  );
}

const Empty = ({ text }: { text: string }) => <p className="hint">{text}</p>;

// ─── Monter ─────────────────────────────────────────────────────────────────

const SHAPES: { id: string; label: string; w: number; h: number }[] = [
  { id: "wide", label: "Paysage", w: 1920, h: 1080 },
  { id: "tall", label: "Vertical", w: 1080, h: 1920 },
  { id: "square", label: "Carré", w: 1080, h: 1080 },
];

function Cut() {
  const seq = useStore(sequence);
  const c = useStore(current);
  const catalog = useStore((s) => s.catalog);
  if (!seq) return null;
  const film = c && findClip(seq, c.id)?.video ? c : null;
  const v = c ? Math.abs(speedOf(c)) : 1;
  const speeds = [
    { id: "0.5", label: comma() === "," ? "0,5×" : "0.5×" },
    { id: "1", label: "1×" },
    { id: "2", label: "2×" },
    { id: "4", label: "4×" },
  ];
  const shape = SHAPES.find((s) => Math.abs(s.w / s.h - seq.width / seq.height) < 0.02)?.id ?? "";
  const cuts = seq.video[0]?.clips.length ?? 0;
  return (
    <>
      <button className="btn sun big wide" onClick={() => void pickFiles()}>
        <Icon name="plus" />
        {t("Ajouter des vidéos")}
      </button>
      <Block title={t("Couper")}>
        <div className="tiles three">
          <Tile icon={<Icon name="scissors" />} label={t("Couper ici")} onClick={() => runAction("clip.split")} />
          <Tile icon={<Icon name="trash" />} label={t("Supprimer")} disabled={!c} onClick={() => runAction("edit.delete")} />
          <Tile icon={<Icon name="duplicate" />} label={t("Dupliquer")} disabled={!c} onClick={() => runAction("edit.duplicate")} />
        </div>
        <button className="btn secondary wide" disabled={!cuts} onClick={() => runAction("sequence.silences")}>{t("Retirer les silences…")}</button>
        <p className="hint">{t("Pour raccourcir un plan, tirez son bord. Pour le déplacer, faites-le glisser.")}</p>
      </Block>
      {film && film.content.kind === "media" && (
        <Block title={t("Vitesse")}>
          <Segments label={t("Vitesse")} value={film.speed.frozen ? "" : String(v)} options={speeds} onChange={(s) => void edit({ op: "speed", ids: chosen(), num: Math.round(Number(s) * 2), den: 2, reversed: film.speed.reversed, ripple: true })} />
          <div className="tiles two">
            <Tile icon={<Icon name="freeze" />} label={t("Figer l'image ici")} onClick={() => runAction("clip.freeze")} />
            <Tile icon={<Icon name="undo" />} label={t("Lire à l'envers")} on={film.speed.reversed} onClick={() => runAction("clip.reverse")} />
          </div>
        </Block>
      )}
      <Block title={t("Passer d'un plan à l'autre")}>
        {cuts < 2 ? (
          <Empty text={t("Il faut au moins deux plans pour ajouter un passage.")} />
        ) : (
          <>
            <div className="tiles three">
              <Passage id={null} label={t("Aucun")} clip={film} />
              {PASSAGES.map((id) => (
                <Passage key={id} id={id} label={t(catalog?.transitions.find((x) => x.id === id)?.label ?? id)} clip={film} />
              ))}
            </div>
            <button className="btn ghost small start" onClick={() => void edit({ op: "transitions_everywhere", transition: film?.transitionOut ?? film?.transitionIn ?? { kind: "dissolve", duration: ticks(0.5) } })}>{t("Le même à chaque coupe")}</button>
          </>
        )}
      </Block>
      <Block title={t("Forme du film")}>
        <div className="tiles three">
          {SHAPES.map((s) => (
            <Tile
              key={s.id}
              icon={<i className="ratio" style={{ width: (22 * s.w) / Math.max(s.w, s.h), height: (22 * s.h) / Math.max(s.w, s.h) }} />}
              label={t(s.label)}
              on={shape === s.id}
              onClick={() => {
                // On garde la finesse du film : 4K reste 4K.
                const k = Math.max(1, Math.min(seq.width, seq.height) / 1080);
                void edit({ op: "patch_sequence", id: seq.id, patch: { width: Math.round((s.w * k) / 2) * 2, height: Math.round((s.h * k) / 2) * 2 } });
              }}
            />
          ))}
        </div>
      </Block>
    </>
  );
}

/** Passage à la fin du plan choisi, ou à la coupe la plus proche. */
function Passage({ id, label, clip }: { id: string | null; label: string; clip: Clip | null }) {
  const seq = useStore(sequence)!;
  const near = useHead((now) => {
    const list = seq.video[0]?.clips ?? [];
    const cuts = list.slice(1);
    return cuts.length ? cuts.reduce((a, b) => (Math.abs(b.start - now) < Math.abs(a.start - now) ? b : a)).id : null;
  });
  const main = seq.video[0]?.clips ?? [];
  const chosenIndex = clip ? main.findIndex((c) => c.id === clip.id) : -1;
  // La coupe d'après le plan choisi ; après le dernier, celle d'avant.
  const next = chosenIndex >= 0 ? (main[chosenIndex + 1] ?? main[chosenIndex]) : main.find((c) => c.id === near);
  if (!next) return null;
  const prev = main[main.findIndex((c) => c.id === next.id) - 1];
  const now = next.transitionIn?.kind ?? prev?.transitionOut?.kind ?? null;
  const op = (kind: string | null): Op => ({ op: "set_transition", ids: [next.id], edge: "start", transition: kind ? { kind, duration: next.transitionIn?.duration ?? prev?.transitionOut?.duration ?? ticks(0.5) } : null });
  return <Tile icon={<PassageArt id={id} />} label={label} on={now === id} onClick={() => void edit(op(id))} />;
}

/** Petit dessin d'un passage : deux plans, l'un remplace l'autre. */
function PassageArt({ id }: { id: string | null }) {
  const a = "M2 3h28v18H2z";
  return (
    <svg className={`passage ${id ?? "none"}`} viewBox="0 0 32 24" width={34} height={25} aria-hidden="true">
      <path className="a" d={a} />
      {id === null && <path className="b" d="M16 3h14v18H16z" />}
      {id === "dissolve" && <path className="b" d="M2 21 30 3v18z" />}
      {id === "black" && <path className="k" d="M12 3h8v18h-8z" />}
      {id === "white" && <path className="w" d="M12 3h8v18h-8z" />}
      {id === "circle" && <circle className="b" cx={16} cy={12} r={7} />}
      {id === "slide_left" && <path className="b" d="M12 6h18v12H12z" />}
      {id === "push_left" && <path className="b" d="M20 3h10v18H20zM16 3h2v18h-2z" />}
      {id === "zoom" && <path className="b" d="M10 8h12v8H10z" />}
      {id === "blur" && <circle className="b" cx={16} cy={12} r={6} />}
    </svg>
  );
}

// ─── Image ──────────────────────────────────────────────────────────────────

function Picture() {
  const compare = useStore((s) => s.compare);
  const p = useStore(project);
  const c = useStore(current);
  const seq = useStore(sequence);
  const f = seq && c ? findClip(seq, c.id) : null;
  if (!c || !f?.video || !seq) return <Empty text={t("Choisissez un plan dans le montage pour régler son image.")} />;
  if (c.content.kind === "title") return <TitleHint />;
  const o = ofClip(c);
  const media = mediaOf(p, c);
  const film = media?.kind === "video";
  const fx = (kind: string) => c.effects.find((e) => e.kind === kind && !e.disabled);
  const toggle = (kind: string, values: Record<string, number> = {}) => void edit(fx(kind) ? { op: "remove_effect", targets: [o.target], effect: null, kind } : { op: "add_effect", targets: [o.target], kind, values, data: {} });
  const touched = c.effects.length > 0;
  const toAll = () => {
    const ids = seq.video.flatMap((x) => x.clips.filter((k) => k.id !== c.id && k.content.kind === "media").map((k) => k.id));
    if (ids.length) void edit({ op: "paste_look", ids, from: c, parts: ["color"] }).then((d) => d && say(`${t("Appliqué à")} ${plans(ids.length)}.`));
  };
  return (
    <>
      <Block title={t("Ambiances")}>
        <Moods clip={c} owner={o} />
      </Block>
      <Block title={t("Lumière et couleur")}>
        <FxSlider owner={o} kind="grade" id="exposure" label={t("Lumière")} />
        <FxSlider owner={o} kind="grade" id="contrast" />
        <FxSlider owner={o} kind="grade" id="saturation" label={t("Couleurs")} />
        <FxSlider owner={o} kind="grade" id="temperature" label={t("Froid ou chaud")} />
        <FxSlider owner={o} kind="grade" id="shadows" label={t("Déboucher les ombres")} />
        {touched && (
          <div className="row">
            <button className={compare ? "btn small" : "btn secondary small"} aria-pressed={compare} onClick={() => runAction("view.compare")}>{t("Avant et après")}</button>
            <button className="btn ghost small" onClick={toAll}>{t("Appliquer à tous les plans")}</button>
          </div>
        )}
      </Block>
      <Block title={t("Cadre")}>
        <FitPick clip={c} />
        <ParamSlider owner={o} path="look.scale" label={t("Zoom")} min={10} max={400} step={1} rest={100} unit=" %" curve={2} />
        <Flips clip={c} />
        <div className="tiles three">
          <CropTile />
          {film && <Tile icon={<Icon name="stabilize" />} label={t("Stabiliser")} on={!!fx("stabilize")} onClick={() => toggle("stabilize")} />}
          <Tile icon={<Icon name="mask" />} label={t("Fond vert")} on={!!fx("key")} onClick={() => (fx("key") ? toggle("key") : void edit(setData(o, "key", { color: "#00b140" })))} />
        </div>
        {fx("stabilize") && <Steady />}
        {fx("key") && (
          <>
            <KeyColor owner={o} fx={fx("key")} />
            <FxSlider owner={o} kind="key" id="tolerance" />
          </>
        )}
      </Block>
      <Block title={t("Finitions")}>
        <div className="tiles three">
          <Tile icon={<Icon name="drop" />} label={t("Flouter")} on={!!fx("blur")} onClick={() => toggle("blur")} />
          <Tile icon={<Icon name="grid" />} label={t("Pixels")} on={!!fx("mosaic")} onClick={() => toggle("mosaic")} />
          <Tile icon={<Icon name="wand" />} label={t("Netteté")} on={!!fx("sharpen")} onClick={() => toggle("sharpen")} />
        </div>
        {fx("blur") && <FxSlider owner={o} kind="blur" id="radius" />}
        {fx("mosaic") && <FxSlider owner={o} kind="mosaic" id="size" />}
        {fx("sharpen") && <FxSlider owner={o} kind="sharpen" id="amount" />}
      </Block>
    </>
  );
}

const TitleHint = () => (
  <>
    <Empty text={t("C'est un titre : ses réglages sont dans l'espace Texte.")} />
    <button className="btn secondary start" onClick={() => useStore.getState().set({ space: "text" })}>{t("Aller à Texte")}</button>
  </>
);

/** Ambiances, avec le plan en vignette. Au survol, l'image du moniteur montre le vrai résultat. */
function Moods({ clip, owner }: { clip: Clip; owner: Owner }) {
  const fx = clip.effects.find((e) => e.kind === "grade");
  const media = clip.content.kind === "media" ? clip.content.media : null;
  const all = (v: Record<string, number>): [string, number][] => ["exposure", "contrast", "highlights", "shadows", "whites", "blacks", "temperature", "tint", "vibrance", "saturation"].map((k) => [k, v[k] ?? 0]);
  const op = (m: Mood | null): Op =>
    !m
      ? { op: "remove_effect", targets: [owner.target], effect: null, kind: "grade" }
      : fx
        ? { op: "set_many", target: owner.target, values: all(m.values).map(([k, v]) => [`effect.${fx.id}.${k}`, v]), t: head() }
        : { op: "add_effect", targets: [owner.target], kind: "grade", values: m.values, data: {} };
  const is = (m: Mood) => !!fx && all(m.values).every(([k, v]) => Math.abs((fx.params[k]?.v ?? 0) - v) < 0.01);
  const timer = useRef<ReturnType<typeof setTimeout> | null>(null);
  const hover = (m: Mood | null) => {
    if (timer.current) clearTimeout(timer.current);
    timer.current = setTimeout(() => (m ? peek(op(m)) : void live.push(() => api.cancel())), m ? 120 : 0);
  };
  useEffect(() => () => void (timer.current && clearTimeout(timer.current)), []);
  return (
    <div className="gallery four" onPointerLeave={() => hover(null)}>
      <button className={!fx ? "shot on" : "shot"} onClick={() => fx && void edit(op(null))}>
        <Frame media={media} at={clip.sourceIn} />
        {t("Aucune")}
      </button>
      {MOODS.map((m) => (
        <button
          key={m.label}
          className={is(m) ? "shot on" : "shot"}
          onPointerEnter={() => hover(m)}
          onClick={() => {
            if (timer.current) clearTimeout(timer.current);
            void edit(op(m));
          }}
        >
          <Frame media={media} at={clip.sourceIn} filter={moodFilter(m.values)} />
          {t(m.label)}
        </button>
      ))}
    </div>
  );
}

/** Vignette d'un média à un instant. */
export function Frame({ media, at, filter }: { media: number | null; at: number; filter?: string }) {
  const ref = useRef<HTMLCanvasElement>(null);
  const kind = useStore((s) => s.snapshot?.project.media.find((m) => m.id === media)?.kind);
  const time = kind === "image" ? 0 : Math.round(at / SECOND) * SECOND;
  useEffect(() => {
    if (media === null || kind === "audio" || kind === undefined) return;
    const paint = () => {
      const b = thumb(media, time, 96);
      const el = ref.current;
      if (!b || !el) return;
      el.width = b.width;
      el.height = b.height;
      el.getContext("2d")?.drawImage(b, 0, 0);
      el.classList.add("ready");
    };
    paint();
    return onMedia(media, paint);
  }, [media, time, kind]);
  return <canvas ref={ref} className="thumb" style={{ filter }} aria-hidden="true" />;
}

// ─── Son ────────────────────────────────────────────────────────────────────

/** Le clip son du plan choisi : lui-même, ou celui qui lui est lié. */
export function soundOf(seq: Sequence, c: Clip | null): Clip | null {
  if (!c) return null;
  const f = findClip(seq, c.id);
  if (f && !f.video) return c;
  return c.link === null ? null : (seq.audio.flatMap((x) => x.clips).find((x) => x.link === c.link) ?? null);
}

function Sound() {
  const seq = useStore(sequence);
  const c = useStore(current);
  if (!seq) return null;
  const heard = soundOf(seq, c);
  const music = seq.audio.filter((x) => x.role === "music" && x.clips.length > 0);
  return (
    <>
      <button className="btn sun big wide" onClick={() => void pickFiles({ mode: "music", at: head() }, AUDIO)}>
        <Icon name="music" />
        {t("Ajouter une musique")}
      </button>
      {heard ? <Voice clip={heard} music={music.some((m) => m.clips.some((x) => x.id === heard.id))} /> : <Empty text={t("Choisissez un plan ou une musique dans le montage pour régler son volume.")} />}
      <Block title={t("Votre voix")}>
        <VoiceOver />
      </Block>
      {music.map((m) => (
        <Music key={m.id} track={m} />
      ))}
      <Master seq={seq} />
    </>
  );
}

function Voice({ clip, music }: { clip: Clip; music: boolean }) {
  const o = ofClip(clip);
  const patch = (p: object) => void edit({ op: "patch", ids: [clip.id], patch: p });
  const muted = clip.disabled;
  const fx = (kind: string) => clip.effects.some((e) => e.kind === kind);
  const toggle = (kind: string, values: Record<string, number>) => void edit(fx(kind) ? { op: "remove_effect", targets: [o.target], effect: null, kind } : { op: "add_effect", targets: [o.target], kind, values, data: {} });
  return (
    <Block title={music ? t("Ce morceau") : t("Le son de ce plan")} action={<Switch label={muted ? t("Remettre le son") : t("Couper le son")} on={!muted} onChange={(on) => patch({ disabled: !on })} />}>
      <ParamSlider owner={o} path="sound.gain" label={t("Volume")} min={-40} max={12} step={0.5} rest={0} unit=" dB" />
      <FadeSlider label={t("Arrivée en douceur")} value={clip.sound.fadeIn} max={clip.duration} onChange={(fadeIn) => patch({ fadeIn })} />
      <FadeSlider label={t("Départ en douceur")} value={clip.sound.fadeOut} max={clip.duration} onChange={(fadeOut) => patch({ fadeOut })} />
      {!music && (
        <div className="tiles two">
          <Tile icon={<Icon name="wand" />} label={t("Nettoyer le bruit")} on={fx("denoise")} onClick={() => toggle("denoise", { amount: 60 })} />
          <Tile icon={<Icon name="mic" />} label={t("Voix plus claire")} on={fx("eq")} onClick={() => toggle("eq", { cut: 90, low_g: -2, mid2_g: 3.5, high_g: 2 })} />
        </div>
      )}
    </Block>
  );
}

export function FadeSlider({ label, value, max, onChange }: { label: string; value: number; max: number; onChange: (t: number) => void }) {
  const top = Math.min(5, max / SECOND);
  return <Slider label={label} value={value / SECOND} min={0} max={Math.max(0.1, top)} step={0.1} unit=" s" onCommit={(v) => onChange(Math.round(v * SECOND))} />;
}

function Music({ track }: { track: Track }) {
  const patch = (p: object) => void edit({ op: "patch_track", id: track.id, patch: p });
  return (
    <Block title={t("La musique")}>
      <div className="row between">
        <span>{t("Baisser quand on parle")}</span>
        <Switch label={t("Baisser quand on parle")} on={track.duck > 0} onChange={(on) => patch({ duck: on ? 12 : 0 })} />
      </div>
      {track.duck > 0 && <Slider label={t("De combien")} value={track.duck} min={3} max={30} step={1} rest={12} unit=" dB" onCommit={(duck) => patch({ duck })} />}
    </Block>
  );
}

/** Volume final : le film entier est mesuré, puis amené au niveau que diffusent les plateformes, sans saturer. */
function Master({ seq }: { seq: Sequence }) {
  const on = seq.master.effects.some((e) => e.kind === "limiter");
  return (
    <Block title={t("Tout le film")}>
      <button className="btn secondary wide" onClick={() => runAction("sequence.level")}>{t("Régler le volume pour Internet")}</button>
      <button className="btn secondary wide" onClick={() => runAction("clip.level")}>{t("Mettre au même volume")}</button>
      {on ? (
        <button className="btn ghost small start" onClick={() => void edit({ op: "remove_effect", targets: [{ on: "master" }], effect: null, kind: "limiter" })}>{t("Revenir au volume d'origine")}</button>
      ) : (
        <p className="hint">{t("À faire en dernier, juste avant d'exporter.")}</p>
      )}
    </Block>
  );
}

// ─── Texte ──────────────────────────────────────────────────────────────────

function Text() {
  const c = useStore(current);
  const [tab, setTab] = useState<"title" | "captions">("title");
  return (
    <>
      <Segments
        label={t("Texte")}
        value={tab}
        options={[
          { id: "title", label: t("Titres") },
          { id: "captions", label: t("Sous-titres") },
        ]}
        onChange={setTab}
      />
      {tab === "captions" ? (
        <Captions />
      ) : c?.content.kind === "title" ? (
        <>
          <button className="btn ghost small start" onClick={() => useStore.getState().select([])}>
            <Icon name="plus" size={16} />
            {t("Un autre titre")}
          </button>
          <TitleEditor clip={c} />
        </>
      ) : c?.content.kind === "shape" ? (
        <ShapeFields clip={c} />
      ) : (
        <Models />
      )}
    </>
  );
}

export function Models() {
  return (
    <>
      <div className="models">
        {TITLES.map((m) => (
          <button key={m.label} className="model" onClick={() => void addTitle({ ...m.title, text: t(m.text) }, m.look, m.length)}>
            <span className="model-art">
              <em
                style={{
                  fontWeight: m.title.weight,
                  fontStyle: m.title.italic ? "italic" : undefined,
                  fontSize: Math.min(t(m.text).length > 14 ? 12.5 : 22, (m.title.size ?? 9) * 1.75),
                  letterSpacing: `${(m.title.tracking ?? -20) / 1000}em`,
                  background: m.title.back,
                  color: m.title.back ? m.title.color : undefined,
                  borderRadius: m.title.back ? (m.title.backRadius ?? 0) / 8 : undefined,
                  padding: m.title.back ? "3px 7px" : undefined,
                  textAlign: m.title.align,
                  lineHeight: m.title.lineHeight ?? 1.1,
                }}
              >
                {t(m.text).split("\n").slice(0, 2).join("\n")}
              </em>
            </span>
            {t(m.label)}
          </button>
        ))}
      </div>
      <Block title={t("Formes")}>
        <Shapes />
      </Block>
    </>
  );
}

const FORMS = [
  ["rect", "rect", "Rectangle"],
  ["ellipse", "ellipse", "Ovale"],
  ["arrow", "shapeArrow", "Flèche"],
  ["star", "star", "Étoile"],
  ["triangle", "triangle", "Triangle"],
] as const;
export function Shapes() {
  const add = (form: (typeof FORMS)[number][0]) =>
    void edit({
      op: "place",
      sources: [{ content: { kind: "shape", shape: { form, width: 30, height: form === "arrow" ? 12 : 30, radius: form === "rect" ? 12 : 0, fill: "#ffc93c", stroke: "", strokeWidth: 0 } }, name: null, from: null, to: null, duration: ticks(4), no_video: false, no_audio: false }],
      at: head(),
      mode: "above",
      video: null,
      audio: null,
      ends: { until: null, back: false, fit: false },
    });
  return (
    <div className="tinies five">
      {FORMS.map(([form, icon, label]) => (
        <button key={form} className="tiny" aria-label={t(label)} title={t(label)} onClick={() => add(form)}>
          <Icon name={icon} size={19} />
        </button>
      ))}
    </div>
  );
}

export function ShapeFields({ clip }: { clip: Clip }) {
  if (clip.content.kind !== "shape") return null;
  const shape = clip.content.shape;
  const op = (p: object): Op => ({ op: "patch", ids: [clip.id], patch: { shape: { ...shape, ...p } } });
  const num = (key: "width" | "height" | "radius" | "strokeWidth", label: string, max: number) => <Slider label={label} value={shape[key]} min={0} max={max} step={0.5} unit=" %" onLive={(v) => api.preview(op({ [key]: v }), true)} onCommit={(v) => edit(op({ [key]: v }))} />;
  return (
    <>
      <Block title={t("Couleur")}>
        <Swatches label={t("Couleur")} value={shape.fill} onChange={(fill) => void edit(op({ fill }))} />
      </Block>
      <Block title={t("Taille")}>
        {num("width", t("Largeur"), 200)}
        {num("height", t("Hauteur"), 200)}
        {shape.form === "rect" && num("radius", t("Arrondi"), 100)}
      </Block>
      <Block title={t("Contour")}>
        {num("strokeWidth", t("Épaisseur"), 20)}
        {shape.strokeWidth > 0 && <Swatches label={t("Contour")} value={shape.stroke || "#1a1a1d"} onChange={(stroke) => void edit(op({ stroke }))} />}
      </Block>
    </>
  );
}

