import { useEffect, useRef, useState, type ReactNode } from "react";
import { t as tr } from "../i18n";
import { Icon, type IconName } from "./Icons";

/** Un groupe de réglages avec son titre. */
export function Block({ title, children, action }: { title?: string; children: ReactNode; action?: ReactNode }) {
  return (
    <section className="block">
      {title && (
        <header>
          <h3>{title}</h3>
          {action}
        </header>
      )}
      {children}
    </section>
  );
}

/** Bouton d'outil : dessin et nom. Actif, il prend la forme d'un quart. */
export function Tile({ icon, label, on, disabled, hint, onClick }: { icon: ReactNode; label: string; on?: boolean; disabled?: boolean; hint?: string; onClick: () => void }) {
  return (
    <button className={on ? "tile on" : "tile"} aria-pressed={on} disabled={disabled} title={hint ?? label} onClick={onClick}>
      {icon}
      <span>{label}</span>
    </button>
  );
}

/** Bouton réduit à son dessin. */
export function Tiny({ icon, label, on, disabled, onClick }: { icon: IconName; label: string; on?: boolean; disabled?: boolean; onClick: () => void }) {
  return (
    <button className={on ? "tiny on" : "tiny"} aria-pressed={on} aria-label={label} title={label} disabled={disabled} onClick={onClick}>
      <Icon name={icon} size={18} />
    </button>
  );
}

/** Interrupteur. */
export function Switch({ label, on, onChange }: { label: string; on: boolean; onChange: (on: boolean) => void }) {
  return (
    <button className="switch" role="switch" aria-checked={on} aria-label={label} title={label} onClick={() => onChange(!on)}>
      <i aria-hidden="true" />
    </button>
  );
}

export function Segments<T extends string>({ label, value, options, onChange }: { label: string; value: T; options: { id: T; label: ReactNode; title?: string }[]; onChange: (v: T) => void }) {
  return (
    <div className="segments" role="radiogroup" aria-label={label}>
      {options.map((o) => (
        <button key={o.id} role="radio" aria-checked={value === o.id} aria-label={o.title} title={o.title} className={value === o.id ? "on" : ""} onClick={() => value !== o.id && onChange(o.id)}>
          {o.label}
        </button>
      ))}
    </div>
  );
}

/** Choix libre d'une couleur : n'envoie que la couleur retenue, pas toutes celles survolées. */
export function ColorInput({ label, value, onChange }: { label: string; value: string; onChange: (c: string) => void }) {
  const ref = useRef<HTMLInputElement>(null);
  const [local, setLocal] = useState(value);
  const send = useRef(onChange);
  send.current = onChange;
  useEffect(() => setLocal(value), [value]);
  useEffect(() => {
    const el = ref.current;
    const done = () => el && send.current(el.value);
    el?.addEventListener("change", done);
    return () => el?.removeEventListener("change", done);
  }, []);
  return <input ref={ref} type="color" aria-label={label} title={label} value={local} onChange={(e) => setLocal(e.target.value)} />;
}

const COLORS: [string, string][] = [
  ["#000000", "Noir"],
  ["#6b6b73", "Gris"],
  ["#ffffff", "Blanc"],
  ["#d92d20", "Rouge"],
  ["#f97316", "Orange"],
  ["#ffc93c", "Jaune"],
  ["#16a34a", "Vert"],
  ["#0e9aa7", "Turquoise"],
  ["#2563eb", "Bleu"],
  ["#5e2370", "Prune"],
  ["#d3a6e3", "Lilas"],
  ["#ff8fa3", "Rose"],
];

/** Couleurs prêtes, et le choix libre du système. */
export function Swatches({ label, value, onChange }: { label: string; value: string | null; onChange: (c: string) => void }) {
  const known = COLORS.some(([c]) => c === value?.toLowerCase());
  return (
    <div className="swatches" role="group" aria-label={label}>
      {COLORS.map(([c, name]) => (
        <button key={c} className="swatch" style={{ background: c }} aria-label={tr(name)} title={tr(name)} aria-pressed={value?.toLowerCase() === c} onClick={() => onChange(c)} />
      ))}
      <label className={known || !value ? "swatch free" : "swatch free chosen"} style={known || !value ? undefined : { background: value }} title={tr("Autre couleur…")}>
        <ColorInput label={tr("Autre couleur…")} value={value ?? "#5e2370"} onChange={onChange} />
      </label>
    </div>
  );
}
