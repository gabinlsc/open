import { Component, type ReactNode } from "react";
import { t } from "../i18n";

/** Dernier filet : si l'interface casse, le montage vit toujours dans le moteur. On la rouvre, et tout est là. */
export class Crash extends Component<{ children: ReactNode }, { broken: boolean }> {
  state = { broken: false };

  static getDerivedStateFromError() {
    return { broken: true };
  }

  render() {
    if (!this.state.broken) return this.props.children;
    return (
      <div className="crash" role="alert">
        <h1>{t("L'affichage s'est arrêté")}</h1>
        <p>{t("Votre montage est intact. Rouvrez l'affichage pour continuer.")}</p>
        <button className="btn sun" autoFocus onClick={() => location.reload()}>{t("Rouvrir l'affichage")}</button>
      </div>
    );
  }
}
