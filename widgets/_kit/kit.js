// Widget kit: injected into every widget before its own scripts run.
// API:
//   widget.on(topic, fn)       topics: "system" (if subscribed in widget.json), "pause"
//   widget.run(id, input?)     run a script declared in widget.json -> Promise<{ok, code, stdout, stderr, ms}>
//   widget.every(ms, fn)       interval that skips while paused (desktop covered)
//   widget.fmt.bytes/pct/duration
//   widget.paused              true while a maximized/full-screen window hides the desktop
//   widget.size / widget.sizes current grid size ("1x1" | "2x1" | "2x2" | "4x2") and the allowed ones
//   widget.on("size", fn)      after the size changes; .widget-card[data-size] is already updated
//   widget.pinned              always on top (true) or on the desktop layer
//
// The kit also adds a hover toolbar (move / size / pin) and sets data-size on the card.
// Dragging only starts from the toolbar grip or with Alt held, so widget buttons never drag.
(() => {
  const info = window.__WIDGET__ || {};
  const handlers = {};
  const pending = new Map();
  let seq = 0;
  const post = (o) => window.ipc && window.ipc.postMessage(JSON.stringify(o));
  const setPausedClass = () =>
    document.documentElement && document.documentElement.classList.toggle("w-paused", widget.paused);

  const widget = {
    id: info.id,
    name: info.name,
    paused: false,
    size: info.size || "1x1",
    sizes: info.sizes || [info.size || "1x1"],
    pinned: !!info.pinned,
    setSize(size) {
      if (!widget.sizes.includes(size) || size === widget.size) return;
      applySize(size, true);
      post({ t: "size", size });
    },
    setPinned(pinned) {
      widget.pinned = !!pinned;
      syncBar();
      post({ t: "pin", pinned: widget.pinned });
    },
    on(topic, fn) {
      (handlers[topic] ||= []).push(fn);
      return widget;
    },
    run(script, input) {
      return new Promise((resolve) => {
        const req = ++seq;
        pending.set(req, resolve);
        post({ t: "run", script, req, input: input == null ? undefined : String(input) });
      });
    },
    every(ms, fn) {
      const tick = () => { if (!widget.paused) fn(); };
      tick();
      return setInterval(tick, ms);
    },
    log: (...a) => post({ t: "log", msg: a.map(String).join(" ") }),
    fmt: {
      bytes(n, digits = 1) {
        const u = ["B", "KB", "MB", "GB", "TB"];
        let i = 0;
        while (n >= 1024 && i < u.length - 1) { n /= 1024; i++; }
        return `${n.toFixed(i === 0 ? 0 : digits)} ${u[i]}`;
      },
      pct: (n) => `${Math.round(n)}%`,
      duration(s) {
        const d = Math.floor(s / 86400), h = Math.floor((s % 86400) / 3600), m = Math.floor((s % 3600) / 60);
        return d ? `${d}d ${h}h` : h ? `${h}h ${m}m` : `${m}m`;
      },
    },
    _emit(topic, data) {
      if (topic === "__script") {
        const r = pending.get(data.req);
        pending.delete(data.req);
        if (r) r(data.result);
        return;
      }
      if (topic === "size") {
        if (data.size === widget.size) return; // already applied when the toolbar asked
        applySize(data.size, false);
        data = data.size;
      }
      if (topic === "pinned") {
        widget.pinned = !!data;
        syncBar();
      }
      if (topic === "pause") {
        if (widget.paused === !!data) return;
        widget.paused = !!data;
        setPausedClass();
      }
      for (const fn of handlers[topic] || []) {
        try { fn(data); } catch (e) { console.error(e); }
      }
    },
  };
  window.widget = widget;

  // ---- Size ---------------------------------------------------------------
  const card = () => document.querySelector(".widget-card, .card");
  const label = (s) => s.replace("x", "\u00d7");
  function applySize(size, settle) {
    widget.size = size;
    document.documentElement.dataset.size = size;
    const c = card();
    if (c) {
      c.dataset.size = size;
      if (settle) {
        c.classList.remove("w-settle");
        void c.offsetWidth;
        c.classList.add("w-settle");
      }
    }
    syncBar();
    if (settle) for (const fn of handlers.size || []) { try { fn(size); } catch (e) { console.error(e); } }
  }

  // ---- Hover toolbar: move / size / pin ------------------------------------
  const ICON = {
    grip: '<svg viewBox="0 0 14 14" width="14" height="14" fill="currentColor"><circle cx="5" cy="3" r="1.15"/><circle cx="9" cy="3" r="1.15"/><circle cx="5" cy="7" r="1.15"/><circle cx="9" cy="7" r="1.15"/><circle cx="5" cy="11" r="1.15"/><circle cx="9" cy="11" r="1.15"/></svg>',
    pin: '<svg viewBox="0 0 14 14" width="14" height="14" fill="none" stroke="currentColor" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round"><path d="M5 1.75h4M5.75 1.75v3.5L3.75 7.5v1h6.5v-1l-2-2.25v-3.5M7 8.5v3.75"/></svg>',
  };
  let bar = null;
  function syncBar() {
    if (!bar) return;
    bar.querySelector(".w-size").textContent = label(widget.size);
    const pin = bar.querySelector(".w-pin");
    pin.setAttribute("aria-pressed", String(widget.pinned));
    pin.title = widget.pinned ? "Unpin (back to desktop)" : "Pin on top";
  }
  function buildBar() {
    bar = document.createElement("div");
    bar.className = "w-bar";
    bar.innerHTML =
      `<button class="w-bar-btn w-grip" title="Move (or Alt+drag)" aria-label="Move">${ICON.grip}</button>` +
      (widget.sizes.length > 1 ? `<button class="w-bar-btn w-size" title="Change size" aria-label="Change size"></button>` : `<span class="w-size" hidden></span>`) +
      `<button class="w-bar-btn w-pin" aria-label="Pin">${ICON.pin}</button>`;
    bar.querySelector(".w-grip").addEventListener("pointerdown", (e) => {
      if (e.button === 0) { e.preventDefault(); post({ t: "drag" }); }
    });
    const size = bar.querySelector("button.w-size");
    if (size) size.addEventListener("click", () => {
      const i = widget.sizes.indexOf(widget.size);
      widget.setSize(widget.sizes[(i + 1) % widget.sizes.length]);
    });
    bar.querySelector(".w-pin").addEventListener("click", () => widget.setPinned(!widget.pinned));
    document.body.append(bar);
    syncBar();

    // Hover intent: show after 120ms over the widget, hide shortly after leaving.
    // The host only lets the cursor reach this page over the card itself (the shadow
    // margin is click-through). While the pill shows, the host is told where it is, so
    // the pill keeps the cursor even where it hangs over a neighboring widget.
    const root = document.documentElement;
    let t = 0;
    const setHover = (on) => {
      root.classList.toggle("w-hover", on);
      let pill = null;
      if (on) {
        const r = bar.getBoundingClientRect();
        const pad = 4; // a little slack around the pill's edge
        pill = [r.left - pad, r.top - pad, r.width + 2 * pad, r.height + 2 * pad].map(Math.round);
      }
      post({ t: "hover", pill });
    };
    root.addEventListener("mouseenter", () => { clearTimeout(t); t = setTimeout(() => setHover(true), 120); });
    root.addEventListener("mouseleave", () => { clearTimeout(t); t = setTimeout(() => setHover(false), 160); });
  }

  // Alt + drag anywhere moves the widget; otherwise only the grip does.
  addEventListener("pointerdown", (e) => {
    if (e.button === 0 && e.altKey) { e.preventDefault(); e.stopPropagation(); post({ t: "drag" }); }
  }, true);
  if (!info.debug) addEventListener("contextmenu", (e) => e.preventDefault());
  if (document.documentElement) document.documentElement.dataset.size = widget.size;
  addEventListener("DOMContentLoaded", () => {
    const c = card();
    if (c) { c.classList.add("widget-card"); c.dataset.size = widget.size; }
    document.documentElement.dataset.size = widget.size;
    buildBar();
    setPausedClass();
    post({ t: "ready" });
  });
})();
