import { useEffect, useRef, useState } from "react";
import { api } from "../api";
import { Segments } from "../components/Bits";
import { t } from "../i18n";
import { onHead, playing } from "../playhead";
import { useStore } from "../store";

type Kind = "wave" | "parade" | "vector" | "histogram";

/** Mesures de l'image du montage : forme d'onde, parade, vecteurscope, histogramme. */
export function Scopes() {
  const [kind, setKind] = useState<Kind>("wave");
  const canvas = useRef<HTMLCanvasElement>(null);
  const revision = useStore((s) => s.snapshot?.revision);
  const ghost = useStore((s) => s.ghost);
  const paint = useRef<() => void>(() => undefined);

  useEffect(() => {
    let busy = false;
    let again = false;
    let gone = false;
    paint.current = () => {
      if (busy) return void (again = true);
      busy = true;
      void api
        .shot("program", 320)
        .then((buf) => !gone && canvas.current && plot(canvas.current, buf, kind))
        .catch(() => undefined)
        .finally(() => {
          busy = false;
          if (again && !gone) {
            again = false;
            paint.current();
          }
        });
    };
    paint.current();
    let last = 0;
    const off = onHead(() => {
      // En lecture, dix mesures par seconde suffisent et laissent la main à l'image.
      const now = performance.now();
      if (playing() !== null && now - last < 100) return;
      last = now;
      paint.current();
    });
    return () => {
      gone = true;
      off();
    };
  }, [kind]);
  // Un réglage en cours se voit sans attendre qu'on lâche.
  useEffect(() => {
    paint.current();
    const timer = setTimeout(() => paint.current(), 120);
    return () => clearTimeout(timer);
  }, [revision, ghost]);

  return (
    <div className="scopes">
      <Segments
        label={t("Mesures")}
        value={kind}
        options={[
          { id: "wave", label: t("Onde") },
          { id: "parade", label: t("RVB") },
          { id: "vector", label: t("Couleurs") },
          { id: "histogram", label: t("Histogramme") },
        ]}
        onChange={setKind}
      />
      <canvas ref={canvas} role="img" aria-label={t("Mesures de l'image")} />
    </div>
  );
}

const luma = (r: number, g: number, b: number) => 0.2126 * r + 0.7152 * g + 0.0722 * b;

/** Compte les pixels, sans dessiner : c'est ce que vérifient les essais. */
export function measure(px: Uint8Array | Uint8ClampedArray, w: number, h: number, kind: Kind, W: number, H: number): Float32Array {
  const out = new Float32Array(W * H * 3);
  const add = (x: number, y: number, r: number, g: number, b: number) => {
    const i = (Math.min(H - 1, Math.max(0, y | 0)) * W + Math.min(W - 1, Math.max(0, x | 0))) * 3;
    out[i]! += r;
    out[i + 1]! += g;
    out[i + 2]! += b;
  };
  const step = kind === "histogram" ? 1 : 1;
  for (let y = 0; y < h; y += step)
    for (let x = 0; x < w; x += step) {
      const i = (y * w + x) * 4;
      const [r, g, b] = [px[i]!, px[i + 1]!, px[i + 2]!];
      const u = x / w;
      const row = (v: number) => (1 - v / 255) * (H - 1);
      if (kind === "wave") add(u * W, row(luma(r, g, b)), 1, 1, 1);
      else if (kind === "parade") {
        const third = W / 3;
        add(u * (third - 4), row(r), 1, 0.15, 0.15);
        add(third + u * (third - 4), row(g), 0.15, 1, 0.15);
        add(2 * third + u * (third - 4), row(b), 0.3, 0.45, 1);
      } else if (kind === "vector") {
        const l = luma(r, g, b);
        const [cb, cr] = [(b - l) / 1.8556 / 255, (r - l) / 1.5748 / 255];
        const k = Math.min(W, H) * 0.92;
        add(W / 2 + cb * k, H / 2 - cr * k, 0.35 + r / 255, 0.35 + g / 255, 0.35 + b / 255);
      } else {
        out[Math.floor((r / 255) * (W - 1)) * 3]!++;
        out[Math.floor((g / 255) * (W - 1)) * 3 + 1]!++;
        out[Math.floor((b / 255) * (W - 1)) * 3 + 2]!++;
      }
    }
  return out;
}

