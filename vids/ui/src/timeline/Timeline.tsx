import { memo, useCallback, useEffect, useLayoutEffect, useMemo, useRef, useState } from "react";
import { api, type Op } from "../api";
import { keys, onCargo } from "../cargo";
import { fitWanted, mediaSource, sequenceSource, runAction, seek, view, zoomTo } from "../actions";
import type { Clip } from "../gen/Clip";
import type { Media } from "../gen/Media";
import type { Sequence } from "../gen/Sequence";
import type { Track } from "../gen/Track";
import { comma, t, tm } from "../i18n";
import { live } from "../live";
import { endOf, drawn, expand, extentOf, findClip, keyTime, speedOf, tintOf, tracksOf, valueAt, type Tint } from "../model";
import { head, onHead, playing } from "../playhead";
import { project, sequence, useStore, type Cargo } from "../store";
import { SECOND, frameAt, frameLength, short, snapFrame, ticks, timecode, timeOf } from "../time";
import { draw } from "./art";
import { Icon } from "../components/Icons";
import { Headers } from "./Headers";
import { anchors, beforeAt, heightOf, rowAt, rows, rulerStep, snap, twins, type Row } from "./layout";
import { onMedia } from "./media";

const RULER = 26;
/** Bande des sous-titres, quand il y en a. */
const LINES = 24;
/** La partie dessinée dépasse l'écran de chaque côté, par paquets : faire défiler ne redessine pas à chaque pixel. */
const CHUNK = 512;

type Drag =
  | { kind: "move"; ids: number[]; id: number; row: Row; origin: number }
  | { kind: "reorder"; id: number; grab: number }
  | { kind: "edge"; ids: number[]; id: number; edge: "start" | "end"; how: "normal" | "ripple" | "roll" | "stretch" }
  | { kind: "inside"; ids: number[]; id: number; how: "slip" | "slide" }
  | { kind: "fade"; id: number; edge: "start" | "end" }
  | { kind: "gain"; id: number; from: number; key: number | null }
  | { kind: "box"; add: number[] }
  | { kind: "scrub" }
  | { kind: "pan"; left: number; top: number }
  | { kind: "marker"; id: number }
  | { kind: "caption"; id: number; part: "body" | "start" | "end" }
  | { kind: "mark"; edge: "in" | "out" };

interface Held {
  drag: Drag;
  x: number;
  y: number;
  t: number;
  moved: boolean;
  op: Op | null;
  /** Ce que fera un simple clic, sans bouger. */
  click?: () => void;
}

const NONE: number[] = [];

