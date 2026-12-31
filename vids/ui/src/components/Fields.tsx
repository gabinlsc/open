import { useEffect, useMemo, useRef, useState, type ReactNode } from "react";
import type { FrameRate } from "../gen/FrameRate";
import { comma, t } from "../i18n";
import { parseNumber } from "../number";
import { useStore } from "../store";
import { SECOND, rateLabel } from "../time";
import { Icon } from "./Icons";

/** Nombre qu'on tape, avec son nom au-dessus. */
export function Num({ label, value, min, max, unit = "", digits = 0, off, onChange }: { label: string; value: number; min: number; max: number; unit?: string; digits?: number; off?: boolean; onChange: (v: number) => void }) {
  const shown = `${String(Number(value.toFixed(digits))).replace(".", comma())}${unit}`;
  const [text, setText] = useState<string | null>(null);
  return (
    <label className="num">
      <span>{label}</span>
      <input
        inputMode="decimal"
        disabled={off}
        value={text ?? shown}
        onFocus={(e) => (setText(shown), e.currentTarget.select())}
        onChange={(e) => setText(e.target.value)}
        onBlur={() => {
          const v = parseNumber(text ?? "", value, min, max);
          setText(null);
          if (v !== value) onChange(v);
        }}
        onKeyDown={(e) => e.key === "Enter" && e.currentTarget.blur()}
      />
    </label>
  );
}

/** Durée en secondes. */
export const Secs = ({ label, value, max = 3600, off, onChange }: { label: string; value: number; max?: number; off?: boolean; onChange: (t: number) => void }) => (
  <Num label={label} value={value / SECOND} min={0} max={max} unit=" s" digits={2} off={off} onChange={(v) => onChange(Math.round(v * SECOND))} />
);

export function Pick<T extends string>({ label, value, options, onChange, className }: { label: string; value: T; options: { id: T; label: string }[]; onChange: (v: T) => void; className?: string }) {
  return (
    <label className={`num ${className ?? ""}`}>
      <span>{label}</span>
      <select value={value} onChange={(e) => onChange(e.target.value as T)}>
        {options.map((o) => (
          <option key={o.id} value={o.id}>{o.label}</option>
        ))}
      </select>
    </label>
  );
}

export const RATES: FrameRate[] = [
  { num: 24000, den: 1001 },
  { num: 24, den: 1 },
  { num: 25, den: 1 },
  { num: 30000, den: 1001 },
  { num: 30, den: 1 },
  { num: 50, den: 1 },
  { num: 60000, den: 1001 },
  { num: 60, den: 1 },
];
export function RatePick({ value, onChange }: { value: FrameRate; onChange: (r: FrameRate) => void }) {
  const id = (r: FrameRate) => `${r.num}/${r.den}`;
  const list = RATES.some((r) => id(r) === id(value)) ? RATES : [value, ...RATES];
  return <Pick label={t("Images par seconde")} value={id(value)} options={list.map((r) => ({ id: id(r), label: rateLabel(r, comma()) }))} onChange={(v) => onChange(list.find((r) => id(r) === v)!)} />;
}

/** Section qui se replie, et s'en souvient le temps de la session. */
const folded = new Set<string>();
export function Fold({ id, title, action, children, closed }: { id: string; title: string; action?: ReactNode; children: ReactNode; closed?: boolean }) {
  const [open, setOpen] = useState(!folded.has(id) && !closed);
  return (
    <section className={open ? "fold open" : "fold"}>
      <header>
        <button
          aria-expanded={open}
          onClick={() => {
            if (open) folded.add(id);
            else folded.delete(id);
            setOpen(!open);
          }}
        >
          <Icon name="chevron" size={16} />
          <h3>{title}</h3>
        </button>
        {action}
      </header>
      {open && <div className="fold-body">{children}</div>}
    </section>
  );
}

export function FontPick({ value, onChange }: { value: string; onChange: (f: string) => void }) {
  const fonts = useStore((s) => s.fonts);
  const [open, setOpen] = useState(false);
  const [find, setFind] = useState("");
  const box = useRef<HTMLDivElement>(null);
  const list = useMemo(() => fonts.filter((f) => f.toLowerCase().includes(find.trim().toLowerCase())), [fonts, find]);
  useEffect(() => {
    if (!open) return;
    const out = (e: MouseEvent) => !box.current?.contains(e.target as Node) && setOpen(false);
    window.addEventListener("mousedown", out);
    return () => window.removeEventListener("mousedown", out);
  }, [open]);
  const pick = (f: string) => {
    setOpen(false);
    onChange(f);
  };
  return (
    <div className="font" ref={box}>
      <button className="font-now" aria-expanded={open} aria-label={t("Police")} style={{ fontFamily: value || "Onest" }} onClick={() => setOpen(!open)}>
        <span>{value || "Onest"}</span>
        <Icon name="chevron" size={16} />
      </button>
      {open && (
        <div className="font-list">
          <input autoFocus placeholder={t("Chercher une police")} aria-label={t("Chercher une police")} value={find} onChange={(e) => setFind(e.target.value)} onKeyDown={(e) => e.key === "Enter" && list[0] && pick(list[0])} />
          <ul role="listbox">
            {"onest".includes(find.trim().toLowerCase()) && (
              <li>
                <button role="option" aria-selected={value === ""} onClick={() => pick("")}>Onest</button>
              </li>
            )}
            {list.slice(0, 400).map((f) => (
              <li key={f}>
                <button role="option" aria-selected={f === value} style={{ fontFamily: `"${f}"` }} onClick={() => pick(f)}>{f}</button>
              </li>
            ))}
          </ul>
        </div>
      )}
    </div>
  );
}
