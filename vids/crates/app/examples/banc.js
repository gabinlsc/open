// Remplace le pont de Tauri par le banc d'essai (`banc.rs`), et la fenêtre native par un <canvas> posé au même endroit.
(() => {
  const listeners = new Map();
  const callbacks = new Map();
  let nextId = 1;
  // Commandes dont on attend encore la réponse.
  let asked = 0;
  // Ce que répondent les boîtes de fichiers du système : l'essai le prépare avant de cliquer.
  window.__fichiers = [];
  window.__appels = [];
  const post = (url, body) => fetch(url, { method: "POST", body: JSON.stringify(body ?? {}) });
  const invoke = async (cmd, args) => {
    if (cmd === "plugin:event|listen") {
      const id = nextId++;
      listeners.set(id, { event: args.event, handler: args.handler });
      return id;
    }
    if (cmd === "plugin:event|unlisten") return void listeners.delete(args.eventId);
    if (cmd.startsWith("plugin:dialog|")) {
      window.__appels.push({ cmd, args });
      return window.__fichiers.shift() ?? null;
    }
    if (cmd.startsWith("plugin:")) return null;
    if (cmd === "view_set") place(args.monitor, args.rect);
    if (cmd === "view_visible") for (const m of monitors) m.canvas.style.visibility = args.visible ? "visible" : "hidden";
    asked += 1;
    const r = await post(`/@cmd/${cmd}`, args).finally(() => (asked -= 1));
    if (!r.ok) throw await r.json();
    return r.headers.get("content-type") === "application/json" ? r.json() : r.arrayBuffer();
  };
  window.__TAURI_INTERNALS__ = {
    metadata: { currentWindow: { label: "main" }, currentWebview: { windowLabel: "main", label: "main" } },
    transformCallback: (cb) => {
      const id = nextId++;
      callbacks.set(id, cb);
      return id;
    },
    unregisterCallback: (id) => callbacks.delete(id),
    convertFileSrc: (p) => p,
    invoke,
  };
  window.__TAURI_EVENT_PLUGIN_INTERNALS__ = { unregisterListener: (_, id) => listeners.delete(id) };
  const emit = (event, payload) => {
    for (const [id, l] of listeners) if (l.event === event) callbacks.get(l.handler)?.({ event, id, payload });
  };
  window.__emettre = emit;

  const dpr = () => window.devicePixelRatio || 1;
  const monitors = ["program", "source"].map((name) => {
    const canvas = document.createElement("canvas");
    canvas.id = `natif-${name}`;
    Object.assign(canvas.style, { position: "fixed", zIndex: 40, display: "none" });
    document.addEventListener("DOMContentLoaded", () => document.body.appendChild(canvas));
    return { name, canvas, ctx: canvas.getContext("2d"), rect: null };
  });
  let shown = -1;
  const place = (name, r) => {
    const m = monitors.find((x) => x.name === name);
    m.rect = r;
    m.canvas.style.display = r.width && r.height ? "block" : "none";
    for (const [k, v] of [["left", r.x], ["top", r.y], ["width", r.width], ["height", r.height]]) m.canvas.style[k] = `${v / dpr()}px`;
    shown = -1;
  };
  let busy = false;
  let last = { drawn: 0, complete: true };
  const poll = async () => {
    const r = await (await fetch("/@poll")).json();
    for (const [name, payload] of r.events) emit(name, payload);
    last = r;
    return r.events.length;
  };
  const tick = async () => {
    if (busy) return;
    busy = true;
    try {
      await poll();
      if (last.drawn !== shown) {
        const now = last.drawn;
        for (const m of monitors) {
          if (!m.rect?.width) continue;
          const buf = await (await post("/@cmd/view_snapshot", { monitor: m.name })).arrayBuffer();
          const v = new DataView(buf);
          const [w, h] = [v.getUint32(0, true), v.getUint32(4, true)];
          if (w * h * 4 + 8 !== buf.byteLength) continue;
          if (m.canvas.width !== w) m.canvas.width = w;
          if (m.canvas.height !== h) m.canvas.height = h;
          m.ctx.putImageData(new ImageData(new Uint8ClampedArray(buf, 8), w, h), 0, 0);
        }
        // Une place changée pendant la lecture a remis le compteur à -1 : on relira.
        if (shown !== -1 || now >= 0) shown = now;
      }
    } catch {
      /* le banc s'arrête */
    }
    busy = false;
  };
  const loop = () => void tick().then(() => setTimeout(loop, 25));
  loop();
  // Vrai quand tout ce qui a été demandé est à l'écran.
  window.__calme = async () => {
    const end = Date.now() + 45000;
    let still = 0;
    while (still < 2) {
      while (queue.length || sending || busy || asked) await new Promise((r) => setTimeout(r, 8));
      const before = shown;
      await tick();
      const quiet = !asked && !queue.length && last.complete && before === shown && last.drawn === shown && !last.events.length;
      still = quiet ? still + 1 : 0;
      if (Date.now() > end) throw new Error(`l'écran ne se calme pas : ${JSON.stringify({ asked, before, shown, last })}`);
      await new Promise((r) => setTimeout(r, 12));
    }
    return true;
  };

  const queue = [];
  let sending = false;
  const flush = async () => {
    if (sending) return;
    sending = true;
    while (queue.length) {
      const list = queue.splice(0);
      const cursor = await (await post("/@mouse", list)).text();
      monitors.find((m) => m.name === list[list.length - 1].monitor).canvas.style.cursor = cursor;
    }
    sending = false;
  };
  for (const { name, canvas } of monitors) {
    const send = (kind, e, extra) => {
      const r = canvas.getBoundingClientRect();
      queue.push({ monitor: name, kind, x: Math.round((e.clientX - r.left) * dpr()), y: Math.round((e.clientY - r.top) * dpr()), shift: e.shiftKey, alt: e.altKey, ctrl: e.ctrlKey, ...extra });
      void flush();
    };
    canvas.addEventListener("pointerdown", (e) => {
      canvas.setPointerCapture(e.pointerId);
      if (e.button === 1) send("hand_down", e);
    });
    // Comme Windows : le second clic d'un double-clic arrive sous un autre nom.
    canvas.addEventListener("mousedown", (e) => {
      e.preventDefault();
      if (e.button === 0) send(e.detail % 2 === 0 ? "double" : "down", e);
    });
    canvas.addEventListener("pointerup", (e) => (e.button === 0 ? send("up", e) : e.button === 1 ? send("hand_up", e) : 0));
    canvas.addEventListener("pointermove", (e) => send("move", e));
    canvas.addEventListener("contextmenu", (e) => (e.preventDefault(), send("menu", e)));
    canvas.addEventListener("wheel", (e) => (e.preventDefault(), send("wheel", e, { notches: -e.deltaY / 100 })), { passive: false });
  }
  // Déposer des fichiers depuis Windows.
  window.__deposer = (paths) => emit("tauri://drag-drop", { type: "drop", paths, position: { x: 0, y: 0 } });
})();