export function Timeline() {
  const p = useStore(project);
  const files = p?.media;
  const missing = useStore((s) => s.snapshot?.missing) ?? NONE;
  const theme = useStore((s) => s.theme);
  const committed = useStore(sequence);
  const ghost = useStore((s) => s.ghost);
  const expert = useStore((s) => s.expert);
  const zoom = useStore((s) => s.zoom);
  const selection = useStore((s) => s.selection);
  const tool = useStore((s) => (s.expert ? s.tool : "select"));
  const [heights, setHeights] = useState<Record<number, number>>({});
  const seq = ghost && ghost.id === committed?.id ? ghost : committed;

  const scroller = useRef<HTMLDivElement>(null);
  const lanes = useRef<HTMLDivElement>(null);
  const needle = useRef<HTMLDivElement>(null);
  const held = useRef<Held | null>(null);
  const [win, setWin] = useState({ from: 0, to: 2048 });
  const [box, setBox] = useState<{ x: number; y: number; w: number; h: number } | null>(null);
  const [line, setLine] = useState<number | null>(null);
  const [bubble, setBubble] = useState<{ x: number; y: number; text: string } | null>(null);

  const list = useMemo(() => (seq ? rows(seq, expert, heights) : []), [seq, expert, heights]);
  const paired = useMemo(() => (seq && !expert ? twins(seq) : new Map<number, Clip>()), [seq, expert]);
  const side = expert ? 148 : 48;
  const long = seq ? extentOf(seq) : 0;
  const px = useCallback((time: number) => (time * zoom) / SECOND, [zoom]);
  const width = Math.max(px(long) + 400, view.width);

  // ─── Défilement et échelle ────────────────────────────────────────────
  const measure = useCallback(() => {
    const el = scroller.current;
    if (!el) return;
    view.width = Math.max(200, el.clientWidth - side);
    const from = Math.max(0, Math.floor((el.scrollLeft - CHUNK / 2) / CHUNK) * CHUNK);
    const to = Math.ceil((el.scrollLeft + el.clientWidth + CHUNK / 2) / CHUNK) * CHUNK;
    setWin((w) => (w.from === from && w.to === to ? w : { from, to }));
  }, [side]);
  useEffect(() => {
    const el = scroller.current;
    if (!el) return;
    measure();
    view.scrollTo = (x) => (el.scrollLeft = x);
    const ro = new ResizeObserver(measure);
    ro.observe(el);
    return () => {
      ro.disconnect();
      view.scrollTo = null;
    };
  }, [measure]);
  useEffect(fitWanted, [long, measure]);

  // On travaille autour de la limite entre image et son : c'est elle qu'on montre d'abord, pas les pistes vides du haut.
  const middle = expert ? (list.find((r) => !r.video)?.y ?? 0) : 0;
  const opened = expert ? committed?.id : undefined;
  useLayoutEffect(() => {
    const el = scroller.current;
    if (el && opened !== undefined) el.scrollTop = Math.max(0, middle - (el.clientHeight - RULER) / 2);
  }, [opened]);

  // En changeant d'échelle, ce qu'on regarde reste en place : la souris, sinon la tête de lecture, sinon le milieu.
  const before = useRef(zoom);
  const anchor = useRef<number | null>(null);
  useLayoutEffect(() => {
    const el = scroller.current;
    if (!el || before.current === zoom) return;
    const at = (head() * before.current) / SECOND - el.scrollLeft;
    const x = anchor.current ?? (at >= 0 && at <= view.width ? at : view.width / 2);
    el.scrollLeft = ((el.scrollLeft + x) * zoom) / before.current - x;
    before.current = zoom;
    anchor.current = null;
    measure();
  }, [zoom, measure]);

  useEffect(() => {
    const el = scroller.current;
    if (!el) return;
    const wheel = (e: WheelEvent) => {
      if (e.ctrlKey || e.altKey) {
        e.preventDefault();
        anchor.current = e.clientX - el.getBoundingClientRect().left - side;
        zoomTo(useStore.getState().zoom * 1.2 ** (-e.deltaY / 100));
      } else if (!e.shiftKey && Math.abs(e.deltaY) > Math.abs(e.deltaX)) {
        e.preventDefault();
        el.scrollLeft += e.deltaY;
      } else if (e.shiftKey) {
        e.preventDefault();
        el.scrollTop += e.deltaY || e.deltaX;
      }
    };
    el.addEventListener("wheel", wheel, { passive: false });
    return () => el.removeEventListener("wheel", wheel);
  }, [side]);

  // La tête de lecture bouge sans redessiner le reste. En lecture, la vue la suit page par page.
  useLayoutEffect(() => {
    const place = () => {
      const x = (head() * zoom) / SECOND;
      if (needle.current) needle.current.style.transform = `translateX(${x}px)`;
      const el = scroller.current;
      if (!el || playing() === null || held.current) return;
      const at = x - el.scrollLeft;
      if (at > view.width - 24 || at < 0) el.scrollLeft = Math.max(0, x - 60);
    };
    place();
    return onHead(place);
  }, [zoom]);

  // ─── Gestes ───────────────────────────────────────────────────────────
  const timeAt = (clientX: number) => {
    const r = lanes.current!.getBoundingClientRect();
    return ((clientX - r.left) * SECOND) / zoom;
  };
  const rowsY = (clientY: number) => clientY - lanes.current!.getBoundingClientRect().top;

  const preview = (op: Op | null) => {
    if (!op) {
      void live.push(async () => {
        await api.cancel();
        useStore.getState().set({ ghost: null });
      });
      return;
    }
    void live.push(async () => {
      const s = await api.preview(op).catch(() => null);
      if (held.current || carried.current) useStore.getState().set({ ghost: s && drawn(sequence(useStore.getState()) ?? null, s) });
    });
  };

  const say = (e: { clientX: number; clientY: number }, text: string) => setBubble({ x: e.clientX, y: e.clientY, text });

  const start = (e: React.PointerEvent, drag: Drag, click?: () => void) => {
    e.stopPropagation();
    // Le premier geste rend la main au clavier.
    (document.activeElement as HTMLElement | null)?.blur();
    held.current = { drag, x: e.clientX, y: e.clientY, t: timeAt(e.clientX), moved: false, op: null, click };
    scroller.current?.setPointerCapture(e.pointerId);
  };

  const move = (e: React.PointerEvent) => {
    const h = held.current;
    const s = useStore.getState();
    const q = sequence(s);
    if (!h || !q) return;
    if (!h.moved && Math.hypot(e.clientX - h.x, e.clientY - h.y) < 4 && h.drag.kind !== "scrub") return;
    h.moved = true;
    const el = scroller.current!;
    const r = q.rate;
    const now = timeAt(e.clientX);
    const raw = now - h.t;
    const sticky = s.snapping !== e.ctrlKey || h.drag.kind === "reorder";
    const tolerance = sticky && s.snapping ? (8 * SECOND) / zoom : -1;
    const d = h.drag;
    if (d.kind !== "pan") slide(e.clientX);
    switch (d.kind) {
      case "pan":
        el.scrollLeft = d.left - (e.clientX - h.x);
        el.scrollTop = d.top - (e.clientY - h.y);
        return;
      case "scrub": {
        const near = e.shiftKey ? snap(0, [now], anchors(q, new Set(), 0), (8 * SECOND) / zoom).at : null;
        return seek(near ?? now, "program");
      }
      case "box": {
        const o = lanes.current!.getBoundingClientRect();
        const [x0, x1] = [Math.min(h.x, e.clientX) - o.left, Math.max(h.x, e.clientX) - o.left];
        const [y0, y1] = [Math.min(h.y, e.clientY) - o.top, Math.max(h.y, e.clientY) - o.top];
        setBox({ x: x0, y: y0, w: x1 - x0, h: y1 - y0 });
        const [a, b] = [(x0 * SECOND) / zoom, (x1 * SECOND) / zoom];
        const hit = list.filter((l) => l.y < y1 && l.y + l.height > y0).flatMap((l) => l.clips.filter((c) => c.start < b && endOf(c) > a).map((c) => c.id));
        return s.select([...new Set([...d.add, ...expand(q, hit)])]);
      }
      case "marker": {
        const m = q.markers.find((x) => x.id === d.id);
        if (!m) return;
        const to = snapFrame(Math.max(0, snap(raw, [m.t], anchors(q, new Set(), head()).filter((x) => x !== m.t), tolerance).dt + m.t), r);
        h.op = { op: "patch_marker", id: m.id, t: to, name: m.name, color: m.color };
        say(e, timecode(to, r));
        return preview(h.op);
      }
      case "caption": {
        const all = q.captions.items;
        const i = all.findIndex((x) => x.id === d.id);
        const c = all[i];
        if (!c) return;
        const edges = d.part === "body" ? [c.start, c.end] : [d.part === "start" ? c.start : c.end];
        const dt = snap(raw, edges, anchors(q, new Set(), head()), tolerance).dt;
        // Entre ses voisins : un sous-titre n'en recouvre pas un autre.
        const [min, max] = [all[i - 1]?.end ?? 0, all[i + 1]?.start ?? Infinity];
        const least = frameLength(r);
        const start = d.part === "end" ? c.start : snapFrame(Math.max(min, Math.min(c.start + dt, d.part === "start" ? c.end - least : max - (c.end - c.start))), r);
        const end = d.part === "start" ? c.end : d.part === "body" ? start + c.end - c.start : snapFrame(Math.min(max, Math.max(c.end + dt, c.start + least)), r);
        h.op = { op: "patch_caption", id: c.id, start, end, text: c.text };
        say(e, d.part === "body" ? timecode(start, r) : short(end - start));
        return preview(h.op);
      }
      case "mark": {
        const at = snapFrame(Math.max(0, snap(0, [now], anchors(q, new Set(), head()), tolerance).at ?? now), r);
        h.op = { op: "marks", markIn: d.edge === "in" ? Math.min(at, (q.markOut ?? Infinity) - frameLength(r)) : q.markIn, markOut: d.edge === "out" ? Math.max(at, (q.markIn ?? 0) + frameLength(r)) : q.markOut };
        say(e, timecode(at, r));
        return preview(h.op);
      }
      case "reorder": {
        const f = findClip(q, d.id);
        if (!f) return;
        const over = beforeAt(f.track.clips, d.id, now);
        const op: Op = { op: "reorder", id: d.id, before: over };
        const next = f.track.clips[f.track.clips.findIndex((c) => c.id === d.id) + 1]?.id ?? null;
        const same = over === next;
        if (JSON.stringify(h.op) === JSON.stringify(same ? null : op)) return;
        h.op = same ? null : op;
        return preview(h.op);
      }
      case "move": {
        const clips = d.ids.map((id) => findClip(q, id)!).filter(Boolean);
        const first = Math.min(...clips.map((c) => c.clip.start));
        const hit = snap(raw, clips.flatMap((c) => [c.clip.start, endOf(c.clip)]), anchors(q, new Set(d.ids), head()), tolerance);
        const dt = snapFrame(Math.max(-first, hit.dt) + first, r) - first;
        setLine(hit.at);
        const to = rowAt(list, rowsY(e.clientY));
        const same = to && to.video === d.row.video ? to.index - d.row.index : 0;
        const [dv, da] = d.row.video ? [same, 0] : [0, same];
        h.op = dt === 0 && dv === 0 && da === 0 ? null : { op: "move", ids: d.ids, dt, dv, da, insert: e.ctrlKey && s.expert, copy: e.altKey };
        say(e, `${dt < 0 ? "" : "+"}${timecode(dt, r)}`);
        return preview(h.op);
      }
      case "edge": {
        const c = findClip(q, d.id)?.clip;
        if (!c) return;
        const e0 = d.edge === "start" ? c.start : endOf(c);
        const hit = snap(raw, [e0], anchors(q, new Set(d.ids), head()), tolerance);
        const dt = snapFrame(Math.max(0, e0 + hit.dt), r) - e0;
        setLine(hit.at);
        h.op = dt === 0 ? null : d.how === "stretch" ? { op: "stretch", ids: d.ids, edge: d.edge, dt } : { op: "trim", ids: d.ids, edge: d.edge, dt, mode: d.how };
        say(e, `${short(c.duration + (d.edge === "start" ? -dt : dt))}`);
        return preview(h.op);
      }
      case "inside": {
        const dt = snapFrame(Math.abs(raw), r) * Math.sign(raw);
        h.op = dt === 0 ? null : { op: d.how, ids: d.ids, dt: d.how === "slip" ? -dt : dt };
        say(e, `${dt < 0 ? "" : "+"}${timecode(dt, r)}`);
        return preview(h.op);
      }
      case "fade": {
        const c = findClip(q, d.id)?.clip;
        if (!c) return;
        const v = Math.round(Math.max(0, Math.min(c.duration, d.edge === "start" ? now - c.start : endOf(c) - now)));
        h.op = { op: "patch", ids: [c.id], patch: d.edge === "start" ? { fadeIn: v } : { fadeOut: v } };
        say(e, short(v));
        return preview(h.op);
      }
      case "gain": {
        const c = findClip(q, d.id)?.clip;
        if (!c) return;
        const v = Math.round(Math.max(-60, Math.min(12, d.from - (e.clientY - h.y) * (e.shiftKey ? 0.05 : 0.3))) * 10) / 10;
        const target = { on: "clip" as const, id: c.id };
        h.op = d.key === null ? { op: "set", target, path: "sound.gain", t: c.start, v } : { op: "move_key", target, path: "sound.gain", from: d.key, to: snapFrame(Math.max(c.start, Math.min(endOf(c), d.key + raw)), r), v };
        say(e, `${v > 0 ? "+" : ""}${v.toFixed(1)} dB`);
        return preview(h.op);
      }
    }
  };

  /** Près d'un bord, la vue défile. */
  const slide = (clientX: number) => {
    const el = scroller.current!;
    const r = el.getBoundingClientRect();
    const [a, b] = [r.left + side + 24, r.right - 24];
    if (clientX > b) el.scrollLeft += Math.min(40, (clientX - b) / 2);
    else if (clientX < a) el.scrollLeft -= Math.min(40, (a - clientX) / 2);
  };

  const finish = async (drop: boolean) => {
    const h = held.current;
    held.current = null;
    setBox(null);
    setLine(null);
    setBubble(null);
    if (!h) return;
    if (!h.moved) return h.click?.();
    if (h.drag.kind === "box" || h.drag.kind === "scrub" || h.drag.kind === "pan") return;
    const keep = useStore.getState().selection;
    if (drop && h.op) {
      await useStore.getState().edit(h.op);
      if (h.drag.kind !== "move" && h.drag.kind !== "reorder") useStore.getState().select(keep);
    } else preview(null);
  };

  useEffect(() => {
    const key = (e: KeyboardEvent) => {
      if (e.key !== "Escape" || !held.current) return;
      e.stopPropagation();
      void finish(false);
    };
    window.addEventListener("keydown", key, true);
    return () => window.removeEventListener("keydown", key, true);
  });

  const onClip = (e: React.PointerEvent, row: Row, c: Clip, part: "body" | "start" | "end" | "fadeStart" | "fadeEnd" | "gain") => {
    const s = useStore.getState();
    const q = sequence(s);
    if (!q) return;
    if (e.button === 1 || tool === "hand") return start(e, { kind: "pan", left: scroller.current!.scrollLeft, top: scroller.current!.scrollTop });
    if (e.button !== 0) return;
    s.set({ focus: "timeline" });
    if (tool === "zoom") {
      e.stopPropagation();
      anchor.current = e.clientX - scroller.current!.getBoundingClientRect().left - side;
      return zoomTo(zoom * (e.altKey ? 1 / 1.6 : 1.6));
    }
    const alone = e.altKey && part !== "body";
    const mine = alone ? [c.id] : expand(q, [c.id]);
    if (tool === "razor") {
      e.stopPropagation();
      const at = timeOf(frameAt(timeAt(e.clientX), q.rate), q.rate);
      return void s.edit({ op: "split", t: at, ids: e.shiftKey ? null : mine });
    }
    if (tool === "track") {
      const ids = tracksOf(q)
        .filter((x) => !e.shiftKey || x.id === row.track.id)
        .flatMap((x) => x.clips.filter((y) => y.start >= c.start).map((y) => y.id));
      s.select(ids);
      return start(e, { kind: "move", ids, id: c.id, row, origin: c.start });
    }
    if (part === "fadeStart" || part === "fadeEnd") return start(e, { kind: "fade", id: c.id, edge: part === "fadeStart" ? "start" : "end" });
    if (part === "gain" && !e.shiftKey) {
      const now = timeAt(e.clientX);
      const near = c.sound.gain.keys.map((k) => ({ t: k.t + c.start - c.lead, v: k.v })).find((k) => Math.abs(k.t - now) < (7 * SECOND) / zoom);
      if (e.ctrlKey) {
        e.stopPropagation();
        const target = { on: "clip" as const, id: c.id };
        return void s.edit(near ? { op: "remove_key", target, path: "sound.gain", t: near.t } : { op: "set_key", target, path: "sound.gain", t: snapFrame(now, q.rate), v: c.sound.gain.keys.length ? valueAt(c.sound.gain, keyTime(c, now)) : c.sound.gain.v, ease: null });
      }
      if (near || !c.sound.gain.keys.length) return start(e, { kind: "gain", id: c.id, from: near?.v ?? c.sound.gain.v, key: near?.t ?? null });
    }
    const already = s.selection.includes(c.id);
    const body = e.altKey ? [c.id] : mine;
    if (e.shiftKey) {
      e.stopPropagation();
      return s.select(already ? s.selection.filter((x) => !mine.includes(x)) : [...s.selection, ...mine.filter((x) => x !== c.id), c.id]);
    }
    // Le clip touché vient en dernier : c'est lui qu'on règle.
    const ids = already ? [...s.selection.filter((x) => x !== c.id), c.id] : [...body.filter((x) => x !== c.id), c.id];
    s.select(ids);
    if (row.track.locked) return start(e, { kind: "scrub" }, () => undefined);
    if (part === "start" || part === "end") {
      const how = tool === "stretch" ? "stretch" : tool === "roll" ? "roll" : tool === "ripple" || row.main ? "ripple" : e.ctrlKey ? "ripple" : "normal";
      return start(e, { kind: "edge", ids: mine, id: c.id, edge: part, how });
    }
    if (tool === "slip" || tool === "slide") return start(e, { kind: "inside", ids: mine, id: c.id, how: tool });
    if (tool === "ripple" || tool === "roll" || tool === "stretch") return e.stopPropagation();
    if (row.main) return start(e, { kind: "reorder", id: c.id, grab: c.start }, () => seekInto(c, e.clientX));
    start(e, { kind: "move", ids: e.altKey && !already ? ids : expand(q, ids), id: c.id, row, origin: c.start }, () => {
      if (already) s.select(body.length > 1 ? [...body.filter((x) => x !== c.id), c.id] : [c.id]);
      if (!expert) seekInto(c, e.clientX);
    });
  };
  // Mode Simple : cliquer un plan le montre.
  const seekInto = (c: Clip, clientX: number) => seek(Math.min(Math.max(timeAt(clientX), c.start), endOf(c) - 1), "program");

  const onLane = (e: React.PointerEvent) => {
    const s = useStore.getState();
    s.set({ focus: "timeline" });
    if (e.button === 1 || tool === "hand") return start(e, { kind: "pan", left: scroller.current!.scrollLeft, top: scroller.current!.scrollTop });
    if (e.button !== 0) return;
    if (tool === "zoom") {
      anchor.current = e.clientX - scroller.current!.getBoundingClientRect().left - side;
      return zoomTo(zoom * (e.altKey ? 1 / 1.6 : 1.6));
    }
    const add = e.shiftKey ? s.selection : [];
    start(e, { kind: "box", add }, () => {
      s.select(add);
      if (!expert) seek(timeAt(e.clientX), "program");
    });
  };

  const onRuler = (e: React.PointerEvent) => {
    if (e.button !== 0) return;
    useStore.getState().set({ focus: "timeline" });
    if (playing() !== null) void api.pause();
    start(e, { kind: "scrub" });
    seek(timeAt(e.clientX), "program");
  };

  const menu = (e: React.MouseEvent, on: "clip" | "gap" | "ruler", id?: number) => {
    e.preventDefault();
    e.stopPropagation();
    const s = useStore.getState();
    const q = sequence(s);
    if (!q) return;
    if (on === "clip" && id !== undefined && !s.selection.includes(id)) s.select([...expand(q, [id]).filter((x) => x !== id), id]);
    const row = rowAt(list, rowsY(e.clientY));
    s.set({ context: { x: e.clientX, y: e.clientY, on, id: on === "gap" ? row?.track.id : id, t: timeAt(e.clientX) } });
  };

  const onDouble = (c: Clip) => {
    const s = useStore.getState();
    if (c.content.kind === "title") s.set({ space: "text", editText: s.editText + 1 });
    else if (c.content.kind === "sequence" || c.content.kind === "angle") void s.edit({ op: "open_sequence", id: c.content.sequence });
    else if (expert && c.content.kind === "media") runAction("clip.match");
  };

  /** Le geste capture la souris : le double-clic arrive ici, pas sur ce qui est dessous. */
  const double = (e: React.MouseEvent) => {
    const el = document.elementFromPoint(e.clientX, e.clientY)?.closest<HTMLElement>("[data-clip], [data-marker]");
    if (el?.dataset.marker) return useStore.getState().set({ dialog: { kind: "marker", id: Number(el.dataset.marker) } });
    const c = list.flatMap((r) => r.clips).find((x) => String(x.id) === el?.dataset.clip);
    if (c && tool === "select") onDouble(c);
  };

  // ─── Ce qu'on apporte d'un autre panneau ──────────────────────────────
  const carried = useRef(false);
  const cargoOp = (c: Cargo, x: number, y: number): Op | null => {
    const s = useStore.getState();
    const q = sequence(s);
    if (!q || !lanes.current) return null;
    const row = rowAt(list, rowsY(y));
    const at = Math.max(0, timeAt(x));
    if (c.kind === "media") {
      const hit = snap(0, [at], anchors(q, new Set(), head()), s.snapping ? (8 * SECOND) / zoom : -1);
      const nested = s.snapshot?.project.sequences.find((x) => x.id === c.sequence);
      const sources = nested ? [sequenceSource(nested)] : c.ids.map((id) => mediaSource(id, { no_video: c.video === false, no_audio: c.audio === false }));
      const mode = expert ? (keys.ctrl ? "insert" : "overwrite") : "append";
      return { op: "place", sources, at: snapFrame(hit.at ?? at, q.rate), mode, video: row?.video ? row.track.id : null, audio: row && !row.video ? row.track.id : null, ends: { until: null, back: false, fit: false } };
    }
    const clip = row?.clips.find((k) => k.start <= at && at < endOf(k));
    if (!clip) return null;
    if (c.kind === "effect") return { op: "add_effect", targets: [{ on: "clip", id: clip.id }], kind: c.id, values: {}, data: {} };
    const edge = at - clip.start < clip.duration / 2 ? "start" : "end";
    return { op: "set_transition", ids: [clip.id], edge, transition: { kind: c.id, duration: ticks(c.sound ? 0.3 : 0.5) } };
  };
  const latest = useRef({ cargoOp, preview });
  latest.current = { cargoOp, preview };
  useEffect(
    () =>
      onCargo("timeline", {
        over: (c, x, y) => {
          carried.current = true;
          latest.current.preview(latest.current.cargoOp(c, x, y));
        },
        leave: () => {
          carried.current = false;
          latest.current.preview(null);
        },
        drop: (c, x, y) => {
          carried.current = false;
          const op = latest.current.cargoOp(c, x, y);
          if (op) void useStore.getState().edit(op);
          else latest.current.preview(null);
        },
      }),
    [],
  );

  // Référence stable : un clip ne se redessine pas parce que la timeline l'a fait.
  const calls = useRef({ onClip, menu, list });
  calls.current = { onClip, menu, list };
  const act = useCallback<Act>((kind, e, c, part) => {
    const row = calls.current.list.find((r) => r.clips.some((x) => x.id === c.id));
    if (!row) return;
    if (kind === "down") calls.current.onClip(e as React.PointerEvent, row, c, part ?? "body");
    else calls.current.menu(e, "clip", c.id);
  }, []);

  const media = useMemo(() => new Map((files ?? []).map((m) => [m.id, m])), [files]);
  // Un seul plan choisi, ou un plan et le son qui va avec.
  const alone = useMemo(() => {
    if (!seq || selection.length !== 2) return selection.length === 1;
    const [a, b] = selection.map((id) => findClip(seq, id)?.clip.link ?? null);
    return a !== null && a === b;
  }, [seq, selection]);

  if (!seq || !p) return null;
  const lined = seq.captions.items.length > 0;
  const marked = seq.markIn !== null || seq.markOut !== null;
  const [ma, mb] = [seq.markIn ?? 0, seq.markOut ?? Math.max(long, seq.markIn ?? 0)];
  return (
    <section className={`timeline ${expert ? "pro" : "simple"} tool-${tool}`} aria-label={t("Montage")} data-drop="timeline">
      <div ref={scroller} className="tl-scroll" onScroll={measure} onPointerMove={move} onPointerUp={() => void finish(true)} onPointerCancel={() => void finish(false)} onLostPointerCapture={() => void finish(true)} onDoubleClick={double}>
        <div className="tl-in" style={{ width: side + width, gridTemplateColumns: `${side}px minmax(${width}px, 1fr)` }}>
          <div className="tl-corner" />
          <div className="tl-ruler" style={{ height: RULER }} onPointerDown={onRuler} onContextMenu={(e) => menu(e, "ruler")}>
            <Ruler pps={zoom} from={win.from} to={win.to} seq={seq} />
            {expert && <Pieces px={px} />}
            {marked && <div className="tl-marks" style={{ left: px(ma), width: Math.max(2, px(mb) - px(ma)) }}>
              {seq.markIn !== null && <i className="in" onPointerDown={(e) => start(e, { kind: "mark", edge: "in" })} />}
              {seq.markOut !== null && <i className="out" onPointerDown={(e) => start(e, { kind: "mark", edge: "out" })} />}
            </div>}
            {seq.markers.map((m) => (
              <button
                key={m.id}
                className="tl-marker"
                style={{ left: px(m.t), color: m.color || undefined }}
                title={m.name || t("Marqueur")}
                aria-label={m.name || t("Marqueur")}
                onPointerDown={(e) => e.button === 0 && start(e, { kind: "marker", id: m.id }, () => seek(m.t, "program"))}
                data-marker={m.id}
              />
            ))}
          </div>
          {lined && (
            <>
              <div className="tl-corner tl-lines-head" style={{ top: RULER, height: LINES }}>
                <button
                  className={seq.captions.hidden ? "off" : ""}
                  aria-pressed={!seq.captions.hidden}
                  aria-label={t("Afficher les sous-titres")}
                  title={t("Afficher les sous-titres")}
                  onClick={() => void useStore.getState().edit({ op: "patch_sequence", id: seq.id, patch: { captionsHidden: !seq.captions.hidden } })}
                >
                  <Icon name={seq.captions.hidden ? "hidden" : "eye"} size={15} />
                  {expert && t("Sous-titres")}
                </button>
              </div>
              <div className={seq.captions.hidden ? "tl-lines off" : "tl-lines"} style={{ top: RULER, height: LINES }} onPointerDown={onLane}>
                {seq.captions.items.map((c) =>
                  px(c.end) < win.from || px(c.start) > win.to ? null : (
                    <div key={c.id} className="tl-line" data-caption={c.id} title={c.text} style={{ left: px(c.start), width: Math.max(3, px(c.end) - px(c.start) - 1) }} onPointerDown={(e) => e.button === 0 && start(e, { kind: "caption", id: c.id, part: "body" }, () => seek(c.start, "program"))}>
                      {c.text.replace(/\n/g, " ")}
                      <i className="grip start" onPointerDown={(e) => e.button === 0 && start(e, { kind: "caption", id: c.id, part: "start" })} />
                      <i className="grip end" onPointerDown={(e) => e.button === 0 && start(e, { kind: "caption", id: c.id, part: "end" })} />
                    </div>
                  ),
                )}
              </div>
            </>
          )}
          <Headers rows={list} height={heightOf(list)} expert={expert} onHeight={(id, h) => setHeights((x) => ({ ...x, [id]: h }))} />
          <div ref={lanes} className="tl-lanes" style={{ height: Math.max(heightOf(list), 40) }} onPointerDown={onLane} onContextMenu={(e) => menu(e, "gap")}>
            {list.map((row) => (
              <Lane key={row.track.id} track={row.track} clips={row.clips} video={row.video} y={row.y} height={row.height} paired={paired} media={media} missing={missing} selection={selection} alone={alone} pps={zoom} from={win.from} to={win.to} expert={expert} theme={theme} act={act} />
            ))}
            {marked && <div className="tl-between" style={{ left: px(ma), width: Math.max(0, px(mb) - px(ma)) }} />}
            {box && <div className="tl-box" style={{ left: box.x, top: box.y, width: box.w, height: box.h }} />}
            {line !== null && <div className="tl-snap" style={{ left: px(line) }} />}
          </div>
          <div ref={needle} className="needle" style={{ left: side, height: RULER + (lined ? LINES : 0) + Math.max(heightOf(list), 40) }}>
            <i />
          </div>
        </div>
      </div>
      {bubble && <div className="tl-bubble nums" style={{ left: bubble.x + 14, top: bubble.y - 34 }}>{bubble.text}</div>}
    </section>
  );
}