function plot(el: HTMLCanvasElement, buf: ArrayBuffer, kind: Kind) {
  const view = new DataView(buf);
  if (buf.byteLength < 8) return;
  const [w, h] = [view.getUint32(0, true), view.getUint32(4, true)];
  const px = new Uint8Array(buf, 8);
  const [W, H] = kind === "vector" ? [320, 320] : [480, 256];
  if (el.width !== W || el.height !== H) [el.width, el.height] = [W, H];
  const ctx = el.getContext("2d");
  if (!ctx) return;
  const count = measure(px, w, h, kind, W, H);
  const img = ctx.createImageData(W, H);
  if (kind === "histogram") {
    // Les bouts, tout noir ou tout blanc, écraseraient le reste.
    let max = 1;
    for (let x = 2; x < W - 2; x++) for (let c = 0; c < 3; c++) max = Math.max(max, count[x * 3 + c]!);
    for (let x = 0; x < W; x++) {
      const tops = [0, 1, 2].map((c) => H - Math.min(1, Math.sqrt(count[x * 3 + c]! / max)) * (H - 4));
      for (let y = 0; y < H; y++) {
        const i = (y * W + x) * 4;
        for (let c = 0; c < 3; c++) img.data[i + c] = y >= tops[c]! ? 210 : 22;
        img.data[i + 3] = 255;
      }
    }
  } else {
    const gain = 640 / Math.sqrt((w * h) / W);
    for (let i = 0; i < W * H; i++) {
      for (let c = 0; c < 3; c++) img.data[i * 4 + c] = 20 + Math.min(235, Math.sqrt(count[i * 3 + c]!) * gain);
      img.data[i * 4 + 3] = 255;
    }
  }
  ctx.putImageData(img, 0, 0);
  ctx.strokeStyle = "rgba(255,255,255,.16)";
  ctx.fillStyle = "rgba(255,255,255,.55)";
  ctx.font = "500 11px Onest, sans-serif";
  ctx.lineWidth = 1;
  if (kind === "vector") {
    const k = Math.min(W, H) * 0.92;
    ctx.beginPath();
    ctx.arc(W / 2, H / 2, k / 2, 0, Math.PI * 2);
    ctx.moveTo(W / 2, 0);
    ctx.lineTo(W / 2, H);
    ctx.moveTo(0, H / 2);
    ctx.lineTo(W, H / 2);
    // Ligne des peaux : toutes les carnations y tombent, claires ou foncées.
    const a = (123 * Math.PI) / 180;
    ctx.moveTo(W / 2, H / 2);
    ctx.lineTo(W / 2 + (Math.cos(a) * k) / 2, H / 2 - (Math.sin(a) * k) / 2);
    ctx.stroke();
    // Les cibles à 75 %.
    for (const [name, r, g, b] of [["R", 191, 0, 0], ["J", 191, 191, 0], ["V", 0, 191, 0], ["C", 0, 191, 191], ["B", 0, 0, 191], ["M", 191, 0, 191]] as const) {
      const l = luma(r, g, b);
      const [x, y] = [W / 2 + ((b - l) / 1.8556 / 255) * k, H / 2 - ((r - l) / 1.5748 / 255) * k];
      ctx.strokeRect(x - 6, y - 6, 12, 12);
      ctx.fillText(t(name, "cible"), x + 9, y + 4);
    }
  } else if (kind !== "histogram") {
    ctx.beginPath();
    for (const v of [0, 25, 50, 75, 100]) {
      const y = Math.round((1 - v / 100) * (H - 1)) + 0.5;
      ctx.moveTo(0, y);
      ctx.lineTo(W, y);
      if (v) ctx.fillText(String(v), 4, y + 12);
    }
    ctx.stroke();
  }
}
