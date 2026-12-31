// Remplace le pont de Tauri par le banc d'essai (`banc.rs`), et la fenêtre native par un <canvas> posé au même endroit.
(() => {
  const listeners = new Map();
  const callbacks = new Map();
  let nextId = 1;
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
    if (cmd === "view_set_canvas") place(args.rect);
    if (cmd === "view_set_canvas_visible") canvas.style.visibility = args.visible ? "visible" : "hidden";
    const r = await post(`/@cmd/${cmd}`, args);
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

  const canvas = document.createElement("canvas");
  canvas.id = "natif";
  Object.assign(canvas.style, { position: "fixed", zIndex: 40, display: "none" });
  const ctx = canvas.getContext("2d");
  document.addEventListener("DOMContentLoaded", () => document.body.appendChild(canvas));
  const dpr = () => window.devicePixelRatio || 1;
  let rect = null;
  const place = (r) => {
    rect = r;
    canvas.style.display = r.width && r.height ? "block" : "none";
    for (const [k, v] of [["left", r.x], ["top", r.y], ["width", r.width], ["height", r.height]]) canvas.style[k] = `${v / dpr()}px`;
  };
  let shown = -1;
  let busy = false;
  const tick = async () => {
    if (busy) return;
    busy = true;
    try {
      const { drawn, events } = await (await fetch("/@poll")).json();
      for (const [name, payload] of events) emit(name, payload);
      if (drawn !== shown && rect?.width) {
        const buf = await (await post("/@cmd/view_canvas_snapshot")).arrayBuffer();
        const v = new DataView(buf);
        const [w, h] = [v.getUint32(0, true), v.getUint32(4, true)];
        if (w * h * 4 + 8 === buf.byteLength) {
          canvas.width = w;
          canvas.height = h;
          ctx.putImageData(new ImageData(new Uint8ClampedArray(buf, 8), w, h), 0, 0);
          shown = drawn;
        }
      }
    } catch {
      /* le banc s'arrête */
    }
    busy = false;
  };
  setInterval(tick, 30);
  // Vrai quand tout ce qui a été demandé est à l'écran.
  window.__calme = async () => {
    const end = Date.now() + 15000;
    while (queue.length || sending) await new Promise((r) => setTimeout(r, 10));
    for (;;) {
      const before = shown;
      while (busy) await new Promise((r) => setTimeout(r, 5));
      await tick();
      const { drawn, events } = await (await fetch("/@poll")).json();
      for (const [name, payload] of events) emit(name, payload);
      if ((drawn === shown || !rect?.width) && before === shown && !events.length) return true;
      if (Date.now() > end) throw new Error("l'écran ne se calme pas");
    }
  };

  const queue = [];
  let sending = false;
  const flush = async () => {
    if (sending) return;
    sending = true;
    while (queue.length) canvas.style.cursor = await (await post("/@mouse", queue.splice(0))).text();
    sending = false;
  };
  const send = (kind, e, extra) => {
    const r = canvas.getBoundingClientRect();
    queue.push({ kind, x: Math.round((e.clientX - r.left) * dpr()), y: Math.round((e.clientY - r.top) * dpr()), shift: e.shiftKey, alt: e.altKey, ctrl: e.ctrlKey, ...extra });
    void flush();
  };
  let clicks = 0;
  canvas.addEventListener("pointerdown", (e) => {
    e.preventDefault();
    canvas.setPointerCapture(e.pointerId);
    if (e.button === 0) send("down", e);
    if (e.button === 1) send("hand_down", e);
  });
  // Comme Windows : le second clic d'un double-clic arrive sous un autre nom.
  canvas.addEventListener("mousedown", (e) => {
    e.preventDefault();
    clicks = e.detail;
    if (e.button === 0 && clicks % 2 === 0) for (const q of queue) if (q.kind === "down") q.kind = "double";
  });
  canvas.addEventListener("pointerup", (e) => (e.button === 0 ? send("up", e) : e.button === 1 ? send("hand_up", e) : 0));
  canvas.addEventListener("pointermove", (e) => send("move", e));
  canvas.addEventListener("pointerleave", (e) => send("leave", e));
  canvas.addEventListener("contextmenu", (e) => (e.preventDefault(), send("menu", e)));
  canvas.addEventListener("wheel", (e) => (e.preventDefault(), send("wheel", e, { notches: -e.deltaY / 100 })), { passive: false });
})();