/** Sous la règle : en vert, ce qui est prêt ; en jaune, ce qui risque de saccader. */
function Pieces({ px }: { px: (t: number) => number }) {
  const list = useStore((s) => s.backstage.pieces);
  return (
    <>
      {list.map(([a, b, ready]) => (
        <i key={a} className={ready ? "tl-piece ready" : "tl-piece"} style={{ left: px(a), width: Math.max(1, px(b) - px(a) - 1) }} title={ready ? t("Prêt à lire") : t("Lecture lourde : Entrée la prépare")} />
      ))}
    </>
  );
}

type Part = "body" | "start" | "end" | "fadeStart" | "fadeEnd" | "gain";
type Act = (kind: "down" | "menu", e: React.PointerEvent | React.MouseEvent, c: Clip, part?: Part) => void;

interface LaneProps {
  track: Track;
  clips: Clip[];
  video: boolean;
  y: number;
  height: number;
  paired: Map<number, Clip>;
  media: Map<number, Media>;
  missing: number[];
  selection: number[];
  alone: boolean;
  pps: number;
  from: number;
  to: number;
  expert: boolean;
  theme: string;
  act: Act;
}

/** Une piste ne se redessine que si elle change : un geste sur l'une laisse les autres tranquilles. */
const Lane = memo(function Lane({ track, clips, video, y, height, paired, media, missing, selection, alone, pps, from, to, expert, theme, act }: LaneProps) {
  const chosen = new Set(selection);
  const last = selection[selection.length - 1];
  return (
    <div className={`lane ${video ? "video" : "audio"}${track.locked ? " locked" : ""}${track.muted ? " muted" : ""}`} style={{ top: y, height }}>
      {clips.map((c) => {
        const left = (c.start * pps) / SECOND;
        const width = Math.max(2, (c.duration * pps) / SECOND);
        if (left + width < from || left > to) return null;
        const m = c.content.kind === "media" ? (media.get(c.content.media) ?? null) : null;
        return (
          <ClipView
            key={c.id}
            clip={c}
            sound={paired.get(c.id) ?? null}
            media={m}
            missing={m !== null && missing.includes(m.id)}
            tint={tintOf(m, c, video)}
            video={video}
            height={height}
            pps={pps}
            a={Math.max(0, Math.floor(from - left))}
            b={Math.min(Math.ceil(width), Math.ceil(to - left))}
            on={chosen.has(c.id)}
            last={last === c.id}
            alone={alone}
            expert={expert}
            free={!track.locked}
            theme={theme}
            act={act}
          />
        );
      })}
    </div>
  );
});

