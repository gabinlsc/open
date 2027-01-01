import { api } from "../api";
import { Block, Segments, Tile, Tiny } from "../components/Bits";
import { Icon } from "../components/Icons";
import { ParamSlider, ofClip } from "../components/Param";
import type { Clip } from "../gen/Clip";
import type { Blend } from "../gen/Blend";
import type { Fit } from "../gen/Fit";
import { t } from "../i18n";
import { resetClip } from "../actions";
import { useStore } from "../store";
import { Pick } from "../components/Fields";

const patch = (c: Clip, p: object) => useStore.getState().edit({ op: "patch", ids: [c.id], patch: p });

/** Comment l'image remplit le cadre. */
export function FitPick({ clip }: { clip: Clip }) {
  const fits: { id: Fit; label: string }[] = [
    { id: "contain", label: "Tout voir" },
    { id: "cover", label: "Remplir" },
    { id: "blur", label: "Fond flou" },
  ];
  return <Segments label={t("Cadrage")} value={clip.look.fit} options={fits.map((f) => ({ id: f.id, label: t(f.label) }))} onChange={(fit) => void patch(clip, { fit })} />;
}

export function Flips({ clip }: { clip: Clip }) {
  const { flipH, flipV } = clip.look;
  const turn = (d: number) => {
    const r = ((((clip.look.rotation.v + d + 180) % 360) + 360) % 360) - 180;
    void useStore.getState().edit({ op: "set", target: { on: "clip", id: clip.id }, path: "look.rotation", t: 0, v: r });
  };
  return (
    <div className="tinies five">
      <Tiny icon="rotateLeft" label={t("Tourner à gauche")} onClick={() => turn(-90)} />
      <Tiny icon="rotateRight" label={t("Tourner à droite")} onClick={() => turn(90)} />
      <Tiny icon="flipH" label={t("Miroir")} on={flipH} onClick={() => void patch(clip, { flipH: !flipH })} />
      <Tiny icon="flipV" label={t("Miroir vertical")} on={flipV} onClick={() => void patch(clip, { flipV: !flipV })} />
      <Tiny icon="undo" label={t("Remettre le cadre à zéro")} onClick={resetClip} />
    </div>
  );
}

/** Position, taille et recadrage, avec leurs images clés. */
export function FrameFull({ clip }: { clip: Clip }) {
  const o = ofClip(clip);
  const handle = useStore((s) => s.handle);
  const blends = useStore((s) => s.catalog?.blends) ?? [];
  const media = clip.content.kind === "media" || clip.content.kind === "sequence" || clip.content.kind === "angle";
  return (
    <>
      {media && <FitPick clip={clip} />}
      <ParamSlider owner={o} path="look.x" label={t("Position X")} min={-150} max={150} step={0.1} unit=" %" />
      <ParamSlider owner={o} path="look.y" label={t("Position Y")} min={-150} max={150} step={0.1} unit=" %" />
      <ParamSlider owner={o} path="look.scale" label={t("Échelle")} min={0} max={500} step={0.1} rest={100} unit=" %" curve={2} />
      <ParamSlider owner={o} path="look.stretch" label={t("Étirement")} min={10} max={400} step={1} rest={100} unit=" %" curve={2} />
      <ParamSlider owner={o} path="look.rotation" label={t("Rotation")} min={-180} max={180} step={0.1} rest={0} unit="°" />
      <ParamSlider owner={o} path="look.opacity" label={t("Opacité")} min={0} max={100} step={1} rest={100} unit=" %" />
      <Pick label={t("Mode de fusion")} value={clip.look.blend} options={blends.map(([id, label]) => ({ id, label: t(label) }))} onChange={(blend: Blend) => void patch(clip, { blend })} />
      <Flips clip={clip} />
      <Block
        title={t("Recadrer")}
        action={
          <button className={handle === "crop" ? "btn small" : "btn ghost small"} aria-pressed={handle === "crop"} onClick={() => useStore.getState().set({ handle: handle === "crop" ? "transform" : "crop" })}>
            {handle === "crop" ? t("Terminé") : t("Dans l'image")}
          </button>
        }
      >
        {(
          [
            ["cropLeft", "Gauche"],
            ["cropRight", "Droite"],
            ["cropTop", "Haut"],
            ["cropBottom", "Bas"],
          ] as const
        ).map(([k, label]) => (
          <ParamSlider key={k} owner={o} path={`look.${k}`} label={t(label)} min={0} max={100} step={0.1} rest={0} unit=" %" />
        ))}
      </Block>
      <Block title={t("Point d'ancrage")}>
        <ParamSlider owner={o} path="look.anchorX" label="X" min={-100} max={100} step={0.5} unit=" %" />
        <ParamSlider owner={o} path="look.anchorY" label="Y" min={-100} max={100} step={0.5} unit=" %" />
      </Block>
    </>
  );
}

export function CropTile() {
  const handle = useStore((s) => s.handle);
  return <Tile icon={<Icon name="crop" />} label={handle === "crop" ? t("Terminé") : t("Recadrer")} on={handle === "crop"} onClick={() => useStore.getState().set({ handle: handle === "crop" ? "transform" : "crop" })} />;
}

/** Aperçu au survol : l'image exacte, sans rien changer. */
export const peek = (op: Parameters<typeof api.preview>[0]) => void api.preview(op, true).catch(() => undefined);
