import { t, tm } from "./i18n";
import { getCurrentWebview } from "@tauri-apps/api/webview";
import { useEffect, useRef, useState } from "react";
import { api, CommandError, events, type CursorEvent, type Snapshot } from "./api";
import { dropPaths, goTo, runAction } from "./actions";
import { Dialogs } from "./components/Dialogs";
import { CanvasArea } from "./components/CanvasArea";
import { ContextMenu } from "./components/ContextMenu";
import { Rail } from "./components/Rail";
import { SidePanel } from "./components/SidePanel";
import { Icon } from "./components/Icons";
import { physicalRect } from "./canvasHost";
import { Tabs } from "./components/Tabs";
import { Toolbar } from "./components/Toolbar";
import { TopBar } from "./components/TopBar";
import { buildLookup, chordFromEvent } from "./keys";
import { errorText, useStore } from "./store";
import { applyTheme } from "./theme";

/** On écrit dans un champ : les raccourcis d'une touche lui appartiennent. Un curseur ou une case ne sont pas des champs. */
const isTyping = (t: EventTarget | null) =>
  t instanceof HTMLElement && (t.isContentEditable || t.tagName === "TEXTAREA" || t.tagName === "SELECT" || (t instanceof HTMLInputElement && !["range", "checkbox", "radio", "color", "button"].includes(t.type)));
/** Atteint avec Tab : Espace et Entrée l'actionnent au lieu de servir de raccourcis. */
const isPicked = (t: EventTarget | null) => t instanceof HTMLElement && t.tagName === "BUTTON" && t.matches(":focus-visible");
const ARROWS: Record<string, [number, number]> = { ArrowLeft: [-1, 0], ArrowRight: [1, 0], ArrowUp: [0, -1], ArrowDown: [0, 1] };

