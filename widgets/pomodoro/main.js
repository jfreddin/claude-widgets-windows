// Pomodoro timer: 25 min focus, 5 min short break, a 15 min long break after every
// 4th focus round. The end time is stored, not a countdown, so the timer stays right
// while the widget is paused or reloaded. Saved in localStorage.

const MIN = 60 * 1000;
const DUR = { focus: 25 * MIN, short: 5 * MIN, long: 15 * MIN };
const LABEL = { focus: "Focus", short: "Short break", long: "Long break" };
const ROUNDS = 4;
const KEY = `${widget.id}:state`;

let s = load();
function load() {
  try {
    const v = JSON.parse(localStorage.getItem(KEY));
    if (v && DUR[v.phase]) return v;
  } catch {}
  return { phase: "focus", round: 1, running: false, endAt: 0, left: DUR.focus };
}
const save = () => localStorage.setItem(KEY, JSON.stringify(s));
const left = () => (s.running ? Math.max(0, s.endAt - Date.now()) : s.left);

const $ = (id) => document.getElementById(id);
const roundsEl = $("rounds"), ticksEl = $("ticks");
roundsEl.innerHTML = "<i><b></b></i>".repeat(ROUNDS);
const roundFills = [...roundsEl.querySelectorAll("b")];

// ---- Render -------------------------------------------------------------------

function fmt(ms) {
  const t = Math.ceil(ms / 1000);
  return `${Math.floor(t / 60)}:${String(t % 60).padStart(2, "0")}`;
}

function buildTicks() {
  const n = DUR[s.phase] / MIN;
  if (ticksEl.children.length !== n) ticksEl.innerHTML = "<i></i>".repeat(n);
}

function render() {
  const ms = left();
  const total = DUR[s.phase];
  const done = 1 - ms / total;
  document.documentElement.dataset.phase = s.phase;

  $("phase").textContent = LABEL[s.phase];
  $("time").textContent = fmt(ms);
  $("ends").textContent = s.running
    ? `Ends ${new Date(s.endAt).toLocaleTimeString([], { hour: "numeric", minute: "2-digit" })}`
    : ms < total ? "Paused" : `${total / MIN} min`;
  $("roundLbl").textContent = `Round ${s.round} of ${ROUNDS}`;
  $("go").textContent = s.running ? "Pause" : ms < total ? "Resume" : "Start";

  // Rounds: earlier rounds full, the current one fills during focus.
  roundFills.forEach((b, i) => {
    let f = i < s.round - 1 ? 1 : 0;
    if (i === s.round - 1) f = s.phase === "focus" ? done : 1;
    b.style.transform = `scaleX(${f})`;
  });

  // Minute ticks (2x2).
  buildTicks();
  const elapsedMin = (total - ms) / MIN;
  [...ticksEl.children].forEach((t, i) => {
    t.className = i < Math.floor(elapsedMin) ? "on" : i < elapsedMin && s.running ? "now" : "";
  });

  document.querySelectorAll("#modes button").forEach((b) =>
    b.setAttribute("aria-pressed", String(b.dataset.mode === s.phase)));
}

// ---- Phase changes ----------------------------------------------------------------

function setPhase(phase) {
  s.phase = phase;
  s.running = false;
  s.left = DUR[phase];
  const t = $("time");
  t.classList.remove("bump"); void t.offsetWidth; t.classList.add("bump");
}

function advance() {
  if (s.phase === "focus") setPhase(s.round >= ROUNDS ? "long" : "short");
  else { s.round = s.phase === "long" ? 1 : Math.min(ROUNDS, s.round + 1); setPhase("focus"); }
  save();
  render();
}

function chime() {
  try {
    const ctx = new AudioContext();
    [0, 0.28].forEach((at, k) => {
      const o = ctx.createOscillator(), g = ctx.createGain();
      o.frequency.value = k ? 1046 : 784;
      g.gain.setValueAtTime(0.0001, ctx.currentTime + at);
      g.gain.exponentialRampToValueAtTime(0.25, ctx.currentTime + at + 0.02);
      g.gain.exponentialRampToValueAtTime(0.0001, ctx.currentTime + at + 0.5);
      o.connect(g).connect(ctx.destination);
      o.start(ctx.currentTime + at);
      o.stop(ctx.currentTime + at + 0.55);
    });
    setTimeout(() => ctx.close(), 1200);
  } catch {}
}

function tick() {
  if (s.running && Date.now() >= s.endAt) { chime(); advance(); return; }
  if (s.running) render();
}

// ---- Controls -------------------------------------------------------------------

$("go").addEventListener("click", () => {
  if (s.running) { s.left = left(); s.running = false; }
  else { s.endAt = Date.now() + s.left; s.running = true; }
  save();
  render();
});

$("skip").addEventListener("click", advance);

// Reset: first click restarts this phase; clicking again on a fresh timer restarts the cycle.
$("reset").addEventListener("click", () => {
  const fresh = !s.running && s.left === DUR[s.phase];
  if (fresh) { s.round = 1; setPhase("focus"); }
  else { s.running = false; s.left = DUR[s.phase]; }
  save();
  render();
  const r = $("reset");
  r.classList.remove("spin"); void r.offsetWidth; r.classList.add("spin");
});

document.querySelectorAll("#modes button").forEach((b) =>
  b.addEventListener("click", () => { if (b.dataset.mode !== s.phase) { setPhase(b.dataset.mode); save(); render(); } }));

// Once a second, skipped while an app covers the monitor; catch up on return.
widget.every(1000, tick);
widget.on("pause", (p) => { if (!p) { tick(); render(); } });
widget.on("size", render);

tick();
render();
