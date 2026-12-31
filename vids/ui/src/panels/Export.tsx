import { save as saveDialog } from "@tauri-apps/plugin-dialog";
import { useEffect, useState } from "react";
import { api, type ExportSettings, type JobDto } from "../api";
import { Block, Segments } from "../components/Bits";
import { Num, Pick, RatePick } from "../components/Fields";
import type { Captioning } from "../gen/Captioning";
import type { Fit } from "../gen/Fit";
import type { Format } from "../gen/Format";
import type { FrameRate } from "../gen/FrameRate";
import type { Sequence } from "../gen/Sequence";
import { bytes, t, tm } from "../i18n";
import { lengthOf } from "../model";
import { sequence, useStore } from "../store";
import { SECOND, clock } from "../time";

type Use = "youtube" | "tiktok" | "square" | "same";
type Level = "light" | "normal" | "high";

const even = (v: number) => Math.max(16, Math.round(v / 2) * 2);
/** Débit d'image en kbit/s : assez pour que ça ne se voie pas, sans gâcher de place. */
export function bitrate(w: number, h: number, r: FrameRate, level: Level, format: Format = "h264"): number {
  const bits = { light: 0.045, normal: 0.095, high: 0.18 }[level] * (format === "h264" ? 1 : 0.62);
  // Deux fois plus d'images ne demandent pas deux fois plus de place.
  const fps = (r.num / r.den) ** 0.75 * 30 ** 0.25;
  return Math.max(500, Math.round((w * h * fps * bits) / 1000 / 100) * 100);
}

const USES: { id: Use; label: string; w: number; h: number }[] = [
  { id: "youtube", label: "YouTube", w: 16, h: 9 },
  { id: "tiktok", label: "TikTok et Reels", w: 1080, h: 1920 },
  { id: "square", label: "Instagram carré", w: 1080, h: 1080 },
  { id: "same", label: "Format du film", w: 0, h: 0 },
];

/** Taille d'image pour cet usage : YouTube garde la finesse du film, entre 1080 et 2160 lignes. */
export function sizeFor(use: Use, s: { width: number; height: number }): [number, number] {
  if (use === "same") return [even(s.width), even(s.height)];
  if (use === "youtube") {
    const lines = Math.min(s.width, s.height) >= 2000 ? 2160 : Math.min(s.width, s.height) >= 1400 ? 1440 : 1080;
    return [(lines * 16) / 9, lines];
  }
  const u = USES.find((x) => x.id === use)!;
  return [u.w, u.h];
}

const DEFAULT_USE = (s: Sequence): Use => (s.width === s.height ? "square" : s.width < s.height ? "tiktok" : Math.abs(s.width / s.height - 16 / 9) < 0.02 ? "youtube" : "same");

export const EXT: Record<Format, string> = { h264: "mp4", h265: "mp4", av1: "mp4", webm: "webm", prores: "mov", dnxhr: "mov", m4a: "m4a", mp3: "mp3", wav: "wav", flac: "flac", gif: "gif", png: "png" };
const FORMATS: { id: Format; label: string }[] = [
  { id: "h264", label: "MP4 (H.264)" },
  { id: "h265", label: "MP4 (H.265)" },
  { id: "av1", label: "MP4 (AV1)" },
  { id: "webm", label: "WebM (VP9)" },
  { id: "prores", label: "MOV (ProRes)" },
  { id: "dnxhr", label: "MOV (DNxHR)" },
  { id: "gif", label: "GIF animé" },
  { id: "png", label: "Suite d'images PNG" },
  { id: "m4a", label: "Son seul, M4A" },
  { id: "mp3", label: "Son seul, MP3" },
  { id: "wav", label: "Son seul, WAV" },
  { id: "flac", label: "Son seul, FLAC" },
];
const soundOnly = (f: Format) => ["m4a", "mp3", "wav", "flac"].includes(f);
const freeRate = (f: Format) => ["h264", "h265", "av1", "webm"].includes(f);

