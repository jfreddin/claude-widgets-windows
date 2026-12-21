// Terminal-style system card. Renders only when the host pushes a "system" event (every 2 s).

const SEGMENTS = 16;
const card = document.querySelector(".card");

function segmented(el) {
  el.innerHTML = Array.from({ length: SEGMENTS }, (_, i) => `<i style="--i:${i}"></i>`).join("");
  const cells = [...el.children];
  return (pct) => {
    const lit = Math.round((Math.min(pct, 100) / 100) * SEGMENTS);
    cells.forEach((c, i) => c.classList.toggle("on", i < lit));
  };
}
const setCpuBar = segmented(document.getElementById("cpuSeg"));
const setMemBar = segmented(document.getElementById("memSeg"));

const level = (p) => (p >= 90 ? "hot" : p >= 75 ? "warm" : "");
function setLevel(el, p) {
  el.classList.remove("warm", "hot");
  const l = level(p);
  if (l) el.classList.add(l);
}

// Compact terminal-style sizes: 8.9G, 128K, 1.2M
function short(n) {
  const u = ["B", "K", "M", "G", "T"];
  let i = 0;
  while (n >= 1024 && i < u.length - 1) { n /= 1024; i++; }
  return (n >= 10 || i === 0 ? Math.round(n) : n.toFixed(1)) + u[i];
}

// 2x2 only: one column of 10 segments per core, lit from the bottom.
const CORE_SEGS = 10;
const coreGrid = document.getElementById("coreGrid");
let last = null;
function renderCores(cores) {
  if (widget.size !== "2x2" || !cores) return;
  if (coreGrid.children.length !== cores.length) {
    coreGrid.innerHTML = cores.map(() => `<div class="core">${"<i></i>".repeat(CORE_SEGS)}</div>`).join("");
    document.getElementById("coreCount").textContent = `${cores.length} logical`;
  }
  cores.forEach((u, c) => {
    const col = coreGrid.children[c];
    const lit = Math.round((Math.min(u, 100) / 100) * CORE_SEGS);
    [...col.children].forEach((seg, i) => seg.classList.toggle("on", i < lit));
    setLevel(col, u);
  });
}
widget.on("size", () => last && renderCores(last.cores));

widget.on("system", (s) => {
  last = s;
  renderCores(s.cores);
  const cpu = Math.round(s.cpu);
  const mem = (s.memUsed / s.memTotal) * 100;

  document.getElementById("cpu").firstChild.nodeValue = String(cpu);
  setLevel(card, cpu);
  setCpuBar(cpu);

  setMemBar(mem);
  setLevel(document.querySelector(".bar.mem"), mem);
  document.getElementById("memPct").textContent = `${Math.round(mem)}%`;

  document.getElementById("down").textContent = short(s.netDown) + "/s";
  document.getElementById("up").textContent = short(s.netUp) + "/s";
  document.getElementById("mem").textContent = `${short(s.memUsed)}/${short(s.memTotal)}`;
  document.getElementById("cores").textContent = ` · ${s.cores.length}c`;
  document.getElementById("uptime").textContent = "up " + widget.fmt.duration(s.uptime);
});
