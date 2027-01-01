import { getCurrentWebview } from "@tauri-apps/api/webview";
import { useEffect, useRef, useState } from "react";
import { customKeys, goTo, keymap, runAction, syncLoop, takePaths } from "./actions";
import { api, CommandError, events, type Overlay, type Snapshot } from "./api";
import { ContextMenu } from "./components/ContextMenu";
import { Dialogs } from "./components/Dialogs";
import { Home } from "./components/Home";
import { Icon } from "./components/Icons";
import { hosts, Monitor } from "./components/Monitor";
import { ofClip } from "./components/Param";
import { Rail } from "./components/Rail";
import { Strip } from "./components/Strip";
import { TopBar } from "./components/TopBar";
import { Dock } from "./dock/Dock";
import { t, tm } from "./i18n";
import { buildLookup, chordFromEvent } from "./keys";
import { expand, extentOf, hasAngles } from "./model";
import { head, onTick } from "./playhead";
import { pickColor } from "./panels/Color";
import { SimplePanel } from "./panels/Simple";
import { complain, current, errorText, isEmpty, sequence, useStore } from "./store";
import { applyTheme } from "./theme";
import { refreshMedia } from "./timeline/media";
import { Timeline } from "./timeline/Timeline";

/** On écrit dans un champ : les raccourcis d'une touche lui appartiennent. Un curseur ou une case ne sont pas des champs. */
const isTyping = (e: EventTarget | null) =>
  e instanceof HTMLElement && (e.isContentEditable || e.tagName === "TEXTAREA" || e.tagName === "SELECT" || (e instanceof HTMLInputElement && !["range", "checkbox", "radio", "color", "button"].includes(e.type)));
/** Atteint avec Tab : Espace et Entrée l'actionnent au lieu de servir de raccourcis. */
const isPicked = (e: EventTarget | null) => e instanceof HTMLElement && e.tagName === "BUTTON" && e.matches(":focus-visible");

export function App() {
  const ready = useStore((s) => s.ready);
  const theme = useStore((s) => s.theme);
  // Changer de langue remonte l'interface : chaque libellé est relu dans la nouvelle langue.
  const lang = useStore((s) => s.lang);
  const gpuError = useStore((s) => s.gpuError);
  const expert = useStore((s) => s.expert);
  const home = useStore((s) => isEmpty(s) && !s.started);
  const [dropping, setDropping] = useState(false);

  useEffect(() => {
    void useStore.getState().init();
  }, []);

  useEffect(() => {
    if (!ready) return;
    const push = () => void api.theme(theme, applyTheme(theme)).catch(() => undefined);
    push();
    const mq = window.matchMedia("(prefers-color-scheme: dark)");
    mq.addEventListener("change", push);
    return () => mq.removeEventListener("change", push);
  }, [ready, theme]);

  useEngine();
  useOverlay();
  useBackstage();
  useKeys();

  useEffect(() => {
    const sub = getCurrentWebview().onDragDropEvent((e) => {
      setDropping(e.payload.type === "enter" || e.payload.type === "over");
      if (e.payload.type === "drop") void takePaths(e.payload.paths);
    });
    return () => void sub.then((off) => off());
  }, []);

  if (!ready) return null;
  return (
    <div className={dropping ? "app dropping" : "app"} key={lang}>
      <TopBar />
      {gpuError && (
        <div className="banner" role="alert">
          {t("L'image ne peut pas s'afficher :")} {tm(gpuError)}
        </div>
      )}
      {home ? <Home /> : expert ? <Dock /> : <Simple />}
      <Dialogs />
      <ContextMenu />
      <Carried />
      <Importing />
      <Listening />
      <Toast />
    </div>
  );
}

const LOW = 150;
/** Mode Simple : les espaces, l'image, les réglages, et le montage en bas. */
function Simple() {
  const saved = Number(useStore.getState().status?.prefs.ui.deck);
  const [deck, setDeck] = useState(saved >= LOW ? saved : 236);
  const held = useRef<{ y: number; h: number } | null>(null);
  return (
    <main className="main" style={{ gridTemplateRows: `minmax(0, 1fr) ${deck}px` }}>
      <Rail />
      <div className="stage">
        <Monitor which="program" />
      </div>
      <SimplePanel />
      <div className="deck">
        <i
          className="deck-size"
          role="separator"
          aria-orientation="horizontal"
          title={t("Tirer pour agrandir le montage")}
          onPointerDown={(e) => {
            held.current = { y: e.clientY, h: deck };
            e.currentTarget.setPointerCapture(e.pointerId);
          }}
          onPointerMove={(e) => held.current && setDeck(Math.max(LOW, Math.min(window.innerHeight - 360, held.current.h + held.current.y - e.clientY)))}
          onPointerUp={() => {
            held.current = null;
            useStore.getState().keep("deck", deck);
          }}
        />
        <Strip />
        <Timeline />
      </div>
    </main>
  );
}

