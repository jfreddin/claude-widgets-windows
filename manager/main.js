// Widget Manager page. The host owns the truth: it pushes the list with
// manager.list(...) after every change, and this page only sends requests.
// Messages to the host: drag, resize, minimize, maximize, close (window chrome);
// ready, visible, snap, snapAll, delete, reload, folder (widgets).

const post = (m) => window.ipc?.postMessage(JSON.stringify(m));
const $ = (id) => document.getElementById(id);
const listEl = $("list");

const ICON_MAGNET = `<svg viewBox="0 0 16 16"><path d="M3.5 2.5v5a4.5 4.5 0 0 0 9 0v-5"/><path d="M3.5 5.25h2.5M10 5.25h2.5"/><path d="M6 2.5v5a2 2 0 0 0 4 0v-5"/></svg>`;
const ICON_TRASH = `<svg viewBox="0 0 16 16"><path d="M2.75 4.25h10.5"/><path d="M6.25 4.25V3a1 1 0 0 1 1-1h1.5a1 1 0 0 1 1 1v1.25"/><path d="M4 4.25l.6 8.4A1.5 1.5 0 0 0 6.1 14h3.8a1.5 1.5 0 0 0 1.5-1.35l.6-8.4"/><path d="M6.75 7v4.25M9.25 7v4.25"/></svg>`;

let widgets = [];
let confirming = null;      // id of the row asking "Delete …?"
let deleting = null;        // id waiting on the host
const errors = new Map();   // id -> message shown under its name
let firstRender = true;

const sizeLabel = (k) => (k || "").replace("x", "×");

// ---- Window chrome --------------------------------------------------------------

// Drag from the title bar or the header's empty space. A second press within 400 ms
// is a double click: maximize / restore, like a native title bar.
let lastDown = 0;
document.querySelectorAll("[data-drag-region]").forEach((el) => {
  el.addEventListener("pointerdown", (e) => {
    if (e.button !== 0 || e.target.closest("button")) return;
    const now = performance.now();
    if (now - lastDown < 400) {
      lastDown = 0;
      post({ t: "maximize" });
      return;
    }
    lastDown = now;
    post({ t: "drag" });
  });
});
document.querySelectorAll(".rz").forEach((el) => {
  el.addEventListener("pointerdown", (e) => {
    if (e.button === 0) post({ t: "resize", dir: el.dataset.dir });
  });
});
$("min").addEventListener("click", () => post({ t: "minimize" }));
$("max").addEventListener("click", () => post({ t: "maximize" }));
$("close").addEventListener("click", () => post({ t: "close" }));

$("reload").addEventListener("click", (e) => {
  const b = e.currentTarget;
  b.classList.remove("spin");
  void b.offsetWidth;
  b.classList.add("spin");
  post({ t: "reload" });
});
$("folder").addEventListener("click", () => post({ t: "folder" }));

// Snap all / Unsnap all: one click locks every widget to the grid (arranged into free
// cells) or frees them all where they stand.
let allSnapped = false;
$("snapAll").addEventListener("click", () => {
  allSnapped = !allSnapped;
  syncSnapAll();
  for (const w of widgets) w.snap = allSnapped;   // instant; the host's list confirms
  render();
  post({ t: "snapAll", on: allSnapped });
});
function syncSnapAll() {
  const b = $("snapAll");
  b.setAttribute("aria-pressed", String(allSnapped));
  b.querySelector(".lbl").textContent = allSnapped ? "Unsnap all" : "Snap all";
  b.title = allSnapped ? "Free every widget from the grid (they stay where they are)" : "Lock every widget to the desktop grid";
}

document.addEventListener("keydown", (e) => {
  if (e.key === "Escape" && confirming && !deleting) {
    const id = confirming;
    confirming = null;
    render();
    listEl.querySelector(`[data-id="${CSS.escape(id)}"] .trash`)?.focus();
  }
});

// ---- Rows ---------------------------------------------------------------------------