interface ClipProps {
  clip: Clip;
  sound: Clip | null;
  media: Media | null;
  missing: boolean;
  tint: Tint;
  video: boolean;
  height: number;
  pps: number;
  /** Partie du plan proche de l'écran, en pixels : seule elle est dessinée. */
  a: number;
  b: number;
  on: boolean;
  last: boolean;
  alone: boolean;
  expert: boolean;
  free: boolean;
  theme: string;
  act: Act;
}

/** En dessous, une image ou une onde ne se lirait pas. */
const READABLE = 9;

const ClipView = memo(function ClipView({ clip: c, sound, media, missing, tint, video, height, pps, a, b, on, last, alone, expert, free, theme, act }: ClipProps) {
  const canvas = useRef<HTMLCanvasElement>(null);
  const left = (c.start * pps) / SECOND;
  const width = Math.max(2, (c.duration * pps) / SECOND);
  // Le nom a sa ligne, l'image ou l'onde le reste.
  const bar = height >= 44 ? 17 : 0;
  const drawn = media && (video ? media.video : media.audio) && bar > 0 && width >= READABLE ? { w: b - a, h: height - bar } : null;
  const mediaId = media?.id;

  useEffect(() => {
    if (!drawn || drawn.w <= 0 || !media || mediaId === undefined) return;
    let frame = 0;
    const paint = () => {
      frame = 0;
      const el = canvas.current;
      const ctx = el?.getContext("2d");
      if (!el || !ctx) return;
      const dpr = window.devicePixelRatio || 1;
      const [w, h] = [Math.round(drawn.w * dpr), Math.round(drawn.h * dpr)];
      if (el.width !== w || el.height !== h) {
        el.width = w;
        el.height = h;
      }
      ctx.setTransform(dpr, 0, 0, dpr, 0, 0);
      const css = getComputedStyle(el);
      draw(ctx, { clip: c, media, sound, pps, from: a, to: b, height: drawn.h, video, colors: { wave: css.getPropertyValue("--wave"), line: css.getPropertyValue("--wave-back"), ink: css.color } });
    };
    paint();
    const off = onMedia(mediaId, () => (frame ||= requestAnimationFrame(paint)));
    return () => {
      off();
      cancelAnimationFrame(frame);
    };
  }, [c, sound, media, mediaId, pps, a, b, drawn?.h, video, theme]);

  const speed = speedOf(c);
  const badge = c.speed.frozen ? "" : c.speed.ramp.length ? "~" : speed !== 1 ? `${Math.round(speed * 100)} %` : "";
  const w = (time: number) => (time * pps) / SECOND;
  const gain = !video && expert && height >= 40 && width > 24;
  const cls = ["clip", tint, on && "on", last && "last", on && alone && "alone", c.disabled && "off", missing && "missing", c.label !== null && `label-${c.label}`].filter(Boolean).join(" ");
  const name = c.content.kind === "title" ? c.content.title.text.split("\n")[0] || t("Titre") : c.content.kind === "shape" ? t("Forme") : c.content.kind === "adjustment" ? t("Réglage") : c.content.kind === "solid" ? t("Fond") : c.content.kind === "sequence" ? tm(c.name) : c.name;
  return (
    <div
      className={cls}
      style={{ left, width }}
      data-clip={c.id}
      title={missing ? `${name} — ${t("fichier introuvable")}` : name}
      onPointerDown={(e) => act("down", e, c)}
      onContextMenu={(e) => act("menu", e, c)}
    >
      {drawn && drawn.w > 0 && <canvas ref={canvas} aria-hidden="true" style={{ left: a, top: bar, width: drawn.w, height: drawn.h }} />}
      {width > 14 && (
        <span className="clip-name" style={{ maxWidth: width - 10 }}>
          {c.link !== null && expert && <u aria-hidden="true" />}
          {name}
          {c.speed.frozen && <Icon name="freeze" size={12} />}
          {badge && <b className="nums">{badge.replace(".", comma())}</b>}
        </span>
      )}
      {c.transitionIn && <Join edge="start" width={w(c.transitionIn.duration)} top={bar} />}
      {c.transitionOut && <Join edge="end" width={w(c.transitionOut.duration)} top={bar} />}
      {gain && <Gain clip={c} width={width} height={height - bar} top={bar} pps={pps} act={act} />}
      {!video && c.sound.fadeIn > 0 && <Fade width={w(c.sound.fadeIn)} edge="start" top={bar} />}
      {!video && c.sound.fadeOut > 0 && <Fade width={w(c.sound.fadeOut)} edge="end" top={bar} />}
      {free && width > 12 && (
        <>
          <i className="grip start" onPointerDown={(e) => act("down", e, c, "start")} />
          <i className="grip end" onPointerDown={(e) => act("down", e, c, "end")} />
        </>
      )}
      {!video && free && width > 40 && (
        <>
          <i className="fader" style={{ left: Math.min(width - 14, Math.max(8, w(c.sound.fadeIn))), top: bar }} title={t("Fondu d'entrée")} onPointerDown={(e) => act("down", e, c, "fadeStart")} />
          <i className="fader" style={{ left: Math.max(14, Math.min(width - 8, width - w(c.sound.fadeOut))), top: bar }} title={t("Fondu de sortie")} onPointerDown={(e) => act("down", e, c, "fadeEnd")} />
        </>
      )}
    </div>
  );
});