export function App() {
  const ready = useStore((s) => s.ready);
  const themeChoice = useStore((s) => s.themeChoice);
  // Changer de langue remonte l'interface : chaque libellé est relu dans la nouvelle langue.
  const lang = useStore((s) => s.lang);
  const gpuError = useStore((s) => s.gpuError);
  const notice = useStore((s) => s.notice);
  const keymap = useStore((s) => s.keymap);
  const expert = useStore((s) => s.expert);
  const docs = useStore((s) => s.snapshot?.docs.length ?? 0);
  const [dropping, setDropping] = useState(false);
  const lookup = useRef(new Map<string, string>());
  lookup.current = buildLookup(keymap);

  useEffect(() => {
    void useStore.getState().init();
  }, []);

  // Thème : appliqué à l'interface et transmis au cœur (fond du canvas natif).
  useEffect(() => {
    if (!ready) return;
    const push = () => void api.setTheme(themeChoice, applyTheme(themeChoice)).catch(() => undefined);
    push();
    const mq = window.matchMedia("(prefers-color-scheme: dark)");
    mq.addEventListener("change", push);
    return () => mq.removeEventListener("change", push);
  }, [ready, themeChoice]);

  // Événements du cœur. Les mises à jour de vue peuvent arriver plus vite que l'affichage
  // (molette, glisser) : on ne garde que la dernière par image.
  useEffect(() => {
    let frame = 0;
    let pendingState: Snapshot | null = null;
    let pendingCursor: CursorEvent | null = null;
    const flush = () => {
      frame = 0;
      if (pendingState) useStore.getState().apply(pendingState);
      if (pendingCursor) useStore.getState().setCursor(pendingCursor);
      pendingState = pendingCursor = null;
    };
    const schedule = () => {
      if (!frame) frame = requestAnimationFrame(flush);
    };
    const subs = [
      events.onState((s) => ((pendingState = s), schedule())),
      events.onCursor((c) => ((pendingCursor = c), schedule())),
      events.onGpuError((m) => useStore.getState().setGpuError(m)),
      events.onQuit(() => useStore.getState().setDialog({ kind: "quit" })),
      events.onDropped((paths) => void dropPaths(paths)),
      events.onToolError((e) => useStore.getState().notify({ kind: "error", text: errorText(new CommandError(e.code, e.message)) })),
      events.onCanvas((e) => {
        const s = useStore.getState();
        // Ce qu'on tapait dans un champ est fini dès qu'on touche à l'image.
        if (e.kind === "press") return (document.activeElement as HTMLElement | null)?.blur();
        if (e.kind === "edit_text") {
          // Double-clic sur un texte depuis un autre espace : on va là où il s'écrit.
          if (!s.expert && s.space !== "text") goTo("text");
          return s.askText();
        }
        const r = physicalRect();
        const dpr = window.devicePixelRatio || 1;
        if (r) s.setContext({ x: (r.x + e.x) / dpr, y: (r.y + e.y) / dpr });
      }),
      events.onOpenFailed((m) => useStore.getState().notify({ kind: "error", text: m.join("\n") })),
    ];
    return () => {
      if (frame) cancelAnimationFrame(frame);
      subs.forEach((p) => void p.then((off) => off()));
    };
  }, []);

  // Autre image, ou retour au mode Simple : on reprend l'outil de l'espace.
  const docId = useStore((s) => s.snapshot?.activeId ?? null);
  useEffect(() => {
    const s = useStore.getState();
    if (docId !== null && !s.expert) goTo(s.space);
  }, [docId, expert]);

  // Glisser-déposer de fichiers sur l'interface (le canvas natif gère le sien).
  useEffect(() => {
    const sub = getCurrentWebview().onDragDropEvent((e) => {
      setDropping(e.payload.type === "enter" || e.payload.type === "over");
      if (e.payload.type === "drop") void dropPaths(e.payload.paths);
    });
    return () => void sub.then((off) => off());
  }, []);

  // Raccourcis clavier + barre d'espace (main temporaire).
  useEffect(() => {
    const onKeyDown = (e: KeyboardEvent) => {
      const s = useStore.getState();
      if (isTyping(e.target) || s.dialog || s.menuOpen || s.context) return;
      if (isPicked(e.target) && (e.code === "Space" || e.key === "Enter")) return;
      const arrow = ARROWS[e.key];
      if (arrow && !e.ctrlKey && !e.altKey && s.snapshot?.tool === "move" && s.snapshot.docs.length > 0 && !(e.target instanceof HTMLInputElement)) {
        const step = e.shiftKey ? 10 : 1;
        e.preventDefault();
        void s.run(() => api.layerNudge(arrow[0] * step, arrow[1] * step));
        return;
      }
      if (e.code === "Space" && !e.repeat) void api.setPanModifier(true).catch(() => undefined);
      const chord = chordFromEvent(e);
      const action = chord ? lookup.current.get(chord) : undefined;
      if (action) {
        e.preventDefault();
        runAction(action);
      } else if (e.code === "Space") {
        e.preventDefault();
      }
    };
    const onKeyUp = (e: KeyboardEvent) => {
      if (e.code === "Space") void api.setPanModifier(false).catch(() => undefined);
    };
    // Un bouton cliqué à la souris ne garde pas la main : la barre d'espace doit continuer de déplacer l'image.
    const onClick = (e: MouseEvent) => {
      const b = e.target instanceof Element ? e.target.closest("button") : null;
      if (b && e.detail > 0 && document.activeElement === b && !b.closest(".modal, .dropdown, .menubar")) b.blur();
    };
    const onBlur = () => void api.setPanModifier(false).catch(() => undefined);
    window.addEventListener("keydown", onKeyDown);
    window.addEventListener("keyup", onKeyUp);
    window.addEventListener("blur", onBlur);
    window.addEventListener("click", onClick);
    return () => {
      window.removeEventListener("keydown", onKeyDown);
      window.removeEventListener("keyup", onKeyUp);
      window.removeEventListener("blur", onBlur);
      window.removeEventListener("click", onClick);
    };
  }, []);

  useEffect(() => {
    if (!notice) return;
    const t = setTimeout(() => useStore.getState().notify(null), notice.kind === "error" ? 9000 : 4000);
    return () => clearTimeout(t);
  }, [notice]);

  if (!ready) return null;
  return (
    <div className={dropping ? "app dropping" : "app"} key={lang}>
      <TopBar />
      {gpuError && (
        <div className="banner" role="alert">
          {t("L'affichage n'a pas pu démarrer :")} {tm(gpuError)}
        </div>
      )}
      {(expert || docs > 1) && <Tabs />}
      <main className={docs > 0 ? "main" : "main empty"}>
        {docs > 0 && (expert ? <Toolbar /> : <Rail />)}
        <CanvasArea />
        {docs > 0 && <SidePanel />}
      </main>
      <Dialogs />
      <ContextMenu />
      {notice && (
        <div className={`toast ${notice.kind}`} role={notice.kind === "error" ? "alert" : "status"}>
          <span className="toast-text">{notice.text}</span>
          <button className="toast-close" aria-label={t("Fermer")} onClick={() => useStore.getState().notify(null)}>
            <Icon name="plus" size={18} />
          </button>
        </div>
      )}
    </div>
  );
}