function row(w, i) {
  const li = document.createElement("li");
  li.className = "row" + (w.visible ? "" : " off") + (firstRender ? " enter" : "");
  li.style.setProperty("--i", i);
  li.dataset.id = w.id;

  if (confirming === w.id) {
    li.classList.add("confirm");
    li.innerHTML = `
      <div class="ask">
        <span class="q">Delete <b></b>?</span>
        <span class="note">Its folder moves to the Recycle Bin.</span>
      </div>
      <div class="confirm-btns">
        <button class="pill cancel">Cancel</button>
        <button class="pill delete">Delete</button>
      </div>`;
    li.querySelector("b").textContent = w.name;
    const del = li.querySelector(".delete");
    if (deleting === w.id) {
      del.disabled = true;
      del.textContent = "Deleting…";
    }
    li.querySelector(".cancel").addEventListener("click", () => {
      if (deleting) return;
      confirming = null;
      render();
      listEl.querySelector(`[data-id="${CSS.escape(w.id)}"] .trash`)?.focus();
    });
    del.addEventListener("click", () => {
      if (deleting) return;
      deleting = w.id;
      errors.delete(w.id);
      render();
      post({ t: "delete", id: w.id });
    });
    return li;
  }

  li.innerHTML = `
    <div class="info">
      <div class="line1"><span class="name"></span><span class="badge"></span></div>
    </div>
    <button class="magnet">${ICON_MAGNET}</button>
    <button class="switch" role="switch"></button>
    <button class="trash">${ICON_TRASH}</button>`;
  li.querySelector(".name").textContent = w.name;
  li.querySelector(".badge").textContent = sizeLabel(w.size);
  li.querySelector(".badge").title = "Change the size from the widget's own toolbar";
  if (errors.has(w.id)) {
    const n = document.createElement("span");
    n.className = "note err";
    n.textContent = errors.get(w.id);
    li.querySelector(".info").append(n);
  }

  const sw = li.querySelector(".switch");
  sw.setAttribute("aria-checked", String(w.visible));
  sw.setAttribute("aria-label", `Show ${w.name}`);
  sw.title = w.visible ? "Showing on the desktop" : "Hidden";
  sw.addEventListener("click", () => {
    const on = sw.getAttribute("aria-checked") !== "true";
    sw.setAttribute("aria-checked", String(on));   // instant; the host's list confirms
    li.classList.toggle("off", !on);
    post({ t: "visible", id: w.id, on });
  });

  const mag = li.querySelector(".magnet");
  const syncMag = (on) => {
    mag.setAttribute("aria-pressed", String(on));
    mag.setAttribute("aria-label", `Snap ${w.name} to grid`);
    mag.title = on ? "Snap to grid: on" : "Snap to grid";
  };
  syncMag(!!w.snap);
  mag.addEventListener("click", () => {
    const on = mag.getAttribute("aria-pressed") !== "true";
    syncMag(on);   // instant; the host's list confirms
    w.snap = on;
    post({ t: "snap", id: w.id, on });
  });

  const trash = li.querySelector(".trash");
  trash.setAttribute("aria-label", `Delete ${w.name}`);
  trash.title = "Delete";
  trash.addEventListener("click", () => {
    confirming = w.id;
    render();
    listEl.querySelector(`[data-id="${CSS.escape(w.id)}"] .cancel`)?.focus();
  });
  return li;
}

function render() {
  if (!widgets.length) {
    listEl.innerHTML = `<li class="empty">No widgets installed. Add a folder with a <code>widget.json</code> to the widgets folder.</li>`;
    return;
  }
  // Keep keyboard focus on the same control across a re-render.
  const focused = document.activeElement?.closest?.(".row");
  const focusId = focused?.dataset.id;
  const focusCls = document.activeElement?.classList?.[0];
  listEl.replaceChildren(...widgets.map(row));
  if (focusId && focusCls) listEl.querySelector(`[data-id="${CSS.escape(focusId)}"] .${focusCls}`)?.focus();
  firstRender = false;
}

// ---- Calls from the host ---------------------------------------------------------

window.manager = {
  list({ widgets: ws, active, allSnapped: all }) {
    widgets = ws || [];
    allSnapped = !!all;
    syncSnapAll();
    const ids = new Set(widgets.map((w) => w.id));
    if (deleting && !ids.has(deleting)) { deleting = null; confirming = null; }
    if (confirming && !ids.has(confirming)) confirming = null;
    for (const id of errors.keys()) if (!ids.has(id)) errors.delete(id);
    const n = widgets.length;
    $("count").textContent = n ? `${active} active · ${n} installed` : "Nothing installed yet";
    render();
  },
  failed({ id, error }) {
    deleting = null;
    confirming = null;
    errors.set(id, error);
    render();
    setTimeout(() => { errors.delete(id); render(); }, 8000);
  },
  maximized(on) {
    document.documentElement.classList.toggle("max", on);
    const b = $("max");
    b.title = on ? "Restore" : "Maximize";
    b.setAttribute("aria-label", b.title);
  },
};

post({ t: "ready" });
