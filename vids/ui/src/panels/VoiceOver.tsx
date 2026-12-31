import { useEffect, useRef, useState } from "react";
import { api } from "../api";
import { syncLoop } from "../actions";
import { Icon } from "../components/Icons";
import { Switch } from "../components/Bits";
import { t, tm } from "../i18n";
import { head } from "../playhead";
import { complain, useStore } from "../store";
import { clock, SECOND } from "../time";

type Phase = { is: "rest" } | { is: "count"; left: number } | { is: "on"; seconds: number };

/** Voix off : on parle pendant que le film défile, et la voix se pose où l'on était. */
export function VoiceOver() {
  const [mics, setMics] = useState<string[]>([]);
  const [mic, setMic] = useState<string>("");
  const [heard, setHeard] = useState(false);
  const [phase, setPhase] = useState<Phase>({ is: "rest" });
  const level = useRef<HTMLElement>(null);
  const run = useRef(0);

  const say = (e: unknown) => complain(tm(e instanceof Error ? e.message : String(e)));
  useEffect(() => void api.mics().then(setMics, () => setMics([])), []);

  const end = async (keep: boolean) => {
    run.current++;
    setPhase({ is: "rest" });
    const ids = await api.voiceStop(keep).catch((e) => (say(e), []));
    syncLoop();
    if (ids.length) useStore.getState().set({ selection: ids });
  };
  // Changer d'espace en pleine phrase ne perd rien : ce qui est dit est posé.
  const stop = useRef(end);
  stop.current = end;
  const on = useRef(false);
  on.current = phase.is === "on";
  useEffect(
    () => () => {
      run.current++;
      if (on.current) void stop.current(true);
    },
    [],
  );

  const start = async () => {
    const me = ++run.current;
    const at = head();
    for (let left = 3; left > 0; left--) {
      setPhase({ is: "count", left });
      await new Promise((r) => setTimeout(r, 800));
      if (run.current !== me) return;
    }
    try {
      await api.voiceStart(mic || null, at, heard);
    } catch (e) {
      setPhase({ is: "rest" });
      return say(e);
    }
    if (run.current !== me) return void end(false);
    setPhase({ is: "on", seconds: 0 });
    let shown = 0;
    while (run.current === me) {
      const s = await api.voiceState().catch(() => null);
      if (run.current !== me) return;
      if (!s?.on) {
        if (s?.error) say(s.error);
        return void end(true);
      }
      shown = Math.max(s.level, shown * 0.8);
      if (level.current) level.current.style.transform = `scaleX(${Math.min(1, Math.sqrt(shown))})`;
      setPhase({ is: "on", seconds: s.seconds });
      await new Promise((r) => setTimeout(r, 80));
    }
  };

  const cancel = () => {
    run.current++;
    setPhase({ is: "rest" });
  };
  if (phase.is === "count")
    return (
      <div className="voice">
        <strong className="count" role="status">{phase.left}</strong>
        <button className="btn secondary wide" onClick={cancel}>{t("Annuler")}</button>
      </div>
    );
  if (phase.is === "on")
    return (
      <div className="voice">
        <div className="row between">
          <span className="rec">{t("Parlez, on vous enregistre")}</span>
          <strong className="nums">{clock(phase.seconds * SECOND)}</strong>
        </div>
        <div className="level" aria-hidden="true">
          <i ref={level} />
        </div>
        <button className="btn sun big wide" onClick={() => void end(true)}>{t("Terminer")}</button>
        <button className="btn ghost small" onClick={() => void end(false)}>{t("Jeter et recommencer")}</button>
      </div>
    );
  return (
    <div className="voice">
      {mics.length > 1 && (
        <select aria-label={t("Micro")} value={mic} onChange={(e) => setMic(e.target.value)}>
          <option value="">{t("Micro de Windows")}</option>
          {mics.map((m) => (
            <option key={m} value={m}>{m}</option>
          ))}
        </select>
      )}
      <button className="btn secondary wide" onClick={() => void start()}>
        <Icon name="mic" />
        {t("Enregistrer ma voix")}
      </button>
      <div className="row between">
        <span>{t("Entendre le film, au casque")}</span>
        <Switch label={t("Entendre le film, au casque")} on={heard} onChange={setHeard} />
      </div>
      <p className="hint">{t("Le film défile pendant que vous parlez. Votre voix se pose à partir du trait rouge.")}</p>
    </div>
  );
}
