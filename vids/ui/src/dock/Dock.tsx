import { useEffect, useRef, useState } from "react";
import { Monitor } from "../components/Monitor";
import { TimelineBar, Tools } from "../components/Strip";
import { t } from "../i18n";
import { Captions } from "../panels/Captions";
import { Effects } from "../panels/Effects";
import { HistoryList } from "../panels/History";
import { Inspector } from "../panels/Inspector";
import { Keyframes } from "../panels/Keyframes";
import { Markers } from "../panels/Markers";
import { Mixer } from "../panels/Mixer";
import { VoiceOver } from "../panels/VoiceOver";
import { ProjectPanel } from "../panels/Project";
import { Scopes } from "../panels/Scopes";
import { Models } from "../panels/Simple";
import { useStore } from "../store";
import { Timeline } from "../timeline/Timeline";
import { layoutOf, setLayout } from "./panels";
import { dock, isSplit, PANELS, resize, show, type Group, type Node, type PanelId, type Side, type Split } from "./tree";

const BODY: Record<PanelId, () => React.ReactNode> = {
  source: () => <Monitor which="source" />,
  program: () => <Monitor which="program" />,
  timeline: () => (
    <div className="desk">
      <TimelineBar />
      <div className="desk-in">
        <Tools />
        <Timeline />
      </div>
    </div>
  ),
  project: () => <ProjectPanel />,
  inspector: () => <Inspector />,
  effects: () => <Effects />,
  titles: () => (
    <div className="panel-pad">
      <Models />
    </div>
  ),
  captions: () => (
    <div className="panel-pad">
      <Captions />
    </div>
  ),
  mixer: () => <Mixer />,
  voice: () => (
    <div className="panel-pad">
      <VoiceOver />
    </div>
  ),
  scopes: () => <Scopes />,
  keyframes: () => <Keyframes />,
  markers: () => <Markers />,
  history: () => <HistoryList />,
};

interface Held {
  id: PanelId;
  x: number;
  y: number;
  over: PanelId | null;
  side: Side;
}

/** Les panneaux du mode Expert : on tire un onglet pour le ranger ailleurs, une gouttière pour changer les tailles. */
export function Dock() {
  const kept = useStore((s) => s.status?.prefs.ui.layout);
  const [root, setRoot] = useState<Node>(() => layoutOf(kept));
  const [held, setHeld] = useState<Held | null>(null);
  const area = useRef<HTMLDivElement>(null);
  useEffect(() => setRoot(layoutOf(kept)), [kept]);

  const grab = (e: React.PointerEvent, id: PanelId) => {
    if (e.button !== 0) return;
    const [x0, y0] = [e.clientX, e.clientY];
    let now: Held | null = null;
    const move = (m: PointerEvent) => {
      if (!now && Math.hypot(m.clientX - x0, m.clientY - y0) < 6) return;
      if (!now) useStore.getState().set({ covered: true });
      const box = [...(area.current?.querySelectorAll<HTMLElement>("[data-group]") ?? [])].find((el) => {
        const r = el.getBoundingClientRect();
        return m.clientX >= r.left && m.clientX < r.right && m.clientY >= r.top && m.clientY < r.bottom;
      });
      let side: Side = "center";
      if (box) {
        const r = box.getBoundingClientRect();
        const [u, v] = [(m.clientX - r.left) / r.width, (m.clientY - r.top) / r.height];
        // Sur les onglets ou au milieu : on rejoint le groupe. Près d'un bord : on le partage.
        const near = Math.min(u, 1 - u, v, 1 - v);
        if (m.clientY - r.top > 34 && near < 0.28) side = near === u ? "left" : near === 1 - u ? "right" : near === v ? "top" : "bottom";
      }
      now = { id, x: m.clientX, y: m.clientY, over: (box?.dataset.group as PanelId | undefined) ?? null, side };
      setHeld(now);
    };
    const stop = (drop: boolean) => {
      window.removeEventListener("pointermove", move);
      window.removeEventListener("pointerup", up);
      window.removeEventListener("keydown", key, true);
      if (now) useStore.getState().set({ covered: false });
      setHeld(null);
      if (drop && now?.over) {
        const next = dock(root, id, now.over, now.side);
        setRoot(next);
        setLayout(next);
      }
    };
    const up = () => stop(true);
    const key = (k: KeyboardEvent) => {
      if (k.key !== "Escape") return;
      k.stopPropagation();
      stop(false);
    };
    window.addEventListener("pointermove", move);
    window.addEventListener("pointerup", up);
    window.addEventListener("keydown", key, true);
  };

  const pick = (id: PanelId) => {
    const next = show(root, id);
    setRoot(next);
    setLayout(next);
  };

  return (
    <main ref={area} className="dock">
      <Branch
        node={root}
        path={[]}
        pick={pick}
        grab={grab}
        held={held}
        size={(path, i, d, min) => setRoot((r) => resize(r, path, i, d, min))}
        done={() => setRoot((r) => (setLayout(r), r))}
      />
      {held && <div className="carried" style={{ left: held.x + 12, top: held.y + 10 }}>{t(PANELS[held.id])}</div>}
    </main>
  );
}

interface BranchProps {
  node: Node;
  path: number[];
  held: Held | null;
  pick: (id: PanelId) => void;
  grab: (e: React.PointerEvent, id: PanelId) => void;
  size: (path: number[], i: number, d: number, min: number) => void;
  done: () => void;
}

function Branch(p: BranchProps) {
  return isSplit(p.node) ? <Parts {...p} node={p.node} /> : <Tabs {...p} node={p.node} />;
}

function Parts(p: BranchProps & { node: Split }) {
  const { node, path, size, done } = p;
  const box = useRef<HTMLDivElement>(null);
  const last = useRef<number | null>(null);
  const row = node.dir === "row";
  const at = (e: React.PointerEvent) => (row ? e.clientX : e.clientY);
  return (
    <div ref={box} className={`split ${node.dir}`}>
      {node.kids.map((k, i) => (
        <div key={i} className="part" style={{ flexGrow: node.sizes[i] }}>
          <Branch {...p} node={k} path={[...path, i]} />
          {i < node.kids.length - 1 && (
            <i
              className="gutter"
              role="separator"
              aria-orientation={row ? "vertical" : "horizontal"}
              onPointerDown={(e) => {
                last.current = at(e);
                e.currentTarget.setPointerCapture(e.pointerId);
              }}
              onPointerMove={(e) => {
                if (last.current === null || !box.current) return;
                const whole = row ? box.current.clientWidth : box.current.clientHeight;
                size(path, i, (at(e) - last.current) / whole, (row ? 150 : 110) / whole);
                last.current = at(e);
              }}
              onPointerUp={() => {
                last.current = null;
                done();
              }}
            />
          )}
        </div>
      ))}
    </div>
  );
}

function Tabs({ node, pick, grab, held }: BranchProps & { node: Group }) {
  const over = held?.over === node.tabs[0] ? held : null;
  return (
    <section className="group" data-group={node.tabs[0]}>
      <div className="group-tabs" role="tablist">
        {node.tabs.map((id) => (
          <button key={id} role="tab" aria-selected={id === node.on} className={id === node.on ? "on" : ""} onPointerDown={(e) => grab(e, id)} onClick={() => id !== node.on && pick(id)}>
            {t(PANELS[id])}
          </button>
        ))}
      </div>
      <div className="group-body" role="tabpanel" key={node.on} aria-label={t(PANELS[node.on])}>
        {BODY[node.on]()}
      </div>
      {over && <i className={`drop-zone ${over.side}`} />}
    </section>
  );
}
