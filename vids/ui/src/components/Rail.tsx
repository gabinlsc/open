import { goTo } from "../actions";
import { t } from "../i18n";
import { useStore, type Space } from "../store";
import { Icon, type IconName } from "./Icons";

export const SPACES: { id: Space; label: string; icon: IconName }[] = [
  { id: "cut", label: "Monter", icon: "scissors" },
  { id: "image", label: "Image", icon: "sliders" },
  { id: "sound", label: "Son", icon: "sound" },
  { id: "text", label: "Texte", icon: "text" },
  { id: "export", label: "Exporter", icon: "export" },
];

/** Les cinq espaces du mode Simple. */
export function Rail() {
  const space = useStore((s) => s.space);
  return (
    <nav className="rail" aria-label={t("Espaces de travail")}>
      {SPACES.map((s) => (
        <button key={s.id} className={space === s.id ? "space on" : "space"} aria-current={space === s.id ? "page" : undefined} onClick={() => goTo(s.id)}>
          <Icon name={s.icon} size={24} />
          <span>{t(s.label, "espace")}</span>
        </button>
      ))}
    </nav>
  );
}
