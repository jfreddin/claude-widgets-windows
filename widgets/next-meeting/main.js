// Meeting Prep: when + what + Join on the left, what to know on the right.
// Join opens the meeting link through the "join" script in widget.json, which only
// accepts Meet, Zoom and Teams links.

// ---- DATA HOOK ----------------------------------------------------------------
// Must resolve to [{ id, title, start: Date, end: Date, link, location?, notes: [text] }].
// Today it reads sample meetings from data.json. To go live, swap the body for a
// host event, e.g.:  return new Promise(r => widget.on("calendar", r));
async function loadMeetings() {
  const data = await (await fetch("data.json", { cache: "no-store" })).json();
  return data.meetings.map((m) => ({ ...m, start: at(m.day, m.start, m.iso_start), end: at(m.day, m.end, m.iso_end) }));
}
// Sample times are "HH:MM" on a day offset from today; real data may pass ISO strings.
function at(dayOffset, hhmm, iso) {
  if (iso) return new Date(iso);
  const [h, min] = hhmm.split(":").map(Number);
  const d = new Date();
  d.setHours(h, min, 0, 0);
  d.setDate(d.getDate() + (dayOffset || 0));
  return d;
}
// --------------------------------------------------------------------------------

const MAX_NOTES = { "1x1": 0, "2x1": 3, "2x2": 3 };
let meetings = [];      // upcoming or in progress, soonest first
let shownId = null;

const $ = (id) => document.getElementById(id);
const fmtTime = new Intl.DateTimeFormat(undefined, { hour: "numeric", minute: "2-digit" });
const PIN = `<svg viewBox="0 0 16 16"><path d="M8 14.5s4.5-4.2 4.5-7.7a4.5 4.5 0 0 0-9 0c0 3.5 4.5 7.7 4.5 7.7z"/><circle cx="8" cy="6.8" r="1.6"/></svg>`;

function provider(link) {
  if (/meet\.google\.com/.test(link)) return "Google Meet";
  if (/zoom\.us/.test(link)) return "Zoom";
  if (/teams\.(microsoft|live)\.com/.test(link)) return "Teams";
  return "Online";
}

// Under an hour away the countdown runs in mm:ss ("In 24:54"); further out it's a time.
function relative(m, now) {
  if (m.start <= now) return { text: `Now · ${Math.max(1, Math.round((m.end - now) / 60000))} min left`, live: true };
  const secs = Math.round((m.start - now) / 1000);
  if (secs < 3600) {
    const mm = Math.floor(secs / 60), ss = String(secs % 60).padStart(2, "0");
    return { text: `In ${mm}:${ss}`, ticking: true };
  }
  const time = fmtTime.format(m.start);
  if (m.start.toDateString() === now.toDateString()) return { text: `At ${time}` };
  const tomorrow = new Date(now); tomorrow.setDate(now.getDate() + 1);
  if (m.start.toDateString() === tomorrow.toDateString()) return { text: `Tomorrow ${time}` };
  return { text: `${m.start.toLocaleDateString(undefined, { weekday: "short" })} ${time}` };
}

function li(text, cls) {
  const el = document.createElement("li");
  if (cls) el.className = cls;
  el.textContent = text;
  return el;
}

function render() {
  const now = new Date();
  const m = meetings[0];
  if (!m) {
    $("when").textContent = "Nothing scheduled";
    $("when").classList.remove("live");
    $("title").textContent = "You're free";
    $("notes").replaceChildren(li("No upcoming meetings.", "free"));
    $("later").replaceChildren();
    $("join").hidden = true;
    return { ticking: false };
  }
  const rel = relative(m, now);
  $("when").textContent = rel.text;
  $("when").classList.toggle("live", !!rel.live);
  if (m.id === shownId) return rel;   // only the countdown changed

  $("title").textContent = m.title;
  $("title").title = m.title;
  const notes = (m.notes || []).slice(0, MAX_NOTES[widget.size] ?? 3).map((n) => li(n));
  const loc = li(m.location || provider(m.link), "loc");
  loc.insertAdjacentHTML("afterbegin", PIN);
  $("notes").replaceChildren(...notes, loc);
  $("later").replaceChildren(...meetings.slice(1, 3).map((o) => {
    const row = document.createElement("li");
    const sameDay = o.start.toDateString() === now.toDateString();
    row.innerHTML = `<span class="t"></span><span class="n"></span>`;
    row.firstChild.textContent = (sameDay ? "" : o.start.toLocaleDateString(undefined, { weekday: "short" }) + " ") + fmtTime.format(o.start);
    row.lastChild.textContent = o.title;
    return row;
  }));
  $("join").hidden = !m.link;
  if (shownId !== null) {
    const card = document.querySelector(".card");
    card.classList.remove("swap");
    void card.offsetWidth;
    card.classList.add("swap");
  }
  resetJoin();
  shownId = m.id;
  return rel;
}

// The countdown ticks once a second only while it shows seconds; otherwise twice a minute.
let tick;
function schedule(rel) {
  clearTimeout(tick);
  if (widget.paused) return;
  tick = setTimeout(update, rel.ticking ? 1000 - (Date.now() % 1000) + 5 : 30000);
}
function update() {
  const now = new Date();
  if (meetings[0] && meetings[0].end <= now) meetings.shift();
  schedule(render());
}

async function refresh() {
  let all;
  try { all = await loadMeetings(); } catch { return; }
  const now = new Date();
  meetings = all.filter((m) => m.end > now).sort((a, b) => a.start - b.start);
  shownId = null;
  schedule(render());
}

widget.on("size", () => { shownId = null; schedule(render()); });
widget.on("pause", (p) => { if (p) clearTimeout(tick); else refresh(); });

// ---- Join: feedback lands on the pill itself -------------------------------------
const join = $("join");
const ICON = join.querySelector("svg").outerHTML;
const SPIN = `<svg viewBox="0 0 16 16"><path d="M14 8a6 6 0 1 1-6-6"/></svg>`;
const CHECK = `<svg viewBox="0 0 16 16"><path d="M3.5 8.5l3 3 6-7"/></svg>`;
let joinTimer;
function setJoin(icon, label) { join.innerHTML = `${icon}<span class="lbl">${label}</span>`; }
function resetJoin() { clearTimeout(joinTimer); join.classList.remove("busy", "failed"); join.title = ""; setJoin(ICON, "Join"); }

join.addEventListener("click", async () => {
  const m = meetings[0];
  if (!m?.link || join.classList.contains("busy")) return;
  clearTimeout(joinTimer);
  join.classList.remove("failed");
  join.classList.add("busy");
  setJoin(SPIN, "Opening");
  const r = await widget.run("join", m.link);
  join.classList.remove("busy");
  if (r.ok) {
    setJoin(CHECK, "Opened");
  } else {
    join.classList.add("failed");
    setJoin(ICON, "Retry");
    join.title = (r.stderr || "Could not open the link").split("\n")[0];
  }
  joinTimer = setTimeout(resetJoin, 5000);
});

// Reload the calendar every 5 minutes; the countdown keeps itself current in between.
widget.every(5 * 60 * 1000, refresh);