function Join({ edge, width, top }: { edge: "start" | "end"; width: number; top: number }) {
  return <s className={`join ${edge}`} style={{ width: Math.max(6, width), top }} aria-hidden="true" />;
}

function Fade({ width, edge, top }: { width: number; edge: "start" | "end"; top: number }) {
  return (
    <svg className={`fade ${edge}`} style={{ width, top, height: `calc(100% - ${top}px)` }} viewBox="0 0 1 1" preserveAspectRatio="none" aria-hidden="true">
      <path d={edge === "start" ? "M0 0H1L0 1z" : "M1 0H0L1 1z"} />
    </svg>
  );
}

/** Ligne de volume : on la tire pour monter ou baisser le son ; Ctrl + clic pose une image clé. */
function Gain({ clip: c, width, height, top, pps, act }: { clip: Clip; width: number; height: number; top: number; pps: number; act: Act }) {
  const y = (v: number) => 4 + (1 - (Math.max(-36, Math.min(12, v)) + 36) / 48) * (height - 8);
  const keys = c.sound.gain.keys;
  const x = (time: number) => ((time - c.lead) * pps) / SECOND;
  const points: [number, number][] = [[0, valueAt(c.sound.gain, c.lead)]];
  keys.forEach((k, i) => {
    const next = keys[i + 1];
    points.push([x(k.t), k.v]);
    // Une courbe entre deux clés : quelques points suffisent.
    if (next && k.ease !== "linear") for (let n = 1; n < 12; n++) points.push([x(k.t + ((next.t - k.t) * n) / 12), valueAt(c.sound.gain, k.t + ((next.t - k.t) * n) / 12)]);
  });
  points.push([width, valueAt(c.sound.gain, c.lead + c.duration)]);
  const d = points.map(([px, v], i) => `${i ? "L" : "M"}${px.toFixed(1)} ${y(v).toFixed(1)}`).join("");
  return (
    <svg className="gain" style={{ top, height, width }} aria-hidden="true">
      <path className="grab" d={d} onPointerDown={(e) => act("down", e, c, "gain")}>
        <title>{t("Volume : tirer pour changer, Ctrl + clic pour une image clé")}</title>
      </path>
      <path d={d} />
      {keys.map((k) => (
        <rect key={k.t} x={x(k.t) - 4} y={y(k.v) - 4} width={8} height={8} transform={`rotate(45 ${x(k.t)} ${y(k.v)})`} onPointerDown={(e) => act("down", e, c, "gain")} />
      ))}
    </svg>
  );
}