/** Ce que dit le moteur. */
function useEngine() {
  useEffect(() => {
    let frame = 0;
    let pending: Snapshot | null = null;
    const flush = () => {
      frame = 0;
      if (pending) useStore.getState().apply(pending);
      pending = null;
    };
    const get = useStore.getState;
    const subs = [
      // Plusieurs états dans la même image : seul le dernier compte.
      events.state((s) => ((pending = s), (frame ||= requestAnimationFrame(flush)))),
      events.tick(onTick),
      events.importing((importing) => get().set({ importing: importing.done >= importing.total ? null : importing })),
      events.exports((jobs) => {
        for (const j of jobs) {
          const old = get().jobs.find((x) => x.id === j.id);
          if (old?.state === "running" && j.state === "done")
            get().set({ notice: { kind: "info", text: `${j.name} ${t("est prêt.")}`, action: { label: t("Voir le fichier"), run: () => void api.reveal(j.path) } } });
          if (old?.state === "running" && j.state === "failed") complain(tm(j.error ?? ""));
        }
        get().set({ jobs });
      }),
      events.task((task) => get().set({ task })),
      events.touched(refreshMedia),
      events.backstage((backstage) => get().set({ backstage })),
      events.gpuError((gpuError) => get().set({ gpuError })),
      events.quit(() => {
        const s = get();
        const busy = s.jobs.some((j) => j.state === "running" || j.state === "waiting");
        if ((s.snapshot?.dirty && !isEmpty(s)) || busy) s.set({ dialog: { kind: "quit" } });
        else void api.quit();
      }),
      events.dropped((paths) => void takePaths(paths)),
      events.toolError((e) => complain(errorText(new CommandError(e.code, e.message)))),
      events.openFailed((list) => complain(list.map(([f, why]) => `${f} : ${tm(why)}`).join("\n"))),
      events.pick(({ u, v }) => {
        const c = current(get());
        if (c) void pickColor(ofClip(c), u, v).catch((e) => complain(errorText(e)));
      }),
      events.canvas((e) => {
        const s = get();
        const q = sequence(s);
        // Ce qu'on tapait dans un champ est fini dès qu'on touche à l'image.
        if (e.kind === "press") {
          (document.activeElement as HTMLElement | null)?.blur();
          return s.set({ focus: e.monitor });
        }
        if (e.kind === "select") return s.select(e.id === null || !q ? [] : [...expand(q, [e.id]).filter((x) => x !== e.id), e.id]);
        if (e.kind === "edit_text") {
          s.select([e.id]);
          if (!s.expert) goTo("text");
          return s.set({ editText: s.editText + 1 });
        }
        if (e.kind === "zoom") return void window.dispatchEvent(new CustomEvent("monitor-zoom", { detail: { monitor: e.monitor, zoom: e.zoom } }));
        if (e.kind === "angle") return void s.edit({ op: "cut_angle", t: head(), angle: e.angle });
        if (e.kind === "menu") {
          const r = hosts[e.monitor]?.getBoundingClientRect();
          const dpr = window.devicePixelRatio || 1;
          if (r) s.set({ context: { x: r.left + e.x / dpr, y: r.top + e.y / dpr, on: "monitor" } });
        }
      }),
    ];
    return () => {
      if (frame) cancelAnimationFrame(frame);
      subs.forEach((p) => void p.then((off) => off()));
    };
  }, []);
}

/** Dit au moteur quelles poignées dessiner sur l'image. */
function useOverlay() {
  const overlay = useStore((s): string => {
    const c = current(s);
    const still = !s.expert && (s.space === "sound" || s.space === "export");
    const angles = s.expert && s.cameras && hasAngles(sequence(s));
    const tool: Overlay["tool"] = angles ? "angles" : still ? "none" : s.mask ? "mask" : s.handle;
    return JSON.stringify({ tool, clip: c?.id ?? null, mask: s.mask?.mask ?? null, effect: s.mask?.effect ?? null, guides: s.guides, compare: s.compare } satisfies Overlay);
  });
  useEffect(() => void api.overlay(JSON.parse(overlay) as Overlay).catch(() => undefined), [overlay]);
  // La boucle suit les points et la durée du montage.
  const range = useStore((s) => {
    const q = sequence(s);
    return q ? `${s.loop} ${q.id} ${q.markIn} ${q.markOut} ${extentOf(q)}` : "";
  });
  useEffect(syncLoop, [range]);
}

