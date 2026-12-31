import { useEffect, useRef, useState, type ReactNode } from "react";
import { live } from "../live";
import { comma, lang } from "../i18n";
import { parseNumber } from "../number";

interface Props {
  label: string;
  value: number;
  min: number;
  max: number;
  step?: number;
  /** Valeur de repos : double-clic pour y revenir. */
  rest?: number;
  unit?: string;
  /** Échelle en puissance : le début du curseur est plus précis (tailles de pinceau). */
  curve?: number;
  /** Bouton posé avant la valeur (image clé). */
  extra?: ReactNode;
  /** Pendant le geste. Absent : rien ne part avant la fin. */
  onLive?: (v: number) => Promise<unknown>;
  /** À la fin du geste, une seule fois. */
  onCommit: (v: number) => Promise<unknown> | void;
}

/** Curseur : le nom, la valeur qu'on peut taper, et une barre remplie depuis la valeur de repos. */
export function Slider({ label, value, min, max, step = 1, rest, unit: given = "", curve = 1, extra, onLive, onCommit }: Props) {
  // L'écart d'exposition se note IL en français, EV en anglais.
  const unit = given === " IL" && lang() === "en" ? " EV" : given;
  const [local, setLocal] = useState(value);
  const [text, setText] = useState<string | null>(null);
  const held = useRef(false);
  useEffect(() => {
    if (!held.current) setLocal(value);
  }, [value]);
  const zero = rest ?? (min < 0 ? 0 : min);
  const toBar = (v: number) => ((v - min) / (max - min)) ** (1 / curve);
  const fromBar = (p: number) => {
    const v = min + p ** curve * (max - min);
    return Math.min(max, Math.max(min, Math.round(v / step) * step));
  };
  const digits = step >= 1 ? 0 : step >= 0.1 ? 1 : 2;
  const shown = String(Number(local.toFixed(digits))).replace(".", comma());

  const change = (v: number) => {
    held.current = true;
    setLocal(v);
    if (onLive) void live.push(() => onLive(v));
  };
  const commit = async (v = local) => {
    if (!held.current) return;
    await live.settled();
    await onCommit(v);
    held.current = false;
  };
  const jump = async (v: number) => {
    change(v);
    await commit(v);
  };
  const a = toBar(min < 0 ? 0 : min) * 100;
  const b = toBar(local) * 100;
  return (
    <div className={extra ? "slider keyed" : "slider"} onDoubleClick={(e) => e.target instanceof HTMLInputElement && e.target.type === "range" && void jump(zero)}>
      <span className="slider-name" title={label}>{label}</span>
      {extra}
      <input
        className="slider-value"
        inputMode="decimal"
        aria-label={label}
        value={text ?? `${shown}${unit}`}
        onFocus={(e) => {
          setText(shown);
          const el = e.currentTarget;
          requestAnimationFrame(() => document.activeElement === el && el.select());
        }}
        onChange={(e) => setText(e.target.value)}
        onBlur={() => {
          const v = parseNumber(text ?? "", local, min, max);
          setText(null);
          if (v !== value) void jump(v);
        }}
        onKeyDown={(e) => {
          if (e.key === "Enter") e.currentTarget.blur();
          if (e.key === "Escape") {
            setText(shown);
            e.currentTarget.blur();
          }
        }}
      />
      <input
        type="range"
        aria-label={label}
        aria-valuetext={`${shown}${unit}`}
        min={0}
        max={1000}
        value={Math.round(toBar(local) * 1000)}
        style={{ ["--a" as string]: `${Math.min(a, b)}%`, ["--b" as string]: `${Math.max(a, b)}%` }}
        onChange={(e) => change(fromBar(Number(e.target.value) / 1000))}
        onPointerUp={() => void commit()}
        onKeyUp={() => void commit()}
        onBlur={() => void commit()}
      />
    </div>
  );
}
