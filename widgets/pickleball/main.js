// Pickleball scoreboard. Tap the Wins or Losses tiles to score a game. Every game is
// stored in order, so undo is exact. Saved in localStorage.

const KEY = `${widget.id}:games`;
let games = load();          // array of "W" | "L", oldest first

function load() {
  try {
    const g = JSON.parse(localStorage.getItem(KEY));
    return Array.isArray(g) ? g.filter((x) => x === "W" || x === "L") : [];
  } catch { return []; }
}
const save = () => localStorage.setItem(KEY, JSON.stringify(games));

// ---- Split-flap counters ------------------------------------------------------

function counter(el) {
  const tiles = [];
  function addTile() {
    const t = document.createElement("div");
    t.className = "tile";
    t.innerHTML = `<div class="half top"><span></span></div><div class="half bottom"><span></span></div>`;
    el.prepend(t);
    tiles.unshift({ el: t, top: t.querySelector(".top span"), bottom: t.querySelector(".bottom span"), value: null });
  }
  function setDigit(tile, d, animate) {
    if (tile.value === d) return;
    const old = tile.value;
    tile.value = d;
    tile.top.textContent = d;
    if (!animate || old === null) { tile.bottom.textContent = d; return; }
    tile.el.querySelectorAll(".flap").forEach((f) => f.remove());
    const ft = document.createElement("div");
    ft.className = "flap top";
    ft.innerHTML = `<span>${old}</span>`;
    const fb = document.createElement("div");
    fb.className = "flap bottom";
    fb.innerHTML = `<span>${d}</span>`;
    // Finish on animationend, or after a timeout if the page is hidden and CSS animations don't run.
    const finish = () => { if (tile.value === d) tile.bottom.textContent = d; ft.remove(); fb.remove(); };
    fb.addEventListener("animationend", finish, { once: true });
    setTimeout(finish, 700);
    tile.el.append(ft, fb);
  }
  return (n, animate) => {
    const s = String(n);                          // one big tile, splitting as the score grows
    if (tiles.length !== s.length) {
      while (tiles.length) tiles.shift().el.remove();
      while (tiles.length < s.length) addTile();
      animate = false;
    }
    [...s].forEach((d, i) => setDigit(tiles[i], d, animate));
  };
}
const winsEl = document.getElementById("wins");
const lossesEl = document.getElementById("losses");
const setWins = counter(winsEl);
const setLosses = counter(lossesEl);

// ---- Render ---------------------------------------------------------------------

// At 2x2 a row of dots shows the last 10 games, newest last.
const formEl = document.getElementById("form");
let dots = [];
function buildForm() {
  formEl.innerHTML = widget.size === "2x2" ? "<i></i>".repeat(10) : "";
  formEl.title = "Last 10 games, newest last";
  dots = [...formEl.children];
}
buildForm();
widget.on("size", () => { buildForm(); render(false); });

function render(animate, added) {
  const w = games.filter((g) => g === "W").length;
  const l = games.length - w;
  setWins(w, animate);
  setLosses(l, animate);
  winsEl.setAttribute("aria-label", `${w} wins. Add a win`);
  lossesEl.setAttribute("aria-label", `${l} losses. Add a loss`);

  const rate = document.getElementById("rate");
  rate.textContent = games.length ? `${Math.round((w / games.length) * 100)}% won` : "Tap to score";
  rate.title = `${games.length} games played`;

  const n = dots.length;
  const recent = games.slice(-n);
  dots.forEach((dot, i) => {
    const g = recent[i - (n - recent.length)];
    dot.className = g === "W" ? "w" : g === "L" ? "l" : "";
  });
  if (added && n && recent.length) dots[n - 1].classList.add("new");
}

// ---- Actions --------------------------------------------------------------------

function record(result, el) {
  games.push(result);
  save();
  render(true, true);
  el.classList.remove("hit");
  void el.offsetWidth;
  el.classList.add("hit");
}
winsEl.addEventListener("click", () => record("W", winsEl));
lossesEl.addEventListener("click", () => record("L", lossesEl));

// Undo: click removes the last game. Press and hold (0.9 s) clears everything.
const undo = document.getElementById("undo");
let holdTimer = null;
let didReset = false;
undo.addEventListener("pointerdown", () => {
  didReset = false;
  undo.classList.add("holding");
  holdTimer = setTimeout(() => {
    didReset = true;
    games = [];
    save();
    render(true);
    undo.classList.remove("holding");
    undo.classList.add("done");
    setTimeout(() => undo.classList.remove("done"), 500);
  }, 900);
});
const cancelHold = () => { clearTimeout(holdTimer); undo.classList.remove("holding"); };
undo.addEventListener("pointerup", cancelHold);
undo.addEventListener("pointerleave", cancelHold);
undo.addEventListener("click", () => {
  if (didReset || !games.length) return;
  games.pop();
  save();
  render(true);
});

render(false);