/** Nom proposé pour le fichier : celui du projet, sans ce que Windows refuse. */
const fileName = (name: string) => (name || t("Mon film")).replace(/[<>:"/\\|?*]/g, "-");

async function choose(settings: ExportSettings): Promise<void> {
  const s = useStore.getState();
  const ext = EXT[settings.format];
  const path = await saveDialog({ defaultPath: `${fileName(s.snapshot?.name ?? "")}.${ext}`, filters: [{ name: ext.toUpperCase(), extensions: [ext] }] });
  if (path) await s.run(() => api.export({ ...settings, path }));
}

function useEstimate(settings: ExportSettings | null, length: number): number {
  const [n, setN] = useState(0);
  const key = JSON.stringify(settings);
  useEffect(() => {
    let alive = true;
    if (settings) void api.estimate(settings, length).then((v) => alive && setN(v)).catch(() => undefined);
    return () => {
      alive = false;
    };
  }, [key, length]);
  return n;
}

const REFRAME: { id: Fit; label: string }[] = [
  { id: "cover", label: "Remplir" },
  { id: "contain", label: "Tout voir" },
  { id: "blur", label: "Fond flou" },
];

const CAPTIONS: { id: Captioning; label: string }[] = [
  { id: "image", label: "Dans l'image" },
  { id: "file", label: "Fichier SRT" },
  { id: "none", label: "Aucun" },
];

/** Où mettre les sous-titres, quand il y en a. */
function CaptionPick({ value, onChange }: { value: Captioning; onChange: (v: Captioning) => void }) {
  return <Segments label={t("Sous-titres")} value={value} options={CAPTIONS.map((c) => ({ id: c.id, label: t(c.label) }))} onChange={onChange} />;
}
const captioned = (s: Sequence | undefined | null) => !!s?.captions.items.length;
const usual = (s: Sequence | undefined | null): Captioning => (s?.captions.hidden ? "none" : "image");

export function ExportSimple() {
  const seq = useStore(sequence);
  const hardware = useStore((s) => s.status?.prefs.hardware ?? true);
  const [picked, setUse] = useState<Use | null>(null);
  const [level, setLevel] = useState<Level>("normal");
  const [reframe, setReframe] = useState<Fit>("cover");
  const [captions, setCaptions] = useState<Captioning>(usual(seq));
  const long = seq ? lengthOf(seq) : 0;
  const use = picked ?? (seq ? DEFAULT_USE(seq) : "youtube");
  const [w, h] = seq ? sizeFor(use, seq) : [1920, 1080];
  const settings: ExportSettings | null = seq && {
    path: "",
    format: "h264",
    width: w,
    height: h,
    rate: seq.rate,
    videoKbps: bitrate(w, h, seq.rate, level),
    audioKbps: level === "light" ? 128 : 192,
    range: null,
    reframe,
    hardware,
    captions,
  };
  const weight = useEstimate(settings, long);
  if (!seq || !settings) return null;
  const other = Math.abs(w / h - seq.width / seq.height) > 0.02;
  return (
    <>
      <Block title={t("Pour où ?")}>
        <div className="uses">
          {USES.map((u) => {
            const [uw, uh] = sizeFor(u.id, seq);
            return (
              <button key={u.id} className={use === u.id ? "use on" : "use"} aria-pressed={use === u.id} onClick={() => setUse(u.id)}>
                <Shape w={uw} h={uh} />
                <strong>{t(u.label)}</strong>
                <span className="nums">{`${uw} × ${uh}`}</span>
              </button>
            );
          })}
        </div>
      </Block>
      {other && (
        <Block title={t("Le film n'a pas cette forme")}>
          <Segments label={t("Cadrage")} value={reframe} options={REFRAME.map((r) => ({ id: r.id, label: t(r.label) }))} onChange={setReframe} />
        </Block>
      )}
      {captioned(seq) && (
        <Block title={t("Sous-titres")}>
          <CaptionPick value={captions} onChange={setCaptions} />
        </Block>
      )}
      <Block title={t("Qualité")}>
        <Segments
          label={t("Qualité")}
          value={level}
          options={[
            { id: "light", label: t("Légère") },
            { id: "normal", label: t("Belle") },
            { id: "high", label: t("Maximale") },
          ]}
          onChange={setLevel}
        />
        <div className="weigh">
          <strong className="nums">{long > 0 ? `≈ ${bytes(weight)}` : "—"}</strong>
          <span className="nums">{clock(long + SECOND / 2)}</span>
        </div>
      </Block>
      <div className="side-go">
        <button className="btn sun big wide" disabled={long === 0} onClick={() => void choose(settings)}>
          {t("Exporter la vidéo")}
        </button>
        <Jobs />
      </div>
    </>
  );
}

const Shape = ({ w, h }: { w: number; h: number }) => {
  const k = 26 / Math.max(w, h);
  return (
    <span className="use-shape" aria-hidden="true">
      <i style={{ width: w * k, height: h * k }} />
    </span>
  );
};

/** File d'export : ce qui tourne, ce qui attend, ce qui est fini. */
export function Jobs() {
  const jobs = useStore((s) => s.jobs);
  if (!jobs.length) return null;
  return (
    <ul className="jobs" aria-label={t("Exports")}>
      {[...jobs].reverse().map((j) => (
        <Job key={j.id} job={j} />
      ))}
    </ul>
  );
}

function Job({ job: j }: { job: JobDto }) {
  const drop = () => void api.exportCancel(j.id);
  const left = j.left === null ? "" : j.left < 5 ? t("presque fini") : `${t("encore")} ${clock(j.left * SECOND)}`;
  return (
    <li className={`job ${j.state}`}>
      <div className="row between">
        <strong title={j.path}>{j.name}</strong>
        <button className="btn ghost small" onClick={drop}>{j.state === "running" ? t("Arrêter") : t("Retirer", "action")}</button>
      </div>
      {j.state === "running" && (
        <>
          <div className="bar" role="progressbar" aria-valuemin={0} aria-valuemax={100} aria-valuenow={Math.round(j.done * 100)}>
            <i style={{ width: `${j.done * 100}%` }} />
          </div>
          <div className="row between hint nums">
            <span>{`${Math.floor(j.done * 100)} %`}</span>
            <span>{left}</span>
          </div>
        </>
      )}
      {j.state === "waiting" && <p className="hint">{t("En attente")}</p>}
      {j.state === "cancelled" && <p className="hint">{t("Arrêté. Aucun fichier n'est resté.")}</p>}
      {j.state === "failed" && <p className="error">{tm(j.error ?? "")}</p>}
      {j.state === "done" && (
        <div className="row between">
          <span className="hint nums">{`${t("Terminé")}, ${bytes(j.bytes)}`}</span>
          <button className="btn secondary small" onClick={() => void api.reveal(j.path)}>{t("Voir le fichier")}</button>
        </div>
      )}
    </li>
  );
}

/** Mode Expert : tout se règle, et on peut remplir la file. */
export function ExportFull() {
  const seq = useStore(sequence);
  const hardware = useStore((s) => s.status?.prefs.hardware ?? true);
  const encoders = useStore((s) => s.catalog?.hardware);
  const [format, setFormat] = useState<Format>("h264");
  const [size, setSize] = useState<[number, number] | null>(null);
  const [rate, setRate] = useState<FrameRate | null>(null);
  const [kbps, setKbps] = useState<number | null>(null);
  const [audio, setAudio] = useState(256);
  const [reframe, setReframe] = useState<Fit>("contain");
  const [captions, setCaptions] = useState<Captioning>(usual(seq));
  const [part, setPart] = useState<"all" | "marks">(seq?.markIn != null || seq?.markOut != null ? "marks" : "all");
  const [fast, setFast] = useState(hardware);
  const [w, h] = size ?? (seq ? [even(seq.width), even(seq.height)] : [1920, 1080]);
  const r = rate ?? seq?.rate ?? { num: 30, den: 1 };
  const long = seq ? lengthOf(seq) : 0;
  const range: [number, number] | null = seq && part === "marks" ? [seq.markIn ?? 0, Math.min(long, seq.markOut ?? long)] : null;
  const length = range ? Math.max(0, range[1] - range[0]) : long;
  const settings: ExportSettings = { path: "", format, width: w, height: h, rate: r, videoKbps: kbps ?? bitrate(w, h, r, "high", format), audioKbps: audio, range, reframe, hardware: fast, captions };
  const weight = useEstimate(settings, length);
  const encoder = encoders?.find(([f]) => f === format)?.[1];
  if (!seq) return null;
  const marked = seq.markIn !== null || seq.markOut !== null;
  return (
    <div className="form export-full">
      <Pick label={t("Format")} value={format} options={FORMATS.map((f) => ({ id: f.id, label: t(f.label) }))} onChange={(f) => {
        setFormat(f);
        // Un GIF en pleine taille pèserait des centaines de mégaoctets.
        if (f === "gif" && seq && !size) {
          const k = Math.min(1, 640 / Math.max(seq.width, seq.height));
          setSize([even(seq.width * k), even(seq.height * k)]);
          setRate({ num: 15, den: 1 });
        } else if (format === "gif") {
          setSize(null);
          setRate(null);
        }
      }} />
      {format === "png" && <p className="hint">{t("Un dossier, et dedans une image par image du film. Sans le son.")}</p>}
      {format === "gif" && <p className="hint">{t("Pour quelques secondes : au-delà, une vidéo pèse bien moins lourd.")}</p>}
      {!soundOnly(format) && (
        <>
          <div className="grid4">
            <Num label={t("Largeur")} value={w} min={16} max={8192} onChange={(v) => setSize([even(v), h])} />
            <Num label={t("Hauteur")} value={h} min={16} max={8192} onChange={(v) => setSize([w, even(v)])} />
            <RatePick value={r} onChange={setRate} />
            {freeRate(format) && <Num label={t("Débit image (kbit/s)")} value={settings.videoKbps} min={100} max={400000} onChange={setKbps} />}
          </div>
          <div className="row wrap">
            {[
              [t("Séquence"), seq.width, seq.height],
              ["4K", 3840, 2160],
              ["1080p", 1920, 1080],
              ["720p", 1280, 720],
              [t("Vertical"), 1080, 1920],
              [t("Carré"), 1080, 1080],
            ].map(([label, x, y]) => (
              <button key={String(label)} type="button" className={w === even(x as number) && h === even(y as number) ? "btn secondary small" : "btn ghost small"} onClick={() => setSize([even(x as number), even(y as number)])}>{label}</button>
            ))}
          </div>
          {Math.abs(w / h - seq.width / seq.height) > 0.02 && <Segments label={t("Cadrage")} value={reframe} options={REFRAME.map((x) => ({ id: x.id, label: t(x.label) }))} onChange={setReframe} />}
        </>
      )}
      {!["wav", "flac", "prores", "dnxhr", "gif", "png"].includes(format) && <Num label={t("Débit son (kbit/s)")} value={audio} min={64} max={512} onChange={setAudio} />}
      {captioned(seq) && (
        <div className="row between">
          {t("Sous-titres")}
          <CaptionPick value={captions} onChange={setCaptions} />
        </div>
      )}
      {marked && (
        <Segments
          label={t("Partie")}
          value={part}
          options={[
            { id: "all", label: t("Tout le montage") },
            { id: "marks", label: t("De l'entrée à la sortie") },
          ]}
          onChange={setPart}
        />
      )}
      {encoder && (
        <label className="inline">
          <input type="checkbox" checked={fast} onChange={(e) => setFast(e.target.checked)} />
          {`${t("Utiliser la carte graphique")} (${encoder})`}
        </label>
      )}
      <div className="weigh">
        <strong className="nums">{length > 0 ? `≈ ${bytes(weight)}` : "—"}</strong>
        <span className="nums">{clock(length + SECOND / 2)}</span>
      </div>
      <button className="btn sun big wide" disabled={length === 0} onClick={() => void choose(settings)}>{t("Ajouter à la file et exporter")}</button>
      <Jobs />
    </div>
  );
}