/** Ce qui est rendu dépend du montage : on redemande quand il change, sans suivre chaque pixel d'un geste. */
function useBackstage() {
  const project = useStore((s) => (s.expert ? s.snapshot?.project : undefined));
  useEffect(() => {
    if (!project) return;
    const timer = setTimeout(() => void api.backstage().then((backstage) => useStore.getState().set({ backstage }), () => undefined), 200);
    return () => clearTimeout(timer);
  }, [project]);
}

function useKeys() {
  const custom = useStore((s) => customKeys(s.status?.prefs.ui));
  const lookup = useRef(new Map<string, string>());
  lookup.current = buildLookup(keymap(custom));
  useEffect(() => {
    const down = (e: KeyboardEvent) => {
      const s = useStore.getState();
      if (isTyping(e.target) || s.dialog || s.menuOpen || s.context) return;
      if (isPicked(e.target) && (e.code === "Space" || e.key === "Enter")) return;
      // Les flèches d'un curseur règlent le curseur.
      if (e.target instanceof HTMLInputElement && e.key.startsWith("Arrow")) return;
      const chord = chordFromEvent(e);
      const action = chord ? lookup.current.get(chord) : undefined;
      // Une touche tenue ne répète que ce qui avance pas à pas.
      if (e.repeat && action && !/^(play\.(next|prev)|edit\.(undo|redo)|view\.zoom)/.test(action)) return e.preventDefault();
      if (action) {
        e.preventDefault();
        runAction(action);
      }
    };
    // Un bouton cliqué à la souris ne garde pas la main : la barre d'espace doit continuer de lire et d'arrêter.
    const click = (e: MouseEvent) => {
      const b = e.target instanceof Element ? e.target.closest("button") : null;
      if (b && e.detail > 0 && document.activeElement === b && !b.closest(".modal, .dropdown, .menubar")) b.blur();
    };
    // Le menu du navigateur n'a rien à faire ici, sauf là où l'on écrit.
    const menu = (e: MouseEvent) => !isTyping(e.target) && e.preventDefault();
    window.addEventListener("keydown", down);
    window.addEventListener("click", click);
    window.addEventListener("contextmenu", menu);
    return () => {
      window.removeEventListener("keydown", down);
      window.removeEventListener("click", click);
      window.removeEventListener("contextmenu", menu);
    };
  }, []);
}

/** Ce qu'on transporte à la souris. */
function Carried() {
  const cargo = useStore((s) => s.cargo);
  return cargo && <div className="carried" style={{ left: cargo.x + 12, top: cargo.y + 10 }}>{cargo.label}</div>;
}

function Importing() {
  const v = useStore((s) => s.importing);
  if (!v || v.total < 1) return null;
  return (
    <div className="toast" role="status">
      <div className="toast-text">
        {`${t("Lecture des fichiers")} ${Math.min(v.done + 1, v.total)} / ${v.total}`}
        <div className="bar">
          <i style={{ width: `${(v.done / v.total) * 100}%` }} />
        </div>
      </div>
    </div>
  );
}

/** La transcription dure : on la suit et on l'arrête d'où qu'on soit. */
function Listening() {
  const task = useStore((s) => s.task);
  // Une fenêtre ouverte pour cette analyse la montre déjà.
  const shown = useStore((s) => s.dialog?.kind);
  if (!task || shown === task.what) return null;
  const { done } = task;
  return (
    <div className="toast" role="status">
      <div className="toast-text">
        {`${t(task.what === "scenes" ? "Vids regarde votre vidéo" : "Vids écoute votre film")} ${Math.floor(done * 100)} %`}
        <div className="bar">
          <i style={{ width: `${done * 100}%` }} />
        </div>
      </div>
      <button className="toast-action" onClick={() => void api.taskStop()}>{t("Arrêter")}</button>
    </div>
  );
}

function Toast() {
  const notice = useStore((s) => s.notice);
  const close = () => useStore.getState().set({ notice: null });
  useEffect(() => {
    if (!notice) return;
    const timer = setTimeout(close, notice.kind === "error" ? 9000 : notice.action ? 8000 : 4000);
    return () => clearTimeout(timer);
  }, [notice]);
  if (!notice) return null;
  return (
    <div className={`toast ${notice.kind}`} role={notice.kind === "error" ? "alert" : "status"}>
      <span className="toast-text">{notice.text}</span>
      {notice.action && (
        <button
          className="toast-action"
          onClick={() => {
            notice.action?.run();
            close();
          }}
        >
          {notice.action.label}
        </button>
      )}
      <button className="toast-close" aria-label={t("Fermer")} onClick={close}>
        <Icon name="plus" size={18} />
      </button>
    </div>
  );
}