/** Règle graduée, dessinée autour de ce qu'on voit. */
function Ruler({ pps, from, to, seq }: { pps: number; from: number; to: number; seq: Sequence }) {
  const ref = useRef<HTMLCanvasElement>(null);
  const expert = useStore((s) => s.expert);
  const theme = useStore((s) => s.theme);
  useEffect(() => {
    const el = ref.current;
    const ctx = el?.getContext("2d");
    if (!el || !ctx) return;
    const dpr = window.devicePixelRatio || 1;
    el.width = (to - from) * dpr;
    el.height = RULER * dpr;
    ctx.setTransform(dpr, 0, 0, dpr, 0, 0);
    const css = getComputedStyle(el);
    ctx.fillStyle = css.color;
    ctx.font = "500 11px Onest, sans-serif";
    const { major, minor } = rulerStep(pps, seq.rate);
    ctx.globalAlpha = 0.45;
    for (let i = Math.floor(from / pps / minor); i * minor * pps < to; i++) ctx.fillRect(Math.round(i * minor * pps - from), RULER - 5, 1, 5);
    ctx.globalAlpha = 1;
    for (let i = Math.floor(from / pps / major); i * major * pps < to; i++) {
      const x = Math.round(i * major * pps - from);
      const time = ticks(i * major);
      ctx.fillRect(x, RULER - 10, 1, 10);
      const [, h = "", m = "", s = "", f = ""] = /(..).(..).(..).(..)/.exec(timecode(time, seq.rate)) ?? [];
      const label = expert ? timecode(time + 1, seq.rate) : major < 1 ? `${+m}:${s},${f}` : +h ? `${+h}:${m}:${s}` : `${+m}:${s}`;
      ctx.fillText(label, x + 5, 12);
    }
  }, [pps, from, to, seq.rate, expert, theme]);
  return <canvas ref={ref} style={{ left: from, width: to - from, height: RULER }} aria-hidden="true" />;
}
