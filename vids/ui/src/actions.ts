/** Tout ce que l'utilisateur peut faire, sous un nom : menus, raccourcis, boutons et palette passent par ici. */
import { open as openDialog, save as saveDialog } from "@tauri-apps/plugin-dialog";
import { api, type Op, type Snapshot } from "./api";
import type { Clip } from "./gen/Clip";
import type { Copied } from "./gen/Copied";
import type { Mode } from "./gen/Mode";
import type { Sequence } from "./gen/Sequence";
import type { Source } from "./gen/Source";
import type { Title } from "./gen/Title";
import type { Which } from "./gen/Which";
import { decimal, t } from "./i18n";
import { live } from "./live";
import { clipsOf, endOf, expand, extentOf, findClip, hasAngles, lengthOf, shownClip } from "./model";
import { head, playing, setHead, setSpeed } from "./playhead";
 import { complain, current, isEmpty, say, selectShown, sequence, useStore, type EditTool, type Space, type UiState } from "./store";
import { frameAt, frameLength, snapFrame, ticks, timeOf } from "./time";

const S = () => useStore.getState();
const seq = () => sequence(S());

export const VIDEO = ["mp4", "mov", "mkv", "webm", "m4v", "avi", "mts", "m2ts", "mpg", "mpeg", "3gp", "wmv", "flv", "mxf", "gif"];
export const AUDIO = ["mp3", "wav", "m4a", "aac", "flac", "ogg", "opus", "wma", "aif", "aiff"];
export const IMAGE = ["jpg", "jpeg", "png", "webp", "bmp", "tif", "tiff"];
/** Montages d'autres logiciels. */
export const MONTAGE = ["otio", "xml", "edl"];
export const extOf = (p: string) => /\.([^.\\/]+)$/.exec(p)?.[1]?.toLowerCase() ?? "";
export const nameOf = (p: string) => p.split(/[\\/]/).pop() ?? p;

// ─── Projet ─────────────────────────────────────────────────────────────────

/** Laisse d'abord enregistrer ce qui ne l'est pas. */
function leaving(then: () => void) {
  const s = S();
  if (s.snapshot?.dirty && !isEmpty(s)) s.set({ dialog: { kind: "unsaved", then } });
  else then();
}

function fresh() {
  S().set({ selection: [], picked: [], source: null, ghost: null, targets: { video: null, audio: null }, focus: "timeline", loop: false, space: "cut" });
  setHead("program", 0);
  setHead("source", 0);
}

export async function openProject(path: string): Promise<boolean> {
  const snap = await S().run(() => api.open(path));
  if (!snap) return false;
  opened(snap);
  return true;
}

/** Un projet vient d'arriver : du disque ou d'une copie de secours. */
export function opened(snap: Snapshot): void {
  fresh();
  S().set({ started: true });
  S().apply(snap);
  if (snap.missing.length) S().set({ dialog: { kind: "missing" } });
  fitSoon();
}

export async function save(as = false): Promise<boolean> {
  const s = S();
  let path = as ? null : (s.snapshot?.path ?? null);
  if (!path) {
    const name = s.snapshot?.name || t("Mon film");
    path = await saveDialog({ defaultPath: s.snapshot?.path ?? `${name}.ovid`, filters: [{ name: t("Projet OpenVids"), extensions: ["ovid"] }] });
    if (!path) return false;
  }
  const snap = await s.run(() => api.save(path));
  if (!snap) return false;
  S().apply(snap);
  say(t("Projet enregistré."));
  return true;
}

/** Fichiers déposés ou choisis : un projet s'ouvre, une vidéo se pose. */
export async function takePaths(paths: string[], where?: { mode: Mode; at: number }): Promise<void> {
  const project = paths.find((p) => extOf(p) === "ovid");
  if (project) return leaving(() => void openProject(project));
  const montage = paths.find((p) => MONTAGE.includes(extOf(p)));
  if (montage) return void importMontage(montage);
  const captions = paths.filter((p) => ["srt", "vtt"].includes(extOf(p)));
  const files = paths.filter((p) => !captions.includes(p));
  if (captions[0]) await importCaptions(captions[0]);
  if (!files.length) return;
  const s = S();
  const first = isEmpty(s);
  // Mode Simple : tout se pose à la suite. Mode Expert : dans le panneau Projet, comme sur un banc de montage.
  const place = where ?? (s.expert ? null : { mode: "append" as Mode, at: 0 });
  const r = await s.run(() => api.importFiles(files, place?.mode ?? null, place?.at ?? 0));
  S().set({ importing: null });
  if (!r) return;
  S().set({ started: S().started || r.ids.length > 0, picked: r.ids });
  if (r.select.length) S().select(r.select);
  if (r.failed.length) complain(r.failed.map(([f, why]) => `${f} : ${t(why)}`).join("\n"));
  if (first && r.ids.length) {
    if (place) fitSoon();
    setHead("program", 0);
    void api.seek("program", 0);
  }
}

export async function pickFiles(where?: { mode: Mode; at: number }, only?: string[]): Promise<void> {
  const r = await openDialog({ multiple: true, filters: only ? [{ name: t("Sons"), extensions: only }] : [{ name: t("Vidéos, sons et images"), extensions: [...VIDEO, ...AUDIO, ...IMAGE] }] });
  if (r) await takePaths(Array.isArray(r) ? r : [r], where);
}

// ─── Lecture ────────────────────────────────────────────────────────────────

/** Le moniteur que commandent les touches. */
export const monitor = (): Which => (S().focus === "source" && S().source !== null ? "source" : "program");

function end(which: Which): number {
  const s = S();
  if (which === "source") return s.snapshot?.project.media.find((m) => m.id === s.source)?.duration ?? 0;
  const q = seq();
  return q ? lengthOf(q) : 0;
}

export function rateOf(which: Which) {
  const s = S();
  const m = which === "source" ? s.snapshot?.project.media.find((x) => x.id === s.source) : null;
  return m?.video && m.kind === "video" ? m.video.rate : (seq()?.rate ?? { num: 30, den: 1 });
}

