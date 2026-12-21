// Split-flap clock. Work happens once a minute, on the minute; the flip itself is CSS.

const tiles = [...document.querySelectorAll(".tile")].map((el) => {
  el.innerHTML = `<div class="half top"><span></span></div><div class="half bottom"><span></span></div>`;
  return { el, top: el.querySelector(".top span"), bottom: el.querySelector(".bottom span"), value: null };
});

function setDigit(tile, d, animate) {
  if (tile.value === d) return;
  const old = tile.value;
  tile.value = d;
  tile.top.textContent = d;
  if (!animate || old === null) {
    tile.bottom.textContent = d;
    return;
  }
  // The static bottom keeps the old digit until the new bottom flap lands on it.
  tile.el.querySelectorAll(".flap").forEach((f) => f.remove());
  const flapTop = document.createElement("div");
  flapTop.className = "flap top";
  flapTop.innerHTML = `<span>${old}</span>`;
  const flapBottom = document.createElement("div");
  flapBottom.className = "flap bottom";
  flapBottom.innerHTML = `<span>${d}</span>`;
  // Finish on animationend, or after a timeout if the page is hidden and CSS animations don't run.
  const finish = () => {
    if (tile.value === d) tile.bottom.textContent = d;
    flapTop.remove();
    flapBottom.remove();
  };
  flapBottom.addEventListener("animationend", finish, { once: true });
  setTimeout(finish, 700);
  tile.el.append(flapTop, flapBottom);
}

const hour12 = /h1[12]/.test(new Intl.DateTimeFormat(undefined, { hour: "numeric" }).resolvedOptions().hourCycle || "");
const fmtDay = new Intl.DateTimeFormat(undefined, { weekday: "long" });
const fmtDate = new Intl.DateTimeFormat(undefined, { day: "numeric", month: "long" });

function isoWeek(d) {
  const t = new Date(Date.UTC(d.getFullYear(), d.getMonth(), d.getDate()));
  t.setUTCDate(t.getUTCDate() + 4 - (t.getUTCDay() || 7));
  return Math.ceil(((t - Date.UTC(t.getUTCFullYear(), 0, 1)) / 86400000 + 1) / 7);
}

function render(animate) {
  const now = new Date();
  let h = now.getHours();
  if (hour12) h = h % 12 || 12;
  const digits = String(h).padStart(2, "0") + String(now.getMinutes()).padStart(2, "0");
  [...digits].forEach((d, i) => setDigit(tiles[i], d, animate));
  document.getElementById("day").textContent = fmtDay.format(now);
  document.getElementById("date").textContent = fmtDate.format(now);
  document.getElementById("aux").textContent = hour12
    ? (now.getHours() < 12 ? "AM" : "PM")
    : `Week ${isoWeek(now)}`;
}

let timer;
function tick(animate) {
  clearTimeout(timer);
  render(animate);
  timer = setTimeout(() => tick(true), 60000 - (Date.now() % 60000) + 20);
}

tick(false);
// After being paused (desktop covered) or waking from sleep, catch up without a burst of flips.
widget.on("pause", (p) => { if (!p) tick(false); });
document.addEventListener("visibilitychange", () => { if (!document.hidden) tick(false); });
