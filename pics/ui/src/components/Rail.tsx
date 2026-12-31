import { t as tr } from "../i18n";
import { goTo } from "../actions";
import { useStore, type Space } from "../store";
import { Icon, type IconName } from "./Icons";

export const SPACES: { id: Space; label: string; icon: IconName }[] = [
  { id: "retouch", label: "Retoucher", icon: "retouch" },
  { id: "cutout", label: "Détourer", icon: "cutout" },
  { id: "paint", label: "Peindre", icon: "paint" },
  { id: "text", label: "Texte et formes", icon: "text" },
  { id: "export", label: "Exporter", icon: "export" },
];

/** Les cinq espaces du mode Simple. */
export function Rail() {
  const space = useStore((s) => s.space);
  return (
    <nav className="rail" aria-label={tr("Espaces de travail")}>
      {SPACES.map((s) => (
        <button key={s.id} className={space === s.id ? "space on" : "space"} aria-current={space === s.id ? "page" : undefined} onClick={() => goTo(s.id)}>
          <Icon name={s.icon} size={24} />
          <span>{tr(s.label)}</span>
        </button>
      ))}
    </nav>
  );
}