export function seek(time: number, which = monitor()): void {
  const r = rateOf(which);
  const at = Math.max(0, Math.min(timeOf(frameAt(time, r), r), which === "source" ? Math.max(0, end(which) - frameLength(r)) : Infinity));
  setHead(which, at);
  void live.push(() => api.seek(which, at), `seek-${which}`);
}

export function togglePlay(which = monitor()): void {
  if (playing(which) !== null) return void S().run(() => api.pause());
  const s = S();
  const q = seq();
  if (which === "program" && !q) return;
  // Arrivé au bout, on repart du début.
  const last = end(which);
  if (last > 0 && head(which) >= last - 2 * frameLength(rateOf(which))) seek(loopRange(which)?.[0] ?? 0, which);
  void live.settled().then(() => s.run(() => api.play(which, 1)));
}

export function shuttle(dir: 1 | -1): void {
  const which = monitor();
  const now = playing(which);
  const next = now !== null && Math.sign(now) === dir ? Math.min(8, Math.abs(now) * 2) * dir : dir;
  setSpeed(which, next);
  void S().run(() => api.play(which, next));
}

const step = (n: number) => {
  const which = monitor();
  if (playing(which) !== null) void S().run(() => api.pause());
  const r = rateOf(which);
  seek(timeOf(Math.max(0, frameAt(head(which), r) + n), r), which);
};

/** Coupes, marqueurs, début et fin, dans l'ordre. */
export function stops(q: Sequence): number[] {
  const set = new Set<number>([0, lengthOf(q)]);
  for (const c of clipsOf(q)) set.add(c.start).add(endOf(c));
  return [...set].sort((a, b) => a - b);
}
function jump(dir: 1 | -1, list: number[]) {
  const now = snapFrame(head(), rateOf("program"));
  const next = dir > 0 ? list.find((x) => x > now) : list.filter((x) => x < now).pop();
  if (next !== undefined) seek(next, "program");
}

function loopRange(which: Which): [number, number] | null {
  const s = S();
  if (!s.loop) return null;
  const box = which === "source" ? s.snapshot?.project.media.find((m) => m.id === s.source) : seq();
  const last = end(which);
  return last > 0 ? [box?.markIn ?? 0, box?.markOut ?? last] : null;
}
/** À rappeler quand la boucle, les points ou la durée changent. */
export function syncLoop(): void {
  void api.loop("program", loopRange("program")).catch(() => undefined);
}

// ─── Points d'entrée et de sortie ───────────────────────────────────────────

function mark(edge: "in" | "out" | "clear" | "clip"): void {
  const s = S();
  const which = monitor();
  const now = head(which);
  const r = rateOf(which);
  const media = which === "source" ? s.snapshot?.project.media.find((m) => m.id === s.source) : undefined;
  const box = media ?? seq();
  if (!box) return;
  let [a, b] = [box.markIn, box.markOut];
  const here = timeOf(frameAt(now, r), r);
  if (edge === "in") {
    a = here;
    if (b !== null && b <= a) b = null;
  } else if (edge === "out") {
    // L'image montrée est gardée.
    b = here + frameLength(r);
    if (a !== null && a >= b) a = null;
  } else if (edge === "clear") a = b = null;
  else {
    const c = current(s) ?? (seq() ? shownClip(seq()!, now) : null);
    if (!c) return;
    [a, b] = [c.start, endOf(c)];
  }
  void s.edit(media ? { op: "media_marks", id: media.id, markIn: a, markOut: b } : { op: "marks", markIn: a, markOut: b });
}

// ─── Poser ──────────────────────────────────────────────────────────────────

export const mediaSource = (media: number, more: Partial<Source> = {}): Source => ({
  content: { kind: "media", media },
  name: null,
  from: null,
  to: null,
  duration: null,
  no_video: false,
  no_audio: false,
  ...more,
});

/** Une séquence posée dans une autre. Celle des caméras s'ouvre sur la première. */
export const sequenceSource = (q: Sequence): Source => ({ ...mediaSource(0), content: q.multicam ? { kind: "angle", sequence: q.id, angle: 0 } : { kind: "sequence", sequence: q.id } });

export function placeSequence(q: Sequence, mode: Mode): void {
  void S().edit({ op: "place", sources: [sequenceSource(q)], at: timeOf(frameAt(head(), rateOf("program")), rateOf("program")), mode, video: null, audio: null, ends: { until: null, back: false, fit: false } });
}

/** Déplace les autres clips choisis pour que leur son se superpose à celui du premier. */
async function syncClips(): Promise<void> {
  const s = S();
  const q = seq();
  if (!q) return;
  const seen = new Set<number>();
  const clips = chosenClips().filter((c) => c.content.kind === "media" && !seen.has(c.content.media) && seen.add(c.content.media));
  const [first, ...rest] = clips.sort((a, b) => a.start - b.start);
  if (!first || !rest.length) return say(t("Choisissez au moins deux clips qui ont enregistré le même son."));
  const at = await s.run(() => api.align(clips.map((c) => (c.content as { media: number }).media)));
  if (!at) return;
  let lost = 0;
  const zero = (c: Clip) => c.start - c.sourceIn;
  for (const [i, c] of rest.entries()) {
    const to = at[i + 1];
    if (to == null) {
      lost++;
      continue;
    }
    const dt = timeOf(frameAt(zero(first) + to - zero(c) + frameLength(q.rate) / 2, q.rate), q.rate);
    if (dt !== 0) await s.edit({ op: "move", ids: expand(q, [c.id]), dt: Math.max(-c.start, dt), dv: 0, da: 0, insert: false, copy: false });
  }
  if (lost) complain(t("Le son de certains clips ne ressemble pas assez à celui du premier : ils n'ont pas bougé."));
}

