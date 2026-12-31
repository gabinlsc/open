import { useEffect, useLayoutEffect, useRef, useState } from "react";
import { t as tr } from "../i18n";
import { ACTIONS, runAction } from "../actions";
import { prettyChord } from "../keys";
import { activeLayer, useStore } from "../store";

type Entry = string | null;

/** Menu du clic droit, sur l'image ou sur un calque : seulement ce qui sert à ce moment-là. */
export function ContextMenu() {
  const at = useStore((s) => s.context);
  return at ? <Menu key={`${at.x},${at.y}`} x={at.x} y={at.y} /> : null;
}

function Menu({ x, y }: { x: number; y: number }) {
  const ref = useRef<HTMLDivElement>(null);
  const [pos, setPos] = useState({ left: x, top: y });
  const keymap = useStore((s) => s.keymap);
  const selected = useStore((s) => s.snapshot?.hasSelection ?? false);
  const expert = useStore((s) => s.expert);
  const layer = useStore(activeLayer);
  const close = () => useStore.getState().setContext(null);

  const entries: Entry[] = [
    ...(layer?.text ? ["layer.edit_text", null] : []),
    ...(selected ? ["select.clear", "select.keep", "select.to_layer", "select.fill", "ai.inpaint", "image.crop_selection", "select.none", null] : []),
    "edit.cut",
    "edit.copy",
    "edit.paste",
    null,
    ...(layer?.paintable && !selected ? ["ai.cutout", null] : []),
    "layer.duplicate",
    "layer.merge_down",
    ...(expert ? ["layer.group", "layer.mask_reveal", "layer.rasterize"] : []),
    "layer.up",
    "layer.down",
    "layer.delete",
  ];

  useLayoutEffect(() => {
    const el = ref.current;
    if (!el) return;
    setPos({ left: Math.max(8, Math.min(x, window.innerWidth - el.offsetWidth - 8)), top: Math.max(8, Math.min(y, window.innerHeight - el.offsetHeight - 8)) });
    el.querySelector<HTMLElement>("[role=menuitem]:not([aria-disabled=true])")?.focus();
  }, [x, y]);

  useEffect(() => {
    const down = (e: MouseEvent) => !ref.current?.contains(e.target as Node) && close();
    window.addEventListener("mousedown", down);
    window.addEventListener("blur", close);
    window.addEventListener("resize", close);
    return () => {
      window.removeEventListener("mousedown", down);
      window.removeEventListener("blur", close);
      window.removeEventListener("resize", close);
    };
  }, []);

  const onKeyDown = (e: React.KeyboardEvent) => {
    const items = [...(ref.current?.querySelectorAll<HTMLElement>("[role=menuitem]:not([aria-disabled=true])") ?? [])];
    const i = items.indexOf(document.activeElement as HTMLElement);
    if (e.key === "ArrowDown") items[(i + 1) % items.length]?.focus();
    else if (e.key === "ArrowUp") items[(i - 1 + items.length) % items.length]?.focus();
    else if (e.key === "Escape" || e.key === "Tab") close();
    else return;
    e.preventDefault();
    e.stopPropagation();
  };

  return (
    <div ref={ref} className="dropdown context" role="menu" aria-label={tr("Actions")} style={pos} onKeyDown={onKeyDown} onContextMenu={(e) => e.preventDefault()}>
      {entries.map((id, i) => {
        if (id === null) return <hr key={i} role="separator" />;
        const def = ACTIONS[id];
        const chord = keymap[id]?.[0];
        const off = def?.enabled?.() === false;
        return (
          <button
            key={id}
            role="menuitem"
            aria-disabled={off}
            tabIndex={-1}
            className="item"
            onClick={() => {
              if (off) return;
              close();
              runAction(id);
            }}
          >
            <span className="label">{tr(def?.label ?? id, "action")}</span>
            {chord && <kbd>{prettyChord(chord)}</kbd>}
          </button>
        );
      })}
    </div>
  );
}