/** Amène les clips choisis, ou tous, au même volume perçu. */
async function levelClips(): Promise<void> {
  const q = seq();
  if (!q) return;
  const s = S();
  const wide = s.selection.length ? new Set(expand(q, s.selection)) : null;
  const ids = q.audio.filter((x) => wide || x.role !== "music").flatMap((x) => x.clips.filter((c) => !wide || wide.has(c.id)).map((c) => c.id));
  const n = await s.run(() => api.levelClips(ids, -16));
  if (n) say(t("Tous ces sons ont maintenant le même volume."));
}

/** Mesure le film entier et le règle au niveau voulu. */
export async function levelOutput(target: number): Promise<void> {
  const r = await S().run(() => api.levelOutput(target));
  if (!r) return;
  const near = Math.abs(r[0] - target) < 0.5;
  if (near) say(`${t("Volume du film réglé")} : ${decimal(r[0])} LUFS.`);
  else complain(`${t("Le film est trop faible pour ce niveau. Obtenu")} : ${decimal(r[0])} LUFS.`);
}

/** Des sous-titres viennent d'arriver : les anciens reviennent d'un clic. */
function newCaptions(n: number, had: boolean): void {
  const undo = { label: t("Annuler"), run: () => void S().run(api.undo) };
  S().set({ notice: { kind: "info", text: n > 1 ? `${n} ${t("sous-titres en place.")}` : t("Un sous-titre en place."), ...(had ? { action: undo } : {}) } });
}

export async function importCaptions(path: string): Promise<void> {
  const had = !!seq()?.captions.items.length;
  const n = await S().run(() => api.captionsImport(path));
  if (n) newCaptions(n, had);
}

async function pickCaptions(): Promise<void> {
  const r = await openDialog({ multiple: false, filters: [{ name: t("Sous-titres"), extensions: ["srt", "vtt"] }] });
  if (typeof r === "string") await importCaptions(r);
}

/** Un montage fait ailleurs s'ouvre dans une séquence de plus : ce qui était là reste là. */
async function importMontage(path: string): Promise<void> {
  const snap = await S().run(() => api.montageImport(path));
  if (!snap) return;
  S().set({ started: true });
  S().apply(snap);
  setHead("program", 0);
  if (snap.missing.length) S().set({ dialog: { kind: "missing" } });
  fitSoon();
}

async function pickMontage(): Promise<void> {
  const r = await openDialog({ multiple: false, filters: [{ name: t("Montage d'un autre logiciel"), extensions: MONTAGE }] });
  if (typeof r === "string") await importMontage(r);
}

async function saveCaptions(): Promise<void> {
  const name = (S().snapshot?.name || t("Mon film")).replace(/[<>:"/\\|?*]/g, "-");
  const path = await saveDialog({
    defaultPath: `${name}.srt`,
    filters: [
      { name: "SRT", extensions: ["srt"] },
      { name: "WebVTT", extensions: ["vtt"] },
    ],
  });
  if (path && (await S().run(async () => (await api.captionsExport(path), true)))) say(t("Sous-titres enregistrés."));
}

/** Écrit les sous-titres d'après ce qui est dit. `lang` : code à deux lettres ; vide : la reconnaître. */
export async function transcribe(lang = S().speech): Promise<void> {
  if (S().task !== null) return;
  const had = !!seq()?.captions.items.length;
  S().set({ task: { what: "speech", done: 0 } });
  const n = await S().run(() => api.transcribe(lang || null));
  S().set({ task: null });
  if (n) newCaptions(n, had);
}

/** L'image à retoucher : la photo choisie, sinon celle du film sous la tête de lecture. */
export async function retouch(): Promise<void> {
  const s = S();
  const q = seq();
  const c = current(s);
  const photo = c?.content.kind === "media" && s.snapshot?.project.media.find((m) => c.content.kind === "media" && m.id === c.content.media)?.kind === "image" ? c.id : null;
  if (!q) return;
  const file = await s.run(() => api.picsEdit(photo, timeOf(frameAt(head(), q.rate), q.rate)));
  if (!file || (await api.picsOpen(file))) return;
  s.set({ dialog: { kind: "pics", file } });
}

/** Compose d'avance ce qui se lit mal : entre l'entrée et la sortie, ou partout. */
async function render(): Promise<void> {
  const q = seq();
  if (!q) return;
  const s = S();
  if (s.backstage.renders) return void s.run(api.renderStop);
  const marked = q.markIn !== null || q.markOut !== null;
  const n = await s.run(() => api.render(q.markIn ?? 0, q.markOut ?? extentOf(q), marked));
  if (n === 0) say(t("Tout est déjà prêt : rien à préparer ici."));
}

/** Insertion ou écrasement depuis le moniteur source : montage à trois et quatre points. */
export function placeSource(mode: "insert" | "overwrite", only?: "video" | "audio"): void {
  const s = S();
  const q = seq();
  const media = s.snapshot?.project.media.find((m) => m.id === (s.source ?? s.picked[0]));
  if (!q || !media) return;
  const r = q.rate;
  // Sans point d'entrée dans la source, on cale les deux points de sortie.
  const back = media.markIn === null && media.markOut !== null && q.markIn !== null && q.markOut !== null;
  const four = media.markIn !== null && media.markOut !== null && q.markIn !== null && q.markOut !== null;
  const long = media.markOut !== null || media.markIn !== null || q.markIn !== null ? media : null;
  const length = (long?.markOut ?? media.duration) - (long?.markIn ?? 0);
  const at = q.markIn ?? (q.markOut !== null ? Math.max(0, q.markOut - length) : timeOf(frameAt(head("program"), r), r));
  const source = mediaSource(media.id, { from: media.markIn, to: media.markOut, no_video: only === "audio", no_audio: only === "video" });
  const go = (fit: boolean) =>
    void s
      .edit({ op: "place", sources: [source], at, mode, video: s.targets.video, audio: s.targets.audio, ends: { until: q.markIn !== null ? q.markOut : null, back, fit } })
      .then((d) => (d && q.markIn !== null ? S().edit({ op: "marks", markIn: null, markOut: null }) : null));
  go(four && Math.abs(q.markOut! - q.markIn! - length) > frameLength(r));
}

export function placeMedia(ids: number[], mode: Mode, at = timeOf(frameAt(head(), rateOf("program")), rateOf("program")), video: number | null = null, audio: number | null = null): void {
  void S().edit({ op: "place", sources: ids.map((id) => mediaSource(id)), at, mode, video, audio, ends: { until: null, back: false, fit: false } });
}

export const TITLE: Title = {
  text: "",
  font: "",
  size: 9,
  weight: 800,
  italic: false,
  color: "#ffffff",
  align: "center",
  tracking: -20,
  lineHeight: 1.1,
  width: 80,
  back: "",
  backOpacity: 100,
  backPadding: 30,
  backRadius: 20,
  outline: "",
  outlineWidth: 6,
  shadow: 0,
  enter: "",
  leave: "",
  enterTime: ticks(0.5),
  leaveTime: ticks(0.5),
  roll: false,
};

export async function addTitle(title: Partial<Title>, look: [string, number][] = [], length = 4): Promise<void> {
  const s = S();
  const full: Title = { ...TITLE, text: t("Votre titre"), ...title };
  const source: Source = { content: { kind: "title", title: full }, name: null, from: null, to: null, duration: ticks(length), no_video: false, no_audio: false };
  const at = head();
  const done = await s.edit({ op: "place", sources: [source], at, mode: "above", video: null, audio: null, ends: { until: null, back: false, fit: false } });
  const id = done?.select?.[0];
  if (id === undefined) return;
  if (look.length) await s.edit({ op: "set_many", target: { on: "clip", id }, values: look, t: at });
  S().select([id]);
  // Au milieu de l'arrivée, le titre serait encore invisible.
  const c = findClip(seq(), id)?.clip;
  if (c) seek(c.start + Math.min(c.duration / 2, full.enterTime + frameLength(rateOf("program"))), "program");
  S().set({ editText: S().editText + 1 });
}

export function addAbove(content: Source["content"], length = 5): void {
  void S().edit({ op: "place", sources: [{ content, name: null, from: null, to: null, duration: ticks(length), no_video: false, no_audio: false }], at: head(), mode: "above", video: null, audio: null, ends: { until: null, back: false, fit: false } });
}

// ─── Clips ──────────────────────────────────────────────────────────────────

/** Les clips choisis, avec leurs liés. */
export function chosen(): number[] {
  const q = seq();
  return q ? S().selection.filter((id) => findClip(q, id)) : [];
}
const chosenClips = (): Clip[] => chosen().map((id) => findClip(seq(), id)!.clip);

function split(all: boolean): void {
  const q = seq();
  if (!q) return;
  const now = timeOf(frameAt(head(), q.rate), q.rate);
  const here = (c: Clip) => c.start < now && now < endOf(c);
  const ids = chosen().filter((id) => here(findClip(q, id)!.clip));
  if (!all && ids.length === 0) {
    // Rien de choisi à cet endroit : en Simple on coupe le plan qu'on voit, en Expert les pistes visées.
    const c = shownClip(q, now);
    if (c && here(c)) ids.push(...expand(q, [c.id]));
    else for (const x of clipsOf(q)) if (here(x)) ids.push(...expand(q, [x.id]));
    if (!ids.length) return say(t("Placez la tête de lecture sur un plan pour le couper."));
  }
  const op: Op = { op: "split", t: now, ids: all ? null : [...new Set(ids)] };
  void S().edit(op);
}

export function remove(ripple: boolean): void {
  const s = S();
  if (s.focus === "project" && s.picked.length) return void removeMedia(s.picked);
  const q = seq();
  const ids = chosen();
  if (!q || !ids.length) return;
  void s.edit({ op: "delete", ids, ripple }).then((d) => d && S().select([]));
}

export function removeMedia(ids: number[]): void {
  void S()
    .edit({ op: "remove_media", ids })
    .then((d) => d && S().set({ picked: [], source: ids.includes(S().source ?? -1) ? null : S().source }));
}

/** Rogne le début ou la fin du plan jusqu'à la tête de lecture, et referme. */
function trimToHead(edge: "start" | "end"): void {
  const q = seq();
  if (!q) return;
  const now = timeOf(frameAt(head(), q.rate), q.rate);
  const c = chosenClips().find((x) => x.start < now && now < endOf(x)) ?? shownClip(q, now);
  if (!c || now <= c.start || now >= endOf(c)) return;
  const dt = edge === "start" ? now - c.start : now - endOf(c);
  void S()
    .edit({ op: "trim", ids: expand(q, [c.id]), edge, dt, mode: "ripple" })
    .then((d) => d && edge === "start" && seek(c.start, "program"));
}

function copy(cut: boolean): void {
  const q = seq();
  if (!q) return;
  const clips: Copied[] = chosen().map((id) => {
    const f = findClip(q, id)!;
    return { video: f.video, track: f.index, clip: f.clip };
  });
  if (!clips.length) return;
  S().set({ clipboard: clips });
  if (cut) remove(!S().expert);
}

function paste(insert: boolean): void {
  const s = S();
  if (!s.clipboard.length) return;
  void s.edit({ op: "paste", clips: s.clipboard, at: head(), insert });
}

function transition(sound: boolean): void {
  const q = seq();
  if (!q) return;
  const now = head();
  const half = frameLength(q.rate);
  let targets = chosenClips().filter((c) => (findClip(q, c.id)?.video ?? true) !== sound);
  let edge: "start" | "end" = "end";
  if (!targets.length) {
    // La coupe la plus proche de la tête de lecture.
    const list = (sound ? q.audio : q.video).flatMap((x) => x.clips);
    const near = list.map((c) => ({ c, d: Math.min(Math.abs(c.start - now), Math.abs(endOf(c) - now)) })).sort((a, b) => a.d - b.d)[0];
    if (!near) return;
    targets = [near.c];
    edge = Math.abs(near.c.start - now) <= Math.abs(endOf(near.c) - now) + half ? "start" : "end";
  }
  void S().edit({ op: "set_transition", ids: targets.map((c) => c.id), edge, transition: { kind: sound ? "constant" : "dissolve", duration: ticks(sound ? 0.3 : 0.5) } });
}

export function nudge(frames: number): void {
  const q = seq();
  const ids = chosen();
  if (q && ids.length) void S().edit({ op: "move", ids, dt: timeOf(frames, q.rate), dv: 0, da: 0, insert: false, copy: false });
}

// ─── Vue de la timeline ─────────────────────────────────────────────────────

export const ZOOM = { min: 0.5, max: 4000 };
/** Largeur visible de la timeline, tenue à jour par elle. */
export const view = { width: 1000, scrollTo: null as ((px: number) => void) | null, wanted: false };

export function zoomTo(pps: number): void {
  S().set({ zoom: Math.min(ZOOM.max, Math.max(ZOOM.min, pps)) });
}
export function fit(): void {
  const q = seq();
  const long = q ? extentOf(q) : 0;
  if (long > 0) zoomTo(Math.min(240, (view.width - 48) / (long / ticks(1))));
  view.scrollTo?.(0);
}
/** Tout montrer dès que le montage et la timeline sont là : l'un ou l'autre peut arriver en second. */
export function fitSoon(): void {
  view.wanted = true;
  setTimeout(fitWanted, 60);
}
export function fitWanted(): void {
  const q = seq();
  if (!view.wanted || !view.scrollTo || !q || extentOf(q) === 0) return;
  view.wanted = false;
  fit();
}

// ─── Espaces ────────────────────────────────────────────────────────────────

export function goTo(space: Space): void {
  S().set({ space, handle: "transform", mask: null });
  if (space === "image" || space === "sound") selectShown(space === "image");
}

// ─── Registre ───────────────────────────────────────────────────────────────

export interface Action {
  label: string;
  /** Raccourcis d'origine ; l'utilisateur peut les changer. */
  keys?: string[];
  run: () => void;
  on?: (s: UiState) => boolean;
}

const has = (s: UiState) => !isEmpty(s);
const some = (s: UiState) => s.selection.some((id) => findClip(sequence(s), id));
const tool = (id: EditTool, label: string, key: string): Action => ({ label, keys: [key], run: () => S().set({ tool: id }) });
const captionOf = () => {
  const now = head();
  return seq()?.captions.items.find((c) => c.start <= now && now < c.end);
};

export const ACTIONS: Record<string, Action> = {
  "file.new": { label: "Nouveau projet", keys: ["Ctrl+N"], run: () => leaving(() => void S().run(() => api.newProject("")).then((snap) => snap && (fresh(), S().set({ started: S().expert }), S().apply(snap)))) },
  "file.open": {
    label: "Ouvrir…",
    keys: ["Ctrl+O"],
    run: () =>
      leaving(async () => {
        const p = await openDialog({ multiple: false, filters: [{ name: t("Projet OpenVids"), extensions: ["ovid"] }] });
        if (typeof p === "string") await openProject(p);
      }),
  },
  "file.import": { label: "Ajouter des fichiers…", keys: ["Ctrl+I"], run: () => void pickFiles() },
  "file.montage": { label: "Ouvrir le montage d'un autre logiciel…", run: () => void pickMontage() },
  "file.handoff": { label: "Envoyer à un autre logiciel…", run: () => S().set({ dialog: { kind: "handoff" } }), on: has },
  "file.save": { label: "Enregistrer", keys: ["Ctrl+S"], run: () => void save(), on: has },
  "file.save_as": { label: "Enregistrer sous…", keys: ["Ctrl+Shift+S"], run: () => void save(true), on: has },
  "file.export": { label: "Exporter…", keys: ["Ctrl+M"], run: () => (S().expert ? S().set({ dialog: { kind: "export" } }) : goTo("export")), on: has },
  "file.missing": { label: "Retrouver les fichiers manquants…", run: () => S().set({ dialog: { kind: "missing" } }), on: (s) => (s.snapshot?.missing.length ?? 0) > 0 },

  "edit.undo": { label: "Annuler", keys: ["Ctrl+Z"], run: () => void S().run(api.undo), on: (s) => s.snapshot?.canUndo ?? false },
  "edit.redo": { label: "Rétablir", keys: ["Ctrl+Shift+Z", "Ctrl+Y"], run: () => void S().run(api.redo), on: (s) => s.snapshot?.canRedo ?? false },
  "edit.cut": { label: "Couper vers le presse-papiers", keys: ["Ctrl+X"], run: () => copy(true), on: some },
  "edit.copy": { label: "Copier", keys: ["Ctrl+C"], run: () => copy(false), on: some },
  "edit.paste": { label: "Coller", keys: ["Ctrl+V"], run: () => paste(!S().expert), on: (s) => s.clipboard.length > 0 },
  "edit.paste_insert": { label: "Coller en insérant", keys: ["Ctrl+Shift+V"], run: () => paste(true), on: (s) => s.clipboard.length > 0 },
  "edit.paste_look": { label: "Coller les réglages…", keys: ["Ctrl+Alt+V"], run: () => S().set({ dialog: { kind: "pasteLook" } }), on: (s) => s.clipboard.length > 0 && some(s) },
  "edit.duplicate": {
    label: "Dupliquer",
    run: () => {
      const q = seq();
      const clips = chosenClips();
      if (!q || !clips.length) return;
      const dt = Math.max(...clips.map(endOf)) - Math.min(...clips.map((c) => c.start));
      void S().edit({ op: "move", ids: chosen(), dt, dv: 0, da: 0, insert: true, copy: true });
    },
    on: some,
  },
  "edit.delete": { label: "Supprimer", keys: ["Delete", "Backspace"], run: () => remove(!S().expert), on: (s) => some(s) || (s.focus === "project" && s.picked.length > 0) },
  "edit.ripple_delete": { label: "Supprimer et refermer", keys: ["Shift+Delete", "Shift+Backspace"], run: () => remove(true), on: some },
  "edit.select_all": { label: "Tout choisir", keys: ["Ctrl+A"], run: () => (S().focus === "project" ? S().set({ picked: S().snapshot?.project.media.map((m) => m.id) ?? [] }) : S().select(seq() ? clipsOf(seq()!).map((c) => c.id) : [])), on: has },
  "edit.select_none": { label: "Ne rien choisir", keys: ["Ctrl+Shift+A", "Escape"], run: () => S().select([]), on: some },
  "edit.select_track": {
    label: "Choisir tout ce qui suit",
    keys: ["Shift+A"],
    run: () => {
      const now = head();
      S().select(clipsOf(seq()!).filter((c) => endOf(c) > now).map((c) => c.id));
    },
    on: has,
  },

  "clip.split": { label: "Couper ici", keys: ["Ctrl+K"], run: () => split(false), on: has },
  "clip.split_all": { label: "Couper toutes les pistes", keys: ["Ctrl+Shift+K"], run: () => split(true), on: has },
  "clip.trim_start": { label: "Rogner le début jusqu'ici", keys: ["Q"], run: () => trimToHead("start"), on: has },
  "clip.trim_end": { label: "Rogner la fin jusqu'ici", keys: ["W"], run: () => trimToHead("end"), on: has },
  "clip.link": {
    label: "Lier ou délier le son",
    keys: ["Ctrl+L"],
    run: () => {
      const clips = chosenClips();
      const linked = clips.some((c) => c.link !== null);
      void S().edit({ op: "link", ids: chosen(), on: !linked });
    },
    on: some,
  },
  "clip.group": { label: "Grouper", keys: ["Ctrl+G"], run: () => void S().edit({ op: "group", ids: chosen(), on: true }), on: (s) => s.selection.length > 1 },
  "clip.ungroup": { label: "Dégrouper", keys: ["Ctrl+Shift+G"], run: () => void S().edit({ op: "group", ids: chosen(), on: false }), on: some },
  "clip.enable": {
    label: "Activer ou désactiver",
    keys: ["Shift+E"],
    run: () => void S().edit({ op: "patch", ids: chosen(), patch: { disabled: !(chosenClips()[0]?.disabled ?? true) } }),
    on: some,
  },
  "clip.speed": { label: "Vitesse et durée…", keys: ["Ctrl+R"], run: () => S().set({ dialog: { kind: "speed" } }), on: some },
  "clip.freeze": {
    label: "Figer l'image ici",
    run: () => {
      const q = seq();
      const now = head();
      const c = chosenClips().find((x) => x.start <= now && now < endOf(x) && findClip(q, x.id)?.video) ?? (q ? shownClip(q, now) : null);
      if (c && q) void S().edit({ op: "freeze", id: c.id, t: timeOf(frameAt(now, q.rate), q.rate), duration: ticks(2) });
    },
    on: has,
  },
  "clip.reverse": {
    label: "Lire à l'envers",
    run: () => {
      const c = chosenClips()[0];
      if (c) void S().edit({ op: "speed", ids: chosen(), num: c.speed.num, den: c.speed.den, reversed: !c.speed.reversed, ripple: false });
    },
    on: some,
  },
  "clip.nest": { label: "Imbriquer dans une séquence…", run: () => S().set({ dialog: { kind: "rename", title: t("Imbriquer dans une séquence"), value: t("Séquence imbriquée"), done: (name) => void S().edit({ op: "nest", ids: chosen(), name }) } }), on: some },
  "clip.level": { label: "Mettre au même volume", run: () => void levelClips(), on: has },
  "sequence.level": { label: "Régler le volume pour Internet", run: () => void levelOutput(-14), on: has },
  "clip.sync": { label: "Caler par le son", run: () => void syncClips(), on: (s) => s.selection.length > 1 },
  "clip.scenes": { label: "Séparer les plans…", run: () => S().set({ dialog: { kind: "scenes" } }), on: (s) => some(s) && s.task === null },
  "clip.retouch": { label: "Retoucher dans OpenPics", keys: ["Ctrl+Alt+P"], run: () => void retouch(), on: has },
  "sequence.silences": { label: "Retirer les silences…", run: () => S().set({ dialog: { kind: "silences" } }), on: (s) => has(s) && s.task === null },
  "clip.cameras": { label: "Voir toutes les caméras", keys: ["Shift+0"], run: () => S().set({ cameras: !S().cameras }), on: (s) => hasAngles(sequence(s)) },
  ...Object.fromEntries(
    Array.from({ length: 9 }, (_, i): [string, Action] => [
      `camera.${i + 1}`,
      { label: `Caméra ${i + 1}`, keys: [String(i + 1)], run: () => void S().edit({ op: "cut_angle", t: head(), angle: i }), on: (s) => s.expert && hasAngles(sequence(s)) },
    ]),
  ),
  "media.multicam": {
    label: "Séquence multicaméra…",
    run: () => S().set({ dialog: { kind: "multicam", ids: S().picked } }),
    on: (s) => s.picked.filter((id) => s.snapshot?.project.media.some((m) => m.id === id && m.kind === "video")).length > 1,
  },
  "media.light": {
    label: "Faire une copie légère",
    run: () => {
      if (!S().status?.prefs.proxies) S().setLights(true);
      void S().run(() => api.light(S().picked));
    },
    on: (s) => s.picked.some((id) => s.snapshot?.project.media.some((m) => m.id === id && m.kind === "video")),
  },
  "clip.match": {
    label: "Voir l'image d'origine",
    keys: ["F"],
    run: () => {
      const q = seq();
      const c = q && shownClip(q, head());
      if (!c || c.content.kind !== "media") return;
      const id = c.content.media;
      const into = head() - c.start;
      openSource(id);
      const v = (c.speed.num / c.speed.den) * into;
      setTimeout(() => seek(c.speed.reversed ? c.sourceIn + c.duration * (c.speed.num / c.speed.den) - v : c.sourceIn + v, "source"), 30);
    },
    on: has,
  },
  "clip.rename": {
    label: "Renommer…",
    run: () => {
      const c = current(S());
      if (c) S().set({ dialog: { kind: "rename", title: t("Renommer"), value: c.name, done: (name) => void S().edit({ op: "patch", ids: [c.id], patch: { name } }) } });
    },
    on: some,
  },
  "clip.reset": { label: "Remettre à zéro", run: () => resetClip(), on: some },

  "transition.video": { label: "Ajouter un fondu", keys: ["Ctrl+D"], run: () => transition(false), on: has },
  "transition.sound": { label: "Ajouter un fondu sonore", keys: ["Ctrl+Shift+D"], run: () => transition(true), on: has },
  "transition.everywhere": { label: "Fondu à chaque coupe", run: () => void S().edit({ op: "transitions_everywhere", transition: { kind: "dissolve", duration: ticks(0.5) } }), on: has },

  "play.toggle": { label: "Lire ou arrêter", keys: ["Space"], run: () => togglePlay(), on: has },
  "play.forward": { label: "Lire, puis plus vite", keys: ["L"], run: () => shuttle(1), on: has },
  "play.back": { label: "Lire à reculons", keys: ["J"], run: () => shuttle(-1), on: has },
  "play.stop": { label: "Arrêter", keys: ["K"], run: () => void S().run(api.pause), on: has },
  "play.next_frame": { label: "Image suivante", keys: ["ArrowRight"], run: () => step(1), on: has },
  "play.prev_frame": { label: "Image précédente", keys: ["ArrowLeft"], run: () => step(-1), on: has },
  "play.next_five": { label: "Cinq images plus loin", keys: ["Shift+ArrowRight"], run: () => step(5), on: has },
  "play.prev_five": { label: "Cinq images avant", keys: ["Shift+ArrowLeft"], run: () => step(-5), on: has },
  "play.next_cut": { label: "Coupe suivante", keys: ["ArrowDown", "PageDown"], run: () => seq() && jump(1, stops(seq()!)), on: has },
  "play.prev_cut": { label: "Coupe précédente", keys: ["ArrowUp", "PageUp"], run: () => seq() && jump(-1, stops(seq()!)), on: has },
  "play.start": { label: "Aller au début", keys: ["Home"], run: () => seek(0), on: has },
  "play.end": { label: "Aller à la fin", keys: ["End"], run: () => seek(end(monitor())), on: has },
  "play.loop": { label: "Lire en boucle", keys: ["Ctrl+Shift+L"], run: () => (S().set({ loop: !S().loop }), syncLoop()), on: has },
  "play.around": {
    label: "Lire autour de la tête de lecture",
    keys: ["Shift+K"],
    run: () => {
      seek(head() - ticks(2), "program");
      void live.settled().then(() => api.play("program", 1));
    },
    on: has,
  },

  "mark.in": { label: "Point d'entrée", keys: ["I"], run: () => mark("in"), on: has },
  "mark.out": { label: "Point de sortie", keys: ["O"], run: () => mark("out"), on: has },
  "mark.clip": { label: "Entrée et sortie autour du plan", keys: ["X"], run: () => mark("clip"), on: has },
  "mark.clear": { label: "Effacer l'entrée et la sortie", keys: ["Ctrl+Shift+X"], run: () => mark("clear"), on: has },
  "mark.go_in": { label: "Aller au point d'entrée", keys: ["Shift+I"], run: () => goMark("markIn"), on: has },
  "mark.go_out": { label: "Aller au point de sortie", keys: ["Shift+O"], run: () => goMark("markOut"), on: has },
  "mark.lift": { label: "Retirer entre l'entrée et la sortie", keys: [";"], run: () => range(false), on: hasMarks },
  "mark.extract": { label: "Extraire entre l'entrée et la sortie", keys: ["'"], run: () => range(true), on: hasMarks },

  "marker.add": { label: "Ajouter un marqueur", keys: ["M"], run: () => void S().edit({ op: "add_marker", t: timeOf(frameAt(head(), rateOf("program")), rateOf("program")), name: "", color: "" }), on: has },
  "marker.next": { label: "Marqueur suivant", keys: ["Shift+M"], run: () => seq() && jump(1, seq()!.markers.map((m) => m.t).sort((a, b) => a - b)), on: has },
  "marker.prev": { label: "Marqueur précédent", keys: ["Ctrl+Shift+M"], run: () => seq() && jump(-1, seq()!.markers.map((m) => m.t).sort((a, b) => a - b)), on: has },

  "source.insert": { label: "Insérer", keys: [","], run: () => placeSource("insert"), on: (s) => s.source !== null || s.picked.length > 0 },
  "source.overwrite": { label: "Écraser", keys: ["."], run: () => placeSource("overwrite"), on: (s) => s.source !== null || s.picked.length > 0 },

  "tool.select": tool("select", "Sélection", "V"),
  "tool.track": tool("track", "Tout ce qui suit", "A"),
  "tool.ripple": tool("ripple", "Rogner et refermer", "B"),
  "tool.roll": tool("roll", "Déplacer la coupe", "N"),
  "tool.stretch": tool("stretch", "Étirer la vitesse", "R"),
  "tool.razor": tool("razor", "Couper", "C"),
  "tool.slip": tool("slip", "Coulisser", "Y"),
  "tool.slide": tool("slide", "Déplacer dessous", "U"),
  "tool.hand": tool("hand", "Main", "H"),
  "tool.zoom": tool("zoom", "Zoom", "Z"),

  "view.zoom_in": { label: "Agrandir la timeline", keys: ["=", "+"], run: () => zoomTo(S().zoom * 1.5), on: has },
  "view.zoom_out": { label: "Réduire la timeline", keys: ["-"], run: () => zoomTo(S().zoom / 1.5), on: has },
  "view.fit": { label: "Voir tout le montage", keys: ["\\", "Shift+Z"], run: fit, on: has },
  "view.snap": {
    label: "Aimanter",
    keys: ["S"],
    run: () => {
      S().set({ snapping: !S().snapping });
      S().keep("snapping", S().snapping);
    },
  },
  "view.compare": { label: "Avant et après", keys: ["Shift+C"], run: () => S().set({ compare: !S().compare }), on: has },
  "view.guides": {
    label: "Repères sur l'image",
    keys: ["Ctrl+;"],
    run: () => {
      S().set({ guides: !S().guides });
      S().keep("guides", S().guides);
    },
    on: has,
  },
  "view.expert": { label: "Mode Expert", run: () => S().setExpert(!S().expert) },
  "track.add_video": { label: "Ajouter une piste vidéo", run: () => void S().edit({ op: "add_track", video: true, above: null }), on: has },
  "track.add_audio": { label: "Ajouter une piste son", run: () => void S().edit({ op: "add_track", video: false, above: null }), on: has },
  "sequence.new": { label: "Nouvelle séquence…", run: () => S().set({ dialog: { kind: "sequence", create: true } }) },
  "sequence.settings": { label: "Format de la séquence…", run: () => S().set({ dialog: { kind: "sequence", create: false } }), on: has },
  "sequence.adjust": { label: "Calque de réglage", run: () => addAbove({ kind: "adjustment" }), on: has },
  "sequence.solid": { label: "Fond de couleur", run: () => addAbove({ kind: "solid", color: "#1a1a1d" }), on: has },
  "sequence.title": { label: "Titre", keys: ["Ctrl+T"], run: () => void addTitle({}), on: has },
  "caption.add": {
    label: "Ajouter un sous-titre",
    keys: ["Ctrl+Alt+C"],
    run: () => {
      const now = head();
      if (captionOf()) return;
      const next = seq()?.captions.items.find((c) => c.start > now)?.start ?? Infinity;
      void S().edit({ op: "add_caption", start: now, end: Math.min(now + ticks(2.5), next), text: "" });
    },
    on: has,
  },
  "caption.transcribe": { label: "Écrire ce qui est dit", run: () => void transcribe(), on: (s) => has(s) && s.task === null },
  "caption.import": { label: "Ouvrir des sous-titres…", run: () => void pickCaptions(), on: has },
  "caption.export": { label: "Enregistrer les sous-titres…", run: () => void saveCaptions(), on: (s) => !!sequence(s)?.captions.items.length },
  "sequence.render": { label: "Préparer la lecture", keys: ["Enter"], run: () => void render(), on: has },
  "view.lights": { label: "Aperçu avec des copies légères", run: () => S().setLights(!S().status?.prefs.proxies) },
  "app.cache": { label: "Vider le cache…", run: () => S().set({ dialog: { kind: "cache" } }) },
  "app.shortcuts": { label: "Raccourcis clavier…", keys: ["Ctrl+Alt+K"], run: () => S().set({ dialog: { kind: "shortcuts" } }) },
  "app.palette": { label: "Chercher une commande…", keys: ["Ctrl+Shift+P"], run: () => S().set({ dialog: { kind: "palette" } }) },
  "app.about": { label: "À propos de Vids…", run: () => S().set({ dialog: { kind: "about" } }) },
};

function hasMarks(s: UiState): boolean {
  const q = sequence(s);
  return q?.markIn != null && q.markOut != null;
}
function goMark(which: "markIn" | "markOut") {
  const m = monitor();
  const box = m === "source" ? S().snapshot?.project.media.find((x) => x.id === S().source) : seq();
  const v = box?.[which];
  if (v != null) seek(which === "markOut" ? v - frameLength(rateOf(m)) : v, m);
}
function range(ripple: boolean) {
  const q = seq();
  if (q?.markIn == null || q.markOut == null) return;
  const a = q.markIn;
  void S()
    .edit({ op: "range", a, b: q.markOut, ripple })
    .then((d) => d && S().edit({ op: "marks", markIn: null, markOut: null }))
    .then((d) => d && seek(a, "program"));
}

export const REST_LOOK: [string, number][] = [
  ["look.x", 0],
  ["look.y", 0],
  ["look.scale", 100],
  ["look.stretch", 100],
  ["look.rotation", 0],
  ["look.anchorX", 0],
  ["look.anchorY", 0],
  ["look.opacity", 100],
  ["look.cropLeft", 0],
  ["look.cropTop", 0],
  ["look.cropRight", 0],
  ["look.cropBottom", 0],
];
export function resetClip(): void {
  const c = current(S());
  if (!c) return;
  void S().edit({ op: "set_many", target: { on: "clip", id: c.id }, values: REST_LOOK, t: head() });
}

export function openSource(id: number): void {
  S().set({ source: id, focus: "source" });
  const m = S().snapshot?.project.media.find((x) => x.id === id);
  setHead("source", m?.markIn ?? 0);
  void S().run(() => api.source(id));
}

export function runAction(id: string): void {
  const a = ACTIONS[id];
  if (!a || a.on?.(S()) === false) return;
  a.run();
}

/** Raccourcis en cours : ceux d'origine, changés par l'utilisateur. */
export function keymap(custom: Record<string, string[]>): Record<string, string[]> {
  return Object.fromEntries(Object.entries(ACTIONS).map(([id, a]) => [id, custom[id] ?? a.keys ?? []]));
}


const NO_KEYS: Record<string, string[]> = {};
/** Raccourcis changés par l'utilisateur, gardés dans ses préférences. */
export const customKeys = (ui: Record<string, unknown> | undefined) => (ui?.keys as Record<string, string[]> | undefined) ?? NO_KEYS;
